//! The windows for videos, link lists, batches, the site grabber, queues, categories and logins.
use crate::{config::*, dialogs::*, engine::*, grab::{self, Link}, http::{self, Stop}, media::{self, Quality}, net, tube, ui::*};
use std::{cell::{Cell, RefCell}, path::Path, ptr::null, rc::Rc, sync::{Arc, Mutex}};
use windows_sys::Win32::{Foundation::*, Graphics::Gdi::InvalidateRect, UI::{Controls::*, Input::KeyboardAndMouse::*, WindowsAndMessaging::*}};

const BACK: u32 = WM_APP + 10; const NEWS: u32 = WM_APP + 11;
fn post<T>(h: usize, m: u32, x: T) { let p = Box::into_raw(Box::new(x)); unsafe { if PostMessageW(h as HWND, m, 0, p as isize) == 0 { drop(Box::from_raw(p)); } } }
unsafe fn unpost<T>(l: LPARAM) -> T { *Box::from_raw(l as *mut T) }
fn work(f: impl FnOnce() + Send + 'static) { let _ = std::thread::Builder::new().stack_size(1 << 20).spawn(f); }

pub fn prompt(owner: HWND, title: &str, label: &str, value: &str) -> Option<String> {
    let f = Form::new(owner, title, (420, 118), false, false); f.label(9, label, Ink::Text, (16, 12, 388, 24)); f.field(10, value, 16, 40, 388, false); ok_cancel(&f, 78, 420, "OK"); let out = Rc::new(RefCell::new(None)); let o = out.clone();
    f.handler(On(move |f, id, _| if id == OK { *o.borrow_mut() = Some(f.text(10).trim().to_string()); f.end(OK); })); f.modal(owner); let r = out.borrow_mut().take(); r
}

/// Warns before sleeping, shutting down or exiting. True if nobody cancelled.
pub fn countdown(a: After, queue: &str) -> bool {
    struct H(Cell<i32>, String); impl H { fn say(&self, f: &Form) { f.set(10, &format!("{} in {} seconds.", self.1, self.0.get())); } }
    impl Handler for H { fn opened(&self, f: &Rc<Form>) { unsafe { SetWindowPos(f.hwnd(), HWND_TOPMOST, 0, 0, 0, 0, SWP_NOMOVE | SWP_NOSIZE | SWP_NOACTIVATE); } self.say(f); f.timer(1000); } fn tick(&self, f: &Rc<Form>) { self.0.set(self.0.get() - 1); if self.0.get() <= 0 { f.end(OK); } else { self.say(f); } } fn command(&self, f: &Rc<Form>, id: i32, _: u32) { if id == OK { f.end(OK); } } }
    let f = Form::new(std::ptr::null_mut(), "Queue finished", (420, 124), false, true); f.label(9, &format!("\"{queue}\" has finished."), Ink::Text, (16, 14, 388, 24)); f.label(10, "", Ink::Text, (16, 38, 388, 24)); f.button(OK, "Do it now", 216, 82, 92); f.button(CANCEL, "Cancel", 316, 82, 92); f.main_button(CANCEL);
    f.handler(H(Cell::new(60), match a { After::Sleep => "The PC goes to sleep", After::ShutDown => "The PC shuts down", _ => "PDM closes" }.into())); f.modal(std::ptr::null_mut())
}

// ---- video ------------------------------------------------------------------------------------
/// The qualities, and the video's title if the site gave one.
type Found = Result<(Vec<Quality>, String), tube::Fail>;
#[derive(Clone)] enum Getting { Asking, Busy(&'static str, usize), Done, Failed(String) }
/// Offers to get yt-dlp, which YouTube videos need, and Deno if there is nothing yet that can do its job. True if everything is there afterwards.
pub fn get_ytdlp(owner: HWND, eng: &Arc<Engine>, again: bool) -> bool {
    struct H { eng: Arc<Engine>, again: bool, now: Arc<Mutex<Getting>>, stop: Arc<Stop>, shown: RefCell<String> }
    impl Handler for H {
        fn opened(&self, f: &Rc<Form>) { if owner_free(f) { unsafe { SetWindowPos(f.hwnd(), HWND_TOPMOST, 0, 0, 0, 0, SWP_NOMOVE | SWP_NOSIZE | SWP_NOACTIVATE); } } f.timer(100); }
        fn tick(&self, f: &Rc<Form>) { let g = self.now.lock().unwrap().clone(); let t = match &g { Getting::Asking => return, Getting::Busy(n, p) => format!("Downloading {n}... {p}%"), Getting::Done => { let c = self.eng.cfg(); if !c.ytdlp.is_empty() && (self.again || tube::find(&self.eng.home, &c.ytdlp).is_none()) { self.eng.configure(|c| c.ytdlp.clear()); } return f.end(OK); } Getting::Failed(e) => e.clone() }; if *self.shown.borrow() == t { return; } let bad = matches!(g, Getting::Failed(_)); f.ink(11, if bad { Ink::Bad } else { Ink::Text }); f.set(11, &t); f.enable(OK, bad); f.set(OK, if bad { "Try again" } else { "Download" }); *self.shown.borrow_mut() = t; }
        fn command(&self, f: &Rc<Form>, id: i32, _: u32) {
            if id != OK || matches!(*self.now.lock().unwrap(), Getting::Busy(..)) { return; } *self.now.lock().unwrap() = Getting::Busy("yt-dlp", 0); self.tick(f); let (c, home, now, stop, again) = (self.eng.cfg(), self.eng.home.clone(), self.now.clone(), self.stop.clone(), self.again);
            work(move || { let at = |n: &'static str, p: usize| { let mut g = now.lock().unwrap(); if matches!(*g, Getting::Busy(..)) { *g = Getting::Busy(n, p); } };
                let r = tube::get_missing(&home, &c, again, &stop, at); *now.lock().unwrap() = match r { Ok(()) => Getting::Done, Err(e) => Getting::Failed(e) }; });
        }
        fn closed(&self, _: &Form) { self.stop.stop(); }
    }
    let deno = tube::runtime(&eng.home).is_none(); let f = Form::new(owner, "YouTube videos", (460, 206), false, owner.is_null()); f.label(9, if again { "PDM can get the latest yt-dlp from its page on GitHub and keep it up to date. PDM then uses that copy." } else { "For YouTube videos PDM needs yt-dlp, a free program made by others. PDM can get it from its page on GitHub and keep it up to date. This is only needed once." }, Ink::Text, (16, 14, 428, 62));
    f.label(10, if deno { "Also gets Deno, a free program yt-dlp uses to read YouTube's pages. About 70 MB in all." } else { "About 25 MB." }, Ink::Sub, (16, 80, 428, 40)); f.label(11, "", Ink::Text, (16, 122, 428, 40)); ok_cancel(&f, 168, 460, "Download");
    f.handler(H { eng: eng.clone(), again, now: Arc::new(Mutex::new(Getting::Asking)), stop: Arc::default(), shown: RefCell::default() }); f.modal(owner)
}
fn owner_free(f: &Form) -> bool { unsafe { GetWindow(f.hwnd(), GW_OWNER) }.is_null() }
/// Lets the user choose the quality of a streaming video. The second value is the queue for "later".
pub fn video(owner: HWND, eng: &Arc<Engine>, mut d: Data) -> Option<(Data, Option<String>)> {
    let c = eng.cfg(); if d.kind.is_empty() { d.kind = media::kind_of(&d.url, "").into(); } let tube = d.kind == tube::KIND; if tube { d.url = tube::address(&tube::id(&d.url)?); if !tube::ready(&eng.home, &c) && !get_ytdlp(owner, eng, false) { return None; } } let name = http::clean_name(if d.file.is_empty() { "video" } else { &d.file }); let name = if c.category_of(&name) == GENERAL { name + ".mp4" } else { name }; let cat = c.category_of(&name); let path = c.folder_for(&cat).join(&name).display().to_string();
    let f = Form::new(owner, "Download video", (600, 218), false, owner.is_null()); f.label(9, "Address", Ink::Text, (14, 14, 80, 24)); f.plain(10, &d.url, 100, 14, 486); f.label(9, "Quality", Ink::Text, (14, 46, 80, 24)); f.combo(11, &[], "Looking...", 100, 46, 260); f.label(9, "Save As", Ink::Text, (14, 80, 80, 24)); f.field(12, &path, 100, 80, 446, false); f.button(13, "...", 554, 78, 32); f.label(15, if tube { "Asking YouTube about this video..." } else { "Reading the video's playlist..." }, Ink::Sub, (100, 112, 486, 56));
    f.button(18, "Download Later", 100, 178, 130); f.button(OK, "Start Download", 240, 178, 130); f.button(CANCEL, "Cancel", 496, 178, 92); f.button(19, "Get newer yt-dlp", 380, 178, 108); f.visible(19, false); f.enable(OK, false); f.enable(18, false); f.enable(11, false);
    struct H { eng: Arc<Engine>, d: Rc<RefCell<Data>>, q: RefCell<Vec<Quality>>, later: Rc<Cell<bool>>, stop: Arc<Stop>, tube: bool, edited: Cell<bool>, busy: Cell<bool> }
    impl H { fn read(&self, f: &Form) {
            let d = self.d.borrow().clone(); let (h, stop, c, home) = (f.hwnd() as usize, self.stop.clone(), self.eng.cfg(), self.eng.home.clone()); if self.tube { return work(move || { let r: Found = tube::look(&home, &c, &tube::id(&d.url).unwrap_or_default(), &stop).map(|x| (x.qualities(), x.title.clone())); post(h, BACK, r); }); }
            work(move || { let r: Found = net::all(&request(&d, &c, &d.url), 32 << 20, &stop).map_err(|e| tube::Fail { text: e.explain(), stale: false, ask: if let http::Error::Login { at, refused } = e { Some((at, refused)) } else { None } }).and_then(|(u, t, b)| { let k = media::kind_of(&u, &t); media::qualities(if k.is_empty() { &d.kind } else { k }, &String::from_utf8_lossy(&b), &u).map_err(|text| tube::Fail { text, stale: false, ask: None }) }).map(|q| (q, String::new())); post(h, BACK, r); });
        }
        fn name(&self, f: &Form, t: &str) { self.busy.set(true); f.set(12, t); self.busy.set(false); }
        /// The file type follows the choice, as long as the name is still ours.
        fn suit(&self, f: &Form, q: &Quality) { if !self.tube { return; } let t = f.text(12); let (a, b) = if q.video.is_empty() { (".mp4", ".m4a") } else { (".m4a", ".mp4") }; if let Some(s) = t.strip_suffix(a) { let c = self.eng.cfg(); let mut p = std::path::PathBuf::from(format!("{s}{b}")); if !self.edited.get() { if let Some(n) = p.file_name() { let n = n.to_string_lossy().into_owned(); p = c.folder_for(&c.category_of(&n)).join(n); } } self.name(f, &p.display().to_string()); } }
        fn pick(&self, f: &Form) -> Option<Quality> { self.q.borrow().get(send(f.item(11), CB_GETCURSEL, 0, 0) as usize).cloned() } fn look(&self, f: &Form) { let Some(q) = self.pick(f) else { return }; self.suit(f, &q); let need = !q.video.is_empty() && !q.audio.is_empty() && media::ffmpeg(&self.eng.home, &self.eng.cfg().ffmpeg).is_none(); f.ink(15, if need { Ink::Bad } else { Ink::Sub }); f.set(15, if need { "This quality has separate sound and picture, and PDM couldn't unpack FFmpeg to join them." } else if q.video.is_empty() { "Sound only." } else { "Ready." }); f.enable(OK, !need); f.enable(18, !need); } }
    impl Handler for H {
        fn opened(&self, f: &Rc<Form>) { let d = self.d.borrow().clone(); if d.captured { unsafe { SetWindowPos(f.hwnd(), HWND_TOPMOST, 0, 0, 0, 0, SWP_NOMOVE | SWP_NOSIZE | SWP_NOACTIVATE); } } self.read(f); }
        fn message(&self, f: &Rc<Form>, m: u32, _: WPARAM, l: LPARAM) { if m != BACK { return; } match unsafe { unpost::<Found>(l) } { Err(e) => { f.refill(11, &["Not available".into()], ""); f.ink(15, Ink::Bad); let own = tube::find(&self.eng.home, &self.eng.cfg().ytdlp).is_none_or(|t| t.own); let more = self.tube && e.stale && !own; f.set(15, &if more { format!("{} A newer yt-dlp may fix this.", e.text) } else { e.text }); f.visible(19, more); if let Some((at, refused)) = e.ask { if sign_in(f, &self.eng, &self.d, &at, refused) { f.refill(11, &["Looking...".into()], ""); f.ink(15, Ink::Sub); f.set(15, "Reading the video's playlist..."); self.read(f); } } } Ok((q, title)) => { if !title.is_empty() && !self.edited.get() { let c = self.eng.cfg(); let n = title + ".mp4"; self.name(f, &c.folder_for(&c.category_of(&n)).join(&n).display().to_string()); } let k = if self.tube { tube::usual(&q, &self.eng.cfg().tube_quality) } else { 0 }; f.refill(11, &q.iter().map(|q| q.label.clone()).collect::<Vec<_>>(), q.get(k).map_or("", |q| &q.label)); *self.q.borrow_mut() = q; f.enable(11, true); self.look(f); } } }
        fn command(&self, f: &Rc<Form>, id: i32, code: u32) { match id { 11 if code == CBN_SELCHANGE => self.look(f), 12 if code == EN_CHANGE && !self.busy.get() => self.edited.set(true), 19 => if get_ytdlp(f.hwnd(), &self.eng, true) { f.visible(19, false); f.ink(15, Ink::Sub); f.set(15, "Asking YouTube about this video..."); f.refill(11, &["Looking...".into()], ""); self.read(f); }, 13 => if let Some(p) = pick_file(f.hwnd(), &f.text(12)) { f.set(12, &p); }, 18 | OK => { let Some(q) = self.pick(f) else { return }; let Some((dir, file)) = split_path(&f.text(12)) else { return say(f.hwnd(), "Save As", "Choose a folder and file name to save to.") }; let mut d = self.d.borrow_mut(); d.folder = dir; d.category = self.eng.cfg().category_of(&file); d.file = file; if self.tube { let last = if q.video.is_empty() { tube::SOUND.into() } else { q.video.clone() }; if self.eng.cfg().tube_quality != last { self.eng.configure(|c| c.tube_quality = last); } } d.video = q.video; d.audio = q.audio; self.later.set(id == 18); f.end(OK); } _ => {} } }
        fn closed(&self, _: &Form) { self.stop.stop(); }
    }
    let (d, later) = (Rc::new(RefCell::new(d)), Rc::new(Cell::new(false))); f.handler(H { eng: eng.clone(), d: d.clone(), q: RefCell::default(), later: later.clone(), stop: Arc::default(), tube, edited: Cell::default(), busy: Cell::default() }); if f.modal(owner) { let x = d.borrow().clone(); Some((x, later.get().then(|| MAIN.to_string()))) } else { None }
}

// ---- link list --------------------------------------------------------------------------------
struct Links { eng: Arc<Engine>, all: Vec<Link>, on: RefCell<Vec<bool>>, shown: RefCell<Vec<usize>>, like: Data }
impl Rows for Links {
    fn cell(&self, r: usize, c: usize) -> String { self.shown.borrow().get(r).map_or(String::new(), |&i| { let l = &self.all[i]; match c { 0 => l.name.clone(), 1 => l.text.clone(), _ => l.url.clone() } }) }
    fn color(&self, _: usize, c: usize) -> u32 { if c == 0 { pal().text } else { pal().sub } } fn tick(&self, r: usize) -> Option<bool> { self.shown.borrow().get(r).map(|&i| self.on.borrow()[i]) } fn icon(&self, r: usize) -> HICON { self.shown.borrow().get(r).map_or(std::ptr::null_mut(), |&i| file_icon(&self.all[i].name, false)) }
}
impl Links {
    fn filter(&self, f: &Form) { let t = tidy_types(&f.text(10)); let v: Vec<usize> = (0..self.all.len()).filter(|&i| t.is_empty() || has_type(&t, &self.all[i].name)).collect(); let n = v.len(); *self.shown.borrow_mut() = v; send(f.item(12), LVM_SETITEMCOUNT, n, 0); self.count(f); }
    fn chosen(&self) -> Vec<usize> { let on = self.on.borrow(); self.shown.borrow().iter().copied().filter(|&i| on[i]).collect() }
    fn count(&self, f: &Form) { let n = self.chosen().len(); f.set(11, &format!("{n} of {} ticked", self.shown.borrow().len())); f.enable(OK, n > 0); unsafe { InvalidateRect(f.item(12), null(), 0); } }
    fn flip(&self, f: &Form, rows: &[usize]) { { let (s, mut on) = (self.shown.borrow(), self.on.borrow_mut()); let to = rows.first().and_then(|&r| s.get(r)).is_some_and(|&i| !on[i]); for r in rows { if let Some(&i) = s.get(*r) { on[i] = to; } } } self.count(f); }
}
impl Handler for Links {
    fn opened(&self, f: &Rc<Form>) { let c = client(f.hwnd()); self.resized(f, c.right, c.bottom); self.filter(f); }
    fn notify(&self, _: i32, l: LPARAM) -> Option<LRESULT> { unsafe { if let Some(r) = list_notify(l, self) { return Some(r); } let h = (*(l as *const NMHDR)).hwndFrom; let f = forms().into_iter().find(|f| f.item(12) == h)?; if let Some(v) = ticked(l) { self.flip(&f, &v); } } Some(0) }
    fn resized(&self, f: &Form, w: i32, h: i32) { if f.item(CANCEL).is_null() { return; } let m = s(14); let y = h - s(42); f.move_to(12, m, s(48), w - 2 * m, (y - s(60)).max(0)); for (id, x, wd, ht) in [(13, m, s(84), s(28)), (14, m + s(92), s(92), s(28)), (OK, w - m - s(204), s(100), s(28)), (CANCEL, w - m - s(96), s(96), s(28))] { f.move_to(id, x, y, wd, ht); } f.move_to(9, m + s(200), y + s(2), s(46), s(24)); f.move_to(15, m + s(248), y + s(2), s(170), s(260)); f.move_to(16, m + s(428), y + s(2), (w - 2 * m - s(204) - s(436)).max(s(20)), s(24)); }
    fn min_max(&self, _: &Form, m: &mut MINMAXINFO) { m.ptMinTrackSize = POINT { x: s(780), y: s(320) }; }
    fn command(&self, f: &Rc<Form>, id: i32, code: u32) {
        match id { 10 if code == EN_CHANGE => self.filter(f), 13 | 14 => { { let mut on = self.on.borrow_mut(); for &i in self.shown.borrow().iter() { on[i] = id == 13; } } self.count(f); }
            OK => { let q = f.choice(15); for i in self.chosen() { let l = &self.all[i]; let mut d = self.like.clone(); d.url = l.url.clone(); d.description = l.text.clone(); if d.referer.is_empty() && http::is_web(&l.from) { d.referer = l.from.clone(); } d.captured = false; if let Ok(i) = self.eng.add(d) { self.eng.enqueue(&i, &q); } } if f.checked(16) { self.eng.start_queue(&q); } f.end(OK); } _ => {} }
    }
}
/// Shows links to choose from and adds the ticked ones to a queue. `like` supplies cookies and so on.
pub fn links(owner: HWND, eng: &Arc<Engine>, title: &str, all: Vec<Link>, like: Data, ticked: bool) -> bool {
    let c = eng.cfg(); let f = Form::new(owner, title, (860, 480), true, owner.is_null()); f.label(8, "Show only", Ink::Text, (14, 12, 70, 24)); f.field(10, "", 88, 12, 260, false); send(f.item(10), EM_SETCUEBANNER, 1, crate::sys::w("File types, like jpg zip mp4").as_ptr() as isize); f.label(11, "", Ink::Sub, (362, 12, 300, 24)); f.table(12, &[("File", 300, false), ("Link text", 210, false), ("Address", 300, false)], (14, 48, 832, 370));
    f.button(13, "Tick all", 14, 438, 84); f.button(14, "Tick none", 106, 438, 92); f.label(9, "Queue", Ink::Text, (214, 440, 46, 24)); let q: Vec<&str> = c.queues.iter().map(|q| q.name.as_str()).collect(); f.combo(15, &q, MAIN, 262, 440, 170); f.check(16, "Start the queue now", true, 442, 440, 170); f.button(OK, "Download", 642, 438, 100); f.button(CANCEL, "Cancel", 750, 438, 96);
    let on = all.iter().map(|l| ticked || has_type(&c.capture_types, &l.name)).collect(); f.handler(Links { eng: eng.clone(), on: RefCell::new(on), shown: RefCell::default(), all, like }); f.modal(owner)
}

pub fn batch(owner: HWND) -> Option<Vec<Link>> {
    let f = Form::new(owner, "Add batch download", (580, 214), false, false); f.label(9, "Address", Ink::Text, (14, 14, 70, 24)); f.field(10, "", 90, 14, 476, false); f.label(9, "Put * where the number changes, like https://example.com/episode*.mkv", Ink::Sub, (90, 42, 476, 24)); f.label(9, "From", Ink::Text, (90, 74, 40, 24)); f.field(11, "1", 132, 74, 60, false); f.label(9, "to", Ink::Text, (206, 74, 22, 24)); f.field(12, "10", 230, 74, 60, false); f.label(9, "Digits", Ink::Text, (310, 74, 44, 24)); f.combo(13, &["1", "2", "3", "4", "5", "6"], "1", 358, 74, 60); f.label(14, "", Ink::Sub, (90, 108, 476, 56)); ok_cancel(&f, 174, 580, "Next");
    struct H(Rc<RefCell<Option<Vec<Link>>>>); impl H { fn make(&self, f: &Form) -> Result<Vec<String>, String> { grab::batch(&f.text(10), &f.text(11), &f.text(12), f.choice(13).parse().unwrap_or(1)) } }
    impl Handler for H { fn opened(&self, f: &Rc<Form>) { f.focus(10); } fn command(&self, f: &Rc<Form>, id: i32, code: u32) { if (10..=12).contains(&id) && code == EN_CHANGE || id == 13 && code == CBN_SELCHANGE { f.set(14, &if f.text(10).trim().is_empty() { String::new() } else { match self.make(f) { Ok(v) => format!("{} files, from\n{}\nto {}", v.len(), v[0], v[v.len() - 1]), Err(e) => e } }); } if id == OK { match self.make(f) { Err(e) => say(f.hwnd(), "Batch download", &e), Ok(v) => { *self.0.borrow_mut() = Some(v.iter().map(|u| Link::new(u, "", "")).collect()); f.end(OK); } } } } }
    let out = Rc::new(RefCell::new(None)); f.handler(H(out.clone())); f.modal(owner); let r = out.borrow_mut().take(); r
}

const DEPTH: [&str; 5] = ["This page only", "1 link away", "2 links away", "3 links away", "5 links away"];
pub fn grabber(owner: HWND, eng: &Arc<Engine>) -> Option<Vec<Link>> {
    let f = Form::new(owner, "Site grabber", (580, 262), false, false); let r = |n: &str, y| { f.label(9, n, Ink::Text, (14, y, 96, 24)); }; r("Start page", 14); f.field(10, "", 116, 14, 450, false); r("File types", 48); f.field(11, "jpg jpeg png gif webp", 116, 48, 300, false); f.label(9, "Leave empty for all", Ink::Sub, (426, 48, 140, 24)); r("Look through", 82); f.combo(12, &DEPTH, DEPTH[1], 116, 82, 160); f.label(9, "at most", Ink::Text, (292, 82, 50, 24)); f.field(13, "200", 346, 82, 60, false); f.label(9, "pages", Ink::Text, (414, 82, 60, 24)); f.check(14, "Stay on this website", true, 116, 116, 300); f.label(15, "PDM reads the pages slowly to go easy on the site. You choose what to download afterwards.", Ink::Sub, (116, 150, 450, 50)); ok_cancel(&f, 222, 580, "Explore");
    struct H { eng: Arc<Engine>, got: Arc<Mutex<Vec<Link>>>, stop: RefCell<Option<Arc<Stop>>> }
    impl Handler for H {
        fn opened(&self, f: &Rc<Form>) { f.focus(10); }
        fn command(&self, f: &Rc<Form>, id: i32, _: u32) {
            if id != OK { return; } if let Some(s) = &*self.stop.borrow() { s.stop(); return; } let mut u = f.text(10).trim().to_string(); if !u.contains("://") { u = format!("https://{u}"); } if !http::is_web(&u) { return say(f.hwnd(), "Site grabber", "Enter the address of a web page to start from."); }
            let k = DEPTH.iter().position(|d| *d == f.choice(12)).unwrap_or(1); let p = grab::Plan { start: u, types: tidy_types(&f.text(11)), depth: [0, 1, 2, 3, 5][k], same_site: f.checked(14), pages: f.text(13).trim().parse().unwrap_or(200).clamp(1, 5000), user: String::new(), password: String::new() }; let stop: Arc<Stop> = Arc::default(); *self.stop.borrow_mut() = Some(stop.clone()); f.set(OK, "Stop"); for i in 10..=14 { f.enable(i, false); } f.set(15, "Starting...");
            let (h, c, got) = (f.hwnd() as usize, self.eng.cfg(), self.got.clone()); work(move || { let r = grab::crawl(&p, &c, &stop, |l, n| { let mut g = got.lock().unwrap(); g.extend(l); post(h, NEWS, (g.len(), n)); }).map_err(|e| if matches!(e, http::Error::Stopped) { String::new() } else { e.explain() }); post(h, BACK, r); });
        }
        fn message(&self, f: &Rc<Form>, m: u32, _: WPARAM, l: LPARAM) { if m == NEWS { let (a, b) = unsafe { unpost::<(usize, usize)>(l) }; f.set(15, &format!("{a} files found on {b} pages...")); } else if m == BACK { let r = unsafe { unpost::<Result<usize, String>>(l) }; if !self.got.lock().unwrap().is_empty() { return f.end(OK); } *self.stop.borrow_mut() = None; f.set(OK, "Explore"); for i in 10..=14 { f.enable(i, true); } f.set(15, &match r { Err(e) if !e.is_empty() => e, _ => "No matching files were found. Try other file types or look further.".into() }); } }
        fn closed(&self, _: &Form) { if let Some(s) = &*self.stop.borrow() { s.stop(); } }
    }
    let got: Arc<Mutex<Vec<Link>>> = Arc::default(); f.handler(H { eng: eng.clone(), got: got.clone(), stop: RefCell::default() }); if f.modal(owner) { let v = std::mem::take(&mut *got.lock().unwrap()); Some(v) } else { None }
}

// ---- queues -----------------------------------------------------------------------------------
fn clock(t: &str) -> Option<String> { let (h, m) = t.trim().split_once(':')?; let (a, b) = (h.parse::<u32>().ok()?, m.parse::<u32>().ok()?); if m.len() == 2 && a < 24 && b < 60 { Some(format!("{a:02}:{b:02}")) } else { None } }
fn day(t: &str) -> Option<String> { let p: Vec<u32> = t.trim().split(['-', '/', '.']).filter_map(|x| x.parse().ok()).collect(); if p.len() == 3 && (2020..2200).contains(&p[0]) && (1..=12).contains(&p[1]) && (1..=31).contains(&p[2]) { Some(format!("{:04}-{:02}-{:02}", p[0], p[1], p[2])) } else { None } }
pub fn queues(owner: HWND, eng: &Arc<Engine>, first: &str) {
    let c = eng.cfg(); let f = Form::new(owner, "Queues and scheduler", (520, 330), false, false); let names: Vec<&str> = c.queues.iter().map(|q| q.name.as_str()).collect(); let first = if names.contains(&first) { first } else { MAIN }; f.label(9, "Queue", Ink::Text, (16, 14, 60, 24)); f.combo(10, &names, first, 80, 14, 180); f.button(11, "New", 270, 12, 64); f.button(12, "Rename", 340, 12, 78); f.button(13, "Delete", 424, 12, 80);
    f.label(9, "Files to download at the same time", Ink::Text, (16, 52, 236, 24)); let n: Vec<String> = (1..=10).map(|n| n.to_string()).collect(); f.combo(14, &n.iter().map(|s| s.as_str()).collect::<Vec<_>>(), "3", 260, 52, 70); f.check(15, "Start at", false, 16, 88, 90); f.field(16, "", 110, 88, 60, false); f.check(17, "Only once, on", false, 200, 88, 116); f.field(18, "", 320, 88, 100, false); send(f.item(18), EM_SETCUEBANNER, 1, crate::sys::w("2026-12-31").as_ptr() as isize);
    for (i, d) in ["Sun", "Mon", "Tue", "Wed", "Thu", "Fri", "Sat"].iter().enumerate() { f.check(20 + i as i32, d, true, 36 + 66 * i as i32, 120, 62); } f.check(19, "Stop at", false, 16, 156, 90); f.field(27, "", 110, 156, 60, false); f.label(9, "When the queue finishes", Ink::Text, (16, 192, 236, 24)); f.combo(28, &After::ALL.map(|a| a.1), "Do nothing", 260, 192, 200); f.label(9, "Times use the 24-hour clock. PDM has to be running, but it can be in the tray. You get 60 seconds to cancel before the PC sleeps or shuts down.", Ink::Sub, (16, 228, 488, 44)); ok_cancel(&f, 290, 520, "OK");
    struct H { eng: Arc<Engine>, v: RefCell<Vec<Queue>>, cur: Cell<usize>, moved: RefCell<Vec<(String, String)>> }
    impl H {
        fn load(&self, f: &Form) { let q = self.v.borrow()[self.cur.get()].clone(); f.choose_exact(14, &q.parallel.to_string()); f.tick(15, q.start_on); f.set(16, &q.start); f.tick(17, !q.once.is_empty()); f.set(18, &q.once); for i in 0..7 { f.tick(20 + i, q.days >> i & 1 == 1); } f.tick(19, q.stop_on); f.set(27, &q.stop); f.choose_exact(28, q.after.text()); let own = q.name != MAIN; f.enable(12, own); f.enable(13, own); self.look(f); }
        fn look(&self, f: &Form) { let (on, once) = (f.checked(15), f.checked(17)); f.enable(16, on); f.enable(17, on); f.enable(18, on && once); for i in 20..27 { f.enable(i, on && !once); } f.enable(27, f.checked(19)); }
        fn store(&self, f: &Form) -> bool { let mut v = self.v.borrow_mut(); let q = &mut v[self.cur.get()]; let (Some(a), Some(b)) = (clock(&f.text(16)), clock(&f.text(27))) else { drop(v); say(f.hwnd(), "Queues", "Enter times like 02:30 or 23:00."); return false }; let once = if f.checked(17) { match day(&f.text(18)) { Some(d) => d, None => { drop(v); say(f.hwnd(), "Queues", "Enter the date like 2026-12-31."); return false } } } else { String::new() }; q.start = a; q.stop = b; q.once = once; q.start_on = f.checked(15); q.stop_on = f.checked(19); q.days = (0..7).filter(|i| f.checked(20 + i)).fold(0, |d, i| d | 1 << i); q.parallel = f.choice(14).parse().unwrap_or(3); q.after = After::from_text(&f.choice(28)); true }
        fn names(&self, f: &Form) { let v: Vec<String> = self.v.borrow().iter().map(|q| q.name.clone()).collect(); let n = v[self.cur.get()].clone(); f.refill(10, &v, &n); self.load(f); }
        fn name(&self, f: &Form, title: &str, old: &str) -> Option<String> { let n = prompt(f.hwnd(), title, "Name of the queue", old)?.replace('\t', " "); if n.is_empty() || n == old { return None; } if self.v.borrow().iter().any(|q| q.name.eq_ignore_ascii_case(&n)) { say(f.hwnd(), title, "There is already a queue with that name."); return None; } Some(n) }
    }
    impl Handler for H {
        fn opened(&self, f: &Rc<Form>) { self.load(f); }
        fn command(&self, f: &Rc<Form>, id: i32, code: u32) {
            match id { 10 if code == CBN_SELCHANGE => { let to = send(f.item(10), CB_GETCURSEL, 0, 0) as usize; if self.store(f) { self.cur.set(to); } self.names(f); } 11 => if self.store(f) { if let Some(n) = self.name(f, "New queue", "") { self.v.borrow_mut().push(Queue::new(&n)); self.cur.set(self.v.borrow().len() - 1); self.names(f); } },
                12 => { let old = self.v.borrow()[self.cur.get()].name.clone(); if self.store(f) { if let Some(n) = self.name(f, "Rename queue", &old) { self.v.borrow_mut()[self.cur.get()].name = n.clone(); self.moved.borrow_mut().push((old, n)); self.names(f); } } } 13 => { let old = self.v.borrow()[self.cur.get()].name.clone(); if ask(f.hwnd(), "Delete queue", &format!("Delete the queue \"{old}\"?\nIts downloads stay in the list."), Some("Delete"), None).is_some() { self.v.borrow_mut().remove(self.cur.get()); self.moved.borrow_mut().push((old, String::new())); self.cur.set(0); self.names(f); } }
                15 | 17 | 19 => self.look(f), OK => if self.store(f) { let v = self.v.borrow().clone(); for (a, b) in self.moved.borrow().iter() { self.eng.rename_queue(a, b); } self.eng.configure(|c| c.queues = v); f.end(OK); }, _ => {} }
        }
    }
    let cur = c.queues.iter().position(|q| q.name == first).unwrap_or(0); f.handler(H { eng: eng.clone(), v: RefCell::new(c.queues), cur: Cell::new(cur), moved: RefCell::default() }); f.modal(owner);
}

// ---- editable tables: categories and logins ---------------------------------------------------
type Record = (Option<usize>, [String; 3]);
struct Table { rows: RefCell<Vec<Record>>, cur: Cell<Option<usize>>, busy: Cell<bool>, hide: Option<usize>, folder: bool, reset: Option<Vec<[String; 3]>>, check: fn(&[Record]) -> Result<(), String>, out: Rc<RefCell<Option<Vec<Record>>>> }
impl Rows for Table { fn cell(&self, r: usize, c: usize) -> String { self.rows.borrow().get(r).map_or(String::new(), |x| if self.hide == Some(c) && !x.1[c].is_empty() { "\u{2022}\u{2022}\u{2022}\u{2022}\u{2022}\u{2022}".into() } else { x.1[c].clone() }) } fn color(&self, _: usize, c: usize) -> u32 { if c == 0 { pal().text } else { pal().sub } } }
impl Table {
    fn show(&self, f: &Form, to: Option<usize>) { let n = self.rows.borrow().len(); let to = to.filter(|&i| i < n); self.busy.set(true); send(f.item(10), LVM_SETITEMCOUNT, n, 0); let mut i: LVITEMW = unsafe { std::mem::zeroed() }; i.stateMask = LVIS_SELECTED | LVIS_FOCUSED; send(f.item(10), LVM_SETITEMSTATE, usize::MAX, &i as *const _ as isize); if let Some(k) = to { i.state = i.stateMask; send(f.item(10), LVM_SETITEMSTATE, k, &i as *const _ as isize); send(f.item(10), LVM_ENSUREVISIBLE, k, 0); } self.cur.set(to); for c in 0..3 { let t = to.map_or(String::new(), |k| self.rows.borrow()[k].1[c].clone()); f.set(11 + c as i32, &t); f.enable(11 + c as i32, to.is_some()); } f.enable(16, to.is_some()); if self.folder { f.enable(14, to.is_some()); } self.busy.set(false); unsafe { InvalidateRect(f.item(10), null(), 0); } }
}
impl Handler for Table {
    fn opened(&self, f: &Rc<Form>) { self.show(f, Some(0)); }
    fn notify(&self, _: i32, l: LPARAM) -> Option<LRESULT> { unsafe { if let Some(r) = list_notify(l, self) { return Some(r); } let n = &*(l as *const NMHDR); if n.code == LVN_ITEMCHANGED && !self.busy.get() { let k = send(n.hwndFrom, LVM_GETNEXTITEM, usize::MAX, LVNI_SELECTED as isize); if k >= 0 && self.cur.get() != Some(k as usize) { let f = forms().into_iter().find(|f| f.item(10) == n.hwndFrom)?; self.show(&f, Some(k as usize)); } } } Some(0) }
    fn command(&self, f: &Rc<Form>, id: i32, code: u32) {
        match id { 11..=13 if code == EN_CHANGE && !self.busy.get() => if let Some(k) = self.cur.get() { self.rows.borrow_mut()[k].1[(id - 11) as usize] = f.text(id); unsafe { InvalidateRect(f.item(10), null(), 0); } }, 14 => if let Some(p) = pick_folder(f.hwnd(), &f.text(13), SAVES) { f.set(13, &p); },
            15 => { self.rows.borrow_mut().push((None, Default::default())); let n = self.rows.borrow().len(); self.show(f, Some(n - 1)); f.focus(11); } 16 => if let Some(k) = self.cur.get() { self.rows.borrow_mut().remove(k); let n = self.rows.borrow().len(); self.show(f, if n == 0 { None } else { Some(k.min(n - 1)) }); }, 17 => if let Some(v) = &self.reset { *self.rows.borrow_mut() = v.iter().map(|r| (None, r.clone())).collect(); self.show(f, Some(0)); },
            OK => { let v: Vec<Record> = self.rows.borrow().iter().filter(|r| r.1.iter().any(|x| !x.trim().is_empty())).cloned().collect(); match (self.check)(&v) { Err(e) => say(f.hwnd(), &window_text(f.hwnd()), &e), Ok(()) => { *self.out.borrow_mut() = Some(v); f.end(OK); } } } _ => {} }
    }
}
#[allow(clippy::too_many_arguments)]
fn table(owner: HWND, title: &str, cols: [&str; 3], help: &str, rows: Vec<[String; 3]>, hide: Option<usize>, folder: bool, reset: Option<Vec<[String; 3]>>, check: fn(&[Record]) -> Result<(), String>) -> Option<Vec<Record>> {
    let f = Form::new(owner, title, (560, 392), false, false); f.list(10, &[(cols[0], 150, false), (cols[1], 220, false), (cols[2], 160, false)], (14, 14, 532, 180)); for (i, c) in cols.iter().enumerate() { let y = 206 + 32 * i as i32; f.label(9, c, Ink::Text, (14, y, 80, 24)); f.field(11 + i as i32, "", 100, y, if folder && i == 2 { 366 } else { 446 }, hide == Some(i)); } if folder { f.button(14, "Browse", 472, 268, 74); }
    f.label(9, help, Ink::Sub, (100, 300, 446, 40)); f.button(15, "New", 14, 352, 70); f.button(16, "Delete", 90, 352, 76); if reset.is_some() { f.button(17, "Restore defaults", 172, 352, 130); } ok_cancel(&f, 352, 560, "OK"); let out = Rc::new(RefCell::new(None));
    f.handler(Table { rows: RefCell::new(rows.into_iter().enumerate().map(|(i, r)| (Some(i), r)).collect()), cur: Cell::new(None), busy: Cell::new(false), hide, folder, reset, check, out: out.clone() }); f.modal(owner); let r = out.borrow_mut().take(); r
}
pub fn categories(owner: HWND, eng: &Arc<Engine>) -> bool {
    let c = eng.cfg(); let row = |c: &Category| [c.name.clone(), c.types.clone(), c.folder.clone()];
    let Some(v) = table(owner, "Categories", ["Name", "File types", "Folder"], "Leave the folder empty to use one with the category's name. Files that match nothing go to General.", c.categories.iter().map(row).collect(), None, true, Some(default_categories().iter().map(row).collect()), |v| { for (i, r) in v.iter().enumerate() { let n = r.1[0].trim(); if n.is_empty() { return Err("Every category needs a name.".into()); } if n.eq_ignore_ascii_case(GENERAL) { return Err("General is always there for everything else. Choose another name.".into()); } if v[..i].iter().any(|x| x.1[0].trim().eq_ignore_ascii_case(n)) { return Err(format!("There are two categories called {n}.")); } let d = r.1[2].trim(); if !d.is_empty() && !Path::new(d).is_absolute() { return Err(format!("Choose a full folder path for {n}, or leave it empty.")); } } Ok(()) }) else { return false };
    let new: Vec<Category> = v.iter().map(|r| Category { name: r.1[0].trim().into(), types: tidy_types(&r.1[1]), folder: r.1[2].trim().into() }).collect(); for i in eng.items() { let mut d = i.get(); if let Some(k) = c.categories.iter().position(|x| x.name == d.category) { d.category = v.iter().position(|r| r.0 == Some(k)).map(|p| new[p].name.clone()).or_else(|| new.iter().find(|n| n.name == d.category).map(|n| n.name.clone())).unwrap_or(GENERAL.into()); } } eng.configure(|c| c.categories = new); eng.save(); true
}
pub fn logins(owner: HWND, eng: &Arc<Engine>) {
    let c = eng.cfg(); let Some(v) = table(owner, "Site logins", ["Website", "Login", "Password"], "Used automatically when a download from that site has no login of its own. Passwords are encrypted for your Windows account.", c.logins.iter().map(|l| [l.site.clone(), l.user.clone(), l.password.clone()]).collect(), Some(2), false, None, |v| if v.iter().any(|r| r.1[0].trim().is_empty() || r.1[1].trim().is_empty()) { Err("Every entry needs a website and a login.".into()) } else { Ok(()) }) else { return };
    eng.configure(|c| c.logins = v.iter().map(|r| { let s = r.1[0].trim(); Login { site: http::Url::parse(s).map_or(s.trim_end_matches('/').to_string(), |u| u.host), user: r.1[1].trim().into(), password: r.1[2].clone() } }).collect());
}

// ---- torrents ---------------------------------------------------------------------------------
struct Torrent { eng: Arc<Engine>, link: crate::bt::Magnet, meta: RefCell<Option<Arc<crate::bt::Meta>>>, rows: RefCell<Vec<usize>>, on: RefCell<Vec<bool>>, swarm: RefCell<Option<Arc<crate::swarm::Swarm>>>, edited: Cell<bool>, busy: Cell<bool>, out: Rc<RefCell<Option<(Data, Option<String>)>>> }
impl Rows for Torrent {
    fn cell(&self, r: usize, c: usize) -> String { let (m, v) = (self.meta.borrow(), self.rows.borrow()); let (Some(m), Some(&i)) = (m.as_ref(), v.get(r)) else { return String::new() }; if c == 0 { m.files[i].path.display().to_string() } else { crate::app::size(m.files[i].len) } }
    fn color(&self, _: usize, c: usize) -> u32 { if c == 0 { pal().text } else { pal().sub } } fn tick(&self, r: usize) -> Option<bool> { self.on.borrow().get(r).copied() } fn icon(&self, r: usize) -> HICON { file_icon(&self.cell(r, 0), false) }
}
impl Torrent {
    fn category(&self) -> String { let c = self.eng.cfg(); match &*self.meta.borrow() { Some(m) => { let f = m.files.iter().filter(|f| !f.pad).max_by_key(|f| f.len).unwrap(); c.category_of_torrent(&f.path.to_string_lossy()) } None => c.category_of_torrent(&self.link.name) } }
    fn show(&self, f: &Form) {
        if !self.edited.get() { self.busy.set(true); f.set(13, &self.eng.cfg().folder_for(&self.category()).display().to_string()); self.busy.set(false); } let Some(m) = self.meta.borrow().clone() else { return }; let v: Vec<usize> = (0..m.files.len()).filter(|&i| !m.files[i].pad).collect(); let n = v.len(); *self.on.borrow_mut() = vec![true; n]; *self.rows.borrow_mut() = v; f.set(10, &m.name); send(f.item(12), LVM_SETITEMCOUNT, n, 0); for i in 16..=17 { f.enable(i, n > 1); } unsafe { ShowWindow(f.item(15), SW_HIDE); ShowWindow(f.item(11), SW_SHOWNA); } self.count(f);
    }
    fn count(&self, f: &Form) { let Some(m) = self.meta.borrow().clone() else { return }; let on = self.on.borrow(); let (mut n, mut b) = (0, 0); for (k, &i) in self.rows.borrow().iter().enumerate() { if on[k] { n += 1; b += m.files[i].len; } } f.set(11, &format!("{n} of {} files, {}", on.len(), crate::app::size(b))); f.enable(OK, n > 0); f.enable(18, n > 0); unsafe { InvalidateRect(f.item(12), null(), 0); } }
    fn flip(&self, f: &Form, rows: &[usize]) { { let mut on = self.on.borrow_mut(); let to = rows.first().and_then(|&r| on.get(r)).is_some_and(|x| !x); for &r in rows { if let Some(x) = on.get_mut(r) { *x = to; } } } self.count(f); }
}
impl Handler for Torrent {
    fn opened(&self, f: &Rc<Form>) { for i in 16..=17 { f.enable(i, false); } self.show(f); if self.meta.borrow().is_none() { unsafe { ShowWindow(f.item(11), SW_HIDE); } f.set(15, "Getting the list of files from other people. You can wait for it, or start now to get everything."); let o = crate::torrent::options(&self.eng.cfg(), self.eng.routers.lock().unwrap().clone()); let s = crate::swarm::Swarm::new(self.link.hash, &self.link.trackers, None, o, Box::new(|_, _| {}), Box::new(|_, _| {})); s.start(); *self.swarm.borrow_mut() = Some(s); f.timer(200); } }
    fn tick(&self, f: &Rc<Form>) { let Some(s) = self.swarm.borrow().clone() else { return }; if let Some(m) = s.meta() { *self.meta.borrow_mut() = Some(m); let s = self.swarm.borrow_mut().take(); work(move || { if let Some(s) = s { s.close(); } }); self.show(f); } else if let Some(e) = s.error() { f.ink(15, Ink::Bad); f.set(15, &e.explain()); f.enable(OK, false); f.enable(18, false); *self.swarm.borrow_mut() = None; } }
    fn notify(&self, _: i32, l: LPARAM) -> Option<LRESULT> { unsafe { if let Some(r) = list_notify(l, self) { return Some(r); } let n = &*(l as *const NMHDR); let f = forms().into_iter().find(|f| f.item(12) == n.hwndFrom)?; match n.code { NM_CLICK | NM_DBLCLK => { let a = &*(l as *const NMITEMACTIVATE); if a.iItem >= 0 && (n.code == NM_DBLCLK || a.ptAction.x < s(26)) { self.flip(&f, &[a.iItem as usize]); } } LVN_KEYDOWN if (*(l as *const NMLVKEYDOWN)).wVKey == VK_SPACE => { let (mut v, mut i) = (vec![], -1); loop { let k = send(n.hwndFrom, LVM_GETNEXTITEM, i as usize, LVNI_SELECTED as isize); if k <= i { break; } i = k; v.push(k as usize); } self.flip(&f, &v); } _ => {} } } Some(0) }
    fn command(&self, f: &Rc<Form>, id: i32, code: u32) {
        match id { 13 if code == EN_CHANGE && !self.busy.get() => self.edited.set(true), 14 => if let Some(p) = pick_folder(f.hwnd(), &f.text(13), SAVES) { f.set(13, &p); }, 16 | 17 => { self.on.borrow_mut().fill(id == 16); self.count(f); }
            OK | 18 => { let dir = f.text(13).trim().to_string(); if !Path::new(&dir).is_absolute() { return say(f.hwnd(), "Add torrent", "Choose a folder to save to."); } let mut d = Data { url: self.link.text(), kind: "torrent".into(), folder: dir.into(), category: self.category(), seq: f.checked(19), ends: f.checked(20), ..Default::default() }; if let Some(m) = &*self.meta.borrow() { self.eng.keep_meta(m, &self.link.trackers); d.file = m.name.clone(); let on = self.on.borrow(); d.skip = self.rows.borrow().iter().enumerate().filter(|(k, _)| !on[*k]).map(|(_, i)| i.to_string()).collect::<Vec<_>>().join(","); } *self.out.borrow_mut() = Some((d, (id == 18).then(|| MAIN.to_string()))); f.end(OK); } _ => {} }
    }
    fn closed(&self, _: &Form) { if let Some(s) = self.swarm.borrow_mut().take() { work(move || s.close()); } }
}
const SEQ_TEXT: &str = "Download in sequential order"; const ENDS_TEXT: &str = "First and last pieces first";
/// The files of a torrent that is already in the list.
struct Files { eng: Arc<Engine>, item: Arc<Item>, now: RefCell<Option<crate::torrent::Files>>, rows: RefCell<Vec<usize>>, on: RefCell<Vec<bool>>, was: (bool, bool) }
impl Rows for Files {
    fn cell(&self, r: usize, c: usize) -> String { let (n, v) = (self.now.borrow(), self.rows.borrow()); let (Some(n), Some(&i)) = (n.as_ref(), v.get(r)) else { return String::new() }; match c { 0 => n.meta.files[i].path.display().to_string(), 1 => crate::app::size(n.meta.files[i].len), _ if n.parts[i] >= 1.0 && !n.skip.contains(&i) => "Complete".into(), _ => format!("{}%", (n.parts[i] * 100.0) as i32) } }
    fn color(&self, r: usize, c: usize) -> u32 { if c == 2 && self.done(r) { pal().good } else if c == 0 && self.on.borrow().get(r) == Some(&true) { pal().text } else { pal().sub } } fn tick(&self, r: usize) -> Option<bool> { self.on.borrow().get(r).copied() } fn icon(&self, r: usize) -> HICON { file_icon(&self.cell(r, 0), false) }
    fn progress(&self, r: usize, c: usize) -> Option<f64> { if c != 2 || self.done(r) { return None; } let (n, v) = (self.now.borrow(), self.rows.borrow()); n.as_ref()?.parts.get(*v.get(r)?).copied().filter(|p| *p > 0.0) }
}
impl Files {
    /// Complete and chosen, so there is nothing left to choose.
    fn done(&self, r: usize) -> bool { let (n, v) = (self.now.borrow(), self.rows.borrow()); n.as_ref().zip(v.get(r)).is_some_and(|(n, &i)| n.parts[i] >= 1.0 && !n.skip.contains(&i) && n.meta.files[i].len > 0) }
    fn pull(&self, f: &Form) {
        let Some(n) = self.eng.torrent_files(&self.item) else { f.set(11, "The list of files hasn't arrived yet."); for i in 16..=17 { f.enable(i, false); } return }; let first = self.now.borrow().is_none(); let rows: Vec<usize> = (0..n.meta.files.len()).filter(|&i| !n.meta.files[i].pad).collect();
        if first { *self.on.borrow_mut() = rows.iter().map(|i| !n.skip.contains(i)).collect(); let k = rows.len(); *self.rows.borrow_mut() = rows; *self.now.borrow_mut() = Some(n); send(f.item(12), LVM_SETITEMCOUNT, k, 0); for i in 16..=17 { f.enable(i, k > 1); } } else { *self.now.borrow_mut() = Some(n); } let k = self.rows.borrow().len(); for r in 0..k { if self.done(r) { self.on.borrow_mut()[r] = true; } } let live = self.item.get().status != Status::Complete; for i in 19..=20 { f.enable(i, live); } self.count(f);
    }
    fn count(&self, f: &Form) { let n = self.now.borrow(); let Some(n) = n.as_ref() else { return }; let on = self.on.borrow(); let (mut k, mut b) = (0, 0); for (r, &i) in self.rows.borrow().iter().enumerate() { if on[r] { k += 1; b += n.meta.files[i].len; } } f.set(11, &format!("{k} of {} files, {}", on.len(), crate::app::size(b))); f.enable(OK, k > 0); unsafe { InvalidateRect(f.item(12), null(), 0); } }
    fn flip(&self, f: &Form, rows: &[usize]) { let v: Vec<usize> = rows.iter().copied().filter(|&r| !self.done(r)).collect(); { let mut on = self.on.borrow_mut(); let to = v.first().and_then(|&r| on.get(r)).is_some_and(|x| !x); for r in v { if let Some(x) = on.get_mut(r) { *x = to; } } } self.count(f); }
}
impl Handler for Files {
    fn opened(&self, f: &Rc<Form>) { self.pull(f); f.timer(500); }
    fn tick(&self, f: &Rc<Form>) { self.pull(f); }
    fn notify(&self, _: i32, l: LPARAM) -> Option<LRESULT> { unsafe { if let Some(r) = list_notify(l, self) { return Some(r); } let h = (*(l as *const NMHDR)).hwndFrom; let f = forms().into_iter().find(|f| f.item(12) == h)?; if let Some(v) = ticked(l) { self.flip(&f, &v); } } Some(0) }
    fn command(&self, f: &Rc<Form>, id: i32, _: u32) {
        match id { 16 | 17 => { let n = self.on.borrow().len(); for r in 0..n { if !self.done(r) { self.on.borrow_mut()[r] = id == 16; } } self.count(f); }
            OK => { let o = (f.checked(19), f.checked(20)); if o != self.was { self.eng.torrent_order(&self.item, o.0, o.1); } if self.now.borrow().is_some() { let skip = { let on = self.on.borrow(); self.rows.borrow().iter().enumerate().filter(|(r, _)| !on[*r]).map(|x| *x.1).collect() }; let over = self.item.get().status == Status::Complete; if let Err(e) = self.eng.choose_files(&self.item, &skip) { return say(f.hwnd(), "Torrent files", &e); } if over && self.item.get().status != Status::Complete { self.eng.start(&self.item); } } f.end(OK); } _ => {} }
    }
}
/// The rows whose tick box was clicked, or that are selected when Space is pressed.
unsafe fn ticked(l: LPARAM) -> Option<Vec<usize>> {
    let n = &*(l as *const NMHDR); match n.code { NM_CLICK | NM_DBLCLK => { let a = &*(l as *const NMITEMACTIVATE); if a.iItem >= 0 && (n.code == NM_DBLCLK || a.ptAction.x < s(26)) { Some(vec![a.iItem as usize]) } else { None } } LVN_KEYDOWN if (*(l as *const NMLVKEYDOWN)).wVKey == VK_SPACE => { let (mut v, mut i) = (vec![], -1); loop { let k = send(n.hwndFrom, LVM_GETNEXTITEM, i as usize, LVNI_SELECTED as isize); if k <= i { break; } i = k; v.push(k as usize); } Some(v) } _ => None }
}
/// Lets the user choose files of a torrent that has already started, and the order in which they come.
pub fn files(owner: HWND, eng: &Arc<Engine>, item: &Arc<Item>) {
    let d = item.get().clone(); let f = Form::new(owner, "Torrent files", (640, 420), false, false); f.label(10, &d.file, Ink::Text, (14, 12, 612, 24)); f.face(10, Face::Bold); f.table(12, &[("File", 400, false), ("Size", 90, true), ("Progress", 100, false)], (14, 42, 612, 250)); f.button(16, "Tick all", 14, 302, 84); f.button(17, "Tick none", 106, 302, 92); f.label(11, "", Ink::Sub, (212, 304, 414, 24));
    f.check(19, SEQ_TEXT, d.seq, 14, 338, 236); f.check(20, ENDS_TEXT, d.ends, 262, 338, 230); ok_cancel(&f, 378, 640, "OK"); f.handler(Files { eng: eng.clone(), item: item.clone(), now: RefCell::default(), rows: RefCell::default(), on: RefCell::default(), was: (d.seq, d.ends) }); f.modal(owner);
}
/// Shows what is in a torrent and lets the user choose files. `what` is a magnet link or the path of a .torrent file.
pub fn torrent(owner: HWND, eng: &Arc<Engine>, what: &str) -> Option<(Data, Option<String>)> {
    use crate::bt; let (link, meta) = if bt::is_magnet(what) { match bt::Magnet::parse(what) { Ok(m) => { let x = eng.saved_meta(&m.hash).map(|x| x.0); (m, x) } Err(e) => { say(owner, "Add torrent", &e); return None; } } } else { match std::fs::metadata(what).map_err(|e| e.to_string()).and_then(|m| if m.len() > 64 << 20 { Err("That file is too large to be a torrent.".into()) } else { std::fs::read(what).map_err(|e| e.to_string()) }).and_then(|b| bt::torrent(&b)) { Ok((m, t)) => (bt::Magnet { hash: m.hash, name: m.name.clone(), trackers: t }, Some(m)), Err(e) => { say(owner, "Add torrent", &format!("PDM can't open this torrent.\n{e}")); return None; } } };
    let f = Form::new(owner, "Add torrent", (640, 450), false, owner.is_null()); f.check(19, SEQ_TEXT, false, 90, 362, 236); f.check(20, ENDS_TEXT, false, 330, 362, 230); f.label(9, "Name", Ink::Text, (14, 14, 70, 24)); f.plain(10, if link.name.is_empty() { "Unknown until the details arrive" } else { &link.name }, 90, 14, 536); f.table(12, &[("File", 480, false), ("Size", 100, true)], (14, 46, 612, 236)); f.button(16, "Tick all", 14, 292, 84); f.button(17, "Tick none", 106, 292, 92); f.label(11, "", Ink::Sub, (212, 294, 400, 24)); f.label(9, "Save to", Ink::Text, (14, 330, 70, 24)); f.field(13, "", 90, 330, 450, false); f.button(14, "Browse", 548, 328, 78); f.label(15, "", Ink::Sub, (212, 290, 414, 36)); f.button(18, "Download Later", 90, 406, 130); f.button(OK, "Start Download", 230, 406, 130); f.button(CANCEL, "Cancel", 534, 406, 92);
    let out = Rc::new(RefCell::new(None)); f.handler(Torrent { eng: eng.clone(), link, meta: RefCell::new(meta.map(Arc::new)), rows: RefCell::default(), on: RefCell::default(), swarm: RefCell::default(), edited: Cell::new(false), busy: Cell::new(false), out: out.clone() }); f.modal(owner); let r = out.borrow_mut().take(); r
}
