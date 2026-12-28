//! Updates. PDM reads a small signed note from its release page, and only installs a file that matches it.
//! The private half of the key never leaves the developer's PC, so neither the website nor the network can slip in something else.
use crate::{browser, config::Settings, engine::Engine, http::{self, Request, Stop, Url}, install, sys::*, ui::*};
use std::{cell::{Cell, RefCell}, fs, path::Path, process::Command, ptr::{null, null_mut}, rc::Rc, sync::{atomic::{AtomicU32, Ordering::*}, Arc, Mutex}, time::Duration};
use windows_sys::Win32::{Foundation::*, Security::Cryptography::*, UI::{Shell::ShellExecuteW, WindowsAndMessaging::*}};

pub const VERSION: &str = env!("CARGO_PKG_VERSION"); const KEY: &[u8; 64] = include_bytes!("../assets/release-key.pub"); const LARGEST: usize = 64 << 20;
/// The project by its number, which stays the same when it or its owner is renamed, and by its present name in case that can't be looked up.
const PROJECT: &str = "https://api.github.com/repositories/1512814021"; const NAMED: &str = "https://github.com/fluke2027/PDM";
#[derive(Clone, Debug, PartialEq)] pub struct News { pub version: String, pub file: String, pub size: usize, pub sha: [u8; 32], /** Address of the note; the file is next to it. */ pub from: String }

/// "1.2.3" as numbers, or None if it is anything else.
fn numbers(v: &str) -> Option<[u16; 3]> { let p: Vec<&str> = v.split('.').collect(); if p.len() != 3 || p.iter().any(|x| x.is_empty() || !x.bytes().all(|c| c.is_ascii_digit())) { return None; } Some([p[0].parse().ok()?, p[1].parse().ok()?, p[2].parse().ok()?]) }
pub fn newer(v: &str, than: &str) -> bool { numbers(v).zip(numbers(than)).is_some_and(|(a, b)| a > b) }
fn signed(text: &[u8], sig: &[u8], key: &[u8; 64]) -> bool {
    if sig.len() != 64 { return false; } let mut b = BCRYPT_ECDSA_PUBLIC_P256_MAGIC.to_le_bytes().to_vec(); b.extend(32u32.to_le_bytes()); b.extend(key); let h = sha256(text);
    unsafe { let mut k = null_mut(); if BCryptImportKeyPair(BCRYPT_ECDSA_P256_ALG_HANDLE, null_mut(), BCRYPT_ECCPUBLIC_BLOB, &mut k, b.as_ptr(), b.len() as u32, 0) != 0 { return false; } let r = BCryptVerifySignature(k, std::ptr::null(), h.as_ptr(), 32, sig.as_ptr(), 64, 0); BCryptDestroyKey(k); r == 0 }
}
/// Reads a note. Nothing in it is looked at before its signature has been checked.
pub fn read(note: &str, from: &str, key: &[u8; 64]) -> Option<News> {
    let k = note.find("signature ")?; let (text, sig) = note.split_at(k); if !signed(text.as_bytes(), &unb64(sig["signature ".len()..].trim())?, key) { return None; } let mut l = text.lines(); if l.next()? != "PDM update 1" { return None; }
    let get = |k: &str| text.lines().find_map(|l| l.strip_prefix(k)?.strip_prefix(' ')); let version = get("version")?.to_string(); numbers(&version)?; let file = get("file")?.to_string(); if file != http::clean_name(&file) || !file.ends_with(".exe") || !file.contains("Setup") { return None; }
    let h = get("sha256")?; if h.len() != 64 || !h.is_ascii() { return None; } let mut sha = [0; 32]; for (i, b) in sha.iter_mut().enumerate() { *b = u8::from_str_radix(&h[2 * i..2 * i + 2], 16).ok()?; } let size = get("size")?.parse().ok().filter(|n| (1..=LARGEST).contains(n))?; Some(News { version, file, size, sha, from: from.into() })
}
pub(crate) fn fetch(url: &str, c: &Settings, most: usize, stop: &Arc<Stop>, mut seen: impl FnMut(usize)) -> Result<Vec<u8>, String> {
    let r = Request { url: url.into(), agent: format!("PDM/{VERSION}"), proxy: c.proxy_settings(), ..Default::default() }; let mut x = http::get(&r, stop).map_err(|e| e.explain())?; let mut v = vec![]; loop { let b = x.read().map_err(|e| e.explain())?; if b.is_empty() { return Ok(v); } v.extend(b); if v.len() > most { return Err("The update is larger than it should be.".into()); } seen(v.len()); }
}
/// Looks for a newer version. `Ok(None)` means this is the latest.
pub fn check(c: &Settings, note: &str, key: &[u8; 64], stop: &Arc<Stop>) -> Result<Option<News>, String> {
    let b = fetch(note, c, 8192, stop, |_| {})?; let n = String::from_utf8(b).ok().and_then(|t| read(&t, note, key)).ok_or("The update information isn't signed by PDM's developer, so it was ignored.")?; Ok(newer(&n.version, VERSION).then_some(n))
}
pub fn download(n: &News, c: &Settings, stop: &Arc<Stop>, seen: impl FnMut(usize)) -> Result<Vec<u8>, String> {
    let u = Url::parse(&n.from).and_then(|u| u.join(&n.file)).ok_or("The update has a bad address.")?; let b = fetch(&u.text(), c, n.size, stop, seen)?; if b.len() != n.size || sha256(&b) != n.sha { return Err("The downloaded update isn't the one PDM's developer signed, so it wasn't installed. Try again later.".into()); } Ok(b)
}
/// The project's address from GitHub's answer, if it is one.
pub fn address(json: &str) -> Option<String> { let j = browser::Json::parse(json)?; let u = j.get("html_url").str(); let r = u.strip_prefix("https://github.com/")?; (r.split('/').count() == 2 && r.split('/').all(|p| !p.is_empty() && !p.starts_with('.') && p.bytes().all(|c| c.is_ascii_alphanumeric() || b"-_.".contains(&c)))).then(|| u.to_string()) }
fn note(c: &Settings, stop: &Arc<Stop>) -> String {
    if let Ok(t) = std::env::var("PDM_UPDATE_NOTE") { return t; }   // for tests; the signature is checked all the same
    let at = fetch(PROJECT, c, 256 << 10, stop, |_| {}).ok().and_then(|b| address(&String::from_utf8(b).ok()?)); format!("{}/releases/latest/download/update.txt", at.as_deref().unwrap_or(NAMED))
}
fn page(n: &News) -> String { format!("{}/releases/tag/v{}", n.from.split("/releases/").next().filter(|u| u.starts_with("https://github.com/")).unwrap_or(NAMED), n.version) }

/// Whether this copy was put here by setup, which is what an update replaces.
fn ours() -> bool { install::installed().is_some_and(|d| install::same(&d.join("PDM.exe"), &browser::exe())) }
/// Hands over to the new setup, which closes PDM, replaces it and starts it again.
fn hand_over(eng: &Engine, b: &[u8], how: &str) -> Result<(), String> {
    let e = |x: std::io::Error| format!("The update couldn't be started.\n{x}"); let busy: Vec<String> = eng.items().iter().filter(|i| i.get().status.active()).map(|i| i.id.clone()).collect(); let dir = std::env::temp_dir().join(format!("PDM-update-{}", random_id())); fs::create_dir_all(&dir).map_err(e)?; let p = dir.join("PDM-Setup.exe"); fs::write(&p, b).map_err(e)?;
    eng.configure(|c| c.resume = busy.join(" ")); let to = browser::exe().parent().map_or(String::new(), |d| d.display().to_string()); Command::new(&p).arg("/S").arg(format!("/D={to}")).arg(format!("/RESTART={how}")).current_dir(windows_folder()).spawn().map_err(e)?; Ok(())
}
/// Carries on with downloads that an update interrupted.
pub fn carry_on(eng: &Arc<Engine>) { let r = eng.cfg().resume; if r.is_empty() { return; } eng.configure(|c| c.resume.clear()); for i in eng.items() { if r.split(' ').any(|x| x == i.id) { eng.start(&i); } } }
/// Removes folders that earlier updates and removals left in the temporary folder.
pub fn sweep(temp: &Path) { for e in fs::read_dir(temp).into_iter().flatten().flatten() { let n = e.file_name().to_string_lossy().into_owned(); if ["PDM-update-", "PDM-remove-"].iter().any(|p| n.strip_prefix(p).is_some_and(|r| r.len() == 32 && r.bytes().all(|c| c.is_ascii_hexdigit()))) { let _ = fs::remove_dir_all(e.path()); } } }
/// Checks once a day in the background and posts what it finds to the main window.
pub fn watch(eng: &Arc<Engine>, h: usize, msg: u32) {
    let e = Arc::downgrade(eng); let _ = std::thread::Builder::new().name("updates".into()).stack_size(256 << 10).spawn(move || { let mut first = true; loop {
        std::thread::sleep(Duration::from_secs(if first { 25 } else { 1800 })); let Some(e) = e.upgrade() else { return }; if first { sweep(&std::env::temp_dir()); first = false; } let c = e.cfg(); if !c.update_on || (0..86_400).contains(&(now() - c.update_last)) { continue; }
        if let Ok(n) = check(&c, &note(&c, &Default::default()), KEY, &Default::default()) { e.configure(|c| c.update_last = now()); if let Some(n) = n.filter(|n| n.version != c.update_skip) { let b = Box::into_raw(Box::new(n)); unsafe { if PostMessageW(h as HWND, msg, 0, b as isize) == 0 { drop(Box::from_raw(b)); } } } }
    } });
}

// ---- the window -------------------------------------------------------------------------------
enum Step { Checking, Found(News), Latest, Loading(News), Ready(Vec<u8>), Failed(String), Over }
struct Win { eng: Arc<Engine>, step: Arc<Mutex<Step>>, got: Arc<AtomicU32>, stop: Arc<Stop>, news: RefCell<Option<News>>, shown: Cell<u8> }
impl Win {
    fn look(&self, f: &Form) {
        let mut s = self.step.lock().unwrap(); let k = match &*s { Step::Checking => 0, Step::Found(_) => 1, Step::Latest => 2, Step::Loading(_) => 3, Step::Ready(_) => 4, Step::Failed(_) => 5, Step::Over => 6 }; if let Step::Loading(n) = &*s { f.set(10, &format!("Downloading PDM {}... {}%", n.version, self.got.load(Relaxed) as u64 * 100 / n.size.max(1) as u64)); } if k == self.shown.get() { return; } self.shown.set(k);
        let show = |i: i32, on: bool| f.visible(i, on); show(OK, k == 1); show(11, k == 1 || k == 5 && self.news.borrow().is_some()); show(12, k == 1); f.set(CANCEL, if k == 1 { "Later" } else if k == 3 { "Cancel" } else { "Close" });
        match &*s {
            Step::Found(n) => { *self.news.borrow_mut() = Some(n.clone()); f.set(10, &format!("PDM {} is available. You have {VERSION}.", n.version)); f.set(13, if ours() { "PDM closes for a few seconds while it installs. Downloads pause and then carry on." } else { "This copy can't replace itself. Update opens the download page. Save the portable version in this folder to keep your settings." }); }
            Step::Latest => { f.set(10, &format!("PDM {VERSION} is the latest version.")); f.ink(10, Ink::Good); f.set(13, ""); } Step::Failed(e) => { f.set(10, "PDM couldn't be updated."); f.ink(10, Ink::Bad); f.set(13, e); } Step::Loading(_) => f.set(13, "It is checked before it is installed."), _ => {} }
        if k == 4 { if let Step::Ready(b) = std::mem::replace(&mut *s, Step::Over) { drop(s); let m = crate::app::hwnd(); let how = unsafe { if IsWindowVisible(m) == 0 { "tray" } else if IsIconic(m) != 0 { "taskbar" } else { "window" } }; f.set(10, "Installing..."); if let Err(e) = hand_over(&self.eng, &b, how) { *self.step.lock().unwrap() = Step::Failed(e); } } }
    }
}
impl Handler for Win {
    fn opened(&self, f: &Rc<Form>) { self.look(f); f.timer(100); if matches!(*self.step.lock().unwrap(), Step::Checking) { let (c, s, t) = (self.eng.cfg(), self.step.clone(), self.stop.clone()); let _ = std::thread::Builder::new().stack_size(256 << 10).spawn(move || { let r = check(&c, &note(&c, &t), KEY, &t); *s.lock().unwrap() = match r { Ok(Some(n)) => Step::Found(n), Ok(None) => Step::Latest, Err(e) => Step::Failed(e) }; }); } }
    fn tick(&self, f: &Rc<Form>) { self.look(f); }
    fn command(&self, f: &Rc<Form>, id: i32, code: u32) { if code != 0 { return; } let n = self.news.borrow().clone(); let page = |n: &News| unsafe { ShellExecuteW(f.hwnd(), null(), w(&page(n)).as_ptr(), null(), null(), SW_SHOWNORMAL); }; match (id, n) {
        (11, Some(n)) => page(&n), (CANCEL, Some(n)) if f.checked(12) => self.eng.configure(|c| c.update_skip = n.version),
        (OK, Some(n)) => { if !ours() { page(&n); return f.end(OK); } *self.step.lock().unwrap() = Step::Loading(n.clone()); let (c, s, t, g) = (self.eng.cfg(), self.step.clone(), self.stop.clone(), self.got.clone()); let _ = std::thread::Builder::new().stack_size(512 << 10).spawn(move || { let r = download(&n, &c, &t, |k| g.store(k as u32, Relaxed)); *s.lock().unwrap() = match r { Ok(b) => Step::Ready(b), Err(e) => Step::Failed(e) }; }); self.look(f); } _ => {} } }
    fn closed(&self, _: &Form) { self.stop.stop(); }
}
/// Shows a new version, or looks for one if `n` is None.
pub fn window(eng: &Arc<Engine>, n: Option<News>) -> Rc<Form> {
    if let Some(f) = forms().into_iter().find(|f| window_text(f.hwnd()) == "Update PDM") { unsafe { SetForegroundWindow(f.hwnd()); } return f; }
    let f = Form::new(null_mut(), "Update PDM", (440, 172), false, true); f.label(10, "Looking for a new version...", Ink::Text, (16, 14, 408, 26)); f.face(10, Face::Bold); f.label(13, "", Ink::Sub, (16, 44, 408, 44)); f.check(12, "Don't tell me about this version again", false, 16, 92, 400); f.button(11, "What's new", 16, 130, 100); f.button(OK, "Update", 228, 130, 100); f.button(CANCEL, "Close", 336, 130, 88);
    f.handler(Win { eng: eng.clone(), step: Arc::new(Mutex::new(n.map_or(Step::Checking, Step::Found))), got: Arc::default(), stop: Arc::default(), news: RefCell::default(), shown: Cell::new(99) }); show_at(&f, crate::app::hwnd(), true); f
}
