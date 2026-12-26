//! Runs a torrent as a PDM download: gets its details, fetches the chosen files, and shares them afterwards.
use crate::{bt::{self, Magnet, Meta, Store}, config::Settings, engine::*, http::Error, swarm::{self, Options, Swarm}, sys::*};
use std::{collections::HashSet, fs, net::SocketAddr, path::PathBuf, sync::Arc, time::{Duration, Instant}};

pub fn options(c: &Settings, routers: Vec<String>) -> Options { let port = c.listen_port as u16; let open = c.listen_on && swarm::listen(SocketAddr::from(([0, 0, 0, 0], port))).is_some(); Options { peers: c.torrent_peers as usize, dht: c.dht, port, open, agent: c.agent.clone(), proxy: c.proxy_settings(), routers } }

impl Engine {
    fn torrents(&self) -> PathBuf { self.home.join("torrents") }
    fn meta_path(&self, h: &[u8; 20]) -> PathBuf { self.torrents().join(format!("{}.torrent", bt::hex(h))) }
    fn have_path(&self, i: &Item) -> PathBuf { self.torrents().join(format!("{}.have", i.id)) }
    /// Keeps a torrent's description, so it doesn't have to be fetched again.
    pub fn keep_meta(&self, m: &Meta, trackers: &[String]) { let _ = fs::create_dir_all(self.torrents()); let p = self.meta_path(&m.hash); if !p.exists() { let _ = fs::write(p, m.save(trackers)); } }
    pub fn saved_meta(&self, h: &[u8; 20]) -> Option<(Meta, Vec<String>)> { bt::torrent(&fs::read(self.meta_path(h)).ok()?).ok().filter(|x| x.0.hash == *h) }
    fn swarm_for(self: &Arc<Self>, i: &Arc<Item>, m: &Magnet, c: &Settings) -> Arc<Swarm> {
        let (meta, more) = self.saved_meta(&m.hash).map_or((None, vec![]), |x| (Some(x.0), x.1)); let mut t = m.trackers.clone(); for x in more { if !t.contains(&x) { t.push(x); } } let (e, x, e2) = (Arc::downgrade(self), i.clone(), Arc::downgrade(self));
        Swarm::new(m.hash, &t, meta, options(c, self.routers.lock().unwrap().clone()), Box::new(move |n, s| if let Some(e) = e.upgrade() { e.charge(&x, n, s) }), Box::new(move |n, s| if let Some(e) = e2.upgrade() { e.uploads.take(n, s) }))
    }

    /// Shares a finished torrent until it is stopped or has given back enough.
    pub fn seed(self: &Arc<Self>, i: &Arc<Item>) {
        let d = i.get().clone(); if d.status != Status::Complete || d.kind != "torrent" || i.swarm().is_some() { return; } let Ok(m) = Magnet::parse(&d.url) else { return }; let Some((meta, _)) = self.saved_meta(&m.hash) else { return }; if !d.path().exists() { i.get().seed = false; return; }
        let s = self.swarm_for(i, &m, &self.cfg()); let skip = bt::parse_skip(&d.skip); let whole = whole(&meta, &skip); let meta = Arc::new(meta); let store = Store::new(meta, d.path(), skip); s.begin(store, whole.clone(), whole, d.uploaded); *i.swarm.lock().unwrap() = Some(s.clone()); { let mut d = i.get(); d.seed = true; d.seeding = true; } s.start(); self.touch();
    }
    /// Stops sharing. `for_good` means it won't start again by itself next time.
    pub fn unseed(&self, i: &Item, for_good: bool) { if !i.get().seeding { return; } let s = i.swarm.lock().unwrap().take(); if let Some(s) = s { s.close(); i.get().uploaded = s.uploaded(); } let mut d = i.get(); d.seeding = false; if for_good { d.seed = false; } drop(d); self.touch(); }
    pub(crate) fn resume_seeding(self: &Arc<Self>) { if self.cfg().seed_on { for i in self.items() { if i.get().seed { self.seed(&i); } } } }
    /// Updates what has been uploaded, and stops torrents that have given back enough. True if any are being shared.
    pub(crate) fn watch_seeds(&self, c: &Settings) -> bool { let mut any = false; for i in self.items() { let Some(s) = i.swarm() else { continue }; let up = s.uploaded(); let over = { let mut d = i.get(); d.uploaded = up; if !d.seeding { continue; } up as f64 >= d.size as f64 * c.seed_percent as f64 / 100.0 }; if over { self.unseed(&i, true); } else { any = true; } } any }

    pub(crate) fn clear_part(&self, i: &Item, d: &Data) { let p = i.part(d); if p.is_dir() { let _ = fs::remove_dir_all(&p); } else { let _ = fs::remove_file(&p); } let _ = fs::remove_file(self.have_path(i)); }
    pub(crate) fn discard(&self, i: &Item, d: &Data, files: bool) {
        self.clear_part(i, d); let Ok(m) = Magnet::parse(&d.url) else { return }; if d.status == Status::Complete && files { if let Some((meta, _)) = self.saved_meta(&m.hash) { Store::new(Arc::new(meta), d.path(), HashSet::new()).delete(); } } let _ = fs::remove_file(self.meta_path(&m.hash));
    }
}
/// Pieces that lie completely within files that were downloaded.
fn whole(m: &Meta, skip: &HashSet<usize>) -> Vec<bool> { let mut v = vec![true; m.pieces()]; for i in skip { if let Some(f) = m.files.get(*i).filter(|f| f.len > 0) { v[(f.start / m.piece) as usize..=((f.start + f.len - 1) / m.piece) as usize].fill(false); } } v }

impl Transfer {
    pub(crate) fn torrent(self: &Arc<Self>, d: Data, c: &Settings) -> Result<(), Error> {
        let m = Magnet::parse(&d.url).map_err(Error::Fatal)?; let s = self.eng.swarm_for(&self.item, &m, c); *self.item.swarm.lock().unwrap() = Some(s.clone()); let r = self.share(&s, &m, c); let keep = r.is_ok() && c.seed_on && s.uploaded() * 100 < self.item.get().size * c.seed_percent as i64;
        { let mut d = self.item.get(); d.uploaded = s.uploaded(); d.seed = keep; d.seeding = keep; } if !keep { s.close(); *self.item.swarm.lock().unwrap() = None; if let (Err(_), Some(x)) = (&r, s.store()) { self.remember(&s, x); } } r
    }
    fn remember(&self, s: &Swarm, x: &Store) { if x.sync().is_ok() { let p = self.eng.have_path(&self.item); let t = p.with_extension("new"); if fs::write(&t, swarm::pack(&s.have())).is_ok() { let _ = fs::rename(t, p); } } }
    fn pause(&self, s: &Swarm, ms: u64) -> Result<(), Error> { if let Some(e) = s.error() { return Err(e); } if self.stop.sleep(Duration::from_millis(ms)) { Ok(()) } else { Err(Error::Stopped) } }

    fn share(self: &Arc<Self>, s: &Arc<Swarm>, m: &Magnet, c: &Settings) -> Result<(), Error> {
        let meta = match s.meta() { Some(x) => x, None => { s.start(); loop { if let Some(x) = s.meta() { break x; } self.pause(s, 100)?; } } }; self.eng.keep_meta(&meta, &m.trackers);
        let d = { let mut d = self.item.get(); if !d.name_fixed { d.file = meta.name.clone(); d.name_fixed = true; if d.category == crate::config::GENERAL && meta.single { d.category = c.category_of(&d.file); } } d.clone() }; let skip = bt::parse_skip(&d.skip); let want = meta.wanted(&skip); if !want.contains(&true) { return Err(Error::Fatal("No files are chosen in this torrent.".into())); }
        let base = self.item.part(&d); let store = Store::new(meta.clone(), base.clone(), skip.clone()); let size: i64 = (0..meta.pieces()).filter(|&i| want[i]).map(|i| meta.size_of(i)).sum(); let mut have = vec![false; meta.pieces()]; let show = |pos: i64, n: usize, doing: Doing| { let mut d = self.item.get(); d.size = size; d.resumable = true; d.parts = (n as u32, want.iter().filter(|w| **w).count() as u32); d.segments = vec![Segment { start: 0, pos: pos.min(size), end: size - 1, reserved: pos, active: true, doing }]; };
        if base.exists() { match fs::read(self.eng.have_path(&self.item)).ok().filter(|b| b.len() == meta.pieces().div_ceil(8)) { Some(b) => have = swarm::unpack(&b, meta.pieces()), None => { let (mut n, mut pos) = (0, 0); self.item.get().status = Status::Downloading; for i in 0..meta.pieces() { if self.stop.stopped() { return Err(Error::Stopped); } if want[i] { if store.check(i).unwrap_or(false) { have[i] = true; n += 1; pos += meta.size_of(i); } if i % 8 == 0 { show(pos, n, Doing::Checking); } } } } } }
        let got: i64 = (0..meta.pieces()).filter(|&i| want[i] && have[i]).map(|i| meta.size_of(i)).sum(); if free_space(&d.folder).is_some_and(|f| (f as i64) < size - got) { return Err(Error::Fatal("There isn't enough free space on this drive.".into())); }
        show(got, 0, Doing::Receiving); s.begin(store, have, want.clone(), d.uploaded); if s.stop.stopped() { return Err(Error::Stopped); } if !s.running() { s.start(); } self.item.get().status = Status::Downloading; self.eng.touch(); let (mut saved, mut last) = (Instant::now(), 0);
        while s.left() > 0 { self.pause(s, 80)?; let (b, n, _) = s.progress(); show(b, n as usize, Doing::Receiving); self.item.get().uploaded = s.uploaded(); if n != last && saved.elapsed() > Duration::from_secs(5) { self.remember(s, s.store().unwrap()); saved = Instant::now(); last = n; } }
        if let Some(e) = s.error() { return Err(e); } show(size, want.iter().filter(|w| **w).count(), Doing::Receiving); let x = s.store().unwrap(); x.finish()?; for (i, f) in meta.files.iter().enumerate() { if !skip.contains(&i) && !f.pad { if self.stop.stopped() { return Err(Error::Stopped); } mark_of_the_web(&x.path(i)); } } let d = self.item.get().clone(); x.relocate(|| { self.place(&d, &base)?; Ok::<_, Error>(self.item.get().path()) })?; s.keep_only({ let w = whole(&meta, &skip); move |i| w[i] });
        let mut total = 0; for (i, f) in meta.files.iter().enumerate() { if !skip.contains(&i) && !f.pad { total += f.len; } } self.item.get().size = total; let _ = fs::remove_file(self.eng.have_path(&self.item)); Ok(())
    }
}
