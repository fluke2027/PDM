//! The main window: menu, toolbar, categories, list, tray icon, and everything that starts from them.
use crate::{browser::{self, Offer}, bt, install, portable, config::*, dialogs, drag, engine::*, grab, http, media, scan, sys::*, tools, ui::*, update};
use std::{cell::{Cell, RefCell}, collections::VecDeque, ffi::c_void, mem::zeroed, path::Path, ptr::{null, null_mut}, rc::Rc, sync::Arc};
use windows_sys::{core::GUID, Win32::{Foundation::*, Globalization::*, Graphics::Gdi::*, System::{Com::*, DataExchange::*, Memory::*, Ole::*}, UI::{Controls::*, Input::KeyboardAndMouse::*, Shell::*, WindowsAndMessaging::*}}};

#[path = "modern.rs"] pub mod modern;
#[path = "panel.rs"] pub mod panel;

// ---- words and numbers ------------------------------------------------------------------------
pub fn size(b: i64) -> String { if b < 0 { return "Unknown".into(); } if b < 1024 { return format!("{b} B"); } let (mut v, mut i) = (b as f64 / 1024.0, 0); while v >= 1024.0 && i < 3 { v /= 1024.0; i += 1; } if i == 0 { format!("{v:.1} KB") } else { format!("{v:.2} {}", ["KB", "MB", "GB", "TB"][i]) } }
pub fn rate(b: f64) -> String { if b < 1.0 { String::new() } else { size(b as i64) + "/s" } }
pub fn left(t: Option<i64>) -> String { let Some(t) = t else { return String::new() }; if t >= 86400 { format!("{} d {} h", t / 86400, t % 86400 / 3600) } else if t >= 3600 { format!("{} h {} min", t / 3600, t % 3600 / 60) } else if t >= 60 { format!("{} min {} sec", t / 60, t % 60) } else { format!("{} sec", t.max(1)) } }
pub fn percent(d: &Data) -> String { if d.size > 0 || !d.kind.is_empty() { format!("{:.2}%", (d.fraction() * 10000.0).floor() / 100.0) } else { size(d.done()) } }
pub fn time(t: i64) -> String { let l = local(t); format!("{:02}:{:02}", l.wHour, l.wMinute) }
pub fn status(d: &Data) -> String { match d.status { Status::Complete if d.seeding => "Sharing".into(), Status::Connecting if d.kind == "torrent" => "Getting details...".into(), Status::Complete => "Complete".into(), Status::Error => "Error".into(), Status::Queued => if d.done() > 0 { format!("Queued {}", percent(d)) } else { "Queued".into() }, Status::Connecting => "Connecting...".into(), Status::Downloading => percent(d), Status::Paused => if d.done() > 0 { format!("Paused {}", percent(d)) } else { "Not started".into() } } }
fn date(t: i64) -> String { if t <= 0 { return String::new(); } let l = local(t); let mut b = [0u16; 64]; unsafe { GetDateFormatEx(null(), 0, &l, w("dd MMM yyyy").as_ptr(), b.as_mut_ptr(), 64, null()); } format!("{} {:02}:{:02}", from_w(&b), l.wHour, l.wMinute) }

// ---- commands ---------------------------------------------------------------------------------
macro_rules! ids { ($($n:ident)*) => { #[allow(dead_code, non_camel_case_types, clippy::upper_case_acronyms)] #[repr(i32)] enum Id { Start = 99, $($n),* } $(pub const $n: i32 = Id::$n as i32;)* } }
ids! { ADD ADDCLIP EXIT OPEN FOLDER RESUME STOP AGAIN DELETE PROPS LIMIT STOPALL CLEAR SCHED STARTQ STOPQ OPTIONS SIDE ABOUT DEQUEUE UP DOWN COPY SHOW BATCH GRAB IMPORT EXPORT FIND DROPBOX HIDEBOX TORRENT UPDATE LOOK FILES SEQ ENDS TORR PANEL }
const TO: i32 = 1000; const RUNQ: i32 = 1200; const HALTQ: i32 = 1400; const THEME: i32 = 1600; const SORT: i32 = 1800; const LOOKS: i32 = 1900;   // plus the number of the queue
pub const TREE: i32 = 50; pub const LIST: i32 = 51; pub const TOOLS: i32 = 52; pub const SEARCH: i32 = 53;
const ENDED: u32 = WM_APP + 1; const OFFER: u32 = WM_APP + 2; const TRAY: u32 = WM_APP + 3; pub const DROPPED: u32 = WM_APP + 4; const NEXT: u32 = WM_APP + 5; const REVEAL: u32 = WM_APP + 6; pub const PULL: u32 = WM_APP + 7; const DONE: u32 = WM_APP + 8; const SCANNED: u32 = WM_APP + 9; pub const NEWS: u32 = WM_APP + 10; pub const MOVED: u32 = WM_APP + 12; const SIGNED: u32 = WM_APP + 13; /** The tray icon for hidden download windows. */ const HID: u32 = 2;
const BAR: [(i32, &str, &str); 13] = [(ADD, "Add URL", "add"), (RESUME, "Resume", "resume"), (STOP, "Stop", "stop"), (STOPALL, "Stop All", "stopall"), (0, "", ""), (DELETE, "Delete", "delete"), (CLEAR, "Delete Completed", "clear"), (0, "", ""), (OPTIONS, "Options", "options"), (SCHED, "Scheduler", "schedule"), (0, "", ""), (STARTQ, "Start Queue", "startq"), (STOPQ, "Stop Queue", "stopq")];
const COLS: [(&str, i32, bool); 8] = [("File Name", 262, false), ("Q", 36, false), ("Size", 84, true), ("Status", 118, false), ("Time left", 96, false), ("Transfer rate", 96, true), ("Last Try Date", 126, false), ("Description", 130, false)];
const CTX: [(i32, &str); 17] = [(OPEN, "Open"), (FOLDER, "Open folder"), (0, ""), (RESUME, "Resume"), (STOP, "Stop"), (AGAIN, "Download again"), (0, ""), (TO, "Add to queue"), (DEQUEUE, "Remove from queue"), (UP, "Move up in queue\tAlt+Up"), (DOWN, "Move down in queue\tAlt+Down"), (0, ""), (TORR, "Torrent"), (LIMIT, "Speed limit..."), (COPY, "Copy address"), (DELETE, "Delete\tDel"), (PROPS, "Properties")];
const MENUS: [(&str, &[(i32, &str)]); 5] = [("&Tasks", &[(ADD, "&Add URL\tCtrl+N"), (TORRENT, "Add &torrent..."), (BATCH, "Add &batch download..."), (ADDCLIP, "Add links from &clipboard"), (GRAB, "Site &grabber..."), (0, ""), (IMPORT, "&Import..."), (EXPORT, "&Export..."), (0, ""), (EXIT, "E&xit")]), ("&File", &[(OPEN, "&Open"), (FOLDER, "Open &folder"), (0, ""), (RESUME, "&Resume"), (STOP, "&Stop"), (AGAIN, "Download a&gain"), (DELETE, "&Delete\tDel"), (0, ""), (LIMIT, "Speed &limit..."), (PROPS, "&Properties")]),
    ("&Downloads", &[(STOPALL, "Stop &All"), (CLEAR, "&Delete Completed"), (0, ""), (SCHED, "&Queues and scheduler"), (STARTQ, "&Start Queue"), (STOPQ, "S&top Queue"), (0, ""), (OPTIONS, "&Options")]), ("&View", &[(FIND, "&Find\tCtrl+F"), (SIDE, "&Categories"), (DROPBOX, "&Drop target"), (PANEL, "&Files of the selected torrent"), (0, ""), (LOOK, "&Interface"), (THEME, "&Theme")]), ("&Help", &[(UPDATE, "Check for &updates..."), (0, ""), (ABOUT, "&About PDM")])];
fn menu(items: &[(i32, &str)]) -> HMENU { unsafe { let m = CreatePopupMenu(); for (id, t) in items { if *id == 0 { AppendMenuW(m, MF_SEPARATOR, 0, null()); } else if *id == THEME { let t = CreatePopupMenu(); for (i, n) in theme_names().iter().enumerate() { if i == 1 { AppendMenuW(t, MF_SEPARATOR, 0, null()); } AppendMenuW(t, MF_STRING, THEME as usize + i, w(if i == 0 { "Match Windows" } else { n }).as_ptr()); } AppendMenuW(m, MF_POPUP, t as usize, w("&Theme").as_ptr()); } else if *id == LOOK { let k = CreatePopupMenu(); for (i, n) in LOOK_NAMES.iter().enumerate() { AppendMenuW(k, MF_STRING, LOOKS as usize + i, w(&format!("&{n}")).as_ptr()); } AppendMenuW(m, MF_POPUP, k as usize, w(t).as_ptr()); } else if *id == TORR { AppendMenuW(m, MF_POPUP, menu(&[(FILES, "Choose files..."), (0, ""), (SEQ, "Download in sequential order"), (ENDS, "First and last pieces first")]) as usize, w(t).as_ptr()); } else if *id == TO { AppendMenuW(m, MF_POPUP, CreatePopupMenu() as usize, w(t).as_ptr()); } else { AppendMenuW(m, MF_STRING, *id as usize, w(t).as_ptr()); } } m } }

/// The groups torrents are shown in, numbered from 0 in `TORRENTS << 16`. One torrent can be in several.
pub const TORRENT_GROUPS: [&str; 7] = ["Downloading", "Seeding", "Paused", "Active", "Inactive", "Completed", "Failed"]; pub const TORRENTS: isize = 6;
fn in_group(k: usize, i: &Item, d: &Data) -> bool {
    let moving = || d.status.active() && d.speed >= 1.0 || (d.seeding || d.status.active()) && i.swarm().is_some_and(|s| s.faces().iter().map(|f| f.rate_up).sum::<f64>() >= 1.0);
    d.kind == "torrent" && match k { 0 => d.status.active() || d.status == Status::Queued, 1 => d.seeding, 2 => d.status == Status::Paused, 3 => moving(), 4 => !moving(), 5 => d.status == Status::Complete, 6 => d.status == Status::Error, _ => true }
}
/// The two main windows to choose from.
pub const LOOK_NAMES: [&str; 2] = ["Classic", "Modern"];
struct Row { item: Arc<Item>, cells: [String; 8], /** The second line of a card in the modern look. */ line: String, status: Status, part: f64, folder: bool }
type Window = (Arc<Item>, Rc<Form>, Rc<Cell<bool>>);
pub struct App { pub eng: Arc<Engine>, hwnd: Cell<HWND>, list: Cell<HWND>, tree: Cell<HWND>, tools: Cell<HWND>, ctx: Cell<HMENU>, traymenu: Cell<HMENU>, rows: RefCell<Vec<Row>>, sort: Cell<(i32, bool)>, side: Cell<i32>, side_on: Cell<bool>, drag: Cell<bool>, windows: RefCell<Vec<Window>>, offers: RefCell<VecDeque<Offer>>, search: Cell<HWND>, drop: Cell<HWND>, cats: RefCell<Vec<String>>, qs: RefCell<Vec<String>>, building: Cell<bool>, asking: Cell<bool>, quitting: Cell<bool>, clip: RefCell<String>, foot: RefCell<String>, tip: RefCell<String>, /** What the tray's arrow icon says; empty while there is none. */ hid: RefCell<String>, taskbar: Cell<u32>, /** A new version to mention when the window is opened. */ news: RefCell<Option<update::News>>, /** Downloads that wait for a login. */ locked: RefCell<VecDeque<Arc<Item>>>, /** The one being asked about, its server, and what was typed. */ signing: RefCell<Option<(Arc<Item>, String, dialogs::Typed)>>, /** Servers the user gave no login for. */ declined: RefCell<Vec<String>>, m: modern::State, pub panel: panel::Panel }
thread_local! { static APP: RefCell<Option<Rc<App>>> = const { RefCell::new(None) }; }
pub fn app() -> Option<Rc<App>> { APP.with_borrow(|a| a.clone()) }
pub fn hwnd() -> HWND { app().map_or(null_mut(), |a| a.hwnd.get()) }

impl Rows for App {
    fn cell(&self, r: usize, c: usize) -> String { self.rows.borrow().get(r).map_or(String::new(), |x| if self.m.on.get() { [&x.cells[0], &x.cells[3], &x.line].map(|t| t.as_str()).join(", ") } else { x.cells[c].clone() }) }
    fn color(&self, r: usize, c: usize) -> u32 { let p = pal(); match (c, self.rows.borrow().get(r).map(|x| x.status)) { (3, Some(Status::Error)) => p.bad, (3, Some(Status::Complete)) => p.good, (6.., _) => p.sub, _ => p.text } }
    fn icon(&self, r: usize) -> HICON { self.rows.borrow().get(r).map_or(null_mut(), |x| if x.folder { file_icon("/", false) } else { file_icon(&x.cells[0], false) }) }
    fn progress(&self, r: usize, c: usize) -> Option<f64> { if c != 3 { return None; } self.rows.borrow().get(r).filter(|x| x.status == Status::Downloading && x.part >= 0.0).map(|x| x.part) }
}

pub fn urls(t: &str) -> Vec<String> { let mut v: Vec<String> = vec![]; for u in t.split_whitespace().filter(|u| http::is_url(u) || bt::is_magnet(u)) { if !v.iter().any(|x| x == u) { v.push(u.into()); } if v.len() == 500 { break; } } v }

impl App {
    /// Creates the main window, hidden.
    pub fn create(eng: Arc<Engine>) -> Rc<App> {
        unsafe {
            let c = eng.cfg(); set_theme(&c.theme); OleInitialize(null_mut()); let a = Rc::new(App { eng, hwnd: Cell::new(null_mut()), list: Cell::new(null_mut()), tree: Cell::new(null_mut()), tools: Cell::new(null_mut()), ctx: Cell::new(menu(&CTX)), traymenu: Cell::new(menu(&[(SHOW, "Open PDM"), (ADD, "Add URL"), (STARTQ, "Start Queue"), (STOPALL, "Stop All"), (0, ""), (EXIT, "Exit")])), rows: RefCell::default(), sort: Cell::new((-1, false)), side: Cell::new(s(204)), side_on: Cell::new(true), drag: Cell::new(false), windows: RefCell::default(), offers: RefCell::default(), search: Cell::new(null_mut()), drop: Cell::new(null_mut()), cats: RefCell::default(), qs: RefCell::default(), building: Cell::new(false), asking: Cell::new(false), quitting: Cell::new(false), clip: RefCell::default(), foot: RefCell::default(), tip: RefCell::default(), hid: RefCell::default(), taskbar: Cell::new(RegisterWindowMessageW(w("TaskbarCreated").as_ptr())), news: RefCell::default(), locked: RefCell::default(), signing: RefCell::default(), declined: RefCell::default(), m: modern::State::default(), panel: Default::default() });
            APP.set(Some(a.clone())); let mut k: WNDCLASSW = zeroed(); let n = w("PDMMain"); k.lpfnWndProc = Some(main_proc); k.hInstance = module(); k.lpszClassName = n.as_ptr(); k.hCursor = LoadCursorW(null_mut(), IDC_ARROW); k.hIcon = app_icon(true); RegisterClassW(&k);
            let bar = CreateMenu(); for (t, items) in MENUS { AppendMenuW(bar, MF_POPUP, menu(items) as usize, w(t).as_ptr()); } let mut r = rect(0, 0, s(1170), s(560)); AdjustWindowRectEx(&mut r, WS_OVERLAPPEDWINDOW, 1, 0);
            let h = CreateWindowExW(0, n.as_ptr(), w("PDM").as_ptr(), WS_OVERLAPPEDWINDOW | WS_CLIPCHILDREN, 0, 0, r.right - r.left, r.bottom - r.top, null_mut(), bar, module(), null()); a.hwnd.set(h); send(h, WM_SETICON, ICON_SMALL as usize, app_icon(false) as isize); a.build(); a.p_build(); a.m_build(); a.restore(&c); a.skin(); a.restyle(c.look == LOOK_NAMES[1]);
            let t = [ACCEL { fVirt: FCONTROL | FVIRTKEY, key: b'N' as u16, cmd: ADD as u16 }, ACCEL { fVirt: FCONTROL | FVIRTKEY, key: b'F' as u16, cmd: FIND as u16 }, ACCEL { fVirt: FALT | FVIRTKEY, key: VK_UP, cmd: UP as u16 }, ACCEL { fVirt: FALT | FVIRTKEY, key: VK_DOWN, cmd: DOWN as u16 }]; crate::ui::ACCEL.set((h, CreateAcceleratorTableW(t.as_ptr(), 4))); AddClipboardFormatListener(h); register_drop(h); a.tray(NIM_ADD);
            let p = h as usize; a.eng.on_event(move |e| match e { Event::Ended(i) => { let b = Box::into_raw(Box::new(i)); if PostMessageW(p as HWND, ENDED, 0, b as isize) == 0 { drop(Box::from_raw(b)); } } Event::QueueDone(q, x) => { let b = Box::into_raw(Box::new((q, x))); if PostMessageW(p as HWND, DONE, 0, b as isize) == 0 { drop(Box::from_raw(b)); } } });
            if c.drop_box { a.drop_box(true); } a.pull(); a
        }
    }
    unsafe fn build(&self) {
        let h = self.hwnd.get(); let t = CreateWindowExW(0, w("ToolbarWindow32").as_ptr(), w("Tools").as_ptr(), WS_CHILD | WS_VISIBLE | WS_CLIPSIBLINGS | TBSTYLE_FLAT | CCS_NODIVIDER as u32 | CCS_NORESIZE as u32 | CCS_NOPARENTALIGN as u32, 0, 0, 10, 10, h, TOOLS as usize as HMENU, module(), null()); self.tools.set(t);
        send(t, TB_BUTTONSTRUCTSIZE, size_of::<TBBUTTON>(), 0); send(t, WM_SETFONT, font(Face::Normal) as usize, 0); send(t, TB_SETEXTENDEDSTYLE, 0, TBSTYLE_EX_DOUBLEBUFFER as isize); send(t, TB_SETBITMAPSIZE, 0, (s(36) << 16) as isize);
        for (id, n, _) in BAR { let n = w(n); let mut b: TBBUTTON = zeroed(); b.idCommand = id; if id == 0 { b.iBitmap = s(9); b.fsStyle = BTNS_SEP as u8; } else { b.iBitmap = -2; b.fsState = TBSTATE_ENABLED as u8; b.iString = n.as_ptr() as isize; } send(t, TB_ADDBUTTONSW, 1, &b as *const _ as isize); } send(t, TB_SETBUTTONSIZE, 0, (s(56) << 16 | s(60)) as isize);
        for (id, n, _) in BAR { let n = w(n); if id != 0 { let mut i: TBBUTTONINFOW = zeroed(); i.cbSize = size_of::<TBBUTTONINFOW>() as u32; i.dwMask = TBIF_SIZE; i.cx = (text_width(&from_w(&n), Face::Normal) + s(18)) as u16; send(t, TB_SETBUTTONINFOW, id as usize, &i as *const _ as isize); } }
        let t = CreateWindowExW(0, w("SysTreeView32").as_ptr(), w("Categories").as_ptr(), WS_CHILD | WS_VISIBLE | WS_TABSTOP | WS_CLIPSIBLINGS | TVS_HASBUTTONS | TVS_SHOWSELALWAYS | TVS_FULLROWSELECT | TVS_NOHSCROLL | TVS_LINESATROOT, 0, 0, 10, 10, h, TREE as usize as HMENU, module(), null()); self.tree.set(t); send(t, WM_SETFONT, font(Face::Normal) as usize, 0); send(t, TVM_SETEXTENDEDSTYLE, TVS_EX_DOUBLEBUFFER as usize, TVS_EX_DOUBLEBUFFER as isize); send(t, TVM_SETITEMHEIGHT, s(24) as usize, 0);
        let e = CreateWindowExW(0, w("EDIT").as_ptr(), null(), WS_CHILD | WS_VISIBLE | WS_TABSTOP | WS_CLIPSIBLINGS | ES_AUTOHSCROLL as u32, 0, 0, 10, 10, h, SEARCH as usize as HMENU, module(), null()); self.search.set(e); send(e, WM_SETFONT, font(Face::Normal) as usize, 0); send(e, EM_SETCUEBANNER, 1, w("Search downloads").as_ptr() as isize); send(e, EM_SETLIMITTEXT, 200, 0);
        self.list.set(make_list(h, LIST, &COLS, false, false)); self.build_tree();
    }
    /// Fills the tree with the current categories and queues, keeping the selection where possible.
    pub fn build_tree(&self) {
        let c = self.eng.cfg(); let (cats, qs) = (c.category_names(), c.queues.iter().map(|q| q.name.clone()).collect::<Vec<_>>()); if *self.cats.borrow() == cats && *self.qs.borrow() == qs { return; } let t = self.tree.get(); let old = self.filter(); self.building.set(true); send(t, WM_SETREDRAW, 0, 0); send(t, TVM_DELETEITEM, 0, TVI_ROOT as isize); let mut again = 0;
        let mut add = |parent: isize, text: &str, img: usize, key: isize| { let mut n = w(text); let mut i: TVINSERTSTRUCTW = unsafe { zeroed() }; i.hParent = parent as HTREEITEM; i.hInsertAfter = TVI_LAST; unsafe { let m = &mut i.Anonymous.item; m.mask = TVIF_TEXT | TVIF_IMAGE | TVIF_SELECTEDIMAGE | TVIF_PARAM; m.pszText = n.as_mut_ptr(); m.iImage = img as i32; m.iSelectedImage = img as i32; m.lParam = key; } let h = send(t, TVM_INSERTITEMW, 0, &i as *const _ as isize); if key == old { again = h; } h };
        let plain = DEFAULT_CATEGORIES.len(); let image = |n: &str| DEFAULT_CATEGORIES.iter().position(|d| d.0 == n).unwrap_or(plain); let mut first = 0; for (k, n) in ["All Downloads", "Unfinished", "Finished"].iter().enumerate() { let p = add(TVI_ROOT as isize, n, plain, (k as isize) << 16 | 0xffff); for (i, c) in cats.iter().enumerate() { add(p, c, image(c), (k << 16 | i) as isize); } if k == 0 { first = p; } }
        let q = add(TVI_ROOT as isize, "Queues", plain, 3 << 16 | 0xffff); for (i, n) in qs.iter().enumerate() { add(q, n, plain, 3 << 16 | i as isize); }
        let g = add(TVI_ROOT as isize, "Torrents", image("Torrents"), TORRENTS << 16 | 0xffff); for (i, n) in TORRENT_GROUPS.iter().enumerate() { add(g, n, image("Torrents"), TORRENTS << 16 | i as isize); } for x in [first, q, g] { send(t, TVM_EXPAND, TVE_EXPAND as usize, x); } let (c0, q0) = (self.cats.replace(cats), self.qs.replace(qs)); self.m_moved(&c0, &q0); self.building.set(false); send(t, TVM_SELECTITEM, TVGN_CARET as usize, if again != 0 { again } else { first }); send(t, WM_SETREDRAW, 1, 0); unsafe { InvalidateRect(t, null(), 1); }
    }
    /// Selects the entry with this key in the tree of the classic look.
    fn tree_select(&self, key: isize) {
        let t = self.tree.get(); let mut at = send(t, TVM_GETNEXTITEM, TVGN_ROOT as usize, 0); let mut todo = vec![]; while at != 0 { let mut i: TVITEMW = unsafe { zeroed() }; i.mask = TVIF_PARAM; i.hItem = at as HTREEITEM; if send(t, TVM_GETITEMW, 0, &mut i as *mut _ as isize) != 0 && i.lParam == key { self.building.set(true); send(t, TVM_SELECTITEM, TVGN_CARET as usize, at); self.building.set(false); return; } for how in [TVGN_NEXT, TVGN_CHILD] { let n = send(t, TVM_GETNEXTITEM, how as usize, at); if n != 0 { todo.push(n); } } at = todo.pop().unwrap_or(0); }
    }
    pub fn skin(&self) {
        unsafe {
            self.m_skin(); self.p_skin(); let (h, t, p) = (self.hwnd.get(), self.tree.get(), pal()); title_bar(h); skin_list(self.m.table.get()); theme(t, "DarkMode_Explorer", "Explorer"); send(t, TVM_SETBKCOLOR, 0, p.field as isize); send(t, TVM_SETTEXTCOLOR, 0, p.text as isize);
            let z = s(16); let im = ImageList_Create(z, z, ILC_COLOR32, 7, 0); for n in DEFAULT_CATEGORIES.iter().map(|d| d.0).chain(["folder"]) { let i = make_icon(n, z); ImageList_ReplaceIcon(im, -1, i); DestroyIcon(i); } let old = send(t, TVM_SETIMAGELIST, TVSIL_NORMAL as usize, im); if old != 0 { ImageList_Destroy(old); } RedrawWindow(h, null(), null_mut(), RDW_INVALIDATE | RDW_ERASE | RDW_ALLCHILDREN | RDW_FRAME);
        }
    }
    fn arrange(&self) {
        if self.m.on.get() { return self.m_arrange(); }
        unsafe { let h = self.hwnd.get(); let r = client(h); let (top, foot) = (s(62), r.bottom - s(24)); let on = self.side_on.get(); let x = if on { self.side.get().clamp(s(80), (r.right - s(120)).max(s(80))) } else { 0 }; let gap = if on { s(3) } else { 0 }; let bx = s(190).min(r.right / 4); MoveWindow(self.tools.get(), 0, 0, r.right - bx - s(16), top, 1); MoveWindow(self.search.get(), r.right - bx - s(2), s(22), bx - s(16), s(17), 1);
            ShowWindow(self.tree.get(), if on { SW_SHOWNA } else { SW_HIDE }); MoveWindow(self.tree.get(), 0, top + s(26), x, (foot - top - s(26)).max(0), 1); let q = self.p_arrange(rect(x + gap, top, r.right, foot), (0, 0)); MoveWindow(self.list.get(), q.left, q.top, (q.right - q.left).max(0), (q.bottom - q.top).max(0), 1); InvalidateRect(h, null(), 0); }
    }
    fn paint(&self, dc: HDC) { if self.m.on.get() { return self.m_paint(dc); } let (p, r) = (pal(), client(self.hwnd.get())); let (top, foot) = (s(62), r.bottom - s(24)); fill(dc, r, p.line); fill(dc, rect(0, 0, r.right, top - 1), p.panel); let q = grow(place(self.search.get(), self.hwnd.get()), s(7), s(5)); fill(dc, q, p.field); frame(dc, q, if unsafe { GetFocus() } == self.search.get() { p.accent } else { p.line }); if self.side_on.get() { let x = place(self.tree.get(), self.hwnd.get()).right; fill(dc, rect(0, top, x, top + s(26)), p.panel); text(dc, "Categories", rect(s(8), top, x, top + s(26)), p.text, Face::Bold, LINE); } fill(dc, rect(0, foot + 1, r.right, r.bottom), p.panel); text(dc, &self.foot.borrow(), rect(s(8), foot, r.right - s(8), r.bottom), p.text, Face::Normal, LINE); }

    fn selected(&self) -> Vec<Arc<Item>> { let r = self.rows.borrow(); let l = self.list.get(); let (mut v, mut i) = (vec![], -1); loop { let n = send(l, LVM_GETNEXTITEM, i as usize, LVNI_SELECTED as isize); if n <= i { return v; } i = n; if let Some(x) = r.get(i as usize) { v.push(x.item.clone()); } } }
    fn select(&self, f: impl Fn(&Arc<Item>) -> bool) {
        let v: Vec<usize> = self.rows.borrow().iter().enumerate().filter(|r| f(&r.1.item)).map(|r| r.0).collect(); let l = self.list.get(); let mut i: LVITEMW = unsafe { zeroed() }; i.stateMask = LVIS_SELECTED | LVIS_FOCUSED; send(l, LVM_SETITEMSTATE, usize::MAX, &i as *const _ as isize); i.stateMask = LVIS_SELECTED;
        for (k, r) in v.into_iter().enumerate() { i.state = LVIS_SELECTED | if k == 0 { LVIS_FOCUSED } else { 0 }; i.stateMask = i.state; send(l, LVM_SETITEMSTATE, r, &i as *const _ as isize); }
    }
    fn filter(&self) -> isize { if self.m.on.get() { return self.m.view.get(); } unsafe { let t = self.tree.get(); let mut i: TVITEMW = zeroed(); i.mask = TVIF_PARAM; i.hItem = send(t, TVM_GETNEXTITEM, TVGN_CARET as usize, 0) as HTREEITEM; if i.hItem == 0 as HTREEITEM || send(t, TVM_GETITEMW, 0, &mut i as *mut _ as isize) == 0 { 0xffff } else { i.lParam } } }

    /// Brings the list, buttons and tray up to date with the engine.
    pub fn pull(&self) {
        if self.quitting.get() { return; }
        let all = self.eng.items(); let (mut active, mut speed) = (0, 0.0);
        if unsafe { IsWindowVisible(self.hwnd.get()) != 0 && IsIconic(self.hwnd.get()) == 0 } {
            let f = self.filter(); let (kind, cat) = (f >> 16, (f & 0xffff) as usize); let find = window_text(self.search.get()).trim().to_lowercase(); let (cats, qs) = (self.cats.borrow().clone(), self.qs.borrow().clone()); let mut v: Vec<(Row, i64, i64, i64)> = vec![]; let modern = self.m.on.get(); let outside = |cat: usize, d: &Data| cats.get(cat).is_some_and(|c| if c == GENERAL { cats[..cats.len() - 1].contains(&d.category) } else { *c != d.category }); let mut n = modern::Counts { cats: vec![0; cats.len()], qs: vec![0; qs.len()], ..Default::default() };
            for i in &all {
                let d = i.get(); if d.status.active() { active += 1; speed += d.speed; } let done = d.status == Status::Complete;
                if modern { n.all += 1; for (k, x) in n.cats.iter_mut().enumerate() { *x += !outside(k, &d) as usize; } for (q, x) in qs.iter().zip(&mut n.qs) { *x += (*q == d.queue) as usize; } if kind == 3 || !outside(cat, &d) { for (k, on) in [(0, true), (1, !done), (2, done), (4, d.status.active()), (5, d.status == Status::Error)] { n.kinds[k] += on as usize; } } if d.kind == "torrent" { for (k, x) in n.torrents.iter_mut().enumerate() { *x += in_group(k, i, &d) as usize; } } }
                if match kind { 1 => done, 2 => !done, 3 => !d.queued() || qs.get(cat).is_some_and(|q| *q != d.queue), 4 => !d.status.active(), 5 => d.status != Status::Error, TORRENTS => !in_group(cat, i, &d), _ => false } || kind != 3 && kind != TORRENTS && outside(cat, &d) { continue; }
                if !find.is_empty() && ![&d.file, &d.url, &d.description].iter().any(|x| x.to_lowercase().contains(&find)) { continue; }
                let cells = [d.file.clone(), if d.queued() { "Q".into() } else { String::new() }, if d.size < 0 { String::new() } else { size(d.size) }, status(&d), left(d.seconds_left()), if d.seeding { let up: f64 = i.swarm().map_or(0.0, |s| s.faces().iter().map(|f| f.rate_up).sum()); if up < 1.0 { String::new() } else { format!("\u{2191} {}", rate(up)) } } else { rate(d.speed) }, date(d.tried), if d.status == Status::Error { d.error.clone() } else if d.description.is_empty() { d.note.clone() } else { d.description.clone() }];
                v.push((Row { item: i.clone(), folder: d.kind == "torrent" && self.eng.cfg().category_of(&d.file) == GENERAL, cells, line: if modern { modern::line(&self.eng, i, &d) } else { String::new() }, status: d.status, part: if d.size > 0 || !d.kind.is_empty() { d.fraction() } else { -1.0 } }, d.size, d.tried, d.order));
            }
            let (col, down) = self.sort.get(); if kind == 3 { v.sort_by_key(|x| x.3); } else if col == -1 { v.reverse(); } else if col >= 0 { v.sort_by(|a, b| { let o = match col { 0 => a.0.cells[0].to_lowercase().cmp(&b.0.cells[0].to_lowercase()), 1 => a.3.cmp(&b.3), 2 => a.1.cmp(&b.1), 3 => a.0.status.cmp(&b.0.status).then(a.0.part.total_cmp(&b.0.part)), 6 => a.2.cmp(&b.2), 7 => a.0.cells[7].to_lowercase().cmp(&b.0.cells[7].to_lowercase()), _ => a.0.cells[col as usize].cmp(&b.0.cells[col as usize]) }; if down { o.reverse() } else { o } }); }
            drop(self.m.counts.replace(n)); let new: Vec<Row> = v.into_iter().map(|x| x.0).collect(); let same = { let o = self.rows.borrow(); o.len() == new.len() && o.iter().zip(&new).all(|(a, b)| Arc::ptr_eq(&a.item, &b.item)) }; let l = self.list.get();
            if same { let old = self.rows.replace(new); let ch: Vec<usize> = { let n = self.rows.borrow(); (0..n.len()).filter(|&i| n[i].cells != old[i].cells || n[i].line != old[i].line || n[i].status != old[i].status || n[i].part != old[i].part).collect() }; for i in ch { send(l, LVM_REDRAWITEMS, i, i as isize); } }
            else { let sel = self.selected(); let n = new.len(); drop(self.rows.replace(new)); send(l, LVM_SETITEMCOUNT, n, LVSICF_NOSCROLL as isize); self.select(|i| sel.iter().any(|x| Arc::ptr_eq(x, i))); unsafe { InvalidateRect(l, null(), 0); } }
        } else { for i in &all { let d = i.get(); if d.status.active() { active += 1; speed += d.speed; } } }
        let c = self.eng.cfg(); let mut t = if active == 0 { "No active downloads".to_string() } else { format!("{active} downloading at {}", if speed < 1.0 { "0 B/s".into() } else { rate(speed) }) }; for q in &c.queues { if self.eng.queue_running(&q.name) { t += &format!("   |   {} running", if q.name == MAIN { "Queue" } else { &q.name }); } } if let Some(u) = self.eng.capped_until() { t += &format!("   |   Data limit reached until {}", time(u)); } if c.limit_on { t += &format!("   |   Limited to {}", rate(c.speed_limit as f64)); } for q in &c.queues { if q.start_on { t += &format!("   |   {} starts {}{}", if q.name == MAIN { "Queue" } else { &q.name }, if q.once.is_empty() { String::from("at ") } else { format!("{} at ", q.once) }, q.start); } }
        if *self.foot.borrow() != t { *self.foot.borrow_mut() = t; let mut r = client(self.hwnd.get()); r.top = r.bottom - s(24); unsafe { InvalidateRect(self.hwnd.get(), &r, 0); } } let tip = if active == 0 { "PDM".into() } else { format!("PDM - {active} active, {}", rate(speed)) }; if *self.tip.borrow() != tip { *self.tip.borrow_mut() = tip; self.tray(NIM_MODIFY); }
        // The main window's taskbar icon stands for the downloads that have no window of their own.
        let (mut sum, mut all_of, mut any) = (0.0, 0.0, false); { let own = self.windows.borrow(); for i in &all { let d = i.get(); if d.status.active() && !own.iter().any(|x| Arc::ptr_eq(&x.0, i) && !x.1.hwnd().is_null() && unsafe { IsWindowVisible(x.1.hwnd()) } != 0) { any = true; if d.size > 0 || d.fraction() > 0.0 { let z = d.size.max(1) as f64; sum += z * d.fraction(); all_of += z; } } } }
        task(self.hwnd.get(), if !any { Task::Off } else if all_of <= 0.0 { Task::Busy } else if self.eng.capped_until().is_some() { Task::Paused } else { Task::On }, sum / f64::max(all_of, 1.0));
        self.enable(); self.m_pulse(active, speed); self.hid_icon(false); self.p_look(false);
        // Nothing needs watching while hidden and idle, so let the processor sleep.
        unsafe { if IsWindowVisible(self.hwnd.get()) != 0 || active > 0 { SetTimer(self.hwnd.get(), 1, 500, None); } else { KillTimer(self.hwnd.get(), 1); } }
    }
    fn allowed(&self, id: i32) -> bool {
        let v = self.selected(); let any = |f: &dyn Fn(&Data) -> bool| v.iter().any(|i| f(&i.get())); let one = v.len() == 1; let all = |f: &dyn Fn(&Data) -> bool| self.eng.items().iter().any(|i| f(&i.get()));
        match id { RESUME => any(&|d| !d.status.active() && (d.status != Status::Complete || d.kind == "torrent" && !d.seeding)), STOP => any(&|d| d.status.active() || d.status == Status::Queued || d.seeding), DELETE | COPY => !v.is_empty(), PROPS | AGAIN | FOLDER => one, OPEN => one && any(&|d| d.status == Status::Complete), DEQUEUE | UP | DOWN => any(&|d| d.queued()), TORR => any(&|d| d.kind == "torrent"), FILES => one && any(&|d| d.kind == "torrent"), SEQ | ENDS => any(&|d| d.kind == "torrent" && d.status != Status::Complete), LIMIT | TO => any(&|d| d.status != Status::Complete), EXPORT => all(&|_| true), STOPALL => all(&|d| d.status.active() || d.seeding), CLEAR => all(&|d| d.status == Status::Complete), STARTQ => { let n = self.eng.items().iter().any(|i| { let d = i.get(); d.queued() && !self.eng.queue_running(&d.queue) }); n } STOPQ => self.eng.any_queue_running(), _ => true }
    }
    fn enable(&self) { if self.m.on.get() { return self.m_refresh(); } let t = self.tools.get(); for (id, _, _) in BAR { if id != 0 { let on = self.allowed(id); if (send(t, TB_ISBUTTONENABLED, id as usize, 0) != 0) != on { send(t, TB_ENABLEBUTTON, id as usize, on as isize); } } } }
    /// The queue a toolbar button means: the one selected on the left, or the only one it can apply to. Asks if that isn't clear.
    fn which_queue(&self, start: bool) -> Option<String> {
        let f = self.filter(); let qs = self.qs.borrow().clone(); let fits = |q: &String| if start { !self.eng.queue_running(q) && self.eng.items().iter().any(|i| i.get().queue == *q) } else { self.eng.queue_running(q) }; if f >> 16 == 3 { if let Some(q) = qs.get((f & 0xffff) as usize).filter(|q| fits(q)) { return Some(q.clone()); } }
        let v: Vec<(usize, &String)> = qs.iter().enumerate().filter(|q| fits(q.1)).collect(); if v.len() < 2 { return v.first().map(|q| q.1.clone()); } unsafe { let m = CreatePopupMenu(); for (i, q) in &v { AppendMenuW(m, MF_STRING, i + 1, w(&q.replace('&', "&&")).as_ptr()); } let mut r: RECT = zeroed(); if self.m.on.get() { let mut p = zeroed(); GetCursorPos(&mut p); r.left = p.x; r.bottom = p.y; } else { let i = BAR.iter().position(|b| b.0 == if start { STARTQ } else { STOPQ }).unwrap(); send(self.tools.get(), TB_GETITEMRECT, i, &mut r as *mut _ as isize); MapWindowPoints(self.tools.get(), null_mut(), &mut r as *mut _ as *mut POINT, 2); } let k = TrackPopupMenu(m, TPM_RETURNCMD | TPM_NONOTIFY, r.left, r.bottom, 0, self.hwnd.get(), null()); DestroyMenu(m); if k > 0 { qs.get(k as usize - 1).cloned() } else { None } }
    }
    unsafe fn prepare(&self, m: HMENU) {
        if GetMenuItemCount(self.ctx.get()) > 0 && m == GetSubMenu(self.ctx.get(), CTX.iter().position(|c| c.0 == TO).unwrap() as i32) { while RemoveMenu(m, 0, MF_BYPOSITION) != 0 {} for (i, q) in self.qs.borrow().iter().enumerate() { AppendMenuW(m, MF_STRING, TO as usize + i, w(&q.replace('&', "&&")).as_ptr()); } return; }
        if m == self.ctx.get() { for id in [TO, TORR] { EnableMenuItem(m, CTX.iter().position(|c| c.0 == id).unwrap() as u32, MF_BYPOSITION | if self.allowed(id) { MF_ENABLED } else { MF_GRAYED }); } }
        let theme = self.eng.cfg().theme; let theme = theme_names().iter().position(|n| *n == theme).unwrap_or(0) as i32; for i in 0..GetMenuItemCount(m) { let id = GetMenuItemID(m, i) as i32; if id < ADD { continue; } EnableMenuItem(m, id as u32, if self.allowed(id) { MF_ENABLED } else { MF_GRAYED }); let ordered = |f: &dyn Fn(&Data) -> bool| { let v: Vec<Arc<Item>> = self.selected().into_iter().filter(|i| i.get().kind == "torrent").collect(); !v.is_empty() && v.iter().all(|i| f(&i.get())) }; let on = match id { SEQ => ordered(&|d| d.seq), ENDS => ordered(&|d| d.ends), SIDE => self.side_on.get(), DROPBOX => !self.drop.get().is_null(), PANEL => self.eng.cfg().files_panel, x if x >= LOOKS => (x - LOOKS == 1) == self.m.on.get(), x if x >= SORT => x - SORT == self.sorted(), x if x >= THEME => x - THEME == theme, _ => false }; CheckMenuItem(m, id as u32, if on { MF_CHECKED } else { MF_UNCHECKED }); } }

    pub fn command(self: &Rc<Self>, id: i32) {
        if !self.allowed(id) { return; } let v = self.selected(); let h = self.hwnd.get(); let show = self.eng.cfg().show_progress; let first = v.first().map(|i| i.get().clone());
        match id {
            ADD => self.ask(None), EXIT => self.quit(), SHOW => self.reveal(), RESUME => { for i in &v { self.eng.start(i); } if v.len() == 1 && show && v[0].get().status != Status::Complete { self.window(&v[0], true); } } STOP => for i in &v { self.eng.stop(i); }, STOPALL => self.eng.stop_all(), STARTQ => if let Some(q) = self.which_queue(true) { self.eng.start_queue(&q); }, STOPQ => if let Some(q) = self.which_queue(false) { self.eng.stop_queue(&q); }, UP | DOWN => { self.eng.move_in_queue(&v, id == UP); }
            ADDCLIP => { let u = urls(&dialogs::clipboard_text()); if u.is_empty() { dialogs::say(h, "Add links", "There are no web links on the clipboard."); } else if dialogs::ask(h, "Add links", &format!("Add {} {} to the download queue?\n\n{}{}", u.len(), if u.len() == 1 { "link" } else { "links" }, u[0], if u.len() > 1 { "\n..." } else { "" }), Some("Add"), None).is_some() { for x in u { if let Ok(i) = self.eng.add(Data { url: x, ..Default::default() }) { self.eng.enqueue(&i, MAIN); } } } }
            DELETE => self.delete(v), CLEAR => if dialogs::ask(h, "Delete completed", "Remove all completed downloads from the list?\nThe downloaded files stay on your computer.", Some("Remove"), None).is_some() { for i in self.eng.items() { if i.get().status == Status::Complete { self.eng.remove(&i, false); } } },
            OPTIONS => { dialogs::options(h, &self.eng); self.retheme(); } SCHED => { let f = self.filter(); let q = if f >> 16 == 3 { self.qs.borrow().get((f & 0xffff) as usize).cloned() } else { None }; tools::queues(h, &self.eng, q.as_deref().unwrap_or(MAIN)); }
            TORRENT => if let Some(p) = dialogs::pick_open(h, "Torrents|*.torrent") { self.offer(Offer::Torrent(p)); },
            BATCH => if let Some(l) = tools::batch(h) { tools::links(h, &self.eng, "Batch download", l, Data::default(), true); }, GRAB => if let Some(l) = tools::grabber(h, &self.eng) { tools::links(h, &self.eng, "Files found by the site grabber", l, Data::default(), true); }, FIND => unsafe { SetFocus(self.search.get()); send(self.search.get(), EM_SETSEL, 0, -1); }, DROPBOX => { let on = self.drop.get().is_null(); self.drop_box(on); self.eng.configure(|c| c.drop_box = on); } HIDEBOX => { self.drop_box(false); self.eng.configure(|c| c.drop_box = false); }
            IMPORT => if let Some(p) = dialogs::pick_open(h, "Download lists|*.pdm;*.ef2;*.txt") { let t = std::fs::read(&p).map(|b| text_of(&b)).unwrap_or_default(); let n = self.import(&t); dialogs::say(h, "Import", &if n == 0 { "PDM found no new links in that file.".to_string() } else { format!("Added {n} {}. They wait in the list until you start them.", if n == 1 { "download" } else { "downloads" }) }); }, EXPORT => if let Some(p) = dialogs::pick_file(h, "Downloads.pdm") { let p = if p.contains('.') { p } else { p + ".pdm" }; if let Err(e) = std::fs::write(&p, grab::export(&self.eng.items(), p.to_lowercase().ends_with(".txt"))) { dialogs::say(h, "Export", &format!("PDM couldn't save the list: {e}")); } },
            LIMIT => { let now = v[0].get().limit / 1024; if let Some(t) = tools::prompt(h, "Speed limit", "Limit in KB/s for the selected downloads (0 for none)", &now.to_string()) { match t.parse::<i64>() { Ok(n) if (0..100_000_000).contains(&n) => for i in &v { i.set_limit(n * 1024); }, _ => dialogs::say(h, "Speed limit", "Enter a number, such as 500.") } } } TO..RUNQ => if let Some(q) = self.qs.borrow().get((id - TO) as usize).cloned() { for i in &v { if i.get().status != Status::Complete { self.eng.enqueue(i, &q); } } }, RUNQ..HALTQ => {} x if x >= LOOKS => if let Some(n) = LOOK_NAMES.get((x - LOOKS) as usize) { self.eng.configure(|c| c.look = n.to_string()); self.retheme(); }, x if x >= SORT => self.sort_by(x - SORT), x if x >= THEME => if let Some(n) = theme_names().get((x - THEME) as usize) { self.eng.configure(|c| c.theme = n.to_string()); self.retheme(); }, SIDE => { self.side_on.set(!self.side_on.get()); self.arrange(); } PANEL => { self.eng.configure(|c| c.files_panel = !c.files_panel); self.p_settle(); }
            OPEN => dialogs::open_file(h, &first.unwrap()), FOLDER => dialogs::open_folder(h, &first.unwrap()), PROPS => dialogs::properties(h, &self.eng, &v[0]), DEQUEUE => for i in &v { self.eng.dequeue(i); },
            COPY => { let t = v.iter().map(|i| i.get().url.clone()).collect::<Vec<_>>().join("\r\n"); *self.clip.borrow_mut() = t.clone(); dialogs::copy_text(&t); }
            AGAIN => { let d = first.unwrap(); if dialogs::ask(h, "Download again", &format!("{}\n\nStart this download over from the beginning?{}", d.file, if d.status == Status::Complete { " The file you already have is kept." } else { "" }), Some("Start over"), None).is_some() { self.eng.restart(&v[0]); if show { self.window(&v[0], true); } } }
            UPDATE => { update::window(&self.eng, None); } FILES => tools::files(h, &self.eng, &v[0]),
            SEQ | ENDS => { let v: Vec<Arc<Item>> = v.into_iter().filter(|i| { let d = i.get(); d.kind == "torrent" && d.status != Status::Complete }).collect(); let to = !v.iter().all(|i| { let d = i.get(); if id == SEQ { d.seq } else { d.ends } }); for i in &v { let (s, e) = { let d = i.get(); (d.seq, d.ends) }; self.eng.torrent_order(i, if id == SEQ { to } else { s }, if id == ENDS { to } else { e }); } }
            ABOUT => dialogs::say(h, "About PDM", concat!("PDM ", env!("CARGO_PKG_VERSION"), "\nFast downloads, videos and torrents for Windows.\nFree and open source, under the MIT licence.\n\nIncludes FFmpeg (ffmpeg.org) under LGPL 2.1 or later.")), _ => {}
        }
        if !self.quitting.get() { self.build_tree(); } self.pull();
    }
    /// Adds downloads from an exported list, skipping ones already here.
    pub fn import(&self, t: &str) -> usize { let have: std::collections::HashSet<String> = self.eng.items().iter().map(|i| i.get().url.clone()).collect(); grab::import(t).into_iter().filter(|d| !have.contains(&d.url)).filter(|d| self.eng.add(d.clone()).is_ok()).count() }
    fn retheme(&self) { let c = self.eng.cfg(); set_theme(&c.theme); self.restyle(c.look == LOOK_NAMES[1]); self.skin(); }
    fn delete(&self, v: Vec<Arc<Item>>) {
        if v.is_empty() { return; } let d: Vec<Data> = v.iter().map(|i| i.get().clone()).collect(); let files = d.iter().any(|d| d.status == Status::Complete && d.path().exists()); let partial = d.iter().any(|d| d.status != Status::Complete && d.done() > 0);
        let t = (if d.len() == 1 { format!("Remove \"{}\" from the list?", d[0].file) } else { format!("Remove {} downloads from the list?", d.len()) }) + if partial { "\nUnfinished downloads lose the part already received." } else { "" }; let c = if d.len() > 1 { "Also delete the downloaded files from disk" } else { "Also delete the downloaded file from disk" };
        let Some(tick) = dialogs::ask(self.hwnd.get(), "Delete", &t, Some("Delete"), files.then_some(c)) else { return }; for i in &v { if let Some(f) = self.find(i) { f.0.end(CANCEL); } self.eng.remove(i, tick); }
    }

    fn find(&self, i: &Arc<Item>) -> Option<(Rc<Form>, Rc<Cell<bool>>)> { let mut v = self.windows.borrow_mut(); v.retain(|x| !x.1.hwnd().is_null()); v.iter().find(|x| Arc::ptr_eq(&x.0, i)).map(|x| (x.1.clone(), x.2.clone())) }
    pub fn window(&self, i: &Arc<Item>, activate: bool) -> Rc<Form> {
        if let Some((f, _)) = self.find(i) { self.unhide(&f); return f; }
        let (f, x) = dialogs::progress(&self.eng, i, activate); self.windows.borrow_mut().push((i.clone(), f.clone(), x)); f
    }
    /// Queues something from the browser or a second launch, so one that arrives while a window is open isn't lost.
    pub fn offer(self: &Rc<Self>, d: Offer) { self.offers.borrow_mut().push_back(d); self.next(); }
    fn next(self: &Rc<Self>) { if self.asking.get() || self.quitting.get() { return; } let d = self.offers.borrow_mut().pop_front(); if d.is_some() { self.ask(d); } }
    fn ask(self: &Rc<Self>, o: Option<Offer>) {
        if self.asking.get() { if let Some(d) = o { self.offers.borrow_mut().push_back(d); } return; } self.asking.set(true); let h = self.hwnd.get(); let shown = unsafe { IsWindowVisible(h) } != 0; let own = |d: &Data| if shown && !d.captured { h } else { null_mut() };
        let picked = match o { Some(Offer::Links(l, d)) => { tools::links(null_mut(), &self.eng, "Download all links", l, d, false); None } Some(Offer::Video(d)) => tools::video(own(&d), &self.eng, d), Some(Offer::Torrent(t)) => tools::torrent(if shown { h } else { null_mut() }, &self.eng, &t),
            o => { let d = match o { Some(Offer::File(d)) => Some(d), _ => dialogs::add_url(if shown { h } else { null_mut() }, urls(&dialogs::clipboard_text()).first().map_or("", |u| u)) }; d.and_then(|d| if bt::is_magnet(&d.url) { tools::torrent(own(&d), &self.eng, &d.url) } else if media::kind_of(&d.url, "").is_empty() { dialogs::file_info(own(&d), &self.eng, d) } else { tools::video(own(&d), &self.eng, d) }) } };
        if let Some((mut d, later)) = picked { if d.captured { d.size = -1; } match self.eng.add(d) { Err(e) => dialogs::say(if shown { h } else { null_mut() }, "PDM", &e), Ok(i) => if let Some(q) = later { self.eng.enqueue(&i, &q); } else { self.eng.start(&i); if self.eng.cfg().show_progress { self.window(&i, true); } } } }
        self.asking.set(false); self.pull(); if !self.offers.borrow().is_empty() { unsafe { PostMessageW(h, NEXT, 0, 0); } }
    }
    fn ended(self: &Rc<Self>, i: Arc<Item>) {
        if self.quitting.get() { return; } let c = self.eng.cfg(); let st = i.get().status; if c.sounds && matches!(st, Status::Complete | Status::Error) { scan::sound(st == Status::Complete); }
        if st == Status::Complete && c.scan_on { let d = i.get().path(); i.get().note = "Scanning for viruses...".into(); let (h, i, c) = (self.hwnd.get() as usize, i.clone(), c.clone()); let _ = std::thread::Builder::new().stack_size(512 << 10).spawn(move || { let v = scan::scan(&c, &d); let b = Box::into_raw(Box::new((i, v))); unsafe { if PostMessageW(h as HWND, SCANNED, 0, b as isize) == 0 { drop(Box::from_raw(b)); } } }); }
        self.pull(); if i.get().status != Status::Complete { if let Some((f, _)) = self.find(&i) { send(f.hwnd(), PULL, 0, 0); if i.get().ask.is_none() && i.get().status == Status::Error && unsafe { IsWindowVisible(f.hwnd()) } == 0 { unsafe { ShowWindow(f.hwnd(), SW_SHOWNOACTIVATE); } self.pull(); } } if i.get().ask.is_some() { self.locked.borrow_mut().push_back(i); self.next_login(); } return; } let mut exit = false; if let Some((f, x)) = self.find(&i) { exit = x.get(); f.end(CANCEL); self.hid_icon(false); } if exit { return self.quit(); }
        { let p = i.get().path(); if p.extension().is_some_and(|e| e.eq_ignore_ascii_case("torrent")) && p.is_file() { return self.offer(Offer::Torrent(p.display().to_string())); } }
        if self.eng.cfg().show_complete && !self.eng.any_queue_running() && self.eng.items().iter().any(|x| Arc::ptr_eq(x, &i)) { dialogs::complete(&self.eng, &i); }
    }
    /// Asks for the login of the next download that needs one. One window at a time, and one answer does for all of a server's downloads.
    fn next_login(self: &Rc<Self>) {
        if self.signing.borrow().is_some() || self.quitting.get() { return; }
        loop {
            let Some(i) = self.locked.borrow_mut().pop_front() else { return }; let d = i.get().clone(); let Some((at, refused)) = d.ask.clone() else { continue }; if !self.eng.items().iter().any(|x| Arc::ptr_eq(x, &i)) { continue; }
            if let Some(x) = self.eng.known_login(&at, (&d.user, &d.password)) { self.sign(&i, &at, x); continue; } if d.queued() && self.eng.queue_running(&d.queue) && self.declined.borrow().contains(&at) { continue; }
            let over = self.find(&i).map(|f| f.0.hwnd()).filter(|&h| unsafe { IsWindowVisible(h) != 0 && IsIconic(h) == 0 }).unwrap_or(null_mut()); let (f, out) = dialogs::login(over, &self.eng, &d, &at, refused, Some((self.hwnd.get(), SIGNED))); *self.signing.borrow_mut() = Some((i, at, out));
            let mut pid = 0; unsafe { GetWindowThreadProcessId(GetForegroundWindow(), &mut pid); } return show_at(&f, over, pid == std::process::id());   // don't take the keyboard from another program
        }
    }
    /// The login window closed.
    fn signed(self: &Rc<Self>) {
        let Some((i, at, out)) = self.signing.borrow_mut().take() else { return }; let same = { let mut q = self.locked.borrow_mut(); let (a, b): (Vec<_>, Vec<_>) = q.drain(..).partition(|x| x.get().ask.as_ref().is_some_and(|k| k.0 == at)); q.extend(b); a };
        match out.take() { Some((x, keep)) => { self.declined.borrow_mut().retain(|d| *d != at); self.eng.give_login(&at, x.clone(), keep); for i in std::iter::once(i).chain(same) { if self.eng.items().iter().any(|x| Arc::ptr_eq(x, &i)) { self.sign(&i, &at, x.clone()); } } } None => self.declined.borrow_mut().push(at) } self.pull(); self.next_login();
    }
    fn sign(&self, i: &Arc<Item>, at: &str, x: (String, String)) { let q = { let mut d = i.get(); if d.ask.is_none() { return; } d.sign(at, x); d.queue.clone() }; if !q.is_empty() && self.eng.queue_running(&q) { self.eng.enqueue(i, &q); } else { self.eng.start(i); } }
    fn scanned(self: &Rc<Self>, i: Arc<Item>, v: scan::Verdict) {
        i.get().note = v.note(); self.eng.save(); self.pull(); for f in forms() { if window_text(f.hwnd()) == "Download complete" && f.text(13) == i.get().path().display().to_string() { f.set(15, &v.note()); f.ink(15, match v { scan::Verdict::Clean => Ink::Good, scan::Verdict::Failed(_) => Ink::Sub, _ => Ink::Bad }); } }
        if matches!(v, scan::Verdict::Threat | scan::Verdict::Removed) { let n = i.get().file.clone(); dialogs::say(if unsafe { IsWindowVisible(self.hwnd.get()) } != 0 { self.hwnd.get() } else { null_mut() }, "Virus scan", &if v == scan::Verdict::Removed { format!("A threat was found in \"{n}\", and the file was removed.") } else { format!("A threat was found in \"{n}\". Don't open it.") }); }
    }
    /// The user dragged a finished file to another folder: the list follows it.
    fn moved(&self, (i, was, now): drag::Move) {
        { let mut d = i.get(); let (Some(to), Some(n)) = (now.parent(), now.file_name()) else { return }; if d.status != Status::Complete || d.path() != was { return; } d.folder = to.into(); d.file = n.to_string_lossy().into(); } self.eng.save(); self.pull();
        let (was, now) = (was.display().to_string(), now.display().to_string()); for f in forms() { if window_text(f.hwnd()) == "Download complete" && f.text(13) == was { f.set(13, &now); } }
    }
    fn queue_done(self: &Rc<Self>, q: String, a: After) { if a == After::Nothing || self.quitting.get() || !tools::countdown(a, &q) || self.quitting.get() { return; } self.eng.save(); if a == After::Exit { return self.quit(); } if std::env::var_os("PDM_OFFSCREEN").is_some() { *self.clip.borrow_mut() = format!("{a:?}"); return; } scan::power(a); }

    /// Shows or hides the small floating icon that links can be dropped on.
    pub fn drop_box(&self, on: bool) {
        unsafe {
            if !on { let d = self.drop.replace(null_mut()); if !d.is_null() { RevokeDragDrop(d); DestroyWindow(d); } return; } if !self.drop.get().is_null() { return; }
            let mut k: WNDCLASSW = zeroed(); let n = w("PDMDrop"); k.lpfnWndProc = Some(drop_proc); k.hInstance = module(); k.lpszClassName = n.as_ptr(); k.hCursor = LoadCursorW(null_mut(), IDC_SIZEALL); RegisterClassW(&k); let z = s(52); let at: Vec<i32> = self.eng.cfg().drop_at.split(',').filter_map(|x| x.parse().ok()).collect(); let (mut x, mut y) = (GetSystemMetrics(SM_CXSCREEN) - z - s(40), s(140));
            if at.len() == 2 && !MonitorFromPoint(POINT { x: at[0] + z / 2, y: at[1] + z / 2 }, MONITOR_DEFAULTTONULL).is_null() { (x, y) = (at[0], at[1]); } if std::env::var_os("PDM_OFFSCREEN").is_some() { x = -6000; }
            let d = CreateWindowExW(WS_EX_TOPMOST | WS_EX_TOOLWINDOW | WS_EX_NOACTIVATE | WS_EX_LAYERED, n.as_ptr(), w("PDM drop target").as_ptr(), WS_POPUP, x, y, z, z, null_mut(), null_mut(), module(), null()); SetLayeredWindowAttributes(d, 0, 225, LWA_ALPHA); SetWindowRgn(d, CreateRoundRectRgn(0, 0, z + 1, z + 1, s(12), s(12)), 0); register_drop(d); ShowWindow(d, SW_SHOWNOACTIVATE); self.drop.set(d);
        }
    }
    pub fn drop_window(&self) -> HWND { self.drop.get() }
    pub fn reveal(&self) { unsafe { let h = self.hwnd.get(); ShowWindow(h, if IsIconic(h) != 0 { SW_RESTORE } else { SW_SHOW }); SetForegroundWindow(h); } self.pull(); if let Some(n) = self.news.take() { update::window(&self.eng, Some(n)); } }
    fn tell(&self, n: update::News) { if unsafe { IsWindowVisible(self.hwnd.get()) != 0 && IsIconic(self.hwnd.get()) == 0 } { update::window(&self.eng, Some(n)); } else { self.balloon("A new version of PDM is ready", &format!("Open PDM to update to {}.", n.version)); *self.news.borrow_mut() = Some(n); } }

    fn restore(&self, c: &Settings) {
        unsafe {
            let h = self.hwnd.get(); let n: Vec<i32> = c.window.split(',').filter_map(|x| x.parse().ok()).collect(); let mut placed = false;
            if n.len() == 6 { let r = rect(n[0], n[1], n[0] + n[2], n[1] + n[3]); self.side.set(n[5].clamp(s(80), s(500))); let grip = rect(r.left + 50, r.top + 5, r.left + 150, r.top + 25); if n[2] > 100 && n[3] > 100 && !MonitorFromRect(&grip, MONITOR_DEFAULTTONULL).is_null() { let mut p: WINDOWPLACEMENT = zeroed(); p.length = size_of::<WINDOWPLACEMENT>() as u32; p.showCmd = SW_HIDE as u32; p.flags = if n[4] == 1 { WPF_RESTORETOMAXIMIZED } else { 0 }; SetWindowPos(h, null_mut(), n[0], n[1], n[2], n[3], SWP_NOZORDER | SWP_NOACTIVATE); if n[4] == 1 { START_MAX.set(true); } placed = true; let _ = p; } }
            if !placed { center(h, null_mut()); } let v: Vec<i32> = c.columns.split(',').filter_map(|x| x.parse().ok()).collect(); if v.len() == 8 { for (i, x) in v.iter().enumerate() { if (0..3000).contains(x) { send(self.m.table.get(), LVM_SETCOLUMNWIDTH, i, (*x).max(s(20)) as isize); } } }
        }
    }
    fn remember(&self) {
        unsafe { let h = self.hwnd.get(); let mut p: WINDOWPLACEMENT = zeroed(); p.length = size_of::<WINDOWPLACEMENT>() as u32; GetWindowPlacement(h, &mut p); let mut r: RECT = p.rcNormalPosition; if IsZoomed(h) == 0 && IsIconic(h) == 0 { GetWindowRect(h, &mut r); }
            let win = format!("{},{},{},{},{},{}", r.left, r.top, r.right - r.left, r.bottom - r.top, (IsZoomed(h) != 0) as i32, self.side.get()); let cols = (0..8).map(|i| send(self.m.table.get(), LVM_GETCOLUMNWIDTH, i, 0).to_string()).collect::<Vec<_>>().join(","); self.eng.configure(|c| { c.window = win; c.columns = cols; }); }
    }
    pub fn first_show(&self) { unsafe { ShowWindow(self.hwnd.get(), if START_MAX.get() { SW_SHOWMAXIMIZED } else { SW_SHOWNORMAL }); } self.pull(); }
    pub fn first_min(&self) { unsafe { let h = self.hwnd.get(); if START_MAX.get() { let mut p: WINDOWPLACEMENT = zeroed(); p.length = size_of::<WINDOWPLACEMENT>() as u32; GetWindowPlacement(h, &mut p); p.flags = WPF_RESTORETOMAXIMIZED; p.showCmd = SW_SHOWMINNOACTIVE as u32; SetWindowPlacement(h, &p); } else { ShowWindow(h, SW_SHOWMINNOACTIVE); } } self.pull(); }
    pub fn quit(&self) {
        if self.quitting.get() { return; } let n = self.eng.items().iter().filter(|i| { let d = i.get(); d.status == Status::Downloading && !d.resumable }).count(); let h = self.hwnd.get();
        if n > 0 && dialogs::ask(if unsafe { IsWindowVisible(h) } != 0 { h } else { null_mut() }, "Exit PDM", &format!("{n} {} can't be resumed and will start over next time. Exit anyway?", if n == 1 { "download" } else { "downloads" }), Some("Exit"), None).is_none() { return; }
        self.quitting.set(true); self.p_flush(); self.drop_box(false); self.remember(); for f in forms() { f.end(CANCEL); } unsafe { DestroyWindow(h); }
    }
    fn close(&self) { if self.eng.cfg().close_to_tray { self.remember(); unsafe { ShowWindow(self.hwnd.get(), SW_HIDE); } self.pull(); if !self.eng.cfg().tray_told { self.eng.configure(|c| c.tray_told = true); self.balloon("PDM is still running", "Use the tray icon to open it again or exit."); } } else { self.quit(); } }

    unsafe fn icon_data(&self) -> NOTIFYICONDATAW { let mut n: NOTIFYICONDATAW = zeroed(); n.cbSize = size_of::<NOTIFYICONDATAW>() as u32; n.hWnd = self.hwnd.get(); n.uID = 1; n }
    fn tray(&self, what: u32) { unsafe { let mut n = self.icon_data(); n.uFlags = NIF_ICON | NIF_MESSAGE | NIF_TIP; n.uCallbackMessage = TRAY; n.hIcon = app_icon(false); let t = self.tip.borrow(); let t = w(if t.is_empty() { "PDM" } else { &t }); let k = t.len().min(127); n.szTip[..k].copy_from_slice(&t[..k]); Shell_NotifyIconW(what, &n); } }
    /// The download windows that were hidden with the arrow in their title bar.
    pub fn hidden(&self) -> Vec<Rc<Form>> { self.windows.borrow().iter().map(|x| x.1.clone()).filter(|f| !f.hwnd().is_null() && unsafe { IsWindowVisible(f.hwnd()) } == 0).collect() }
    /// What the arrow icon in the tray says. It is there as long as a download window is hidden.
    pub fn hidden_tip(&self) -> String { self.hid.borrow().clone() }
    fn hid_icon(&self, again: bool) {
        let v = self.hidden(); let t = match v.len() { 0 => String::new(), 1 => window_text(v[0].hwnd()).chars().take(100).collect(), n => format!("{n} download windows are hidden here") }; let was = self.hid.replace(t.clone()); if was == t && !again { return; }
        unsafe { let mut n = self.icon_data(); n.uID = HID; if t.is_empty() { Shell_NotifyIconW(NIM_DELETE, &n); return; } let new = was.is_empty() || again; n.uFlags = NIF_ICON | NIF_MESSAGE | NIF_TIP; n.uCallbackMessage = TRAY; n.hIcon = arrow_icon(); let x = w(&t); let k = x.len().min(127); n.szTip[..k].copy_from_slice(&x[..k]); Shell_NotifyIconW(if new { NIM_ADD } else { NIM_MODIFY }, &n); }
        if !self.eng.cfg().hide_told { self.eng.configure(|c| c.hide_told = true); self.balloon_at(HID, "The download goes on here", "Click the green arrow icon to bring its window back."); }
    }
    fn unhide(&self, f: &Form) { let h = f.hwnd(); if h.is_null() { return; } unsafe { if IsIconic(h) != 0 { ShowWindow(h, SW_RESTORE); } else if IsWindowVisible(h) == 0 { ShowWindow(h, SW_SHOW); } SetForegroundWindow(h); } self.pull(); }
    /// A click on the arrow icon: brings back the only hidden window, or asks which.
    fn bring_back(&self, ask: bool) {
        let v = self.hidden(); if v.len() == 1 && !ask { return self.unhide(&v[0]); } if v.is_empty() { return; } const ALL: usize = 5000;
        let k = unsafe { let m = CreatePopupMenu(); if v.len() > 1 { AppendMenuW(m, MF_STRING, ALL, w("Show all").as_ptr()); AppendMenuW(m, MF_SEPARATOR, 0, null()); } for (i, f) in v.iter().enumerate().take(ALL - 1) { AppendMenuW(m, MF_STRING, i + 1, w(&window_text(f.hwnd()).replace('&', "&&")).as_ptr()); } let h = self.hwnd.get(); let mut p = zeroed(); GetCursorPos(&mut p); SetForegroundWindow(h); let k = TrackPopupMenu(m, TPM_RETURNCMD | TPM_NONOTIFY | TPM_RIGHTBUTTON, p.x, p.y, 0, h, null()); PostMessageW(h, WM_NULL, 0, 0); DestroyMenu(m); k as usize };
        if k == ALL { for f in &v { self.unhide(f); } } else if let Some(f) = k.checked_sub(1).and_then(|k| v.get(k)) { self.unhide(f); }
    }
    fn balloon(&self, title: &str, t: &str) { self.balloon_at(1, title, t); }
    fn balloon_at(&self, id: u32, title: &str, t: &str) { unsafe { let mut n = self.icon_data(); n.uID = id; n.uFlags = NIF_INFO; let (a, b) = (w(title), w(t)); n.szInfoTitle[..a.len()].copy_from_slice(&a); n.szInfo[..b.len()].copy_from_slice(&b); Shell_NotifyIconW(NIM_MODIFY, &n); } }
    fn popup(&self, m: HMENU, p: POINT) { unsafe { let h = self.hwnd.get(); self.prepare(m); SetForegroundWindow(h); TrackPopupMenu(m, TPM_RIGHTBUTTON, p.x, p.y, 0, h, null()); PostMessageW(h, WM_NULL, 0, 0); } }

    unsafe fn tool_draw(&self, l: LPARAM) -> LRESULT {
        let d = &(*(l as *const NMTBCUSTOMDRAW)).nmcd; let p = pal(); let r = client(d.hdr.hwndFrom);
        match d.dwDrawStage {
            CDDS_PREPAINT => { fill(d.hdc, r, p.panel); fill(d.hdc, rect(0, r.bottom - 1, r.right, r.bottom), p.line); (CDRF_NOTIFYITEMDRAW | CDRF_NOTIFYPOSTPAINT) as isize }
            CDDS_ITEMPREPAINT => { let r = d.rc; let id = d.dwItemSpec as i32; let (off, down, hot) = (d.uItemState & CDIS_DISABLED != 0, d.uItemState & CDIS_SELECTED != 0, d.uItemState & CDIS_HOT != 0); if let Some((_, t, i)) = BAR.iter().find(|b| b.0 == id) { if !off && (down || hot) { fill(d.hdc, r, if down { p.sel } else { p.hover }); } let z = s(28); icon_at(d.hdc, i, (r.left + r.right - z) / 2, r.top + s(5), z, !off); text(d.hdc, t, rect(r.left, r.top + s(35), r.right, r.bottom - s(2)), if off { blend(p.text, p.panel, 0.6) } else { p.text }, Face::Normal, DT_SINGLELINE | DT_CENTER | DT_VCENTER); } CDRF_SKIPDEFAULT as isize }
            CDDS_POSTPAINT => { for (i, b) in BAR.iter().enumerate() { if b.0 == 0 { let mut q: RECT = zeroed(); send(d.hdr.hwndFrom, TB_GETITEMRECT, i, &mut q as *mut _ as isize); fill(d.hdc, q, p.panel); let x = (q.left + q.right) / 2; fill(d.hdc, rect(x, q.top + s(3), x + 1, q.bottom - s(3)), p.line); } } fill(d.hdc, rect(0, r.bottom - 1, r.right, r.bottom), p.line); 0 }
            _ => 0,
        }
    }
}
thread_local! { static START_MAX: Cell<bool> = const { Cell::new(false) }; }

// Windows asks for menu bars to be drawn through these undocumented messages; without them the bar stays white in dark mode.
#[repr(C)] struct UahMenu { menu: HMENU, dc: HDC, flags: u32 }
#[repr(C)] struct UahDrawItem { d: DRAWITEMSTRUCT, m: UahMenu, pos: i32 }
unsafe fn menu_line(h: HWND) { let mut i: MENUBARINFO = zeroed(); i.cbSize = size_of::<MENUBARINFO>() as u32; if GetMenuBarInfo(h, OBJID_MENU, 0, &mut i) == 0 { return; } let mut o = zeroed(); GetWindowRect(h, &mut o); let c = place_client(h); let dc = GetWindowDC(h); fill(dc, rect(c.left - o.left, c.top - o.top - 1, c.right - o.left, c.top - o.top), pal().panel); ReleaseDC(h, dc); }
unsafe fn place_client(h: HWND) -> RECT { let mut r = client(h); MapWindowPoints(h, null_mut(), &mut r as *mut _ as *mut POINT, 2); r }

unsafe extern "system" fn drop_proc(h: HWND, m: u32, wp: WPARAM, l: LPARAM) -> LRESULT {
    match m {
        WM_PAINT => { let mut ps = zeroed(); let dc = BeginPaint(h, &mut ps); let r = client(h); fill(dc, r, pal().panel); let z = s(36); let i = LoadImageW(module(), 1 as *const u16, IMAGE_ICON, z, z, LR_SHARED) as HICON; DrawIconEx(dc, (r.right - z) / 2, (r.bottom - z) / 2, i, z, z, 0, null_mut(), DI_NORMAL); EndPaint(h, &ps); return 0; }
        WM_NCHITTEST => return HTCAPTION as isize, WM_NCLBUTTONDBLCLK => { if let Some(a) = app() { a.reveal(); } return 0; }
        WM_NCRBUTTONUP => { if let Some(a) = app() { let m = menu(&[(ADD, "Add URL"), (SHOW, "Open PDM"), (0, ""), (HIDEBOX, "Hide drop target")]); let mut p = zeroed(); GetCursorPos(&mut p); a.popup(m, p); DestroyMenu(m); } return 0; }
        WM_EXITSIZEMOVE => { let mut r: RECT = zeroed(); GetWindowRect(h, &mut r); if let Some(a) = app() { a.eng.configure(|c| c.drop_at = format!("{},{}", r.left, r.top)); } return 0; } _ => {}
    }
    DefWindowProcW(h, m, wp, l)
}
/// Text files may be UTF-8 or UTF-16.
fn text_of(b: &[u8]) -> String { if b.starts_with(&[0xff, 0xfe]) { String::from_utf16_lossy(&b[2..].chunks_exact(2).map(|c| u16::from_le_bytes([c[0], c[1]])).collect::<Vec<_>>()) } else { String::from_utf8_lossy(b).into_owned() } }

unsafe extern "system" fn main_proc(h: HWND, m: u32, wp: WPARAM, l: LPARAM) -> LRESULT {
    let Some(a) = app().filter(|a| a.hwnd.get() == h) else { return DefWindowProcW(h, m, wp, l) }; let over = |x: i32, y: i32| !a.m.on.get() && a.side_on.get() && y > s(62) && y < client(h).bottom - s(24) && (x - place(a.tree.get(), h).right - 1).abs() <= s(3);
    if a.m.on.get() { if let Some(r) = a.m_mouse(m, wp, l) { return r; } }
    if task_new(h, m) { a.pull(); return 0; }
    match m {
        WM_ERASEBKGND => return 1,
        WM_PAINT => { let mut ps = zeroed(); let dc = BeginPaint(h, &mut ps); buffered(dc, if a.m.on.get() { ps.rcPaint } else { client(h) }, |d| a.paint(d)); EndPaint(h, &ps); return 0; }
        WM_SYSCOMMAND if a.m.on.get() && wp & 0xfff0 == SC_KEYMENU as usize && l != 32 => { a.open_menu(); return 0; }   // Alt or F10, as there is no menu bar
        WM_SIZE => { if wp != SIZE_MINIMIZED as usize { a.arrange(); a.pull(); } return 0; }
        WM_GETMINMAXINFO => { (*(l as *mut MINMAXINFO)).ptMinTrackSize = POINT { x: s(640), y: s(360) }; return 0; }
        WM_TIMER => { if wp == 2 { a.m_frame(); } else if wp == panel::SETTLE { a.p_settle(); } else { a.pull(); } return 0; }
        WM_COMMAND => { let id = (wp & 0xffff) as i32; if id == SEARCH { let code = (wp >> 16) as u32; if code == EN_CHANGE { a.pull(); } else if matches!(code, EN_SETFOCUS | EN_KILLFOCUS) { InvalidateRect(h, null(), 0); } return 0; } a.command(id); return 0; }
        WM_CTLCOLOREDIT => { let p = pal(); let c = if a.m.on.get() { modern::skin(&p).card } else { p.field }; SetTextColor(wp as HDC, p.text); SetBkColor(wp as HDC, c); SetDCBrushColor(wp as HDC, c); return GetStockObject(DC_BRUSH) as isize; }
        WM_INITMENUPOPUP => { a.prepare(wp as HMENU); return 0; }
        WM_CONTEXTMENU => { if wp as HWND == a.list.get() && !a.selected().is_empty() { let mut p = POINT { x: (l & 0xffff) as i16 as i32, y: (l >> 16 & 0xffff) as i16 as i32 }; if l == -1 { let r = place_client(a.list.get()); p = POINT { x: r.left + s(40), y: r.top + s(50) }; } a.popup(a.ctx.get(), p); } return 0; }
        WM_SETFOCUS => { SetFocus(a.list.get()); return 0; }
        WM_SETCURSOR if wp as HWND == h && (l & 0xffff) as u32 == HTCLIENT => { let mut p = zeroed(); GetCursorPos(&mut p); ScreenToClient(h, &mut p); if over(p.x, p.y) { SetCursor(LoadCursorW(null_mut(), IDC_SIZEWE)); return 1; } }
        WM_LBUTTONDOWN if over((l & 0xffff) as i16 as i32, (l >> 16) as i16 as i32) => { a.drag.set(true); SetCapture(h); return 0; }
        WM_MOUSEMOVE if a.drag.get() => { a.side.set(((l & 0xffff) as i16 as i32).clamp(s(80), (client(h).right - s(120)).max(s(80)))); a.arrange(); return 0; }
        WM_LBUTTONUP if a.drag.replace(false) => { ReleaseCapture(); return 0; } WM_CAPTURECHANGED => { a.drag.set(false); return 0; }
        WM_NOTIFY => {
            let n = &*(l as *const NMHDR);
            if n.hwndFrom == a.tools.get() && n.code == NM_CUSTOMDRAW { return a.tool_draw(l); } if n.hwndFrom == a.tree.get() && n.code == NM_CUSTOMDRAW {   // the selection in the theme's colour instead of Windows' grey
                let d = &mut *(l as *mut NMTVCUSTOMDRAW); if d.nmcd.dwDrawStage == CDDS_PREPAINT { return CDRF_NOTIFYITEMDRAW as isize; } let p = pal(); let st = d.nmcd.uItemState; if d.nmcd.dwDrawStage == CDDS_ITEMPREPAINT { let c = if st & CDIS_SELECTED != 0 { p.sel } else if st & CDIS_HOT != 0 { p.hover } else { p.field }; fill(d.nmcd.hdc, d.nmcd.rc, c); d.clrTextBk = c; d.clrText = p.text; d.nmcd.uItemState &= !(CDIS_SELECTED | CDIS_HOT | CDIS_FOCUS); } return 0;
            }
            if n.hwndFrom == a.tree.get() && n.code == TVN_SELCHANGEDW && !a.list.get().is_null() && !a.building.get() { a.select(|_| false); a.pull(); return 0; }
            if a.m.on.get() && n.hwndFrom == a.list.get() && n.code == NM_CUSTOMDRAW { return a.m_custom(l); }
            if n.hwndFrom == a.list.get() {
                if let Some(r) = list_notify(l, &*a) { return r; }
                match n.code {
                    LVN_ITEMCHANGED | LVN_ODSTATECHANGED => { a.enable(); a.p_look(true); } NM_DBLCLK | NM_RETURN => if let Some(i) = a.selected().first() { let d = i.get().clone(); if n.code == NM_DBLCLK && d.status == Status::Complete { dialogs::open_file(h, &d); } else { a.window(i, true); } },
                    LVN_COLUMNCLICK => { let c = (*(l as *const NMLISTVIEW)).iSubItem; let (o, d) = a.sort.get(); let down = o == c && !d; a.sort.set((c, down)); let hd = send(a.list.get(), LVM_GETHEADER, 0, 0) as HWND; for i in 0..8 { let mut x: HDITEMW = zeroed(); x.mask = HDI_FORMAT; send(hd, HDM_GETITEMW, i, &mut x as *mut _ as isize); x.fmt = x.fmt & !(HDF_SORTUP | HDF_SORTDOWN) | if i as i32 == c { if down { HDF_SORTDOWN } else { HDF_SORTUP } } else { 0 }; send(hd, HDM_SETITEMW, i, &x as *const _ as isize); } a.pull(); }
                    LVN_BEGINDRAG => dialogs::drag_out(h, &a.selected()),
                    LVN_KEYDOWN => { let k = (*(l as *const NMLVKEYDOWN)).wVKey; if k == VK_DELETE { a.command(DELETE); } else if k == b'A' as u16 && GetKeyState(VK_CONTROL as i32) < 0 { a.select(|_| true); } } _ => {}
                } return 0;
            }
        }
        0x91 => { let u = &*(l as *const UahMenu); let mut i: MENUBARINFO = zeroed(); i.cbSize = size_of::<MENUBARINFO>() as u32; GetMenuBarInfo(h, OBJID_MENU, 0, &mut i); let mut o = zeroed(); GetWindowRect(h, &mut o); fill(u.dc, rect(i.rcBar.left - o.left, i.rcBar.top - o.top, i.rcBar.right - o.left, i.rcBar.bottom - o.top + 1), pal().panel); return 1; }
        0x92 => { let u = &*(l as *const UahDrawItem); let mut b = [0u16; 64]; let mut i: MENUITEMINFOW = zeroed(); i.cbSize = size_of::<MENUITEMINFOW>() as u32; i.fMask = MIIM_STRING; i.dwTypeData = b.as_mut_ptr(); i.cch = 63; GetMenuItemInfoW(u.m.menu, u.pos as u32, 1, &mut i); let p = pal(); let st = u.d.itemState; fill(u.m.dc, u.d.rcItem, if st & (ODS_HOTLIGHT | ODS_SELECTED) != 0 { p.hover } else { p.panel }); text(u.m.dc, &from_w(&b), u.d.rcItem, if st & ODS_INACTIVE != 0 { p.sub } else { p.text }, Face::Normal, DT_SINGLELINE | DT_CENTER | DT_VCENTER | if st & ODS_NOACCEL != 0 { DT_HIDEPREFIX } else { 0 }); return 1; }
        WM_NCPAINT | WM_NCACTIVATE => { let r = DefWindowProcW(h, m, wp, l); menu_line(h); return r; }
        WM_SETTINGCHANGE => { if l != 0 && a.eng.cfg().theme == "System" { let p = l as *const u16; let k = (0..64).take_while(|&i| *p.add(i) != 0).count(); if from_w(std::slice::from_raw_parts(p, k)) == "ImmersiveColorSet" { a.retheme(); } } return 0; }
        WM_CLIPBOARDUPDATE => { if a.eng.cfg().watch_clipboard { let t = dialogs::clipboard_text().trim().to_string(); if t.len() < 4000 && !t.contains(char::is_whitespace) && *a.clip.borrow() != t { if let Some(u) = http::Url::parse(&t) { if a.eng.cfg().category_of(u.path.split('?').next().unwrap_or("")) != GENERAL { *a.clip.borrow_mut() = t.clone(); a.offer(Offer::File(Data { url: t, ..Default::default() })); } } } } return 0; }
        WM_CLOSE => { a.close(); return 0; }
        WM_QUERYENDSESSION => { a.eng.save(); return 1; }
        WM_ENDSESSION => { if wp != 0 { a.remember(); a.eng.close(); } return 0; }
        WM_DESTROY => { a.tray(NIM_DELETE); { let mut n = a.icon_data(); n.uID = HID; Shell_NotifyIconW(NIM_DELETE, &n); } RevokeDragDrop(h); RemoveClipboardFormatListener(h); PostQuitMessage(0); return 0; }
        ENDED => { a.ended(*Box::from_raw(l as *mut Arc<Item>)); return 0; }
        OFFER => { a.offer(*Box::from_raw(l as *mut Offer)); return 0; }
        DONE => { let (q, x) = *Box::from_raw(l as *mut (String, After)); a.queue_done(q, x); return 0; } SCANNED => { let (i, v) = *Box::from_raw(l as *mut (Arc<Item>, scan::Verdict)); a.scanned(i, v); return 0; }
        MOVED => { a.moved(*Box::from_raw(l as *mut drag::Move)); return 0; }
        SIGNED => { a.signed(); return 0; }
        NEWS => { a.tell(*Box::from_raw(l as *mut update::News)); return 0; }
        REVEAL => { a.reveal(); return 0; } NEXT => { a.next(); return 0; } PULL => { a.pull(); return 0; }
        DROPPED => { let t = *Box::from_raw(l as *mut String); let u = urls(&t); if let Some(p) = t.strip_prefix('\u{1}') { for p in p.lines().filter(|p| p.to_ascii_lowercase().ends_with(".torrent")).take(50) { a.offer(Offer::Torrent(p.into())); } } else if u.iter().any(|u| bt::is_magnet(u)) { for u in u { a.offer(if bt::is_magnet(&u) { Offer::Torrent(u) } else { Offer::File(Data { url: u, ..Default::default() }) }); } } else if u.len() > 1 { a.offer(Offer::Links(u.iter().map(|u| grab::Link::new(u, "", "")).collect(), Data::default())); } else if let Some(u) = u.into_iter().next() { a.offer(Offer::File(Data { url: u, ..Default::default() })); } return 0; }
        TRAY if wp == HID as usize => { match l as u32 & 0xffff { WM_LBUTTONUP | NIN_BALLOONUSERCLICK => a.bring_back(false), WM_RBUTTONUP => a.bring_back(true), _ => {} } return 0; }
        TRAY => { match l as u32 & 0xffff { WM_LBUTTONDBLCLK => a.reveal(), WM_RBUTTONUP => { let mut p = zeroed(); GetCursorPos(&mut p); a.popup(a.traymenu.get(), p); } _ => {} } return 0; }
        _ => if m == a.taskbar.get() && m != 0 { a.tray(NIM_ADD); a.hid_icon(true); return 0; }
    }
    DefWindowProcW(h, m, wp, l)
}

// ---- dropping links onto the window -----------------------------------------------------------
type Hr = i32;
#[repr(C)] struct DropTable { query: unsafe extern "system" fn(*mut c_void, *const GUID, *mut *mut c_void) -> Hr, add: unsafe extern "system" fn(*mut c_void) -> u32, release: unsafe extern "system" fn(*mut c_void) -> u32, enter: unsafe extern "system" fn(*mut c_void, *mut c_void, u32, POINTL, *mut u32) -> Hr, over: unsafe extern "system" fn(*mut c_void, u32, POINTL, *mut u32) -> Hr, leave: unsafe extern "system" fn(*mut c_void) -> Hr, drop: unsafe extern "system" fn(*mut c_void, *mut c_void, u32, POINTL, *mut u32) -> Hr }
#[repr(C)] struct DropTarget { table: *const DropTable }
unsafe impl Sync for DropTarget {}
static DROP_TABLE: DropTable = DropTable { query: drop_query, add: drop_ref, release: drop_ref, enter: drop_enter, over: drop_over, leave: drop_leave, drop: drop_drop }; static DROP: DropTarget = DropTarget { table: &DROP_TABLE };   // one object for the life of the program
unsafe extern "system" fn drop_query(me: *mut c_void, i: *const GUID, out: *mut *mut c_void) -> Hr { let g = &*i; let std = g.data2 == 0 && g.data3 == 0 && g.data4 == [0xC0, 0, 0, 0, 0, 0, 0, 0x46]; if std && (g.data1 == 0 || g.data1 == 0x122) { *out = me; 0 } else { *out = null_mut(); E_NOINTERFACE } }
unsafe extern "system" fn drop_ref(_: *mut c_void) -> u32 { 1 }
unsafe extern "system" fn drop_enter(_: *mut c_void, _: *mut c_void, _: u32, _: POINTL, e: *mut u32) -> Hr { drop_over(null_mut(), 0, POINTL { x: 0, y: 0 }, e); if let Some(a) = app() { a.m_over(*e != 0); } 0 }
unsafe extern "system" fn drop_over(_: *mut c_void, _: u32, _: POINTL, e: *mut u32) -> Hr { *e &= if drag::busy() { 0 } else { DROPEFFECT_COPY | DROPEFFECT_LINK }; if *e & DROPEFFECT_COPY != 0 { *e = DROPEFFECT_COPY; } 0 }
unsafe extern "system" fn drop_leave(_: *mut c_void) -> Hr { if let Some(a) = app() { a.m_over(false); } 0 }
unsafe extern "system" fn drop_drop(_: *mut c_void, data: *mut c_void, _: u32, _: POINTL, e: *mut u32) -> Hr {
    if drag::busy() { *e = 0; return 0; } let get: unsafe extern "system" fn(*mut c_void, *const FORMATETC, *mut STGMEDIUM) -> Hr = std::mem::transmute(*(*(data as *const *const usize)).add(3)); let f = FORMATETC { cfFormat: 13, ptd: null_mut(), dwAspect: DVASPECT_CONTENT, lindex: -1, tymed: TYMED_HGLOBAL as u32 }; let mut m: STGMEDIUM = zeroed();
    if get(data, &f, &mut m) == 0 { let g = m.u.hGlobal; let p = GlobalLock(g) as *const u16; if !p.is_null() { let t = from_w(std::slice::from_raw_parts(p, GlobalSize(g) / 2)); GlobalUnlock(g); let b = Box::into_raw(Box::new(t)); PostMessageW(hwnd(), DROPPED, 0, b as isize); } ReleaseStgMedium(&mut m); } else { let f = FORMATETC { cfFormat: 15, ..f }; if get(data, &f, &mut m) == 0 { let h = m.u.hGlobal as HDROP; let mut t = String::from("\u{1}"); for i in 0..DragQueryFileW(h, u32::MAX, null_mut(), 0) { let mut b = [0u16; 2048]; DragQueryFileW(h, i, b.as_mut_ptr(), 2048); t += &from_w(&b); t.push('\n'); } ReleaseStgMedium(&mut m); let b = Box::into_raw(Box::new(t)); PostMessageW(hwnd(), DROPPED, 0, b as isize); } } drop_leave(null_mut()); drop_over(null_mut(), 0, POINTL { x: 0, y: 0 }, e)
}
fn register_drop(h: HWND) { unsafe { RegisterDragDrop(h, &DROP as *const DropTarget as *mut c_void); } }

/// The path of a .torrent file, as Windows passes it when one is opened.
fn is_torrent(x: &str) -> bool { x.to_ascii_lowercase().ends_with(".torrent") && Path::new(x).is_file() }
fn offer_for(x: String) -> Offer { if bt::is_magnet(&x) || is_torrent(&x) { Offer::Torrent(x) } else { Offer::File(Data { url: x, ..Default::default() }) } }

// ---- program ----------------------------------------------------------------------------------
#[derive(Debug, Default, PartialEq)] pub struct Args { pub home: Option<String>, pub url: String, pub tray: bool, /** Start minimized on the taskbar. */ pub min: bool }
/// Reads the command line. Nothing after a link counts, because a website can put quotes in a magnet link to add options of its own.
pub fn arguments(a: &[String]) -> Args {
    let full = |x: &str| std::path::absolute(x).map_or(x.to_string(), |p| p.display().to_string()); let mut r = Args::default(); let mut i = 0;
    while i < a.len() { match a[i].as_str() { "--home" if i + 1 < a.len() => { i += 1; r.home = Some(full(&a[i])); } "--tray" => r.tray = true, "--min" => r.min = true, x if http::is_url(x) || bt::is_magnet(x) => { r.url = x.into(); break; } x if is_torrent(x) => { r.url = full(x); break; } _ => {} } i += 1; } r
}
pub fn run() -> i32 {
    trust_only_windows(); let a: Vec<String> = std::env::args().skip(1).collect(); let Args { home, url, tray, min } = arguments(&a); let given = home.or_else(|| std::env::var("PDM_HOME").ok().filter(|h| !h.is_empty())).map(std::path::PathBuf::from); let own = if given.is_none() { portable::folder(&browser::exe(), install::installed().as_deref()) } else { None };
    let home = given.or_else(|| own.clone()).unwrap_or_else(|| Path::new(&std::env::var("APPDATA").unwrap_or_default()).join("PDM"));
    let _ = std::env::set_current_dir(windows_folder().join("System32"));   // not the folder of a file that was opened with PDM
    let home = home.as_path(); let id = browser::instance(home); if let Some(x) = a.first().filter(|x| x.starts_with("chrome-extension://")) { return if browser::ours(x) { browser::host(&id, home) } else { 1 }; } if browser::from_firefox(&a) { return browser::host(&id, home); }
    match a.first().map(|x| x.as_str()) { Some("--connect") => return browser::connect(home).is_err() as i32, Some("--disconnect") => { browser::disconnect(); return 0; } Some("--handle-torrents") => { scan::offer_for_torrents(); return 0; } _ => {} }
    let first = a.first().map_or("", |x| x.as_str()); if first == "--get-for-youtube" { return install::get_for_youtube(home); } if install::is_setup() || matches!(first, "--uninstall" | "--uninstall-from") { set_theme("System"); if !init() { return 1; } return match first { "--uninstall" => install::uninstall(&a), "--uninstall-from" => install::remove(&a, home), _ => install::setup(&a, home) }; }
    let box_ = |t: &str| unsafe { MessageBoxW(null_mut(), w(t).as_ptr(), w("PDM").as_ptr(), MB_ICONINFORMATION); };
    let Some(_mutex) = browser::claim(&id) else { if browser::deliver(&id, &url, std::time::Duration::from_secs(5)) { return 0; } box_("Another copy of PDM is already running from a different folder. Exit it from its tray icon first."); return 1; };
    if !init() { box_("Windows could not start PDM's display."); return 1; } if let Some(Err(e)) = own.as_deref().map(portable::ready) { box_(&format!("This is the portable version of PDM, which keeps its settings in a folder beside itself. It can't save anything here:\n{}\n\nMove PDM to a folder you can change, or to a drive that isn't write-protected.\n\n{e}", home.display())); return 1; }
    let eng = match Engine::open_at(home, own.as_deref().and_then(|p| p.parent())) { Ok(e) => e, Err(e) => { box_(&format!("PDM can't use its settings folder:\n{}\n\n{e}", home.display())); return 1; } }; browser::refresh(home);
    let app = App::create(eng.clone()); let h = app.hwnd.get() as usize;
    browser::listen(&id, move |m| unsafe { let h = h as HWND; let give = |d: Offer| { let b = Box::into_raw(Box::new(d)); if PostMessageW(h, OFFER, 0, b as isize) == 0 { drop(Box::from_raw(b)); false } else { true } }; if m.starts_with('<') { return browser::parse(&m).is_some_and(give); } PostMessageW(h, REVEAL, 0, 0); if http::is_url(&m) || bt::is_magnet(&m) || is_torrent(&m) { give(offer_for(m)); } true });
    update::carry_on(&eng); update::watch(&eng, h, NEWS);
    if min { app.first_min(); } else if !tray { app.first_show(); } if !url.is_empty() { let b = Box::into_raw(Box::new(offer_for(url))); unsafe { PostMessageW(h as HWND, OFFER, 0, b as isize); } }
    unsafe { let mut m = zeroed(); while GetMessageW(&mut m, null_mut(), 0, 0) > 0 { dispatch(&m); } } eng.close(); 0
}
