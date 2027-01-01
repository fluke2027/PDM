//! Segmented downloads, the queue, the scheduler, and the saved list.
use crate::{config::{own_downloads, After, Login, Settings}, http::{self, Error, Request, Stop}, bt, net::{self, Body}, swarm::{self, Swarm}, sys::*, xml::Node, portable::follow, tube};
use std::{collections::{HashMap, HashSet}, fs, io, os::windows::fs::{FileExt, OpenOptionsExt}, path::{Path, PathBuf}, sync::{atomic::{AtomicBool, AtomicI64, AtomicU32, Ordering::*}, Arc, Condvar, Mutex, MutexGuard}, thread, time::{Duration, Instant}};

#[derive(Clone, Copy, PartialEq, Eq, Debug, PartialOrd, Ord)]
pub enum Status { Paused, Queued, Connecting, Downloading, Complete, Error }
impl Status {
    fn parse(s: &str) -> Status { use Status::*; match s { "Queued" => Queued, "Connecting" => Connecting, "Downloading" => Downloading, "Complete" => Complete, "Error" => Error, _ => Paused } }
    pub fn active(self) -> bool { matches!(self, Status::Connecting | Status::Downloading) }
}

/// What a connection is doing, for the details list.
#[derive(Clone, PartialEq, Debug)]
pub enum Doing { Idle, Checking, Connecting, Receiving, Waiting, Done, Retrying(String) }
impl Doing { pub fn text(&self) -> String { match self { Doing::Idle => "Stopped".into(), Doing::Retrying(s) => format!("Retrying: {s}"), d => format!("{d:?}") } } }

/// A byte range. `end` is inclusive; -1 means "until the server stops sending".
#[derive(Clone, Debug)]
pub struct Segment { pub start: i64, pub pos: i64, pub end: i64, pub reserved: i64, pub active: bool, pub doing: Doing }
impl Segment {
    fn new(start: i64, end: i64, active: bool) -> Segment { Segment { start, pos: start, end, reserved: start, active, doing: Doing::Idle } }
    pub fn done(&self) -> bool { self.end >= 0 && self.pos > self.end }
}

#[derive(Clone)]
pub struct Data {
    pub url: String, pub final_url: String, pub file: String, pub folder: PathBuf, pub category: String, pub description: String, pub referer: String, pub user: String, pub password: String, /** The server the login is for, if a redirect leads to another one than `url`. */ pub login_at: String, /** The server that wants a login, and whether it refused one. */ pub ask: Option<(String, bool)>, pub agent: String, pub cookies: String,
    pub etag: String, pub modified: String, pub error: String, pub size: i64, pub resumable: bool, pub queue: String, pub order: i64, pub limit: i64, pub note: String, pub kind: String, pub video: String, pub audio: String, pub parts: (u32, u32), /** Files of a torrent to leave out, by number. */ pub skip: String, pub uploaded: i64, /** Keep uploading when finished. */ pub seed: bool, pub seeding: bool, /** Torrents: get the pieces from first to last. */ pub seq: bool, /** Torrents: get both ends of every file before the rest. */ pub ends: bool, pub name_fixed: bool, pub captured: bool, pub connections: u32, pub status: Status,
    pub added: i64, pub tried: i64, pub completed: i64, pub segments: Vec<Segment>, pub speed: f64, pub sample: Option<(Instant, i64)>,
}
impl Default for Data {
    fn default() -> Self {
        let s = String::new; Data { url: s(), final_url: s(), file: s(), folder: PathBuf::new(), category: s(), description: s(), referer: s(), user: s(), password: s(), login_at: s(), ask: None, agent: s(), cookies: s(), etag: s(), modified: s(), error: s(), size: -1, resumable: false, queue: s(), order: 0, limit: 0, note: s(), kind: s(), video: s(), audio: s(), parts: (0, 0), skip: s(), uploaded: 0, seed: false, seeding: false, seq: false, ends: false,
            name_fixed: false, captured: false, connections: 0, status: Status::Paused, added: now(), tried: 0, completed: 0, segments: vec![], speed: 0.0, sample: None }
    }
}
impl Data {
    pub fn path(&self) -> PathBuf { self.folder.join(&self.file) }
    pub fn done(&self) -> i64 { if self.status == Status::Complete { self.size.max(0) } else { self.segments.iter().map(|s| s.pos - s.start).sum() } }
    pub fn fraction(&self) -> f64 { if self.status == Status::Complete { 1.0 } else if self.kind == tube::KIND && self.size > 0 && self.done() > 0 { (self.done() as f64 / self.size as f64).min(1.0) } else if !self.kind.is_empty() { if self.parts.1 > 0 { self.parts.0 as f64 / self.parts.1 as f64 } else { 0.0 } } else if self.size > 0 { self.done() as f64 / self.size as f64 } else { 0.0 } }
    pub fn sign(&mut self, at: &str, (user, password): (String, String)) { self.login_at = at.into(); self.user = user; self.password = password; self.ask = None; }
    pub fn queued(&self) -> bool { !self.queue.is_empty() }
    pub fn seconds_left(&self) -> Option<i64> { if !self.kind.is_empty() && self.status.active() && self.speed > 1.0 && self.parts.0 > 0 { return Some((self.done() as f64 / self.fraction() * (1.0 - self.fraction()) / self.speed) as i64); } if !self.status.active() || self.size <= 0 || self.speed < 1.0 { return None; } let s = (self.size - self.done()) as f64 / self.speed; if s > 8_640_000.0 { None } else { Some(s.max(0.0) as i64) } }
}

pub struct Item { pub id: String, data: Mutex<Data>, run: Mutex<Option<Arc<Transfer>>>, limiter: Limiter, pub(crate) swarm: Mutex<Option<Arc<Swarm>>>, /** Held while the chosen files of a torrent change. True once a finished one is being put in place, when they can't. */ pub(crate) plan: Mutex<bool> }
impl Item {
    pub fn swarm(&self) -> Option<Arc<Swarm>> { self.swarm.lock().unwrap().clone() }
    pub fn get(&self) -> MutexGuard<'_, Data> { self.data.lock().unwrap_or_else(|e| e.into_inner()) }
    pub fn set_limit(&self, n: i64) { self.get().limit = n; self.limiter.rate.store(n, Relaxed); }
    /// Where the pieces of a video stream are kept until it is complete.
    pub fn pieces(&self, d: &Data) -> PathBuf { d.folder.join(format!("{}.{}.parts", d.file, self.id.get(..6).unwrap_or(&self.id))) }
    pub fn part(&self, d: &Data) -> PathBuf { d.folder.join(format!("{}.{}.part", d.file, self.id.get(..6).unwrap_or(&self.id))) }
}

/// Token bucket shared by all downloads.
pub(crate) struct Limiter { rate: AtomicI64, state: Mutex<(f64, Instant)> }
impl Limiter {
    fn new(n: i64) -> Limiter { Limiter { rate: AtomicI64::new(n), state: Mutex::new((0.0, Instant::now())) } }
    pub(crate) fn take(&self, n: usize, stop: &Stop) {
        if self.rate.load(Relaxed) <= 0 { return; } self.state.lock().unwrap().0 -= n as f64;
        while !stop.stopped() {
            let r = self.rate.load(Relaxed) as f64; let mut s = self.state.lock().unwrap(); if r <= 0.0 { s.0 = 0.0; return; }
            let t = Instant::now(); s.0 = (s.0 + (t - s.1).as_secs_f64() * r).min(r / 4.0); s.1 = t; if s.0 >= 0.0 { return; } let wait = -s.0 / r; drop(s); stop.sleep(Duration::from_secs_f64(wait.clamp(0.005, 0.2)));
        }
    }
}

pub enum Event { Ended(Arc<Item>), QueueDone(String, After) }
type Hook = Box<dyn Fn(Event) + Send + Sync>;
/// Counts what was downloaded in the current period, for the data cap.
#[derive(Default)] struct Cap { on: bool, bytes: i64, period: i64, start: i64, used: i64 }
pub struct Engine {
    pub home: PathBuf, /** The folder a portable copy is in. */ place: Option<PathBuf>, items: Mutex<Vec<Arc<Item>>>, cfg: Mutex<Settings>, limiter: Limiter, pub(crate) uploads: Limiter, pub routers: Mutex<Vec<String>>, pub min_split: AtomicI64, /** For tests: lets a YouTube video come from this PC. */ pub tube_near: AtomicBool, running: Mutex<HashMap<String, bool>>, /** Logins typed in since PDM was started: server, name, password. */ given: Mutex<Vec<(String, String, String)>>, cap: Mutex<Cap>, dirty: AtomicBool, quit: AtomicBool, saving: Mutex<Instant>, wake: (Mutex<bool>, Condvar), ended: Mutex<Option<Hook>>, ticker: Mutex<Option<thread::JoinHandle<()>>>,
}

impl Engine {
    pub fn open(home: &Path) -> io::Result<Arc<Engine>> { Self::open_at(home, None) }
    /// `place` is the folder a portable copy is in; paths follow it when it is moved.
    pub fn open_at(home: &Path, place: Option<&Path>) -> io::Result<Arc<Engine>> {
        fs::create_dir_all(home)?;
        let e = Arc::new(Engine { home: home.into(), place: place.map(|p| p.into()), items: Mutex::default(), cfg: Mutex::default(), limiter: Limiter::new(0), uploads: Limiter::new(0), routers: Mutex::new(swarm::routers()), min_split: AtomicI64::new(512 * 1024), tube_near: AtomicBool::new(false), running: Mutex::default(), given: Mutex::default(), cap: Mutex::default(), dirty: AtomicBool::new(false),
            quit: AtomicBool::new(false), saving: Mutex::new(Instant::now()), wake: Default::default(), ended: Mutex::default(), ticker: Mutex::default() });
        e.load(); e.resume_seeding(); let t = e.clone(); *e.ticker.lock().unwrap() = Some(thread::Builder::new().name("ticker".into()).stack_size(256 << 10).spawn(move || t.tick_loop())?); Ok(e)
    }
    pub fn on_event(&self, f: impl Fn(Event) + Send + Sync + 'static) { *self.ended.lock().unwrap() = Some(Box::new(f)); }
    pub fn cfg(&self) -> Settings { self.cfg.lock().unwrap().clone() }
    /// A login typed in earlier for this server, unless it is the one that was just tried; then it is forgotten.
    pub fn known_login(&self, at: &str, tried: (&str, &str)) -> Option<(String, String)> { let mut g = self.given.lock().unwrap(); let k = g.iter().position(|x| x.0 == at)?; if (g[k].1.as_str(), g[k].2.as_str()) == tried { g.remove(k); return None; } Some((g[k].1.clone(), g[k].2.clone())) }
    /// Notes a login for a server until PDM exits, or with `keep` in the site logins.
    pub fn give_login(&self, at: &str, (user, password): (String, String), keep: bool) {
        { let mut g = self.given.lock().unwrap(); g.retain(|x| x.0 != at); g.push((at.into(), user.clone(), password.clone())); }
        if let Some(u) = http::Url::parse(at).filter(|_| keep) { self.configure(|c| { c.logins.retain(|l| !l.site.eq_ignore_ascii_case(&u.host)); c.logins.push(Login { site: u.host, user, password }); }); }
    }
    /// Changes settings, saves them, and applies the speed limit.
    pub fn configure(&self, f: impl FnOnce(&mut Settings)) { let x = { let mut c = self.cfg.lock().unwrap(); f(&mut c); c.settle(); self.apply(&c); self.settings(&c) }; self.write("settings.xml", &x); self.touch(); }
    fn apply(&self, c: &Settings) { self.uploads.rate.store(c.upload_limit, Relaxed); self.limiter.rate.store(if c.limit_on { c.speed_limit } else { 0 }, Relaxed); let mut q = self.cap.lock().unwrap(); if q.start == 0 { q.start = c.cap_start; q.used = c.cap_used; } q.on = c.cap_on; q.bytes = c.cap_mb << 20; q.period = c.cap_hours as i64 * 3600; }
    /// When downloads may continue, if the data cap has been reached.
    pub fn capped_until(&self) -> Option<i64> { let q = self.cap.lock().unwrap(); if q.on && q.used >= q.bytes && now() < q.start + q.period { Some(q.start + q.period) } else { None } }
    /// Counts bytes against every limit, waiting where one is reached.
    pub(crate) fn charge(&self, i: &Item, n: usize, stop: &Stop) {
        self.limiter.take(n, stop); i.limiter.take(n, stop); let mut left = n as i64;
        while !stop.stopped() { { let mut q = self.cap.lock().unwrap(); let t = now(); if t >= q.start + q.period || q.start > t { q.start = t; q.used = 0; } q.used += left; left = 0; if !q.on || q.used < q.bytes { return; } } stop.sleep(Duration::from_millis(1000)); }
    }
    /// The smaller of the limits that apply, for sizing reads. 0 means none.
    pub(crate) fn rate_for(&self, i: &Item) -> i64 { let (a, b) = (self.limiter.rate.load(Relaxed), i.limiter.rate.load(Relaxed)); if a > 0 && b > 0 { a.min(b) } else { a.max(b) } }
    pub fn items(&self) -> Vec<Arc<Item>> { self.items.lock().unwrap().clone() }
    pub fn queue_running(&self, name: &str) -> bool { self.running.lock().unwrap().contains_key(name) }
    pub fn any_queue_running(&self) -> bool { !self.running.lock().unwrap().is_empty() }
    pub(crate) fn touch(&self) { self.dirty.store(true, Release); *self.wake.0.lock().unwrap() = true; self.wake.1.notify_all(); }

    pub fn add(&self, mut d: Data) -> Result<Arc<Item>, String> {
        if d.kind == "torrent" { let m = bt::Magnet::parse(&d.url)?; if self.items().iter().any(|i| { let x = i.get(); x.kind == "torrent" && bt::Magnet::parse(&x.url).is_ok_and(|x| x.hash == m.hash) }) { return Err("This torrent is already in the list.".into()); } if d.file.is_empty() { d.file = if m.name.is_empty() { bt::hex(&m.hash) } else { m.name }; } else { d.name_fixed = true; } } else if !http::is_url(&d.url) { return Err("Only http, https and ftp addresses are supported.".into()); } if d.user.is_empty() { if let Some((u, n, p)) = http::split_login(&d.url) { d.url = u; d.user = n; d.password = p; } } let c = self.cfg();
        if let Some(id) = tube::id(&d.url).filter(|_| d.kind.is_empty() || d.kind == tube::KIND) { if d.file.is_empty() || d.kind.is_empty() { d.file = format!("YouTube video {id}.mp4"); d.name_fixed = false; d.kind = tube::KIND.into(); } else { d.name_fixed = true; } d.url = tube::address(&id); d.size = -1; d.cookies.clear(); d.referer.clear(); if d.video.is_empty() && d.audio.is_empty() { if c.tube_quality == tube::SOUND { d.audio = tube::BEST.into(); } else { d.video = c.tube_quality.clone(); } } } else if d.kind == tube::KIND { return Err("That isn't the address of a YouTube video.".into()); }
        if d.kind == "torrent" || d.kind == tube::KIND { d.file = http::clean_name(&d.file); } else if d.file.is_empty() { d.file = http::name_from("", &d.url, &d.url, ""); } else { d.file = http::clean_name(&d.file); d.name_fixed = true; }
        if d.category.is_empty() { d.category = if d.kind == "torrent" { c.category_of_torrent(&d.file) } else { c.category_of(&d.file) }; } if d.folder.as_os_str().is_empty() { d.folder = c.folder_for(&d.category); }
        let i = Arc::new(Item { id: random_id(), limiter: Limiter::new(d.limit), data: Mutex::new(d), run: Mutex::default(), swarm: Mutex::default(), plan: Mutex::default() }); self.items.lock().unwrap().push(i.clone()); self.touch(); Ok(i)
    }

    pub fn start(self: &Arc<Self>, i: &Arc<Item>) {
        let mut run = i.run.lock().unwrap(); { let mut d = i.get(); if run.is_some() { return; } if d.status == Status::Complete { let t = d.kind == "torrent"; drop(d); drop(run); if t { self.seed(i); } return; } d.error.clear(); d.ask = None; d.status = Status::Connecting; d.tried = now(); d.speed = 0.0; d.sample = None; }
        let t = Arc::new(Transfer { eng: self.clone(), item: i.clone(), stop: Arc::default(), fatal: Mutex::default(), workers: AtomicU32::new(0), file: Mutex::default(), over: Default::default() }); *run = Some(t.clone()); drop(run);
        if thread::Builder::new().name("download".into()).stack_size(512 << 10).spawn(move || t.main()).is_err() { *i.run.lock().unwrap() = None; let mut d = i.get(); d.status = Status::Error; d.error = "Windows could not start another thread.".into(); } self.touch();
    }
    pub fn stop(&self, i: &Item) { let t = i.run.lock().unwrap().clone(); match t { Some(t) => t.stop.stop(), None => { self.unseed(i, true); let mut d = i.get(); if d.status == Status::Queued { d.status = Status::Paused; } } } self.touch(); }
    /// Waits for a download to finish or stop. False if it is still going.
    pub fn wait(&self, i: &Item, limit: Duration) -> bool { let Some(t) = i.run.lock().unwrap().clone() else { return true }; let g = t.over.0.lock().unwrap(); let over = *t.over.1.wait_timeout_while(g, limit, |o| !*o).unwrap().0; over }
    pub fn stop_all(&self) { self.running.lock().unwrap().clear(); for i in self.items() { self.stop(&i); } }

    pub fn enqueue(&self, i: &Item, queue: &str) { let last = self.items().iter().filter(|x| x.id != i.id).map(|x| x.get().order).max().unwrap_or(0); let idle = i.run.lock().unwrap().is_none(); { let mut d = i.get(); if d.status != Status::Complete { if d.queue != queue { d.order = last + 1; } d.queue = queue.into(); if idle { d.status = Status::Queued; } } } self.touch(); }
    pub fn dequeue(&self, i: &Item) { { let mut d = i.get(); d.queue.clear(); if d.status == Status::Queued { d.status = Status::Paused; } } self.touch(); }
    pub fn start_queue(&self, name: &str) { for i in self.items() { if i.run.lock().unwrap().is_none() { let mut d = i.get(); if d.queue == name && d.status != Status::Complete { d.status = Status::Queued; } } } self.running.lock().unwrap().insert(name.into(), false); self.touch(); }
    pub fn stop_queue(&self, name: &str) { self.running.lock().unwrap().remove(name); for i in self.items() { let q = i.get().queue == name; if q && i.run.lock().unwrap().is_some() { self.stop(&i); } } self.touch(); }
    /// Moves downloads one place earlier or later within their queue.
    pub fn move_in_queue(&self, v: &[Arc<Item>], up: bool) {
        let Some(name) = v.first().map(|i| i.get().queue.clone()).filter(|n| !n.is_empty()) else { return }; let mut q: Vec<Arc<Item>> = self.items().into_iter().filter(|i| i.get().queue == name).collect(); q.sort_by_key(|i| i.get().order); if !up { q.reverse(); } let picked = |i: &Arc<Item>| v.iter().any(|x| Arc::ptr_eq(x, i));
        for k in 1..q.len() { if picked(&q[k]) && !picked(&q[k - 1]) { q.swap(k, k - 1); } } if !up { q.reverse(); } for (k, i) in q.iter().enumerate() { i.get().order = k as i64 + 1; } self.touch();
    }
    pub fn rename_queue(&self, old: &str, new: &str) { for i in self.items() { let mut d = i.get(); if d.queue == old { d.queue = new.into(); if new.is_empty() && d.status == Status::Queued { d.status = Status::Paused; } } } self.running.lock().unwrap().remove(old); self.touch(); }

    /// Removes an entry. Unfinished data always goes; a finished file is only deleted when asked.
    pub fn remove(&self, i: &Arc<Item>, delete_file: bool) {
        self.stop(i); self.wait(i, Duration::from_secs(10)); self.items.lock().unwrap().retain(|x| !Arc::ptr_eq(x, i)); let d = i.get().clone(); self.unseed(i, true); if d.kind == "torrent" { self.discard(i, &d, delete_file); return self.touch(); }
        if d.status != Status::Complete { let _ = fs::remove_file(i.part(&d)); if !d.kind.is_empty() { let _ = fs::remove_dir_all(i.pieces(&d)); } } else if delete_file { let _ = fs::remove_file(d.path()); } self.touch();
    }
    pub fn restart(self: &Arc<Self>, i: &Arc<Item>) {
        self.stop(i); self.wait(i, Duration::from_secs(10)); self.unseed(i, true); { let mut d = i.get(); if d.kind == "torrent" { self.clear_part(i, &d); } d.uploaded = 0; let _ = fs::remove_file(i.part(&d)); if !d.kind.is_empty() { let _ = fs::remove_dir_all(i.pieces(&d)); } d.note.clear(); d.parts = (0, 0); d.segments.clear(); d.size = -1; d.resumable = false; d.etag.clear(); d.modified.clear(); d.final_url.clear(); d.status = Status::Paused; } self.start(i);
    }

    fn finished(&self, t: &Transfer, r: Result<(), Error>) {
        let i = &t.item;
        {
            let mut run = i.run.lock().unwrap(); let mut d = i.get(); for s in &mut d.segments { s.active = false; s.reserved = s.pos; if !s.done() { s.doing = Doing::Idle; } } d.speed = 0.0; *run = None;
            match r { Ok(()) => { d.status = Status::Complete; d.completed = now(); d.queue.clear(); d.error.clear(); d.cookies.clear(); d.segments.clear(); } Err(Error::Stopped) => d.status = Status::Paused, Err(e) => { d.status = Status::Error; d.error = e.explain(); if let Error::Login { at, refused } = e { d.ask = Some((at, refused)); } } }
        }
        *i.plan.lock().unwrap() = false; self.save(); *t.over.0.lock().unwrap() = true; t.over.1.notify_all(); self.touch(); self.emit(Event::Ended(i.clone()));
    }

    fn emit(&self, e: Event) { if let Some(f) = &*self.ended.lock().unwrap() { f(e); } }

    fn tick_loop(self: Arc<Self>) {
        let mut mark = String::new();
        while !self.quit.load(Acquire) {
            let (mut active, t) = (false, Instant::now()); let mut busy: HashMap<String, u32> = HashMap::new(); let mut waiting: Vec<(i64, String, Arc<Item>)> = vec![];
            for i in self.items() {
                let mut d = i.get(); if d.queued() && d.status == Status::Queued { waiting.push((d.order, d.queue.clone(), i.clone())); } if !d.status.active() { continue; } active = true; if d.queued() { *busy.entry(d.queue.clone()).or_default() += 1; } let n = d.done();
                match d.sample { Some((t0, n0)) if (t - t0).as_secs_f64() > 0.3 => { let v = (n - n0).max(0) as f64 / (t - t0).as_secs_f64(); d.speed = if d.speed <= 0.0 { v } else { d.speed * 0.7 + v * 0.3 }; d.sample = Some((t, n)); } None => d.sample = Some((t, n)), _ => {} }
            }
            let c = self.cfg();
            let sched = c.queues.iter().any(|q| q.start_on || q.stop_on); if sched { let n = local_now(); let hm = format!("{:02}:{:02}", n.wHour, n.wMinute); if hm != mark { self.schedule(&c, &format!("{:04}-{:02}-{:02}", n.wYear, n.wMonth, n.wDay), n.wDayOfWeek as u32, &hm); mark = hm; } }
            waiting.sort_by_key(|w| w.0); let running: Vec<(String, bool)> = self.running.lock().unwrap().iter().map(|(k, v)| (k.clone(), *v)).collect();
            for (name, worked) in running {
                let max = c.queue(&name).map_or(1, |q| q.parallel); let mut n = busy.get(&name).copied().unwrap_or(0); let mut left = false; for (_, q, i) in &waiting { if *q != name { continue; } if n >= max { left = true; break; } self.start(i); n += 1; active = true; }
                if n > 0 && !worked { if let Some(w) = self.running.lock().unwrap().get_mut(&name) { *w = true; } }
                if n == 0 && !left && self.running.lock().unwrap().remove(&name).is_some() && worked { self.emit(Event::QueueDone(name.clone(), c.queue(&name).map_or(After::Nothing, |q| q.after))); }
            }
            let seeding = self.watch_seeds(&c); if (self.dirty.load(Acquire) || active) && self.saving.lock().unwrap().elapsed() > Duration::from_secs(3) { self.save(); }
            let nap = if active { 500 } else if self.dirty.load(Acquire) { 1000 } else if seeding || sched { 5000 } else { 3_600_000 };
            let g = self.wake.0.lock().unwrap(); let mut g = if *g { g } else { self.wake.1.wait_timeout(g, Duration::from_millis(nap)).unwrap().0 }; let woken = std::mem::take(&mut *g); drop(g); if woken { thread::sleep(Duration::from_millis(20)); }
        }
    }

    /// Starts and stops queues that are due in this minute.
    pub fn schedule(&self, c: &Settings, date: &str, weekday: u32, time: &str) {
        for q in &c.queues { if q.due(date, weekday, time) { self.start_queue(&q.name); if !q.once.is_empty() { let n = q.name.clone(); self.configure(|c| if let Some(q) = c.queues.iter_mut().find(|q| q.name == n) { q.start_on = false; }); } } else if q.stop_on && q.stop == time { self.stop_queue(&q.name); } }
    }

    // ---- saving -------------------------------------------------------------------------------
    pub fn save(&self) {
        let mut last = self.saving.lock().unwrap(); *last = Instant::now(); self.dirty.store(false, Release); let mut root = Node::new("downloads");
        for i in self.items() {
            let file = i.run.lock().unwrap().as_ref().and_then(|t| t.file.lock().unwrap().clone()); let mut n = Node::new("d"); let d = i.get().clone();
            n.set("id", &i.id).set("url", &d.url).set("final", &d.final_url).set("file", &d.file).set("folder", d.folder.display()).set("cat", &d.category).set("desc", &d.description).set("ref", &d.referer).set("user", &d.user).set("pass", seal(&format!("{}|pass", i.id), &d.password)).set("at", &d.login_at).set("ua", &d.agent).set("ck", if d.status == Status::Complete { String::new() } else { seal(&format!("{}|ck", i.id), &d.cookies) })
                .set("etag", &d.etag).set("mod", &d.modified).set("err", &d.error).set("size", d.size).set("resumable", d.resumable).set("queue", &d.queue).set("order", d.order).set("limit", d.limit).set("note", &d.note).set("kind", &d.kind).set("video", &d.video).set("audio", &d.audio).set("got", d.parts.0).set("of", d.parts.1).set("skip", &d.skip).set("up", d.uploaded).set("seed", d.seed).set("seq", d.seq).set("ends", d.ends).set("fixed", d.name_fixed).set("conn", d.connections).set("status", format!("{:?}", d.status)).set("added", iso(d.added)).set("tried", iso(d.tried)).set("completed", iso(d.completed));
            if d.status != Status::Complete && d.kind.is_empty() { let mut s = d.segments; s.sort_by_key(|s| s.start); for s in s { let mut k = Node::new("s"); k.set("a", s.start).set("p", s.pos).set("b", s.end); n.kids.push(k); } }
            // Data must reach the disk before we record it as downloaded, or a power cut could leave a hole.
            if let Some(f) = file { if d.resumable && f.sync_data().is_err() { n.kids.clear(); } } root.kids.push(n);
        }
        let used = { let q = self.cap.lock().unwrap(); if q.on { Some((q.start, q.used)) } else { None } }; if let Some((a, b)) = used { let x = { let mut c = self.cfg.lock().unwrap(); if c.cap_used == b && c.cap_start == a { None } else { c.cap_start = a; c.cap_used = b; Some(self.settings(&c)) } }; if let Some(x) = x { self.write_locked("settings.xml", &x); } }
        if !self.write_locked("downloads.xml", &root) { self.dirty.store(true, Release); }
    }
    /// Settings as they are stored. A portable copy notes where it is, and leaves out a Downloads folder that belongs to this PC.
    fn settings(&self, c: &Settings) -> Node { let Some(p) = &self.place else { return c.save() }; let mut c = c.clone(); c.place = p.display().to_string(); c.downloads = own_downloads(); if c.base_folder == c.downloads { c.base_folder.clear(); } c.save() }
    fn write(&self, name: &str, x: &Node) { let _g = self.saving.lock().unwrap(); self.write_locked(name, x); }
    fn write_locked(&self, name: &str, x: &Node) -> bool { let mut s = String::from("<?xml version=\"1.0\" encoding=\"utf-8\"?>\r\n"); x.write(&mut s); write_safely(&self.home.join(name), s.as_bytes()).is_ok() }
    fn read(&self, name: &str) -> Option<Node> { let p = self.home.join(name); [p.clone(), p.with_extension("xml.bak")].iter().find_map(|p| Node::parse(&fs::read_to_string(p).ok()?)) }

    fn load(&self) {
        let (mut moved, mut sort) = (None, None);
        {
            let mut c = self.cfg.lock().unwrap(); if let Some(x) = self.read("settings.xml") { c.load(&x); if x.child("TrayTold").is_none() { c.tray_told = true; } }   // older versions said it every time
            if let Some(now) = &self.place {
                let was = PathBuf::from(&c.place); if !c.place.is_empty() && was != *now { let c = &mut *c; for p in [&mut c.base_folder, &mut c.ffmpeg, &mut c.ytdlp, &mut c.scanner].into_iter().chain(c.categories.iter_mut().map(|x| &mut x.folder)).filter(|p| !p.is_empty()) { *p = follow(Path::new(p), &was, now).display().to_string(); } }
                if !c.place.is_empty() { moved = Some((was, now.clone(), PathBuf::from(&c.downloads), PathBuf::from(own_downloads()))); }
            }
            if c.add_torrents() { sort = Some(c.category_of_torrent("")); } c.settle(); self.apply(&c);
        }
        let Some(x) = self.read("downloads.xml") else { return }; let mut items = self.items.lock().unwrap(); let mut seen = HashSet::new();
        for e in x.kids.iter().filter(|k| k.name == "d") {
            let a = |k| e.attr(k).to_string(); let b = |k| e.attr(k).eq_ignore_ascii_case("true"); let id = a("id"); let Ok(size) = e.attr("size").parse() else { continue }; if id.is_empty() || !id.bytes().all(|c| c.is_ascii_alphanumeric() || c == b'-') || !seen.insert(id.clone()) { continue; }
            let mut segments: Vec<Segment> = e.kids.iter().filter_map(|s| { let n = |k| s.attr(k).parse::<i64>().ok(); let mut g = Segment::new(n("a")?, n("b")?, false); g.pos = n("p")?; g.reserved = g.pos; Some(g) }).collect();
            // Saved segments must tile the file exactly; anything else is discarded rather than trusted.
            let mut at = 0; if segments.len() != e.kids.len() || !segments.iter().all(|s| { let ok = s.start == at && s.pos >= s.start && s.pos <= s.end + 1; at = s.end + 1; ok }) || at != size { segments.clear(); }
            if e.attr("kind") == "torrent" && size > 0 && e.attr("status") != "Complete" { let (g, o) = (e.attr("got").parse::<f64>().unwrap_or(0.0), e.attr("of").parse::<f64>().unwrap_or(0.0)); let mut x = Segment::new(0, size - 1, false); x.pos = if o > 0.0 { (size as f64 * g / o) as i64 } else { 0 }.min(size); segments.push(x); }
            let mut folder = PathBuf::from(a("folder")); if let Some((was, now, mine, here)) = &moved { folder = follow(&folder, was, now); if mine != here && !mine.as_os_str().is_empty() && e.attr("status") != "Complete" && segments.iter().all(|s| s.pos == s.start) && matches!(e.attr("got"), "" | "0") && folder.starts_with(mine) { folder = here.join(folder.strip_prefix(mine).unwrap()); } }   // one that has nothing yet goes to this PC's Downloads
            let queue = a("queue"); let num = |k| e.attr(k).parse().unwrap_or(0i64);
            let mut status = Status::parse(e.attr("status")); if status.active() { status = Status::Paused; }
            items.push(Arc::new(Item { id, limiter: Limiter::new(num("limit")), swarm: Mutex::default(), plan: Mutex::default(), run: Mutex::default(), data: Mutex::new(Data { url: a("url"), final_url: a("final"), file: http::clean_name(e.attr("file")), folder, category: sort.clone().filter(|_| e.attr("kind") == "torrent").unwrap_or_else(|| a("cat")), description: a("desc"), referer: a("ref"), user: a("user"), password: unseal(&format!("{}|pass", e.attr("id")), e.attr("pass")), login_at: a("at"), agent: a("ua"),
                cookies: unseal(&format!("{}|ck", e.attr("id")), e.attr("ck")), etag: a("etag"), modified: a("mod"), error: a("err"), size, resumable: b("resumable"), queue, order: num("order"), limit: num("limit"), note: a("note"), kind: a("kind"), video: a("video"), audio: a("audio"), parts: (num("got") as u32, num("of") as u32), skip: a("skip"), uploaded: num("up"), seed: b("seed"), seq: b("seq"), ends: b("ends"), name_fixed: b("fixed"), connections: e.attr("conn").parse().unwrap_or(0), status, added: from_iso(e.attr("added")), tried: from_iso(e.attr("tried")), completed: from_iso(e.attr("completed")), segments, ..Default::default() }) }));
        }
    }

    /// Stops everything, saves and ends the background thread. Call once before exiting.
    pub fn close(&self) {
        *self.ended.lock().unwrap() = None; self.quit.store(true, Release); self.touch(); if let Some(t) = self.ticker.lock().unwrap().take() { let _ = t.join(); }
        self.stop_all(); for i in self.items() { self.unseed(&i, false); } let end = Instant::now() + Duration::from_secs(5); for i in self.items() { self.wait(&i, end.saturating_duration_since(Instant::now())); } self.save();
    }
}

/// The request for a download, with its own or the site's saved login and the proxy filled in.
pub fn request(d: &Data, c: &Settings, url: &str) -> Request {
    let mut r = Request { url: url.into(), referer: d.referer.clone(), agent: if d.agent.is_empty() { c.agent.clone() } else { d.agent.clone() }, user: d.user.clone(), password: d.password.clone(), cookies: d.cookies.clone(), proxy: c.proxy_settings(), saved: c.logins.clone(), ..Default::default() }; let parse = http::Url::parse; if parse(&d.url).is_some_and(|u| u.https) && parse(url).is_some_and(|u| !u.https) { r.saved.clear(); } let host = |u: &str| http::Url::parse(u).map(|u| u.host);
    if r.user.is_empty() { if let Some(l) = host(&d.url).and_then(|h| c.login_for(&h).cloned()) { r.user = l.user; r.password = l.password; } } else if !d.login_at.is_empty() && !parse(url).is_some_and(|u| u.ftp) { r.login_at = d.login_at.clone(); return r; }   // it goes along, but only that server gets it
    if !r.user.is_empty() && !parse(&d.url).zip(parse(url)).is_some_and(|(a, b)| a.trusts(&b)) { r.user.clear(); r.password.clear(); } r
}

/// One running download: a set of worker threads sharing the item's segments.
pub struct Transfer { pub(crate) eng: Arc<Engine>, pub(crate) item: Arc<Item>, pub(crate) stop: Arc<Stop>, pub(crate) fatal: Mutex<Option<Error>>, workers: AtomicU32, file: Mutex<Option<Arc<fs::File>>>, over: (Mutex<bool>, Condvar) }

impl Transfer {
    fn main(self: Arc<Self>) { let r = self.execute(); let r = match self.fatal.lock().unwrap().take() { Some(e) => Err(e), None => r }; *self.file.lock().unwrap() = None; self.eng.finished(&self, r); }
    pub(crate) fn backoff(&self, fails: u32) -> bool { self.stop.sleep(Duration::from_millis((500u64 << (fails.max(1) - 1).min(5)).min(15000))) }


    fn execute(self: &Arc<Self>) -> Result<(), Error> {
        let cfg = self.eng.cfg(); let mut d = self.item.get().clone(); fs::create_dir_all(&d.folder)?; if d.kind == "torrent" { return self.torrent(d, &cfg); } if d.kind == tube::KIND { return self.tube(d, &cfg); } if !d.kind.is_empty() { return self.stream(d, &cfg); } let part = self.item.part(&d); let mut first = None;
        let resume = d.resumable && d.size > 0 && !d.segments.is_empty() && fs::metadata(&part).is_ok_and(|m| m.len() == d.size as u64);
        if !resume {
            let _ = fs::remove_file(&part); self.item.get().segments.clear(); let r = request(&d, &cfg, &d.url); let mut fails = 0;
            let (p, resp) = loop { match net::first(&r, &self.stop) { Ok(r) => break r, Err(e) => { fails += 1; let c = e.code(); if matches!(e, Error::Stopped | Error::Fatal(_) | Error::Net(12175)) || (400..500).contains(&c) && c != 408 && c != 429 || fails > cfg.retries { return Err(e); } if !self.backoff(fails) { return Err(Error::Stopped); } } } };
            { let mut m = self.item.get(); m.final_url = p.url; m.etag = p.etag; m.modified = p.modified; m.size = p.size; m.resumable = p.resumable; if !m.name_fixed { m.file = p.name; m.name_fixed = true; } if p.size != 0 { m.segments.push(Segment::new(0, if p.size > 0 { p.size - 1 } else { -1 }, true)); } d = m.clone(); }
            first = Some(resp);
        } else if d.final_url.is_empty() { self.item.get().final_url = d.url.clone(); }
        let part = self.item.part(&d); let f = fs::OpenOptions::new().read(true).write(true).create(true).truncate(!resume).share_mode(7).open(&part)?;
        if !resume && d.size > 0 { if free_space(&d.folder).is_some_and(|n| n < d.size as u64) { drop(f); let _ = fs::remove_file(&part); return Err(Error::Fatal("There isn't enough free space on this drive.".into())); } make_sparse(&f); f.set_len(d.size as u64)?; }
        let f = Arc::new(f); *self.file.lock().unwrap() = Some(f.clone()); self.item.get().status = Status::Downloading; self.eng.touch();

        if d.size != 0 {
            let n = if d.resumable { (if d.connections > 0 { d.connections } else { cfg.connections }).clamp(1, 32) } else { 1 }; self.workers.store(n, Release); let mut hs = vec![];
            for k in 0..n { let t = self.clone(); let f = f.clone(); let r = if k == 0 { first.take() } else { None }; let c = cfg.clone(); match thread::Builder::new().name("connection".into()).stack_size(512 << 10).spawn(move || t.worker(&f, r, &c)) { Ok(h) => hs.push(h), Err(e) => if hs.is_empty() { return Err(e.into()); } else { self.workers.fetch_sub(1, AcqRel); } } }
            for h in hs { let _ = h.join(); }
        }
        drop(first); if self.fatal.lock().unwrap().is_some() || self.stop.stopped() { return Err(Error::Stopped); } if self.item.get().segments.iter().any(|s| !s.done()) { return Err(Error::Early); }
        self.finish(f, &part)
    }

    /// Takes an unfinished segment, or splits the largest one. None with `true` means everything is done.
    fn claim(&self) -> (Option<usize>, bool) {
        let mut d = self.item.get(); let (mut best, mut room, mut busy) = (0, 0, false);
        for (k, s) in d.segments.iter_mut().enumerate() { if s.done() { continue; } if !s.active { s.active = true; s.reserved = s.pos; return (Some(k), false); } busy = true; if s.end < 0 { continue; } let left = s.end - s.pos.max(s.reserved) + 1; if left > room { room = left; best = k; } }
        if !busy { return (None, true); } if room < 2 * self.eng.min_split.load(Relaxed) { return (None, false); }
        let s = &mut d.segments[best]; let mid = s.pos.max(s.reserved) + room / 2; let n = Segment::new(mid, s.end, true); s.end = mid - 1; d.segments.push(n); (Some(d.segments.len() - 1), false)
    }

    fn worker(&self, f: &fs::File, mut resp: Option<Box<dyn Body>>, cfg: &Settings) {
        let mut seg = resp.as_ref().map(|_| 0); let mut fails = 0; let mut original = false;
        while !self.stop.stopped() {
            let k = match seg { Some(k) => k, None => match self.claim() { (_, true) => return, (Some(k), _) => { seg = Some(k); k } (None, _) => { self.stop.sleep(Duration::from_millis(150)); continue; } } };
            let before = self.item.get().segments[k].pos; let r = self.fetch(f, k, resp.take(), original, cfg);
            let e = match r { Ok(()) => { let mut d = self.item.get(); if let Some(s) = d.segments.get_mut(k) { s.active = false; s.doing = Doing::Done; } seg = None; fails = 0; continue; } Err(e) => e };
            if self.stop.stopped() || matches!(e, Error::Stopped) { return; }
            let fatal = |e: Error| { self.fatal.lock().unwrap().get_or_insert(e); self.stop.stop(); };
            if let Error::Io(x) = &e { return match x.raw_os_error() { Some(112 | 39) => fatal(Error::Fatal("The disk is full.".into())), _ => fatal(e) }; } if matches!(e, Error::Fatal(_)) { return fatal(e); }
            let mut d = self.item.get(); let code = e.code(); if d.segments[k].pos > before && d.resumable { fails = 0; } fails += 1; d.segments[k].doing = Doing::Retrying(e.explain());
            if (400..500).contains(&code) && !original && d.final_url != d.url { original = true; continue; }
            // Many servers cap connections per visitor. Give this one up while others are still working.
            let refused = matches!(code, 403 | 429 | 503 | 509) || code == 0 && fails >= 4;
            if (refused || fails > cfg.retries) && self.workers.load(Acquire) > 1 { self.workers.fetch_sub(1, AcqRel); let s = &mut d.segments[k]; s.active = false; s.doing = Doing::Waiting; return; }
            drop(d); if fails > cfg.retries || matches!(code, 401 | 404 | 410) { return fatal(e); } if !self.backoff(fails) { return; }
        }
    }

    fn fetch(&self, f: &fs::File, k: usize, resp: Option<Box<dyn Body>>, original: bool, cfg: &Settings) -> Result<(), Error> {
        let mut resp = match resp { Some(r) => r, None => {
            let (r, size) = {
                let mut d = self.item.get(); let res = d.resumable; let s = &mut d.segments[k]; s.doing = Doing::Connecting; if !res { s.pos = 0; s.reserved = 0; } let (from, end) = (s.pos, s.end);
                let mut r = request(&d, cfg, if original || !res { &d.url } else { &d.final_url }); if res { r.range = Some((from, end)); r.if_range = if !d.etag.is_empty() && !d.etag.starts_with("W/") { d.etag.clone() } else { d.modified.clone() }; } (r, d.size)
            };
            net::part(&r, size, &self.stop)?
        } };
        self.item.get().segments[k].doing = Doing::Receiving;
        loop {
            if self.stop.stopped() { return Err(Error::Stopped); } let lim = self.eng.rate_for(&self.item); if lim > 0 { resp.cap(lim as usize / 64); } let b = resp.read()?;
            let (at, n) = {
                let mut d = self.item.get(); let s = &mut d.segments[k];
                if b.is_empty() { if s.end < 0 { let n = s.pos; s.end = n - 1; d.size = n; if n == 0 { d.segments.clear(); } return Ok(()); } return if s.done() { Ok(()) } else { Err(Error::Early) }; }
                let n = if s.end >= 0 { (b.len() as i64).min(s.end - s.pos + 1) } else { b.len() as i64 }; s.reserved = s.pos + n; (s.pos, n as usize)
            };
            let mut w = 0; while w < n { let k = f.seek_write(&b[w..n], at as u64 + w as u64)?; if k == 0 { return Err(io::Error::from(io::ErrorKind::WriteZero).into()); } w += k; }
            let done = { let mut d = self.item.get(); let s = &mut d.segments[k]; s.pos += n as i64; s.done() }; self.eng.charge(&self.item, n, &self.stop); if done { return Ok(()); }
        }
    }

    fn finish(&self, f: Arc<fs::File>, part: &Path) -> Result<(), Error> {
        let d = self.item.get().clone(); if f.metadata()?.len() != d.size as u64 { return Err(Error::Fatal("The finished file has the wrong size.".into())); } f.sync_all()?; drop(f); *self.file.lock().unwrap() = None;
        self.place(&d, part)
    }

    /// Moves the finished file to its final name, adding a number if that name is taken.
    pub(crate) fn place(&self, d: &Data, part: &Path) -> Result<(), Error> {
        let (stem, ext) = match d.file.rfind('.') { Some(k) if k > 0 => d.file.split_at(k), _ => (d.file.as_str(), "") }; if part.is_file() { mark_of_the_web(part); }   // before anyone can open it under its real name
        let (mut n, mut busy) = (1, 0);
        loop {
            let name = if n == 1 { d.file.clone() } else { format!("{stem} ({n}){ext}") }; let to = d.folder.join(&name); if to.exists() { n += 1; continue; }
            match move_new(part, &to) { Ok(()) => { let mut x = self.item.get(); x.file = name; x.note.clear(); return Ok(()); }
                Err(e) => {   // antivirus may hold it briefly, and someone may be watching a video that was fetched in order: that one gets the time it needs
                    if to.exists() { continue; } busy += 1; if busy > 20 { if d.kind != "torrent" || !matches!(e.raw_os_error(), Some(5 | 32)) { return Err(e.into()); } self.item.get().note = "Waiting for another program to close a file".into(); } if self.stop.stopped() && d.kind == "torrent" { self.item.get().note.clear(); return Err(Error::Stopped); } thread::sleep(Duration::from_millis(250)); } }
        }
    }
}
