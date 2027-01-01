//! A local web server that can misbehave on purpose.
#![allow(dead_code)]
pub mod peer;
use std::{collections::HashMap, io::{Read, Write}, net::{TcpListener, TcpStream}, os::windows::io::AsRawSocket, sync::{atomic::{AtomicBool, Ordering::*}, Arc, Mutex}, thread, time::Duration};
use windows_sys::Win32::Networking::WinSock::{setsockopt, LINGER, SOL_SOCKET, SO_LINGER};

#[derive(Clone)]
pub struct Conf { pub mode: &'static str, pub etag: &'static str, pub disposition: String, pub rate: usize, pub max_conn: usize, pub drop_every: usize, pub slow_hit: usize, pub down: bool, pub redirect: String }
#[derive(Default, Clone)]
pub struct Stats { pub hits: usize, pub cur: usize, pub peak: usize, pub refused: usize, pub auth: usize, pub cookie: String, pub agent: String }
pub struct Server { pub routes: Mutex<HashMap<String, (String, Vec<u8>)>>, pub seen: Mutex<Vec<String>>, pub data: Mutex<Arc<Vec<u8>>>, pub c: Mutex<Conf>, pub s: Mutex<Stats>, pub port: u16, pub dead: AtomicBool }
pub fn noise(n: usize, seed: u64) -> Vec<u8> { let mut x = seed.wrapping_mul(0x9E3779B97F4A7C15) | 1; let mut v = Vec::with_capacity(n + 8); while v.len() < n { x ^= x << 13; x ^= x >> 7; x ^= x << 17; v.extend(x.to_le_bytes()); } v.truncate(n); v }
impl Server {
    pub fn new(size: usize, seed: u64) -> Arc<Server> {
        let l = TcpListener::bind("127.0.0.1:0").unwrap(); let port = l.local_addr().unwrap().port();
        let s = Arc::new(Server { routes: Mutex::default(), seen: Mutex::default(), data: Mutex::new(Arc::new(noise(size, seed))), c: Mutex::new(Conf { mode: "range", etag: "\"v1\"", disposition: String::new(), rate: 0, max_conn: 999, drop_every: 0, slow_hit: 0, down: false, redirect: String::new() }), s: Mutex::default(), port, dead: AtomicBool::new(false) });
        let t = s.clone(); thread::spawn(move || for c in l.incoming() { if t.dead.load(Relaxed) { return; } if let Ok(c) = c { let t = t.clone(); thread::spawn(move || { let _ = t.handle(c); }); } }); s
    }
    pub fn port(&self) -> u16 { self.port }
    pub fn url(&self, f: &str) -> String { format!("http://127.0.0.1:{}/{f}", self.port) }
    pub fn conf(&self, f: impl FnOnce(&mut Conf)) { f(&mut self.c.lock().unwrap()); }
    pub fn stats(&self) -> Stats { self.s.lock().unwrap().clone() }
    pub fn data(&self) -> Arc<Vec<u8>> { self.data.lock().unwrap().clone() }
    fn handle(&self, mut s: TcpStream) -> std::io::Result<()> {
        let reset = |s: &TcpStream| unsafe { let l = LINGER { l_onoff: 1, l_linger: 0 }; setsockopt(s.as_raw_socket() as usize, SOL_SOCKET, SO_LINGER, &l as *const _ as *const u8, size_of::<LINGER>() as i32); };
        let (mut q, mut b) = (vec![], [0u8; 1]); while !q.ends_with(b"\r\n\r\n") { if s.read(&mut b)? == 0 { return Ok(()); } q.push(b[0]); } let q = String::from_utf8_lossy(&q).into_owned(); let c = self.c.lock().unwrap().clone(); if c.down { reset(&s); return Ok(()); }
        let h = |n: &str| q.lines().find_map(|l| l.split_once(": ").filter(|x| x.0.eq_ignore_ascii_case(n)).map(|x| x.1.to_string()));
        let (me, hit) = { let mut t = self.s.lock().unwrap(); t.hits += 1; t.cur += 1; t.peak = t.peak.max(t.cur); if h("Authorization").is_some() { t.auth += 1; } if let Some(c) = h("Cookie") { t.cookie = c; } t.agent = h("User-Agent").unwrap_or_default(); (t.cur, t.hits) };
        self.seen.lock().unwrap().push(q.lines().next().unwrap_or("").to_string());
        struct Out<'a>(&'a Server); impl Drop for Out<'_> { fn drop(&mut self) { self.0.s.lock().unwrap().cur -= 1; } } let _out = Out(self);
        let head = |s: &mut TcpStream, t: String| s.write_all((t + "Connection: close\r\n\r\n").as_bytes()); let empty = |s: &mut TcpStream, t: &str| s.write_all(format!("HTTP/1.1 {t}\r\nContent-Length: 0\r\nConnection: close\r\n\r\n").as_bytes());
        if c.mode == "huge" {   // max_conn gigabytes of repeating data, as fast as possible, for measuring
            let len = (c.max_conn as u64) << 30; let d = self.data(); let (mut a, mut z) = (0u64, len - 1); if let Some(r) = h("Range") { let (x, y) = r.trim_start_matches("bytes=").split_once('-').unwrap(); a = x.parse().unwrap(); if let Ok(y) = y.parse::<u64>() { z = z.min(y); } }
            head(&mut s, format!("HTTP/1.1 206 Partial Content\r\nETag: \"h\"\r\nContent-Range: bytes {a}-{z}/{len}\r\nContent-Length: {}\r\n", z - a + 1))?; while a <= z { let o = (a % d.len() as u64) as usize; let n = (d.len() - o).min(262144).min((z - a + 1) as usize); s.write_all(&d[o..o + n])?; a += n as u64; } return Ok(());
        }
        if c.mode == "proxy" {   // a proxy that wants a login and answers for any address
            if !h("Proxy-Authorization").is_some_and(|a| a.starts_with("Basic ")) { return empty(&mut s, "407 Proxy login\r\nProxy-Authenticate: Basic realm=\"p\""); }
        }
        if c.mode == "files" {
            let path = q.split(' ').nth(1).unwrap_or("/").split('?').next().unwrap().to_string(); let Some((t, b)) = self.routes.lock().unwrap().get(&path).cloned() else { return empty(&mut s, "404 Not Found") }; let n = b.len() as i64; if c.rate > 0 { thread::sleep(Duration::from_millis(c.rate as u64)); }
            let (a, z, st) = match h("Range").map(|r| r.trim_start_matches("bytes=").split_once('-').map(|(a, z)| (a.parse::<i64>().unwrap(), z.parse::<i64>().unwrap_or(n - 1).min(n - 1))).unwrap()) { Some((a, z)) => (a, z, format!("206 Partial Content\r\nContent-Range: bytes {a}-{z}/{n}")), None => (0, n - 1, "200 OK".into()) };
            head(&mut s, format!("HTTP/1.1 {st}\r\nContent-Type: {t}\r\nContent-Length: {}\r\n", z - a + 1))?; s.write_all(&b[a as usize..=z as usize])?; let _ = s.shutdown(std::net::Shutdown::Write); let _ = s.read(&mut b"0".to_vec()); return Ok(());
        }
        match c.mode {
            "login" if h("Authorization").as_deref() != Some("Basic dTpwdw==") => return empty(&mut s, "401 Unauthorized\r\nWWW-Authenticate: Negotiate\r\nWWW-Authenticate: Basic realm=\"a, b\""), "key" => return empty(&mut s, "401 Unauthorized\r\nWWW-Authenticate: Bearer realm=\"x\""),   // u and pw
            "404" => return empty(&mut s, "404 Not Found"), "redirect" => return empty(&mut s, &format!("302 Found\r\nSet-Cookie: hop=1; Path=/\r\nLocation: {}", c.redirect)), "loop" => return empty(&mut s, "302 Found\r\nLocation: /again"),
            "auth" if !h("Authorization").is_some_and(|a| a.starts_with("Basic ")) => return empty(&mut s, "401 Unauthorized\r\nWWW-Authenticate: Basic realm=\"x\""), "cookie" if !h("Cookie").unwrap_or_default().contains("session=abc") => return empty(&mut s, "403 Forbidden"), _ => {}
        }
        if me > c.max_conn { self.s.lock().unwrap().refused += 1; return empty(&mut s, "503 Busy"); }
        let data = self.data(); let len = data.len(); let (mut a, mut z) = (0usize, len as i64 - 1); let mut part = false;
        if let Some(r) = h("Range") { let (x, y) = r.trim_start_matches("bytes=").split_once('-').unwrap(); a = x.parse().unwrap(); if let Ok(y) = y.parse::<i64>() { z = z.min(y); } part = true; }
        if matches!(c.mode, "norange" | "chunked" | "eof" | "cut") || h("If-Range").is_some_and(|i| i != c.etag) { part = false; } if !part { a = 0; z = len as i64 - 1; }
        let extra = if c.disposition.is_empty() { String::new() } else { format!("Content-Disposition: {}\r\n", c.disposition) };
        if part && a >= len { return empty(&mut s, &format!("416 No\r\nContent-Range: bytes */{len}")); } let chunked = matches!(c.mode, "chunked" | "cut");
        head(&mut s, if part { format!("HTTP/1.1 206 Partial Content\r\nETag: {}\r\nContent-Range: bytes {}-{z}/{len}\r\nContent-Length: {}\r\n{extra}", c.etag, if c.mode == "lie" && a > 0 { a - 1 } else { a }, z - a as i64 + 1) }
            else if chunked { format!("HTTP/1.1 200 OK\r\nTransfer-Encoding: chunked\r\n{extra}") } else if c.mode == "eof" { format!("HTTP/1.1 200 OK\r\n{extra}") } else { format!("HTTP/1.1 200 OK\r\nETag: {}\r\nContent-Length: {len}\r\n{extra}", c.etag) })?;
        let (mut sent, cut) = (0, c.drop_every > 0 && (c.mode == "range" || c.mode == "cut" || hit == 1));
        while a as i64 <= z {
            let now = self.c.lock().unwrap().clone(); if now.down || cut && sent >= c.drop_every { if c.mode != "cut" { reset(&s); } return Ok(()); }
            let step = if now.rate > 0 { (now.rate / if hit == c.slow_hit { 1000 } else { 50 }).max(1) } else { 65536 }; let n = step.min((z - a as i64 + 1) as usize);
            if chunked { s.write_all(format!("{n:x}\r\n").as_bytes())?; } s.write_all(&data[a..a + n])?; if chunked { s.write_all(b"\r\n")?; } a += n; sent += n; if now.rate > 0 { thread::sleep(Duration::from_millis(20)); }
        }
        if chunked { s.write_all(b"0\r\n\r\n")?; } let _ = s.shutdown(std::net::Shutdown::Write); let _ = s.read(&mut b); Ok(())
    }
}

/// Serves every file in a folder, for video playlists made by FFmpeg.
impl Server { pub fn folder(dir: &std::path::Path) -> Arc<Server> { let s = Server::new(0, 1); s.conf(|c| c.mode = "files"); for f in std::fs::read_dir(dir).unwrap() { let f = f.unwrap().path(); let n = f.file_name().unwrap().to_string_lossy().into_owned(); s.route(&format!("/{n}"), if n.ends_with(".m3u8") { "application/vnd.apple.mpegurl" } else if n.ends_with(".mpd") { "application/dash+xml" } else { "video/mp4" }, std::fs::read(&f).unwrap()); } s }
    pub fn route(&self, p: &str, t: &str, b: impl Into<Vec<u8>>) { self.routes.lock().unwrap().insert(p.into(), (t.into(), b.into())); } }

/// A small FTP server. `epsv` off makes clients use PASV, which then lies about its address.
pub struct Ftp { pub data: Vec<u8>, pub port: u16, pub epsv: bool, pub rest: bool, pub rate: Mutex<usize>, pub cmds: Mutex<Vec<String>> }
impl Ftp {
    pub fn new(size: usize, epsv: bool, rest: bool) -> Arc<Ftp> { let l = TcpListener::bind("127.0.0.1:0").unwrap(); let f = Arc::new(Ftp { data: noise(size, 77), port: l.local_addr().unwrap().port(), epsv, rest, rate: Mutex::new(0), cmds: Mutex::default() }); let t = f.clone(); thread::spawn(move || for c in l.incoming().flatten() { let t = t.clone(); thread::spawn(move || { let _ = t.serve(c); }); }); f }
    fn serve(&self, mut c: TcpStream) -> std::io::Result<()> {
        c.write_all(b"220-Welcome\r\n220 ready\r\n")?; let (mut line, mut b, mut user, mut from, mut data) = (vec![], [0u8; 1], String::new(), 0usize, None::<TcpListener>); let mut ok = false;
        loop { if c.read(&mut b)? == 0 { return Ok(()); } if b[0] != b'\n' { line.push(b[0]); continue; } let l = String::from_utf8_lossy(&line).trim().to_string(); line.clear(); self.cmds.lock().unwrap().push(l.clone()); let (k, a) = l.split_once(' ').unwrap_or((&l, ""));
            let out: String = match k { "USER" => { user = a.into(); "331 password".into() } "PASS" => { ok = user == "anonymous" || user == "bob" && a == "pw 1"; if ok { "230 in" } else { "530 no" }.into() } _ if !ok => "530 log in".into(), "TYPE" => "200 ok".into(), "SIZE" => if a == "pub/a file.bin" { format!("213 {}", self.data.len()) } else { "550 none".into() }, "MDTM" => "213 20261226000000".into(), "REST" => if self.rest { from = a.parse().unwrap(); "350 go".into() } else { "502 no".into() },
                "EPSV" if self.epsv => { let l = TcpListener::bind("127.0.0.1:0")?; let p = l.local_addr()?.port(); data = Some(l); format!("229 Extended (|||{p}|)") } "PASV" => { let l = TcpListener::bind("127.0.0.1:0")?; let p = l.local_addr()?.port(); data = Some(l); format!("227 Passive (10,9,8,7,{},{})", p / 256, p % 256) }
                "RETR" if a != "pub/a file.bin" => "550 none".into(), "RETR" => { c.write_all(b"150 here\r\n")?; let (mut d, _) = data.take().unwrap().accept()?; let mut n = from; while n < self.data.len() { let r = *self.rate.lock().unwrap(); let k = if r > 0 { r / 50 } else { 65536 }.min(self.data.len() - n); if d.write_all(&self.data[n..n + k]).is_err() { return Ok(()); } n += k; if r > 0 { thread::sleep(Duration::from_millis(20)); } } drop(d); "226 done".into() } _ => "502 what".into() }; c.write_all((out + "\r\n").as_bytes())?; }
    }
}

/// Answers each request with whatever `f` makes of its text, and keeps the requests. Also works as a proxy, so any host name can be tried.
pub fn tiny(f: impl Fn(&str) -> Vec<u8> + Send + Sync + 'static) -> (u16, Arc<Mutex<Vec<String>>>) {
    let l = TcpListener::bind("127.0.0.1:0").unwrap(); let port = l.local_addr().unwrap().port(); let log: Arc<Mutex<Vec<String>>> = Arc::default(); let (g, f) = (log.clone(), Arc::new(f));
    thread::spawn(move || for mut c in l.incoming().flatten() { let (g, f) = (g.clone(), f.clone()); thread::spawn(move || { let (mut q, mut b) = (vec![], [0u8; 1]); while !q.ends_with(b"\r\n\r\n") { if c.read(&mut b).unwrap_or(0) == 0 { return; } q.push(b[0]); } let q = String::from_utf8_lossy(&q).into_owned(); g.lock().unwrap().push(q.clone()); let a = f(&q); let _ = c.write_all(&a); if q.contains("/endless") { while c.write_all(&[65; 16384]).is_ok() {} } }); }); (port, log)
}
pub fn page(status: &str, head: &str, body: &[u8]) -> Vec<u8> { let mut v = format!("HTTP/1.1 {status}\r\n{head}Content-Length: {}\r\nConnection: close\r\n\r\n", body.len()).into_bytes(); v.extend(body); v }
