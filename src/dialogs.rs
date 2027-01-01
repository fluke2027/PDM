//! Every window except the main one.
use crate::{app, browser, config::*, drag, engine::*, http, media, net, scan, sys::*, tools, ui::*};
use std::{cell::{Cell, RefCell}, time::Instant, ffi::c_void, mem::zeroed, path::{Path, PathBuf}, ptr::{null, null_mut}, rc::Rc, sync::Arc};
use windows_sys::Win32::{Foundation::*, Graphics::Gdi::{InvalidateRect, HDC}, System::{Com::CoTaskMemFree, DataExchange::*, Memory::*}, UI::{Controls::{Dialogs::*, *}, Shell::*, WindowsAndMessaging::*}};

/// A handler made from one function, for simple dialogs.
pub struct On<F: Fn(&Rc<Form>, i32, u32)>(pub F);
impl<F: Fn(&Rc<Form>, i32, u32)> Handler for On<F> { fn command(&self, f: &Rc<Form>, id: i32, code: u32) { (self.0)(f, id, code) } }
struct WithIcon<F: Fn(&Rc<Form>, i32, u32)>(HICON, F);
impl<F: Fn(&Rc<Form>, i32, u32)> Handler for WithIcon<F> { fn command(&self, f: &Rc<Form>, id: i32, code: u32) { (self.1)(f, id, code) } fn draw(&self, _: i32, dc: HDC, r: RECT) { draw_big(dc, r, self.0) } }
fn draw_big(dc: HDC, r: RECT, i: HICON) { fill(dc, r, pal().bg); unsafe { DrawIconEx(dc, 0, 0, i, r.right, r.bottom, 0, null_mut(), DI_NORMAL); } }
pub fn ok_cancel(f: &Form, y: i32, w: i32, ok: &str) { f.button(OK, ok, w - 204, y, 92); f.button(CANCEL, "Cancel", w - 104, y, 92); }

pub const SAVES: &str = "Choose where downloads are saved";
pub fn copy_text(t: &str) { unsafe { if OpenClipboard(app::hwnd()) == 0 { return; } EmptyClipboard(); let v = w(t); let g = GlobalAlloc(GMEM_MOVEABLE, v.len() * 2); let p = GlobalLock(g) as *mut u16; if !p.is_null() { std::ptr::copy_nonoverlapping(v.as_ptr(), p, v.len()); GlobalUnlock(g); SetClipboardData(13, g); } CloseClipboard(); } }
pub fn clipboard_text() -> String { unsafe { if OpenClipboard(app::hwnd()) == 0 { return String::new(); } let g = GetClipboardData(13); let mut s = String::new(); if !g.is_null() { let p = GlobalLock(g) as *const u16; if !p.is_null() { s = from_w(std::slice::from_raw_parts(p, GlobalSize(g) / 2)); GlobalUnlock(g); } } CloseClipboard(); s } }

/// Asks a question. None if cancelled, otherwise whether the extra box was ticked.
pub fn ask(owner: HWND, title: &str, t: &str, yes: Option<&str>, check: Option<&str>) -> Option<bool> {
    let more = 20 * (t.matches('\n').count() as i32 - 2).clamp(0, 8); let f = Form::new(owner, title, (420, more + if check.is_some() { 160 } else { 130 }), false, false); f.label(10, t, Ink::Text, (16, 16, 388, 62 + more)); if let Some(c) = check { f.check(11, c, false, 16, 80 + more, 388); } let y = more + if check.is_some() { 118 } else { 88 };
    match yes { Some(yes) => ok_cancel(&f, y, 420, yes), None => { f.button(OK, "OK", 316, y, 92); } } let tick = Rc::new(Cell::new(false)); let k = tick.clone(); f.handler(On(move |f, id, _| if id == OK { k.set(f.checked(11)); f.end(OK) })); if f.modal(owner) { Some(tick.get()) } else { None }
}
pub fn say(owner: HWND, title: &str, t: &str) { ask(owner, title, t, None, None); }

pub fn add_url(owner: HWND, url: &str) -> Option<Data> {
    let f = Form::new(owner, "Enter new address to download", (560, 150), false, owner.is_null()); f.label(9, "Address", Ink::Text, (14, 14, 70, 24)); f.field(10, url, 90, 14, 456, false); f.check(11, "Use authorization", false, 90, 46, 180);
    f.label(9, "Login", Ink::Text, (90, 76, 46, 24)); f.field(12, "", 140, 76, 150, false); f.label(9, "Password", Ink::Text, (304, 76, 70, 24)); f.field(13, "", 376, 76, 170, true); f.enable(12, false); f.enable(13, false); ok_cancel(&f, 112, 560, "OK"); let out = Rc::new(RefCell::new(None)); let o = out.clone();
    struct H(Rc<RefCell<Option<Data>>>);
    impl Handler for H {
        fn opened(&self, f: &Rc<Form>) { f.focus(10); }
        fn command(&self, f: &Rc<Form>, id: i32, _: u32) {
            if id == 11 { let on = f.checked(11); f.enable(12, on); f.enable(13, on); if on { f.focus(12); } } if id != OK { return; }
            let mut t = f.text(10).trim().to_string(); if !t.is_empty() && !t.contains("://") && !crate::bt::is_magnet(&t) { t = format!("https://{t}"); } if !http::is_url(&t) && !crate::bt::is_magnet(&t) { return say(f.hwnd(), "Address", "That isn't an address PDM can download from. It needs to start with http://, https://, ftp:// or magnet:."); } if crate::tube::other_page(&t) { return say(f.hwnd(), "Address", "PDM can download single YouTube videos. Open the video you want and copy its address."); }
            let mut d = Data { url: t, ..Default::default() }; if f.checked(11) { d.user = f.text(12); d.password = f.text(13); } *self.0.borrow_mut() = Some(d); f.end(OK);
        }
    }
    f.handler(H(o)); f.modal(owner); let r = out.borrow_mut().take(); r
}

/// What was typed into the login window: name, password, and whether to keep them.
pub type Typed = Rc<RefCell<Option<((String, String), bool)>>>;
/// The window that asks for a server's login. It is not shown yet; `notify` gets a message from it when it closes.
pub fn login(owner: HWND, eng: &Engine, d: &Data, at: &str, refused: bool, notify: Option<(HWND, u32)>) -> (Rc<Form>, Typed) {
    struct H(Typed, Option<(HWND, u32)>, bool);
    impl Handler for H {
        fn opened(&self, f: &Rc<Form>) { if self.1.is_some() && owner_of(f).is_null() { unsafe { SetWindowPos(f.hwnd(), HWND_TOPMOST, 0, 0, 0, 0, SWP_NOMOVE | SWP_NOSIZE | SWP_NOACTIVATE); } } f.focus(if self.2 { 13 } else { 12 }); }
        fn command(&self, f: &Rc<Form>, id: i32, _: u32) { if id != OK { return; } let u = f.text(12).trim().to_string(); if u.is_empty() { return f.focus(12); } *self.0.borrow_mut() = Some(((u, f.text(13)), f.checked(14))); f.end(OK); }
        fn closed(&self, _: &Form) { if let Some((h, m)) = self.1 { unsafe { PostMessageW(h, m, 0, 0); } } }
    }
    let host = at.split_once("://").map_or(at, |x| x.1); let u = http::Url::parse(at); let user = if d.user.is_empty() { u.as_ref().and_then(|u| eng.cfg().login_for(&u.host).map(|l| l.user.clone())).unwrap_or_default() } else { d.user.clone() };
    let f = Form::new(owner, "Login needed", (440, 226), false, owner.is_null()); f.label(10, &if refused { format!("{host} didn't accept that login. Check it and try again.") } else { format!("{host} needs a login for this download.") }, if refused { Ink::Bad } else { Ink::Text }, (16, 12, 408, 24)); f.label(11, &d.file, Ink::Sub, (16, 36, 408, 24));
    f.label(9, "Login", Ink::Text, (16, 70, 76, 24)); f.field(12, &user, 96, 70, 328, false); f.label(9, "Password", Ink::Text, (16, 102, 76, 24)); f.field(13, "", 96, 102, 328, true); f.check(14, "Remember it for this site", false, 96, 132, 328); if !u.is_some_and(|u| u.https) { f.label(15, "The connection to this server isn't encrypted.", Ink::Sub, (96, 156, 328, 24)); }
    ok_cancel(&f, 188, 440, "Log in"); let out = Typed::default(); f.handler(H(out.clone(), notify, !user.is_empty())); (f, out)
}
fn owner_of(f: &Form) -> HWND { unsafe { GetWindow(f.hwnd(), GW_OWNER) } }
/// Gets the login a server wants for `d`, from the user unless it is known already. True if it is worth trying again.
pub fn sign_in(f: &Rc<Form>, eng: &Arc<Engine>, d: &RefCell<Data>, at: &str, refused: bool) -> bool {
    let now = d.borrow().clone(); if let Some(x) = eng.known_login(at, (&now.user, &now.password)) { d.borrow_mut().sign(at, x); return true; }
    let (g, out) = login(f.hwnd(), eng, &now, at, refused, None); g.modal(f.hwnd()); let Some((x, keep)) = out.take() else { return false }; eng.give_login(at, x.clone(), keep); d.borrow_mut().sign(at, x); !f.hwnd().is_null()
}

/// The Download File Info window. The second value is the queue when the user chose "download later".
pub fn file_info(owner: HWND, eng: &Arc<Engine>, d: Data) -> Option<(Data, Option<String>)> {
    let c = eng.cfg(); let names = c.category_names(); let names: Vec<&str> = names.iter().map(|s| s.as_str()).collect(); let queues: Vec<&str> = c.queues.iter().map(|q| q.name.as_str()).collect();
    let mut d = d; if d.user.is_empty() { if let Some((u, n, p)) = http::split_login(&d.url) { d.url = u; d.user = n; d.password = p; } } if d.file.is_empty() { d.file = http::name_from("", &d.url, &d.url, ""); } d.category = c.category_of(&d.file); let f = Form::new(owner, "Download File Info", (600, 218), false, owner.is_null());
    f.label(9, "URL", Ink::Text, (14, 14, 80, 24)); f.plain(10, &d.url, 100, 14, 396); f.label(9, "Category", Ink::Text, (14, 46, 80, 24)); f.combo(11, &names, &d.category, 100, 46, 160); if queues.len() > 1 { f.label(9, "Queue for later", Ink::Text, (272, 46, 100, 24)); f.combo(19, &queues, MAIN, 372, 46, 128); } f.label(9, "Save As", Ink::Text, (14, 80, 80, 24)); f.field(12, "", 100, 80, 362, false); f.button(13, "...", 468, 78, 32);
    f.label(9, "Description", Ink::Text, (14, 114, 80, 24)); f.field(14, "", 100, 114, 400, false); f.label(15, if d.captured { "From your browser" } else { "Checking the file..." }, Ink::Sub, (100, 144, 486, 24)); f.canvas(16, (524, 26, 44, 44)); f.label(17, &if d.size > 0 { app::size(d.size) } else { String::new() }, Ink::Text, (516, 78, 80, 24)); f.face(17, Face::Bold);
    f.button(18, "Download Later", 100, 178, 130); f.button(OK, "Start Download", 240, 178, 130); f.button(CANCEL, "Cancel", 496, 178, 92);
    struct H { eng: Arc<Engine>, d: Rc<RefCell<Data>>, later: Rc<RefCell<Option<String>>>, edited: Cell<bool>, picked: Cell<bool>, busy: Cell<bool>, stop: Arc<http::Stop> }
    impl H { fn fill(&self, f: &Form) { let p = { let d = self.d.borrow(); self.eng.cfg().folder_for(&d.category).join(&d.file).display().to_string() }; self.busy.set(true); f.set(12, &p); send(f.item(12), EM_SETSEL, p.encode_utf16().count(), -1); self.busy.set(false); }
        fn probe(&self, f: &Form) { let d = self.d.borrow().clone(); let r = request(&d, &self.eng.cfg(), &d.url); let (h, stop) = (f.hwnd() as usize, self.stop.clone());
            let _ = std::thread::Builder::new().stack_size(512 << 10).spawn(move || { let x = net::first(&r, &stop).map(|x| x.0); let p = Box::into_raw(Box::new(x)); unsafe { if PostMessageW(h as HWND, WM_APP + 10, 0, p as isize) == 0 { drop(Box::from_raw(p)); } } }); }
        fn take(&self, f: &Form) -> bool {
            let Some((dir, file)) = split_path(&f.text(12)) else { say(f.hwnd(), "Save As", "Choose a folder and file name to save to."); return false };
            let mut d = self.d.borrow_mut(); d.folder = dir; d.file = file; d.category = f.choice(11); d.description = f.text(14).trim().into(); true } }
    impl Handler for H {
        fn opened(&self, f: &Rc<Form>) {
            self.fill(f); if self.d.borrow().captured { unsafe { SetWindowPos(f.hwnd(), HWND_TOPMOST, 0, 0, 0, 0, SWP_NOMOVE | SWP_NOSIZE | SWP_NOACTIVATE); } return; }   // the browser already told us what it knows; asking again could use up a one-time link
            self.probe(f);
        }
        fn message(&self, f: &Rc<Form>, m: u32, _: WPARAM, l: LPARAM) {
            if m != WM_APP + 10 { return; } let x = unsafe { *Box::from_raw(l as *mut Result<http::Info, http::Error>) };
            let i = match x { Err(e) => { f.ink(15, Ink::Bad); f.set(15, &e.explain()); if let http::Error::Login { at, refused } = e { if sign_in(f, &self.eng, &self.d, &at, refused) { f.ink(15, Ink::Sub); f.set(15, "Checking the file..."); self.probe(f); } } return; } Ok(i) => i }; f.set(17, &app::size(i.size)); f.set(15, if i.resumable { "This download can be paused and resumed." } else { "This server doesn't support resuming." });
            if !self.edited.get() { { let mut d = self.d.borrow_mut(); d.file = i.name; if !self.picked.get() { d.category = self.eng.cfg().category_of(&d.file); } } let c = self.d.borrow().category.clone(); f.choose(11, &c); self.fill(f); f.redraw(16); }
        }
        fn draw(&self, _: i32, dc: HDC, r: RECT) { draw_big(dc, r, file_icon(&self.d.borrow().file, true)); }
        fn command(&self, f: &Rc<Form>, id: i32, code: u32) {
            match id {
                11 if code == CBN_SELCHANGE => { self.picked.set(true); self.d.borrow_mut().category = f.choice(11); if !self.edited.get() { self.fill(f); } }
                12 if code == EN_CHANGE && !self.busy.get() => self.edited.set(true),
                13 => if let Some(p) = pick_file(f.hwnd(), &f.text(12)) { f.set(12, &p); self.edited.set(true); },
                18 | OK => if self.take(f) { *self.later.borrow_mut() = (id == 18).then(|| { let q = f.choice(19); if q.is_empty() { MAIN.into() } else { q } }); f.end(OK); }, _ => {}
            }
        }
        fn closed(&self, _: &Form) { self.stop.stop(); }
    }
    let d = Rc::new(RefCell::new(d)); let later = Rc::new(RefCell::new(None)); f.handler(H { eng: eng.clone(), d: d.clone(), later: later.clone(), edited: Cell::default(), picked: Cell::default(), busy: Cell::default(), stop: Arc::default() }); if f.modal(owner) { let x = d.borrow().clone(); Some((x, later.borrow_mut().take())) } else { None }
}

/// Splits what was typed into a folder and a file name.
pub fn split_path(t: &str) -> Option<(PathBuf, String)> { let p = PathBuf::from(t.trim()); if !p.is_absolute() || t.trim().ends_with(['\\', '/']) { return None; } Some((p.parent()?.into(), p.file_name()?.to_string_lossy().into_owned())) }
pub fn pick_file(owner: HWND, now: &str) -> Option<String> {
    unsafe { let p = Path::new(now); let mut b = vec![0u16; 4096]; let n = w(&p.file_name().map_or(String::new(), |n| n.to_string_lossy().into_owned())); b[..n.len()].copy_from_slice(&n); let dir = w(&p.parent().map_or(String::new(), |d| d.display().to_string())); let filter = w("All files|*.*||").iter().map(|&c| if c == b'|' as u16 { 0 } else { c }).collect::<Vec<_>>();
        let mut o: OPENFILENAMEW = zeroed(); o.lStructSize = size_of::<OPENFILENAMEW>() as u32; o.hwndOwner = owner; o.lpstrFile = b.as_mut_ptr(); o.nMaxFile = 4096; o.lpstrInitialDir = dir.as_ptr(); o.lpstrFilter = filter.as_ptr(); o.Flags = OFN_EXPLORER | OFN_NOCHANGEDIR | OFN_HIDEREADONLY | OFN_PATHMUSTEXIST; if GetSaveFileNameW(&mut o) != 0 { Some(from_w(&b)) } else { None } }
}
/// Opens a file chooser for an existing file. `filter` is "Description|*.a;*.b".
pub fn pick_open(owner: HWND, filter: &str) -> Option<String> { unsafe { let mut b = vec![0u16; 4096]; let filter: Vec<u16> = w(&format!("{filter}|All files|*.*||")).iter().map(|&c| if c == b'|' as u16 { 0 } else { c }).collect(); let mut o: OPENFILENAMEW = zeroed(); o.lStructSize = size_of::<OPENFILENAMEW>() as u32; o.hwndOwner = owner; o.lpstrFile = b.as_mut_ptr(); o.nMaxFile = 4096; o.lpstrFilter = filter.as_ptr(); o.Flags = OFN_EXPLORER | OFN_NOCHANGEDIR | OFN_HIDEREADONLY | OFN_FILEMUSTEXIST; if GetOpenFileNameW(&mut o) != 0 { Some(from_w(&b)) } else { None } } }
fn pick_program(owner: HWND) -> Option<String> { pick_open(owner, "Programs|*.exe") }
pub fn pick_folder(owner: HWND, now: &str, title: &str) -> Option<String> {
    unsafe extern "system" fn cb(h: HWND, m: u32, _: LPARAM, d: LPARAM) -> i32 { if m == BFFM_INITIALIZED { SendMessageW(h, BFFM_SETSELECTIONW, 1, d); } 0 }
    unsafe { let n = w(now); let t = w(title); let mut i: BROWSEINFOW = zeroed(); i.hwndOwner = owner; i.lpszTitle = t.as_ptr(); i.ulFlags = BIF_RETURNONLYFSDIRS | BIF_NEWDIALOGSTYLE; i.lpfn = Some(cb); i.lParam = n.as_ptr() as isize; let p = SHBrowseForFolderW(&i); if p.is_null() { return None; } let mut b = [0u16; 1024]; let ok = SHGetPathFromIDListW(p, b.as_mut_ptr()); CoTaskMemFree(p as *const c_void); if ok != 0 { Some(from_w(&b)) } else { None } }
}

pub fn open_file(owner: HWND, d: &Data) {
    let p = d.path(); if !p.exists() { return say(owner, "Open", &format!("The file has been moved or deleted:\n{}", p.display())); }
    unsafe { if ShellExecuteW(owner, null(), w(&p.display().to_string()).as_ptr(), null(), w(&d.folder.display().to_string()).as_ptr(), SW_SHOWNORMAL) as isize <= 32 { let e = std::io::Error::last_os_error(); if e.raw_os_error() != Some(1223) { say(owner, "Open", &e.to_string()); } } }
}
pub fn open_folder(owner: HWND, d: &Data) {
    let p = d.path(); let a = if p.exists() { format!("/select,\"{}\"", p.display()) } else if d.folder.exists() { format!("\"{}\"", d.folder.display()) } else { return say(owner, "Open folder", &format!("The folder no longer exists:\n{}", d.folder.display())) }; unsafe { ShellExecuteW(owner, null(), w(&windows_folder().join("explorer.exe").display().to_string()).as_ptr(), w(&a).as_ptr(), null(), SW_SHOWNORMAL); }
}

// ---- progress ---------------------------------------------------------------------------------
pub struct Progress { eng: Arc<Engine>, item: Arc<Item>, rows: RefCell<Vec<[String; 3]>>, details: Cell<bool>, tall: Cell<i32>, exit: Rc<Cell<bool>>, bar: Glide }
/// A value that glides towards its target instead of jumping.
#[derive(Default)] pub struct Glide { at: Cell<f64>, when: Cell<Option<Instant>>, drawn: Cell<f64>, moving: Cell<bool> }
impl Glide {
    pub fn value(&self) -> f64 { self.at.get() }
    /// Moves one frame. True if the change is worth drawing on a bar `width` pixels wide.
    pub fn step(&self, to: f64, width: i32, seconds: f64) -> bool {
        let now = Instant::now(); let dt = self.when.replace(Some(now)).map(|t| (now - t).as_secs_f64()); let mut x = self.at.get(); match dt { Some(dt) if to >= x && dt < 1.0 => { x += (to - x) * (1.0 - (-dt / seconds).exp()); if (to - x) * (width as f64) < 0.02 { x = to; } } _ => x = to }
        self.at.set(x); self.moving.set(x != to); if ((x - self.drawn.get()) * width as f64).abs() < 0.03 && x != to { return false; } if x == self.drawn.get() { return false; } self.drawn.set(x); true
    }
}
const FOLDED: i32 = 298; /** The arrow in the title bar. */ pub const HIDE: i32 = 34;
impl Rows for Progress { fn cell(&self, r: usize, c: usize) -> String { self.rows.borrow().get(r).map_or(String::new(), |x| x[c].clone()) } }
/// Opens the window for one download. The returned cell says whether to exit when it finishes.
pub fn progress(eng: &Arc<Engine>, item: &Arc<Item>, activate: bool) -> (Rc<Form>, Rc<Cell<bool>>) {
    let c = eng.cfg(); let f = Form::new(null_mut(), "", (520, 562), true, true); f.tabs(&["Download status", "Speed Limiter", "Options on completion"]); f.page(0); f.plain(10, &item.get().url, 14, 46, 492);
    for (i, n) in ["Status", "File size", "Downloaded", "Transfer rate", "Time left", "Resume capability"].iter().enumerate() { let y = 72 + 22 * i as i32; f.label(if i == 5 { 17 } else { 9 }, if i == 5 && item.get().kind == "torrent" { "People" } else { n }, Ink::Sub, (14, y, 130, 22)); f.label(11 + i as i32, "", if i == 0 { Ink::Accent } else { Ink::Text }, (150, y, 356, 22)); } f.canvas(20, (14, 216, 492, 16));
    f.page(1); f.check(21, "Limit download speed", c.limit_on, 14, 50, 300); f.label(9, "Maximum speed", Ink::Text, (34, 82, 110, 24)); f.field(22, &(c.speed_limit / 1024).to_string(), 150, 82, 80, false); f.label(9, "KB/s", Ink::Text, (238, 82, 60, 24)); f.label(9, "This limit is shared by all downloads.", Ink::Sub, (34, 110, 400, 24)); let own = item.get().limit / 1024; f.check(31, "Limit only this download", own > 0, 14, 146, 300); f.label(9, "Maximum speed", Ink::Text, (34, 178, 110, 24)); f.field(32, &(if own > 0 { own } else { 500 }).to_string(), 150, 178, 80, false); f.label(9, "KB/s", Ink::Text, (238, 178, 60, 24));
    f.page(2); f.check(23, "Show the download complete window", c.show_complete, 14, 50, 400); f.check(24, "Exit PDM when this download finishes", false, 14, 80, 400); f.page(-1);
    f.button(25, "<< Hide details", 14, 258, 120); if item.get().kind == "torrent" { f.button(33, "Files...", 142, 258, 90); } f.button(26, "Pause", 304, 258, 98); f.button(27, "Cancel", 408, 258, 98); f.label(28, if item.get().kind == "torrent" { "Pieces received, and people connected" } else { "Start positions and download progress by connections" }, Ink::Sub, (14, 294, 400, 24)); f.canvas(29, (14, 318, 492, 18)); f.list(30, &[("N.", 40, false), ("Downloaded", 120, false), ("Info", 310, false)], (14, 344, 492, 206)); f.main_button(0); f.arrow(HIDE, "Hide to tray", "Hide this window in the tray. The download goes on.");
    let exit = Rc::new(Cell::new(false)); f.handler(Progress { eng: eng.clone(), item: item.clone(), rows: RefCell::default(), details: Cell::new(true), tall: Cell::new(0), exit: exit.clone(), bar: Glide::default() }); f.show_page(0);
    if let Some((a, b)) = c.progress_size.split_once(',').and_then(|(a, b)| Some((a.parse::<i32>().ok()?, b.parse::<i32>().ok()?))) { unsafe { SetWindowPos(f.hwnd(), null_mut(), 0, 0, a.clamp(200, 10000), b.clamp(200, 10000), SWP_NOMOVE | SWP_NOZORDER | SWP_NOACTIVATE); } } show_at(&f, null_mut(), activate); (f, exit)
}
impl Progress {
    fn pull(&self, f: &Rc<Form>) {
        let d = self.item.get().clone(); let st = d.status; let pct = format!("{}% ", (d.fraction() * 100.0) as i32); let t = (if d.size > 0 || !d.kind.is_empty() { pct } else { String::new() }) + &d.file; f.title(&t);
        let (on, part) = match st { Status::Complete => (Task::Off, 0.0), Status::Error => (Task::Bad, if d.fraction() > 0.0 { d.fraction() } else { 1.0 }), x if !x.active() || self.eng.capped_until().is_some() => (Task::Paused, d.fraction()), _ if d.size > 0 || d.fraction() > 0.0 => (Task::On, d.fraction()), _ => (Task::Busy, 0.0) }; task(f.hwnd(), on, part);
        f.ink(11, match st { Status::Error => Ink::Bad, Status::Complete => Ink::Good, _ => Ink::Accent }); f.set(11, &match st { Status::Error => d.error.clone(), Status::Downloading => match self.eng.capped_until() { Some(t) => format!("Data limit reached. Continues at {}", app::time(t)), None if !d.note.is_empty() => d.note.clone(), None if d.kind == "torrent" => if d.segments.first().is_some_and(|s| s.doing == Doing::Checking) { "Checking the files that are already here...".into() } else if self.item.swarm().is_some_and(|s| s.faces().is_empty()) { "Looking for people who have this...".into() } else { "Receiving data...".into() }, None if !d.kind.is_empty() && d.parts.0 == d.parts.1 && d.parts.1 > 0 => "Joining the video...".into(), None => "Receiving data...".into() }, Status::Connecting if !d.note.is_empty() => d.note.clone(), _ => app::status(&d) }); let n = d.done(); let film = matches!(d.kind.as_str(), "hls" | "dash" | crate::tube::KIND); let swarm = self.item.swarm(); f.set(12, &if film && d.size < 0 { if d.parts.0 > 0 { format!("About {}", app::size((n as f64 / d.fraction()) as i64)) } else { String::new() } } else { app::size(d.size) }); f.set(13, &if film && st != Status::Complete { format!("{}  (piece {} of {})", app::size(n), d.parts.0, d.parts.1) } else if d.size > 0 { format!("{}  ({})", app::size(n), app::percent(&d)) } else { app::size(n) });
        f.set(14, &app::rate(d.speed)); f.set(15, &app::left(d.seconds_left())); f.set(16, if st == Status::Connecting || d.size < 0 && n == 0 && d.kind.is_empty() { "" } else if d.resumable { "Yes" } else { "No" }); if d.kind == "torrent" { let t = match &swarm { Some(s) => { let v = s.faces(); let up: f64 = v.iter().map(|f| f.rate_up).sum(); let mut t = format!("{} connected, {} found", v.len(), s.known()); if up >= 1.0 { t += &format!("   |   Uploading {}", app::rate(up)); } let c = s.complaint(); if v.is_empty() && !c.is_empty() { t += &format!("   |   {c}"); } t } None => String::new() }; f.set(16, &t); } if self.bar.when.get().is_none() { self.bar.step(d.fraction(), 1000, 1.0); } if st.active() || self.bar.at.get() != d.fraction() { if animations() { f.animate(true); } else { self.bar.at.set(d.fraction()); } } f.set(26, if st.active() { "Pause" } else if st == Status::Complete { "Close" } else { "Start" }); f.redraw(20); if !self.details.get() { return; } f.redraw(29);
        let mut segs = d.segments; segs.sort_by_key(|s| s.start); let rows: Vec<[String; 3]> = if d.kind == "torrent" { swarm.map_or(vec![], |s| s.faces()).into_iter().enumerate().map(|(i, p)| { let mut t = format!("{}   {}   {}%", p.who, p.client, (p.done * 100.0) as i32); if p.rate_down >= 1.0 { t += &format!("   {}", app::rate(p.rate_down)); } if p.rate_up >= 1.0 { t += &format!("   \u{2191} {}", app::rate(p.rate_up)); } [(i + 1).to_string(), app::size(p.down), t] }).collect() } else { segs.iter().filter(|s| s.active || !s.done() && !st.active() && d.kind.is_empty()).enumerate().map(|(i, s)| [(i + 1).to_string(), app::size(s.pos - s.start), if s.active { s.doing.text() } else { "Stopped".into() }]).collect() };
        let old = self.rows.replace(rows); let (h, new) = (f.item(30), self.rows.borrow().len()); if old.len() != new { send(h, LVM_SETITEMCOUNT, new, LVSICF_NOSCROLL as isize); self.fit(f); } if *self.rows.borrow() != old { unsafe { InvalidateRect(h, null(), 0); } }
    }
    fn fit(&self, f: &Form) { let h = f.item(30); let x = client(h).right - send(h, LVM_GETCOLUMNWIDTH, 0, 0) as i32 - send(h, LVM_GETCOLUMNWIDTH, 1, 0) as i32; if x > 50 && send(h, LVM_GETCOLUMNWIDTH, 2, 0) as i32 != x { send(h, LVM_SETCOLUMNWIDTH, 2, x as isize); } }
    fn extra(f: &Form) -> (i32, i32) { unsafe { let mut r: RECT = zeroed(); GetWindowRect(f.hwnd(), &mut r); let c = client(f.hwnd()); (r.right - r.left - c.right, r.bottom - r.top - c.bottom) } }
    /// Hides or shows the connection details. While hidden, only the width can change.
    fn fold(&self, f: &Rc<Form>) {
        unsafe { if IsZoomed(f.hwnd()) != 0 { ShowWindow(f.hwnd(), SW_RESTORE); } let c = client(f.hwnd()); let (x, y) = Self::extra(f); let on = !self.details.get(); if !on { self.tall.set(c.bottom); } self.details.set(on);
            for i in 28..=30 { f.visible(i, on); } f.set(25, if on { "<< Hide details" } else { "Show details >>" }); SetWindowPos(f.hwnd(), null_mut(), 0, 0, c.right + x, if on { self.tall.get() } else { s(FOLDED) } + y, SWP_NOMOVE | SWP_NOZORDER | SWP_NOACTIVATE); } self.pull(f);
    }
}
impl Handler for Progress {
    fn opened(&self, f: &Rc<Form>) { let c = client(f.hwnd()); self.resized(f, c.right, c.bottom); self.fit(f); self.pull(f); f.timer(400); }
    fn tick(&self, f: &Rc<Form>) { if unsafe { IsIconic(f.hwnd()) } == 0 || self.item.get().status.active() { self.pull(f); } }
    fn frame(&self, f: &Rc<Form>) {
        let (to, st, film) = { let d = self.item.get(); (d.fraction(), d.status, !d.kind.is_empty()) }; if unsafe { IsIconic(f.hwnd()) != 0 || IsWindowVisible(f.hwnd()) == 0 } { return f.animate(false); }
        if self.bar.step(to, client(f.item(20)).right, if film { 0.45 } else { 0.2 }) { f.redraw(20); if self.details.get() { f.redraw(29); } } if !st.active() && !self.bar.moving.get() { f.animate(false); }
    }
    fn notify(&self, _: i32, l: LPARAM) -> Option<LRESULT> { unsafe { list_notify(l, self) } }
    fn draw(&self, id: i32, dc: HDC, r: RECT) {
        let (p, d) = (pal(), self.item.get()); fill(dc, r, p.field); let at = |n: i64| n as f64 / d.size.max(1) as f64 * r.right as f64;
        let have = if id == 29 && d.kind == "torrent" && d.status != Status::Complete { self.item.swarm().map(|s| s.have()) } else { None };
        if let Some(h) = have.filter(|h| !h.is_empty()) { let n = h.len() as f64; let w = r.right.max(1); for x in 0..w { let (a, b) = ((x as f64 / w as f64 * n) as usize, (((x + 1) as f64 / w as f64 * n).ceil() as usize).min(h.len())); let k = h[a..b.max(a + 1).min(h.len())].iter().filter(|x| **x).count(); if k > 0 { fill(dc, rect(x, 0, x + 1, r.bottom), blend(p.field, p.accent, k as f32 / (b - a).max(1) as f32)); } } }
        else if id == 20 || d.status == Status::Complete || !d.kind.is_empty() { span(dc, r, 0.0, r.right as f64 * self.bar.value(), p.accent, p.field); } else if d.size > 0 { for g in &d.segments { let x = at(g.pos); span(dc, r, at(g.start), x, p.accent, p.field); if g.active { span(dc, r, x, x + s(2) as f64, p.warn, p.field); } } } if modern() { corners(dc, r, s(6), p.bg, p.line); } else { frame(dc, r, p.line); }
    }
    fn resized(&self, f: &Form, w: i32, h: i32) {
        let m = s(14); let x = w - 2 * m; if f.item(30).is_null() { return; } let mv = |id, l, wd| { let r = place(f.item(id), f.hwnd()); f.move_to(id, l, r.top, wd, r.bottom - r.top); }; mv(10, m, x); for i in 11..=16 { mv(i, s(150), w - s(150) - m); } mv(20, m, x); mv(29, m, x); mv(26, w - m - s(202), s(98)); mv(27, w - m - s(98), s(98));
        if self.details.get() { f.move_to(30, m, s(344), x, (h - s(356)).max(0)); self.fit(f); }
    }
    fn min_max(&self, f: &Form, m: &mut MINMAXINFO) { let (x, y) = Self::extra(f); let on = self.details.get(); m.ptMinTrackSize = POINT { x: s(400) + x, y: s(if on { 440 } else { FOLDED }) + y }; if !on { m.ptMaxTrackSize.y = s(FOLDED) + y; } }
    fn command(&self, f: &Rc<Form>, id: i32, code: u32) {
        match id {
            21 | 22 if id == 21 || code == EN_CHANGE => { let v = f.text(22).trim().parse::<i64>().ok().filter(|v| (1..100_000_000).contains(v)).unwrap_or(0) * 1024; let on = f.checked(21) && v > 0; let c = self.eng.cfg(); if c.speed_limit != v || c.limit_on != on { self.eng.configure(|c| { c.speed_limit = v; c.limit_on = on; }); } }
            HIDE => unsafe { ShowWindow(f.hwnd(), SW_HIDE); self.pull(f); PostMessageW(app::hwnd(), app::PULL, 0, 0); },
            31 | 32 if id == 31 || code == EN_CHANGE => { let v = f.text(32).trim().parse::<i64>().ok().filter(|v| (1..100_000_000).contains(v)).unwrap_or(0) * 1024; self.item.set_limit(if f.checked(31) { v } else { 0 }); }
            23 => { let on = f.checked(23); self.eng.configure(|c| c.show_complete = on); } 24 => self.exit.set(f.checked(24)), 25 => self.fold(f), 33 => { tools::files(f.hwnd(), &self.eng, &self.item); self.pull(f); }
            26 => { let st = self.item.get().status; if st.active() { self.eng.stop(&self.item); } else if st == Status::Complete { return f.close(); } else { self.eng.start(&self.item); } self.pull(f); } 27 => { self.eng.stop(&self.item); f.close(); } _ => {}
        }
    }
    fn message(&self, f: &Rc<Form>, _: u32, _: WPARAM, _: LPARAM) { self.pull(f); }
}
/// Remembers the progress window's size for next time.
pub fn remember_size(eng: &Engine, h: HWND) { unsafe { let mut p: WINDOWPLACEMENT = zeroed(); p.length = size_of::<WINDOWPLACEMENT>() as u32; GetWindowPlacement(h, &mut p); let r = p.rcNormalPosition; if client(h).bottom != s(FOLDED) { let v = format!("{},{}", r.right - r.left, r.bottom - r.top); if eng.cfg().progress_size != v { eng.configure(|c| c.progress_size = v); } } } }

/// The finished window. Its icon and the box at the bottom are the file itself: they can be dragged into a folder or another program.
struct Finished { eng: Arc<Engine>, item: Arc<Item>, icons: [HICON; 2] }
const GRIP: i32 = 16;
impl Handler for Finished {
    fn command(&self, f: &Rc<Form>, id: i32, code: u32) {
        match id { 11 => { let off = f.checked(11); self.eng.configure(|c| c.show_complete = !off); } OK | 14 => { let d = self.item.get().clone(); if id == OK { open_file(f.hwnd(), &d); } else { open_folder(f.hwnd(), &d); } f.close(); } 8 | GRIP if code == PULLED => drag_out(f.hwnd(), std::slice::from_ref(&self.item)), _ => {} }
    }
    fn draw(&self, id: i32, dc: HDC, r: RECT) {
        if id != GRIP { return draw_big(dc, r, self.icons[0]); } let p = pal(); boxed(dc, r, p.field, p.line, p.bg); let z = s(16); let t = "Drag and drop"; let x = (r.right - z - s(7) - text_width(t, Face::Normal)) / 2;
        unsafe { DrawIconEx(dc, x, (r.bottom - z) / 2, self.icons[1], z, z, 0, null_mut(), DI_NORMAL); } text(dc, t, rect(x + z + s(7), 0, r.right, r.bottom), p.text, Face::Normal, LINE);
    }
}
/// Lets the user drag the files of finished downloads somewhere.
pub fn drag_out(owner: HWND, items: &[Arc<Item>]) {
    if drag::out(owner, items) { return; } if let Some(p) = items.iter().find_map(|i| { let d = i.get(); (d.status == Status::Complete).then(|| d.path()) }) { say(owner, "Drag and drop", &format!("The file has been moved or deleted:\n{}", p.display())); }
}

pub fn complete(eng: &Arc<Engine>, item: &Arc<Item>) -> Rc<Form> {
    let d = item.get().clone(); let f = Form::new(null_mut(), "Download complete", (520, 206), false, true); f.grip(8, "", (14, 14, 36, 36)); f.grip(GRIP, "Drag and drop", (244, 166, 150, 28)); f.label(10, "Download complete", Ink::Text, (60, 10, 440, 26)); f.face(10, Face::Big); f.label(9, &format!("Downloaded {}", app::size(d.size)), Ink::Sub, (60, 34, 440, 24)); f.label(15, &d.note, Ink::Sub, (314, 130, 200, 24));
    f.label(9, "Address", Ink::Text, (14, 66, 80, 24)); f.plain(12, &d.url, 100, 66, 406); f.label(9, "Saved as", Ink::Text, (14, 94, 80, 24)); f.plain(13, &d.path().display().to_string(), 100, 94, 406); f.check(11, "Don't show this window again", false, 14, 130, 300);
    f.button(OK, "Open", 14, 166, 92); f.button(14, "Open folder", 114, 166, 110); f.button(CANCEL, "Close", 414, 166, 92);
    let n = if d.path().is_dir() { "/" } else { &d.file }; f.handler(Finished { eng: eng.clone(), item: item.clone(), icons: [file_icon(n, true), file_icon(n, false)] }); show_at(&f, null_mut(), false); f
}

pub fn properties(owner: HWND, eng: &Arc<Engine>, item: &Arc<Item>) {
    let d = item.get().clone(); let lock = d.status.active() || d.status == Status::Complete || d.kind == "torrent"; let f = Form::new(owner, "File properties", (560, 268), false, false); f.canvas(8, (14, 12, 36, 36)); f.label(10, &d.file, Ink::Text, (60, 18, 480, 24)); f.face(10, Face::Bold);
    let row = |n: &str, y| { f.label(9, n, Ink::Sub, (14, y, 90, 24)); }; row("Status", 58); f.label(9, &if d.status == Status::Error { d.error.clone() } else { app::status(&d) }, Ink::Text, (110, 58, 436, 24)); row("Size", 82); f.label(9, &app::size(d.size), Ink::Text, (110, 82, 436, 24)); row("Save to", 106); f.plain(11, &d.path().display().to_string(), 110, 106, 436);
    row("Address", 134); row("Referer", 164); if lock { f.plain(12, &d.url, 110, 134, 436); f.plain(13, &d.referer, 110, 164, 436); } else { f.field(12, &d.url, 110, 134, 436, false); f.field(13, &d.referer, 110, 164, 436, false); } row("Description", 194); f.field(14, &d.description, 110, 194, 436, false); ok_cancel(&f, 230, 560, "OK"); let (e, i) = (eng.clone(), item.clone());
    f.handler(WithIcon(file_icon(&d.file, true), move |f, id, _| if id == OK {
        let u = f.text(12).trim().to_string(); if !lock && !http::is_url(&u) { return say(f.hwnd(), "Address", "The address needs to start with http://, https:// or ftp://."); }
        { let mut d = i.get(); if !lock && d.url != u { d.url = u; d.final_url.clear(); if !d.login_at.is_empty() { d.login_at.clear(); d.user.clear(); d.password.clear(); } } if !lock { d.referer = f.text(13).trim().into(); } d.description = f.text(14).trim().into(); } e.save(); f.end(OK);   // a fresh link for an expired one; progress is kept
    })); f.modal(owner);
}

pub fn options(owner: HWND, eng: &Arc<Engine>) -> bool {
    let c = eng.cfg(); let f = Form::new(owner, "Options", (560, 400), false, false); f.tabs(&["General", "Save to", "Connection", "Browser", "More", "Torrents"]); let t = |s: &str, x, y, w| { f.label(9, s, Ink::Text, (x, y, w, 24)); };
    f.page(0); t("Theme", 16, 50, 90); f.combo(10, &theme_names(), &c.theme, 110, 50, 160); t("Interface", 296, 50, 70); f.combo(71, &app::LOOK_NAMES, if c.look == app::LOOK_NAMES[1] { &c.look } else { app::LOOK_NAMES[0] }, 370, 50, 160); for (i, (n, on)) in [("Show the progress window when a download starts", c.show_progress), ("Show a window when a download completes", c.show_complete), ("Keep running in the tray when the window is closed", c.close_to_tray), ("Offer to download when I copy a link to a file", c.watch_clipboard)].iter().enumerate() { f.check(11 + i as i32, n, *on, 16, 88 + 30 * i as i32, 500); } let boot = scan::startup(); f.check(30, "Start with Windows", boot.is_some(), 16, 208, 150); f.combo(68, &scan::STARTS.map(|s| s.0), scan::STARTS[boot.unwrap_or(0)].0, 176, 208, 200); f.check(31, "Play a sound when a download finishes or fails", c.sounds, 16, 238, 500);
    f.page(1); t("Download folder", 16, 50, 110); f.field(15, &c.base_folder, 130, 50, 330, false); f.button(16, "Browse", 466, 48, 78); f.check(17, "Sort files into a folder for each category", c.category_folders, 16, 88, 490); f.button(32, "Edit categories...", 16, 124, 140);
    f.page(2); t("Connections per download", 16, 50, 210); f.combo(18, &["1", "2", "4", "8", "12", "16", "24", "32"], &c.connections.to_string(), 240, 50, 80); t("Retries before giving up", 16, 82, 210); f.combo(19, &["0", "5", "10", "20", "50", "100"], &c.retries.to_string(), 240, 82, 80); f.check(20, "Limit total speed to", c.limit_on, 16, 114, 210); f.field(21, &(c.speed_limit / 1024).to_string(), 240, 114, 80, false); t("KB/s", 328, 114, 60);
    f.check(33, "Limit data to", c.cap_on, 16, 146, 210); f.field(34, &c.cap_mb.to_string(), 240, 146, 80, false); t("MB every", 328, 146, 62); f.field(35, &c.cap_hours.to_string(), 394, 146, 50, false); t("hours", 452, 146, 60); t("Proxy", 16, 188, 90); f.combo(36, &["System", "None", "Manual"], &c.proxy_mode, 110, 188, 110); f.field(37, &c.proxy, 240, 188, 304, false); send(f.item(37), EM_SETCUEBANNER, 1, w("Address and port, like 192.168.1.5:8080").as_ptr() as isize); t("Proxy login", 110, 220, 110); f.field(38, &c.proxy_user, 240, 220, 145, false); f.field(39, &c.proxy_password.0, 399, 220, 145, true); f.button(40, "Site logins...", 16, 262, 120);
    f.page(3); f.label(22, "", Ink::Text, (16, 44, 300, 24)); f.face(22, Face::Bold); f.label(23, "", Ink::Text, (16, 68, 530, 84)); f.button(24, "Connect", 16, 156, 92); f.button(25, "Add to a browser...", 116, 156, 150); f.button(26, "Disconnect", 274, 156, 100);
    t("Take these file types", 16, 200, 140); f.field(41, &c.capture_types, 164, 200, 380, false); t("and any other file from", 16, 232, 146); f.field(42, &c.capture_from_mb.to_string(), 164, 232, 50, false); t("MB", 222, 232, 30); t("Never take from", 16, 264, 140); f.field(43, &c.capture_skip, 164, 264, 380, false); send(f.item(43), EM_SETCUEBANNER, 1, w("Websites, like example.com bank.example").as_ptr() as isize); t("Skip PDM while holding", 16, 296, 146); f.combo(44, &["Alt", "Ctrl", "Shift", "No key"], &c.skip_key, 164, 296, 90); f.check(45, "Show a button on videos", c.video_button, 280, 296, 264);
    f.page(4); f.check(46, "Scan finished files for viruses", c.scan_on, 16, 50, 400); t("Scanner", 16, 82, 90); f.field(47, &c.scanner, 110, 82, 350, false); send(f.item(47), EM_SETCUEBANNER, 1, w("Windows Defender").as_ptr() as isize); f.button(48, "Browse", 466, 80, 78); t("Its options", 16, 114, 90); f.field(49, &c.scanner_args, 110, 114, 350, false); send(f.item(49), EM_SETCUEBANNER, 1, w("\"%1\"  (%1 is the file)").as_ptr() as isize);
    t("FFmpeg", 16, 152, 90); f.field(50, &c.ffmpeg, 110, 152, 350, false); f.button(51, "Browse", 466, 150, 78); f.label(52, "", Ink::Sub, (110, 180, 434, 44)); f.check(69, "Look for new versions of PDM once a day", c.update_on, 16, 316, 320); f.button(70, "Check now...", 434, 314, 110); t("yt-dlp", 16, 230, 90); f.field(73, &c.ytdlp, 110, 230, 350, false); f.button(74, "Browse", 466, 228, 78); f.label(75, "", Ink::Sub, (110, 258, 434, 44));
    f.page(5); f.check(60, "Share finished torrents until I've given back", c.seed_on, 16, 50, 296); f.field(61, &c.seed_percent.to_string(), 316, 50, 56, false); t("% of their size", 380, 50, 120); t("Limit uploads to", 16, 82, 210); f.field(62, &(c.upload_limit / 1024).to_string(), 240, 82, 80, false); t("KB/s (0 for no limit)", 328, 82, 200); t("Connect to at most", 16, 114, 210); f.field(63, &c.torrent_peers.to_string(), 240, 114, 80, false); t("people per torrent", 328, 114, 200); f.check(64, "Find people without a tracker (DHT)", c.dht, 16, 146, 500); f.check(65, "Let others connect to me, on port", c.listen_on, 16, 178, 226); f.field(66, &c.listen_port.to_string(), 240, 178, 80, false); f.label(9, "Windows Firewall will ask", Ink::Sub, (328, 178, 200, 24));
    f.button(67, "Open torrents and magnet links with PDM...", 16, 218, 300); f.label(9, "With torrents you connect directly to other people, who can see your internet address. A proxy set in PDM is used for trackers only, not for these connections.", Ink::Sub, (16, 260, 528, 60)); f.page(-1); ok_cancel(&f, 362, 560, "OK");
    fn look(f: &Form, home: &Path) { let on = browser::connected(home); f.set(22, if on { "Ready for your browser" } else { "Not connected" }); f.enable(24, !on); f.enable(25, on); f.enable(26, on);
        f.set(23, if on { "PDM is ready to take downloads from Chrome, Edge, Brave, Firefox and other browsers based on Chromium. Each browser also needs PDM's extension. Add to a browser shows how, and takes about half a minute." } else { "Connect lets PDM's browser extension send downloads here, with the site's cookies so downloads that need a login work. It adds a small entry to your Windows user settings. Nothing is sent over the network." }); }
    fn film(f: &Form) { let t = f.text(50); let p = Some(t.trim()).filter(|t| !t.is_empty()).map(|t| media::program(t, "ffmpeg.exe")); f.set(52, &match &p { None => "Comes with PDM. Choose another one only if you need to.".into(), Some(Some(p)) => format!("Found: {}", p.display()), Some(None) => "Not found there, so PDM uses its own.".into() }); f.ink(52, if matches!(p, Some(None)) { Ink::Sub } else { Ink::Good }); }
    fn tubes(f: &Form, home: &Path) { let t = crate::tube::find(home, &f.text(73)); f.set(75, &match &t { Some(t) if t.own => "Ready for YouTube videos. PDM keeps it up to date.".into(), Some(t) => format!("Found: {}", t.exe.display()), None => "Not found. PDM offers to get it when you add a YouTube video.".into() }); f.ink(75, if t.is_some() { Ink::Good } else { Ink::Sub }); }
    fn more(f: &Form) { let m = f.choice(36) == "Manual"; for i in 37..=39 { f.enable(i, m); } let s = f.checked(46); for i in 47..=49 { f.enable(i, s); } f.enable(34, f.checked(33)); f.enable(35, f.checked(33)); f.enable(21, f.checked(20)); f.enable(66, f.checked(65)); f.enable(68, f.checked(30)); }
    look(&f, &eng.home); film(&f); tubes(&f, &eng.home); more(&f); f.show_page(0); let e = eng.clone();
    f.handler(On(move |f, id, code| match id {
        10 if code == CBN_SELCHANGE => { set_theme(&f.choice(10)); if let Some(a) = app::app() { a.skin(); } }   // shown at once; put back on Cancel
        71 if code == CBN_SELCHANGE => if let Some(a) = app::app() { a.restyle(f.choice(71) == app::LOOK_NAMES[1]); },
        16 => if let Some(p) = pick_folder(f.hwnd(), &f.text(15), SAVES) { f.set(15, &p); }, 24 => { if let Err(x) = browser::connect(&e.home) { say(f.hwnd(), "Browser", &format!("PDM couldn't connect: {x}")); } look(f, &e.home); } 25 => crate::install::add_to_browsers(f.hwnd(), &e.home), 26 => { browser::disconnect(); look(f, &e.home); }
        20 | 30 | 33 | 46 => more(f), 36 if code == CBN_SELCHANGE => more(f), 32 => { tools::categories(f.hwnd(), &e); } 40 => tools::logins(f.hwnd(), &e), 67 => scan::offer_for_torrents(), 70 => { crate::update::window(&e, None); } 65 => more(f), 48 | 51 | 74 => if let Some(p) = pick_program(f.hwnd()) { f.set(id - 1, &p); }, 50 if code == EN_CHANGE => film(f), 73 if code == EN_CHANGE => tubes(f, &e.home),
        OK => {
            let dir = f.text(15).trim().to_string(); if !Path::new(&dir).is_absolute() || std::fs::create_dir_all(&dir).is_err() { f.show_page(1); return say(f.hwnd(), "Save to", "PDM can't use that folder. Choose another one."); } let num = |i: i32| f.text(i).trim().parse::<i64>().ok();
            let kb = num(21).filter(|v| (0..=100_000_000).contains(v)).unwrap_or(0); let lim = f.checked(20); if lim && kb == 0 { f.show_page(2); return say(f.hwnd(), "Connection", "Enter a speed limit in KB/s, such as 500."); } let (mb, hours, cap) = (num(34).filter(|v| (1..=100_000_000).contains(v)), num(35).filter(|v| (1..=744).contains(v)), f.checked(33)); if cap && (mb.is_none() || hours.is_none()) { f.show_page(2); return say(f.hwnd(), "Connection", "Enter the data limit in MB and the number of hours, such as 5120 every 4 hours."); }
            let proxy = f.text(37).trim().to_string(); let manual = f.choice(36) == "Manual"; if manual && !proxy.trim_start_matches("http://").trim_end_matches('/').rsplit_once(':').is_some_and(|(h, p)| !h.is_empty() && p.parse::<u16>().is_ok_and(|p| p > 0)) { f.show_page(2); return say(f.hwnd(), "Connection", "Enter the proxy's address and port, such as 192.168.1.5:8080."); }
            let boot = f.checked(30).then(|| scan::STARTS.iter().position(|s| s.0 == f.choice(68)).unwrap_or(0)); if boot != scan::startup() { scan::start_with_windows(&browser::exe(), boot); }
            e.configure(|c| { c.base_folder = dir; c.category_folders = f.checked(17); c.show_progress = f.checked(11); c.show_complete = f.checked(12); c.close_to_tray = f.checked(13); c.watch_clipboard = f.checked(14); c.sounds = f.checked(31); c.connections = f.choice(18).parse().unwrap_or(8); c.retries = f.choice(19).parse().unwrap_or(10); c.limit_on = lim; c.speed_limit = kb * 1024; c.theme = f.choice(10); c.look = f.choice(71); c.cap_on = cap; c.cap_mb = mb.unwrap_or(c.cap_mb); c.cap_hours = hours.unwrap_or(c.cap_hours as i64) as u32; c.proxy_mode = f.choice(36); c.proxy = proxy; c.proxy_user = f.text(38).trim().into(); c.proxy_password = Secret(f.text(39));
                c.capture_types = tidy_types(&f.text(41)); c.capture_from_mb = num(42).unwrap_or(5).clamp(0, 100_000) as u32; c.capture_skip = f.text(43).split([' ', ',', ';']).map(|s| http::Url::parse(s).map_or(s.trim_matches('/').to_ascii_lowercase(), |u| u.host)).filter(|s| !s.is_empty()).collect::<Vec<_>>().join(" "); c.skip_key = f.choice(44); c.video_button = f.checked(45); c.scan_on = f.checked(46); c.scanner = f.text(47).trim().into(); c.scanner_args = f.text(49).trim().into(); c.ffmpeg = f.text(50).trim().into(); c.ytdlp = f.text(73).trim().into(); c.update_on = f.checked(69); c.seed_on = f.checked(60); c.seed_percent = num(61).unwrap_or(100).clamp(10, 100_000) as u32; c.upload_limit = num(62).unwrap_or(0).clamp(0, 100_000_000) * 1024; c.torrent_peers = num(63).unwrap_or(60).clamp(5, 300) as u32; c.dht = f.checked(64); c.listen_on = f.checked(65); c.listen_port = num(66).unwrap_or(51423).clamp(1024, 65535) as u32; }); f.end(OK);
        } _ => {}
    })); f.modal(owner)
}
