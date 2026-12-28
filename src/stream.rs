//! Downloads a streaming video: fetches its pieces, joins them, and has FFmpeg combine sound and picture.
use crate::{config::Settings, engine::*, http::{inside, Error, Proxy, Request, Url, INSIDE}, media::{self, Part}, net, tube};
use std::{collections::HashMap, fs, io::{self, Write}, os::windows::process::CommandExt, path::{Path, PathBuf}, process::{Command, Stdio}, sync::{atomic::{AtomicUsize, Ordering::*}, Arc, Mutex}, time::Duration};

type Job = (PathBuf, Part);
fn ranges(url: &str, n: i64, step: i64) -> Vec<Part> { (0..(n + step - 1) / step).map(|k| Part { url: url.into(), range: Some((k * step, ((k + 1) * step).min(n) - 1)), key: None }).collect() }
/// A request for something a playlist names. One from the internet may not send PDM to this PC or the local network.
fn ask(d: &Data, c: &Settings, url: &str) -> Result<Request, Error> { let mut r = request(d, c, url); r.fence = true; let look = !matches!(r.proxy, Proxy::Named { .. }); let near = |u: &str| Url::parse(u).is_some_and(|u| inside(&u.host, look)); if near(url) && !near(&d.url) { return Err(Error::Fatal(INSIDE.into())); } Ok(r) }
impl Transfer {
    fn playlist(&self, d: &Data, c: &Settings, url: &str) -> Result<(String, String), Error> { let mut fails = 0; loop { match net::all(&ask(d, c, url)?, 32 << 20, &self.stop) { Ok((u, _, b)) => return Ok((u, String::from_utf8_lossy(&b).into_owned())), Err(e) => { fails += 1; if matches!(e, Error::Stopped | Error::Fatal(_)) || (400..500).contains(&e.code()) || fails > c.retries { return Err(e); } if !self.backoff(fails) { return Err(Error::Stopped); } } } } }
    /// Large single files are cut into ranges so several connections can share them.
    fn split(&self, d: &Data, c: &Settings, p: Part) -> Result<Vec<Part>, Error> { let mut r = ask(d, c, &p.url)?; r.range = Some((0, 0)); let x = crate::http::get(&r, &self.stop)?; let Some((_, _, n)) = crate::http::content_range(x.header("Content-Range")).filter(|x| x.2 > 0) else { return Ok(vec![p]) }; if n > 1 << 45 || crate::sys::free_space(&d.folder).is_some_and(|f| f < n as u64) { return Err(Error::Fatal("There isn't enough free space on this drive.".into())); } let step = (n / 20_000).max(8 << 20); Ok(ranges(&p.url, n, step)) }

    pub(crate) fn stream(self: &Arc<Self>, d: Data, c: &Settings) -> Result<(), Error> {
        let bad = |s: String| Error::Fatal(s); let (base, text) = self.playlist(&d, c, &d.url)?; let (mut video, mut audio) = (d.video.clone(), d.audio.clone()); if video.is_empty() && audio.is_empty() { let q = media::qualities(&d.kind, &text, &base).map_err(bad)?.remove(0); video = q.video; audio = q.audio; let mut m = self.item.get(); m.video = video.clone(); m.audio = audio.clone(); }
        let mut lists: Vec<Vec<Part>> = vec![]; if d.kind == "dash" { let mut t = media::tracks(&text, &base).map_err(bad)?; for id in [&video, &audio] { if !id.is_empty() { let k = t.iter().position(|t| t.id == *id).ok_or_else(|| Error::Fatal("The chosen quality is no longer available. Add the video again.".into()))?; lists.push(std::mem::take(&mut t[k].parts)); } } } else { for u in [&video, &audio] { if !u.is_empty() { let (b, t) = if *u == d.url { (base.clone(), text.clone()) } else { self.playlist(&d, c, u)? }; lists.push(media::hls_parts(&t, &b).map_err(bad)?); } } }
        let dir = self.item.pieces(&d); fs::create_dir_all(&dir)?; self.gather(&d, c, &dir, lists, -1, video.is_empty())
    }
    /// A YouTube video: yt-dlp says where it is, and says so again when its addresses expire on the way.
    pub(crate) fn tube(self: &Arc<Self>, mut d: Data, c: &Settings) -> Result<(), Error> {
        let bad = |s: String| Error::Fatal(s); let id = tube::id(&d.url).ok_or_else(|| Error::Fatal("That isn't the address of a YouTube video.".into()))?; let (mut tries, mut had) = (0, -1);
        loop {
            self.item.get().note = "Asking YouTube about this video...".into(); let r = tube::look(&self.eng.home, c, &id, &self.stop); self.item.get().note.clear(); if self.stop.stopped() { return Err(Error::Stopped); } let film = r.map_err(|e| bad(e.text))?; let forms = film.choose(&d.video, &d.audio).map_err(bad)?; let sound = forms[0].height == 0;
            if !d.name_fixed { let mut m = self.item.get(); m.file = crate::http::clean_name(&format!("{}.{}", film.title, if sound { "m4a" } else { "mp4" })); m.name_fixed = true; d.file = m.file.clone(); }
            // What is already here only fits the same forms, so anything else starts afresh.
            let dir = self.item.pieces(&d); let same = forms.iter().map(|f| format!("{} {}\n", f.id, f.size)).collect::<String>(); if fs::read_to_string(dir.join("forms")).map_or(true, |t| t != same) { let _ = fs::remove_dir_all(&dir); fs::create_dir_all(&dir)?; fs::write(dir.join("forms"), &same)?; }
            let mut q = d.clone(); q.agent = forms[0].agent.clone(); if self.eng.tube_near.load(Acquire) { q.url = forms[0].url.clone(); } let mut lists = vec![]; let whole: i64 = if forms.iter().all(|f| f.size > 0) { forms.iter().map(|f| f.size).sum() } else { -1 }; if whole > 0 && crate::sys::free_space(&d.folder).is_some_and(|f| f < whole as u64) { return Err(bad("There isn't enough free space on this drive.".into())); }
            let r = (|| { for f in &forms { lists.push(if f.list { let (b, t) = self.playlist(&q, c, &f.url)?; media::hls_parts(&t, &b).map_err(Error::Fatal)? } else if f.size > 0 { ranges(&f.url, f.size, (f.size / 200).clamp(1 << 20, 8 << 20).max(f.size / 20_000)) } else { vec![Part { url: f.url.clone(), range: None, key: None }] }); } self.gather(&q, c, &dir, std::mem::take(&mut lists), whole, sound) })();
            match r { Err(e) if e.code() == 403 && !self.stop.stopped() => { tube::forget(&id); let got = self.item.get().parts.0 as i64; if got > had { tries = 0; } had = got; tries += 1; if tries > 3 { return Err(bad("YouTube refused to send this video. Try again later.".into())); } if !self.backoff(tries) { return Err(Error::Stopped); } } r => return r }
        }
    }
    /// Fetches every piece that isn't here yet, then joins them. `whole` is the size of all of them, if it is known.
    fn gather(self: &Arc<Self>, d: &Data, c: &Settings, dir: &Path, lists: Vec<Vec<Part>>, whole: i64, sound: bool) -> Result<(), Error> {
        let mut jobs: Vec<Vec<Job>> = vec![]; for (t, l) in lists.into_iter().enumerate() { let l = if l.len() == 1 && l[0].range.is_none() && l[0].key.is_none() { self.split(d, c, l.into_iter().next().unwrap())? } else { l }; jobs.push(l.into_iter().enumerate().map(|(i, p)| (dir.join(format!("{t}-{i:06}")), p)).collect()); }
        let all: Vec<Job> = jobs.iter().flatten().cloned().collect(); let todo: Vec<Job> = all.iter().filter(|j| !j.0.exists()).cloned().collect(); let had: i64 = all.iter().filter_map(|j| fs::metadata(&j.0).ok()).map(|m| m.len() as i64).sum(); let n = c.connections.clamp(1, 32).min(todo.len() as u32) as usize;
        { let mut m = self.item.get(); m.size = whole; m.resumable = true; m.parts = ((all.len() - todo.len()) as u32, all.len() as u32); m.status = Status::Downloading; m.segments = (0..=n).map(|k| Segment { start: 0, pos: if k == 0 { had } else { 0 }, end: -1, reserved: 0, active: k > 0, doing: Doing::Connecting }).collect(); } self.eng.touch();
        let (next, keys) = (AtomicUsize::new(0), Mutex::new(HashMap::new())); let refused = Mutex::new(None); std::thread::scope(|s| for k in 1..=n { let (todo, next, keys, refused) = (&todo, &next, &keys, &refused); let _ = std::thread::Builder::new().stack_size(512 << 10).spawn_scoped(s, move || self.pieces(d, c, k, todo, next, keys, refused)); });
        if self.fatal.lock().unwrap().is_some() || self.stop.stopped() { return Err(Error::Stopped); } if let Some(e) = refused.into_inner().unwrap() { return Err(e); } if all.iter().any(|j| !j.0.exists()) { return Err(Error::Early); }
        for s in &mut self.item.get().segments { s.active = false; } self.join(d, c, dir, &jobs, sound)
    }

    fn pieces(&self, d: &Data, c: &Settings, k: usize, todo: &[Job], next: &AtomicUsize, keys: &Mutex<HashMap<String, Vec<u8>>>, refused: &Mutex<Option<Error>>) {
        while let Some((path, p)) = todo.get(next.fetch_add(1, AcqRel)) {
            let mut fails = 0;
            loop {
                if self.stop.stopped() || refused.lock().unwrap().is_some() { return; } let before = self.item.get().segments[k].pos; let e = match self.piece(d, c, k, path, p, keys) { Ok(()) => { self.item.get().parts.0 += 1; break; } Err(e) => e }; { let mut m = self.item.get(); m.segments[k].pos = before; if !matches!(e, Error::Stopped) { m.segments[k].doing = Doing::Retrying(e.explain()); } }
                fails += 1; if self.stop.stopped() || matches!(e, Error::Stopped) { return; }
                // YouTube refuses when an address has expired. The caller then gets a new one.
                if d.kind == tube::KIND && e.code() == 403 { if refused.lock().unwrap().is_some() || fails > 1 { refused.lock().unwrap().get_or_insert(e); return; } }
                if matches!(e, Error::Fatal(_) | Error::Io(_)) || fails > c.retries || matches!(e.code(), 401 | 404 | 410) || e.code() == 403 && fails > 3 { self.fatal.lock().unwrap().get_or_insert(e); self.stop.stop(); return; } if !self.backoff(fails) { return; }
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
        let done = match media::ffmpeg(&self.eng.home, &c.ffmpeg) {
            Some(ff) => { let mut found = None; for ext in if sound { ["m4a", "mka"] } else { ["mp4", "mkv"] } { let o = dir.join(format!("out.{ext}")); if self.convert(&ff, &raw, &o)? { m.file = format!("{stem}.{ext}"); found = Some(o); break; } } found.ok_or_else(|| Error::Fatal("FFmpeg couldn't join this video.".into()))? }
            None if raw.len() == 1 => { m.file = format!("{stem}.{}", if ts { "ts" } else if sound { "m4a" } else { "mp4" }); raw[0].clone() }
            None => return Err(Error::Fatal("This video's sound and picture come separately, and PDM couldn't unpack FFmpeg to join them. Check that there is free space, then press Resume.".into())),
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
