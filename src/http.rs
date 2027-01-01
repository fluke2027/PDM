//! HTTP on top of WinHTTP (Windows' own TLS, proxy settings and updates), used asynchronously so a stop takes effect at once.
use crate::{config::{login_for, Login}, sys::{ansi_bytes, from_w, w}};
use std::{ffi::c_void, io, ptr::{null, null_mut}, sync::{atomic::{AtomicBool, Ordering}, Arc, Condvar, Mutex}, time::{Duration, Instant}};
use windows_sys::Win32::{Foundation::GetLastError, Networking::WinHttp::*};

pub const CHUNK: usize = 512 << 10;   // most a single read asks for; memory is only used once a connection is fast enough to fill it
const TIMEOUT: Duration = Duration::from_secs(35);

#[derive(Debug)]
pub enum Error { Stopped, Fatal(String), Status(u16), /** This server (scheme, name and port) wants a name and password; `refused` if it didn't take the ones it got. */ Login { at: String, refused: bool }, Net(u32), Early, Io(io::Error) }
impl From<io::Error> for Error { fn from(e: io::Error) -> Self { Error::Io(e) } }
impl Error {
    pub fn code(&self) -> u16 { match self { Error::Status(c) => *c, Error::Login { .. } => 401, _ => 0 } }
    pub fn explain(&self) -> String {
        match self {
            Error::Stopped => "Stopped.".into(), Error::Fatal(s) => s.clone(), Error::Early => "The server closed the connection early.".into(), Error::Io(e) => e.to_string(),
            Error::Login { refused: true, .. } => "The server refused the login (401).".into(), Error::Status(401) | Error::Login { .. } => "The server needs a login (401).".into(), Error::Status(407) => "The proxy needs a login (407). Set it in Options, Connection.".into(), Error::Status(403) => "The server refused access; the link may have expired (403).".into(),
            Error::Status(c @ (404 | 410)) => format!("The file was not found on the server ({c})."), Error::Status(c) => format!("The server answered {c}."),
            Error::Net(12007) => "The server name could not be found. Check your internet connection.".into(), Error::Net(12002) => "The server did not respond in time.".into(),
            Error::Net(12175) => "A secure connection to the server could not be made.".into(), Error::Net(12029) => "Could not connect to the server.".into(), Error::Net(c) => format!("The connection was lost ({c})."),
        }
    }
}

// ---- addresses --------------------------------------------------------------------------------
#[derive(Clone, Debug, PartialEq)]
pub struct Url { pub ftp: bool, pub https: bool, pub host: String, pub port: u16, pub path: String }
impl Url {
    pub fn parse(s: &str) -> Option<Url> {
        let s = s.trim(); let (scheme, rest) = s.split_once("://")?; let https = scheme.eq_ignore_ascii_case("https"); let ftp = scheme.eq_ignore_ascii_case("ftp"); if !https && !ftp && !scheme.eq_ignore_ascii_case("http") { return None; }
        let rest = rest.split('#').next()?; let cut = rest.find(['/', '?', '\\']).unwrap_or(rest.len()); let (auth, path) = rest.split_at(cut); let auth = auth.rsplit('@').next()?;
        let (host, port) = if auth.starts_with('[') { let e = auth.find(']')?; (&auth[..=e], auth[e + 1..].strip_prefix(':')) } else { match auth.split_once(':') { Some((h, p)) => (h, Some(p)), None => (auth, None) } };
        if host.is_empty() || host.contains(|c: char| c.is_whitespace() || c.is_control() || "<>\"%".contains(c)) { return None; }
        let port = match port { None | Some("") => if https { 443 } else if ftp { 21 } else { 80 }, Some(p) => p.parse().ok().filter(|&p| p > 0)? };
        let mut out = String::with_capacity(path.len() + 1); if !path.starts_with(['/', '\\']) { out.push('/'); }
        for b in path.bytes() { match b { b'\\' if !out.contains('?') => out.push('/'), 0x21..=0x7e if !matches!(b, b'"' | b'<' | b'>') => out.push(b as char), b => out.push_str(&format!("%{b:02X}")) } }
        Some(Url { ftp, https, host: host.to_ascii_lowercase(), port, path: out })
    }
    pub fn origin(&self) -> String { format!("{}://{}{}", if self.https { "https" } else if self.ftp { "ftp" } else { "http" }, self.host, if self.port == if self.https { 443 } else if self.ftp { 21 } else { 80 } { String::new() } else { format!(":{}", self.port) }) }
    pub fn text(&self) -> String { self.origin() + &self.path }
    /// Whether a login given for this address may go to `to`: the same server, or its secure version. Another port or a step down to plain http doesn't count.
    pub fn trusts(&self, to: &Url) -> bool { self.origin() == to.origin() || self.host == to.host && !self.ftp && !self.https && self.port == 80 && to.https && to.port == 443 }
    pub fn join(&self, l: &str) -> Option<Url> {
        let l = l.trim(); if l.contains("://") && !l.starts_with(['/', '?', '.']) && l.find("://") < l.find(['/', '?']) .map(|k| k + 1) { return Url::parse(l); }
        if l.find(':').is_some_and(|k| k > 0 && l.find(['/', '?', '#']).is_none_or(|s| k < s) && l[..k].bytes().all(|c| c.is_ascii_alphanumeric() || matches!(c, b'+' | b'-' | b'.'))) { return None; }   // javascript:, mailto:, data:
        if let Some(r) = l.strip_prefix("//") { return Url::parse(&format!("{}://{r}", if self.https { "https" } else { "http" })); }
        let base = self.path.split('?').next()?; let p = if l.starts_with('/') { l.to_string() } else if l.starts_with('?') { format!("{base}{l}") } else { format!("{}{l}", &base[..=base.rfind('/')?]) };
        let (path, q) = p.split_once('?').map_or((p.as_str(), None), |(a, b)| (a, Some(b))); let mut segs: Vec<&str> = vec![];
        for s in path.split('/').skip(1) { match s { "." => {} ".." => { segs.pop(); } s => segs.push(s) } }
        Url::parse(&format!("{}/{}{}", self.origin(), segs.join("/"), q.map_or(String::new(), |q| format!("?{q}"))))
    }
}
/// Whether a server is this PC or on the local network. Names are only looked up if `look` is set (a proxy does that itself).
pub fn inside(host: &str, look: bool) -> bool {
    use std::net::{IpAddr, ToSocketAddrs}; let h = host.trim_matches(['[', ']']).trim_end_matches('.').to_ascii_lowercase();
    let near = |a: IpAddr| match a.to_canonical() { IpAddr::V4(a) => a.is_loopback() || a.is_private() || a.is_link_local() || a.is_unspecified(), IpAddr::V6(a) => a.is_loopback() || a.is_unspecified() || a.segments()[0] & 0xfe00 == 0xfc00 || a.segments()[0] & 0xffc0 == 0xfe80 };
    if h == "localhost" || [".localhost", ".local", ".lan", ".internal", ".home.arpa"].iter().any(|e| h.ends_with(e)) { return true; } if let Ok(a) = h.parse::<IpAddr>() { return near(a); } if !look { return false; }
    static SEEN: Mutex<Vec<(String, bool, Instant)>> = Mutex::new(vec![]); if let Some(x) = SEEN.lock().unwrap().iter().find(|x| x.0 == h && x.2.elapsed().as_secs() < 60) { return x.1; }
    let r = (h.as_str(), 80).to_socket_addrs().is_ok_and(|mut a| a.any(|a| near(a.ip()))); let mut s = SEEN.lock().unwrap(); s.retain(|x| x.0 != h && x.2.elapsed().as_secs() < 60); if s.len() < 200 { s.push((h, r, Instant::now())); } r
}
/// A web address (http or https).
pub fn is_web(s: &str) -> bool { Url::parse(s).is_some_and(|u| !u.ftp) }
/// Anything PDM can download from.
pub fn is_url(s: &str) -> bool { Url::parse(s).is_some() }
/// Splits "ftp://user:pw@host/x" into the address without the login, the user and the password.
pub fn split_login(s: &str) -> Option<(String, String, String)> { let (a, rest) = s.trim().split_once("://")?; let cut = rest.find(['/', '?', '#', '\\']).unwrap_or(rest.len()); let (l, h) = rest[..cut].rsplit_once('@')?; let (u, p) = l.split_once(':').unwrap_or((l, "")); if u.is_empty() { return None; } Some((format!("{a}://{h}{}", &rest[cut..]), unescape(u), unescape(p))) }

#[derive(Clone, Default, PartialEq)] pub enum Proxy { #[default] System, Direct, Named { at: String, user: String, password: String } }

// ---- cookies ----------------------------------------------------------------------------------
fn numeric(h: &str) -> bool { h.starts_with('[') || h.parse::<std::net::Ipv4Addr>().is_ok() }
/// Endings like co.uk and com.au, which many unrelated sites share.
fn suffix(d: &str) -> bool { d.split_once('.').is_some_and(|(a, b)| b.len() == 2 && (a.len() <= 2 || matches!(a, "com" | "net" | "org" | "edu" | "gov" | "mil" | "nom" | "gob" | "gouv" | "ltd" | "plc" | "sch" | "nhs" | "gen" | "ind" | "firm" | "info" | "biz" | "web"))) }
#[derive(Clone)]
struct Cookie { domain: String, path: String, secure: bool, host_only: bool, name: String, value: String }
/// Cookies keep their own domains, so a redirect only gets the ones a browser would send.
#[derive(Clone, Default)]
pub struct Jar(Vec<Cookie>);
impl Jar {
    /// One per line: domain, path, secure, hostOnly, name, value (tab separated).
    pub fn load(s: &str) -> Jar {
        Jar(s.lines().filter_map(|l| { let p: Vec<&str> = l.splitn(6, '\t').collect(); if p.len() < 6 || p[4].is_empty() { return None; }
            Some(Cookie { domain: p[0].trim_start_matches('.').to_ascii_lowercase(), path: p[1].into(), secure: p[2] == "1", host_only: p[3] == "1", name: p[4].into(), value: p[5].into() }) }).collect())
    }
    fn header(&self, u: &Url) -> String {
        let path = u.path.split('?').next().unwrap_or("/");
        self.0.iter().filter(|c| (u.https || !c.secure) && (c.domain == u.host || !c.host_only && u.host.strip_suffix(c.domain.as_str()).is_some_and(|r| r.ends_with('.')))
            && (path == c.path || path.starts_with(&c.path) && (c.path.ends_with('/') || path.as_bytes().get(c.path.len()) == Some(&b'/')))).map(|c| format!("{}={}", c.name, c.value)).collect::<Vec<_>>().join("; ")
    }
    fn set(&mut self, u: &Url, v: &str) {
        let mut it = v.split(';'); let Some((n, val)) = it.next().and_then(|p| p.split_once('=')) else { return }; let dir = u.path.split('?').next().unwrap_or("/"); let dir = &dir[..dir.rfind('/').unwrap_or(0)];
        let mut c = Cookie { domain: u.host.clone(), path: if dir.is_empty() { "/".into() } else { dir.into() }, secure: false, host_only: true, name: n.trim().into(), value: val.trim().into() };
        for a in it { let (k, v) = a.split_once('=').unwrap_or((a, "")); match k.trim().to_ascii_lowercase().as_str() {
            "secure" => c.secure = true, "path" if v.trim().starts_with('/') => c.path = v.trim().into(),
            "domain" => { let d = v.trim().trim_start_matches('.').to_ascii_lowercase(); if d != u.host { if !d.contains('.') || suffix(&d) || numeric(&u.host) || !u.host.ends_with(&format!(".{d}")) { return; } c.domain = d; } c.host_only = false; } _ => {} } }
        self.0.retain(|o| !(o.name == c.name && o.domain == c.domain && o.path == c.path)); self.0.push(c);
    }
}

// ---- WinHTTP ----------------------------------------------------------------------------------
#[derive(Default)]
struct State { done: Option<Result<usize, u32>>, stopped: bool }
struct Ctx { m: Mutex<State>, cv: Condvar, buf: std::cell::UnsafeCell<Box<[u8]>> }
unsafe impl Sync for Ctx {}   // buf belongs to WinHTTP while a read is pending and to the reader otherwise
unsafe impl Send for Ctx {}

/// Shared by everything one download does; stopping wakes every waiting connection.
#[derive(Default)]
pub struct Stop { flag: AtomicBool, live: Mutex<Vec<Arc<Ctx>>>, m: Mutex<()>, cv: Condvar }
impl Stop {
    pub fn stopped(&self) -> bool { self.flag.load(Ordering::Acquire) }
    pub fn stop(&self) { self.flag.store(true, Ordering::Release); for c in self.live.lock().unwrap().iter() { c.m.lock().unwrap().stopped = true; c.cv.notify_all(); } let _g = self.m.lock().unwrap(); self.cv.notify_all(); }
    /// Waits, returning false if stopped meanwhile.
    pub fn sleep(&self, d: Duration) -> bool { let end = Instant::now() + d; let mut g = self.m.lock().unwrap(); while !self.stopped() { let now = Instant::now(); if now >= end { return true; } g = self.cv.wait_timeout(g, end - now).unwrap().0; } false }
}

unsafe extern "system" fn callback(_h: *mut c_void, ctx: usize, status: u32, info: *mut c_void, len: u32) {
    if ctx == 0 { return; }
    let r = match status {
        WINHTTP_CALLBACK_STATUS_HANDLE_CLOSING => { drop(Arc::from_raw(ctx as *const Ctx)); return; }   // the last callback; WinHTTP is done with the buffer
        WINHTTP_CALLBACK_STATUS_SENDREQUEST_COMPLETE | WINHTTP_CALLBACK_STATUS_HEADERS_AVAILABLE => Ok(0),
        WINHTTP_CALLBACK_STATUS_READ_COMPLETE => Ok(len as usize),
        WINHTTP_CALLBACK_STATUS_REQUEST_ERROR => Err((*(info as *const WINHTTP_ASYNC_RESULT)).dwError),
        _ => return,
    };
    let c = &*(ctx as *const Ctx); c.m.lock().unwrap().done = Some(r); c.cv.notify_all();
}

/// One session per proxy setting; Windows doesn't allow changing it for a single request.
fn session(p: &Proxy) -> *mut c_void {
    static ALL: Mutex<Vec<(String, usize)>> = Mutex::new(vec![]); let (kind, at) = match p { Proxy::System => (WINHTTP_ACCESS_TYPE_AUTOMATIC_PROXY, String::new()), Proxy::Direct => (WINHTTP_ACCESS_TYPE_NO_PROXY, String::new()), Proxy::Named { at, .. } => (WINHTTP_ACCESS_TYPE_NAMED_PROXY, at.trim_start_matches("http://").trim_end_matches('/').to_string()) };
    let mut all = ALL.lock().unwrap(); let key = format!("{kind} {at}"); if let Some(x) = all.iter().find(|x| x.0 == key) { return x.1 as *mut c_void; }
    unsafe {
        let name = w(&at); let s = WinHttpOpen(null(), kind, if at.is_empty() { null() } else { name.as_ptr() }, null(), WINHTTP_FLAG_ASYNC); if s.is_null() { return s; }
        WinHttpSetTimeouts(s, 30000, 30000, 30000, 30000); WinHttpSetStatusCallback(s, Some(callback), 0x007E_0000 | 0x0C00, 0);   // all completions, plus handle closing
        // TLS 1.2 or later; the older versions are broken.
        for v in [WINHTTP_FLAG_SECURE_PROTOCOL_TLS1_2 | WINHTTP_FLAG_SECURE_PROTOCOL_TLS1_3, WINHTTP_FLAG_SECURE_PROTOCOL_TLS1_2] { if WinHttpSetOption(s, WINHTTP_OPTION_SECURE_PROTOCOLS, &v as *const u32 as *const c_void, 4) != 0 { break; } }
        all.push((key, s as usize)); s
    }
}

struct Handle(*mut c_void);
unsafe impl Send for Handle {}
impl Drop for Handle { fn drop(&mut self) { if !self.0.is_null() { unsafe { WinHttpCloseHandle(self.0); } } } }

pub struct Response { h: Handle, _c: Handle, ctx: Arc<Ctx>, stop: Arc<Stop>, pub status: u16, headers: Vec<(String, String)>, pub url: Url, want: usize }
impl Drop for Response { fn drop(&mut self) { let me = Arc::as_ptr(&self.ctx); self.stop.live.lock().unwrap().retain(|c| Arc::as_ptr(c) != me); } }
impl crate::net::Body for Response { fn read(&mut self) -> Result<&[u8], Error> { Response::read(self) } fn cap(&mut self, n: usize) { Response::cap(self, n) } }
impl Response {
    pub fn header(&self, n: &str) -> &str { self.headers.iter().find(|h| h.0.eq_ignore_ascii_case(n)).map_or("", |h| &h.1) }
    /// Whether a name and password would do. Some sites only accept a key that programs have to ask for.
    fn takes_login(&self) -> bool { self.headers.iter().filter(|h| h.0.eq_ignore_ascii_case("WWW-Authenticate")).flat_map(|h| h.1.split(',')).any(|p| matches!(p.split_whitespace().next().unwrap_or("").to_ascii_lowercase().as_str(), "basic" | "digest" | "ntlm")) }
    pub fn length(&self) -> i64 { self.header("Content-Length").trim().parse().unwrap_or(-1) }
    fn wait(&self) -> Result<usize, Error> {
        let end = Instant::now() + TIMEOUT; let mut g = self.ctx.m.lock().unwrap();
        loop {
            if g.stopped || self.stop.stopped() { return Err(Error::Stopped); }
            if let Some(r) = g.done.take() { return r.map_err(Error::Net); }
            let now = Instant::now(); if now >= end { return Err(Error::Net(12002)); } g = self.ctx.cv.wait_timeout(g, end - now).unwrap().0;
        }
    }
    fn begin(&self, ok: i32) -> Result<usize, Error> { if ok == 0 { return Err(if self.stop.stopped() { Error::Stopped } else { Error::Net(unsafe { GetLastError() }) }); } self.wait() }
    /// Keeps reads small, for when a speed limit is on.
    pub fn cap(&mut self, n: usize) { self.want = self.want.min(n.clamp(4096, CHUNK)); }
    /// Next piece of the body; empty at the end.
    pub fn read(&mut self) -> Result<&[u8], Error> {
        self.ctx.m.lock().unwrap().done = None;
        // A read returns once its buffer is full. Size it to the speed: big when fast, small when slow so little is lost on a pause.
        let t = Instant::now(); let n = self.begin(unsafe { WinHttpReadData(self.h.0, (*self.ctx.buf.get()).as_mut_ptr() as *mut c_void, self.want as u32, null_mut()) })?; let ms = t.elapsed().as_millis();
        if n == self.want { if ms < 20 { self.want = (self.want * 2).min(CHUNK); } else if ms > 100 { self.want = (self.want / 2).max(2048); } } Ok(unsafe { &(&(*self.ctx.buf.get()))[..n] })
    }
}

#[derive(Clone, Default)]
pub struct Request { pub url: String, pub referer: String, pub agent: String, pub user: String, pub password: String, pub cookies: String, pub range: Option<(i64, i64)>, pub if_range: String, pub proxy: Proxy, /** Refuse to be redirected from the internet to this PC or the local network. */ pub fence: bool, /** The server the login is for, if not the one in `url`. */ pub login_at: String, /** Logins kept for sites, for servers this leads to. */ pub saved: Vec<Login> }

pub const INSIDE: &str = "It leads from the internet to this PC or your local network, so PDM refused it.";
/// Sends a GET and follows redirects. Logins only ever go to the server the user gave them for.
pub fn get(r: &Request, stop: &Arc<Stop>) -> Result<Response, Error> {
    let mut u = Url::parse(&r.url).filter(|u| !u.ftp).ok_or_else(|| Error::Fatal("That isn't a web address.".into()))?; let start = u.clone(); let home = if r.login_at.is_empty() { u.clone() } else { Url::parse(&r.login_at).unwrap_or_else(|| u.clone()) }; let look = !matches!(r.proxy, Proxy::Named { .. }); let fence = r.fence && !inside(&u.host, look); let mut jar = Jar::load(&r.cookies);
    for _ in 0..20 {
        let login = if home.trusts(&u) && !r.user.is_empty() { Some((&r.user, &r.password)) } else if u.https || !start.https { login_for(&r.saved, &u.host).map(|l| (&l.user, &l.password)) } else { None }; let resp = send(r, &u, &jar, login, stop)?;
        if matches!(resp.status, 301 | 302 | 303 | 307 | 308) && !resp.header("Location").is_empty() {
            for (k, v) in &resp.headers { if k.eq_ignore_ascii_case("Set-Cookie") { jar.set(&u, v); } }
            u = u.join(resp.header("Location")).filter(|u| !u.ftp).ok_or_else(|| Error::Fatal("The server redirected to an address that isn't a web page.".into()))?; if fence && inside(&u.host, look) { return Err(Error::Fatal(INSIDE.into())); } continue;
        }
        return if resp.status == 200 || resp.status == 206 { Ok(resp) } else if resp.status == 401 && resp.takes_login() { Err(Error::Login { at: u.origin(), refused: login.is_some() }) } else { Err(Error::Status(resp.status)) };
    }
    Err(Error::Fatal("The server keeps redirecting in a circle.".into()))
}

/// WinHTTP decodes headers with the system's old code page, but servers send UTF-8. Undo that where the result is valid.
fn wire(b: &[u16]) -> String { let s = from_w(b); if s.is_ascii() { return s; } ansi_bytes(&s).and_then(|v| String::from_utf8(v).ok()).unwrap_or(s) }

fn send(r: &Request, u: &Url, jar: &Jar, login: Option<(&String, &String)>, stop: &Arc<Stop>) -> Result<Response, Error> {
    let clean = |s: &str| s.chars().filter(|c| !c.is_control()).collect::<String>(); let err = || Error::Net(unsafe { GetLastError() });
    unsafe {
        let ses = session(&r.proxy); if ses.is_null() { return Err(if matches!(r.proxy, Proxy::Named { .. }) { Error::Fatal("The proxy address in Options isn't valid.".into()) } else { err() }); } let c = Handle(WinHttpConnect(ses, w(&u.host).as_ptr(), u.port, 0)); if c.0.is_null() { return Err(err()); }
        let h = Handle(WinHttpOpenRequest(c.0, w("GET").as_ptr(), w(&u.path).as_ptr(), null(), null(), null(), WINHTTP_FLAG_ESCAPE_DISABLE | WINHTTP_FLAG_ESCAPE_DISABLE_QUERY | if u.https { WINHTTP_FLAG_SECURE } else { 0 })); if h.0.is_null() { return Err(err()); }
        let ctx = Arc::new(Ctx { m: Mutex::default(), cv: Condvar::new(), buf: std::cell::UnsafeCell::new(vec![0; CHUNK].into_boxed_slice()) }); let raw = Arc::into_raw(ctx.clone()) as usize;
        if WinHttpSetOption(h.0, WINHTTP_OPTION_CONTEXT_VALUE, &raw as *const usize as *const c_void, size_of::<usize>() as u32) == 0 { let e = err(); drop(Arc::from_raw(raw as *const Ctx)); return Err(e); }
        let opt = |o: u32, v: u32| { WinHttpSetOption(h.0, o, &v as *const u32 as *const c_void, 4); };
        opt(WINHTTP_OPTION_DISABLE_FEATURE, WINHTTP_DISABLE_COOKIES | WINHTTP_DISABLE_REDIRECTS); opt(WINHTTP_OPTION_AUTOLOGON_POLICY, WINHTTP_AUTOLOGON_SECURITY_LEVEL_HIGH);   // never volunteer the Windows login
        stop.live.lock().unwrap().push(ctx.clone());
        let mut resp = Response { h, _c: c, ctx, stop: stop.clone(), status: 0, headers: vec![], url: u.clone(), want: 8192 };
        let mut hd = format!("Accept: */*\r\nAccept-Encoding: identity\r\nUser-Agent: {}\r\n", clean(&r.agent));
        if let Some((a, b)) = r.range { hd += &if b >= 0 { format!("Range: bytes={a}-{b}\r\n") } else { format!("Range: bytes={a}-\r\n") }; if !r.if_range.is_empty() { hd += &format!("If-Range: {}\r\n", clean(&r.if_range)); } }
        // As browsers do: other sites only learn which site sent us, not the page.
        if let Some(f) = Url::parse(&r.referer).filter(|f| !f.ftp && (u.https || !f.https)) { hd += &format!("Referer: {}\r\n", if f.origin() == u.origin() { f.text() } else { f.origin() + "/" }); }
        let ck = clean(&jar.header(u)); if !ck.is_empty() { hd += &format!("Cookie: {ck}\r\n"); }
        let hd = w(&hd); if WinHttpAddRequestHeaders(resp.h.0, hd.as_ptr(), u32::MAX, WINHTTP_ADDREQ_FLAG_ADD | WINHTTP_ADDREQ_FLAG_REPLACE) == 0 { return Err(err()); }
        let mut asked = (false, false);
        for attempt in 0..5 {
            resp.ctx.m.lock().unwrap().done = None; let r1 = resp.begin(WinHttpSendRequest(resp.h.0, null(), 0, null(), 0, 0, raw));
            let r2 = r1.and_then(|_| { resp.ctx.m.lock().unwrap().done = None; resp.begin(WinHttpReceiveResponse(resp.h.0, null_mut())) });
            if let Err(Error::Net(12032)) = r2 { if attempt < 4 { continue; } } r2?;   // ERROR_WINHTTP_RESEND_REQUEST
            let (mut code, mut n) = (0u32, 4u32); WinHttpQueryHeaders(resp.h.0, WINHTTP_QUERY_STATUS_CODE | WINHTTP_QUERY_FLAG_NUMBER, null(), &mut code as *mut u32 as *mut c_void, &mut n, null_mut()); resp.status = code as u16;
            let who = match &r.proxy { Proxy::Named { user, password, .. } if code == 407 && !user.is_empty() && !asked.1 => { asked.1 = true; Some((WINHTTP_AUTH_TARGET_PROXY, user, password)) } _ if code == 401 && !asked.0 => { asked.0 = true; login.map(|(u, p)| (WINHTTP_AUTH_TARGET_SERVER, u, p)) } _ => None };
            if let Some((target, user, password)) = who {
                let (mut sup, mut first, mut t) = (0, 0, 0); if WinHttpQueryAuthSchemes(resp.h.0, &mut sup, &mut first, &mut t) != 0 {
                    let s = [WINHTTP_AUTH_SCHEME_DIGEST, WINHTTP_AUTH_SCHEME_BASIC, WINHTTP_AUTH_SCHEME_NTLM].into_iter().find(|s| sup & s != 0);
                    if let Some(s) = s { if WinHttpSetCredentials(resp.h.0, target, s, w(user).as_ptr(), w(password).as_ptr(), null_mut()) != 0 { let mut n = 0; loop { let k = resp.read()?.len(); if k == 0 { break; } n += k; if n > 1 << 20 { return Ok(resp); } } continue; } } }
            }
            break;
        }
        let mut n = 0u32; WinHttpQueryHeaders(resp.h.0, WINHTTP_QUERY_RAW_HEADERS_CRLF, null(), null_mut(), &mut n, null_mut()); let mut b = vec![0u16; n as usize / 2 + 1];
        if WinHttpQueryHeaders(resp.h.0, WINHTTP_QUERY_RAW_HEADERS_CRLF, null(), b.as_mut_ptr() as *mut c_void, &mut n, null_mut()) != 0 { resp.headers = wire(&b).split("\r\n").skip(1).filter_map(|l| l.split_once(':').map(|(k, v)| (k.trim().to_string(), v.trim().to_string()))).collect(); }
        Ok(resp)
    }
}

// ---- response details -------------------------------------------------------------------------
#[derive(Default, Clone, Debug)]
pub struct Info { pub url: String, pub name: String, pub etag: String, pub modified: String, pub size: i64, pub resumable: bool }

/// Parses "bytes a-b/total". Total is -1 when the server sends '*'.
pub fn content_range(h: &str) -> Option<(i64, i64, i64)> {
    let h = h.trim(); if !h.get(..5)?.eq_ignore_ascii_case("bytes") { return None; } let (r, t) = h[5..].trim_matches([' ', '=']).split_once('/')?; let (a, b) = r.split_once('-')?;
    let num = |s: &str| { let s = s.trim(); if s.is_empty() || !s.bytes().all(|c| c.is_ascii_digit()) { None } else { s.parse::<i64>().ok() } };
    let (a, b, t) = (num(a)?, num(b)?, if t.trim() == "*" { -1 } else { num(t)? }); if b >= a && (t < 0 || b < t) { Some((a, b, t)) } else { None }
}
pub fn describe(r: &Response, url: &str) -> Result<Info, Error> {
    let mut i = Info { url: r.url.text(), etag: r.header("ETag").into(), modified: r.header("Last-Modified").into(), size: -1, ..Default::default() };
    if r.status == 206 { match content_range(r.header("Content-Range")) { Some((0, _, t)) => if t >= 0 { i.size = t; i.resumable = true; }, _ => return Err(Error::Fatal("The server sent an invalid partial response.".into())) } } else { i.size = r.length(); }
    i.name = name_from(r.header("Content-Disposition"), &i.url, url, r.header("Content-Type")); Ok(i)
}
/// First request of a download. Falls back to a plain GET when the server rejects the range (empty files).
pub fn open_first(r: &Request, stop: &Arc<Stop>) -> Result<Response, Error> {
    let mut r = r.clone(); r.range = Some((0, -1)); r.if_range.clear(); match get(&r, stop) { Err(Error::Status(416 | 501 | 400)) => { r.range = None; get(&r, stop) } x => x }
}

pub fn unescape(s: &str) -> String {
    let b = s.as_bytes(); let (mut o, mut i) = (Vec::with_capacity(b.len()), 0);
    while i < b.len() { if b[i] == b'%' { if let Some(v) = s.get(i + 1..i + 3).and_then(|h| u8::from_str_radix(h, 16).ok()) { o.push(v); i += 3; continue; } } o.push(b[i]); i += 1; } String::from_utf8_lossy(&o).into_owned()
}
pub fn name_from(disposition: &str, last: &str, url: &str, ctype: &str) -> String {
    let mut n = from_disposition(disposition);
    for u in [last, url] { if n.is_empty() { if let Some(u) = Url::parse(u) { n = unescape(u.path.split('?').next().unwrap_or("").rsplit('/').next().unwrap_or("")); } } }
    let mut n = safe_name(&n); if !n.contains('.') && ctype.to_ascii_lowercase().starts_with("text/html") { n += ".html"; } n
}
fn from_disposition(d: &str) -> String {
    // Header bytes arrive one per character; most servers actually send UTF-8.
    let d = if d.chars().all(|c| (c as u32) < 256) { String::from_utf8(d.chars().map(|c| c as u8).collect()).unwrap_or_else(|_| d.into()) } else { d.to_string() };
    let (mut plain, mut ext) = (String::new(), String::new()); let c: Vec<char> = d.chars().collect(); let mut i = 0;
    while i < c.len() {
        let (mut q, mut s) = (false, String::new());
        while i < c.len() && (q || c[i] != ';') { if c[i] == '"' { q = !q; i += 1; continue; } if q && c[i] == '\\' && matches!(c.get(i + 1), Some('"' | '\\')) { i += 1; } s.push(c[i]); i += 1; }
        i += 1; let Some((k, v)) = s.split_once('=') else { continue }; let v = v.trim();
        match k.trim().to_ascii_lowercase().as_str() { "filename" => plain = v.into(), "filename*" => { let p: Vec<&str> = v.splitn(3, '\'').collect(); if p.len() == 3 && p[0].eq_ignore_ascii_case("utf-8") { ext = unescape(p[2]); } } _ => {} }
    }
    if ext.is_empty() { plain } else { ext }
}
/// `clean_name`, and also defuses files that Windows acts on as soon as their folder is opened. They can leak the Windows login.
pub fn safe_name(n: &str) -> String {
    let n = clean_name(n); let e = n.rsplit_once('.').map_or(String::new(), |x| x.1.to_ascii_lowercase()); let bad = n.eq_ignore_ascii_case("desktop.ini") || e.starts_with('{') || ["lnk", "url", "scf", "local", "pif", "website", "library-ms", "search-ms", "searchconnector-ms", "settingcontent-ms", "appref-ms", "theme", "themepack", "deskthemepack"].contains(&e.as_str()); if bad { n + ".download" } else { n }
}
/// Makes a server-supplied name safe: no folders, reserved names, or characters Windows rejects.
pub fn clean_name(n: &str) -> String {
    let n = n.rsplit(['/', '\\']).next().unwrap_or("");
    let mut n: String = n.chars().filter(|c| !matches!(c, '\u{202a}'..='\u{202e}' | '\u{2066}'..='\u{2069}' | '\u{200b}' | '\u{200e}' | '\u{200f}' | '\u{61c}' | '\u{2060}' | '\u{feff}'))   // invisible characters and text-direction tricks that hide the real extension
        .map(|c| if c.is_control() || "<>:\"|?*".contains(c) { '_' } else { c }).collect::<String>().trim().trim_end_matches(['.', ' ']).into();
    while let Some(k) = n.find("    ") { let e = n[k..].find(|c| c != ' ').map_or(n.len(), |e| k + e); n.replace_range(k..e, " "); }   // long gaps push the extension out of sight
    if n.is_empty() { n = "download".into(); }
    let stem = n.split('.').next().unwrap_or("").trim_end().to_uppercase(); let port = stem.strip_prefix("COM").or(stem.strip_prefix("LPT")).is_some_and(|r| { let mut c = r.chars(); matches!((c.next(), c.next()), (Some('0'..='9' | '\u{b9}' | '\u{b2}' | '\u{b3}'), None)) });
    if port || matches!(stem.as_str(), "CON" | "PRN" | "AUX" | "NUL" | "CONIN$" | "CONOUT$") { n.insert(0, '_'); }
    if n.encode_utf16().count() > 150 { let ext = n.rfind('.').map(|k| n[k..].to_string()).filter(|e| e.chars().count() <= 20).unwrap_or_default(); let keep = 150 - ext.encode_utf16().count(); let mut s = String::new(); let mut k = 0; for c in n.chars() { k += c.len_utf16(); if k > keep { break; } s.push(c); } n = s.trim_end_matches(['.', ' ']).to_string() + &ext; } n
}
