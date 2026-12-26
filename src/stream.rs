//! Downloads a streaming video: fetches its pieces, joins them, and has FFmpeg combine sound and picture.
use crate::{config::Settings, engine::*, http::{inside, Error, Proxy, Request, Url, INSIDE}, media::{self, Part}, net};
use std::{collections::HashMap, fs, io::{self, Write}, os::windows::process::CommandExt, path::{Path, PathBuf}, process::{Command, Stdio}, sync::{atomic::{AtomicUsize, Ordering::*}, Arc, Mutex}, time::Duration};

type Job = (PathBuf, Part);
/// A request for something a playlist names. One from the internet may not send PDM to this PC or the local network.
fn ask(d: &Data, c: &Settings, url: &str) -> Result<Request, Error> { let mut r = request(d, c, url); r.fence = true; let look = !matches!(r.proxy, Proxy::Named { .. }); let near = |u: &str| Url::parse(u).is_some_and(|u| inside(&u.host, look)); if near(url) && !near(&d.url) { return Err(Error::Fatal(INSIDE.into())); } Ok(r) }
impl Transfer {
    fn playlist(&self, d: &Data, c: &Settings, url: &str) -> Result<(String, String), Error> { let mut fails = 0; loop { match net::all(&ask(d, c, url)?, 32 << 20, &self.stop) { Ok((u, _, b)) => return Ok((u, String::from_utf8_lossy(&b).into_owned())), Err(e) => { fails += 1; if matches!(e, Error::Stopped | Error::Fatal(_)) || (400..500).contains(&e.code()) || fails > c.retries { return Err(e); } if !self.backoff(fails) { return Err(Error::Stopped); } } } } }
    /// Large single files are cut into ranges so several connections can share them.
    fn split(&self, d: &Data, c: &Settings, p: Part) -> Result<Vec<Part>, Error> { let mut r = ask(d, c, &p.url)?; r.range = Some((0, 0)); let x = crate::http::get(&r, &self.stop)?; let Some((_, _, n)) = crate::http::content_range(x.header("Content-Range")).filter(|x| x.2 > 0) else { return Ok(vec![p]) }; if n > 1 << 45 || crate::sys::free_space(&d.folder).is_some_and(|f| f < n as u64) { return Err(Error::Fatal("There isn't enough free space on this drive.".into())); } let step = (n / 20_000).max(8 << 20); Ok((0..(n + step - 1) / step).map(|k| Part { url: p.url.clone(), range: Some((k * step, ((k + 1) * step).min(n) - 1)), key: None }).collect()) }

    pub(crate) fn stream(self: &Arc<Self>, d: Data, c: &Settings) -> Result<(), Error> {
        let bad = |s: String| Error::Fatal(s); let (base, text) = self.playlist(&d, c, &d.url)?; let (mut video, mut audio) = (d.video.clone(), d.audio.clone()); if video.is_empty() && audio.is_empty() { let q = media::qualities(&d.kind, &text, &base).map_err(bad)?.remove(0); video = q.video; audio = q.audio; let mut m = self.item.get(); m.video = video.clone(); m.audio = audio.clone(); }
        let mut lists: Vec<Vec<Part>> = vec![]; if d.kind == "dash" { let mut t = media::tracks(&text, &base).map_err(bad)?; for id in [&video, &audio] { if !id.is_empty() { let k = t.iter().position(|t| t.id == *id).ok_or_else(|| Error::Fatal("The chosen quality is no longer available. Add the video again.".into()))?; lists.push(std::mem::take(&mut t[k].parts)); } } } else { for u in [&video, &audio] { if !u.is_empty() { let (b, t) = if *u == d.url { (base.clone(), text.clone()) } else { self.playlist(&d, c, u)? }; lists.push(media::hls_parts(&t, &b).map_err(bad)?); } } }
        let dir = self.item.pieces(&d); fs::create_dir_all(&dir)?; let mut jobs: Vec<Vec<Job>> = vec![]; for (t, l) in lists.into_iter().enumerate() { let l = if l.len() == 1 && l[0].range.is_none() && l[0].key.is_none() { self.split(&d, c, l.into_iter().next().unwrap())? } else { l }; jobs.push(l.into_iter().enumerate().map(|(i, p)| (dir.join(format!("{t}-{i:06}")), p)).collect()); }
        let all: Vec<Job> = jobs.iter().flatten().cloned().collect(); let todo: Vec<Job> = all.iter().filter(|j| !j.0.exists()).cloned().collect(); let had: i64 = all.iter().filter_map(|j| fs::metadata(&j.0).ok()).map(|m| m.len() as i64).sum(); let n = c.connections.clamp(1, 32).min(todo.len() as u32) as usize;
        { let mut m = self.item.get(); m.size = -1; m.resumable = true; m.parts = ((all.len() - todo.len()) as u32, all.len() as u32); m.status = Status::Downloading; m.segments = (0..=n).map(|k| Segment { start: 0, pos: if k == 0 { had } else { 0 }, end: -1, reserved: 0, active: k > 0, doing: Doing::Connecting }).collect(); } self.eng.touch();
        let (next, keys) = (AtomicUsize::new(0), Mutex::new(HashMap::new())); std::thread::scope(|s| for k in 1..=n { let (d, todo, next, keys) = (&d, &todo, &next, &keys); let _ = std::thread::Builder::new().stack_size(512 << 10).spawn_scoped(s, move || self.pieces(d, c, k, todo, next, keys)); });
        if self.fatal.lock().unwrap().is_some() || self.stop.stopped() { return Err(Error::Stopped); } if all.iter().any(|j| !j.0.exists()) { return Err(Error::Early); }
        for s in &mut self.item.get().segments { s.active = false; } self.join(&d, c, &dir, &jobs, video.is_empty())
    }

    fn pieces(&self, d: &Data, c: &Settings, k: usize, todo: &[Job], next: &AtomicUsize, keys: &Mutex<HashMap<String, Vec<u8>>>) {
        while let Some((path, p)) = todo.get(next.fetch_add(1, AcqRel)) {
            let mut fails = 0;
            loop {
                if self.stop.stopped() { return; } let before = self.item.get().segments[k].pos; let e = match self.piece(d, c, k, path, p, keys) { Ok(()) => { self.item.get().parts.0 += 1; break; } Err(e) => e }; { let mut m = self.item.get(); m.segments[k].pos = before; if !matches!(e, Error::Stopped) { m.segments[k].doing = Doing::Retrying(e.explain()); } }
                fails += 1; if self.stop.stopped() || matches!(e, Error::Stopped) { return; } if matches!(e, Error::Fatal(_) | Error::Io(_)) || fails > c.retries || matches!(e.code(), 401 | 404 | 410) || e.code() == 403 && fails > 3 { self.fatal.lock().unwrap().get_or_insert(e); self.stop.stop(); return; } if !self.backoff(fails) { return; }
            }
        }
        let mut m = self.item.get(); m.segments[k].active = false; m.segments[k].doing = Doing::Done;
    }
    fn piece(&self, d: &Data, c: &Settings, k: usize, path: &Path, p: &Part, keys: &Mutex<HashMap<String, Vec<u8>>>) -> Result<(), Error> {
        let mut r = ask(d, c, &p.url)?; r.range = p.range; let mut b = net::part(&r, -1, &self.stop)?; self.item.get().segments[k].doing = Doing::Receiving; let tmp = path.with_extension("tmp"); let mut f = fs::File::create(&tmp)?; let mut whole = vec![]; let mut n = 0i64; let want = p.range.map(|r| r.1 - r.0 + 1);
        loop { let lim = self.eng.rate_for(&self.item); if lim > 0 { b.cap(lim as usize / 64); } let x = b.read()?; if x.is_empty() { break; } if p.key.is_some() { whole.extend(x); if whole.len() > 128 << 20 { return Err(Error::Fatal("A piece of this video is too large.".into())); } } else { f.write_all(x)?; } let len = x.len(); n += len as i64; self.item.get().segments[k].pos += len as i64; self.eng.charge(&self.item, len, &self.stop); }
        if n == 0 || want.is_some_and(|w| w != n) { return Err(Error::Early); }
        if let Some((u, iv)) = &p.key { let have = keys.lock().unwrap().get(u).cloned(); let key = match have { Some(k) => k, None => { let v = net::all(&ask(d, c, u)?, 4096, &self.stop)?.2; keys.lock().unwrap().insert(u.clone(), v.clone()); v } }; let o = media::decrypt(&whole, &key, iv).ok_or_else(|| Error::Fatal("PDM couldn't unscramble this video.".into()))?; f.write_all(&o)?; }
        drop(f); fs::rename(&tmp, path)?; Ok(())
    }

    fn join(&self, d: &Data, c: &Settings, dir: &Path, jobs: &[Vec<Job>], sound: bool) -> Result<(), Error> {
        let mut raw = vec![]; for (t, j) in jobs.iter().enumerate() { let p = dir.join(format!("track{t}")); let mut o = io::BufWriter::with_capacity(1 << 20, fs::File::create(&p)?); for (f, _) in j { if self.stop.stopped() { return Err(Error::Stopped); } io::copy(&mut fs::File::open(f)?, &mut o)?; } o.flush()?; raw.push(p); }
        let mut head = [0u8; 12]; { use io::Read; let _ = fs::File::open(&raw[0])?.read(&mut head); } let ts = head[0] == 0x47; let stem = d.file.rsplit_once('.').map_or(d.file.as_str(), |x| x.0).to_string(); let mut m = d.clone();
        let done = match media::ffmpeg(&c.ffmpeg) {
            Some(ff) => { let mut found = None; for ext in if sound { ["m4a", "mka"] } else { ["mp4", "mkv"] } { let o = dir.join(format!("out.{ext}")); if self.convert(&ff, &raw, &o)? { m.file = format!("{stem}.{ext}"); found = Some(o); break; } } found.ok_or_else(|| Error::Fatal("FFmpeg couldn't join this video.".into()))? }
            None if raw.len() == 1 => { m.file = format!("{stem}.{}", if ts { "ts" } else if sound { "m4a" } else { "mp4" }); raw[0].clone() }
            None => return Err(Error::Fatal("This video's sound and picture come separately. Install FFmpeg or set its location in Options, then press Resume.".into())),
        };
        let n = fs::metadata(&done)?.len() as i64; fs::File::options().write(true).open(&done)?.sync_all()?; self.place(&m, &done)?; let mut x = self.item.get(); x.size = n; drop(x); let _ = fs::remove_dir_all(dir); Ok(())
    }
    fn convert(&self, ff: &Path, raw: &[PathBuf], out: &Path) -> Result<bool, Error> {
        let mut k = Command::new(ff); k.args(["-y", "-nostdin", "-loglevel", "error"]); // The pieces come from a website, so FFmpeg may only treat them as sound or picture, never as a list of other files or addresses.
        for p in raw { k.args(["-protocol_whitelist", "file", "-format_whitelist", "mov,mp4,mpegts,matroska,webm,aac,mp3,ac3,eac3,flac,ogg", "-i"]).arg(p); } for i in 0..raw.len() { k.arg("-map").arg(i.to_string()); } k.args(["-dn", "-sn", "-c", "copy"]); if out.extension().is_some_and(|e| e == "mp4" || e == "m4a") { k.args(["-movflags", "+faststart"]); } let _ = fs::remove_file(out);
        let mut p = k.arg(out).stdin(Stdio::null()).stdout(Stdio::null()).stderr(Stdio::null()).creation_flags(0x0800_0000).spawn().map_err(|_| Error::Fatal("PDM couldn't start FFmpeg. Check its location in Options.".into()))?;
        loop { if let Some(s) = p.try_wait()? { return Ok(s.success() && fs::metadata(out).is_ok_and(|m| m.len() > 0)); } if !self.stop.sleep(Duration::from_millis(80)) { let _ = p.kill(); let _ = p.wait(); return Err(Error::Stopped); } }
    }
}
