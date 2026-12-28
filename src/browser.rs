//! Browser capture. The extension talks to PDM.exe over native messaging (stdin/stdout), and that short-lived process passes
//! the download to the running app through a pipe only this Windows user can open. No network port is involved.
use crate::{engine::Data, http, tube, sys::*, xml::Node};
use std::{ffi::c_void, fs, io::{self, Read, Write}, os::windows::io::FromRawHandle, path::{Path, PathBuf}, ptr::{null, null_mut}, time::{Duration, Instant}};
use windows_sys::Win32::{Foundation::*, Security::{Authorization::*, *}, Storage::FileSystem::*, System::{Pipes::*, Registry::*, Threading::*}, UI::WindowsAndMessaging::AllowSetForegroundWindow};

pub const HOST: &str = "app.pdm.host"; pub const EXTENSION: &str = "kdpibnddoomcfcdjlhljkehdlgcdppgi";
/// Ids of the extension in the browsers' stores, once it is listed there.
pub const CHROME_STORE: &str = ""; pub const EDGE_STORE: &str = "";
fn origins() -> Vec<String> { [EXTENSION, CHROME_STORE, EDGE_STORE].iter().filter(|i| !i.is_empty()).map(|i| format!("chrome-extension://{i}/")).collect() }
/// The extension's id in Firefox, which names it in its own way, and the extension itself, signed by Mozilla. Empty until it has been signed.
pub const FIREFOX: &str = "{8b1a5487-f4cf-4757-967a-3b872c64b9d9}"; pub static XPI: &[u8] = include_bytes!("../firefox/pdm.xpi"); const FOX: &str = r"Software\Mozilla\NativeMessagingHosts\";
/// Whether Firefox started this process for our extension: it passes the path of the file that describes PDM, and the extension's id.
pub fn from_firefox(a: &[String]) -> bool { a.len() >= 2 && a[1] == FIREFOX && Path::new(&a[0]).file_name().is_some_and(|n| n == FOX_FILE) } pub const FOX_FILE: &str = "app.pdm.host.firefox.json";
/// Whether a browser started this process for our extension.
pub fn ours(origin: &str) -> bool { origins().iter().any(|o| o == origin) }
// Brave, Vivaldi, Opera and other Chromium browsers read Chrome's key.
const KEYS: [&str; 3] = [r"Software\Google\Chrome\NativeMessagingHosts\", r"Software\Microsoft\Edge\NativeMessagingHosts\", r"Software\Chromium\NativeMessagingHosts\"];
macro_rules! ext { ($($f:literal),*) => { [$(($f, include_bytes!(concat!("../extension/", $f)).as_slice())),*] } }
static FILES: [(&str, &[u8]); 9] = ext!("manifest.json", "background.js", "content.js", "popup.html", "popup.js", "icon16.png", "icon32.png", "icon48.png", "icon128.png");

pub fn exe() -> PathBuf { std::env::current_exe().unwrap_or_default() }
pub fn extension_folder(home: &Path) -> PathBuf { home.join("extension") }
fn host_file(home: &Path) -> PathBuf { home.join(format!("{HOST}.json")) }
fn describe(who: &str, ids: &[String]) -> String { format!("{{\r\n  \"name\": \"{HOST}\",\r\n  \"description\": \"PDM\",\r\n  \"path\": \"{}\",\r\n  \"type\": \"stdio\",\r\n  \"{who}\": [ {} ]\r\n}}\r\n", exe().display().to_string().replace('\\', "\\\\"), ids.iter().map(|o| format!("\"{o}\"")).collect::<Vec<_>>().join(", ")) }
fn host_json() -> String { describe("allowed_origins", &origins()) } fn fox_json() -> String { describe("allowed_extensions", &[FIREFOX.into()]) }

fn registered(key: &str, name: &str) -> Option<String> { let mut b = [0u16; 1024]; let mut n = 2048u32; if unsafe { RegGetValueW(HKEY_CURRENT_USER, w(&format!("{key}{name}")).as_ptr(), null(), RRF_RT_REG_SZ, null_mut(), b.as_mut_ptr() as *mut c_void, &mut n) == 0 } { Some(from_w(&b)) } else { None } }
pub fn connected(home: &Path) -> bool { let f = host_file(home); registered(KEYS[0], HOST).is_some_and(|r| r.eq_ignore_ascii_case(&f.display().to_string())) && f.exists() }
pub fn connect(home: &Path) -> io::Result<()> {
    let d = extension_folder(home); fs::create_dir_all(&d)?; for (n, b) in FILES { fs::write(d.join(n), b)?; }
    fs::write(host_file(home), host_json())?; let f = home.join(FOX_FILE); fs::write(&f, fox_json())?; let (v, x) = (w(&host_file(home).display().to_string()), w(&f.display().to_string())); for (k, v) in KEYS.iter().map(|k| (*k, &v)).chain([(FOX, &x)]) { let e = unsafe { RegSetKeyValueW(HKEY_CURRENT_USER, w(&format!("{k}{HOST}")).as_ptr(), null(), REG_SZ, v.as_ptr() as *const c_void, v.len() as u32 * 2) }; if e != 0 { return Err(io::Error::from_raw_os_error(e as i32)); } } Ok(())
}
pub fn disconnect() { for k in KEYS.iter().chain([&FOX]) { unsafe { RegDeleteKeyW(HKEY_CURRENT_USER, w(&format!("{k}{HOST}")).as_ptr()); } } }
/// Keeps the connection working after PDM.exe is moved or updated.
pub fn refresh(home: &Path) {
    if !connected(home) { return; } let fox = home.join(FOX_FILE); let same = fs::read_to_string(host_file(home)).is_ok_and(|t| t == host_json()) && fs::read_to_string(&fox).is_ok_and(|t| t == fox_json()) && registered(FOX, HOST).is_some_and(|r| r.eq_ignore_ascii_case(&fox.display().to_string())) && FILES.iter().all(|(n, b)| fs::read(extension_folder(home).join(n)).is_ok_and(|x| x == *b)); if !same { let _ = connect(home); }
}
// ---- pipe -------------------------------------------------------------------------------------
/// Name shared by the mutex and pipe of one user and settings folder.
pub fn instance(home: &Path) -> String { let u = std::env::var("USERNAME").unwrap_or_default(); let h = sha256(format!("{u}|{}", home.display().to_string().to_lowercase()).as_bytes()); format!("PDM.{}", h[..12].iter().map(|b| format!("{b:02X}")).collect::<String>()) }
pub fn claim(id: &str) -> Option<HANDLE> { unsafe { let h = CreateMutexW(null(), 1, w(&format!("Local\\{id}")).as_ptr()); if h.is_null() || GetLastError() == ERROR_ALREADY_EXISTS { if !h.is_null() { CloseHandle(h); } None } else { Some(h) } } }
fn running(id: &str) -> bool { unsafe { let h = OpenMutexW(SYNCHRONIZATION_SYNCHRONIZE, 0, w(&format!("Local\\{id}")).as_ptr()); if h.is_null() { false } else { CloseHandle(h); true } } }
pub fn image(pid: u32) -> Option<String> { unsafe { let p = OpenProcess(PROCESS_QUERY_LIMITED_INFORMATION, 0, pid); if p.is_null() { return None; } let mut b = [0u16; 2048]; let mut n = 2048; let ok = QueryFullProcessImageNameW(p, 0, b.as_mut_ptr(), &mut n); CloseHandle(p); if ok != 0 { Some(from_w(&b)) } else { None } } }

/// Sends text to the running copy. False when none answers or it refuses.
pub fn deliver(id: &str, text: &str, limit: Duration) -> bool {
    let name = w(&format!(r"\\.\pipe\{id}")); let end = Instant::now() + limit;
    unsafe {
        let h = loop { let h = CreateFileW(name.as_ptr(), GENERIC_READ | GENERIC_WRITE, 0, null(), OPEN_EXISTING, SECURITY_SQOS_PRESENT | SECURITY_IDENTIFICATION, null_mut()); if h != INVALID_HANDLE_VALUE { break h; } if Instant::now() >= end { return false; } if GetLastError() == ERROR_PIPE_BUSY { WaitNamedPipeW(name.as_ptr(), 200); } else { std::thread::sleep(Duration::from_millis(25)); } };
        let mut f = fs::File::from_raw_handle(h); let mut pid = 0; if GetNamedPipeServerProcessId(h, &mut pid) == 0 { return false; }
        // The message can hold login cookies, so make sure the other end really is PDM.
        if !image(pid).is_some_and(|i| image(std::process::id()).is_some_and(|m| m.eq_ignore_ascii_case(&i))) { return false; } AllowSetForegroundWindow(pid);
        let mut b = (text.len() as u32).to_le_bytes().to_vec(); b.extend(text.as_bytes()); let mut a = [0]; f.write_all(&b).is_ok() && f.read_exact(&mut a).is_ok() && a[0] == 1
    }
}
/// Answers other copies and the browser helper, on its own thread. The handler says whether a message was accepted.
pub fn listen(id: &str, handler: impl Fn(String) -> bool + Send + 'static) {
    let name = format!(r"\\.\pipe\{id}");
    let _ = std::thread::Builder::new().name("pipe".into()).stack_size(256 << 10).spawn(move || unsafe {
        let Some(sid) = user_sid() else { return }; let mut sd = null_mut(); if ConvertStringSecurityDescriptorToSecurityDescriptorW(w(&format!("D:P(A;;GA;;;{sid})")).as_ptr(), SDDL_REVISION_1, &mut sd, null_mut()) == 0 { return; }
        let sa = SECURITY_ATTRIBUTES { nLength: size_of::<SECURITY_ATTRIBUTES>() as u32, lpSecurityDescriptor: sd, bInheritHandle: 0 };
        let h = CreateNamedPipeW(w(&name).as_ptr(), PIPE_ACCESS_DUPLEX | FILE_FLAG_FIRST_PIPE_INSTANCE, PIPE_TYPE_BYTE | PIPE_REJECT_REMOTE_CLIENTS, 1, 4096, 65536, 0, &sa); if h == INVALID_HANDLE_VALUE { return; } let mut f = fs::File::from_raw_handle(h);
        loop {
            if ConnectNamedPipe(h, null_mut()) == 0 && GetLastError() != ERROR_PIPE_CONNECTED { std::thread::sleep(Duration::from_millis(500)); continue; }
            let mut n = [0; 4]; if f.read_exact(&mut n).is_ok() { let n = u32::from_le_bytes(n) as usize; let mut b = vec![]; let ok = n <= 4 << 20 && { b.resize(n, 0); f.read_exact(&mut b).is_ok() } && String::from_utf8(b).is_ok_and(&handler); if f.write_all(&[ok as u8]).is_ok() { FlushFileBuffers(h); } } DisconnectNamedPipe(h);
        }
    });
}
unsafe fn user_sid() -> Option<String> {
    let mut t = null_mut(); if OpenProcessToken(GetCurrentProcess(), TOKEN_QUERY, &mut t) == 0 { return None; } let mut b = [0u64; 32]; let mut n = 0; let ok = GetTokenInformation(t, TokenUser, b.as_mut_ptr() as *mut c_void, 256, &mut n); CloseHandle(t); if ok == 0 { return None; }
    let mut p = null_mut(); if ConvertSidToStringSidW((*(b.as_ptr() as *const TOKEN_USER)).User.Sid, &mut p) == 0 { return None; } let k = (0..).take_while(|&i| *p.add(i) != 0).count(); let s = String::from_utf16_lossy(std::slice::from_raw_parts(p, k)); LocalFree(p as *mut c_void); Some(s)
}

/// What a browser can send.
#[derive(Clone)] pub enum Offer { File(Data), Video(Data), Links(Vec<crate::grab::Link>, Data), /** A magnet link, or the path of a .torrent file. */ Torrent(String) }
pub fn parse(xml: &str) -> Option<Offer> {
    let x = Node::parse(xml)?; let r = x.attr("ref"); let mut d = Data { url: x.attr("url").into(), captured: true, size: x.attr("size").parse().ok().filter(|n| *n > 0).unwrap_or(-1), ..Default::default() };
    if http::is_web(r) { d.referer = r.into(); } d.agent = x.attr("ua").chars().filter(|c| (' '..='~').contains(c)).take(500).collect(); if !x.attr("name").is_empty() { d.file = http::safe_name(x.attr("name")); }
    d.cookies = x.kids.iter().filter(|k| k.name == "c").map(|k| k.text.replace(['\r', '\n'], "") + "\n").collect();
    match x.name.as_str() {
        "capture" if crate::bt::is_magnet(&d.url) => Some(Offer::Torrent(d.url)), "capture" if http::is_web(&d.url) => Some(Offer::File(d)), "video" if http::is_web(&d.url) => { d.kind = match x.attr("kind") { "hls" => "hls", "dash" => "dash", tube::KIND if tube::id(&d.url).is_some() => tube::KIND, _ => "" }.into(); Some(if d.kind.is_empty() { Offer::File(d) } else { Offer::Video(d) }) }
        "links" => { d.url.clear(); d.size = -1; d.file.clear(); let v: Vec<_> = x.kids.iter().filter(|k| k.name == "l" && http::is_url(k.attr("url"))).take(20_000).map(|k| crate::grab::Link::new(k.attr("url"), k.attr("text"), r)).collect(); if v.is_empty() { None } else { Some(Offer::Links(v, d)) } } _ => None,
    }
}

// ---- native messaging -------------------------------------------------------------------------
#[derive(Debug, PartialEq)] pub enum Json { Null, Bool(bool), Num(f64), Str(String), Arr(Vec<Json>), Obj(Vec<(String, Json)>) }
impl Json {
    pub fn parse(s: &str) -> Option<Json> { let b = s.as_bytes(); let mut i = 0; let v = Self::value(b, &mut i, 0)?; ws(b, &mut i); if i == b.len() { Some(v) } else { None } }
    pub fn get(&self, k: &str) -> &Json { if let Json::Obj(o) = self { o.iter().find(|x| x.0 == k).map_or(&Json::Null, |x| &x.1) } else { &Json::Null } }
    pub fn num(&self) -> Option<f64> { if let Json::Num(n) = self { Some(*n) } else { None } }
    pub fn str(&self) -> &str { if let Json::Str(s) = self { s } else { "" } }
    fn value(b: &[u8], i: &mut usize, depth: usize) -> Option<Json> {
        if depth > 20 { return None; } ws(b, i);
        match *b.get(*i)? {
            b'"' => Self::string(b, i).map(Json::Str),
            b'[' => { *i += 1; let mut v = vec![]; ws(b, i); if b.get(*i) == Some(&b']') { *i += 1; return Some(Json::Arr(v)); } loop { v.push(Self::value(b, i, depth + 1)?); ws(b, i); *i += 1; match b.get(*i - 1)? { b',' => {} b']' => return Some(Json::Arr(v)), _ => return None } } }
            b'{' => { *i += 1; let mut v = vec![]; ws(b, i); if b.get(*i) == Some(&b'}') { *i += 1; return Some(Json::Obj(v)); } loop { ws(b, i); let k = Self::string(b, i)?; ws(b, i); if b.get(*i)? != &b':' { return None; } *i += 1; v.push((k, Self::value(b, i, depth + 1)?)); ws(b, i); *i += 1; match b.get(*i - 1)? { b',' => {} b'}' => return Some(Json::Obj(v)), _ => return None } } }
            _ => { let a = *i; while *i < b.len() && !matches!(b[*i], b',' | b']' | b'}' | b' ' | b'\t' | b'\r' | b'\n') { *i += 1; } match std::str::from_utf8(&b[a..*i]).ok()? { "true" => Some(Json::Bool(true)), "false" => Some(Json::Bool(false)), "null" => Some(Json::Null), t => t.parse().ok().filter(|n: &f64| n.is_finite()).map(Json::Num) } }
        }
    }
    fn string(b: &[u8], i: &mut usize) -> Option<String> {
        if b.get(*i)? != &b'"' { return None; } *i += 1; let mut o: Vec<u16> = vec![]; let hex = |i: usize| b.get(i..i + 4).and_then(|h| std::str::from_utf8(h).ok()).and_then(|h| u16::from_str_radix(h, 16).ok());
        loop { let a = *i; while !matches!(b.get(*i)?, b'"' | b'\\') { *i += 1; } o.extend(std::str::from_utf8(&b[a..*i]).ok()?.encode_utf16()); *i += 1; if b[*i - 1] == b'"' { return Some(String::from_utf16_lossy(&o)); } let c = *b.get(*i)?; *i += 1; o.push(match c { b'n' => 10, b't' => 9, b'r' => 13, b'b' => 8, b'f' => 12, b'"' | b'\\' | b'/' => c as u16, b'u' => { let v = hex(*i)?; *i += 4; v } _ => return None }); }
    }
}
fn ws(b: &[u8], i: &mut usize) { while b.get(*i).is_some_and(|c| c.is_ascii_whitespace()) { *i += 1; } }

/// Starts the app outside the browser's job object, or it would be closed along with this helper.
fn launch() -> bool {
    unsafe { let mut si: STARTUPINFOW = std::mem::zeroed(); si.cb = size_of::<STARTUPINFOW>() as u32; let e = exe().display().to_string();
        for fl in [CREATE_BREAKAWAY_FROM_JOB, 0] { let mut pi: PROCESS_INFORMATION = std::mem::zeroed(); let mut c = w(&format!("\"{e}\" --tray")); if CreateProcessW(w(&e).as_ptr(), c.as_mut_ptr(), null(), null(), 0, fl, null(), null(), &si, &mut pi) != 0 { CloseHandle(pi.hProcess); CloseHandle(pi.hThread); return true; } } false }
}
/// One message in, one answer out, as the browser expects.
pub fn host(id: &str, home: &Path) -> i32 {
    let mut n = [0; 4]; let mut i = io::stdin().lock(); if i.read_exact(&mut n).is_err() { return 1; } let n = u32::from_le_bytes(n) as usize; if n == 0 || n > 4 << 20 { return 1; } let mut b = vec![0; n]; if i.read_exact(&mut b).is_err() { return 1; }
    let mut extra = String::new(); let err = match String::from_utf8(b).ok().and_then(|s| Json::parse(&s)) { None => Some("Bad request."), Some(m) => match m.get("type").str() { "ping" => { extra = format!(r#","version":"{}""#, env!("CARGO_PKG_VERSION")); None } "rules" => { refresh(home); extra = rules(home); None } "download" | "video" | "links" => take(id, &m), _ => Some("Unknown request.") } };
    let a = err.map_or(format!(r#"{{"ok":true{extra}}}"#), |e| format!(r#"{{"ok":false,"error":"{e}"}}"#)); let mut o = io::stdout().lock(); let mut out = (a.len() as u32).to_le_bytes().to_vec(); out.extend(a.as_bytes()); let _ = o.write_all(&out); let _ = o.flush(); 0
}
fn quote(s: &str) -> String { let mut o = String::from("\""); for c in s.chars() { match c { '"' | '\\' => { o.push('\\'); o.push(c); } c if c < ' ' => o += &format!("\\u{:04x}", c as u32), c => o.push(c) } } o.push('"'); o }
/// The capture rules from Options, for the extension.
fn rules(home: &Path) -> String {
    let mut c = crate::config::Settings::default(); if let Some(x) = fs::read_to_string(home.join("settings.xml")).ok().and_then(|t| Node::parse(&t)) { c.load(&x); }
    // Browsers keep running the background script they stored, even after a restart, while its manifest is read anew. So the extension compares "build"
    // with the version written in the script itself. Those before 1.4.2 compared the manifest and never noticed; the other two make them reload once.
    // Up to 1.2.0 they do that at once, looking at "version", which can leave one download to the browser. Later ones look at "current" and wait for a quiet moment.
    format!(r#","version":"reload","current":"{0}-reload","build":"{0}","types":{1},"minMB":{2},"skip":{3},"key":{4},"video":{5}"#, env!("CARGO_PKG_VERSION"), quote(&c.capture_types), c.capture_from_mb, quote(&c.capture_skip), quote(&c.skip_key), c.video_button)
}
fn take(id: &str, m: &Json) -> Option<&'static str> {
    let mut x = Node::new(match m.get("type").str() { "video" => "video", "links" => "links", _ => "capture" }); x.set("kind", m.get("kind").str()).set("url", m.get("url").str()).set("ref", m.get("referrer").str()).set("name", m.get("filename").str()).set("ua", m.get("userAgent").str()).set("size", if let Json::Num(n) = m.get("size") { *n as i64 } else { -1 });
    if let Json::Arr(v) = m.get("cookies") { for c in v { let f = |k| if c.get(k) == &Json::Bool(true) { "1" } else { "0" }; let mut k = Node::new("c"); k.text = [c.get("domain").str(), c.get("path").str(), f("secure"), f("hostOnly"), c.get("name").str(), c.get("value").str()].join("\t"); x.kids.push(k); } }
    if let Json::Arr(v) = m.get("links") { for l in v { let mut k = Node::new("l"); k.set("url", l.get("url").str()).set("text", l.get("text").str()); x.kids.push(k); } }
    let mut t = String::new(); x.write(&mut t); if t.len() > 4 << 20 { return Some("Too much to send at once."); } if parse(&t).is_none() { return Some("Not a web address."); } if !(running(id) || launch()) || !deliver(id, &t, Duration::from_secs(10)) { return Some("PDM didn't answer."); } None
}
