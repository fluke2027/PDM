//! Torrent files and magnet links: the bencode format, metadata, and where each byte belongs on disk.
//! Written from the public BitTorrent specifications (BEP 3, 9, 12, 47).
use crate::{http::{safe_name, unescape}, sys::*};
use std::{collections::{HashMap, HashSet}, fs, io, os::windows::fs::{FileExt, OpenOptionsExt}, path::PathBuf, ptr::null_mut, sync::{atomic::{AtomicBool, Ordering::*}, Arc, Mutex, RwLock}};
use windows_sys::Win32::Security::Cryptography::*;

#[derive(Clone, Debug, PartialEq)] pub enum Ben { Int(i64), Str(Vec<u8>), List(Vec<Ben>), Dict(Vec<(Vec<u8>, Ben)>) }
/// Most values one message may hold. Tiny ones take far more memory than their two bytes.
const LIMIT: u32 = 3_000_000;
impl Ben {
    /// Reads one value; returns it and how many bytes it took.
    pub fn read(b: &[u8]) -> Option<(Ben, usize)> { let mut i = 0; let v = Self::value(b, &mut i, 0, &mut LIMIT.clone())?; Some((v, i)) }
    fn value(b: &[u8], i: &mut usize, depth: usize, left: &mut u32) -> Option<Ben> {
        if depth > 24 { return None; } *left = left.checked_sub(1)?;
        match *b.get(*i)? {
            b'i' => { *i += 1; let e = b[*i..].iter().take(22).position(|&c| c == b'e')?; let n = std::str::from_utf8(&b[*i..*i + e]).ok()?.parse().ok()?; *i += e + 1; Some(Ben::Int(n)) }
            b'l' => { *i += 1; let mut v = vec![]; while *b.get(*i)? != b'e' { v.push(Self::value(b, i, depth + 1, left)?); } *i += 1; Some(Ben::List(v)) }
            b'd' => { *i += 1; let mut v = vec![]; while *b.get(*i)? != b'e' { let k = Self::text(b, i)?; v.push((k, Self::value(b, i, depth + 1, left)?)); } *i += 1; Some(Ben::Dict(v)) }
            _ => Self::text(b, i).map(Ben::Str),
        }
    }
    fn text(b: &[u8], i: &mut usize) -> Option<Vec<u8>> { let c = b.get(*i..)?.iter().take(12).position(|&c| c == b':')?; let n: usize = std::str::from_utf8(&b[*i..*i + c]).ok().filter(|s| s.bytes().all(|c| c.is_ascii_digit()))?.parse().ok()?; let a = *i + c + 1; let v = b.get(a..a.checked_add(n)?)?.to_vec(); *i = a + n; Some(v) }
    pub fn write(&self, o: &mut Vec<u8>) { let s = |v: &[u8], o: &mut Vec<u8>| { o.extend(format!("{}:", v.len()).bytes()); o.extend(v); }; match self { Ben::Int(n) => o.extend(format!("i{n}e").bytes()), Ben::Str(v) => s(v, o), Ben::List(v) => { o.push(b'l'); for x in v { x.write(o); } o.push(b'e'); } Ben::Dict(v) => { o.push(b'd'); for (k, x) in v { s(k, o); x.write(o); } o.push(b'e'); } } }
    pub fn bytes(&self) -> Vec<u8> { let mut o = vec![]; self.write(&mut o); o }
    pub fn get(&self, k: &str) -> Option<&Ben> { if let Ben::Dict(v) = self { v.iter().find(|x| x.0 == k.as_bytes()).map(|x| &x.1) } else { None } }
    pub fn int(&self) -> Option<i64> { if let Ben::Int(n) = self { Some(*n) } else { None } }
    pub fn str(&self) -> Option<&[u8]> { if let Ben::Str(s) = self { Some(s) } else { None } }
    pub fn list(&self) -> &[Ben] { if let Ben::List(v) = self { v } else { &[] } }
    pub fn dict(v: Vec<(&str, Ben)>) -> Ben { let mut v: Vec<_> = v.into_iter().map(|(k, x)| (k.as_bytes().to_vec(), x)).collect(); v.sort_by(|a, b| a.0.cmp(&b.0)); Ben::Dict(v) }
}
/// The exact bytes of the "info" part, which the torrent's identity is computed from.
fn info_span(b: &[u8]) -> Option<&[u8]> { if b.first() != Some(&b'd') { return None; } let mut i = 1; while *b.get(i)? != b'e' { let k = Ben::text(b, &mut i)?; let a = i; Ben::value(b, &mut i, 1, &mut LIMIT.clone())?; if k == b"info" { return Some(&b[a..i]); } } None }

pub struct Sha1(BCRYPT_HASH_HANDLE);
impl Sha1 {
    #[allow(clippy::new_without_default)] pub fn new() -> Sha1 { let mut h = null_mut(); unsafe { BCryptCreateHash(BCRYPT_SHA1_ALG_HANDLE, &mut h, null_mut(), 0, null_mut(), 0, 0); } Sha1(h) }
    pub fn add(&mut self, b: &[u8]) { unsafe { BCryptHashData(self.0, b.as_ptr(), b.len() as u32, 0); } }
    pub fn done(self) -> [u8; 20] { let mut o = [0; 20]; unsafe { BCryptFinishHash(self.0, o.as_mut_ptr(), 20, 0); } o }
    pub fn of(b: &[u8]) -> [u8; 20] { let mut s = Sha1::new(); s.add(b); s.done() }
}
impl Drop for Sha1 { fn drop(&mut self) { unsafe { BCryptDestroyHash(self.0); } } }
pub fn hex(h: &[u8]) -> String { h.iter().map(|b| format!("{b:02x}")).collect() }

#[derive(Clone, Debug)] pub struct Entry { pub path: PathBuf, pub len: i64, pub start: i64, /** Filler between files; never saved. */ pub pad: bool }
#[derive(Clone, Debug)] pub struct Meta { pub hash: [u8; 20], pub name: String, pub piece: i64, pub sums: Vec<[u8; 20]>, pub files: Vec<Entry>, pub total: i64, pub single: bool, pub private: bool, pub info: Vec<u8> }
impl Meta {
    pub fn from_info(raw: &[u8]) -> Result<Meta, String> {
        let bad = || "This torrent is damaged.".to_string(); let (d, n) = Ben::read(raw).ok_or_else(bad)?; if n != raw.len() { return Err(bad()); } let Some(sums) = d.get("pieces").and_then(|p| p.str()) else { return Err(if d.get("meta version").is_some() { "This is a version 2 torrent, which PDM can't download yet.".into() } else { bad() }) };
        let text = |b: &[u8]| String::from_utf8_lossy(b).into_owned(); let pick = |d: &Ben, k: &str| d.get(&format!("{k}.utf-8")).or(d.get(k)).cloned(); let name = pick(&d, "name").and_then(|n| n.str().map(text)).map(|n| safe_name(&n)).ok_or_else(bad)?; let piece = d.get("piece length").and_then(|p| p.int()).filter(|p| (1..=256 << 20).contains(p)).ok_or_else(bad)?;
        let (mut files, mut total, mut seen, mut next) = (vec![], 0i64, HashSet::new(), HashMap::<String, u32>::new()); let single = d.get("files").is_none();
        if single { let len = d.get("length").and_then(|l| l.int()).filter(|l| *l > 0).ok_or_else(bad)?; files.push(Entry { path: name.clone().into(), len, start: 0, pad: false }); total = len; }
        else { for f in d.get("files").unwrap().list() {
            let len = f.get("length").and_then(|l| l.int()).filter(|l| *l >= 0).ok_or_else(bad)?; let pad = f.get("attr").and_then(|a| a.str()).is_some_and(|a| a.contains(&b'p')); let p = pick(f, "path").ok_or_else(bad)?;
            // Every part of the path is cleaned, so a torrent can't write outside its own folder.
            let mut path: PathBuf = p.list().iter().filter_map(|x| x.str()).filter(|x| !x.is_empty()).map(|x| safe_name(&text(x))).collect(); if path.as_os_str().is_empty() { path = "file".into(); } if !pad && !seen.insert(path.to_string_lossy().to_lowercase()) { let stem = path.clone(); let k = next.entry(stem.to_string_lossy().to_lowercase()).or_insert(2); loop { path = stem.with_file_name(format!("{k} {}", stem.file_name().unwrap().to_string_lossy())); *k += 1; if seen.insert(path.to_string_lossy().to_lowercase()) { break; } } }
            files.push(Entry { path, len, start: total, pad }); total = total.checked_add(len).filter(|t| *t < 1 << 50).ok_or_else(bad)?; if files.len() > 200_000 { return Err(bad()); }
        } }
        if total <= 0 || sums.len() % 20 != 0 || sums.len() as i64 / 20 != (total + piece - 1) / piece || sums.len() / 20 > 4_000_000 { return Err(bad()); }
        Ok(Meta { hash: Sha1::of(raw), name, piece, sums: sums.chunks(20).map(|c| c.try_into().unwrap()).collect(), files, total, single, private: d.get("private").and_then(|p| p.int()) == Some(1), info: raw.to_vec() })
    }
    pub fn size_of(&self, i: usize) -> i64 { self.piece.min(self.total - i as i64 * self.piece) }
    pub fn pieces(&self) -> usize { self.sums.len() }
    /// The pieces at both ends of every file that isn't skipped: a hundredth of the file at each end, and at least one. Players look there first.
    pub fn edges(&self, skip: &HashSet<usize>) -> Vec<bool> { let mut v = vec![false; self.pieces()]; for (i, f) in self.files.iter().enumerate() { if !skip.contains(&i) && !f.pad && f.len > 0 { let (a, b) = ((f.start / self.piece) as usize, ((f.start + f.len - 1) / self.piece) as usize); let n = ((f.len / 100 + self.piece - 1) / self.piece).max(1) as usize; v[a..=(a + n - 1).min(b)].fill(true); v[(b + 1).saturating_sub(n).max(a)..=b].fill(true); } } v }
    /// How much of each file is in the pieces that are there.
    pub fn parts(&self, have: &[bool]) -> Vec<f64> { self.files.iter().map(|f| if f.len == 0 { 1.0 } else { let mut n = 0; for i in f.start / self.piece..=(f.start + f.len - 1) / self.piece { if have.get(i as usize) == Some(&true) { n += ((i + 1) * self.piece).min(f.start + f.len) - (i * self.piece).max(f.start); } } n as f64 / f.len as f64 }).collect() }
    /// Which pieces are needed for the files that aren't skipped.
    pub fn wanted(&self, skip: &HashSet<usize>) -> Vec<bool> { let mut v = vec![false; self.pieces()]; for (i, f) in self.files.iter().enumerate() { if !skip.contains(&i) && !f.pad && f.len > 0 { v[(f.start / self.piece) as usize..=((f.start + f.len - 1) / self.piece) as usize].fill(true); } } v }
    /// A .torrent file with this content.
    pub fn save(&self, trackers: &[String]) -> Vec<u8> { let mut o = b"d".to_vec(); if !trackers.is_empty() { o.extend(b"13:announce-list"); Ben::List(trackers.iter().map(|t| Ben::List(vec![Ben::Str(t.as_bytes().to_vec())])).collect()).write(&mut o); } o.extend(b"4:info"); o.extend(&self.info); o.push(b'e'); o }
}
/// Reads a .torrent file.
pub fn torrent(b: &[u8]) -> Result<(Meta, Vec<String>), String> {
    let raw = info_span(b).ok_or("This isn't a torrent file.")?; let m = Meta::from_info(raw)?; let d = Ben::read(b).ok_or("This torrent is damaged.")?.0; let mut t: Vec<String> = vec![]; let one = d.get("announce").into_iter().chain(d.get("announce-list").map_or(&[][..], |l| l.list()).iter().flat_map(|x| x.list())); for u in one { if let Some(u) = u.str().map(|u| String::from_utf8_lossy(u).trim().to_string()) { if tracker(&u) && !t.contains(&u) && t.len() < 60 { t.push(u); } } } Ok((m, t))
}
fn tracker(u: &str) -> bool { let u = u.to_ascii_lowercase(); u.starts_with("http://") || u.starts_with("https://") || u.starts_with("udp://") }

#[derive(Clone, Debug, PartialEq)] pub struct Magnet { pub hash: [u8; 20], pub name: String, pub trackers: Vec<String> }
pub fn is_magnet(s: &str) -> bool { s.trim().get(..8).is_some_and(|p| p.eq_ignore_ascii_case("magnet:?")) }
impl Magnet {
    pub fn parse(s: &str) -> Result<Magnet, String> {
        if !is_magnet(s) { return Err("This isn't a magnet link.".into()); } let (mut hash, mut name, mut trackers, mut v2) = (None, String::new(), vec![], false);
        for p in s.trim()[8..].split('&') { let Some((k, v)) = p.split_once('=') else { continue }; let v = unescape(&v.replace('+', " ")); match k.to_ascii_lowercase().split('.').next().unwrap() { "xt" => if let Some(h) = v.to_ascii_lowercase().strip_prefix("urn:btih:") { hash = hash.or(Self::hash(h)); } else if v.to_ascii_lowercase().starts_with("urn:btmh:") { v2 = true; }, "dn" => name = safe_name(&v), "tr" if tracker(&v) && trackers.len() < 60 && !trackers.contains(&v) => trackers.push(v), _ => {} } }
        Ok(Magnet { hash: hash.ok_or(if v2 { "This is a version 2 torrent, which PDM can't download yet." } else { "This magnet link is incomplete." })?, name, trackers })
    }
    fn hash(h: &str) -> Option<[u8; 20]> { let mut o = [0; 20]; if h.len() == 40 && h.is_ascii() { for (i, o) in o.iter_mut().enumerate() { *o = u8::from_str_radix(&h[2 * i..2 * i + 2], 16).ok()?; } Some(o) } else if h.len() == 32 { let (mut n, mut k, mut i) = (0u32, 0, 0); for c in h.bytes() { n = n << 5 | match c { b'a'..=b'z' => c - b'a', b'2'..=b'7' => c - b'2' + 26, _ => return None } as u32; k += 5; if k >= 8 { k -= 8; o[i] = (n >> k) as u8; i += 1; n &= (1 << k) - 1; } } Some(o) } else { None } }
    pub fn text(&self) -> String { let e = |s: &str| s.bytes().map(|b| if b.is_ascii_alphanumeric() || b"-._~".contains(&b) { (b as char).to_string() } else { format!("%{b:02X}") }).collect::<String>(); let mut s = format!("magnet:?xt=urn:btih:{}", hex(&self.hash)); if !self.name.is_empty() { s += &format!("&dn={}", e(&self.name)); } for t in &self.trackers { s += &format!("&tr={}", e(t)); } s }
}
pub fn show_skip(s: &HashSet<usize>) -> String { let mut v: Vec<_> = s.iter().copied().collect(); v.sort(); v.iter().map(|i| i.to_string()).collect::<Vec<_>>().join(",") }
pub fn parse_skip(s: &str) -> HashSet<usize> { s.split(',').filter_map(|x| x.parse().ok()).collect() }

/// Reads and writes torrent data. Parts that belong to skipped files go to temporary files that are deleted at the end.
pub struct Store { pub meta: Arc<Meta>, base: Mutex<PathBuf>, skip: Mutex<HashSet<usize>>, open: Mutex<Vec<(usize, bool, Arc<fs::File>)>>, gate: RwLock<()>, /** Finished: nothing is written any more. */ frozen: AtomicBool }
impl Store {
    pub fn new(meta: Arc<Meta>, base: PathBuf, skip: HashSet<usize>) -> Store { Store { meta, base: Mutex::new(base), skip: Mutex::new(skip), open: Mutex::default(), gate: RwLock::default(), frozen: AtomicBool::new(false) } }
    fn skips(&self, i: usize) -> bool { self.skip.lock().unwrap().contains(&i) }
    /// Changes which files are skipped. What is already there moves between the file and its temporary place; if one can't move, all go back.
    pub fn choose(&self, new: &HashSet<usize>) -> io::Result<()> {
        let _g = self.gate.write().unwrap(); self.close(); if self.meta.single { return Ok(()); } let old = self.skip.lock().unwrap().clone(); let b = self.base.lock().unwrap().clone(); let mut moved: Vec<(PathBuf, PathBuf)> = vec![];
        for (i, f) in self.meta.files.iter().enumerate() {
            if f.pad || old.contains(&i) == new.contains(&i) { continue; } let (real, aside) = (b.join(&f.path), b.join(format!("~skipped-{i}"))); let (from, to) = if new.contains(&i) { (real, aside) } else { (aside, real) }; if !from.exists() { continue; }
            let r = to.parent().map_or(Ok(()), fs::create_dir_all).and_then(|_| fs::rename(&from, &to)); if let Err(e) = r { for (from, to) in moved.iter().rev() { let _ = fs::rename(to, from); } return Err(e); } moved.push((from, to));
        } *self.skip.lock().unwrap() = new.clone(); Ok(())
    }
    pub fn path(&self, i: usize) -> PathBuf { let b = self.base.lock().unwrap(); if self.meta.single { b.clone() } else if self.skips(i) { b.join(format!("~skipped-{i}")) } else { b.join(&self.meta.files[i].path) } }
    fn file(&self, i: usize, write: bool) -> io::Result<Arc<fs::File>> {
        let mut o = self.open.lock().unwrap(); if let Some(k) = o.iter().position(|x| x.0 == i && (x.1 || !write)) { let x = o.remove(k); let f = x.2.clone(); o.push(x); return Ok(f); } let p = self.path(i);
        let f = if write { if let Some(d) = p.parent() { fs::create_dir_all(d)?; } let f = fs::OpenOptions::new().read(true).write(true).create(true).truncate(false).share_mode(7).open(&p)?; let n = self.meta.files[i].len as u64; if f.metadata()?.len() != n { make_sparse(&f); f.set_len(n)?; } f } else { fs::OpenOptions::new().read(true).share_mode(7).open(&p)? };
        let f = Arc::new(f); if o.len() >= 48 { o.remove(0); } o.push((i, write, f.clone())); Ok(f)
    }
    fn each(&self, at: i64, len: usize, mut f: impl FnMut(usize, u64, std::ops::Range<usize>) -> io::Result<()>) -> io::Result<()> {
        let _g = self.gate.read().unwrap();
        let end = at + len as i64; let fs = &self.meta.files; let mut i = fs.partition_point(|x| x.start + x.len <= at); while i < fs.len() && fs[i].start < end { let x = &fs[i]; let (a, b) = (at.max(x.start), end.min(x.start + x.len)); if b > a { f(i, (a - x.start) as u64, (a - at) as usize..(b - at) as usize)?; } i += 1; } Ok(())
    }
    /// False if it came too late, when the torrent was already finished without it.
    pub fn write(&self, at: i64, b: &[u8]) -> io::Result<bool> { let mut late = false; self.each(at, b.len(), |i, o, r| { late = self.frozen.load(Acquire); if late || self.meta.files[i].pad { return Ok(()); } let f = self.file(i, true)?; let (mut o, mut b) = (o, &b[r]); while !b.is_empty() { let n = f.seek_write(b, o)?; if n == 0 { return Err(io::ErrorKind::WriteZero.into()); } b = &b[n..]; o += n as u64; } Ok(()) }).map(|_| !late) }
    pub fn read(&self, at: i64, b: &mut [u8]) -> io::Result<()> { let n = b.len(); self.each(at, n, |i, o, r| { let b = &mut b[r]; if self.meta.files[i].pad { b.fill(0); return Ok(()); } let f = self.file(i, false)?; let (mut o, mut k) = (o, 0); while k < b.len() { let n = f.seek_read(&mut b[k..], o)?; if n == 0 { return Err(io::ErrorKind::UnexpectedEof.into()); } k += n; o += n as u64; } Ok(()) }) }
    pub fn check(&self, i: usize) -> io::Result<bool> { let (mut at, mut left) = (i as i64 * self.meta.piece, self.meta.size_of(i)); let mut b = vec![0; left.min(256 << 10) as usize]; let mut h = Sha1::new(); while left > 0 { let n = left.min(b.len() as i64) as usize; self.read(at, &mut b[..n])?; h.add(&b[..n]); at += n as i64; left -= n as i64; } Ok(h.done() == self.meta.sums[i]) }
    pub fn sync(&self) -> io::Result<()> { let v: Vec<_> = self.open.lock().unwrap().iter().filter(|x| x.1).map(|x| x.2.clone()).collect(); for f in v { f.sync_data()?; } Ok(()) }
    pub fn close(&self) { self.open.lock().unwrap().clear(); }
    /// Creates empty files, removes the leftovers of skipped ones, and closes everything.
    pub fn finish(&self) -> io::Result<()> { { let _g = self.gate.write().unwrap(); self.frozen.store(true, Release); } self.sync()?; self.close(); for (i, f) in self.meta.files.iter().enumerate() { if f.pad { continue; } if self.skips(i) { let p = self.path(i); if !self.meta.single && p.exists() { fs::remove_file(p)?; } } else if f.len == 0 { let p = self.path(i); if let Some(d) = p.parent() { fs::create_dir_all(d)?; } if !p.exists() { fs::File::create(p)?; } } } Ok(()) }
    /// Runs `f`, which renames the data, while nobody is reading it. `f` returns the new place.
    pub fn relocate<E>(&self, f: impl FnOnce() -> Result<PathBuf, E>) -> Result<(), E> { let _g = self.gate.write().unwrap(); self.close(); let p = f()?; *self.base.lock().unwrap() = p; Ok(()) }
    /// Deletes this torrent's own files, and folders that end up empty. Anything else in there stays.
    pub fn delete(&self) { self.close(); let b = self.base.lock().unwrap().clone(); if self.meta.single { let _ = fs::remove_file(&b); return; } let mut dirs = HashSet::new(); for (i, f) in self.meta.files.iter().enumerate() { let _ = fs::remove_file(b.join(&f.path)); let _ = fs::remove_file(b.join(format!("~skipped-{i}"))); let mut d = f.path.parent(); while let Some(x) = d.filter(|x| !x.as_os_str().is_empty()) { dirs.insert(b.join(x)); d = x.parent(); } } let mut v: Vec<_> = dirs.into_iter().collect(); v.sort_by_key(|d| std::cmp::Reverse(d.components().count())); for d in v { let _ = fs::remove_dir(d); } let _ = fs::remove_dir(b); }
}
