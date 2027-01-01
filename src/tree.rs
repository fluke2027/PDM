//! The files of a torrent as folders that open, close and can be ticked as a whole.
use crate::{app::size, bt::Meta, engine::{Engine, Item}, ui::*};
use std::{cell::RefCell, collections::HashSet, sync::Arc};
use windows_sys::Win32::{Foundation::*, UI::{Controls::*, Input::KeyboardAndMouse::*, WindowsAndMessaging::HICON}};

/// A folder or a file. Everything in a folder comes right after it, up to `end`.
struct Node { name: String, /** Its number in the torrent; none for a folder. */ file: Option<usize>, size: i64, deep: usize, end: usize, open: bool }
#[derive(Default)] pub struct Tree { all: Vec<Node>, shown: Vec<usize>, /** By the file's number in the torrent. */ pub on: Vec<bool>, files: Vec<usize>, folders: bool }
#[derive(PartialEq, Debug)] pub enum Hit { Arrow, Box, Name }

/// Sorts "Episode 2" before "Episode 10", and doesn't care about capitals.
fn order(name: &str) -> Vec<(u8, usize, String)> {
    let mut v: Vec<(u8, usize, String)> = vec![]; let mut c = name.chars().peekable();
    while let Some(x) = c.next() { if x.is_ascii_digit() { let mut d = String::from(x); while let Some(y) = c.next_if(|y| y.is_ascii_digit()) { d.push(y); } let d = d.trim_start_matches('0').to_string(); v.push((0, d.len(), d)); } else { v.push((1, 0, x.to_lowercase().collect())); } } v
}

impl Tree {
    /// `room` is how many rows fit in the list. If everything fits, all folders are open; otherwise only those that hold nothing but one other folder.
    pub fn new(m: &Meta, on: impl Fn(usize) -> bool, room: usize) -> Tree {
        let mut v: Vec<(Vec<String>, usize)> = m.files.iter().enumerate().filter(|f| !f.1.pad).map(|(i, f)| (f.path.iter().map(|p| p.to_string_lossy().into_owned()).collect(), i)).collect();
        v.sort_by_cached_key(|(p, _)| p.iter().enumerate().map(|(k, n)| (k + 1 == p.len(), order(n), n.clone())).collect::<Vec<_>>());   // folders first
        let mut all: Vec<Node> = vec![]; let mut at: Vec<usize> = vec![];
        for (p, i) in &v {
            let Some((name, dirs)) = p.split_last() else { continue }; let same = at.iter().zip(dirs).take_while(|(n, d)| all[**n].name == **d).count(); let len = all.len(); for n in at.split_off(same) { all[n].end = len; }
            for d in &dirs[same..] { at.push(all.len()); all.push(Node { name: d.clone(), file: None, size: 0, deep: at.len() - 1, end: 0, open: false }); }
            for &n in &at { all[n].size += m.files[*i].len; } let end = all.len() + 1; all.push(Node { name: name.clone(), file: Some(*i), size: m.files[*i].len, deep: at.len(), end, open: false });
        }
        let n = all.len(); for k in at { all[k].end = n; }
        if n <= room { for x in &mut all { x.open = true; } } else { let (mut a, mut b) = (0, n); while a < b && all[a].file.is_none() && all[a].end == b { all[a].open = true; b = all[a].end; a += 1; } }
        let mut t = Tree { on: (0..m.files.len()).map(|i| m.files[i].pad || on(i)).collect(), files: { let mut f: Vec<usize> = v.iter().map(|x| x.1).collect(); f.sort(); f }, folders: all.iter().any(|x| x.file.is_none()), all, shown: vec![] }; t.lay(); t
    }
    fn lay(&mut self) { let mut v = vec![]; let mut k = 0; while let Some(x) = self.all.get(k) { v.push(k); k = if x.file.is_some() || x.open { k + 1 } else { x.end }; } self.shown = v; }
    fn node(&self, r: usize) -> Option<&Node> { self.all.get(*self.shown.get(r)?) }
    /// How many rows there are at the moment.
    pub fn rows(&self) -> usize { self.shown.len() }
    /// The numbers of all files.
    pub fn files(&self) -> &[usize] { &self.files }
    /// The files a row stands for: one, or everything in a folder.
    pub fn of(&self, r: usize) -> Vec<usize> { self.node(r).map_or(vec![], |x| self.all[self.shown[r]..x.end].iter().filter_map(|x| x.file).collect()) }
    pub fn name(&self, r: usize) -> String { self.node(r).map_or(String::new(), |x| x.name.clone()) }
    pub fn size(&self, r: usize) -> i64 { self.node(r).map_or(0, |x| x.size) }
    pub fn icon(&self, r: usize) -> HICON { self.node(r).map_or(std::ptr::null_mut(), |x| if x.file.is_some() { file_icon(&x.name, false) } else { file_icon("x/", false) }) }
    /// How far in a row is, and for a folder whether it is open. None if the torrent has no folders.
    pub fn deep(&self, r: usize) -> Option<(usize, Option<bool>)> { let x = self.node(r).filter(|_| self.folders)?; Some((x.deep, x.file.is_none().then_some(x.open))) }
    /// Whether everything in a row is ticked, and whether anything is.
    pub fn state(&self, r: usize) -> (bool, bool) { let v = self.of(r); (v.iter().all(|&i| self.on[i]), v.iter().any(|&i| self.on[i])) }
    /// How many files are ticked, and their size.
    pub fn chosen(&self, m: &Meta) -> (usize, i64) { self.files.iter().filter(|&&i| self.on[i]).fold((0, 0), |(n, b), &i| (n + 1, b + m.files[i].len)) }
    /// Ticks or unticks rows, all the same way as the first one. A folder that is partly ticked gets ticked. Files that are `fixed` stay as they are.
    pub fn flip(&mut self, rows: &[usize], fixed: &dyn Fn(usize) -> bool) {
        let v: Vec<Vec<usize>> = rows.iter().map(|&r| self.of(r).into_iter().filter(|&i| !fixed(i)).collect::<Vec<_>>()).filter(|v| !v.is_empty()).collect(); let Some(f) = v.first() else { return }; let to = !f.iter().all(|&i| self.on[i]); for i in v.into_iter().flatten() { self.on[i] = to; }
    }
    pub fn fill(&mut self, to: bool, fixed: &dyn Fn(usize) -> bool) { for &i in &self.files { if !fixed(i) { self.on[i] = to; } } }
    /// Opens or closes a folder. True if that changed anything.
    fn open(&mut self, r: usize, to: Option<bool>) -> bool { let Some(&k) = self.shown.get(r) else { return false }; let x = &mut self.all[k]; let to = to.unwrap_or(!x.open); if x.file.is_some() || x.open == to { return false; } x.open = to; self.lay(); true }
    fn parent(&self, r: usize) -> Option<usize> { let d = self.node(r)?.deep; (0..r).rev().find(|&k| self.all[self.shown[k]].deep < d) }
    /// What is at `x`, counted from the left edge of a row.
    pub fn hit(&self, r: usize, x: i32) -> Hit { let (from, folder) = match self.deep(r) { Some((n, o)) => (INDENT * n as i32, o.is_some()), None => (-INDENT, false) }; let x = x - s(6); if folder && x >= s(from) - s(4) && x < s(from + INDENT) { Hit::Arrow } else if x < s(from + INDENT + 20) { Hit::Box } else { Hit::Name } }
}
/// Handles clicks and keys in a list that shows a tree. True if ticks changed.
pub unsafe fn input(t: &RefCell<Tree>, l: LPARAM, fixed: &dyn Fn(usize) -> bool) -> bool {
    let n = &*(l as *const NMHDR); let h = n.hwndFrom; let pick = |r: usize| { let mut x: LVITEMW = std::mem::zeroed(); x.stateMask = LVIS_SELECTED | LVIS_FOCUSED; send(h, LVM_SETITEMSTATE, usize::MAX, &x as *const _ as isize); x.state = x.stateMask; send(h, LVM_SETITEMSTATE, r, &x as *const _ as isize); send(h, LVM_ENSUREVISIBLE, r, 0); };
    let open = |r: usize, to: Option<bool>| { let did = t.borrow_mut().open(r, to); if did { let k = t.borrow().rows(); send(h, LVM_SETITEMCOUNT, k, LVSICF_NOSCROLL as isize); pick(r); windows_sys::Win32::Graphics::Gdi::InvalidateRect(h, std::ptr::null(), 0); } did };
    match n.code {
        NM_CLICK | NM_DBLCLK => {
            let a = &*(l as *const NMITEMACTIVATE); if a.iItem < 0 { return false; } let r = a.iItem as usize; let mut q = RECT { left: LVIR_BOUNDS as i32, top: 0, right: 0, bottom: 0 }; send(h, LVM_GETSUBITEMRECT, r, &mut q as *mut _ as isize); let (hit, folder) = { let t = t.borrow(); (t.hit(r, a.ptAction.x - q.left), matches!(t.deep(r), Some((_, Some(_))))) };
            match hit { Hit::Arrow => { open(r, None); } Hit::Name if n.code == NM_CLICK => {} Hit::Name if folder => { open(r, None); } _ => { t.borrow_mut().flip(&[r], fixed); return true; } }
        }
        LVN_KEYDOWN => {
            let one = || { let k = send(h, LVM_GETNEXTITEM, usize::MAX, LVNI_FOCUSED as isize); (k >= 0).then_some(k as usize) };
            match (*(l as *const NMLVKEYDOWN)).wVKey {
                VK_SPACE => { let (mut v, mut i) = (vec![], -1); loop { let k = send(h, LVM_GETNEXTITEM, i as usize, LVNI_SELECTED as isize); if k <= i { break; } i = k; v.push(k as usize); } t.borrow_mut().flip(&v, fixed); return true; }
                VK_RIGHT => if let Some(r) = one() { open(r, Some(true)); }, VK_LEFT => if let Some(r) = one() { if !open(r, Some(false)) { let p = t.borrow().parent(r); if let Some(p) = p { pick(p); } } }, _ => {}
            }
        } _ => {}
    } false
}

/// The tree of a torrent in the list, with how far its files are. Complete files that are wanted can't be unticked any more.
#[derive(Default)] pub struct Content { now: RefCell<Option<crate::torrent::Files>>, pub tree: RefCell<Tree> }
impl Rows for Content {
    fn cell(&self, r: usize, c: usize) -> String { let t = self.tree.borrow(); match c { 0 => t.name(r), 1 => size(t.size(r)), 2 if self.whole(r) => "Complete".into(), 2 => format!("{}%", (self.part(r).0 * 100.0) as i32), _ if !t.state(r).1 => "Not wanted".into(), _ => size(self.part(r).1) } }
    fn color(&self, r: usize, c: usize) -> u32 { if c == 2 && self.whole(r) { pal().good } else if c == 0 && self.tree.borrow().state(r).1 { pal().text } else { pal().sub } }
    fn tick(&self, r: usize) -> Option<bool> { Some(self.tree.borrow().state(r).0) } fn mixed(&self, r: usize) -> bool { let (all, any) = self.tree.borrow().state(r); any && !all }
    fn icon(&self, r: usize) -> HICON { self.tree.borrow().icon(r) } fn deep(&self, r: usize) -> Option<(usize, Option<bool>)> { self.tree.borrow().deep(r) }
    fn progress(&self, r: usize, c: usize) -> Option<f64> { if c != 2 || self.whole(r) { None } else { Some(self.part(r).0).filter(|p| *p > 0.0) } }
}
impl Content {
    pub fn ready(&self) -> bool { self.now.borrow().is_some() }
    pub fn clear(&self) { *self.now.borrow_mut() = None; *self.tree.borrow_mut() = Tree::default(); }
    /// Brings progress up to date, and the ticks too if `ticks` says so. False if the list of files isn't known yet.
    pub fn pull(&self, eng: &Arc<Engine>, item: &Arc<Item>, list: HWND, ticks: bool) -> bool {
        let Some(n) = eng.torrent_files(item) else { return false };
        if !self.ready() { let t = Tree::new(&n.meta, |i| !n.skip.contains(&i), send(list, LVM_GETCOUNTPERPAGE, 0, 0) as usize); let k = t.rows(); *self.tree.borrow_mut() = t; *self.now.borrow_mut() = Some(n); send(list, LVM_SETITEMCOUNT, k, 0); return true; }
        *self.now.borrow_mut() = Some(n); let (now, mut t) = (self.now.borrow(), self.tree.borrow_mut()); let n = now.as_ref().unwrap(); for i in t.files().to_vec() { if ticks { t.on[i] = !n.skip.contains(&i); } else if Self::done(n, i) { t.on[i] = true; } } true
    }
    fn done(n: &crate::torrent::Files, i: usize) -> bool { n.parts[i] >= 1.0 && !n.skip.contains(&i) && n.meta.files[i].len > 0 }
    /// Everything that is wanted of a row is complete.
    fn whole(&self, r: usize) -> bool { let v = self.tree.borrow().of(r); let n = self.now.borrow(); let Some(n) = n.as_ref() else { return false }; let mut v = v.into_iter().filter(|i| !n.skip.contains(i)).peekable(); v.peek().is_some() && v.all(|i| n.parts[i] >= 1.0) }
    /// How much of a row is here, and how many bytes are still to come. In a folder, files that are left out don't count.
    fn part(&self, r: usize) -> (f64, i64) {
        let (v, n) = (self.tree.borrow().of(r), self.now.borrow()); let Some(n) = n.as_ref() else { return (0.0, 0) }; let left = |i: usize| (n.meta.files[i].len as f64 * (1.0 - n.parts[i].clamp(0.0, 1.0))).ceil() as i64; if let [i] = v[..] { return (n.parts[i], left(i)); }
        let (mut all, mut more) = (0, 0); for i in v { if !n.skip.contains(&i) { all += n.meta.files[i].len; more += left(i); } } (if all > 0 { 1.0 - more as f64 / all as f64 } else { 0.0 }, more)
    }
    /// How many files are ticked, and that in words.
    pub fn total(&self) -> (usize, String) { let (now, t) = (self.now.borrow(), self.tree.borrow()); let Some(n) = now.as_ref() else { return (0, String::new()) }; let (k, b) = t.chosen(&n.meta); (k, format!("{k} of {} files, {}", t.files().len(), size(b))) }
    pub fn fill(&self, to: bool) { let n = self.now.borrow(); if let Some(n) = n.as_ref() { self.tree.borrow_mut().fill(to, &|i| Self::done(n, i)); } }
    /// The files that are not ticked.
    pub fn skip(&self) -> HashSet<usize> { let t = self.tree.borrow(); t.files().iter().copied().filter(|&i| !t.on[i]).collect() }
    pub unsafe fn input(&self, l: LPARAM) -> bool { input(&self.tree, l, &|i| self.now.borrow().as_ref().is_some_and(|n| Self::done(n, i))) }
}
