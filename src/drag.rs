//! Dragging finished files out of PDM, into a folder or another program.
use crate::{app, engine::*, sys::*};
use std::{cell::Cell, ffi::c_void, fs, os::windows::{fs::OpenOptionsExt, io::AsRawHandle}, path::{Path, PathBuf}, ptr::null_mut, sync::Arc, thread, time::Duration};
use windows_sys::{core::GUID, Win32::{Foundation::*, Storage::FileSystem::*, System::{Com::*, DataExchange::RegisterClipboardFormatW, Memory::*, Ole::*}, UI::{Shell::{Common::ITEMIDLIST, *}, WindowsAndMessaging::PostMessageW}}};

thread_local! { static BUSY: Cell<bool> = const { Cell::new(false) }; }
/// Whether what is over PDM's windows right now comes from PDM itself.
pub fn busy() -> bool { BUSY.get() }

/// Function `n` of a COM object, and letting go of one.
unsafe fn method(o: *mut c_void, n: usize) -> usize { *(*(o as *const *const usize)).add(n) }
unsafe fn release(o: *mut c_void) { let f: unsafe extern "system" fn(*mut c_void) -> u32 = std::mem::transmute(method(o, 2)); f(o); }

/// Files in the form Windows passes them between programs.
pub struct Files(pub *mut c_void);
impl Drop for Files { fn drop(&mut self) { unsafe { release(self.0); } } }
impl Files {
    pub fn new(v: &[PathBuf]) -> Option<Files> {
        const DATA: GUID = GUID::from_u128(0x0000010e_0000_0000_c000_000000000046); let mut ids: Vec<*mut ITEMIDLIST> = vec![];
        unsafe {
            for p in v { let mut i = null_mut(); if SHParseDisplayName(w(&p.display().to_string()).as_ptr(), null_mut(), &mut i, 0, null_mut()) == 0 && !i.is_null() { ids.push(i); } }
            let (mut all, mut o) = (null_mut(), null_mut()); if !ids.is_empty() && SHCreateShellItemArrayFromIDLists(ids.len() as u32, ids.as_ptr() as *const *const ITEMIDLIST, &mut all) == 0 {
                let bind: unsafe extern "system" fn(*mut c_void, *mut c_void, *const GUID, *const GUID, *mut *mut c_void) -> i32 = std::mem::transmute(method(all, 3)); if bind(all, null_mut(), &BHID_DataObject, &DATA, &mut o) != 0 { o = null_mut(); } release(all);
            }
            for i in ids { ILFree(i); } if o.is_null() { return None; } let f = Files(o); f.prefer_copy(); Some(f)
        }
    }
    /// Without a key held, folders copy, so the download stays where PDM's list says it is. Shift moves, as everywhere in Windows.
    unsafe fn prefer_copy(&self) {
        let g = GlobalAlloc(GMEM_MOVEABLE, 4); let p = GlobalLock(g) as *mut u32; if p.is_null() { return; } *p = DROPEFFECT_COPY; GlobalUnlock(g);
        let f = FORMATETC { cfFormat: RegisterClipboardFormatW(CFSTR_PREFERREDDROPEFFECT) as u16, ptd: null_mut(), dwAspect: DVASPECT_CONTENT, lindex: -1, tymed: TYMED_HGLOBAL as u32 }; let mut m: STGMEDIUM = std::mem::zeroed(); m.tymed = TYMED_HGLOBAL as u32; m.u.hGlobal = g;
        let set: unsafe extern "system" fn(*mut c_void, *const FORMATETC, *const STGMEDIUM, BOOL) -> i32 = std::mem::transmute(method(self.0, 7)); if set(self.0, &f, &m, 1) != 0 { GlobalFree(g); }
    }
}

/// Keeps hold of a file, so it can be found again after it was moved on the same drive.
pub struct Trail { file: fs::File, was: PathBuf }
impl Trail {
    pub fn new(p: &Path) -> Option<Trail> { let file = fs::OpenOptions::new().access_mode(FILE_READ_ATTRIBUTES).share_mode(FILE_SHARE_READ | FILE_SHARE_WRITE | FILE_SHARE_DELETE).custom_flags(FILE_FLAG_BACKUP_SEMANTICS).open(p).ok()?; let was = place(&file)?; Some(Trail { file, was }) }
    /// Where the file is now, if that is somewhere else. The Recycle Bin doesn't count.
    pub fn moved(&self) -> Option<PathBuf> { place(&self.file).filter(|p| *p != self.was && p.exists() && !p.components().any(|c| c.as_os_str().to_string_lossy().starts_with('$'))) }
}
fn place(f: &fs::File) -> Option<PathBuf> { let mut b = vec![0u16; 4096]; let n = unsafe { GetFinalPathNameByHandleW(f.as_raw_handle() as HANDLE, b.as_mut_ptr(), 4096, 0) }; if n == 0 || n >= 4096 { return None; } let s = from_w(&b); Some(match s.strip_prefix(r"\\?\UNC\") { Some(x) => format!(r"\\{x}"), None => s.trim_start_matches(r"\\?\").to_string() }.into()) }

/// A download, where its file was, and where it is now.
pub type Move = (Arc<Item>, PathBuf, PathBuf);

/// Drags the files of these downloads until the button is let go. False if there is no file to drag.
pub fn out(h: HWND, items: &[Arc<Item>]) -> bool {
    if BUSY.get() { return true; } let mut free = true; let mut v: Vec<(Arc<Item>, PathBuf)> = vec![];
    for i in items { let d = i.get(); if d.status == Status::Complete && d.path().exists() { free &= !d.seeding; v.push((i.clone(), d.path())); } }   // what is being shared has to stay
    let Some(f) = Files::new(&v.iter().map(|x| x.1.clone()).collect::<Vec<_>>()) else { return false }; let mut left: Vec<_> = if free { v.into_iter().filter_map(|(i, p)| Some((Trail::new(&p)?, i, p))).collect() } else { vec![] };
    let mut e = 0; BUSY.set(true); let r = unsafe { SHDoDragDrop(h, f.0, null_mut(), DROPEFFECT_COPY | DROPEFFECT_LINK | if free { DROPEFFECT_MOVE } else { 0 }, &mut e) }; BUSY.set(false);
    if r != DRAGDROP_S_DROP || left.is_empty() { return true; }   // what the other side says it did can't be relied on, so look
    let main = app::hwnd() as usize; let _ = thread::Builder::new().stack_size(256 << 10).spawn(move || for _ in 0..240 {   // a move takes its own time, and Windows may ask something first
        left.retain(|(t, i, was)| { let Some(now) = t.moved() else { return true }; let b: *mut Move = Box::into_raw(Box::new((i.clone(), was.clone(), now))); unsafe { if PostMessageW(main as HWND, app::MOVED, 0, b as isize) == 0 { drop(Box::from_raw(b)); } } false }); if left.is_empty() { return; } thread::sleep(Duration::from_millis(250));
    }); true
}
