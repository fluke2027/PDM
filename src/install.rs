//! Setup and removal. PDM-Setup.exe is PDM.exe under another name: started that way, it copies itself into place.
//! Everything goes into the user's own folders and settings, so no administrator rights are needed.
use crate::{app, browser, dialogs::{ask, pick_folder, say, On}, scan, sys::*, ui::*};
use std::{ffi::c_void, fs, io, path::{Path, PathBuf}, process::{Child, Command}, ptr::{null, null_mut}, rc::Rc, cell::{Cell, RefCell}, time::{Duration, Instant}};
use windows_sys::{core::GUID, Win32::{Foundation::*, System::{Com::*, Registry::*, Threading::*}, UI::{Shell::*, WindowsAndMessaging::*}}};

const LGPL: &str = "FFmpeg licence.txt"; const ENTRY: &str = r"Software\Microsoft\Windows\CurrentVersion\Uninstall\PDM"; const VERSION: &str = env!("CARGO_PKG_VERSION");
fn known(id: &GUID, name: &str) -> PathBuf { if let Some(t) = std::env::var_os("PDM_SHELL") { return Path::new(&t).join(name); } unsafe { let mut p = null_mut(); if SHGetKnownFolderPath(id, 0, null_mut(), &mut p) != 0 || p.is_null() { return PathBuf::new(); } let n = (0..).take_while(|&i| *p.add(i) != 0).count(); let s = from_w(std::slice::from_raw_parts(p, n)); CoTaskMemFree(p as *const c_void); s.into() } }
fn links() -> [PathBuf; 2] { [known(&FOLDERID_Programs, "Programs").join("PDM.lnk"), known(&FOLDERID_Desktop, "Desktop").join("PDM.lnk")] }
fn read(root: HKEY, key: &str, name: &str) -> Option<String> { let mut b = [0u16; 2048]; let mut n = 4096u32; let v = w(name); unsafe { if RegGetValueW(root, w(key).as_ptr(), if name.is_empty() { null() } else { v.as_ptr() }, RRF_RT_REG_SZ | RRF_RT_REG_EXPAND_SZ | RRF_NOEXPAND, null_mut(), b.as_mut_ptr() as *mut c_void, &mut n) == 0 { Some(from_w(&b)) } else { None } } }
fn write(key: &str, name: &str, v: &str) { let v = w(v); unsafe { RegSetKeyValueW(HKEY_CURRENT_USER, w(key).as_ptr(), w(name).as_ptr(), REG_SZ, v.as_ptr() as *const c_void, v.len() as u32 * 2); } }
fn number(key: &str, name: &str, v: u32) { unsafe { RegSetKeyValueW(HKEY_CURRENT_USER, w(key).as_ptr(), w(name).as_ptr(), REG_DWORD, &v as *const u32 as *const c_void, 4); } }
/// Where PDM is installed now, if it is.
pub fn installed() -> Option<PathBuf> { read(HKEY_CURRENT_USER, ENTRY, "InstallLocation").map(PathBuf::from).filter(|p| p.join("PDM.exe").is_file()) }

/// Creates a shortcut to `exe`.
fn shortcut(exe: &Path, at: &Path) -> bool {
    const LINK: GUID = GUID::from_u128(0x00021401_0000_0000_c000_000000000046); const ILINK: GUID = GUID::from_u128(0x000214f9_0000_0000_c000_000000000046); const IFILE: GUID = GUID::from_u128(0x0000010b_0000_0000_c000_000000000046);
    type Text = unsafe extern "system" fn(*mut c_void, *const u16) -> i32; if let Some(d) = at.parent() { let _ = fs::create_dir_all(d); }
    unsafe {
        let _ = CoInitializeEx(null(), COINIT_APARTMENTTHREADED as u32); let mut l: *mut c_void = null_mut(); if CoCreateInstance(&LINK, null_mut(), CLSCTX_INPROC_SERVER, &ILINK, &mut l) != 0 || l.is_null() { return false; }
        let f = |o: *mut c_void, n: usize| *(*(o as *const *const *const c_void)).add(n); let text = |n: usize, t: &str| std::mem::transmute::<*const c_void, Text>(f(l, n))(l, w(t).as_ptr()) == 0;
        let ok = text(20, &exe.display().to_string()) && text(9, &exe.parent().unwrap_or(exe).display().to_string()) && text(7, "Fast downloads, videos and torrents"); let mut p: *mut c_void = null_mut();
        let ok = ok && std::mem::transmute::<*const c_void, unsafe extern "system" fn(*mut c_void, *const GUID, *mut *mut c_void) -> i32>(f(l, 0))(l, &IFILE, &mut p) == 0 && !p.is_null();
        let free = |o: *mut c_void| { std::mem::transmute::<*const c_void, unsafe extern "system" fn(*mut c_void) -> u32>(f(o, 2))(o); }; let ok = ok && { let r = std::mem::transmute::<*const c_void, unsafe extern "system" fn(*mut c_void, *const u16, i32) -> i32>(f(p, 6))(p, w(&at.display().to_string()).as_ptr(), 1) == 0; free(p); r }; free(l); ok
    }
}

/// Running copies of PDM: window, process and program file.
fn copies() -> Vec<(HWND, u32, PathBuf)> { let mut v = vec![]; let mut h = null_mut(); unsafe { loop { h = FindWindowExW(null_mut(), h, w("PDMMain").as_ptr(), null()); if h.is_null() { return v; } let mut p = 0; GetWindowThreadProcessId(h, &mut p); if p != GetCurrentProcessId() { if let Some(i) = browser::image(p) { v.push((h, p, i.into())); } } } } }
pub fn same(a: &Path, b: &Path) -> bool { let f = |p: &Path| fs::canonicalize(p).unwrap_or(p.into()).to_string_lossy().to_lowercase(); f(a) == f(b) }
/// Asks a copy to exit the normal way, so it saves its list, and waits for it.
fn exit(c: &(HWND, u32, PathBuf)) -> bool { unsafe { let p = OpenProcess(PROCESS_SYNCHRONIZE, 0, c.1); if p.is_null() { return true; } PostMessageW(c.0, WM_COMMAND, app::EXIT as usize, 0); let r = WaitForSingleObject(p, 20_000) == WAIT_OBJECT_0; CloseHandle(p); r } }

#[derive(Clone, Debug)] pub struct Plan { pub dir: PathBuf, pub desktop: bool, pub startup: Option<usize>, pub browsers: bool }
impl Default for Plan { fn default() -> Plan { let old = installed(); Plan { desktop: old.is_none() || links()[1].exists(), dir: old.unwrap_or_else(|| known(&FOLDERID_UserProgramFiles, "Apps").join("PDM")), startup: None, browsers: true } } }

/// Puts PDM in place. Works as an update too: settings and downloads aren't touched.
pub fn install(p: &Plan) -> Result<PathBuf, String> {
    let e = |x: io::Error| format!("PDM couldn't be copied to that folder.\n{x}"); if !p.dir.is_absolute() { return Err("Choose a folder to install to.".into()); } let exe = p.dir.join("PDM.exe"); fs::create_dir_all(&p.dir).map_err(e)?;
    for c in copies().iter().filter(|c| same(&c.2, &exe)) { if !exit(c) { return Err("PDM is still open. Exit it from its tray icon, then try again.".into()); } }
    let new = p.dir.join("PDM.new"); fs::write(&new, fs::read(browser::exe()).map_err(e)?).map_err(e)?; let end = Instant::now() + Duration::from_secs(8);   // a helper started by a browser may hold the old one for a moment
    while let Err(x) = fs::rename(&new, &exe) { if Instant::now() > end { let _ = fs::remove_file(&new); return Err(e(x)); } std::thread::sleep(Duration::from_millis(200)); }
    fs::write(p.dir.join("LICENSE.txt"), include_str!("../LICENSE").replace("\r\n", "\n").replace('\n', "\r\n")).map_err(e)?; fs::write(p.dir.join(LGPL), crate::media::LICENCE.replace("\r\n", "\n").replace('\n', "\r\n")).map_err(e)?;
    let [menu, desk] = links(); if !shortcut(&exe, &menu) { return Err("PDM was copied, but its Start menu shortcut couldn't be made.".into()); } if p.desktop { shortcut(&exe, &desk); }
    let x = exe.display().to_string(); for (n, v) in [("DisplayName", "PDM"), ("DisplayVersion", VERSION), ("Publisher", "PDM"), ("DisplayIcon", &x), ("InstallLocation", &p.dir.display().to_string()), ("UninstallString", &format!("\"{x}\" --uninstall")), ("QuietUninstallString", &format!("\"{x}\" --uninstall --quiet"))] { write(ENTRY, n, v); } number(ENTRY, "NoModify", 1); number(ENTRY, "NoRepair", 1); number(ENTRY, "EstimatedSize", fs::metadata(&exe).map_or(0, |m| m.len() / 1024) as u32);
    if p.startup.is_some() { scan::start_with_windows(&exe, p.startup); }
    if p.browsers { let _ = Command::new(&exe).arg("--connect").status(); offer_store(true); } Ok(exe)
}

// ---- browsers ---------------------------------------------------------------------------------
/// Browsers only let a program add an extension by itself if it is listed in their store. Once PDM's is, put its ids here and setup does the rest.
const STORES: [(&str, &str, &str); 2] = [("Google\\Chrome", browser::CHROME_STORE, "https://clients2.google.com/service/update2/crx"), ("Microsoft\\Edge", browser::EDGE_STORE, "https://edge.microsoft.com/extensionwebstorebase/v1/crx")];
fn offer_store(on: bool) { for (k, id, url) in STORES { if !id.is_empty() { let k = format!(r"Software\{k}\Extensions\{id}"); if on { write(&k, "update_url", url); } else { unsafe { RegDeleteTreeW(HKEY_CURRENT_USER, w(&k).as_ptr()); } } } } }
#[derive(Clone, Debug, PartialEq)] pub struct Browser { pub name: String, pub exe: PathBuf, pub page: String }
/// Installed browsers that can use the extension.
pub fn browsers() -> Vec<Browser> {
    let mut v: Vec<Browser> = vec![]; let list = r"Software\Clients\StartMenuInternet";
    for root in [HKEY_CURRENT_USER, HKEY_LOCAL_MACHINE] { unsafe { let mut k = null_mut(); if RegOpenKeyExW(root, w(list).as_ptr(), 0, KEY_READ, &mut k) != 0 { continue; } let mut i = 0; loop { let mut b = [0u16; 256]; let mut n = 256; if RegEnumKeyExW(k, i, b.as_mut_ptr(), &mut n, null(), null_mut(), null_mut(), null_mut()) != 0 { break; } i += 1; let key = format!(r"{list}\{}", from_w(&b));
        let Some(c) = read(root, &format!(r"{key}\shell\open\command"), "") else { continue }; let c = c.trim(); let exe = PathBuf::from(if let Some(r) = c.strip_prefix('"') { r.split('"').next().unwrap_or("") } else { c }); let file = exe.file_name().map_or(String::new(), |f| f.to_string_lossy().to_lowercase());
        let Some(page) = (match file.as_str() { "chrome.exe" | "chromium.exe" => Some("chrome"), "msedge.exe" => Some("edge"), "brave.exe" => Some("brave"), "vivaldi.exe" => Some("vivaldi"), "opera.exe" | "launcher.exe" => Some("opera"), "firefox.exe" if !browser::XPI.is_empty() => Some("firefox"), _ => None }) else { continue }; if !exe.is_file() || v.iter().any(|x| same(&x.exe, &exe)) { continue; } let name = read(root, &key, "").filter(|n| !n.is_empty() && !n.starts_with('@')).unwrap_or(file); v.push(Browser { name, exe, page: format!("{page}://extensions") });
    } RegCloseKey(k); } } v.sort_by(|a, b| a.name.to_lowercase().cmp(&b.name.to_lowercase())); v.truncate(6); v
}
/// Opens a page in that browser that walks through adding the extension.
fn guide(b: &Browser, home: &Path) -> io::Result<()> {
    if b.page.starts_with("firefox:") { let p = home.join("PDM for Firefox.xpi"); fs::write(&p, browser::XPI)?; return open(b, &p); }   // Firefox asks by itself
    let h = |s: &str| s.replace('&', "&amp;").replace('<', "&lt;").replace('"', "&quot;"); let t = include_str!("../assets/guide.html").replace("{browser}", &h(&b.name)).replace("{page}", &h(&b.page)).replace("{folder}", &h(&browser::extension_folder(home).display().to_string())); let p = home.join("add-extension.html"); fs::write(&p, t)?;
    open(b, &p)
}
fn open(b: &Browser, p: &Path) -> io::Result<()> {
    Command::new(&b.exe).arg(format!("file:///{}", p.display().to_string().replace('\\', "/").replace('%', "%25").replace(' ', "%20").replace('#', "%23"))).spawn().map(|_| ())
}
/// One line and button for each browser, starting at `y`. Button numbers start at 100.
fn rows(f: &Form, v: &[Browser], y: i32) { for (i, b) in v.iter().enumerate() { let y = y + 32 * i as i32; f.label(9, &b.name, Ink::Text, (24, y + 2, 250, 24)); f.button(100 + i as i32, "Add extension...", 290, y, 130); } if v.is_empty() { f.label(9, "No browser that can use PDM's extension was found. It works in Chrome, Edge, Brave, Firefox and browsers like them.", Ink::Sub, (24, y, 400, 24)); } }
fn row(f: &Form, id: i32, v: &[Browser], home: &Path) { if let Some(b) = (id >= 100).then(|| v.get(id as usize - 100)).flatten() { match guide(b, home) { Ok(()) => { f.set(id, "Open again..."); } Err(e) => say(f.hwnd(), "Browser", &format!("PDM couldn't open {}.\n{e}", b.name)) } } }
const HOW: &str = "Browsers let only you add an extension that isn't from their store. Each button opens a short guide in that browser; it takes about half a minute. Firefox asks you directly.";
/// The same list, from Options.
pub fn add_to_browsers(owner: HWND, home: &Path) { let v = browsers(); let y = 78 + 32 * v.len().max(1) as i32; let f = Form::new(owner, "Add PDM to a browser", (440, y + 52), false, false); f.label(9, HOW, Ink::Sub, (16, 14, 408, 58)); rows(&f, &v, 74); f.button(OK, "Close", 336, y + 12, 88); let home = home.to_path_buf(); f.handler(On(move |f, id, _| if id == OK { f.end(OK) } else { row(f, id, &v, &home) })); f.modal(owner); }

// ---- YouTube ----------------------------------------------------------------------------------
/// Gets yt-dlp and Deno in a process of its own, so setup can be closed meanwhile.
pub fn get_for_youtube(home: &Path) -> i32 { crate::tube::get_missing(home, &settings(home), false, &Default::default(), |_, _| {}).is_err() as i32 }
fn settings(home: &Path) -> crate::config::Settings { let mut c = crate::config::Settings::default(); if let Some(x) = fs::read_to_string(home.join("settings.xml")).ok().and_then(|t| crate::xml::Node::parse(&t)) { c.load(&x); } c }

// ---- the setup window -------------------------------------------------------------------------
struct Wizard { home: PathBuf, list: Vec<Browser>, done: RefCell<Option<PathBuf>>, busy: Cell<bool>, tools: RefCell<Option<Child>> }
impl Wizard {
    fn go(&self, f: &Rc<Form>) {
        let dir = PathBuf::from(f.text(10).trim()); if !dir.is_absolute() { return say(f.hwnd(), "PDM Setup", "Choose a folder to install to."); }
        let open = copies(); if !open.is_empty() { if ask(f.hwnd(), "PDM Setup", "PDM is open. Setup has to close it first. Downloads are paused and can be resumed afterwards.", Some("Close PDM"), None).is_none() { return; } for c in &open { if !exit(c) { return say(f.hwnd(), "PDM Setup", "PDM is still open. Exit it from its tray icon, then try again."); } } }
        f.enable(OK, false); f.set(OK, "Installing..."); unsafe { UpdateWindow_(f.hwnd()); } let r = install(&Plan { dir, desktop: f.checked(12), startup: f.checked(13).then(|| scan::STARTS.iter().position(|s| s.0 == f.choice(14)).unwrap_or(0)), browsers: f.checked(15) }); f.set(OK, "Install"); f.enable(OK, true);
        match r { Err(e) => say(f.hwnd(), "PDM Setup", &e), Ok(exe) => { if f.checked(16) { let _ = Command::new(&exe).arg("--handle-torrents").spawn(); } if f.checked(17) { *self.tools.borrow_mut() = Command::new(browser::exe()).arg("--get-for-youtube").current_dir(windows_folder()).spawn().ok(); f.set(18, "Getting yt-dlp and Deno for YouTube videos in the background..."); f.timer(300); } *self.done.borrow_mut() = Some(exe); f.show_page(1); f.main_button(20); f.set(CANCEL, "Close"); unsafe { ShowWindow(f.item(CANCEL), SW_HIDE); } } }
    }
}
#[allow(non_snake_case)] unsafe fn UpdateWindow_(h: HWND) { use windows_sys::Win32::Graphics::Gdi::*; RedrawWindow(h, null(), null_mut(), RDW_UPDATENOW | RDW_ALLCHILDREN); }
impl Handler for Wizard {
    fn tick(&self, f: &Rc<Form>) { let Some(r) = self.tools.borrow_mut().as_mut().and_then(|c| c.try_wait().ok().flatten()) else { return }; self.tools.borrow_mut().take(); let ok = r.success(); f.ink(18, if ok { Ink::Good } else { Ink::Sub }); f.set(18, if ok { "PDM is ready for YouTube videos." } else { "yt-dlp couldn't be downloaded. PDM offers it again with your first YouTube video." }); }
    fn command(&self, f: &Rc<Form>, id: i32, code: u32) { if code != 0 { return; } match id {
        11 => if let Some(p) = pick_folder(f.hwnd(), &f.text(10), "Choose where to install PDM") { let p = PathBuf::from(p); let own = p.file_name().is_some_and(|n| n.eq_ignore_ascii_case("PDM")); f.set(10, &if own { p } else { p.join("PDM") }.display().to_string()); }, 13 => f.enable(14, f.checked(13)),
        OK if !self.busy.replace(true) => { self.go(f); self.busy.set(false); }
        20 => { if f.checked(21) { if let Some(e) = &*self.done.borrow() { let _ = Command::new(e).spawn(); } } f.end(OK); } _ => row(f, id, &self.list, &self.home) } }
}
pub fn wizard(home: &Path) -> Rc<Form> {
    let p = Plan::default(); let old = installed().is_some(); let on = !old || browser::connected(home); let list = browsers(); let f = Form::new(null_mut(), "PDM Setup", (440, 386), false, true);
    f.page(0); f.label(8, &format!("{} PDM {VERSION}", if old { "Update to" } else { "Install" }), Ink::Text, (16, 14, 400, 26)); f.face(8, Face::Bold); f.label(9, "Fast downloads, videos and torrents. It takes a few seconds and doesn't need administrator rights.", Ink::Sub, (16, 42, 408, 40));
    f.label(9, "Install to", Ink::Text, (16, 92, 70, 24)); f.field(10, &p.dir.display().to_string(), 90, 92, 244, false); f.button(11, "Browse", 342, 90, 82);
    f.check(12, "Put a shortcut on the desktop", p.desktop, 16, 134, 400); let at = scan::startup(); f.check(13, "Start with Windows", at.is_some(), 16, 164, 150); f.combo(14, &scan::STARTS.map(|s| s.0), scan::STARTS[at.unwrap_or(0)].0, 176, 164, 200); f.enable(14, at.is_some());
    f.check(15, "Take over downloads from my browsers", on, 16, 194, 400); f.check(16, "Open magnet links and .torrent files with PDM", false, 16, 224, 400); if !crate::tube::ready(home, &settings(home)) { f.check(17, "Get yt-dlp and Deno for YouTube videos (about 70 MB)", true, 16, 254, 400); }
    f.label(9, "PDM is free and open source. By installing it you accept the MIT licence. It includes FFmpeg, under LGPL 2.1 or later.", Ink::Sub, (16, 286, 408, 40)); f.button(OK, "Install", 228, 342, 100);
    f.page(1); f.label(7, &format!("PDM {VERSION} is installed"), Ink::Good, (16, 14, 400, 26)); f.face(7, Face::Bold); f.label(9, &format!("One step is left for downloads from your browser. {HOW}"), Ink::Sub, (16, 42, 408, 76)); rows(&f, &list, 122); f.label(18, "", Ink::Sub, (16, 314, 408, 24)); f.check(21, "Open PDM now", true, 16, 342, 200); f.button(20, "Finish", 328, 342, 96);
    f.page(-1); f.button(CANCEL, "Cancel", 336, 342, 88); f.handler(Wizard { home: home.into(), list, done: RefCell::default(), busy: Cell::new(false), tools: RefCell::default() }); f.show_page(0); f
}
/// Runs setup: with a window, or silently with /S, optionally with /D=folder, /STARTUP=tray, taskbar or window, and /YOUTUBE to get yt-dlp and Deno. /RESTART= opens PDM again the same way.
pub fn setup(a: &[String], home: &Path) -> i32 {
    if a.iter().any(|x| x.eq_ignore_ascii_case("/S") || x == "--quiet") { let mut p = Plan::default(); p.browsers = installed().is_none() || browser::connected(home); let opt = |k: &str| a.iter().find_map(|x| x.to_ascii_lowercase().strip_prefix(k).map(String::from)); let way = |s: String| ["tray", "taskbar", "window"].iter().position(|k| *k == s); if let Some(d) = a.iter().find_map(|x| x.get(..3).filter(|k| k.eq_ignore_ascii_case("/D=")).map(|_| &x[3..])) { p.dir = d.into(); } p.startup = opt("/startup=").and_then(way); let r = install(&p);
        if let Some(i) = opt("/restart=").and_then(way) { let mut c = Command::new(p.dir.join("PDM.exe")); c.current_dir(windows_folder()); let s = scan::STARTS[i].1.trim(); if !s.is_empty() { c.arg(s); } let _ = c.spawn(); if let Err(e) = &r { say(null_mut(), "Update PDM", e); } } if r.is_ok() && a.iter().any(|x| x.eq_ignore_ascii_case("/YOUTUBE")) { get_for_youtube(home); } return r.is_err() as i32; }
    wizard(home).modal(null_mut()); 0
}

// ---- removal ----------------------------------------------------------------------------------
/// First step of removal, from the installed copy: asks, then hands over to a temporary copy, since a program can't delete itself.
pub fn uninstall(a: &[String]) -> i32 {
    let has = |k: &str| a.iter().any(|x| x == k); let (quiet, mut purge) = (has("--quiet"), has("--purge")); let exe = browser::exe(); let Some(dir) = exe.parent() else { return 1 };
    if !quiet { match ask(null_mut(), "Remove PDM", "This removes PDM from this PC. Files you have downloaded stay where they are.", Some("Remove"), Some("Also delete my settings and download list")) { Some(x) => purge = x, None => return 0 } }
    let t = std::env::temp_dir().join(format!("PDM-remove-{}", random_id())); let to = t.join("PDM.exe"); if fs::create_dir_all(&t).is_err() || fs::copy(&exe, &to).is_err() { return 1; } let mut c = Command::new(&to); c.arg("--uninstall-from").arg(dir); if quiet { c.arg("--quiet"); } if purge { c.arg("--purge"); } c.spawn().is_err() as i32
}
/// Second step, from the temporary copy. Only deletes what setup and PDM made.
pub fn remove(a: &[String], home: &Path) -> i32 {
    let Some(dir) = a.get(1).map(PathBuf::from).filter(|d| d.is_absolute()) else { return 1 }; let has = |k: &str| a.iter().any(|x| x == k); let exe = dir.join("PDM.exe"); let fail = || { if !has("--quiet") { say(null_mut(), "Remove PDM", "PDM is still open. Exit it from its tray icon, then try again."); } 1 };
    for c in copies().iter().filter(|c| same(&c.2, &exe)) { if !exit(c) { return fail(); } } let end = Instant::now() + Duration::from_secs(10); while exe.exists() && fs::remove_file(&exe).is_err() { if Instant::now() > end { return fail(); } std::thread::sleep(Duration::from_millis(150)); }
    for l in links() { let _ = fs::remove_file(l); } for n in ["LICENSE.txt", LGPL, "PDM.new"] { let _ = fs::remove_file(dir.join(n)); } let _ = fs::remove_dir(&dir);   // stays if anything else is in it
    scan::start_with_windows(&exe, None); scan::forget_torrents(); offer_store(false); browser::disconnect(); unsafe { RegDeleteTreeW(HKEY_CURRENT_USER, w(ENTRY).as_ptr()); }
    let _ = fs::remove_dir_all(browser::extension_folder(home)); let _ = fs::remove_dir_all(crate::tube::folder(home)); for n in ["add-extension.html", "app.pdm.host.json", browser::FOX_FILE, "PDM for Firefox.xpi"] { let _ = fs::remove_file(home.join(n)); }
    if has("--purge") { let _ = fs::remove_dir_all(home.join("torrents")); for n in ["settings.xml", "settings.xml.bak", "downloads.xml", "downloads.xml.bak"] { let _ = fs::remove_file(home.join(n)); } let _ = fs::remove_dir(home); }
    if !has("--quiet") { say(null_mut(), "Remove PDM", "PDM has been removed."); } 0
}
/// Whether this copy was started as the setup program.
pub fn is_setup() -> bool { browser::exe().file_stem().is_some_and(|n| n.to_string_lossy().to_lowercase().contains("setup")) }
