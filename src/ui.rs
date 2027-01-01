//! Theme, drawing helpers, icons, and the small form toolkit the windows are built with.
use crate::sys::{from_w, w};
use std::{cell::{Cell, OnceCell, RefCell}, collections::HashMap, ffi::c_void, mem::zeroed, ptr::{null, null_mut}, rc::{Rc, Weak}, sync::atomic::{AtomicI32, Ordering::Relaxed}};
use windows_sys::{core::GUID, Win32::{Foundation::*, Graphics::{Dwm::{DwmGetWindowAttribute, DwmSetWindowAttribute}, Gdi::*, GdiPlus::*}, Storage::FileSystem::{FILE_ATTRIBUTE_DIRECTORY, FILE_ATTRIBUTE_NORMAL}, System::{Com::{CoCreateInstance, CLSCTX_INPROC_SERVER}, LibraryLoader::*, Registry::*}, UI::{Controls::*, HiDpi::GetDpiForSystem, Input::KeyboardAndMouse::*, Shell::*, WindowsAndMessaging::*}}};

const SS_NOPREFIX: u32 = 0x80; const SS_CENTERIMAGE: u32 = 0x200; const SS_ENDELLIPSIS: u32 = 0x4000; const SS_OWNERDRAW: u32 = 0xD;

// ---- scale and fonts --------------------------------------------------------------------------
static DPI: AtomicI32 = AtomicI32::new(96);
pub fn s(v: i32) -> i32 { (v * DPI.load(Relaxed) + 48) / 96 }
#[derive(Clone, Copy)] pub enum Face { Normal, Bold, Big, /** For the modern look. */ Name, Title, Small }
thread_local! { static FONTS: OnceCell<[HFONT; 6]> = const { OnceCell::new() }; static PAL: Cell<Pal> = const { Cell::new(LIGHT) }; static MODERN: Cell<bool> = const { Cell::new(false) }; static ICONS: RefCell<HashMap<(String, bool), HICON>> = RefCell::default(); static FORMS: RefCell<Vec<Weak<Form>>> = const { RefCell::new(vec![]) }; }
pub fn font(f: Face) -> HFONT {
    FONTS.with(|c| c.get_or_init(|| [(9, 400), (9, 600), (12, 400), (10, 600), (17, 600), (8, 400)].map(|(pt, wt)| unsafe { CreateFontW(-(pt * DPI.load(Relaxed) + 36) / 72, 0, 0, 0, wt, 0, 0, 0, DEFAULT_CHARSET as u32, 0, 0, CLEARTYPE_QUALITY as u32, 0, w("Segoe UI").as_ptr()) }))[f as usize])
}

// ---- colours ----------------------------------------------------------------------------------
#[derive(Clone, Copy)]
pub struct Pal { /** Colours of our own, so the title bar gets them too. */ pub own: bool, pub dark: bool, pub bg: u32, pub panel: u32, pub field: u32, pub text: u32, pub sub: u32, pub line: u32, pub accent: u32, pub accent_text: u32, pub sel: u32, pub hover: u32, pub good: u32, pub bad: u32, pub warn: u32 }
const fn c(x: u32) -> u32 { (x & 255) << 16 | x & 0xff00 | x >> 16 }
const DARK: Pal = Pal { own: false, dark: true, bg: c(0x202124), panel: c(0x2B2D31), field: c(0x1A1B1E), text: c(0xE8EAED), sub: c(0xA0A6AE), line: c(0x43464C), accent: c(0x4C9FE8), accent_text: c(0x0B1620), sel: c(0x264B6E), hover: c(0x383B41), good: c(0x5CC98A), bad: c(0xF28B82), warn: c(0xF2B65A) };
const LIGHT: Pal = Pal { own: false, dark: false, bg: c(0xF5F6F8), panel: c(0xFFFFFF), field: c(0xFFFFFF), text: c(0x1D1F23), sub: c(0x5C636E), line: c(0xCBD0D8), accent: c(0x1769B5), accent_text: c(0xFFFFFF), sel: c(0xCCE4F9), hover: c(0xE4EBF3), good: c(0x187F45), bad: c(0xC0362C), warn: c(0xA8650A) };
/// Every theme by name. "System" follows Windows and isn't listed.
pub const THEMES: [(&str, Pal); 9] = [("Light", LIGHT), ("Dark", DARK),
    ("AMOLED", Pal { own: true, dark: true, bg: c(0x000000), panel: c(0x000000), field: c(0x000000), text: c(0xF2F2F2), sub: c(0xA3A3A3), line: c(0x303030), accent: c(0x4C9FE8), accent_text: c(0x04101C), sel: c(0x14395C), hover: c(0x1E1E1E), good: c(0x4FD08A), bad: c(0xFF8A80), warn: c(0xFFB84D) }),   // Pure black, for OLED screens: black pixels are switched off.
    ("Mocha", Pal { own: true, dark: true, bg: c(0x2A211C), panel: c(0x352A24), field: c(0x221A16), text: c(0xF3E9E0), sub: c(0xBFA999), line: c(0x55453B), accent: c(0xD9A06B), accent_text: c(0x24160C), sel: c(0x5C4331), hover: c(0x44362D), good: c(0x8FC98A), bad: c(0xF0948A), warn: c(0xF0C070) }),
    ("Cappuccino", Pal { own: true, dark: false, bg: c(0xF3EAE0), panel: c(0xFBF6F0), field: c(0xFFFCF8), text: c(0x3A2A20), sub: c(0x745E50), line: c(0xD9C8B8), accent: c(0x8A5A35), accent_text: c(0xFFFFFF), sel: c(0xEAD5BF), hover: c(0xEFE2D4), good: c(0x3F7A3A), bad: c(0xB23A2E), warn: c(0x94590C) }),
    ("Midnight", Pal { own: true, dark: true, bg: c(0x0F1729), panel: c(0x18223A), field: c(0x0B1120), text: c(0xE6ECF8), sub: c(0x9AA9C7), line: c(0x2F3D5C), accent: c(0x7AA2F7), accent_text: c(0x0A1224), sel: c(0x26407A), hover: c(0x22304F), good: c(0x6FD3A0), bad: c(0xF78FA0), warn: c(0xF2BF6B) }),
    ("Forest", Pal { own: true, dark: true, bg: c(0x16211B), panel: c(0x1F2D25), field: c(0x111A15), text: c(0xE6F0E8), sub: c(0x9DB3A3), line: c(0x37493D), accent: c(0x6CC08B), accent_text: c(0x0A1A10), sel: c(0x2B5540), hover: c(0x2A3B31), good: c(0x8BD17C), bad: c(0xF2938A), warn: c(0xE8BE66) }),
    ("Plum", Pal { own: true, dark: true, bg: c(0x221A2B), panel: c(0x2D2338), field: c(0x1B1422), text: c(0xF0E8F7), sub: c(0xB6A5C6), line: c(0x4A3B5A), accent: c(0xC08BEA), accent_text: c(0x1E0F2B), sel: c(0x523A6E), hover: c(0x3A2E48), good: c(0x7FD0A0), bad: c(0xF78DA0), warn: c(0xF0BE70) }),
    ("Rose", Pal { own: true, dark: false, bg: c(0xFBEFF1), panel: c(0xFFF8F9), field: c(0xFFFDFD), text: c(0x3C2229), sub: c(0x7C5A64), line: c(0xE6CBD1), accent: c(0xB23A62), accent_text: c(0xFFFFFF), sel: c(0xF6D3DC), hover: c(0xF6E3E7), good: c(0x2F7D4F), bad: c(0xB3261E), warn: c(0x94590C) }),
];
pub fn theme_names() -> Vec<&'static str> { std::iter::once("System").chain(THEMES.iter().map(|t| t.0)).collect() }
pub fn pal() -> Pal { PAL.get() }
/// Whether the modern look is on: round shapes here, and a different main window.
pub fn modern() -> bool { MODERN.get() }
pub fn set_modern(on: bool) { if MODERN.replace(on) != on { for f in forms() { f.skin(); } } }
pub fn blend(a: u32, b: u32, t: f32) -> u32 { let m = |s: u32| { let (x, y) = ((a >> s & 255) as f32, (b >> s & 255) as f32); ((x + (y - x) * t) as u32) << s }; m(0) | m(8) | m(16) }
fn system_dark() -> bool { unsafe { let (mut v, mut n) = (1u32, 4u32); RegGetValueW(HKEY_CURRENT_USER, w(r"Software\Microsoft\Windows\CurrentVersion\Themes\Personalize").as_ptr(), w("AppsUseLightTheme").as_ptr(), RRF_RT_REG_DWORD, null_mut(), &mut v as *mut u32 as *mut c_void, &mut n) == 0 && v == 0 } }
pub fn set_theme(mode: &str) {
    let p = THEMES.iter().find(|t| t.0 == mode).map_or_else(|| if system_dark() { DARK } else { LIGHT }, |t| t.1); let dark = p.dark; PAL.set(p);
    unsafe {   // the same switch File Explorer uses for dark menus and scrollbars
        let u = GetModuleHandleW(w("uxtheme.dll").as_ptr()); if !u.is_null() { if let Some(f) = GetProcAddress(u, 135 as *const u8) { let f: extern "system" fn(i32) -> i32 = std::mem::transmute(f); f(if dark { 2 } else { 3 }); } if let Some(f) = GetProcAddress(u, 136 as *const u8) { let f: extern "system" fn() = std::mem::transmute(f); f(); } }
    }
    for f in forms() { f.skin(); }
}
pub fn title_bar(h: HWND) { let p = pal(); let d = p.dark as i32; const NORMAL: u32 = 0xffff_ffff; unsafe { DwmSetWindowAttribute(h, 20, &d as *const i32 as *const c_void, 4); for (a, v) in [(35, p.bg), (36, p.text), (34, if modern() { blend(p.bg, p.line, 0.6) } else { p.line })] { let v = if p.own || modern() { v } else { NORMAL }; DwmSetWindowAttribute(h, a, &v as *const u32 as *const c_void, 4); } } }
pub fn theme(h: HWND, dark: &str, light: &str) { unsafe { SetWindowTheme(h, w(if pal().dark { dark } else { light }).as_ptr(), null()); } }
pub fn skin_list(h: HWND) { unsafe { let p = pal(); theme(h, "DarkMode_Explorer", "Explorer"); theme(SendMessageW(h, LVM_GETHEADER, 0, 0) as HWND, "DarkMode_ItemsView", "ItemsView"); SendMessageW(h, LVM_SETBKCOLOR, 0, p.field as isize); SendMessageW(h, LVM_SETTEXTBKCOLOR, 0, p.field as isize); SendMessageW(h, LVM_SETTEXTCOLOR, 0, p.text as isize); } }

pub fn init() -> bool {
    unsafe {
        DPI.store(GetDpiForSystem() as i32, Relaxed); LoadLibraryExW(w("uxtheme.dll").as_ptr(), null_mut(), LOAD_LIBRARY_SEARCH_SYSTEM32); let i = INITCOMMONCONTROLSEX { dwSize: size_of::<INITCOMMONCONTROLSEX>() as u32, dwICC: ICC_LISTVIEW_CLASSES | ICC_TREEVIEW_CLASSES | ICC_BAR_CLASSES | ICC_STANDARD_CLASSES }; InitCommonControlsEx(&i);
        let mut t = 0usize; let g = GdiplusStartupInput { GdiplusVersion: 1, DebugEventCallback: 0, SuppressBackgroundThread: 0, SuppressExternalCodecs: 1 }; if GdiplusStartup(&mut t, &g, null_mut()) != 0 { return false; }
        let mut c: WNDCLASSW = zeroed(); let name = w("PDMForm"); c.lpfnWndProc = Some(form_proc); c.hInstance = module(); c.lpszClassName = name.as_ptr(); c.hCursor = LoadCursorW(null_mut(), IDC_ARROW); c.hIcon = app_icon(true); RegisterClassW(&c) != 0
    }
}
pub fn module() -> HINSTANCE { unsafe { GetModuleHandleW(null()) } }
pub fn app_icon(big: bool) -> HICON { unsafe { let n = GetSystemMetrics(if big { SM_CXICON } else { SM_CXSMICON }); LoadImageW(module(), 1 as *const u16, IMAGE_ICON, n, n, LR_SHARED) as HICON } }

// ---- drawing ----------------------------------------------------------------------------------
pub const LINE: u32 = DT_SINGLELINE | DT_VCENTER | DT_NOPREFIX | DT_END_ELLIPSIS;
pub fn rect(l: i32, t: i32, r: i32, b: i32) -> RECT { RECT { left: l, top: t, right: r, bottom: b } }
pub fn grow(r: RECT, x: i32, y: i32) -> RECT { rect(r.left - x, r.top - y, r.right + x, r.bottom + y) }
pub fn client(h: HWND) -> RECT { unsafe { let mut r = zeroed(); GetClientRect(h, &mut r); r } }
pub fn fill(dc: HDC, r: RECT, c: u32) { unsafe { SetBkColor(dc, c); ExtTextOutW(dc, 0, 0, ETO_OPAQUE, &r, null(), 0, null()); } }
pub fn frame(dc: HDC, r: RECT, c: u32) { fill(dc, rect(r.left, r.top, r.right, r.top + 1), c); fill(dc, rect(r.left, r.bottom - 1, r.right, r.bottom), c); fill(dc, rect(r.left, r.top, r.left + 1, r.bottom), c); fill(dc, rect(r.right - 1, r.top, r.right, r.bottom), c); }
pub fn text(dc: HDC, t: &str, r: RECT, c: u32, f: Face, flags: u32) { unsafe { let o = SelectObject(dc, font(f)); SetBkMode(dc, TRANSPARENT as i32); SetTextColor(dc, c); let mut r = r; let t = w(t); DrawTextW(dc, t.as_ptr(), t.len() as i32 - 1, &mut r, flags); SelectObject(dc, o); } }
pub fn text_width(t: &str, f: Face) -> i32 { unsafe { let dc = GetDC(null_mut()); let o = SelectObject(dc, font(f)); let t = w(t); let mut z = zeroed(); GetTextExtentPoint32W(dc, t.as_ptr(), t.len() as i32 - 1, &mut z); SelectObject(dc, o); ReleaseDC(null_mut(), dc); z.cx } }
/// Fills between two positions that may lie within a pixel, shading the edge pixels in proportion. This is what makes slow bars glide.
pub fn span(dc: HDC, r: RECT, x0: f64, x1: f64, c: u32, back: u32) {
    let (a, b) = (x0.max(r.left as f64), x1.min(r.right as f64)); if b <= a { return; } let (l, h) = (a.ceil() as i32, b.floor() as i32); let px = |x: i32, part: f64| if part > 0.004 { fill(dc, rect(x, r.top, x + 1, r.bottom), blend(back, c, part as f32)); };
    if h < l { return px(h, b - a); } if h > l { fill(dc, rect(l, r.top, h, r.bottom), c); } px(l - 1, l as f64 - a); px(h, b - h as f64);
}
/// Whether the user wants animations at all (Windows Settings, Accessibility).
pub fn animations() -> bool { unsafe { let mut on = 1i32; SystemParametersInfoW(SPI_GETCLIENTAREAANIMATION, 0, &mut on as *mut i32 as *mut c_void, 0); on != 0 } }
/// Paints off screen and copies the result, so nothing flickers.
pub fn buffered(dc: HDC, r: RECT, f: impl FnOnce(HDC)) {
    unsafe { let (x, y) = (r.right - r.left, r.bottom - r.top); if x <= 0 || y <= 0 { return; } let m = CreateCompatibleDC(dc); let b = CreateCompatibleBitmap(dc, x, y); let o = SelectObject(m, b); SetViewportOrgEx(m, -r.left, -r.top, null_mut()); f(m); SetViewportOrgEx(m, 0, 0, null_mut()); BitBlt(dc, r.left, r.top, x, y, m, 0, 0, SRCCOPY); SelectObject(m, o); DeleteObject(b); DeleteDC(m); }
}

// Round shapes. The edge is a second, slightly larger shape underneath, which stays crisp at any scale.
fn smooth(dc: HDC, f: impl FnOnce(*mut GpGraphics)) { unsafe { let mut g = null_mut(); if GdipCreateFromHDC(dc, &mut g) == 0 { GdipSetSmoothingMode(g, SmoothingModeAntiAlias); GdipSetPixelOffsetMode(g, PixelOffsetModeHalf); f(g); GdipDeleteGraphics(g); } } }
fn with_path(r: RECT, rad: i32, outside: bool, f: impl FnOnce(*mut GpPath)) {
    unsafe {
        let (x, y, x1, y1) = (r.left as f32, r.top as f32, r.right as f32, r.bottom as f32); if x1 <= x || y1 <= y { return; } let d = (rad as f32 * 2.0).min(x1 - x).min(y1 - y).max(0.5); let mut p = null_mut(); GdipCreatePath(FillModeAlternate, &mut p); if outside { GdipAddPathRectangle(p, x, y, x1 - x, y1 - y); }
        for (ax, ay, from) in [(x, y, 180.0), (x1 - d, y, 270.0), (x1 - d, y1 - d, 0.0), (x, y1 - d, 90.0)] { GdipAddPathArc(p, ax, ay, d, d, from, 90.0); } GdipClosePathFigure(p); f(p); GdipDeletePath(p);
    }
}
fn paint_path(g: *mut GpGraphics, p: *mut GpPath, argb: u32) { unsafe { let mut b: *mut GpSolidFill = null_mut(); GdipCreateSolidFill(argb, &mut b); GdipFillPath(g, b as *mut GpBrush, p); GdipDeleteBrush(b as *mut GpBrush); } }
/// A filled shape with round corners and a thin edge.
pub fn round(dc: HDC, r: RECT, rad: i32, c: u32, edge: u32) { smooth(dc, |g| if edge == c { with_path(r, rad, false, |p| paint_path(g, p, Pen32::argb(c))); } else { with_path(r, rad, false, |p| paint_path(g, p, Pen32::argb(edge))); with_path(grow(r, -1, -1), rad - 1, false, |p| paint_path(g, p, Pen32::argb(c))); }); }
/// Fills the part of a round shape between two heights, up to a position that may lie within a pixel.
pub fn round_part(dc: HDC, r: RECT, rad: i32, top: i32, bottom: i32, to: f64, c: u32, back: u32) {
    let to = to.min(r.right as f64); let whole = to.floor() as i32; let part = (to - whole as f64) as f32; if to <= r.left as f64 { return; }
    smooth(dc, |g| with_path(r, rad, false, |p| unsafe { GdipSetClipRect(g, r.left as f32, top as f32, (whole - r.left) as f32, (bottom - top) as f32, CombineModeReplace); if whole > r.left { paint_path(g, p, Pen32::argb(c)); } if part > 0.02 { GdipSetClipRect(g, whole as f32, top as f32, 1.0, (bottom - top) as f32, CombineModeReplace); paint_path(g, p, Pen32::argb(blend(back, c, part))); } }));
}
/// Rounds off something square that has already been drawn, and gives it an edge.
pub fn corners(dc: HDC, r: RECT, rad: i32, back: u32, edge: u32) { smooth(dc, |g| { with_path(grow(r, -1, -1), rad - 1, false, |p| unsafe { GdipAddPathRectangle(p, r.left as f32, r.top as f32, (r.right - r.left) as f32, (r.bottom - r.top) as f32); paint_path(g, p, Pen32::argb(edge)); }); with_path(r, rad, true, |p| paint_path(g, p, Pen32::argb(back))); }); }
/// A dashed outline, for a place to drop things.
pub fn dashed(dc: HDC, r: RECT, rad: i32, c: u32) { smooth(dc, |g| with_path(grow(r, -1, -1), rad, false, |p| unsafe { let mut n = null_mut(); GdipCreatePen1(Pen32::argb(c), (s(3) as f32 / 2.0).max(1.0), UnitWorld, &mut n); GdipSetPenDashStyle(n, DashStyleDash); GdipDrawPath(g, n, p); GdipDeletePen(n); })); }
/// A line over a soft fill, oldest value first.
pub fn graph(dc: HDC, r: RECT, v: &[f64], slots: usize, c: u32) {
    let top = v.iter().cloned().fold(1.0, f64::max); if v.len() < 2 { return; } let (x1, y1) = (r.right as f32, r.bottom as f32); let step = (r.right - r.left) as f32 / (slots.max(2) - 1) as f32;
    let mut p: Vec<PointF> = v.iter().enumerate().map(|(i, k)| PointF { X: x1 - (v.len() - 1 - i) as f32 * step, Y: y1 - 1.0 - (*k / top) as f32 * ((r.bottom - r.top) as f32 - 3.0) }).collect(); let (first, last) = (p[0].X, p[p.len() - 1].X);
    smooth(dc, |g| unsafe { let mut n = null_mut(); GdipCreatePen1(Pen32::argb(c), (s(3) as f32 / 2.0).max(1.2), UnitWorld, &mut n); GdipSetPenLineJoin(n, LineJoinRound); GdipDrawLines(g, n, p.as_ptr(), p.len() as i32); GdipDeletePen(n); p.push(PointF { X: last, Y: y1 }); p.push(PointF { X: first, Y: y1 }); let mut b: *mut GpSolidFill = null_mut(); GdipCreateSolidFill(Pen32::argb(c) & 0x00ff_ffff | 0x3000_0000, &mut b); GdipFillPolygon(g, b as *mut GpBrush, p.as_ptr(), p.len() as i32, FillModeAlternate); GdipDeleteBrush(b as *mut GpBrush); });
}
/// A box in the look that is on: square, or with round corners over `back`.
pub fn boxed(dc: HDC, r: RECT, c: u32, edge: u32, back: u32) { if modern() { fill(dc, r, back); round(dc, r, s(6), c, edge); } else { fill(dc, r, c); frame(dc, r, edge); } }

/// A GDI+ surface with a 32-unit grid, for the line icons.
struct Pen32 { g: *mut GpGraphics }
impl Pen32 {
    fn new(g: *mut GpGraphics, x: i32, y: i32, px: i32) -> Pen32 { unsafe { GdipSetSmoothingMode(g, SmoothingModeAntiAlias); GdipTranslateWorldTransform(g, x as f32, y as f32, MatrixOrderPrepend); GdipScaleWorldTransform(g, px as f32 / 32.0, px as f32 / 32.0, MatrixOrderPrepend); } Pen32 { g } }
    fn argb(c: u32) -> u32 { 0xff00_0000 | (c & 255) << 16 | c & 0xff00 | c >> 16 & 255 }
    fn pen(&self, c: u32, f: impl FnOnce(*mut GpPen)) { unsafe { let mut p = null_mut(); GdipCreatePen1(Self::argb(c), 2.4, UnitWorld, &mut p); GdipSetPenLineCap197819(p, LineCapRound, LineCapRound, DashCapRound); GdipSetPenLineJoin(p, LineJoinRound); f(p); GdipDeletePen(p); } }
    fn lines(&self, c: u32, p: &[(f32, f32)]) { let v: Vec<PointF> = p.iter().map(|p| PointF { X: p.0, Y: p.1 }).collect(); self.pen(c, |q| unsafe { GdipDrawLines(self.g, q, v.as_ptr(), v.len() as i32); }); }
    fn ring(&self, c: u32, x: f32, y: f32, d: f32) { self.pen(c, |q| unsafe { GdipDrawEllipse(self.g, q, x, y, d, d); }); }
    fn solid(&self, argb: u32, f: impl FnOnce(*mut GpBrush)) { unsafe { let mut b: *mut GpSolidFill = null_mut(); GdipCreateSolidFill(argb, &mut b); f(b as *mut GpBrush); GdipDeleteBrush(b as *mut GpBrush); } }
    fn poly(&self, c: u32, p: &[(f32, f32)]) { let v: Vec<PointF> = p.iter().map(|p| PointF { X: p.0, Y: p.1 }).collect(); self.solid(Self::argb(c), |b| unsafe { GdipFillPolygon(self.g, b, v.as_ptr(), v.len() as i32, FillModeAlternate); }); }
    fn boxed(&self, argb: u32, x: f32, y: f32, wd: f32, h: f32) { self.solid(argb, |b| unsafe { GdipFillRectangle(self.g, b, x, y, wd, h); }); }
}
fn draw_icon(g: &Pen32, n: &str, on: bool) {
    let p = pal(); let k = |c: u32| if on { c } else { blend(p.sub, p.panel, 0.55) }; let (a, good, bad, t, warn) = (k(p.accent), k(p.good), k(p.bad), k(p.sub), k(p.warn));
    let sq = |c, x, y, d| { g.boxed(Pen32::argb(c), x, y, d, d); g.lines(c, &[(x, y), (x + d, y), (x + d, y + d), (x, y + d), (x, y)]); };
    let bin = || { g.lines(t, &[(6.0, 9.0), (26.0, 9.0)]); g.lines(t, &[(12.0, 9.0), (12.0, 5.0), (20.0, 5.0), (20.0, 9.0)]); g.lines(t, &[(8.0, 9.0), (9.5, 27.0), (22.5, 27.0), (24.0, 9.0)]); }; let rows = || { g.lines(t, &[(4.0, 8.0), (28.0, 8.0)]); g.lines(t, &[(4.0, 15.0), (15.0, 15.0)]); g.lines(t, &[(4.0, 22.0), (13.0, 22.0)]); };
    match n {
        "add" => { g.ring(a, 4.0, 4.0, 24.0); g.lines(a, &[(16.0, 10.0), (16.0, 22.0)]); g.lines(a, &[(10.0, 16.0), (22.0, 16.0)]); }
        "resume" => { let q = [(10.0, 6.0), (26.0, 16.0), (10.0, 26.0), (10.0, 6.0)]; g.poly(good, &q); g.lines(good, &q); } "stop" => sq(bad, 8.0, 8.0, 16.0), "stopall" => { g.lines(bad, &[(5.0, 20.0), (5.0, 5.0), (20.0, 5.0)]); sq(bad, 11.0, 11.0, 15.0); }
        "delete" => { bin(); g.lines(t, &[(13.5, 14.0), (14.0, 22.0)]); g.lines(t, &[(18.5, 14.0), (18.0, 22.0)]); } "clear" => { bin(); g.lines(good, &[(12.0, 18.0), (15.0, 21.0), (20.0, 14.0)]); }
        "options" => for i in 0..3 { let (y, x) = (8.0 + i as f32 * 8.0, if i == 1 { 20.0 } else { 11.0 }); g.lines(t, &[(4.0, y), (28.0, y)]); g.solid(Pen32::argb(p.panel), |b| unsafe { GdipFillEllipse(g.g, b, x - 3.5, y - 3.5, 7.0, 7.0); }); g.ring(a, x - 3.0, y - 3.0, 6.0); },
        "schedule" => { g.ring(warn, 4.0, 4.0, 24.0); g.lines(warn, &[(16.0, 9.0), (16.0, 16.0), (21.0, 19.0)]); } "startq" => { rows(); g.poly(good, &[(18.0, 13.0), (29.0, 20.0), (18.0, 27.0)]); } "stopq" => { rows(); g.boxed(Pen32::argb(bad), 18.0, 15.0, 11.0, 11.0); }
        _ => { let f = match n { "Compressed" => warn, "Documents" => a, "Music" => c(0x9370DB), "Programs" => good, "Video" => bad, "Torrents" => blend(a, good, 0.5), _ => t }; g.poly(f, &[(3.0, 7.0), (12.0, 7.0), (15.0, 10.0), (29.0, 10.0), (29.0, 26.0), (3.0, 26.0)]); g.boxed(0x46ff_ffff, 3.0, 13.0, 26.0, 13.0); }
    }
}
/// One-colour line icons for the modern look.
fn draw_glyph(g: &Pen32, n: &str, k: u32) {
    let l = |p: &[(f32, f32)]| g.lines(k, p); let dot = |x: f32, y: f32, d: f32| g.solid(Pen32::argb(k), |b| unsafe { GdipFillEllipse(g.g, b, x - d / 2.0, y - d / 2.0, d, d); }); let arc = |x: f32, y: f32, d: f32, a: f32, w: f32| g.pen(k, |q| unsafe { GdipDrawArc(g.g, q, x, y, d, d, a, w); });
    let square = |x: f32, y: f32, x1: f32, y1: f32| l(&[(x, y), (x1, y), (x1, y1), (x, y1), (x, y), (x1, y)]); let page = || l(&[(19.0, 4.0), (7.0, 4.0), (7.0, 28.0), (25.0, 28.0), (25.0, 10.0), (19.0, 4.0), (19.0, 10.0), (25.0, 10.0)]);
    match n {
        "menu" => for y in [9.0, 16.0, 23.0] { l(&[(5.0, y), (27.0, y)]); }, "side" => { square(4.0, 6.0, 28.0, 26.0); l(&[(12.0, 6.0), (12.0, 26.0)]); } "plus" => { l(&[(16.0, 6.0), (16.0, 26.0)]); l(&[(6.0, 16.0), (26.0, 16.0)]); } "down" => l(&[(8.0, 12.5), (16.0, 20.5), (24.0, 12.5)]), "right" => l(&[(12.5, 8.0), (20.5, 16.0), (12.5, 24.0)]),
        "search" => { g.ring(k, 5.0, 5.0, 16.0); l(&[(19.0, 19.0), (27.0, 27.0)]); } "x" => { l(&[(8.0, 8.0), (24.0, 24.0)]); l(&[(24.0, 8.0), (8.0, 24.0)]); } "more" => for y in [7.0, 16.0, 25.0] { dot(16.0, y, 4.6); }, "pause" => for x in [11.0, 21.0] { g.boxed(Pen32::argb(k), x - 2.2, 7.0, 4.4, 18.0); }
        "play" => { let q = [(11.0, 7.0), (25.0, 16.0), (11.0, 25.0), (11.0, 7.0), (25.0, 16.0)]; g.poly(k, &q[..3]); l(&q); } "check" => l(&[(6.0, 17.0), (13.0, 24.0), (26.0, 9.0)]), "alert" => { g.ring(k, 4.0, 4.0, 24.0); l(&[(16.0, 10.0), (16.0, 17.0)]); dot(16.0, 22.0, 3.4); }
        "open" => { l(&[(14.0, 7.0), (6.0, 7.0), (6.0, 26.0), (25.0, 26.0), (25.0, 18.0)]); l(&[(19.0, 5.0), (27.0, 5.0), (27.0, 13.0)]); l(&[(27.0, 5.0), (15.0, 17.0)]); } "folder" => l(&[(4.0, 25.0), (4.0, 7.0), (12.0, 7.0), (15.0, 11.0), (28.0, 11.0), (28.0, 25.0), (4.0, 25.0), (4.0, 7.0)]),
        "bin" => { l(&[(5.0, 9.0), (27.0, 9.0)]); l(&[(12.0, 9.0), (12.0, 5.0), (20.0, 5.0), (20.0, 9.0)]); l(&[(8.0, 9.0), (9.5, 27.0), (22.5, 27.0), (24.0, 9.0)]); } "broom" => { l(&[(5.0, 9.0), (21.0, 9.0)]); l(&[(5.0, 16.0), (15.0, 16.0)]); l(&[(5.0, 23.0), (12.0, 23.0)]); l(&[(17.0, 21.0), (21.0, 25.0), (28.0, 16.0)]); }
        "clock" => { g.ring(k, 4.0, 4.0, 24.0); l(&[(16.0, 9.0), (16.0, 16.0), (21.0, 19.0)]); } "sliders" => for (y, x) in [(8.0, 20.0), (16.0, 11.0), (24.0, 20.0)] { l(&[(4.0, y), (x - 3.0, y)]); l(&[(x + 3.0, y), (28.0, y)]); g.ring(k, x - 3.0, y - 3.0, 6.0); }, "stop" => { g.boxed(Pen32::argb(k), 8.0, 8.0, 16.0, 16.0); square(8.0, 8.0, 24.0, 24.0); }
        "sort" => { l(&[(5.0, 8.0), (27.0, 8.0)]); l(&[(5.0, 16.0), (20.0, 16.0)]); l(&[(5.0, 24.0), (13.0, 24.0)]); } "queue" => { l(&[(5.0, 8.0), (27.0, 8.0)]); l(&[(5.0, 16.0), (15.0, 16.0)]); l(&[(5.0, 24.0), (15.0, 24.0)]); l(&[(20.0, 14.5), (27.5, 19.5), (20.0, 24.5), (20.0, 14.5), (27.5, 19.5)]); }
        "up" => { l(&[(16.0, 19.0), (16.0, 5.0)]); l(&[(10.0, 10.5), (16.0, 4.5), (22.0, 10.5)]); l(&[(4.0, 19.0), (4.0, 27.0), (28.0, 27.0), (28.0, 19.0)]); }
        "all" => { l(&[(16.0, 4.0), (16.0, 18.0)]); l(&[(10.0, 12.5), (16.0, 18.5), (22.0, 12.5)]); l(&[(4.0, 19.0), (4.0, 27.0), (28.0, 27.0), (28.0, 19.0)]); }
        "Compressed" => { square(6.0, 4.0, 26.0, 28.0); for y in [5.0, 11.0] { l(&[(16.0, y), (17.8, y)]); l(&[(14.2, y + 3.0), (16.0, y + 3.0)]); } square(13.0, 18.0, 19.0, 23.0); } "Documents" => { page(); l(&[(11.5, 16.0), (20.5, 16.0)]); l(&[(11.5, 22.0), (20.5, 22.0)]); }
        "Music" => { g.ring(k, 5.0, 20.0, 7.0); g.ring(k, 19.0, 17.0, 7.0); l(&[(12.0, 23.0), (12.0, 7.5), (26.0, 4.5), (26.0, 20.5)]); l(&[(12.0, 12.5), (26.0, 9.5)]); } "Programs" => { square(4.0, 6.0, 28.0, 26.0); l(&[(4.0, 12.0), (28.0, 12.0)]); l(&[(9.0, 16.5), (12.5, 19.0), (9.0, 21.5)]); l(&[(16.0, 21.5), (21.0, 21.5)]); }
        "Video" => { square(4.0, 6.0, 28.0, 26.0); let q = [(13.0, 11.0), (21.0, 16.0), (13.0, 21.0), (13.0, 11.0), (21.0, 16.0)]; g.poly(k, &q[..3]); l(&q); } "Torrents" => { arc(6.0, 4.0, 20.0, 180.0, 180.0); arc(12.0, 10.0, 8.0, 180.0, 180.0); for x in [6.0, 20.0] { l(&[(x, 14.0), (x, 27.0), (x + 6.0, 27.0), (x + 6.0, 14.0)]); l(&[(x, 21.0), (x + 6.0, 21.0)]); } }
        "tag" => { l(&[(5.0, 5.0), (16.0, 5.0), (28.0, 17.0), (17.0, 28.0), (5.0, 16.0), (5.0, 5.0), (16.0, 5.0)]); dot(11.0, 11.0, 4.0); } _ => page(),
    }
}
pub fn glyph(dc: HDC, n: &str, x: i32, y: i32, px: i32, c: u32) { unsafe { let mut g = null_mut(); if GdipCreateFromHDC(dc, &mut g) == 0 { draw_glyph(&Pen32::new(g, x, y, px), n, c); GdipDeleteGraphics(g); } } }
pub fn icon_at(dc: HDC, n: &str, x: i32, y: i32, px: i32, on: bool) { unsafe { let mut g = null_mut(); if GdipCreateFromHDC(dc, &mut g) == 0 { draw_icon(&Pen32::new(g, x, y, px), n, on); GdipDeleteGraphics(g); } } }
pub fn make_icon(n: &str, px: i32) -> HICON {
    unsafe { let (mut b, mut g, mut i): (*mut GpBitmap, *mut GpGraphics, HICON) = (null_mut(), null_mut(), null_mut()); GdipCreateBitmapFromScan0(px, px, 0, 0x26200A, null(), &mut b); GdipGetImageGraphicsContext(b as *mut GpImage, &mut g); draw_icon(&Pen32::new(g, 0, 0, px), n, true); GdipDeleteGraphics(g); GdipCreateHICONFromBitmap(b, &mut i); GdipDisposeImage(b as *mut GpImage); i }
}
/// The icon Windows uses for a file type. Looks only at the extension, never at the file.
/// The icon Windows shows for a file of this name, or for a folder if the name ends with a slash.
pub fn file_icon(file: &str, big: bool) -> HICON {
    let dir = file.ends_with('/'); let ext = if dir { "/".into() } else { file.rfind('.').map_or(String::new(), |k| file[k..].to_ascii_lowercase()) }; if let Some(i) = ICONS.with_borrow(|m| m.get(&(ext.clone(), big)).copied()) { return i; }
    unsafe { let mut i: SHFILEINFOW = zeroed(); SHGetFileInfoW(w(&if dir { "x".to_string() } else { format!("x{ext}") }).as_ptr(), if dir { FILE_ATTRIBUTE_DIRECTORY } else { FILE_ATTRIBUTE_NORMAL }, &mut i, size_of::<SHFILEINFOW>() as u32, SHGFI_ICON | SHGFI_USEFILEATTRIBUTES | if big { SHGFI_LARGEICON } else { SHGFI_SMALLICON }); ICONS.with_borrow_mut(|m| m.insert((ext, big), i.hIcon)); i.hIcon }
}

// ---- lists ------------------------------------------------------------------------------------
pub trait Rows { fn cell(&self, r: usize, c: usize) -> String; fn color(&self, _r: usize, _c: usize) -> u32 { pal().text } fn icon(&self, _r: usize) -> HICON { null_mut() } fn progress(&self, _r: usize, _c: usize) -> Option<f64> { None } /** Whether the row has a tick box, and if it is ticked. */ fn tick(&self, _r: usize) -> Option<bool> { None } /** A tick box that stands for several things, of which only some are ticked. */ fn mixed(&self, _r: usize) -> bool { false } /** For a list with folders: how far in the row is, and for a folder whether it is open. */ fn deep(&self, _r: usize) -> Option<(usize, Option<bool>)> { None } }
/// How much further in every folder level is, which is also the room for its arrow.
pub const INDENT: i32 = 18;
pub fn send(h: HWND, m: u32, wp: usize, l: isize) -> isize { unsafe { SendMessageW(h, m, wp, l) } }
pub fn make_list(parent: HWND, id: i32, cols: &[(&str, i32, bool)], single: bool, nosort: bool) -> HWND {
    unsafe {
        let h = CreateWindowExW(0, w("SysListView32").as_ptr(), w("Downloads").as_ptr(), WS_CHILD | WS_VISIBLE | WS_TABSTOP | WS_CLIPSIBLINGS | LVS_REPORT | LVS_OWNERDATA | LVS_SHOWSELALWAYS | LVS_SHAREIMAGELISTS | if single { LVS_SINGLESEL } else { 0 } | if nosort { LVS_NOSORTHEADER } else { 0 }, 0, 0, 10, 10, parent, id as usize as HMENU, module(), null());
        send(h, WM_SETFONT, font(Face::Normal) as usize, 0); let ex = LVS_EX_FULLROWSELECT | LVS_EX_DOUBLEBUFFER | if nosort { 0 } else { LVS_EX_HEADERDRAGDROP }; send(h, LVM_SETEXTENDEDLISTVIEWSTYLE, ex as usize, ex as isize); let im = ImageList_Create(1, s(22), ILC_COLOR32, 1, 1); send(h, LVM_SETIMAGELIST, LVSIL_SMALL as usize, im);
        for (i, (t, wd, right)) in cols.iter().enumerate() { let mut t = w(t); let mut c: LVCOLUMNW = zeroed(); c.mask = LVCF_TEXT | LVCF_WIDTH | LVCF_FMT; c.fmt = if *right { LVCFMT_RIGHT } else { LVCFMT_LEFT }; c.cx = s(*wd); c.pszText = t.as_mut_ptr(); send(h, LVM_INSERTCOLUMNW, i, &c as *const _ as isize); }
        SetWindowSubclass(h, Some(list_proc), 1, 0); skin_list(h); h
    }
}
unsafe extern "system" fn list_proc(h: HWND, m: u32, wp: WPARAM, l: LPARAM, _: usize, _: usize) -> LRESULT {
    if m == WM_NOTIFY { let n = &*(l as *const NMHDR); if n.code == NM_CUSTOMDRAW && n.hwndFrom == send(h, LVM_GETHEADER, 0, 0) as HWND {
        let d = &*(l as *const NMCUSTOMDRAW); if d.dwDrawStage == CDDS_PREPAINT { return (CDRF_NOTIFYITEMDRAW | CDRF_NOTIFYPOSTPAINT) as isize; }
        if d.dwDrawStage == CDDS_POSTPAINT {   // the empty part after the last column
            let r = client(n.hwndFrom); let mut x = 0; for i in 0..send(n.hwndFrom, HDM_GETITEMCOUNT, 0, 0) { let mut q: RECT = zeroed(); send(n.hwndFrom, HDM_GETITEMRECT, i as usize, &mut q as *mut _ as isize); x = x.max(q.right); } if x < r.right { fill(d.hdc, rect(x, 0, r.right, r.bottom), pal().panel); fill(d.hdc, rect(x, r.bottom - 1, r.right, r.bottom), pal().line); } return 0;
        }
        if d.dwDrawStage == CDDS_ITEMPREPAINT {
            let p = pal(); let r = d.rc; let mut b = [0u16; 64]; let mut i: HDITEMW = zeroed(); i.mask = HDI_TEXT | HDI_FORMAT; i.pszText = b.as_mut_ptr(); i.cchTextMax = 63; send(n.hwndFrom, HDM_GETITEMW, d.dwItemSpec, &mut i as *mut _ as isize);
            fill(d.hdc, r, p.panel); fill(d.hdc, rect(r.right - 1, r.top + 4, r.right, r.bottom - 5), p.line); fill(d.hdc, rect(r.left, r.bottom - 1, r.right, r.bottom), p.line); let mut t = from_w(&b); if i.fmt & HDF_SORTUP != 0 { t += "  \u{25b4}"; } if i.fmt & HDF_SORTDOWN != 0 { t += "  \u{25be}"; }
            text(d.hdc, &t, grow(r, -s(6), 0), p.sub, Face::Normal, LINE | if i.fmt & HDF_RIGHT != 0 { DT_RIGHT } else { 0 }); return CDRF_SKIPDEFAULT as isize;
        } } }
    if m == WM_NCDESTROY { ImageList_Destroy(send(h, LVM_GETIMAGELIST, LVSIL_SMALL as usize, 0)); RemoveWindowSubclass(h, Some(list_proc), 1); } DefSubclassProc(h, m, wp, l)
}
/// Lets a canvas take the mouse, and reports when it is dragged.
unsafe extern "system" fn grip_proc(h: HWND, m: u32, wp: WPARAM, l: LPARAM, _: usize, _: usize) -> LRESULT {
    match m {
        WM_NCHITTEST => return HTCLIENT as isize, WM_SETCURSOR => { SetCursor(LoadCursorW(null_mut(), IDC_HAND)); return 1; }
        WM_LBUTTONDOWN => { let mut p = POINT { x: (l & 0xffff) as i16 as i32, y: (l >> 16) as i16 as i32 }; ClientToScreen(h, &mut p); if DragDetect(h, p) != 0 { send(GetParent(h), WM_COMMAND, (PULLED << 16) as usize | (GetDlgCtrlID(h) as usize & 0xffff), h as isize); } return 0; }
        WM_NCDESTROY => { RemoveWindowSubclass(h, Some(grip_proc), 4); } _ => {}
    } DefSubclassProc(h, m, wp, l)
}
/// Draws a closed drop-down in the theme's colours; Windows only knows its own grey.
unsafe extern "system" fn combo_proc(h: HWND, m: u32, wp: WPARAM, l: LPARAM, _: usize, _: usize) -> LRESULT {
    match m {
        WM_PAINT => {
            let mut ps = zeroed(); let dc = BeginPaint(h, &mut ps); let r = client(h); buffered(dc, r, |dc| { let p = pal(); let off = IsWindowEnabled(h) == 0; let open = send(h, CB_GETDROPPEDSTATE, 0, 0) != 0; boxed(dc, r, if off { p.bg } else { p.field }, if !off && (open || GetFocus() == h) { p.accent } else { p.line }, p.bg); let ink = if off { blend(p.text, p.bg, 0.55) } else { p.text };
                let k = send(h, CB_GETCURSEL, 0, 0); if k >= 0 { let n = send(h, CB_GETLBTEXTLEN, k as usize, 0).max(0) as usize; let mut b = vec![0u16; n + 1]; send(h, CB_GETLBTEXT, k as usize, b.as_mut_ptr() as isize); text(dc, &from_w(&b), rect(s(7), 0, r.right - s(22), r.bottom), ink, Face::Normal, LINE); }
                let mut g = null_mut(); if GdipCreateFromHDC(dc, &mut g) == 0 { let z = s(16); Pen32::new(g, r.right - z - s(5), (r.bottom - z) / 2, z).lines(ink, &[(9.0, 12.5), (16.0, 19.5), (23.0, 12.5)]); GdipDeleteGraphics(g); } }); EndPaint(h, &ps); return 0;
        }
        WM_ERASEBKGND => return 1, WM_NCDESTROY => { RemoveWindowSubclass(h, Some(combo_proc), 2); }
        WM_SETFOCUS | WM_KILLFOCUS | WM_ENABLE | CB_SETCURSEL | CB_SELECTSTRING | CB_RESETCONTENT | WM_LBUTTONDOWN | WM_LBUTTONUP | WM_MOUSEMOVE | WM_MOUSELEAVE | WM_CAPTURECHANGED | WM_KEYDOWN | WM_MOUSEWHEEL => { let r = DefSubclassProc(h, m, wp, l); InvalidateRect(h, null(), 0); return r; } _ => {}
    } DefSubclassProc(h, m, wp, l)
}
/// Answers a list's drawing and text questions.
pub unsafe fn list_notify(l: LPARAM, src: &dyn Rows) -> Option<LRESULT> {
    let n = &*(l as *const NMHDR);
    match n.code {
        NM_CUSTOMDRAW => { let d = &(*(l as *const NMLVCUSTOMDRAW)).nmcd; match d.dwDrawStage { CDDS_PREPAINT => Some(CDRF_NOTIFYITEMDRAW as isize), CDDS_ITEMPREPAINT => { draw_row(n.hwndFrom, d.hdc, d.dwItemSpec, src); Some(CDRF_SKIPDEFAULT as isize) } _ => Some(0) } }
        LVN_GETDISPINFOW => { let i = &mut (*(l as *mut NMLVDISPINFOW)).item; if i.mask & LVIF_TEXT != 0 && i.cchTextMax > 0 { let t = w(&src.cell(i.iItem as usize, i.iSubItem as usize)); let k = t.len().min(i.cchTextMax as usize); std::ptr::copy_nonoverlapping(t.as_ptr(), i.pszText, k); *i.pszText.add(k - 1) = 0; } Some(0) }
        _ => None,
    }
}
fn draw_row(h: HWND, dc: HDC, row: usize, src: &dyn Rows) {
    let p = pal(); let sel = send(h, LVM_GETITEMSTATE, row, LVIS_SELECTED as isize) != 0; let hd = send(h, LVM_GETHEADER, 0, 0) as HWND; let n = send(hd, HDM_GETITEMCOUNT, 0, 0); let back = if sel { p.sel } else { p.field };
    for c in 0..n as usize {
        let mut r = rect(LVIR_BOUNDS as i32, c as i32, 0, 0); if send(h, LVM_GETSUBITEMRECT, row, &mut r as *mut _ as isize) == 0 { continue; } if c == 0 && n > 1 { r.right = r.left + send(h, LVM_GETCOLUMNWIDTH, 0, 0) as i32; } fill(dc, r, back); let mut t = grow(r, -s(6), 0);
        if c == 0 { if let Some((n, open)) = src.deep(row) { t.left += s(INDENT) * n as i32; if let Some(o) = open { let z = s(14); glyph(dc, if o { "down" } else { "right" }, t.left - s(1), r.top + (r.bottom - r.top - z) / 2, z, p.sub); } t.left += s(INDENT); }
            if let Some(on) = src.tick(row) { let z = s(16); let y = r.top + (r.bottom - r.top - z) / 2; let b = rect(t.left, y, t.left + z, y + z); tick_box(dc, b, on); if src.mixed(row) { fill(dc, grow(b, -s(4), -s(4)), p.accent); } t.left += z + s(7); } let i = src.icon(row); if !i.is_null() { let z = s(16); unsafe { DrawIconEx(dc, t.left, r.top + (r.bottom - r.top - z) / 2, i, z, z, 0, null_mut(), DI_NORMAL); } t.left += z + s(6); } }
        if let Some(f) = src.progress(row, c) { let k = s(3); let b = rect(t.left, r.bottom - k - 2, t.right, r.bottom - 2); fill(dc, b, p.line); span(dc, b, b.left as f64, b.left as f64 + (b.right - b.left) as f64 * f.clamp(0.0, 1.0), p.accent, p.line); t.bottom -= k; }
        let mut i: HDITEMW = unsafe { zeroed() }; i.mask = HDI_FORMAT; send(hd, HDM_GETITEMW, c, &mut i as *mut _ as isize); text(dc, &src.cell(row, c), t, src.color(row, c), Face::Normal, LINE | if i.fmt & HDF_RIGHT != 0 { DT_RIGHT } else { 0 });
    }
}

pub fn tick_box(dc: HDC, b: RECT, on: bool) {
    let p = pal(); let (c, e) = if on { (p.accent, p.accent) } else { (p.field, p.sub) }; if modern() { round(dc, b, s(4), c, e); } else { fill(dc, b, c); frame(dc, b, e); } if !on { return; }
    unsafe { let mut g = null_mut(); if GdipCreateFromHDC(dc, &mut g) == 0 { let q = Pen32::new(g, b.left, b.top, b.right - b.left); let mut n = null_mut(); GdipCreatePen1(Pen32::argb(p.accent_text), 4.5, UnitWorld, &mut n); let v = [PointF { X: 7.0, Y: 16.5 }, PointF { X: 13.5, Y: 23.5 }, PointF { X: 25.5, Y: 9.0 }]; GdipDrawLines(q.g, n, v.as_ptr(), 3); GdipDeletePen(n); GdipDeleteGraphics(g); } }
}

// ---- the taskbar ------------------------------------------------------------------------------
/// What a window's taskbar icon shows: nothing, a moving bar for an unknown size, or how far it is.
#[derive(Clone, Copy, PartialEq, Debug)] pub enum Task { Off = 0, Busy = 1, On = 2, Bad = 4, Paused = 8 }
thread_local! { static TASKS: RefCell<Vec<(usize, Task, u64)>> = const { RefCell::new(vec![]) }; static TASKBAR: Cell<*mut c_void> = const { Cell::new(null_mut()) }; static TASK_NEW: u32 = unsafe { RegisterWindowMessageW(w("TaskbarButtonCreated").as_ptr()) }; }
/// Shows progress on a window's taskbar icon. Windows combines them when it groups the windows under one icon.
pub fn task(h: HWND, what: Task, part: f64) {
    let k = if matches!(what, Task::Off | Task::Busy) { 0 } else { (part.clamp(0.0, 1.0) * 1000.0) as u64 }; let now = (h as usize, what, k); let was = TASKS.with_borrow_mut(|v| { v.retain(|x| unsafe { IsWindow(x.0 as HWND) } != 0); let i = v.iter().position(|x| x.0 == now.0); match i { Some(i) => std::mem::replace(&mut v[i], now), None => { v.push(now); (now.0, Task::Off, 0) } } }); if was == now { return; }
    unsafe {   // ITaskbarList3; nothing is borrowed here, as these calls let other messages in
        const LIST: GUID = GUID::from_u128(0x56fdf344_fd6d_11d0_958a_006097c9a090); const LIST3: GUID = GUID::from_u128(0xea1afb91_9e28_4b86_90e9_9e9f8a5eefaf); let call = |o: *mut c_void, n: usize| *(*(o as *const *const usize)).add(n);
        if TASKBAR.get().is_null() { let mut o = null_mut(); if CoCreateInstance(&LIST, null_mut(), CLSCTX_INPROC_SERVER, &LIST3, &mut o) != 0 || o.is_null() { return; } let init: unsafe extern "system" fn(*mut c_void) -> i32 = std::mem::transmute(call(o, 3)); init(o); TASKBAR.set(o); }
        let o = TASKBAR.get(); let state: unsafe extern "system" fn(*mut c_void, HWND, i32) -> i32 = std::mem::transmute(call(o, 10)); let value: unsafe extern "system" fn(*mut c_void, HWND, u64, u64) -> i32 = std::mem::transmute(call(o, 9));
        if !matches!(what, Task::Off | Task::Busy) { value(o, h, k, 1000); } if was.1 != what || what != Task::On { state(o, h, what as i32); }
    }
}
/// What `task` last showed for a window, in thousandths.
pub fn task_shown(h: HWND) -> (Task, u64) { TASKS.with_borrow(|v| v.iter().find(|x| x.0 == h as usize).map_or((Task::Off, 0), |x| (x.1, x.2))) }
/// A window's taskbar icon is new, so it shows nothing yet. True if that is what the message says.
pub fn task_new(h: HWND, m: u32) -> bool { if m == 0 || m != TASK_NEW.with(|t| *t) { return false; } TASKS.with_borrow_mut(|v| v.retain(|x| x.0 != h as usize)); true }

// ---- a button of our own in the title bar -----------------------------------------------------
/// Draws something `px` pixels wide and high on a clear picture, and hands the picture over.
fn picture(wd: i32, h: i32, back: u32, px: i32, draw: impl FnOnce(&Pen32), take: impl FnOnce(*mut GpBitmap)) {
    unsafe { let (mut b, mut g) = (null_mut(), null_mut()); if GdipCreateBitmapFromScan0(wd, h, 0, 0x000E_200B, null(), &mut b) != 0 { return; } if GdipGetImageGraphicsContext(b as *mut GpImage, &mut g) == 0 { GdipGraphicsClear(g, back); draw(&Pen32::new(g, (wd - px) / 2, (h - px) / 2, px)); GdipDeleteGraphics(g); take(b); } GdipDisposeImage(b as *mut GpImage); }
}
fn draw_arrow(q: &Pen32, c: u32) { q.lines(c, &[(5.0, 16.0), (19.0, 16.0)]); let head = [(19.0, 10.0), (27.0, 16.0), (19.0, 22.0), (19.0, 10.0)]; q.poly(c, &head); q.lines(c, &head); }
/// The tray icon that stands for hidden download windows. Readable on a light and on a dark taskbar.
pub fn arrow_icon() -> HICON {
    thread_local! { static ICON: Cell<HICON> = const { Cell::new(null_mut()) }; } if ICON.get().is_null() { let n = unsafe { GetSystemMetrics(SM_CXSMICON) }; picture(n, n, 0, n, |q| { q.solid(Pen32::argb(c(0x1F8F52)), |b| unsafe { GdipFillEllipse(q.g, b, 0.5, 0.5, 31.0, 31.0); }); draw_arrow(q, 0xffffff); }, |b| unsafe { let mut i = null_mut(); if GdipCreateHICONFromBitmap(b, &mut i) == 0 { ICON.set(i); } }); } ICON.get()
}
const HOT: isize = 1; const DOWN: isize = 2; const HIDE_MENU: u32 = 0x100;   // the button keeps its command, times 16, and these in its window data
/// Where the button belongs: beside the ones Windows draws, and as large as them.
fn arrow_spot(h: HWND) -> RECT {
    unsafe { let (mut r, mut b): (RECT, RECT) = (zeroed(), zeroed()); GetWindowRect(h, &mut r); let wd = r.right - r.left; if DwmGetWindowAttribute(h, 5, &mut b as *mut _ as *mut c_void, 16) != 0 || b.right - b.left < 30 || b.right > wd { let e = GetSystemMetrics(SM_CXSIZEFRAME) + GetSystemMetrics(SM_CXPADDEDBORDER); b = rect(wd - e - 3 * s(46), 1, wd - e, e + GetSystemMetrics(SM_CYCAPTION)); }
        let z = (b.right - b.left) / 3; rect(r.left + b.left - z, r.top + b.top, r.left + b.left, r.top + b.bottom) }
}
fn arrow_paint(a: HWND, r: RECT) {
    let p = pal(); let st = unsafe { GetWindowLongPtrW(a, GWLP_USERDATA) }; let veil = if st & DOWN != 0 { 0x2a } else if st & HOT != 0 { 0x18 } else { 1 }; let back = (veil as u32) << 24 | if p.dark { 0xff_ffff } else { 0 }; let (wd, h) = (r.right - r.left, r.bottom - r.top);   // never quite clear, or clicks would fall through
    picture(wd, h, back, s(18), |q| draw_arrow(q, p.good), |b| unsafe { let mut m = null_mut(); if GdipCreateHBITMAPFromBitmap(b, &mut m, 0) != 0 { return; } let dc = CreateCompatibleDC(null_mut()); let o = SelectObject(dc, m); let f = BLENDFUNCTION { BlendOp: AC_SRC_OVER as u8, BlendFlags: 0, SourceConstantAlpha: 255, AlphaFormat: AC_SRC_ALPHA as u8 }; UpdateLayeredWindow(a, null_mut(), &POINT { x: r.left, y: r.top }, &SIZE { cx: wd, cy: h }, dc, &POINT { x: 0, y: 0 }, 0, &f, ULW_ALPHA); SelectObject(dc, o); DeleteDC(dc); DeleteObject(m); });
}
unsafe extern "system" fn arrow_proc(h: HWND, m: u32, wp: WPARAM, l: LPARAM) -> LRESULT {
    let st = GetWindowLongPtrW(h, GWLP_USERDATA); let set = |n: isize| if n != st { SetWindowLongPtrW(h, GWLP_USERDATA, n); let mut r = zeroed(); GetWindowRect(h, &mut r); arrow_paint(h, r); }; let inside = || { let (x, y, r) = ((l & 0xffff) as i16 as i32, (l >> 16 & 0xffff) as i16 as i32, client(h)); x >= 0 && y >= 0 && x < r.right && y < r.bottom };
    match m {
        WM_MOUSEACTIVATE => return MA_NOACTIVATE as isize,
        WM_MOUSEMOVE => { let mut t = TRACKMOUSEEVENT { cbSize: size_of::<TRACKMOUSEEVENT>() as u32, dwFlags: TME_LEAVE, hwndTrack: h, dwHoverTime: 0 }; TrackMouseEvent(&mut t); let held = GetCapture() == h; set(st & !(HOT | DOWN) | if !inside() { 0 } else if held { HOT | DOWN } else { HOT }); return 0; }
        WM_MOUSELEAVE => { set(st & !(HOT | DOWN)); return 0; }
        WM_LBUTTONDOWN => { SetCapture(h); set(st | HOT | DOWN); return 0; }
        WM_LBUTTONUP => { let held = GetCapture() == h; ReleaseCapture(); set(st & !(HOT | DOWN)); let o = GetWindow(h, GW_OWNER); if held && inside() && IsWindowEnabled(o) != 0 { PostMessageW(o, WM_COMMAND, (st >> 4) as usize, 0); } return 0; }
        _ => {}
    } DefWindowProcW(h, m, wp, l)
}

// ---- forms ------------------------------------------------------------------------------------
/// What a window does. All state sits in cells, because Windows can call back in at any time.
pub trait Handler {
    fn command(&self, _f: &Rc<Form>, _id: i32, _code: u32) {}
    fn opened(&self, _f: &Rc<Form>) {}
    fn tick(&self, _f: &Rc<Form>) {}
    /// Called about 60 times a second while `animate` is on.
    fn frame(&self, _f: &Rc<Form>) {}
    fn draw(&self, _id: i32, _dc: HDC, _r: RECT) {}
    fn notify(&self, _id: i32, _l: LPARAM) -> Option<LRESULT> { None }
    fn resized(&self, _f: &Form, _w: i32, _h: i32) {}
    fn min_max(&self, _f: &Form, _m: &mut MINMAXINFO) {}
    fn message(&self, _f: &Rc<Form>, _m: u32, _w: WPARAM, _l: LPARAM) {}
    fn closed(&self, _f: &Form) {}
}
#[derive(Clone, Copy, PartialEq)] pub enum Ink { Text, Sub, Accent, Good, Bad }
impl Ink { fn color(self) -> u32 { let p = pal(); match self { Ink::Text => p.text, Ink::Sub => p.sub, Ink::Accent => p.accent, Ink::Good => p.good, Ink::Bad => p.bad } } }
#[derive(Clone, Copy, PartialEq)] enum Kind { Label(Ink), Field, Plain, Button, Check, Tab, Combo, List, Draw }
struct Control { h: HWND, id: i32, kind: Kind, page: i32 }
pub struct Form { hwnd: Cell<HWND>, /** The window that takes no clicks while this one is open. */ locks: Cell<HWND>, /** The arrow in the title bar. */ arrow: Cell<HWND>, me: OnceCell<Weak<Form>>, act: OnceCell<Box<dyn Handler>>, all: RefCell<Vec<Control>>, page: Cell<i32>, adding: Cell<i32>, main: Cell<i32>, pub result: Cell<i32>, tabs: RefCell<Vec<String>> }
pub const PULLED: u32 = 0x700; pub const OK: i32 = 1; pub const CANCEL: i32 = 2; const TAB0: i32 = 9000;

pub fn forms() -> Vec<Rc<Form>> { FORMS.with_borrow_mut(|v| { v.retain(|f| f.strong_count() > 0); v.iter().filter_map(|f| f.upgrade()).filter(|f| !f.hwnd().is_null()).collect() }) }

impl Form {
    /// Creates a hidden window; `size` is the inside, in unscaled units.
    pub fn new(owner: HWND, title: &str, size: (i32, i32), sizable: bool, taskbar: bool) -> Rc<Form> {
        unsafe {
            let f = Rc::new(Form { hwnd: Cell::new(null_mut()), locks: Cell::new(null_mut()), arrow: Cell::new(null_mut()), me: OnceCell::new(), act: OnceCell::new(), all: RefCell::default(), page: Cell::new(0), adding: Cell::new(-1), main: Cell::new(OK), result: Cell::new(CANCEL), tabs: RefCell::default() }); let _ = f.me.set(Rc::downgrade(&f));
            let st = WS_CAPTION | WS_SYSMENU | WS_POPUP | WS_CLIPCHILDREN | if taskbar { WS_MINIMIZEBOX } else { 0 } | if sizable { WS_THICKFRAME | WS_MAXIMIZEBOX } else { 0 }; let ex = WS_EX_CONTROLPARENT | if taskbar { WS_EX_APPWINDOW } else if !sizable { WS_EX_DLGMODALFRAME } else { 0 };
            let mut r = rect(0, 0, s(size.0), s(size.1)); AdjustWindowRectEx(&mut r, st, 0, ex);
            let h = CreateWindowExW(ex, w("PDMForm").as_ptr(), w(title).as_ptr(), st, 0, 0, r.right - r.left, r.bottom - r.top, owner, null_mut(), module(), Rc::into_raw(f.clone()) as *const c_void); f.hwnd.set(h);
            if taskbar { send(h, WM_SETICON, ICON_SMALL as usize, app_icon(false) as isize); } FORMS.with_borrow_mut(|v| v.push(Rc::downgrade(&f))); f
        }
    }
    pub fn hwnd(&self) -> HWND { self.hwnd.get() }
    /// Puts an arrow beside the title bar's own buttons. It gives the command `id`, and so does a line in the title bar's menu, for the keyboard.
    /// Windows draws the title bar itself, so the arrow is a small see-through window that stays on top of it.
    pub fn arrow(&self, id: i32, name: &str, tip: &str) {
        unsafe {
            let o = self.hwnd(); let n = w("PDMArrow"); let mut k: WNDCLASSW = zeroed(); k.lpfnWndProc = Some(arrow_proc); k.hInstance = module(); k.lpszClassName = n.as_ptr(); k.hCursor = LoadCursorW(null_mut(), IDC_ARROW); RegisterClassW(&k);
            let a = CreateWindowExW(WS_EX_LAYERED | WS_EX_TOOLWINDOW | WS_EX_NOACTIVATE, n.as_ptr(), w(name).as_ptr(), WS_POPUP, 0, 0, 0, 0, o, null_mut(), module(), null()); if a.is_null() { return; } SetWindowLongPtrW(a, GWLP_USERDATA, (id as isize) << 4); self.arrow.set(a);
            let m = GetSystemMenu(o, 0); InsertMenuW(m, (GetMenuItemCount(m) - 2).max(0) as u32, MF_BYPOSITION | MF_STRING, HIDE_MENU as usize, w(name).as_ptr());
            let t = CreateWindowExW(WS_EX_TOPMOST, w("tooltips_class32").as_ptr(), null(), WS_POPUP | TTS_ALWAYSTIP | TTS_NOPREFIX, 0, 0, 0, 0, a, null_mut(), module(), null()); let mut x = w(tip); let mut i: TTTOOLINFOW = zeroed(); i.cbSize = size_of::<TTTOOLINFOW>() as u32; i.uFlags = TTF_IDISHWND | TTF_SUBCLASS; i.hwnd = a; i.uId = a as usize; i.lpszText = x.as_mut_ptr(); send(t, TTM_ADDTOOLW, 0, &i as *const _ as isize); theme(t, "DarkMode_Explorer", "Explorer");
        }
    }
    pub fn arrow_window(&self) -> HWND { self.arrow.get() }
    /// Keeps the arrow in its place, and out of sight together with the window.
    fn arrow_follow(&self, paint: bool) {
        let (h, a) = (self.hwnd(), self.arrow.get()); if a.is_null() || h.is_null() { return; }
        unsafe {
            if IsWindowVisible(h) == 0 || IsIconic(h) != 0 { if IsWindowVisible(a) != 0 { ShowWindow(a, SW_HIDE); } return; }
            let mut was: RECT = zeroed(); GetWindowRect(a, &mut was); let r = arrow_spot(h); if paint || was.right - was.left != r.right - r.left || was.bottom - was.top != r.bottom - r.top { arrow_paint(a, r); } else if was.left != r.left || was.top != r.top { SetWindowPos(a, null_mut(), r.left, r.top, 0, 0, SWP_NOSIZE | SWP_NOZORDER | SWP_NOACTIVATE | SWP_NOOWNERZORDER); }
            if IsWindowVisible(a) == 0 { ShowWindow(a, SW_SHOWNOACTIVATE); }
        }
    }
    /// A title with the middle left out if it would run under the arrow. The taskbar and the tray get all of it.
    pub fn title(&self, t: &str) {
        let h = self.hwnd(); let mut t = t.to_string(); if !self.arrow.get().is_null() && unsafe { IsWindowVisible(h) != 0 && IsIconic(h) == 0 } {
            let mut r: RECT = unsafe { zeroed() }; unsafe { GetWindowRect(h, &mut r); } let room = arrow_spot(h).left - r.left - s(46); if text_width(&t, Face::Normal) > room { let v: Vec<char> = t.chars().collect(); let end: String = v[v.len().saturating_sub(7)..].iter().collect(); let (mut a, mut b) = (0, v.len().saturating_sub(7)); while a < b { let k = (a + b).div_ceil(2); let x: String = v[..k].iter().collect::<String>() + "..." + &end; if text_width(&x, Face::Normal) <= room { a = k; } else { b = k - 1; } } t = v[..a].iter().collect::<String>().trim_end().to_string() + "..." + &end; }
        }
        if window_text(h) != t { unsafe { SetWindowTextW(h, w(&t).as_ptr()); } }
    }
    pub fn handler(&self, h: impl Handler + 'static) { let _ = self.act.set(Box::new(h)); }
    pub fn main_button(&self, id: i32) { self.main.set(id); }
    fn put(&self, class: &str, t: &str, st: u32, id: i32, kind: Kind, r: (i32, i32, i32, i32)) -> HWND {
        unsafe { let h = CreateWindowExW(0, w(class).as_ptr(), w(t).as_ptr(), WS_CHILD | WS_VISIBLE | WS_CLIPSIBLINGS | st, s(r.0), s(r.1), s(r.2), s(r.3), self.hwnd(), id as usize as HMENU, module(), null()); send(h, WM_SETFONT, font(Face::Normal) as usize, 0); self.all.borrow_mut().push(Control { h, id, kind, page: self.adding.get() }); h }
    }
    pub fn label(&self, id: i32, t: &str, ink: Ink, r: (i32, i32, i32, i32)) -> HWND { self.put("STATIC", t, SS_NOPREFIX | if r.3 <= 26 { SS_CENTERIMAGE | SS_ENDELLIPSIS } else { 0 }, id, Kind::Label(ink), r) }
    pub fn field(&self, id: i32, t: &str, x: i32, y: i32, wd: i32, password: bool) -> HWND { let h = self.put("EDIT", t, WS_TABSTOP | (ES_AUTOHSCROLL | if password { ES_PASSWORD } else { 0 }) as u32, id, Kind::Field, (x + 5, y + 4, wd - 10, 17)); send(h, EM_SETLIMITTEXT, 8000, 0); h }
    /// Text the user can select and copy but not change.
    pub fn plain(&self, id: i32, t: &str, x: i32, y: i32, wd: i32) -> HWND { let h = self.put("EDIT", t, WS_TABSTOP | (ES_AUTOHSCROLL | ES_READONLY) as u32, id, Kind::Plain, (x, y + 4, wd, 17)); send(h, EM_SETMARGINS, (EC_LEFTMARGIN | EC_RIGHTMARGIN) as usize, 0); h }
    pub fn button(&self, id: i32, t: &str, x: i32, y: i32, wd: i32) -> HWND { self.put("BUTTON", t, WS_TABSTOP | BS_PUSHBUTTON as u32, id, Kind::Button, (x, y, wd, 28)) }
    pub fn check(&self, id: i32, t: &str, on: bool, x: i32, y: i32, wd: i32) -> HWND { let h = self.put("BUTTON", t, WS_TABSTOP | BS_AUTOCHECKBOX as u32, id, Kind::Check, (x, y, wd, 24)); send(h, BM_SETCHECK, on as usize, 0); h }
    pub fn combo(&self, id: i32, v: &[&str], sel: &str, x: i32, y: i32, wd: i32) -> HWND { let h = self.put("COMBOBOX", "", WS_TABSTOP | WS_VSCROLL | (CBS_DROPDOWNLIST | CBS_HASSTRINGS) as u32, id, Kind::Combo, (x, y, wd, 260)); for t in v.iter().copied().chain((!v.contains(&sel)).then_some(sel)) { let k = send(h, CB_ADDSTRING, 0, w(t).as_ptr() as isize); if t == sel { send(h, CB_SETCURSEL, k as usize, 0); } } unsafe { SetWindowSubclass(h, Some(combo_proc), 2, 0); } h }
    /// An area the handler paints.
    pub fn canvas(&self, id: i32, r: (i32, i32, i32, i32)) -> HWND { self.put("STATIC", "", SS_OWNERDRAW, id, Kind::Draw, r) }
    /// A canvas the user can drag something from. The handler gets the command `PULLED`.
    pub fn grip(&self, id: i32, t: &str, r: (i32, i32, i32, i32)) { let h = self.put("STATIC", t, SS_OWNERDRAW, id, Kind::Draw, r); unsafe { SetWindowSubclass(h, Some(grip_proc), 4, 0); } }
    pub fn list(&self, id: i32, cols: &[(&str, i32, bool)], r: (i32, i32, i32, i32)) -> HWND { self.rows(id, cols, r, true) }
    /// Like `list`, but several rows can be selected.
    pub fn table(&self, id: i32, cols: &[(&str, i32, bool)], r: (i32, i32, i32, i32)) -> HWND { self.rows(id, cols, r, false) }
    fn rows(&self, id: i32, cols: &[(&str, i32, bool)], r: (i32, i32, i32, i32), single: bool) -> HWND { let h = make_list(self.hwnd(), id, cols, single, true); unsafe { MoveWindow(h, s(r.0), s(r.1), s(r.2), s(r.3), 0); } self.all.borrow_mut().push(Control { h, id, kind: Kind::List, page: self.adding.get() }); h }
    /// Adds tabs across the top. Controls made after `page(n)` belong to that tab, and to all of them after `page(-1)`.
    pub fn tabs(&self, names: &[&str]) { let mut x = 6; for (i, n) in names.iter().enumerate() { let wd = text_width(n, Face::Normal) * 96 / DPI.load(Relaxed) + 21; let h = self.put("BUTTON", n, if i == 0 { WS_TABSTOP | WS_GROUP } else { 0 } | (BS_AUTORADIOBUTTON | BS_PUSHLIKE) as u32, TAB0 + i as i32, Kind::Tab, (x, 2, wd, 32)); if i == 0 { send(h, BM_SETCHECK, 1, 0); } x += wd; self.tabs.borrow_mut().push(n.to_string()); } }
    pub fn page(&self, n: i32) { self.adding.set(n); }
    pub fn show_page(&self, n: i32) { self.page.set(n); let v: Vec<(HWND, i32, i32)> = self.all.borrow().iter().map(|c| (c.h, c.id, c.page)).collect(); for (h, id, p) in v { if p >= 0 { unsafe { ShowWindow(h, if p == n { SW_SHOWNA } else { SW_HIDE }); } } if id >= TAB0 { send(h, BM_SETCHECK, (id == TAB0 + n) as usize, 0); } } unsafe { InvalidateRect(self.hwnd(), null(), 1); } }

    pub fn item(&self, id: i32) -> HWND { self.all.borrow().iter().find(|c| c.id == id).map_or(null_mut(), |c| c.h) }
    pub fn text(&self, id: i32) -> String { window_text(self.item(id)) }
    pub fn set(&self, id: i32, t: &str) { let h = self.item(id); if window_text(h) != t { unsafe { SetWindowTextW(h, w(t).as_ptr()); } } }
    pub fn ink(&self, id: i32, i: Ink) { let mut hit = null_mut(); if let Some(c) = self.all.borrow_mut().iter_mut().find(|c| c.id == id) { if c.kind != Kind::Label(i) { c.kind = Kind::Label(i); hit = c.h; } } if !hit.is_null() { unsafe { InvalidateRect(hit, null(), 1); } } }
    pub fn face(&self, id: i32, f: Face) { send(self.item(id), WM_SETFONT, font(f) as usize, 1); }
    pub fn checked(&self, id: i32) -> bool { send(self.item(id), BM_GETCHECK, 0, 0) == 1 }
    pub fn choice(&self, id: i32) -> String { window_text(self.item(id)) }
    /// Replaces a drop-down's entries.
    pub fn refill(&self, id: i32, v: &[String], sel: &str) { let h = self.item(id); send(h, CB_RESETCONTENT, 0, 0); for t in v { send(h, CB_ADDSTRING, 0, w(t).as_ptr() as isize); } let k = v.iter().position(|t| t == sel).unwrap_or(0); send(h, CB_SETCURSEL, k, 0); }
    pub fn tick(&self, id: i32, on: bool) { send(self.item(id), BM_SETCHECK, on as usize, 0); unsafe { InvalidateRect(self.item(id), null(), 0); } }
    pub fn choose_exact(&self, id: i32, t: &str) { let h = self.item(id); let k = send(h, CB_FINDSTRINGEXACT, usize::MAX, w(t).as_ptr() as isize); send(h, CB_SETCURSEL, k.max(0) as usize, 0); }
    pub fn choose(&self, id: i32, t: &str) { send(self.item(id), CB_SELECTSTRING, usize::MAX, w(t).as_ptr() as isize); }
    pub fn enable(&self, id: i32, on: bool) { unsafe { let h = self.item(id); if (IsWindowEnabled(h) != 0) != on { EnableWindow(h, on as i32); InvalidateRect(self.hwnd(), null(), 1); } } }
    pub fn visible(&self, id: i32, on: bool) { unsafe { ShowWindow(self.item(id), if on { SW_SHOWNA } else { SW_HIDE }); } }
    pub fn move_to(&self, id: i32, x: i32, y: i32, wd: i32, h: i32) { unsafe { MoveWindow(self.item(id), x, y, wd, h, 1); } }
    pub fn redraw(&self, id: i32) { unsafe { InvalidateRect(self.item(id), null(), 0); } }
    pub fn focus(&self, id: i32) { let h = self.item(id); unsafe { SetFocus(h); } send(h, EM_SETSEL, 0, -1); }
    pub fn timer(&self, ms: u32) { unsafe { SetTimer(self.hwnd(), 1, ms, None); } }
    pub fn animate(&self, on: bool) { unsafe { if on { SetTimer(self.hwnd(), 2, 10, None); } else { KillTimer(self.hwnd(), 2); } } }
    pub fn close(&self) { if !self.hwnd().is_null() { unsafe { PostMessageW(self.hwnd(), WM_CLOSE, 0, 0); } } }
    pub fn end(&self, r: i32) { self.result.set(r); self.destroy(); }
    /// The owner is unlocked first; otherwise Windows would bring some other program to the front.
    fn destroy(&self) { self.unlock(); unsafe { DestroyWindow(self.hwnd()); } }
    /// Lets the owner take clicks again, unless another window still holds it.
    fn unlock(&self) { let o = self.locks.replace(null_mut()); if !o.is_null() && !forms().iter().any(|f| f.locks.get() == o) { unsafe { EnableWindow(o, 1); } } }
    pub fn center(&self, over: HWND) { center(self.hwnd(), over); }
    /// Shows the window without waiting for it.
    pub fn show(self: &Rc<Self>, activate: bool) { self.skin(); if let Some(a) = self.act.get() { a.opened(self); } unsafe { ShowWindow(self.hwnd(), if activate { SW_SHOWNORMAL } else { SW_SHOWNOACTIVATE }); if activate { SetForegroundWindow(self.hwnd()); } } if activate { self.first_focus(); } }
    fn first_focus(&self) { unsafe { let f = GetFocus(); if IsChild(self.hwnd(), f) == 0 { let h = GetNextDlgTabItem(self.hwnd(), null_mut(), 0); SetFocus(h); } } }
    /// Shows the window and waits for it, with the owner disabled meanwhile. True if it ended with OK.
    pub fn modal(self: &Rc<Self>, owner: HWND) -> bool {
        unsafe {
            if !place_away(self.hwnd()) { self.center(owner); } self.locks.set(owner); if !owner.is_null() { EnableWindow(owner, 0); } self.show(true); let mut m = zeroed();
            while !self.hwnd().is_null() { let r = GetMessageW(&mut m, null_mut(), 0, 0); if r <= 0 { PostQuitMessage(m.wParam as i32); break; } dispatch(&m); }
            self.unlock(); self.result.get() == OK
        }
    }
    pub fn skin(&self) {
        let h = self.hwnd(); if h.is_null() { return; } title_bar(h); let v: Vec<(HWND, Kind)> = self.all.borrow().iter().map(|c| (c.h, c.kind)).collect();
        for (h, k) in v { match k { Kind::Combo => theme(h, "DarkMode_CFD", "CFD"), Kind::List => skin_list(h), _ => {} } } unsafe { RedrawWindow(h, null(), null_mut(), RDW_INVALIDATE | RDW_ERASE | RDW_ALLCHILDREN | RDW_FRAME); } self.arrow_follow(true);
    }
    fn paint(&self, dc: HDC) {
        let p = pal(); fill(dc, client(self.hwnd()), p.bg); if !self.tabs.borrow().is_empty() { let r = client(self.hwnd()); fill(dc, rect(0, s(35), r.right, s(35) + 1), p.line); }
        for c in self.all.borrow().iter() { if c.kind == Kind::Field && unsafe { GetWindowLongW(c.h, GWL_STYLE) } as u32 & WS_VISIBLE != 0 { let r = grow(place(c.h, self.hwnd()), s(5), s(4)); let off = unsafe { IsWindowEnabled(c.h) } == 0; boxed(dc, r, if off { p.bg } else { p.field }, if unsafe { GetFocus() } == c.h { p.accent } else { p.line }, p.bg); } }
    }
    fn draw_button(&self, d: &NMCUSTOMDRAW, kind: Kind, id: i32) {
        let p = pal(); let (h, r) = (d.hdr.hwndFrom, client(d.hdr.hwndFrom)); let t = window_text(h); let (off, hot, down) = (d.uItemState & CDIS_DISABLED != 0, d.uItemState & CDIS_HOT != 0, d.uItemState & CDIS_SELECTED != 0); let focus = d.uItemState & CDIS_FOCUS != 0 && send(h, WM_QUERYUISTATE, 0, 0) & UISF_HIDEFOCUS as isize == 0; let on = send(h, BM_GETCHECK, 0, 0) == 1;
        buffered(d.hdc, r, |dc| match kind {
            Kind::Check => {
                fill(dc, r, p.bg); let z = s(16); let y = (r.bottom - z) / 2; tick_box(dc, rect(0, y, z, y + z), on);
                let q = rect(z + s(7), 0, r.right, r.bottom); text(dc, &t, q, if off { p.sub } else { p.text }, Face::Normal, LINE); if focus { let x = (q.left + text_width(&t, Face::Normal) + 3).min(r.right); frame(dc, rect(q.left - 3, s(3), x, r.bottom - s(3)), p.sub); }
            }
            Kind::Tab => { fill(dc, r, p.bg); if modern() && (on || hot) { round(dc, rect(s(2), s(2), r.right - s(2), r.bottom - s(4)), s(6), if on { p.sel } else { p.hover }, if on { p.sel } else { p.hover }); } text(dc, &t, if modern() { rect(0, 0, r.right, r.bottom - s(2)) } else { r }, if on || hot { p.text } else { p.sub }, Face::Normal, DT_SINGLELINE | DT_VCENTER | DT_CENTER); if on && !modern() { fill(dc, rect(s(6), r.bottom - s(3), r.right - s(6), r.bottom), p.accent); } if focus { frame(dc, grow(r, -3, -5), p.sub); } }
            _ => {
                let main = id == self.main.get() && !off; boxed(dc, r, if off { p.panel } else if down { p.sel } else if main { if hot { blend(p.accent, 0xffffff, 0.15) } else { p.accent } } else if hot { p.hover } else { p.panel }, if main { p.accent } else { p.line }, p.bg);
                text(dc, &t, r, if off { blend(p.text, p.panel, 0.55) } else if main && !down { p.accent_text } else { p.text }, Face::Normal, DT_SINGLELINE | DT_VCENTER | DT_CENTER); if focus { frame(dc, grow(r, -3, -3), if main { p.accent_text } else { p.sub }); }
            }
        });
    }
}

pub fn window_text(h: HWND) -> String { unsafe { let n = GetWindowTextLengthW(h); let mut b = vec![0u16; n as usize + 2]; GetWindowTextW(h, b.as_mut_ptr(), n + 1); from_w(&b) } }
pub fn place(h: HWND, parent: HWND) -> RECT { unsafe { let mut r: RECT = zeroed(); GetWindowRect(h, &mut r); MapWindowPoints(null_mut(), parent, &mut r as *mut _ as *mut POINT, 2); r } }
pub fn center(h: HWND, over: HWND) {
    unsafe {
        let mut r: RECT = zeroed(); GetWindowRect(h, &mut r); let (x, y) = (r.right - r.left, r.bottom - r.top); let mut i: MONITORINFO = zeroed(); i.cbSize = size_of::<MONITORINFO>() as u32; GetMonitorInfoW(MonitorFromWindow(if over.is_null() { GetForegroundWindow() } else { over }, MONITOR_DEFAULTTOPRIMARY), &mut i); let a = i.rcWork; let mut o = a;
        if !over.is_null() && IsWindowVisible(over) != 0 && IsIconic(over) == 0 { GetWindowRect(over, &mut o); } let px = ((o.left + o.right - x) / 2).min(a.right - x).max(a.left); let py = ((o.top + o.bottom - y) / 2).min(a.bottom - y).max(a.top); SetWindowPos(h, null_mut(), px, py, 0, 0, SWP_NOSIZE | SWP_NOZORDER | SWP_NOACTIVATE);
    }
}
/// The window tests keep everything off the screen.
fn place_away(h: HWND) -> bool { if std::env::var_os("PDM_OFFSCREEN").is_none() { return false; } unsafe { SetWindowPos(h, null_mut(), -6000, 100, 0, 0, SWP_NOSIZE | SWP_NOZORDER | SWP_NOACTIVATE); } true }
pub fn show_at(f: &Rc<Form>, over: HWND, activate: bool) { if !place_away(f.hwnd()) { f.center(over); } f.show(activate); }

thread_local! { pub static ACCEL: Cell<(HWND, HACCEL)> = const { Cell::new((null_mut(), null_mut())) }; }
pub unsafe fn dispatch(m: &MSG) {
    let root = GetAncestor(m.hwnd, GA_ROOT); if forms().iter().any(|f| f.hwnd() == root) { if IsDialogMessageW(root, m) != 0 { return; } } else { let (h, a) = ACCEL.get(); if root == h && !h.is_null() && IsWindowEnabled(h) != 0 && TranslateAcceleratorW(h, a, m) != 0 { return; } } TranslateMessage(m); DispatchMessageW(m);
}

unsafe extern "system" fn form_proc(h: HWND, m: u32, wp: WPARAM, l: LPARAM) -> LRESULT {
    if m == WM_NCCREATE { SetWindowLongPtrW(h, GWLP_USERDATA, (*(l as *const CREATESTRUCTW)).lpCreateParams as isize); return DefWindowProcW(h, m, wp, l); }
    let raw = GetWindowLongPtrW(h, GWLP_USERDATA) as *const Form; if raw.is_null() { return DefWindowProcW(h, m, wp, l); }
    if m == WM_NCDESTROY { SetWindowLongPtrW(h, GWLP_USERDATA, 0); let f = Rc::from_raw(raw); f.hwnd.set(null_mut()); f.unlock(); if let Some(a) = f.act.get() { a.closed(&f); } PostMessageW(null_mut(), WM_NULL, 0, 0); return 0; }
    let Some(f) = (*raw).me.get().and_then(|w| w.upgrade()) else { return DefWindowProcW(h, m, wp, l) }; let p = pal(); let act = f.act.get(); if task_new(h, m) { return 0; }   // its next tick shows it again
    let kind = |c: HWND| f.all.borrow().iter().find(|x| x.h == c).map(|x| (x.kind, x.id)); let brush = |dc: HDC, c: u32| { SetBkColor(dc, c); SetDCBrushColor(dc, c); GetStockObject(DC_BRUSH) as isize };
    match m {
        WM_ERASEBKGND => return 1,
        WM_PAINT => { let mut ps = zeroed(); let dc = BeginPaint(h, &mut ps); buffered(dc, client(h), |d| f.paint(d)); EndPaint(h, &ps); return 0; }
        WM_CTLCOLORSTATIC | WM_CTLCOLOREDIT | WM_CTLCOLORBTN | WM_CTLCOLORLISTBOX => { let dc = wp as HDC; let k = kind(l as HWND).map(|k| k.0); let (t, b) = match k { Some(Kind::Label(i)) => (i.color(), p.bg), Some(Kind::Field) if m == WM_CTLCOLOREDIT => (p.text, p.field), Some(Kind::Field) => (p.sub, p.bg), None => (p.text, p.field), _ => (p.text, p.bg) }; SetTextColor(dc, t); return brush(dc, b); }
        WM_NOTIFY => { let n = &*(l as *const NMHDR); if let Some((k, id)) = kind(n.hwndFrom) { if k == Kind::List { if let Some(r) = act.and_then(|a| a.notify(id, l)) { return r; } } else if n.code == NM_CUSTOMDRAW { let d = &*(l as *const NMCUSTOMDRAW); if d.dwDrawStage == CDDS_PREPAINT { f.draw_button(d, k, id); return CDRF_SKIPDEFAULT as isize; } return 0; } } }
        WM_DRAWITEM => { let d = &*(l as *const DRAWITEMSTRUCT); if let Some(a) = act { buffered(d.hDC, d.rcItem, |dc| a.draw(d.CtlID as i32, dc, d.rcItem)); } return 1; }
        WM_COMMAND => { let (id, code) = ((wp & 0xffff) as i32, (wp >> 16 & 0xffff) as u32); if id >= TAB0 && code == BN_CLICKED { f.show_page(id - TAB0); } if l != 0 && matches!(kind(l as HWND), Some((Kind::Field, _))) && matches!(code, EN_SETFOCUS | EN_KILLFOCUS) { InvalidateRect(h, null(), 0); }
            if let Some(a) = act { a.command(&f, id, code); } if id == CANCEL && code == BN_CLICKED && !f.hwnd().is_null() { f.destroy(); } return 0; }
        DM_GETDEFID => return (f.main.get() as u32 | DC_HASDEFID << 16) as isize,
        WM_TIMER => { if let Some(a) = act { if wp == 2 { a.frame(&f); } else { f.arrow_follow(false); a.tick(&f); } } return 0; }
        WM_WINDOWPOSCHANGED => { let r = DefWindowProcW(h, m, wp, l); f.arrow_follow(false); return r; }
        WM_SYSCOMMAND if wp as u32 & 0xfff0 == HIDE_MENU && !f.arrow.get().is_null() => { PostMessageW(h, WM_COMMAND, (GetWindowLongPtrW(f.arrow.get(), GWLP_USERDATA) >> 4) as usize, 0); return 0; }
        WM_SIZE => { if wp != SIZE_MINIMIZED as usize { if let Some(a) = act { a.resized(&f, (l & 0xffff) as i32, (l >> 16 & 0xffff) as i32); } InvalidateRect(h, null(), 0); } }
        WM_GETMINMAXINFO => { if let Some(a) = act { a.min_max(&f, &mut *(l as *mut MINMAXINFO)); return 0; } }
        WM_CLOSE => { f.destroy(); return 0; }
        WM_APP.. => { if let Some(a) = act { a.message(&f, m, wp, l); } return 0; }
        _ => {}
    }
    DefWindowProcW(h, m, wp, l)
}
