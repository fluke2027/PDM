//! The modern look of the main window: a sidebar with counts and a speed graph, cards that fill up as they download, and a dock for the selection.
//! It shares the engine, commands and dialogs with the classic look; only what is drawn and where you click differ.
use super::*;
use crate::dialogs::Glide;
use std::{collections::HashMap, time::Instant};

pub const CARDS: i32 = 54;
const ROW: i32 = 74; const HEAD: i32 = 112; const FOOT: i32 = 66; const SLOTS: usize = 60;
const SORTS: [(&str, i32, bool); 8] = [("Newest first", -1, false), ("Oldest first", -2, false), ("Name, A to Z", 0, false), ("Name, Z to A", 0, true), ("Largest first", 2, true), ("Smallest first", 2, false), ("Unfinished first", 3, false), ("Finished first", 3, true)];
const KINDS: [(isize, &str); 5] = [(0, "All"), (4, "Active"), (1, "Unfinished"), (2, "Finished"), (5, "Failed")];   // the numbers `pull` filters by

/// What a click does.
#[derive(Clone, Copy, PartialEq, Debug, Default)] pub enum Act { #[default] None, Menu, Side, More, Adds, Sort, Cap, CapOn, Clear, Cmd(i32), View(isize), Kind(isize) }
#[derive(Clone, Copy, PartialEq, Debug, Default)] enum Style { Nav, Head, Title, Chip, Tool, Icon, Main, #[default] Text, Meter, Switch }
/// One thing drawn outside the list. Two equal parts look the same, so only parts that changed are painted again.
#[derive(Clone, PartialEq, Debug, Default)] struct Part { at: [i32; 4], act: Act, style: Style, text: String, note: String, icon: &'static str, ink: u32, on: bool, off: bool }
impl Part { fn rect(&self) -> RECT { rect(self.at[0], self.at[1], self.at[2], self.at[3]) } }
fn at(r: RECT) -> [i32; 4] { [r.left, r.top, r.right, r.bottom] }
fn zero() -> RECT { rect(0, 0, 0, 0) }
fn has(r: &RECT, x: i32, y: i32) -> bool { x >= r.left && x < r.right && y >= r.top && y < r.bottom }

#[derive(Default)] pub struct Counts { pub all: usize, pub cats: Vec<usize>, pub qs: Vec<usize>, pub kinds: [usize; 6], pub torrents: [usize; TORRENT_GROUPS.len()] }
#[derive(Clone, Copy, PartialEq, Debug, Default)] enum Spot { #[default] None, Row(i32), Go(i32), More(i32) }
impl Spot { fn row(self) -> i32 { match self { Spot::None => -1, Spot::Row(r) | Spot::Go(r) | Spot::More(r) => r } } }

pub struct State { pub on: Cell<bool>, pub cards: Cell<HWND>, pub table: Cell<HWND>, pub bar: Cell<HMENU>, burger: Cell<HMENU>, adds: Cell<HMENU>, sorts: Cell<HMENU>, pub view: Cell<isize>, parts: RefCell<Vec<Part>>, hot: Cell<Act>, down: Cell<Act>, scroll: Cell<i32>, tall: Cell<i32>, nav: Cell<(i32, i32)>, pub speeds: RefCell<VecDeque<f64>>, when: Cell<Option<Instant>>, pub counts: RefCell<Counts>, spot: Cell<Spot>, held: Cell<Spot>, glides: RefCell<HashMap<String, Glide>>, tip: Cell<HWND>, tip_text: RefCell<Vec<u16>>, over: Cell<bool>, pub now: Cell<(usize, f64)> }
impl Default for State { fn default() -> State { let n = || Cell::new(null_mut()); State { on: Cell::new(false), cards: Cell::new(null_mut()), table: Cell::new(null_mut()), bar: n(), burger: n(), adds: n(), sorts: n(), view: Cell::new(0xffff), parts: RefCell::default(), hot: Cell::default(), down: Cell::default(), scroll: Cell::new(0), tall: Cell::new(0), nav: Cell::new((0, 0)), speeds: RefCell::default(), when: Cell::new(None), counts: RefCell::default(), spot: Cell::default(), held: Cell::default(), glides: RefCell::default(), tip: Cell::new(null_mut()), tip_text: RefCell::default(), over: Cell::new(false), now: Cell::new((0, 0.0)) } } }

/// The surfaces of the modern look, worked out from a theme.
#[derive(Clone, Copy)] pub struct Skin { pub side: u32, pub sheet: u32, pub card: u32, pub hot: u32, pub sel: u32, pub edge: u32 }
pub fn skin(p: &Pal) -> Skin { Skin { side: p.bg, sheet: p.field, card: blend(p.field, p.panel, 0.75), hot: p.hover, sel: blend(p.panel, p.accent, if p.dark { 0.17 } else { 0.10 }), edge: blend(p.panel, p.line, if p.dark { 0.55 } else { 0.8 }) } }
/// Small text, a failure and a label, each a little stronger on a selection so they stay readable.
pub fn soft(p: &Pal, sel: bool) -> u32 { if sel { blend(p.sub, p.text, 0.5) } else { p.sub } }
pub fn failure(p: &Pal, sel: bool) -> u32 { if sel { blend(p.bad, p.text, 0.3) } else { p.bad } }
pub fn label(p: &Pal, hue: u32, sel: bool) -> u32 { if hue == p.sub { blend(p.sub, p.text, if sel { 0.6 } else { 0.25 }) } else { blend(hue, p.text, if sel { 0.5 } else { 0.2 }) } }

fn category_icon(n: &str) -> &'static str { DEFAULT_CATEGORIES.iter().find(|d| d.0 == n).map_or(if n == GENERAL { "file" } else { "tag" }, |d| d.0) }
fn category_ink(n: &str) -> u32 { let p = pal(); match n { "Compressed" => p.warn, "Documents" => p.accent, "Music" => if p.dark { 0xF08CB4 } else { 0xB0457D }, "Programs" => p.good, "Video" => p.bad, "Torrents" => blend(p.accent, p.good, 0.5), GENERAL => p.sub, _ => blend(p.text, p.accent, 0.5) } }
fn count(n: usize) -> String { if n == 0 { String::new() } else { n.to_string() } }
fn join(v: &[String]) -> String { v.iter().filter(|x| !x.is_empty()).cloned().collect::<Vec<_>>().join("  \u{b7}  ") }
/// The second line of a card.
pub fn line(eng: &Engine, i: &Item, d: &Data) -> String {
    let done = d.done(); let of = if d.size > 0 { format!("{} of {}", size(done), size(d.size)) } else if done > 0 { size(done) } else { String::new() }; let host = if bt::is_magnet(&d.url) { "Torrent".into() } else { http::Url::parse(&d.url).map_or(String::new(), |u| u.host) };
    let v = match d.status {
        Status::Downloading => match eng.capped_until() { Some(t) => vec![of, format!("Data limit reached, continues at {}", time(t))], None if !d.note.is_empty() => vec![of, d.note.clone()], None => { let l = left(d.seconds_left()); let people = i.swarm().map_or(String::new(), |s| match s.faces().len() { 0 => "Looking for people".into(), 1 => "1 person".into(), n => format!("{n} people") }); vec![of, rate(d.speed), if l.is_empty() { l } else { l + " left" }, people] } },
        Status::Connecting => vec![status(d), host], Status::Error => vec![d.error.clone()],
        Status::Complete => vec![size(d.size), if d.seeding { let up: f64 = i.swarm().map_or(0.0, |s| s.faces().iter().map(|f| f.rate_up).sum()); if up < 1.0 { "Sharing with others".into() } else { format!("Sharing at {}", rate(up)) } } else { date(d.completed.max(d.tried)) }, if d.note.is_empty() { host } else { d.note.clone() }],
        Status::Queued => vec![if done > 0 { of } else if d.size > 0 { size(d.size) } else { String::new() }, if d.queue == MAIN || d.queue.is_empty() { "Waiting in the queue".into() } else { format!("Waiting in {}", d.queue) }, host], Status::Paused => vec![if done > 0 { of } else if d.size > 0 { size(d.size) } else { String::new() }, host],
    };
    join(&[join(&v), if d.status == Status::Error { String::new() } else { d.description.clone() }])
}

impl App {
    pub(super) unsafe fn m_build(&self) {
        let (h, m) = (self.hwnd.get(), &self.m); m.table.set(self.list.get()); let l = make_list(h, CARDS, &[("Downloads", 400, false)], false, false); m.cards.set(l); SetWindowLongW(l, GWL_STYLE, (GetWindowLongW(l, GWL_STYLE) as u32 & !WS_VISIBLE | LVS_NOCOLUMNHEADER) as i32); ShowWindow(l, SW_HIDE);
        let im = ImageList_Create(1, s(ROW), ILC_COLOR32, 1, 1); ImageList_Destroy(send(l, LVM_SETIMAGELIST, LVSIL_SMALL as usize, im)); SetWindowSubclass(l, Some(cards_proc), 3, 0);
        let b = CreatePopupMenu(); for (t, items) in MENUS { AppendMenuW(b, MF_POPUP, menu(items) as usize, w(t).as_ptr()); } m.burger.set(b); m.bar.set(GetMenu(h)); m.adds.set(menu(&[(ADD, "Add &URL...\tCtrl+N"), (TORRENT, "Add &torrent..."), (BATCH, "Add &batch download..."), (ADDCLIP, "Add links from &clipboard"), (GRAB, "Site &grabber..."), (0, ""), (IMPORT, "&Import...")]));
        let o = CreatePopupMenu(); for (i, x) in SORTS.iter().enumerate() { AppendMenuW(o, MF_STRING, SORT as usize + i, w(x.0).as_ptr()); } m.sorts.set(o);
        let t = CreateWindowExW(WS_EX_TOPMOST, w("tooltips_class32").as_ptr(), null(), WS_POPUP | TTS_NOPREFIX | TTS_ALWAYSTIP, 0, 0, 0, 0, h, null_mut(), module(), null()); m.tip.set(t); for (id, of) in [(1, h), (2, l)] { let mut i = self.m_tool(id, of); i.uFlags = TTF_SUBCLASS; send(t, TTM_ADDTOOLW, 0, &i as *const _ as isize); }
    }
    pub(super) fn m_skin(&self) { theme(self.m.tip.get(), "DarkMode_Explorer", "Explorer"); let l = self.m.cards.get(); let k = skin(&pal()); skin_list(l); for x in [LVM_SETBKCOLOR, LVM_SETTEXTBKCOLOR] { send(l, x, 0, k.sheet as isize); } }
    fn m_tool(&self, id: usize, of: HWND) -> TTTOOLINFOW { let mut i: TTTOOLINFOW = unsafe { zeroed() }; i.cbSize = size_of::<TTTOOLINFOW>() as u32; i.hwnd = of; i.uId = id; i.lpszText = -1isize as *mut u16; i }
    /// Lets the hint for a button appear over it, and nowhere else.
    fn m_hint(&self, id: usize, r: RECT, t: &str) {
        let of = if id == 1 { self.hwnd.get() } else { self.m.cards.get() }; let mut b = self.m.tip_text.borrow_mut(); *b = w(t); let mut i = self.m_tool(id, of); i.rect = if t.is_empty() { rect(0, 0, 0, 0) } else { r }; i.lpszText = b.as_mut_ptr(); let h = self.m.tip.get(); send(h, TTM_POP, 0, 0); send(h, TTM_NEWTOOLRECTW, 0, &i as *const _ as isize); send(h, TTM_UPDATETIPTEXTW, 0, &i as *const _ as isize);
    }
    /// Switches between the two looks. The selection, search and category stay.
    pub fn restyle(&self, on: bool) {
        let m = &self.m; if m.on.get() == on { return; } let (h, sel, f) = (self.hwnd.get(), self.selected(), self.filter()); let focus = unsafe { GetFocus() } == self.list.get(); if on { m.view.set(f); } m.on.set(on); set_modern(on); self.list.set(if on { m.cards.get() } else { m.table.get() }); self.rows.borrow_mut().clear(); send(self.list.get(), LVM_SETITEMCOUNT, 0, 0); m.parts.borrow_mut().clear(); m.spot.set(Spot::None); m.hot.set(Act::None); m.down.set(Act::None);
        unsafe {
            ShowWindow(if on { m.table.get() } else { m.cards.get() }, SW_HIDE); for x in [self.tree.get(), self.tools.get()] { ShowWindow(x, if on { SW_HIDE } else { SW_SHOWNA }); } SetMenu(h, if on { null_mut() } else { m.bar.get() }); KillTimer(h, 2);
            if !on { let (k, c) = (f >> 16, f & 0xffff); self.tree_select(if k > 3 && k != TORRENTS { c } else { f }); } self.arrange(); ShowWindow(self.list.get(), SW_SHOWNA); self.skin(); if focus { SetFocus(self.list.get()); }
        }
        self.pull(); self.select(|i| sel.iter().any(|x| Arc::ptr_eq(x, i))); self.enable();
    }

    // ---- layout -------------------------------------------------------------------------------
    fn m_wide(&self, r: &RECT) -> bool { self.side_on.get() && r.right >= s(840) }
    fn m_side(&self, r: &RECT) -> i32 { if self.m_wide(r) { s(224) } else { s(60) } }
    /// The search box, the Add button and the arrow beside it.
    fn m_top(&self, r: &RECT) -> [RECT; 3] { let x = r.right - s(20); let y = s(18); let room = x - self.m_side(r); let more = rect(x - s(30), y, x, y + s(36)); let add = rect(more.left - s(2) - if room > s(640) { s(48) + text_width("Add download", Face::Bold) } else { s(44) }, y, more.left - s(2), y + s(36)); [rect(add.left - s(10) - s(250).min(room / 3), y, add.left - s(10), y + s(36)), add, more] }
    fn m_dock(&self, r: &RECT) -> RECT { rect(self.m_side(r) + s(22), r.bottom - s(58), r.right - s(20), r.bottom - s(12)) }
    fn m_meter(&self, r: &RECT) -> i32 { if r.bottom < s(430) { r.bottom } else if self.m_wide(r) { r.bottom - s(144) } else { r.bottom - s(100) } }
    pub(super) fn m_arrange(&self) {
        let r = client(self.hwnd.get()); let x = self.m_side(&r) + s(14); let [q, _, _] = self.m_top(&r); unsafe { MoveWindow(self.search.get(), q.left + s(36), q.top + s(9), (q.right - q.left - s(66)).max(s(20)), s(18), 1); let q = self.p_arrange(rect(x, s(HEAD), r.right - s(6), r.bottom - s(FOOT)), (s(8), s(14))); MoveWindow(self.m.cards.get(), q.left, q.top, (q.right - q.left).max(0), (q.bottom - q.top).max(0), 1); send(self.m.cards.get(), LVM_SETCOLUMNWIDTH, 0, self.m_column() as isize); InvalidateRect(self.hwnd.get(), null(), 0); } self.m_refresh();
    }
    fn m_parts(&self) -> Vec<Part> {
        let m = &self.m; let (c, p, r) = (self.eng.cfg(), pal(), client(self.hwnd.get())); let (wide, sx, bottom) = (self.m_wide(&r), self.m_side(&r), self.m_meter(&r)); let n = m.counts.borrow(); let view = m.view.get(); let (kind, cat) = (view >> 16, view & 0xffff); let plain = kind != 3 && kind != TORRENTS; let mut v: Vec<Part> = vec![]; let b = s(12);
        // Sidebar
        let icon = |act, icon, text: &str, r: RECT| Part { at: at(r), act, style: Style::Icon, text: text.into(), icon, ink: p.text, ..Default::default() };
        v.push(icon(Act::Menu, "menu", "Menu", rect(b, s(18), b + s(36), s(54)))); let mut y = s(66); if wide { v.push(icon(Act::Side, "side", "Make the sidebar smaller", rect(sx - b - s(36), s(18), sx - b, s(54)))); } else if r.right >= s(840) { v.push(icon(Act::Side, "side", "Make the sidebar wider", rect(b, s(58), b + s(36), s(94)))); y = s(102); }
        let top = y; y -= m.scroll.get(); { let mut nav = |y: &mut i32, act, icon, text: &str, note: String, ink, on| { v.push(Part { at: [b, *y, sx - b, *y + s(31)], act, style: Style::Nav, text: text.into(), note, icon, ink, on, off: false }); *y += s(33); };
            nav(&mut y, Act::View(0xffff), "all", "All downloads", count(n.all), p.accent, plain && cat == 0xffff); }
        let head = |v: &mut Vec<Part>, y: &mut i32, t: &str| { v.push(Part { at: [b, *y, sx - b, *y + if wide { s(26) } else { s(12) }], style: Style::Head, text: t.into(), ..Default::default() }); *y += if wide { s(26) } else { s(12) }; }; head(&mut v, &mut y, "Categories");
        // The groups of torrents unfold below their category. Without that category they have a line of their own.
        let groups = |v: &mut Vec<Part>, y: &mut i32| for (i, t) in TORRENT_GROUPS.iter().enumerate() { let (icon, ink) = [("all", p.accent), ("up", p.good), ("pause", p.warn), ("play", p.good), ("clock", p.sub), ("check", p.accent), ("alert", p.bad)][i]; v.push(Part { at: [b + if wide { s(18) } else { 0 }, *y, sx - b, *y + s(31)], act: Act::View(TORRENTS << 16 | i as isize), style: Style::Nav, text: if wide { t.to_string() } else { format!("{t} torrents") }, note: count(n.torrents[i]), icon, ink, on: kind == TORRENTS && cat == i as isize, off: false }); *y += s(33); };
        let host = self.cats.borrow().iter().position(|k| k == "Torrents");
        for (i, k) in self.cats.borrow().iter().enumerate() { v.push(Part { at: [b, y, sx - b, y + s(31)], act: Act::View(i as isize), style: Style::Nav, text: k.clone(), note: count(n.cats.get(i).copied().unwrap_or(0)), icon: category_icon(k), ink: category_ink(k), on: plain && cat == i as isize, off: false }); y += s(33); if host == Some(i) && (kind == TORRENTS || plain && cat == i as isize) { groups(&mut v, &mut y); } }
        if host.is_none() { v.push(Part { at: [b, y, sx - b, y + s(31)], act: Act::View(TORRENTS << 16 | 0xffff), style: Style::Nav, text: "Torrents".into(), icon: category_icon("Torrents"), ink: category_ink("Torrents"), on: kind == TORRENTS && cat == 0xffff, ..Default::default() }); y += s(33); if kind == TORRENTS { groups(&mut v, &mut y); } } head(&mut v, &mut y, "Queues");
        for (i, q) in self.qs.borrow().iter().enumerate() { let run = self.eng.queue_running(q); v.push(Part { at: [b, y, sx - b, y + s(31)], act: Act::View(3 << 16 | i as isize), style: Style::Nav, text: if q == MAIN { "Main queue".into() } else { q.clone() }, note: count(n.qs.get(i).copied().unwrap_or(0)), icon: "queue", ink: if run { p.good } else { p.sub }, on: kind == 3 && cat == i as isize, off: false }); y += s(33); }
        m.tall.set(y + m.scroll.get() - top); m.nav.set((top, bottom)); let most = (m.tall.get() - (bottom - top)).max(0); if m.scroll.get() > most { m.scroll.set(most); drop(n); return self.m_parts(); } let (active, speed) = m.now.get(); let now = if speed < 1.0 { "0 B/s".into() } else { rate(speed) };
        if bottom < r.bottom {
            let card = rect(b, bottom + s(6), sx - b, r.bottom - b); v.push(Part { at: at(card), style: Style::Meter, text: now, note: if active == 0 { "Idle".into() } else { format!("{active} active") }, on: active > 0, ..Default::default() });
            let y = card.bottom - s(32); if wide { v.push(Part { at: [card.left + s(12), y, card.right - s(48), card.bottom - s(6)], act: Act::Cap, style: Style::Text, text: if c.speed_limit > 0 { format!("Limit {}", rate(c.speed_limit as f64).replace(".0 ", " ")) } else { "No speed limit".into() }, ink: if c.limit_on { p.text } else { p.sub }, ..Default::default() }); }
            let x = if wide { card.right - s(44) } else { card.left }; v.push(Part { at: [x, y, x + s(36), card.bottom - s(6)], act: Act::CapOn, style: Style::Switch, text: if c.limit_on { "Turn the speed limit off" } else { "Turn the speed limit on" }.into(), on: c.limit_on, ..Default::default() });
        }
        // Top of the page
        let [find, add, more] = self.m_top(&r); let x0 = sx + s(24); let cats = self.cats.borrow(); let qs = self.qs.borrow(); let title = if kind == 3 { qs.get(cat as usize).map_or("Queues", |q| if q == MAIN { "Main queue" } else { q.as_str() }) } else if kind == TORRENTS { ["Downloading torrents", "Seeding torrents", "Paused torrents", "Active torrents", "Inactive torrents", "Completed torrents", "Failed torrents"].get(cat as usize).copied().unwrap_or("Torrents") } else { cats.get(cat as usize).map_or("All downloads", |c| c.as_str()) }; let shown = self.rows.borrow().len();
        v.push(Part { at: [x0, s(18), find.left - s(12), s(54)], style: Style::Title, text: title.into(), note: if shown == 1 { "1 item".into() } else { format!("{shown} items") }, ..Default::default() }); if unsafe { GetWindowTextLengthW(self.search.get()) } > 0 { v.push(icon(Act::Clear, "x", "Clear the search", rect(find.right - s(32), find.top + s(4), find.right - s(4), find.bottom - s(4)))); }
        v.push(Part { at: at(add), act: Act::Cmd(ADD), style: Style::Main, text: if add.right - add.left > s(60) { "Add download".into() } else { String::new() }, icon: "plus", ..Default::default() }); v.push(Part { at: at(more), act: Act::Adds, style: Style::Main, icon: "down", ..Default::default() });
        // Chips
        let (mut x, y, end) = (x0, s(68), r.right - s(20)); let order = if kind == 3 { String::new() } else { SORTS.iter().find(|o| (o.1, o.2) == self.sort.get() || o.1 < 0 && o.1 == self.sort.get().0).map_or("Sorted", |o| o.0).to_string() }; let wd = s(68) + text_width(&order, Face::Normal); let edge = if kind == 3 { end } else { end - wd - s(8) };
        let chip = |x: &mut i32, act, icon, text: &str, note: String, on, off| { let wd = s(28) + text_width(text, Face::Normal) + if note.is_empty() { 0 } else { s(7) + text_width(&note, Face::Normal) } + if icon == "" { 0 } else { s(20) }; let q = Part { at: [*x, y, *x + wd, y + s(30)], act, style: Style::Chip, text: text.into(), note, icon, on, off, ..Default::default() }; if q.at[2] > edge { return None; } *x += wd + s(8); Some(q) };
        if kind == 3 { let q = qs.get(cat as usize).and_then(|q| c.queues.iter().find(|x| x.name == *q)); let run = q.is_some_and(|q| self.eng.queue_running(&q.name)); if run { v.extend(chip(&mut x, Act::Cmd(STOPQ), "stop", "Stop the queue", String::new(), false, false)); } else { v.extend(chip(&mut x, Act::Cmd(STARTQ), "play", "Start the queue", String::new(), false, !self.allowed(STARTQ))); }
            v.extend(chip(&mut x, Act::Cmd(SCHED), "clock", "Schedule", String::new(), false, false)); if let Some(q) = q.filter(|q| q.start_on) { v.push(Part { at: [x + s(4), y, edge, y + s(30)], style: Style::Text, text: format!("Starts {}at {}", if q.once.is_empty() { String::new() } else { format!("{} ", q.once) }, q.start), ink: p.sub, ..Default::default() }); }
        } else {
            for (k, t) in KINDS { if !plain { break; } if k == 5 && n.kinds[5] == 0 && kind != 5 { continue; } v.extend(chip(&mut x, Act::Kind(k), "", t, count(n.kinds[k as usize]), k == kind, false)); }
            v.push(Part { at: [end - wd, y, end, y + s(30)], act: Act::Sort, style: Style::Chip, text: order, icon: "sort", note: "\u{1}".into(), ..Default::default() });
        }
        // Dock
        let d = self.m_dock(&r); let sel = self.selected().len(); let (t, z) = (d.top + s(6), d.bottom - s(6)); let roomy = d.right - d.left > s(790); let mut x = d.left + s(16); let mut end = d.right - s(8);
        for (id, i, n) in [(OPTIONS, "sliders", "Options"), (SCHED, "clock", "Queues and scheduler"), (CLEAR, "broom", "Remove finished downloads from the list"), (STOPALL, "stop", "Pause everything")] { let mut q = icon(Act::Cmd(id), i, n, rect(end - s(36), t, end, z)); q.off = !self.allowed(id); if sel == 0 || id != SCHED && id != CLEAR || roomy { v.push(q); end -= s(38); } }
        if sel == 0 { v.push(Part { at: [x, t, end - s(8), z], style: Style::Text, text: self.foot.borrow().clone(), ink: p.sub, ..Default::default() }); return v; }
        let t0 = format!("{sel} selected"); let wd = text_width(&t0, Face::Bold); v.push(Part { at: [x, t, x + wd + s(6), z], style: Style::Text, text: t0, ink: p.text, on: true, ..Default::default() }); x += wd + s(14);
        for (act, i, n) in [(Act::Cmd(RESUME), "play", "Resume"), (Act::Cmd(STOP), "pause", "Pause"), (Act::Cmd(OPEN), "open", "Open"), (Act::Cmd(FOLDER), "folder", "Folder"), (Act::Cmd(DELETE), "bin", "Delete"), (Act::More, "more", "More")] {
            let off = matches!(act, Act::Cmd(id) if !self.allowed(id)); let icon_only = !roomy || act == Act::More; let wd = if icon_only { s(36) } else { s(42) + text_width(n, Face::Normal) }; if x + wd > end { break; } v.push(Part { at: [x, t, x + wd, z], act, style: if icon_only { Style::Icon } else { Style::Tool }, text: n.into(), icon: i, ink: if act == Act::Cmd(DELETE) { p.bad } else { p.text }, off, ..Default::default() }); x += wd + s(2);
        }
        v
    }
    /// Works out the parts again and repaints the ones that changed.
    pub(super) fn m_refresh(&self) {
        if !self.m.on.get() || self.hwnd.get().is_null() { return; } let new = self.m_parts(); let old = self.m.parts.replace(new); let new = self.m.parts.borrow(); let h = self.hwnd.get(); for (a, b) in [(&old, &*new), (&*new, &old)] { for q in a.iter().filter(|q| !b.contains(q)) { unsafe { InvalidateRect(h, &q.rect(), 0); } } }
    }
    /// Where something that can be clicked is, for the window tests.
    pub fn spot(&self, act: Act) -> Option<RECT> { self.m.parts.borrow().iter().find(|p| p.act == act && !p.off).map(|p| p.rect()) }
    fn m_hit(&self, x: i32, y: i32) -> Act { let (t, b) = self.m.nav.get(); self.m.parts.borrow().iter().find(|p| p.act != Act::None && !p.off && has(&p.rect(), x, y) && (p.style != Style::Nav || y >= t && y < b)).map_or(Act::None, |p| p.act) }

    // ---- painting -----------------------------------------------------------------------------
    pub(super) fn m_paint(&self, dc: HDC) {
        let (p, r) = (pal(), client(self.hwnd.get())); let k = skin(&p); let sx = self.m_side(&r); fill(dc, r, k.side); let rad = s(12); round(dc, rect(sx, s(6), r.right + rad * 2, r.bottom + rad * 2), rad, k.sheet, k.edge); let [q, _, _] = self.m_top(&r); round(dc, q, s(10), k.card, if unsafe { GetFocus() } == self.search.get() { p.accent } else { k.edge }); glyph(dc, "search", q.left + s(11), q.top + s(10), s(16), p.sub); round(dc, self.m_dock(&r), s(12), k.card, k.edge);
        let (hot, down) = (self.m.hot.get(), self.m.down.get()); let (t, b) = self.m.nav.get(); for part in self.m.parts.borrow().iter() { let side = matches!(part.style, Style::Nav | Style::Head); unsafe { let o = SaveDC(dc); if side { IntersectClipRect(dc, 0, t, sx, b); } self.m_draw(dc, part, part.act != Act::None && part.act == hot, part.act != Act::None && part.act == down, &k); RestoreDC(dc, o); } }
        if self.m.tall.get() > b - t && b > t { let (v, z) = ((b - t) as i64, self.m.tall.get() as i64); let top = t + (self.m.scroll.get() as i64 * v / z) as i32; round(dc, rect(sx - s(7), top, sx - s(4), top + (v * v / z) as i32), s(2), k.edge, k.edge); }
    }
    fn m_draw(&self, dc: HDC, q: &Part, hot: bool, down: bool, k: &Skin) {
        let p = pal(); let r = q.rect(); let mid = (r.top + r.bottom) / 2; let lit = |back: u32| if down { blend(k.hot, p.accent, 0.12) } else if hot { k.hot } else { back }; let ink = |c: u32, back: u32| if q.off { blend(c, back, 0.62) } else { c };
        match q.style {
            Style::Nav => {
                let c = if q.on { blend(k.side, p.accent, 0.18) } else { lit(k.side) }; if q.on || hot || down { round(dc, r, s(8), c, c); } if q.on { let x = rect(r.left, mid - s(8), r.left + s(3), mid + s(8)); round(dc, x, s(2), p.accent, p.accent); }
                let z = s(18); if r.right - r.left < s(60) { return glyph(dc, q.icon, (r.left + r.right - z) / 2, mid - z / 2, z, q.ink); } glyph(dc, q.icon, r.left + s(12), mid - z / 2, z, q.ink); let nw = if q.note.is_empty() { 0 } else { text_width(&q.note, Face::Normal) + s(8) };
                text(dc, &q.text, rect(r.left + s(40), r.top, r.right - s(10) - nw, r.bottom), p.text, if q.on { Face::Bold } else { Face::Normal }, LINE); text(dc, &q.note, rect(r.left, r.top, r.right - s(10), r.bottom), soft(&p, q.on), Face::Normal, LINE | DT_RIGHT);
            }
            Style::Head => if r.bottom - r.top > s(20) { text(dc, &q.text, rect(r.left + s(12), r.top + s(5), r.right, r.bottom), p.sub, Face::Small, LINE); } else { fill(dc, rect(r.left + s(8), mid - s(1), r.right - s(8), mid - s(1) + 1), k.edge); },
            Style::Title => { let wd = text_width(&q.text, Face::Title); text(dc, &q.text, r, p.text, Face::Title, LINE); let x = r.left + wd + s(10); if x + text_width(&q.note, Face::Normal) < r.right { text(dc, &q.note, rect(x, r.top + s(7), r.right, r.bottom), p.sub, Face::Normal, LINE); } }
            Style::Chip => {
                let c = if q.on { p.accent } else { lit(k.card) }; round(dc, r, (r.bottom - r.top) / 2, c, if q.on { c } else { k.edge }); let (t, n) = if q.on { (p.accent_text, blend(p.accent_text, p.accent, 0.25)) } else { (ink(p.text, c), ink(p.sub, c)) }; let mut x = r.left + s(14); if !q.icon.is_empty() { let z = s(14); glyph(dc, q.icon, x, mid - z / 2, z, n); x += s(20); }
                text(dc, &q.text, rect(x, r.top, r.right, r.bottom - 1), t, Face::Normal, LINE); if q.note == "\u{1}" { let z = s(12); glyph(dc, "down", r.right - s(12) - z, mid - z / 2 + 1, z, n); } else { text(dc, &q.note, rect(r.left, r.top, r.right - s(14), r.bottom - 1), n, Face::Normal, LINE | DT_RIGHT); }
            }
            Style::Tool | Style::Icon => { let back = if r.right <= self.m_side(&client(self.hwnd.get())) { k.side } else { k.card }; let c = lit(back); if hot || down { round(dc, r, s(8), c, c); } let z = s(18); let t = ink(q.ink, c); if q.style == Style::Icon { glyph(dc, q.icon, (r.left + r.right - z) / 2, mid - z / 2, z, t); } else { glyph(dc, q.icon, r.left + s(9), mid - z / 2, z, t); text(dc, &q.text, rect(r.left + s(33), r.top, r.right, r.bottom - 1), ink(p.text, c), Face::Normal, LINE); } }
            Style::Main => { let c = if down { blend(p.accent, p.panel, 0.2) } else if hot { blend(p.accent, 0xffffff, 0.15) } else { p.accent }; round(dc, r, s(10), c, c); let z = s(16); if q.text.is_empty() { glyph(dc, q.icon, (r.left + r.right - z) / 2, mid - z / 2, z, p.accent_text); } else { glyph(dc, q.icon, r.left + s(13), mid - z / 2, z, p.accent_text); text(dc, &q.text, rect(r.left + s(35), r.top, r.right, r.bottom - 1), p.accent_text, Face::Bold, LINE); } }
            Style::Text => text(dc, &q.text, r, if hot { p.accent } else { q.ink }, if q.on { Face::Bold } else { Face::Normal }, LINE),
            Style::Switch => { let (x, y) = if r.left < s(40) { (s(28), s(16)) } else { (s(34), s(18)) }; let t = rect((r.left + r.right - x) / 2, mid - y / 2, (r.left + r.right - x) / 2 + x, mid - y / 2 + y); let c = if q.on { p.accent } else { lit(k.card) }; round(dc, t, y / 2, c, if q.on { c } else { p.sub }); let d = s(10); let x = if q.on { t.right - d - s(4) } else { t.left + s(4) }; let g = if q.on { p.accent_text } else { p.sub }; round(dc, rect(x, mid - d / 2, x + d, mid - d / 2 + d), d / 2, g, g); }
            Style::Meter => {
                round(dc, r, s(12), k.card, k.edge); let v: Vec<f64> = self.m.speeds.borrow().iter().copied().collect(); let hue = if q.on { p.accent } else { p.sub };
                if r.right - r.left < s(60) { let mut t = q.text.splitn(2, ' '); for (i, f) in [(0, Face::Bold), (1, Face::Small)] { text(dc, t.next().unwrap_or(""), rect(r.left, r.top + s(10 + 18 * i), r.right, r.top + s(28 + 18 * i)), if i == 0 { p.text } else { p.sub }, f, DT_SINGLELINE | DT_CENTER | DT_VCENTER | DT_NOPREFIX); } return; }
                text(dc, &q.text, rect(r.left + s(12), r.top + s(8), r.right, r.top + s(34)), p.text, Face::Big, LINE); text(dc, &q.note, rect(r.left, r.top + s(10), r.right - s(12), r.top + s(34)), if q.on { p.good } else { p.sub }, Face::Small, LINE | DT_RIGHT);
                let g = rect(r.left + s(12), r.top + s(40), r.right - s(12), r.bottom - s(40)); fill(dc, rect(g.left, g.bottom, g.right, g.bottom + 1), k.edge); if v.iter().any(|x| *x > 0.0) { graph(dc, g, &v, SLOTS, hue); }
            }
        }
    }
    /// The parts of one card: the card, its main button and the one with three dots.
    fn m_card(&self, r: &RECT) -> [RECT; 3] { let c = rect(r.left + s(8), r.top + s(4), r.right - s(14), r.bottom - s(4)); let mid = (c.top + c.bottom) / 2; let z = s(36); let b = |x: i32| rect(x, mid - z / 2, x + z, mid + z / 2); [c, b(c.right - s(12) - z - s(34)), b(c.right - s(6) - z)] }
    /// The width of the list's one column. It fits with or without a scrollbar, so there is never anything to scroll sideways.
    fn m_column(&self) -> i32 { let mut r = zero(); unsafe { GetWindowRect(self.m.cards.get(), &mut r); (r.right - r.left - GetSystemMetrics(SM_CXVSCROLL) - s(2)).max(s(40)) } }
    fn m_item(&self, i: i32) -> RECT { let mut r = rect(LVIR_BOUNDS as i32, 0, 0, 0); send(self.m.cards.get(), LVM_GETITEMRECT, i as usize, &mut r as *mut _ as isize); r.left = 0; r.right = client(self.m.cards.get()).right; r }
    /// The button a card offers for its state: its command, icon and name.
    fn m_go(d: &Data) -> (i32, &'static str, &'static str) { match d.status { Status::Complete if d.seeding => (STOP, "stop", "Stop sharing"), Status::Complete => (FOLDER, "folder", "Open folder"), x if x.active() || x == Status::Queued => (STOP, "pause", "Pause"), _ => (RESUME, "play", "Resume") } }
    pub(super) unsafe fn m_custom(&self, l: LPARAM) -> LRESULT {
        let d = &(*(l as *const NMLVCUSTOMDRAW)).nmcd; match d.dwDrawStage { CDDS_PREPAINT => (CDRF_NOTIFYITEMDRAW | CDRF_NOTIFYPOSTPAINT) as isize, CDDS_ITEMPREPAINT => { self.m_draw_card(d.hdc, d.dwItemSpec); CDRF_SKIPDEFAULT as isize } CDDS_POSTPAINT => { self.m_zone(d.hdc); 0 } _ => 0 }
    }
    fn m_draw_card(&self, dc: HDC, n: usize) {
        let rows = self.rows.borrow(); let Some(x) = rows.get(n) else { return }; let d = x.item.get().clone(); let (p, h) = (pal(), self.m.cards.get()); let k = skin(&p); let r = self.m_item(n as i32); let [c, go, more] = self.m_card(&r); let (spot, held) = (self.m.spot.get(), self.m.held.get()); let st = send(h, LVM_GETITEMSTATE, n, (LVIS_SELECTED | LVIS_FOCUSED) as isize) as u32; let sel = st & LVIS_SELECTED != 0; let hot = spot.row() == n as i32;
        let focus = st & LVIS_FOCUSED != 0 && !sel && unsafe { GetFocus() } == h; let back = if sel { k.sel } else if hot { blend(k.card, k.hot, 0.75) } else { k.card }; let rad = s(12); fill(dc, r, k.sheet); round(dc, c, rad, back, if sel { blend(back, p.accent, 0.7) } else if focus { p.sub } else { k.edge });
        // The card itself is the progress bar: a tint across it, and a bright line along the bottom.
        let seen = |r: &RECT| unsafe { RectVisible(dc, r) != 0 }; let part = if d.status == Status::Complete { -1.0 } else if d.status == Status::Downloading { self.m.glides.borrow().get(&x.item.id).map_or(x.part, |g| g.value()) } else { x.part }; let inner = grow(c, -1, -1);
        if part > 0.0 { let hue = match d.status { Status::Downloading => p.accent, Status::Error => p.bad, _ => p.sub }; let to = inner.left as f64 + (inner.right - inner.left) as f64 * part.clamp(0.0, 1.0); let tint = blend(back, hue, if d.status == Status::Downloading { 0.13 } else { 0.07 }); round_part(dc, inner, rad - 1, inner.top, inner.bottom, to, tint, back); let b = s(3); round_part(dc, inner, rad - 1, inner.bottom - b, inner.bottom, to, if d.status == Status::Downloading { hue } else { blend(back, hue, 0.55) }, back); }
        let mid = (c.top + c.bottom) / 2; let torrent = d.kind == "torrent"; let cat = if torrent && d.category == GENERAL { "Torrents" } else { category_icon(&d.category) }; let hue = category_ink(if cat == "Torrents" { cat } else { &d.category }); let z = s(42); let tile = rect(c.left + s(12), mid - z / 2, c.left + s(12) + z, mid - z / 2 + z); if seen(&tile) { let bg = blend(back, hue, 0.17); round(dc, tile, s(10), bg, bg); let g = s(22); glyph(dc, cat, tile.left + (z - g) / 2, tile.top + (z - g) / 2, g, hue); }
        let ink = |b: Spot, on: u32| { let r = if matches!(b, Spot::Go(_)) { go } else { more }; if held == b || spot == b { let f = blend(back, p.text, if held == b { 0.20 } else { 0.12 }); round(dc, r, (r.right - r.left) / 2, f, f); } on }; let i = s(18); let (_, icon, _) = Self::m_go(&d); let here = Spot::Go(n as i32); let c1 = ink(here, if d.status == Status::Complete && !d.seeding { p.sub } else { p.text }); if seen(&go) { glyph(dc, icon, go.left + (go.right - go.left - i) / 2, mid - i / 2, i, c1); } let c2 = ink(Spot::More(n as i32), p.sub); if seen(&more) { glyph(dc, "more", more.left + (more.right - more.left - i) / 2, mid - i / 2, i, c2); }
        // On the right: how far it is, or what state it is in
        let mut right = go.left - s(12); let pill = match d.status { Status::Downloading if part >= 0.0 => { let t = format!("{}%", (x.part * 100.0) as i32); text(dc, &t, rect(right - s(70), c.top, right, c.bottom), p.text, Face::Big, LINE | DT_RIGHT); right -= s(70); None } Status::Downloading => None, Status::Connecting => Some(("Connecting", p.accent)), Status::Queued => Some(("Queued", p.sub)), Status::Paused => Some((if x.part > 0.0 { "Paused" } else { "Not started" }, p.warn)), Status::Complete if d.seeding => Some(("Sharing", p.accent)), Status::Complete => Some(("Finished", p.good)), Status::Error => Some(("Failed", p.bad)) };
        if let Some((t, hue)) = pill { let t = if x.part > 0.0 && matches!(d.status, Status::Paused | Status::Queued) { format!("{t} {}%", (x.part * 100.0) as i32) } else { t.to_string() }; let wd = text_width(&t, Face::Normal) + s(22); if c.right - c.left > s(430) { let q = rect(right - wd, mid - s(12), right, mid + s(12)); let b = blend(back, hue, 0.14); round(dc, q, s(12), b, b); text(dc, &t, rect(q.left, q.top, q.right, q.bottom - 1), label(&p, hue, sel), Face::Normal, DT_SINGLELINE | DT_CENTER | DT_VCENTER | DT_NOPREFIX); right -= wd; } }
        let left = tile.right + s(14); let end = right - s(14); text(dc, &x.cells[0], rect(left, mid - s(21), end, mid + s(1)), p.text, Face::Name, LINE); text(dc, &x.line, rect(left, mid + s(1), end, mid + s(21)), if d.status == Status::Error { failure(&p, sel) } else { soft(&p, sel) }, Face::Normal, LINE);
    }
    /// The empty part of the list: a place to drop links, or a word on why nothing is there.
    fn m_zone(&self, dc: HDC) {
        let h = self.m.cards.get(); let r = client(h); let n = self.rows.borrow().len(); let y = if n == 0 { 0 } else { self.m_item(n as i32 - 1).bottom }; let room = r.bottom - y; if room <= 0 { return; } if room < s(84) { return fill(dc, rect(r.left, y, r.right, r.bottom), skin(&pal()).sheet); } let p = pal(); let k = skin(&p); let over = self.m.over.get();
        let z = rect(r.left + s(8), y + s(6), r.right - s(14), r.bottom - s(4)); fill(dc, rect(r.left, y, r.right, r.bottom), k.sheet); if over { round(dc, z, s(14), blend(k.sheet, p.accent, 0.10), k.sheet); } dashed(dc, z, s(14), if over { p.accent } else { blend(k.sheet, p.line, 0.9) });
        let find = window_text(self.search.get()); let find = find.trim(); let any = self.m.counts.borrow().all > 0; let (a, b) = if over { ("Let go to add it".to_string(), "") } else if n > 0 { (String::new(), "Drop a link or a torrent file here") } else if !find.is_empty() { (format!("Nothing matches \"{find}\""), "Try fewer letters, or another category.") } else if any { ("Nothing here right now".into(), "Drop a link or a torrent file here to add it.") } else { ("Ready when you are".into(), "Drop a link or a torrent file here, or press Ctrl+N.") };
        let (mid, cx) = ((z.top + z.bottom) / 2, (z.left + z.right) / 2); let center = DT_SINGLELINE | DT_CENTER | DT_VCENTER | DT_NOPREFIX | DT_END_ELLIPSIS; if a.is_empty() { let (g, wd) = (s(20), text_width(b, Face::Normal)); let x = cx - (wd + g + s(10)) / 2; glyph(dc, "all", x, mid - g / 2, g, p.sub); text(dc, b, rect(x + g + s(10), mid - s(14), z.right, mid + s(14)), p.sub, Face::Normal, LINE); return; }
        let g = s(34); if z.bottom - z.top > s(130) { glyph(dc, if !find.is_empty() && !over { "search" } else { "all" }, cx - g / 2, mid - s(58), g, if over { p.accent } else { p.sub }); } text(dc, &a, rect(z.left + s(10), mid - s(16), z.right - s(10), mid + s(10)), p.text, Face::Big, center); text(dc, b, rect(z.left + s(10), mid + s(12), z.right - s(10), mid + s(34)), p.sub, Face::Normal, center);
    }

    // ---- what happens over time ---------------------------------------------------------------
    /// Called with every look at the engine: remembers the speed once a second and keeps bars moving.
    pub(super) fn m_pulse(&self, active: usize, speed: f64) {
        let m = &self.m; m.now.set((active, speed)); let secs = m.when.get().map_or(1, |t| (t.elapsed().as_millis() + 40) / 1000); if secs > 0 { m.when.set(Some(Instant::now())); let mut v = m.speeds.borrow_mut(); let was = v.iter().any(|x| *x > 0.0); if v.is_empty() { v.extend([0.0; SLOTS]); } for _ in 1..secs.min(SLOTS as u128) { v.push_back(0.0); } v.push_back(speed); while v.len() > SLOTS { v.pop_front(); } if m.on.get() && (was || speed > 0.0) { if let Some(q) = m.parts.borrow().iter().find(|q| q.style == Style::Meter) { unsafe { InvalidateRect(self.hwnd.get(), &q.rect(), 0); } } } }
        if !m.on.get() { return; } self.m_refresh(); let live = self.rows.borrow().iter().any(|r| r.status == Status::Downloading); { let rows = self.rows.borrow(); m.glides.borrow_mut().retain(|id, _| rows.iter().any(|r| r.status == Status::Downloading && r.item.id == *id)); } if live && animations() && unsafe { IsWindowVisible(self.hwnd.get()) } != 0 { unsafe { SetTimer(self.hwnd.get(), 2, 15, None); } }
    }
    /// One frame of the moving cards.
    pub(super) fn m_frame(&self) {
        let (h, l) = (self.hwnd.get(), self.m.cards.get()); let wd = client(l).right; let mut live = false; if self.m.on.get() && unsafe { IsWindowVisible(h) != 0 && IsIconic(h) == 0 } { let first = send(l, LVM_GETTOPINDEX, 0, 0) as usize; let last = first + send(l, LVM_GETCOUNTPERPAGE, 0, 0) as usize + 1; let rows = self.rows.borrow();
            for (i, r) in rows.iter().enumerate().filter(|r| r.1.status == Status::Downloading) {
                live = true; if r.part < 0.0 { continue; } let mut all = self.m.glides.borrow_mut(); let g = all.entry(r.item.id.clone()).or_default(); let was = g.value(); if !g.step(r.part, wd, 0.35) || i < first || i > last { continue; }
                let mut q = self.m_item(i as i32); let c = grow(self.m_card(&q)[0], -1, -1); let x = |v: f64| c.left + ((c.right - c.left) as f64 * v.clamp(0.0, 1.0)) as i32; (q.left, q.right) = (x(was.min(g.value())) - 2, x(was.max(g.value())) + 3); unsafe { InvalidateRect(l, &q, 0); }   // only the strip that moved
            } } if !live { unsafe { KillTimer(h, 2); } }
    }
    /// Shows whether something is being dragged over the window.
    pub fn m_drag(&self, on: bool) { self.m_over(on); }
    pub(super) fn m_over(&self, on: bool) { if self.m.on.get() && self.m.over.replace(on) != on { unsafe { InvalidateRect(self.m.cards.get(), null(), 0); } } }

    // ---- mouse and menus ----------------------------------------------------------------------
    fn m_point(&self, act: Act) { let old = self.m.hot.replace(act); if old == act { return; } let mut hint = (rect(0, 0, 0, 0), String::new()); for q in self.m.parts.borrow().iter() { if q.act != Act::None && (q.act == act || q.act == old) { unsafe { InvalidateRect(self.hwnd.get(), &q.rect(), 0); } if q.act == act && (matches!(q.style, Style::Icon | Style::Switch) || q.style == Style::Nav && q.at[2] - q.at[0] < s(60)) { hint = (q.rect(), q.text.clone()); } } } self.m_hint(1, hint.0, &hint.1); }
    /// Mouse messages of the main window. None leaves one to Windows.
    pub(super) fn m_mouse(self: &Rc<Self>, m: u32, wp: WPARAM, l: LPARAM) -> Option<LRESULT> {
        let h = self.hwnd.get(); let (x, y) = ((l & 0xffff) as i16 as i32, (l >> 16) as i16 as i32);
        match m {
            WM_MOUSEMOVE => { self.m_point(self.m_hit(x, y)); unsafe { let mut t = TRACKMOUSEEVENT { cbSize: size_of::<TRACKMOUSEEVENT>() as u32, dwFlags: TME_LEAVE, hwndTrack: h, dwHoverTime: 0 }; TrackMouseEvent(&mut t); } } WM_MOUSELEAVE => self.m_point(Act::None),
            WM_LBUTTONDOWN | WM_LBUTTONDBLCLK => { let a = self.m_hit(x, y); if a == Act::None { unsafe { SetFocus(self.list.get()); } return Some(0); } self.m.down.set(a); unsafe { SetCapture(h); } self.m_flash(a); }
            WM_LBUTTONUP => { let a = self.m.down.replace(Act::None); if a == Act::None { return Some(0); } unsafe { ReleaseCapture(); } self.m_flash(a); if self.m_hit(x, y) == a { self.m_do(a); } }
            WM_CAPTURECHANGED => { let a = self.m.down.replace(Act::None); self.m_flash(a); }
            WM_MOUSEWHEEL => { let mut p = POINT { x, y }; unsafe { ScreenToClient(h, &mut p); } if p.x >= self.m_side(&client(h)) { return Some(send(self.m.cards.get(), m, wp, l)); } let (t, b) = self.m.nav.get(); let most = (self.m.tall.get() - (b - t)).max(0); let to = (self.m.scroll.get() - (wp >> 16) as i16 as i32 * s(72) / 120).clamp(0, most); if self.m.scroll.replace(to) != to { self.m_refresh(); unsafe { InvalidateRect(h, &rect(0, t, self.m_side(&client(h)), b), 0); } self.m_point(self.m_hit(p.x, p.y)); } }
            _ => return None,
        } Some(0)
    }
    /// After categories or queues changed: stays on the same one by name, or goes back to all downloads.
    pub(super) fn m_moved(&self, cats: &[String], qs: &[String]) {
        let v = self.m.view.get(); let (kind, i) = (v >> 16, (v & 0xffff) as usize); if i == 0xffff || kind == TORRENTS { return; } let (old, new) = if kind == 3 { (qs, self.qs.borrow()) } else { (cats, self.cats.borrow()) };
        self.m.view.set(match old.get(i).and_then(|n| new.iter().position(|x| x == n)) { Some(k) => kind << 16 | k as isize, None if kind == 3 => 0xffff, None => kind << 16 | 0xffff });
    }
    fn m_flash(&self, a: Act) { for q in self.m.parts.borrow().iter().filter(|q| a != Act::None && q.act == a) { unsafe { InvalidateRect(self.hwnd.get(), &q.rect(), 0); } } }
    fn m_under(&self, a: Act) -> POINT { let r = self.spot(a).unwrap_or(rect(s(12), s(18), s(48), s(54))); let mut p = POINT { x: r.left, y: r.bottom + s(4) }; unsafe { ClientToScreen(self.hwnd.get(), &mut p); } p }
    /// The menu that holds everything the classic menu bar does.
    pub fn open_menu(&self) { self.popup(self.m.burger.get(), self.m_under(Act::Menu)); }
    pub fn show_view(&self, v: isize) { if self.m.view.replace(v) != v { self.select(|_| false); send(self.m.cards.get(), LVM_ENSUREVISIBLE, 0, 0); } self.pull(); }
    fn m_do(self: &Rc<Self>, a: Act) {
        let v = self.m.view.get(); let c = self.eng.cfg();
        match a {
            Act::None => {} Act::Menu => self.open_menu(), Act::Adds => self.popup(self.m.adds.get(), self.m_under(a)), Act::Sort => self.popup(self.m.sorts.get(), self.m_under(a)), Act::More => { let p = self.m_under(a); self.popup(self.ctx.get(), p); } Act::Side => self.command(SIDE), Act::Cmd(id) => self.command(id),
            Act::View(x) => self.show_view(if x >> 16 == 0 && v >> 16 != 3 && v >> 16 != TORRENTS { v >> 16 << 16 | x } else { x }), Act::Kind(k) => self.show_view(k << 16 | v & 0xffff), Act::Clear => { unsafe { SetWindowTextW(self.search.get(), w("").as_ptr()); SetFocus(self.search.get()); } }
            Act::CapOn if c.limit_on || c.speed_limit > 0 => { self.eng.configure(|c| c.limit_on = !c.limit_on); self.pull(); }
            Act::Cap | Act::CapOn => { let h = self.hwnd.get(); if let Some(t) = tools::prompt(h, "Speed limit", "Limit in KB/s for all downloads together (0 for none)", &if c.speed_limit > 0 { c.speed_limit / 1024 } else { 500 }.to_string()) { match t.parse::<i64>() { Ok(n) if (0..100_000_000).contains(&n) => self.eng.configure(|c| { c.speed_limit = n * 1024; c.limit_on = n > 0; }), _ => dialogs::say(h, "Speed limit", "Enter a number, such as 500.") } } self.pull(); }
        }
    }
    pub(super) fn sort_by(&self, i: i32) { if let Some(o) = SORTS.get(i as usize) { self.sort.set((o.1, o.2)); self.pull(); } }
    pub(super) fn sorted(&self) -> i32 { SORTS.iter().position(|o| (o.1, o.2) == self.sort.get()).map_or(-1, |i| i as i32) }

    fn m_find(&self, x: i32, y: i32) -> Spot { let mut i: LVHITTESTINFO = unsafe { zeroed() }; i.pt = POINT { x: x.min(self.m_column() - 1), y }; let n = send(self.m.cards.get(), LVM_SUBITEMHITTEST, 0, &mut i as *mut _ as isize) as i32; if n < 0 { return Spot::None; } let [_, go, more] = self.m_card(&self.m_item(n)); if has(&go, x, y) { Spot::Go(n) } else if has(&more, x, y) { Spot::More(n) } else { Spot::Row(n) } }
    /// Where a card's buttons are, for the window tests.
    pub fn card_buttons(&self, n: i32) -> (RECT, RECT) { let [_, a, b] = self.m_card(&self.m_item(n)); (a, b) }
    fn m_aim(&self, to: Spot) {
        let old = self.m.spot.replace(to); if old == to { return; } let l = self.m.cards.get(); for n in [old.row(), to.row()] { if n >= 0 { unsafe { InvalidateRect(l, &self.m_item(n), 0); } } }
        let t = match to { Spot::Go(n) => self.rows.borrow().get(n as usize).map_or("", |x| Self::m_go(&x.item.get()).2), Spot::More(_) => "More", _ => "" }; let r = match to { Spot::Go(n) => self.card_buttons(n).0, Spot::More(n) => self.card_buttons(n).1, _ => rect(0, 0, 0, 0) }; self.m_hint(2, r, t);
    }
    fn m_press(self: &Rc<Self>, at: Spot) {
        let n = at.row() as usize; let Some(i) = self.rows.borrow().get(n).map(|r| r.item.clone()) else { return }; let mine = self.selected().iter().any(|x| Arc::ptr_eq(x, &i)); if !mine || matches!(at, Spot::Go(_)) { self.select(|x| Arc::ptr_eq(x, &i)); }
        match at { Spot::Go(_) => { let id = Self::m_go(&i.get()).0; self.command(id); } Spot::More(k) => { let r = self.card_buttons(k).1; let mut p = POINT { x: r.left, y: r.bottom }; unsafe { ClientToScreen(self.m.cards.get(), &mut p); } self.popup(self.ctx.get(), p); } _ => {} }
    }
}

/// Gives the cards their hover, their buttons, and one column as wide as the list.
unsafe extern "system" fn cards_proc(h: HWND, m: u32, wp: WPARAM, l: LPARAM, _: usize, _: usize) -> LRESULT {
    let Some(a) = app().filter(|a| a.m.cards.get() == h) else { return DefSubclassProc(h, m, wp, l) }; let (x, y) = ((l & 0xffff) as i16 as i32, (l >> 16) as i16 as i32);
    match m {
        WM_MOUSEMOVE => { a.m_aim(a.m_find(x, y)); let mut t = TRACKMOUSEEVENT { cbSize: size_of::<TRACKMOUSEEVENT>() as u32, dwFlags: TME_LEAVE, hwndTrack: h, dwHoverTime: 0 }; TrackMouseEvent(&mut t); if a.m.held.get() != Spot::None { return 0; } }
        WM_MOUSELEAVE => a.m_aim(Spot::None),
        WM_LBUTTONDOWN | WM_LBUTTONDBLCLK => { let at = a.m_find(x, y); if matches!(at, Spot::Go(_) | Spot::More(_)) { a.m.held.set(at); SetFocus(h); SetCapture(h); InvalidateRect(h, &a.m_item(at.row()), 0); return 0; } let far = a.m_column() - 1; if x > far { return DefSubclassProc(h, m, wp, l & !0xffff | far as isize); } }
        WM_LBUTTONUP => { let at = a.m.held.replace(Spot::None); if at != Spot::None { ReleaseCapture(); InvalidateRect(h, &a.m_item(at.row()), 0); if a.m_find(x, y) == at { a.m_press(at); } return 0; } }
        WM_CAPTURECHANGED => { if a.m.held.replace(Spot::None) != Spot::None { InvalidateRect(h, null(), 0); } }
        WM_SIZE => { let r = DefSubclassProc(h, m, wp, l); InvalidateRect(h, null(), 0); return r; }
        WM_PAINT if a.rows.borrow().is_empty() => { let mut ps = zeroed(); let dc = BeginPaint(h, &mut ps); buffered(dc, client(h), |d| a.m_zone(d)); EndPaint(h, &ps); return 0; }   // Windows paints nothing for an empty list
        WM_SETFOCUS | WM_KILLFOCUS => { InvalidateRect(h, null(), 0); }
        WM_VSCROLL | WM_MOUSEWHEEL | WM_KEYDOWN => { let r = DefSubclassProc(h, m, wp, l); let mut p = zeroed(); GetCursorPos(&mut p); if WindowFromPoint(p) == h { ScreenToClient(h, &mut p); a.m_aim(a.m_find(p.x, p.y)); } InvalidateRect(h, null(), 0); return r; }
        WM_NCDESTROY => { RemoveWindowSubclass(h, Some(cards_proc), 3); } _ => {}
    } DefSubclassProc(h, m, wp, l)
}
