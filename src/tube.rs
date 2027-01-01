//! YouTube videos. yt-dlp, a separate program, finds out where a video's sound and picture are. PDM then downloads them itself, like any other video.
use crate::{browser::Json, config::Settings, http::{self, Stop, Url}, media::{program, Quality, LIVE, PROTECTED}, sys::*, update::fetch};
use std::{ffi::c_void, fs, io::Read, os::windows::{io::AsRawHandle, process::CommandExt}, path::{Path, PathBuf}, process::{Command, Stdio}, ptr::null, sync::{Arc, Mutex}, time::{Duration, Instant, SystemTime}};
use windows_sys::Win32::{Foundation::{CloseHandle, HANDLE}, System::JobObjects::*};

pub const KIND: &str = "youtube"; /** Asks for the best sound there is. */ pub const BEST: &str = "best"; /** The remembered choice for "sound only". */ pub const SOUND: &str = "sound";
pub const GITHUB: &str = "https://api.github.com/repos/"; const YTDLP: (&str, &str) = ("yt-dlp/yt-dlp", "yt-dlp.exe"); const DENO: (&str, &str) = ("denoland/deno", "deno-x86_64-pc-windows-msvc.zip");
pub const NEED: &str = "YouTube videos need yt-dlp. Add the video again to get it, or set its location in Options, More.";

/// The video an address is for, if it is one of YouTube's.
pub fn id(url: &str) -> Option<String> {
    let u = Url::parse(url).filter(|u| !u.ftp)?; let h = u.host.trim_end_matches('.'); let of = |s: &str| h == s || h.strip_suffix(s).is_some_and(|x| x.ends_with('.')); let (path, query) = u.path.split_once('?').unwrap_or((&u.path, "")); let mut p = path.split('/').filter(|s| !s.is_empty());
    let v = if of("youtu.be") { p.next()? } else if of("youtube.com") || of("youtube-nocookie.com") { match p.next()? { "watch" => query.split('&').find_map(|q| q.strip_prefix("v="))?, "shorts" | "embed" | "live" | "v" => p.next()?, _ => return None } } else { return None };
    (v.len() == 11 && !matches!(v, "videoseries" | "live_stream") && v.bytes().all(|c| c.is_ascii_alphanumeric() || c == b'-' || c == b'_')).then(|| v.to_string())
}
pub fn address(id: &str) -> String { format!("https://www.youtube.com/watch?v={id}") }
/// An address on YouTube that isn't a single video, such as a playlist or a channel.
pub fn other_page(url: &str) -> bool { id(url).is_none() && Url::parse(url).is_some_and(|u| ["youtube.com", "www.youtube.com", "m.youtube.com", "music.youtube.com", "youtu.be"].contains(&u.host.as_str())) }

// ---- the programs it needs --------------------------------------------------------------------
pub fn folder(home: &Path) -> PathBuf { home.join("tools") }
/// yt-dlp, and whether it is the copy PDM fetched and keeps up to date.
#[derive(Debug, PartialEq)] pub struct Tool { pub exe: PathBuf, pub own: bool }
/// Finds yt-dlp: the path from Options, PDM's own copy, next to PDM, or on the PATH.
pub fn find(home: &Path, set: &str) -> Option<Tool> { if !set.trim().is_empty() { return program(set, YTDLP.1).map(|exe| Tool { exe, own: false }); } let p = folder(home).join(YTDLP.1); if p.is_file() { return Some(Tool { exe: p, own: true }); } program("", YTDLP.1).map(|exe| Tool { exe, own: false }) }
/// What yt-dlp runs YouTube's scripts with: Deno, which keeps them away from files and the network, or else Node.js.
pub fn runtime(home: &Path) -> Option<String> { let p = folder(home).join("deno.exe"); if p.is_file() { return Some(format!("deno:{}", p.display())); } program("", "deno.exe").map(|p| format!("deno:{}", p.display())).or_else(|| program("", "node.exe").map(|p| format!("node:{}", p.display()))) }
pub fn ready(home: &Path, c: &Settings) -> bool { find(home, &c.ytdlp).is_some() && runtime(home).is_some() }

struct Asset { url: String, size: usize, sha: [u8; 32] }
/// Looks up a file of a project's latest release. GitHub names its size and SHA-256, which the download has to match.
fn asset(c: &Settings, from: &str, (repo, name): (&str, &str), stop: &Arc<Stop>) -> Result<Asset, String> {
    let bad = || format!("GitHub's answer about {name} wasn't one PDM can trust. Try again later."); let b = fetch(&format!("{from}{repo}/releases/latest"), c, 8 << 20, stop, |_| {})?; let j = Json::parse(&String::from_utf8_lossy(&b)).ok_or_else(bad)?; let Json::Arr(v) = j.get("assets") else { return Err(bad()) };
    let a = v.iter().find(|a| a.get("name").str() == name).ok_or_else(bad)?; let url = a.get("browser_download_url").str().to_string(); let h = a.get("digest").str().strip_prefix("sha256:").filter(|h| h.len() == 64 && h.bytes().all(|c| c.is_ascii_hexdigit())).ok_or_else(bad)?; if from == GITHUB && !url.starts_with(&format!("https://github.com/{repo}/releases/download/")) { return Err(bad()); }
    let mut sha = [0; 32]; for (i, b) in sha.iter_mut().enumerate() { *b = u8::from_str_radix(&h[2 * i..2 * i + 2], 16).map_err(|_| bad())?; } let size = a.get("size").num().filter(|n| (1.0..=250e6).contains(n)).ok_or_else(bad)? as usize; Ok(Asset { url, size, sha })
}
fn download(c: &Settings, a: &Asset, stop: &Arc<Stop>, mut seen: impl FnMut(usize)) -> Result<Vec<u8>, String> { let b = fetch(&a.url, c, a.size, stop, |n| seen(n * 100 / a.size))?; if b.len() != a.size || sha256(&b) != a.sha { return Err("The download arrived damaged, so it wasn't used. Try again.".into()); } Ok(b) }
/// Puts a new program in place of the old one, which may be running.
pub(crate) fn swap(new: &Path, to: &Path) -> std::io::Result<()> { let old = to.with_extension(format!("old-{}", &random_id()[..8])); if to.exists() { fs::rename(to, &old)?; } if let Err(e) = fs::rename(new, to) { let _ = fs::rename(&old, to); return Err(e); } let _ = fs::remove_file(old); Ok(()) }
fn sweep(dir: &Path) { for e in fs::read_dir(dir).into_iter().flatten().flatten() { let n = e.file_name().to_string_lossy().into_owned(); if ["yt-dlp.old-", "deno.old-", "ffmpeg.old-"].iter().any(|p| n.starts_with(p)) || (n.contains(".new-") || n.starts_with("new-")) && age(&e.path()) > DAY { let _ = fs::remove_dir_all(e.path()); let _ = fs::remove_file(e.path()); } } }
static ONE: Mutex<()> = Mutex::new(());   // one change to the tools at a time
/// Gets the latest yt-dlp unless PDM already has it. True if there is a new one.
pub fn get_ytdlp(home: &Path, c: &Settings, from: &str, stop: &Arc<Stop>, seen: impl FnMut(usize)) -> Result<bool, String> {
    let _g = ONE.lock().unwrap_or_else(|e| e.into_inner()); let e = |x: std::io::Error| format!("PDM couldn't save yt-dlp.\n{x}"); let d = folder(home); fs::create_dir_all(&d).map_err(e)?; sweep(&d); let to = d.join(YTDLP.1); let a = asset(c, from, YTDLP, stop)?; let _ = fs::write(d.join("checked"), ""); if fs::read(&to).is_ok_and(|b| b.len() == a.size && sha256(&b) == a.sha) { return Ok(false); }
    let b = download(c, &a, stop, seen)?; let new = d.join(format!("yt-dlp.new-{}", &random_id()[..8])); fs::write(&new, b).and_then(|_| swap(&new, &to)).map_err(e)?; Ok(true)
}
pub fn get_deno(home: &Path, c: &Settings, from: &str, stop: &Arc<Stop>, seen: impl FnMut(usize)) -> Result<(), String> {
    let _g = ONE.lock().unwrap_or_else(|e| e.into_inner()); let e = |x: std::io::Error| format!("PDM couldn't save Deno.\n{x}"); let a = asset(c, from, DENO, stop)?; let b = download(c, &a, stop, seen)?; let d = folder(home); let t = d.join(format!("new-{}", &random_id()[..8])); fs::create_dir_all(&t).map_err(e)?;
    let r = (|| { fs::write(t.join("deno.zip"), b).map_err(e)?; let ok = Command::new(windows_folder().join("System32").join("tar.exe")).args(["-xf", "deno.zip", "deno.exe"]).current_dir(&t).stdin(Stdio::null()).stdout(Stdio::null()).stderr(Stdio::null()).creation_flags(0x0800_0000).status().map_err(e)?.success(); let p = t.join("deno.exe"); if !ok || !p.is_file() { return Err("Windows couldn't unpack Deno.".into()); } swap(&p, &d.join("deno.exe")).map_err(e) })(); let _ = fs::remove_dir_all(&t); r
}
/// Gets whatever is missing for YouTube; `again` gets the latest yt-dlp even if there is one. `seen` hears which program and how much of it, in percent.
pub fn get_missing(home: &Path, c: &Settings, again: bool, stop: &Arc<Stop>, seen: impl Fn(&'static str, usize)) -> Result<(), String> {
    if again || find(home, &c.ytdlp).is_none() { get_ytdlp(home, c, GITHUB, stop, |p| seen("yt-dlp", p))?; } if runtime(home).is_none() { seen("Deno", 0); get_deno(home, c, GITHUB, stop, |p| seen("Deno", p))?; } Ok(())
}
fn age(p: &Path) -> Duration { fs::metadata(p).and_then(|m| m.modified()).ok().and_then(|t| SystemTime::now().duration_since(t).ok()).unwrap_or(Duration::MAX) }
const DAY: Duration = Duration::from_secs(86_400);
/// Keeps PDM's own copies fresh in the background, since YouTube changes often.
fn keep_fresh(home: &Path, c: &Settings) {
    let d = folder(home); if age(&d.join("checked")) < DAY * 3 { return; } let (h, c) = (home.to_path_buf(), c.clone());
    let _ = std::thread::Builder::new().name("yt-dlp update".into()).stack_size(512 << 10).spawn(move || { let s = Arc::default(); let deno = folder(&h).join("deno.exe"); if get_ytdlp(&h, &c, GITHUB, &s, |_| {}).is_ok() && deno.is_file() && age(&deno) > DAY * 90 { let _ = get_deno(&h, &c, GITHUB, &s, |_| {}); } });
}

// ---- asking it --------------------------------------------------------------------------------
#[derive(Clone, Debug, PartialEq)] pub struct Fail { pub text: String, /** A newer yt-dlp may fix it. */ pub stale: bool, /** The server that wants a login, and whether it refused one. */ pub ask: Option<(String, bool)> }
fn no(t: &str) -> Fail { Fail { text: t.into(), stale: false, ask: None } }
/// Ends a program and everything it started when dropped.
struct Job(HANDLE);
impl Job { fn of(p: &std::process::Child) -> Job { unsafe { let j = CreateJobObjectW(null(), null()); let mut i: JOBOBJECT_EXTENDED_LIMIT_INFORMATION = std::mem::zeroed(); i.BasicLimitInformation.LimitFlags = JOB_OBJECT_LIMIT_KILL_ON_JOB_CLOSE; SetInformationJobObject(j, JobObjectExtendedLimitInformation, &i as *const _ as *const c_void, size_of_val(&i) as u32); AssignProcessToJobObject(j, p.as_raw_handle() as HANDLE); Job(j) } } }
impl Drop for Job { fn drop(&mut self) { unsafe { CloseHandle(self.0); } } }

fn ask(home: &Path, c: &Settings, exe: &Path, id: &str, stop: &Stop) -> Result<Film, Fail> {
    let d = folder(home); let _ = fs::create_dir_all(&d); let mut k = Command::new(exe); k.current_dir(&d).args(["--ignore-config", "--no-playlist", "--no-progress", "--encoding", "utf-8", "--socket-timeout", "20", "--cache-dir"]).arg(d.join("cache")); if let Some(r) = runtime(home) { k.args(["--no-js-runtimes", "--js-runtimes", &r]); }
    match c.proxy_settings() { http::Proxy::Direct => { k.args(["--proxy", ""]); } http::Proxy::System => {} http::Proxy::Named { at, user, password } => { let e = |s: &str| s.bytes().map(|b| if b.is_ascii_alphanumeric() { (b as char).to_string() } else { format!("%{b:02X}") }).collect::<String>(); let at = at.trim_start_matches("http://"); let u = if user.is_empty() { format!("http://{at}") } else { format!("http://{}:{}@{at}", e(&user), e(&password)) }; for n in ["HTTP_PROXY", "HTTPS_PROXY"] { k.env(n, &u); } k.env_remove("NO_PROXY"); } }   // not on the command line, where other programs could read the password
    let mut p = k.args(["-J", "--", &address(id)]).stdin(Stdio::null()).stdout(Stdio::piped()).stderr(Stdio::piped()).creation_flags(0x0800_0000).spawn().map_err(|e| no(&format!("PDM couldn't start yt-dlp. {e}")))?; let job = Job::of(&p);
    fn drain(r: impl Read + Send + 'static) -> std::thread::JoinHandle<Vec<u8>> { std::thread::spawn(move || { let mut v = vec![]; let _ = r.take(64 << 20).read_to_end(&mut v); v }) } let (o, e) = (drain(p.stdout.take().unwrap()), drain(p.stderr.take().unwrap()));
    let t = Instant::now(); let ok = loop { match p.try_wait() { Ok(Some(s)) => break Ok(s.success()), Ok(None) => {} Err(e) => break Err(no(&e.to_string())) } if !stop.sleep(Duration::from_millis(60)) { break Err(no("Stopped.")); } if t.elapsed() > Duration::from_secs(120) { break Err(no("yt-dlp didn't answer in time. Try again.")); } };
    drop(job); let _ = p.wait(); let (o, e) = (o.join().unwrap_or_default(), e.join().unwrap_or_default()); if !ok? { return Err(explain(&String::from_utf8_lossy(&e))); } Film::read(&String::from_utf8_lossy(&o))
}
/// Turns yt-dlp's complaint into something a person can use.
pub fn explain(err: &str) -> Fail {
    let l = err.lines().rev().find_map(|l| l.trim().strip_prefix("ERROR:")).unwrap_or("").trim(); let l = if l.starts_with('[') { l.split_once(": ").map_or(l, |x| x.1) } else { l }; let has = |v: &[&str]| { let t = l.to_ascii_lowercase(); v.iter().any(|x| t.contains(x)) };
    if has(&["not a bot"]) { return no("YouTube wants this connection to sign in before it shows more videos. Wait a while, then try again."); } if has(&["confirm your age", "age-restricted", "inappropriate for some"]) { return no("This video is age-restricted and needs a YouTube sign-in, so PDM can't download it."); }
    if has(&["private video"]) { return no("This video is private, so PDM can't download it."); } if has(&["members-only", "join this channel", "requires payment", "youtube premium"]) { return no("This video is only for paying members, so PDM can't download it."); }
    if has(&["will begin", "premieres in", "is offline"]) { return no("This video hasn't started yet."); } if has(&["drm"]) { return no(PROTECTED); } if has(&["getaddrinfo", "timed out", "connection", "unreachable", "ssl"]) { return no("PDM couldn't reach YouTube. Check your internet connection, then try again."); }
    if has(&["video unavailable", "not available", "isn't available", "has been removed", "been terminated", "copyright", "does not exist"]) { let t = l.split(['.', '\n']).next().unwrap_or(l); return no(&format!("YouTube says: {t}.")); }
    let t: String = l.split(['.', ';']).next().unwrap_or("").chars().take(160).collect(); Fail { text: if t.is_empty() { "yt-dlp couldn't read this video.".into() } else { format!("yt-dlp couldn't read this video: {t}.") }, stale: true, ask: None }
}

static SEEN: Mutex<Vec<(String, Instant, Arc<Film>)>> = Mutex::new(vec![]);   // the addresses stay good for some hours
pub fn forget(id: &str) { SEEN.lock().unwrap().retain(|s| s.0 != id); }
/// What yt-dlp says about a video.
pub fn look(home: &Path, c: &Settings, id: &str, stop: &Arc<Stop>) -> Result<Arc<Film>, Fail> {
    { let mut v = SEEN.lock().unwrap(); v.retain(|s| s.1.elapsed() < Duration::from_secs(3 * 3600)); if let Some(s) = v.iter().find(|s| s.0 == id) { return Ok(s.2.clone()); } }
    let t = find(home, &c.ytdlp).ok_or_else(|| no(NEED))?; let mut r = ask(home, c, &t.exe, id, stop); if t.own { match &r { Err(e) if e.stale && age(&folder(home).join("checked")) > Duration::from_secs(1800) => if get_ytdlp(home, c, GITHUB, stop, |_| {}) == Ok(true) { r = ask(home, c, &t.exe, id, stop); }, Ok(_) => keep_fresh(home, c), _ => {} } }
    let f = Arc::new(r?); let mut v = SEEN.lock().unwrap(); if v.len() >= 20 { v.remove(0); } v.push((id.into(), Instant::now(), f.clone())); Ok(f)
}

// ---- what it says -----------------------------------------------------------------------------
/// One form in which YouTube has the sound, the picture, or both.
#[derive(Clone, Debug, PartialEq)] pub struct Form { pub id: String, pub url: String, pub agent: String, /** The height YouTube calls it by; 0 for sound. */ pub height: i64, pub fps: i64, /** Exact, or -1. */ pub size: i64, about: i64, rate: i64, pub sound: bool, /** Comes as a playlist of pieces. */ pub list: bool, codec: u8, hdr: bool, lang: i64, drc: bool }
#[derive(Debug)] pub struct Film { pub title: String, pub forms: Vec<Form> }
impl Film {
    pub fn read(json: &str) -> Result<Film, Fail> {
        let j = Json::parse(json.trim()).ok_or_else(|| Fail { text: "yt-dlp gave an answer PDM can't read.".into(), stale: true, ask: None })?; if matches!(j.get("live_status").str(), "is_live" | "is_upcoming" | "post_live") { return Err(no(LIVE)); } let mut locked = false; let mut forms = vec![]; let empty = vec![]; let v = if let Json::Arr(v) = j.get("formats") { v } else { &empty };
        for f in v {
            let s = |k| f.get(k).str(); let n = |k| f.get(k).num().unwrap_or(0.0).clamp(-1e15, 1e15) as i64; let list = match s("protocol") { "https" | "http" => false, "m3u8_native" | "m3u8" => true, _ => continue }; if f.get("has_drm") == &Json::Bool(true) { locked = true; continue; } if !http::is_web(s("url")) { continue; }
            let (vc, ac) = (s("vcodec"), s("acodec")); let picture = vc != "none" && n("height") > 0; let sound = ac != "none" && (vc == "none" || !ac.is_empty()); if !picture && !sound { continue; } let named: i64 = s("format_note").split_once('p').and_then(|x| x.0.parse().ok()).unwrap_or(0); let side = if n("width") > 0 { n("width").min(n("height")) } else { n("height") };
            let codec = if picture { if vc.starts_with("avc") { 0 } else if vc.starts_with("vp") { 1 } else if vc.starts_with("av01") { 2 } else { 3 } } else if ac.starts_with("mp4a") { 0 } else { 1 };
            forms.push(Form { id: s("format_id").into(), url: s("url").into(), agent: f.get("http_headers").get("User-Agent").str().into(), height: if !picture { 0 } else if named > 0 { named } else { side }, fps: n("fps"), size: if n("filesize") > 0 { n("filesize") } else { -1 }, about: n("filesize").max(n("filesize_approx")), rate: (f.get("tbr").num().unwrap_or(0.0) * 1000.0) as i64, sound, list, codec, hdr: !matches!(s("dynamic_range"), "" | "SDR"), lang: n("language_preference"), drc: s("format_id").contains("-drc") });
        }
        if forms.is_empty() { return Err(if locked { no(PROTECTED) } else { Fail { text: "YouTube didn't offer this video in a form PDM can download.".into(), stale: true, ask: None } }); } let t = j.get("title").str().replace(['/', '\\'], "_"); Ok(Film { title: http::clean_name(if t.trim().is_empty() { "YouTube video" } else { &t }), forms })
    }
    fn sound(&self) -> Option<&Form> { self.forms.iter().filter(|f| f.height == 0).min_by_key(|f| (f.list, -f.lang, f.drc, f.codec, -f.rate)) }
    /// The best form of one height. MP4's own H.264 plays everywhere; `av1` asks for the smaller, newer kind.
    fn picture(&self, height: i64, av1: bool) -> Option<&Form> { let alone = self.sound().is_none(); self.forms.iter().filter(|f| f.height == height && (!alone || f.sound)).min_by_key(|f| (f.list, f.hdr, av1 != (f.codec == 2), -f.fps, f.codec, f.sound, -f.rate)) }
    /// The forms to download for a choice: a height such as "1080" or "1080 av1", or only the sound. Without that height, the nearest one below it.
    pub fn choose(&self, video: &str, audio: &str) -> Result<Vec<&Form>, String> {
        let none = || "YouTube didn't offer this video in a form PDM can download.".to_string(); if video.is_empty() && !audio.is_empty() { return self.sound().map(|s| vec![s]).ok_or_else(|| "This video's sound can't be downloaded by itself. Choose a picture quality.".into()); }
        let (h, av1) = video.split_once(' ').map_or((video, false), |x| (x.0, x.1 == "av1")); let want = h.parse().unwrap_or(1080); let all = || self.forms.iter().map(|f| f.height).filter(|h| *h > 0); let h = all().filter(|h| *h <= want).max().or_else(|| all().min()).ok_or_else(none)?; let p = self.picture(h, av1).ok_or_else(none)?; if p.sound { return Ok(vec![p]); } Ok(vec![p, self.sound().ok_or_else(none)?])
    }
    /// The qualities on offer, best first.
    pub fn qualities(&self) -> Vec<Quality> {
        let mut hs: Vec<i64> = self.forms.iter().map(|f| f.height).filter(|h| *h > 0).collect(); hs.sort_by_key(|h| -h); hs.dedup(); let mut v = vec![];
        let mut add = |video: String, audio: &str, extra: &str| { let Ok(f) = self.choose(&video, audio) else { return }; let n: i64 = f.iter().map(|f| f.about).sum(); let known = f.iter().all(|f| f.about > 0); let what = if f[0].height == 0 { "Sound only".into() } else { format!("{}p{}{}", f[0].height, if f[0].fps > 30 { f[0].fps.to_string() } else { String::new() }, if f[0].hdr { " HDR" } else { "" }) }; v.push(Quality { label: format!("{what}{extra}{}", if known { format!(" (about {})", crate::app::size(n)) } else { String::new() }), video, audio: if f.len() > 1 || f[0].height == 0 { BEST.into() } else { String::new() }, rate: f.iter().map(|f| f.rate).sum(), height: f[0].height }); };
        for h in hs { add(h.to_string(), "", ""); if h >= 1080 && self.picture(h, false).is_some_and(|f| f.codec != 2) && self.picture(h, true).is_some_and(|f| f.codec == 2 && !f.list) { add(format!("{h} av1"), "", " AV1, smaller"); } } add(String::new(), BEST, ""); v
    }
}
/// The choice in a list that is closest to the one remembered from last time.
pub fn usual(q: &[Quality], last: &str) -> usize { if last == SOUND { return q.iter().position(|q| q.video.is_empty()).unwrap_or(0); } if let Some(k) = q.iter().position(|q| q.video == last) { return k; } let want: i64 = last.split(' ').next().and_then(|h| h.parse().ok()).unwrap_or(1080); q.iter().position(|q| q.height > 0 && q.height <= want).unwrap_or(0) }
