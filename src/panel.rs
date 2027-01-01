//! The panel under the list that shows the files of the selected torrent. Ticks count at once, without an OK button.
use super::*;
use crate::tree::Content;
use windows_sys::Win32::UI::Input::KeyboardAndMouse::GetDoubleClickTime;

pub const PFILES: i32 = 54; const BAR: i32 = 34; const GRIP: i32 = 5; const LEAST: i32 = 130; const APPLIED: u32 = WM_APP + 1; const APPLY: usize = 1; pub(super) const SETTLE: usize = 3;
/// What the bar at the top offers.
#[derive(Clone, Copy, PartialEq, Default, Debug)] pub enum Key { #[default] None, All, Nothing, Close }
pub struct Panel { hwnd: Cell<HWND>, pub list: Cell<HWND>, pub item: RefCell<Option<Arc<Item>>>, pub all: Content, /** Ticks that haven't reached the download yet. */ fresh: Cell<bool>, /** They are on their way. */ busy: Cell<bool>, /** A new selection waits until it is clear that no double-click is going on. */ wait: Cell<bool>, hot: Cell<Key>, held: Cell<Key>, pull: Cell<Option<i32>>, /** How the download was when this was last brought up to date. */ was: RefCell<(i64, String, Option<Status>)>, pub note: RefCell<String> }
impl Default for Panel { fn default() -> Panel { Panel { hwnd: Cell::new(null_mut()), list: Cell::new(null_mut()), item: RefCell::default(), all: Content::default(), fresh: Cell::new(false), busy: Cell::new(false), wait: Cell::new(false), hot: Cell::default(), held: Cell::default(), pull: Cell::new(None), was: RefCell::default(), note: RefCell::default() } } }

impl App {
    pub(super) unsafe fn p_build(&self) {
        let n = w("PDMPanel"); let mut k: WNDCLASSW = zeroed(); k.lpfnWndProc = Some(proc); k.hInstance = module(); k.lpszClassName = n.as_ptr(); k.hCursor = LoadCursorW(null_mut(), IDC_ARROW); RegisterClassW(&k);
        let h = CreateWindowExW(0, n.as_ptr(), w("Torrent files").as_ptr(), WS_CHILD | WS_CLIPCHILDREN | WS_CLIPSIBLINGS, 0, 0, 10, 10, self.hwnd.get(), null_mut(), module(), null()); self.panel.hwnd.set(h); self.panel.list.set(make_list(h, PFILES, &[("File", 400, false), ("Size", 90, true), ("Progress", 110, false), ("Remaining", 100, true)], false, true));
    }
    pub(super) fn p_skin(&self) { skin_list(self.panel.list.get()); unsafe { InvalidateRect(self.panel.hwnd.get(), null(), 1); } }
    pub fn panel_window(&self) -> HWND { self.panel.hwnd.get() }
    /// Divides the room of the list between the list and the panel. Returns what is left for the list.
    pub(super) fn p_arrange(&self, r: RECT, inset: (i32, i32)) -> RECT {
        let h = self.panel.hwnd.get(); if h.is_null() { return r; } let room = r.bottom - r.top - s(110); let on = self.panel.item.borrow().is_some() && room >= s(LEAST); unsafe { if !on { ShowWindow(h, SW_HIDE); return r; }
            let y = r.bottom - s(self.panel.pull.get().unwrap_or(self.eng.cfg().files_height)).clamp(s(LEAST), room); MoveWindow(h, r.left + inset.0, y, (r.right - r.left - inset.0 - inset.1).max(0), r.bottom - y, 1); ShowWindow(h, SW_SHOWNA); rect(r.left, r.top, r.right, y - if self.m.on.get() { s(8) } else { s(1) }) }
    }
    /// The selection may have changed. Opening and closing move the list, so they wait as long as a second click could still follow.
    pub(super) fn p_look(&self, moved: bool) {
        let p = &self.panel; if p.hwnd.get().is_null() || self.quitting.get() { return; } let want = self.p_want(); let same = match (&*p.item.borrow(), &want) { (None, None) => true, (Some(a), Some(b)) => Arc::ptr_eq(a, b), _ => false }; let h = self.hwnd.get();
        if same { if p.wait.replace(false) { unsafe { KillTimer(h, SETTLE); } } return self.p_pull(); } if p.item.borrow().is_some() && want.is_some() { return self.p_set(want); }
        if moved || !p.wait.get() { p.wait.set(true); unsafe { SetTimer(h, SETTLE, GetDoubleClickTime() + 30, None); } }
    }
    fn p_want(&self) -> Option<Arc<Item>> { if !self.eng.cfg().files_panel { return None; } let mut v = self.selected(); if v.len() == 1 && v[0].get().kind == "torrent" { v.pop() } else { None } }
    pub(super) fn p_settle(&self) { unsafe { KillTimer(self.hwnd.get(), SETTLE); } self.panel.wait.set(false); self.p_set(self.p_want()); }
    fn p_set(&self, i: Option<Arc<Item>>) {
        let p = &self.panel; self.p_flush(); if p.wait.replace(false) { unsafe { KillTimer(self.hwnd.get(), SETTLE); } } let shown = p.item.borrow().is_some(); let show = i.is_some(); p.all.clear(); p.note.borrow_mut().clear(); *p.was.borrow_mut() = Default::default(); *p.item.borrow_mut() = i; let l = p.list.get(); send(l, LVM_SETITEMCOUNT, 0, 0);
        if shown != show { self.arrange(); let l = self.list.get(); let k = send(l, LVM_GETNEXTITEM, usize::MAX, LVNI_SELECTED as isize); if k >= 0 { send(l, LVM_ENSUREVISIBLE, k as usize, 0); } } self.p_pull();
    }
    pub(super) fn p_pull(&self) {
        let p = &self.panel; let Some(i) = p.item.borrow().clone() else { return }; let now = { let d = i.get(); (d.done(), d.skip.clone(), Some(d.status)) }; if p.all.ready() && *p.was.borrow() == now { return; }
        if p.all.pull(&self.eng, &i, p.list.get(), !p.fresh.get() && !p.busy.get()) { *p.was.borrow_mut() = now; } unsafe { InvalidateRect(p.hwnd.get(), null(), 0); InvalidateRect(p.list.get(), null(), 0); }
    }
    /// A tick changed. What the user does in quick succession is applied together.
    fn p_ticked(&self) { let p = &self.panel; p.fresh.set(true); p.note.borrow_mut().clear(); unsafe { SetTimer(p.hwnd.get(), APPLY, 700, None); InvalidateRect(p.hwnd.get(), null(), 0); InvalidateRect(p.list.get(), null(), 0); } }
    /// Takes the ticks that still wait, if they make sense.
    fn p_take(&self) -> Option<(Arc<Item>, std::collections::HashSet<usize>)> {
        let p = &self.panel; unsafe { KillTimer(p.hwnd.get(), APPLY); } if !p.fresh.replace(false) { return None; } let i = p.item.borrow().clone()?; if !self.eng.items().iter().any(|x| Arc::ptr_eq(x, &i)) { return None; } if p.all.total().0 == 0 { *p.note.borrow_mut() = "One file has to stay ticked.".into(); *p.was.borrow_mut() = Default::default(); self.p_pull(); return None; } Some((i, p.all.skip()))
    }
    fn p_apply(&self) {
        let p = &self.panel; if p.busy.get() { unsafe { SetTimer(p.hwnd.get(), APPLY, 300, None); } return; } let Some((i, skip)) = self.p_take() else { return }; p.busy.set(true); let (h, eng) = (p.hwnd.get() as usize, self.eng.clone());
        let go = move || { let r = tools::choose(&eng, &i, &skip); let b = Box::into_raw(Box::new(r)); unsafe { if PostMessageW(h as HWND, APPLIED, 0, b as isize) == 0 { drop(Box::from_raw(b)); } } };   // moving files can take a while
        if std::thread::Builder::new().stack_size(1 << 20).spawn(go).is_err() { p.busy.set(false); }
    }
    /// Applies waiting ticks without the delay, before something else is shown or PDM exits.
    pub(super) fn p_flush(&self) { if let Some((i, skip)) = self.p_take() { if self.quitting.get() { let _ = self.eng.choose_files(&i, &skip); return; } let eng = self.eng.clone(); let _ = std::thread::Builder::new().stack_size(1 << 20).spawn(move || { let _ = tools::choose(&eng, &i, &skip); }); } }
    fn p_applied(&self, r: Result<(), String>) { let p = &self.panel; p.busy.set(false); *p.was.borrow_mut() = Default::default(); self.pull(); self.p_pull(); if let Err(e) = r { dialogs::say(self.hwnd.get(), "Torrent files", &e); } }

    fn p_keys(&self) -> [(Key, RECT, &'static str); 3] { let r = client(self.panel.hwnd.get()); let (t, b) = (s(GRIP), s(BAR) - s(3)); let (a, c) = (s(20) + text_width("Tick all", Face::Normal), s(20) + text_width("Tick none", Face::Normal)); let x = s(6); [(Key::All, rect(x, t, x + a, b), "Tick all"), (Key::Nothing, rect(x + a + s(4), t, x + a + s(4) + c, b), "Tick none"), (Key::Close, rect(r.right - s(34), t, r.right - s(6), b), "")] }
    /// Where a button of the panel is, for the tests.
    pub fn panel_key(&self, k: Key) -> RECT { self.p_keys().into_iter().find(|x| x.0 == k).map_or(rect(0, 0, 0, 0), |x| x.1) }
    fn p_at(&self, l: LPARAM) -> Key { let (x, y) = ((l & 0xffff) as i16 as i32, (l >> 16 & 0xffff) as i16 as i32); self.p_keys().iter().find(|k| x >= k.1.left && x < k.1.right && y >= k.1.top && y < k.1.bottom).map_or(Key::None, |k| k.0) }
    fn p_paint(&self, dc: HDC) {
        let (q, p, r) = (&self.panel, pal(), client(self.panel.hwnd.get())); let card = if modern() { p.field } else { p.panel }; if modern() { let k = modern::skin(&p); fill(dc, r, k.sheet); round(dc, r, s(8), card, k.edge); } else { fill(dc, r, card); fill(dc, rect(0, 0, r.right, 1), p.line); }
        let m = (r.left + r.right) / 2; fill(dc, rect(m - s(14), s(2), m + s(14), s(4)), blend(card, p.sub, 0.5)); let keys = self.p_keys();
        for (k, b, t) in &keys { let on = q.hot.get() == *k && (q.held.get() == Key::None || q.held.get() == *k); let back = if on { if q.held.get() == *k { p.sel } else { p.hover } } else { card }; if on { if modern() { round(dc, *b, s(6), back, back); } else { fill(dc, *b, back); } } if *k == Key::Close { let z = s(14); glyph(dc, "x", (b.left + b.right - z) / 2, (b.top + b.bottom - z) / 2, z, p.sub); } else { text(dc, t, *b, p.text, Face::Normal, DT_SINGLELINE | DT_CENTER | DT_VCENTER); } }
        let note = q.note.borrow(); let t = if !note.is_empty() { note.clone() } else if q.all.ready() { q.all.total().1 } else { "The list of files hasn't arrived yet.".into() }; text(dc, &t, rect(keys[1].1.right + s(12), keys[1].1.top, keys[2].1.left - s(8), keys[1].1.bottom), if note.is_empty() { p.sub } else { p.bad }, Face::Normal, LINE);
    }
    fn p_do(self: &Rc<Self>, k: Key) { match k { Key::None => {} Key::Close => self.command(PANEL), _ if !self.panel.all.ready() => {} _ => { self.panel.all.fill(k == Key::All); self.p_ticked(); } } }
}

unsafe extern "system" fn proc(h: HWND, m: u32, wp: WPARAM, l: LPARAM) -> LRESULT {
    let Some(a) = app().filter(|a| a.panel.hwnd.get() == h) else { return DefWindowProcW(h, m, wp, l) }; let p = &a.panel; let hot = |k: Key| if p.hot.replace(k) != k { InvalidateRect(h, &rect(0, 0, client(h).right, s(BAR)), 0); };
    match m {
        WM_ERASEBKGND => return 1,
        WM_PAINT => { let mut ps = zeroed(); let dc = BeginPaint(h, &mut ps); buffered(dc, client(h), |d| a.p_paint(d)); EndPaint(h, &ps); return 0; }
        WM_SIZE => { let r = client(h); let e = if a.m.on.get() { s(6) } else { 0 }; let l = p.list.get(); let wide = (r.right - 2 * e).max(0); MoveWindow(l, e, s(BAR), wide, (r.bottom - s(BAR) - e).max(0), 1); let rest: i32 = (1..4).map(|i| send(l, LVM_GETCOLUMNWIDTH, i, 0) as i32).sum(); send(l, LVM_SETCOLUMNWIDTH, 0, (wide - rest - GetSystemMetrics(SM_CXVSCROLL)).max(s(120)) as isize);   // with room for a scroll bar, which comes and goes
            InvalidateRect(h, null(), 0); return 0; }
        WM_SETCURSOR if wp as HWND == h => { let mut q = zeroed(); GetCursorPos(&mut q); ScreenToClient(h, &mut q); if q.y < s(GRIP) || p.pull.get().is_some() { SetCursor(LoadCursorW(null_mut(), IDC_SIZENS)); return 1; } }
        WM_LBUTTONDOWN => { let k = a.p_at(l); SetCapture(h); if k != Key::None { p.held.set(k); InvalidateRect(h, null(), 0); } else if ((l >> 16 & 0xffff) as i16 as i32) < s(GRIP) { p.pull.set(Some(a.eng.cfg().files_height)); } return 0; }
        WM_MOUSEMOVE => {
            if p.pull.get().is_some() { let tall = client(h).bottom - (l >> 16 & 0xffff) as i16 as i32; p.pull.set(Some((tall * 96 / s(96)).clamp(LEAST, 4000))); a.arrange(); return 0; }
            let mut t = TRACKMOUSEEVENT { cbSize: size_of::<TRACKMOUSEEVENT>() as u32, dwFlags: TME_LEAVE, hwndTrack: h, dwHoverTime: 0 }; TrackMouseEvent(&mut t); hot(a.p_at(l)); return 0;
        }
        WM_MOUSELEAVE => { hot(Key::None); return 0; }
        WM_LBUTTONUP => { let (k, was) = (a.p_at(l), p.held.replace(Key::None)); let size = p.pull.get().map(|_| client(h).bottom * 96 / s(96)); ReleaseCapture(); if let Some(z) = size { a.eng.configure(|c| c.files_height = z); } InvalidateRect(h, null(), 0); if k == was { a.p_do(k); } return 0; }
        WM_CAPTURECHANGED => { p.pull.set(None); p.held.set(Key::None); return 0; }
        WM_TIMER if wp == APPLY => { a.p_apply(); return 0; }
        APPLIED => { a.p_applied(*Box::from_raw(l as *mut Result<(), String>)); return 0; }
        WM_NOTIFY if (*(l as *const NMHDR)).hwndFrom == p.list.get() => { if let Some(r) = list_notify(l, &p.all) { return r; } if p.all.input(l) { a.p_ticked(); } return 0; }
        _ => {}
    }
    DefWindowProcW(h, m, wp, l)
}
