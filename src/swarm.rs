//! Exchanges torrent pieces with other people. Written from the public specifications (BEP 3, 5, 9, 10, 11, 15, 23, 43).
use crate::{bt::{Ben, Meta, Sha1, Store}, http::{inside, Error, Proxy, Request, Stop, Url}, net};
use std::{collections::{HashMap, HashSet, VecDeque}, io::{self, Read, Write}, net::{IpAddr, Ipv4Addr, Ipv6Addr, SocketAddr, TcpListener, TcpStream, ToSocketAddrs, UdpSocket}, sync::{atomic::{AtomicBool, AtomicI64, AtomicU64, AtomicUsize, Ordering::*}, Arc, Mutex, OnceLock, Weak}, thread, time::{Duration, Instant}};

const BLOCK: i64 = 16384; const TAKEN: u8 = 255;
pub type Meter = Box<dyn Fn(usize, &Stop) + Send + Sync>;
#[derive(Clone)] pub struct Options { pub peers: usize, pub dht: bool, pub port: u16, /** Whether others can connect to us on that port. */ pub open: bool, pub agent: String, pub proxy: Proxy, pub routers: Vec<String> }
pub fn routers() -> Vec<String> { ["router.bittorrent.com:6881", "dht.transmissionbt.com:6881", "router.utorrent.com:6881", "dht.libtorrent.org:25401"].map(String::from).to_vec() }

struct Partial { blocks: Vec<u8>, left: u32, from: Vec<u64> }
#[derive(Clone)] struct Peer { addr: SocketAddr, client: String, down: i64, up: i64, was: (i64, i64), rate: (f64, f64), wants_us: bool, give: bool, choked: bool, ours: bool, done: f64 }
#[derive(Clone)] struct Known { tries: u32, next: Instant, busy: bool, strikes: u32 }
#[derive(Default)] struct St { have: Vec<bool>, want: Vec<bool>, /** From the first piece to the last. */ seq: bool, /** Pieces to get before all others. */ ends: Vec<bool>, seen: Vec<u16>, parts: HashMap<u32, Partial>, left: usize, peers: HashMap<u64, Peer>, known: HashMap<SocketAddr, Known>, log: Vec<u32>, info: Vec<Option<Vec<u8>>>, info_size: usize, info_at: Option<Instant>, info_from: HashSet<u64> }
struct Track { url: String, next: Instant, last: Option<Instant>, started: bool, busy: bool, fails: u32, say: String }
/// What the progress window shows about one person.
#[derive(Clone, Debug, PartialEq)] pub struct Face { pub who: String, pub client: String, pub down: i64, pub rate_down: f64, pub rate_up: f64, pub done: f64 }

pub struct Swarm { pub hash: [u8; 20], me: [u8; 20], meta: OnceLock<Arc<Meta>>, store: OnceLock<Store>, st: Mutex<St>, pub stop: Arc<Stop>, o: Options, down: Meter, up: Meter, tracks: Mutex<Vec<Track>>, live: AtomicUsize, next: AtomicU64, fail: Mutex<Option<Error>>, pub got: AtomicI64, pub given: AtomicI64, base_given: AtomicI64, dht: Mutex<(Instant, bool)>, joined: AtomicBool, on: AtomicBool }

fn all() -> &'static Mutex<Vec<Weak<Swarm>>> { static A: Mutex<Vec<Weak<Swarm>>> = Mutex::new(vec![]); &A }
fn spawn(name: &str, f: impl FnOnce() + Send + 'static) -> bool { thread::Builder::new().name(name.into()).stack_size(256 << 10).spawn(f).is_ok() }
fn random() -> u32 { let mut b = [0; 4]; unsafe { windows_sys::Win32::Security::Cryptography::BCryptGenRandom(std::ptr::null_mut(), b.as_mut_ptr(), 4, 2); } u32::from_le_bytes(b) }
fn bit(b: &[u8], i: usize) -> bool { b.get(i / 8).is_some_and(|x| x >> (7 - i % 8) & 1 == 1) }
pub fn pack(v: &[bool]) -> Vec<u8> { v.chunks(8).map(|c| c.iter().enumerate().fold(0, |a, (i, &x)| a | (x as u8) << (7 - i))).collect() }
pub fn unpack(b: &[u8], n: usize) -> Vec<bool> { (0..n).map(|i| bit(b, i)).collect() }
fn compact(b: &[u8], six: bool) -> Vec<SocketAddr> { b.chunks_exact(if six { 18 } else { 6 }).map(|c| { let n = c.len() - 2; let ip: IpAddr = if six { Ipv6Addr::from(<[u8; 16]>::try_from(&c[..16]).unwrap()).into() } else { Ipv4Addr::new(c[0], c[1], c[2], c[3]).into() }; SocketAddr::new(ip, u16::from_be_bytes([c[n], c[n + 1]])) }).filter(|a| a.port() != 0 && !a.ip().is_unspecified() && !a.ip().is_multicast()).collect() }

impl Swarm {
    pub fn new(hash: [u8; 20], trackers: &[String], meta: Option<Meta>, o: Options, down: Meter, up: Meter) -> Arc<Swarm> {
        let mut me = *b"-PD1410-000000000000"; for c in &mut me[8..] { *c = b"0123456789abcdefghijklmnopqrstuvwxyz"[random() as usize % 36]; } let t = Instant::now();
        let s = Arc::new(Swarm { hash, me, meta: OnceLock::new(), store: OnceLock::new(), st: Mutex::default(), stop: Arc::default(), o, down, up, tracks: Mutex::new(trackers.iter().map(|u| Track { url: u.clone(), next: t, last: None, started: false, busy: false, fails: 0, say: String::new() }).collect()), live: AtomicUsize::new(0), next: AtomicU64::new(1), fail: Mutex::default(), got: AtomicI64::new(0), given: AtomicI64::new(0), base_given: AtomicI64::new(0), dht: Mutex::new((t, false)), joined: AtomicBool::new(false), on: AtomicBool::new(false) });
        if let Some(m) = meta { let _ = s.meta.set(Arc::new(m)); } let mut a = all().lock().unwrap(); a.retain(|w| w.strong_count() > 0); a.push(Arc::downgrade(&s)); drop(a); s
    }
    pub fn start(self: &Arc<Self>) { self.on.store(true, Release); let s = self.clone(); s.live.fetch_add(1, AcqRel); if !spawn("swarm", move || { s.manage(); s.live.fetch_sub(1, AcqRel); }) { self.live.fetch_sub(1, AcqRel); } }
    pub fn running(&self) -> bool { self.on.load(Acquire) }
    pub fn meta(&self) -> Option<Arc<Meta>> { self.meta.get().cloned() }
    pub fn store(&self) -> Option<&Store> { self.store.get() }
    /// Says where the data goes and what is there already; downloading begins once this is known.
    pub fn begin(&self, store: Store, have: Vec<bool>, want: Vec<bool>, given: i64) { let mut s = self.st.lock().unwrap(); s.left = want.iter().zip(&have).filter(|(w, h)| **w && !**h).count(); s.seen = vec![0; have.len()]; s.have = have; s.want = want; self.base_given.store(given, Relaxed); let _ = self.store.set(store); }
    /// Changes what is wanted while it runs. Pieces that are there, or on their way, are kept.
    pub fn rewant(&self, want: Vec<bool>) { let mut s = self.st.lock().unwrap(); s.left = want.iter().zip(&s.have).filter(|(w, h)| **w && !**h).count(); s.want = want; }
    pub fn order(&self, seq: bool, ends: Vec<bool>) { let mut s = self.st.lock().unwrap(); s.seq = seq; s.ends = ends; }
    /// The size of everything that is wanted.
    pub fn total(&self) -> i64 { let Some(m) = self.meta.get() else { return 0 }; self.st.lock().unwrap().want.iter().enumerate().filter(|x| *x.1).map(|x| m.size_of(x.0)).sum() }
    pub fn left(&self) -> usize { self.st.lock().unwrap().left }
    pub fn uploaded(&self) -> i64 { self.base_given.load(Relaxed) + self.given.load(Relaxed) }
    pub fn have(&self) -> Vec<bool> { self.st.lock().unwrap().have.clone() }
    /// Forgets pieces that were only partly kept, after skipped files were removed.
    pub fn keep_only(&self, f: impl Fn(usize) -> bool) { let mut s = self.st.lock().unwrap(); for i in 0..s.have.len() { if !f(i) { s.have[i] = false; } } }
    /// Wanted bytes that have arrived, counting unfinished pieces.
    pub fn progress(&self) -> (i64, u32, u32) { let Some(m) = self.meta.get() else { return (0, 0, 0) }; let s = self.st.lock().unwrap(); let (mut b, mut n, mut of) = (0, 0, 0); for i in 0..s.have.len() { if s.want[i] { of += 1; if s.have[i] { n += 1; b += m.size_of(i); } } } for (i, p) in &s.parts { if s.want[*i as usize] { b += (p.blocks.len() as i64 - p.left as i64) * BLOCK; } } (b, n, of) }
    pub fn error(&self) -> Option<Error> { self.fail.lock().unwrap().take() }
    fn broken(&self, e: Error) { self.fail.lock().unwrap().get_or_insert(e); self.stop.stop(); }
    pub fn faces(&self) -> Vec<Face> { let s = self.st.lock().unwrap(); let mut v: Vec<(u64, Face)> = s.peers.iter().map(|(k, p)| (*k, Face { who: p.addr.ip().to_string(), client: p.client.clone(), down: p.down, rate_down: p.rate.0, rate_up: p.rate.1, done: p.done })).collect(); v.sort_by_key(|x| x.0); v.into_iter().map(|x| x.1).collect() }
    pub fn known(&self) -> usize { self.st.lock().unwrap().known.len() }
    /// A tracker's complaint, for when nobody can be found.
    pub fn complaint(&self) -> String { self.tracks.lock().unwrap().iter().find(|t| !t.say.is_empty()).map_or(String::new(), |t| t.say.clone()) }
    /// Adds people someone told us about. Only a source on this PC can know of one on this PC.
    fn heard(&self, v: Vec<SocketAddr>, near: bool) { self.add_peers(v.into_iter().filter(|a| near || !a.ip().to_canonical().is_loopback())); }
    pub fn add_peers(&self, v: impl IntoIterator<Item = SocketAddr>) { let mut s = self.st.lock().unwrap(); for a in v { if s.known.len() < 3000 && a.port() != 0 { let t = Instant::now(); let k = s.known.entry(a).or_insert(Known { tries: 0, next: t, busy: false, strikes: 0 }); if k.tries >= 6 && !k.busy && k.next <= t { k.tries = 4; } } } }
    /// Stops, says goodbye to the trackers, and waits briefly for connections to close.
    pub fn close(self: &Arc<Self>) { self.stop.stop(); let t: Vec<String> = self.tracks.lock().unwrap().iter().filter(|t| t.started).map(|t| t.url.clone()).collect(); for u in t { let s = self.clone(); spawn("goodbye", move || { let _ = s.announce(&u, "stopped", &Arc::default()); }); } let end = Instant::now() + Duration::from_secs(3); while self.live.load(Acquire) > 0 && Instant::now() < end { thread::sleep(Duration::from_millis(10)); } if let Some(s) = self.store.get() { s.close(); } }

    // ---- the manager: finds people, measures speeds, decides who gets data ----------------------
    fn manage(self: &Arc<Self>) {
        let mut turn = 0u64; let mut last = Instant::now();
        while !self.stop.stopped() {
            let t = Instant::now(); let dt = (t - last).as_secs_f64().max(0.001); last = t; let done = self.store.get().is_some() && self.left() == 0; let mut dial = vec![];
            { let mut s = self.st.lock().unwrap(); for p in s.peers.values_mut() { let r = ((p.down - p.was.0) as f64 / dt, (p.up - p.was.1) as f64 / dt); p.was = (p.down, p.up); p.rate = (p.rate.0 * 0.6 + r.0 * 0.4, p.rate.1 * 0.6 + r.1 * 0.4); }
                let n = s.peers.len(); let busy = s.known.values().filter(|k| k.busy).count(); let room = self.o.peers.saturating_sub(n).min(30usize.saturating_sub(busy.saturating_sub(n))); if room > 0 { let mut v: Vec<(u32, SocketAddr)> = s.known.iter().filter(|(_, k)| !k.busy && k.next <= t && k.strikes < 3 && k.tries < 6).map(|(a, k)| (k.tries, *a)).collect(); v.sort_by_key(|x| (x.0, x.1.port())); for (_, a) in v.into_iter().take(room) { s.known.get_mut(&a).unwrap().busy = true; dial.push(a); } }
                if turn % 10 == 0 { let mut v: Vec<(u64, f64)> = s.peers.iter().filter(|p| p.1.wants_us).map(|(k, p)| (*k, if done { p.rate.1 } else { p.rate.0 })).collect(); v.sort_by(|a, b| b.1.total_cmp(&a.1)); let mut ok: HashSet<u64> = v.iter().take(4).map(|x| x.0).collect(); if v.len() > 4 { ok.insert(v[4 + (turn as usize / 30 + random() as usize % 2) % (v.len() - 4)].0); } for (k, p) in s.peers.iter_mut() { p.give = ok.contains(k); } }
                else { let n = s.peers.values().filter(|p| p.give).count(); if n < 4 { let v: Vec<u64> = s.peers.iter().filter(|p| p.1.wants_us && !p.1.give).map(|p| *p.0).take(4 - n).collect(); for k in v { s.peers.get_mut(&k).unwrap().give = true; } } } }
            for a in dial { let s = self.clone(); s.live.fetch_add(1, AcqRel); if !spawn("peer", move || { let ok = match TcpStream::connect_timeout(&a, Duration::from_secs(8)) { Ok(c) if !s.stop.stopped() => s.talk(c, a, true), _ => false }; let mut st = s.st.lock().unwrap(); if let Some(k) = st.known.get_mut(&a) { k.busy = false; k.tries = if ok { 1 } else { k.tries + 1 }; k.next = Instant::now() + Duration::from_secs(if ok { 60 } else { 30 << k.tries.min(6) }); } drop(st); s.live.fetch_sub(1, AcqRel); }) { self.live.fetch_sub(1, AcqRel); } }
            self.trackers(done); let private = self.meta.get().is_some_and(|m| m.private); { let mut d = self.dht.lock().unwrap(); if self.o.dht && !private && !d.1 && d.0 <= t { d.1 = true; let s = self.clone(); if !spawn("dht", move || { s.lookup(); let mut d = s.dht.lock().unwrap(); *d = (Instant::now() + Duration::from_secs(if s.known() < 10 { 20 } else { 600 }), false); }) { d.1 = false; } } }
            turn += 1; self.stop.sleep(Duration::from_millis(1000));
        }
    }

    // ---- trackers -----------------------------------------------------------------------------
    fn trackers(self: &Arc<Self>, done: bool) {
        let t = Instant::now(); let hungry = self.st.lock().unwrap().known.len() < 5; let mut go = vec![]; for x in self.tracks.lock().unwrap().iter_mut() { if !x.busy && (x.next <= t || hungry && x.fails == 0 && x.last.is_some_and(|l| l.elapsed() > Duration::from_secs(180))) { x.busy = true; x.last = Some(t); go.push((x.url.clone(), if x.started { "" } else { "started" })); } } if done && !self.joined.swap(true, AcqRel) && self.got.load(Relaxed) > 0 { for x in self.tracks.lock().unwrap().iter() { if x.started { let (s, u) = (self.clone(), x.url.clone()); spawn("tracker", move || { let _ = s.announce(&u, "completed", &s.stop.clone()); }); } } }
        for (u, e) in go { let s = self.clone(); spawn("tracker", move || { let r = s.announce(&u, e, &s.stop.clone()); let (wait, ok, say) = match r { Ok((v, w, near)) => { s.heard(v, near); (w.clamp(60, 3600), true, String::new()) } Err(e) => (0, false, e) }; if let Some(x) = s.tracks.lock().unwrap().iter_mut().find(|x| x.url == u) { x.busy = false; x.say = say; x.started |= ok; x.fails = if ok { 0 } else { x.fails + 1 }; x.next = Instant::now() + Duration::from_secs(if ok { wait } else { (30u64 << x.fails.min(6)).min(1800) }); }; }); }
    }
    fn announce(&self, url: &str, event: &str, stop: &Arc<Stop>) -> Result<(Vec<SocketAddr>, u64, bool), String> {
        let left = self.meta.get().map_or(1, |m| { let p = self.progress(); if self.store.get().is_some() { (0..m.pieces()).zip(self.st.lock().unwrap().want.iter()).filter(|x| *x.1).map(|x| m.size_of(x.0)).sum::<i64>() - p.0 } else { m.total } }).max(0); let (got, given) = (self.got.load(Relaxed), self.given.load(Relaxed));
        if url.to_ascii_lowercase().starts_with("udp://") { return self.udp(&url[6..], event, left, got, given, stop); }
        // A torrent must not be able to make PDM call other programs here or devices on the local network. Real trackers there answer at /announce.
        let near = Url::parse(url).is_some_and(|u| inside(&u.host, !matches!(self.o.proxy, Proxy::Named { .. }))); let way = Url::parse(url).map_or(String::new(), |u| u.path.split('?').next().unwrap_or("").to_ascii_lowercase()); if near && (!way.starts_with("/announce") || way.contains("..") || way.contains("%2e")) { return Err("The tracker address points at this PC, so it was not used.".into()); }
        let e = |b: &[u8]| b.iter().map(|b| format!("%{b:02X}")).collect::<String>(); let u = format!("{url}{}info_hash={}&peer_id={}&port={}&uploaded={given}&downloaded={got}&left={left}&compact=1&numwant=100{}", if url.contains('?') { '&' } else { '?' }, e(&self.hash), e(&self.me), self.o.port, if event.is_empty() { String::new() } else { format!("&event={event}") });
        let b = net::all(&Request { url: u, agent: self.o.agent.clone(), proxy: self.o.proxy.clone(), fence: true, ..Default::default() }, 2 << 20, stop).map_err(|e| e.explain())?.2; let d = Ben::read(&b).ok_or("The tracker's answer makes no sense.")?.0; if let Some(f) = d.get("failure reason").and_then(|f| f.str()) { return Err(format!("The tracker says: {}", String::from_utf8_lossy(f).chars().take(150).collect::<String>())); }
        let mut v = match d.get("peers") { Some(Ben::Str(b)) => compact(b, false), Some(Ben::List(l)) => l.iter().filter_map(|p| Some(SocketAddr::new(std::str::from_utf8(p.get("ip")?.str()?).ok()?.parse().ok()?, u16::try_from(p.get("port")?.int()?).ok()?))).collect(), _ => vec![] }; if let Some(b) = d.get("peers6").and_then(|b| b.str()) { v.extend(compact(b, true)); } Ok((v, d.get("interval").and_then(|i| i.int()).unwrap_or(1800).max(0) as u64, near))
    }
    fn udp(&self, at: &str, event: &str, left: i64, got: i64, given: i64, stop: &Stop) -> Result<(Vec<SocketAddr>, u64, bool), String> {
        let at = at.split(['/', '?']).next().unwrap_or(""); let a = at.to_socket_addrs().ok().and_then(|mut a| a.find(|a| a.is_ipv4())).ok_or("The tracker's name could not be found.")?; let k = UdpSocket::bind("0.0.0.0:0").and_then(|k| { k.connect(a)?; k.set_read_timeout(Some(Duration::from_millis(250)))?; Ok(k) }).map_err(|e| e.to_string())?; let mut b = vec![0; 4096];
        let mut ask = |m: &[u8], action: u32, id: u32, min: usize| -> Result<Vec<u8>, String> { for wait in [4, 8, 12] { let _ = k.send(m); let end = Instant::now() + Duration::from_secs(wait); while Instant::now() < end { if stop.stopped() { return Err(String::new()); } let Ok(n) = k.recv(&mut b) else { continue }; if n < 8 || b[4..8] != id.to_be_bytes() { continue; } let c = u32::from_be_bytes(b[..4].try_into().unwrap()); if c == 3 { return Err(format!("The tracker says: {}", String::from_utf8_lossy(&b[8..n]).trim_end_matches('\0'))); } if c == action && n >= min { return Ok(b[8..n].to_vec()); } } } Err("The tracker did not respond.".into()) };
        let id = random(); let mut m = 0x41727101980u64.to_be_bytes().to_vec(); m.extend(0u32.to_be_bytes()); m.extend(id.to_be_bytes()); let c = ask(&m, 0, id, 16)?; let id = random(); let mut m = c[..8].to_vec(); m.extend(1u32.to_be_bytes()); m.extend(id.to_be_bytes()); m.extend(self.hash); m.extend(self.me); for n in [got, left, given] { m.extend(n.to_be_bytes()); } m.extend(match event { "completed" => 1u32, "started" => 2, "stopped" => 3, _ => 0 }.to_be_bytes()); m.extend([0; 4]); m.extend(u32::from_be_bytes(self.me[16..].try_into().unwrap()).to_be_bytes()); m.extend(100u32.to_be_bytes()); m.extend(self.o.port.to_be_bytes());
        let r = ask(&m, 1, id, 20)?; Ok((compact(&r[12..], false), u32::from_be_bytes(r[..4].try_into().unwrap()) as u64, a.ip().is_loopback()))
    }

    // ---- DHT: finding people without a tracker, as a read-only visitor -------------------------
    fn lookup(&self) {
        static GOOD: Mutex<Vec<SocketAddr>> = Mutex::new(vec![]); let Ok(k) = UdpSocket::bind("0.0.0.0:0") else { return }; let _ = k.set_read_timeout(Some(Duration::from_millis(100))); let mut me = [0u8; 20]; for c in me.chunks_mut(4) { c.copy_from_slice(&random().to_le_bytes()); }
        let far = |id: &[u8; 20]| -> [u8; 20] { std::array::from_fn(|i| id[i] ^ self.hash[i]) }; let mut near: Vec<([u8; 20], SocketAddr, u8)> = vec![]; let mut seen: HashSet<SocketAddr> = HashSet::new(); let mut first: Vec<SocketAddr> = GOOD.lock().unwrap().iter().rev().take(30).copied().collect(); for r in &self.o.routers { if self.stop.stopped() { return; } if let Ok(a) = r.to_socket_addrs() { first.extend(a.filter(|a| a.is_ipv4()).take(2)); } } for a in first { if seen.insert(a) { near.push(([0xff; 20], a, 0)); } }
        let (mut wait, mut n, mut found, end): (HashMap<[u8; 4], (SocketAddr, Instant)>, u32, usize, _) = (HashMap::new(), random(), 0, Instant::now() + Duration::from_secs(25)); let mut b = [0u8; 2048]; let mut good = vec![];
        while !self.stop.stopped() && Instant::now() < end {
            wait.retain(|_, w| w.1.elapsed() < Duration::from_secs(3)); near.sort_by_key(|x| x.0); let mut idle = true; for x in near.iter_mut().take(24) { if wait.len() >= 16 { idle = false; break; } if x.2 == 0 { x.2 = 1; idle = false; n = n.wrapping_add(1); let t = n.to_be_bytes(); let m = Ben::dict(vec![("a", Ben::dict(vec![("id", Ben::Str(me.to_vec())), ("info_hash", Ben::Str(self.hash.to_vec()))])), ("q", Ben::Str(b"get_peers".to_vec())), ("ro", Ben::Int(1)), ("t", Ben::Str(t.to_vec())), ("y", Ben::Str(b"q".to_vec()))]); if k.send_to(&m.bytes(), x.1).is_ok() { wait.insert(t, (x.1, Instant::now())); } } } if idle && wait.is_empty() { break; }
            let Ok((len, from)) = k.recv_from(&mut b) else { continue }; let Some((d, _)) = Ben::read(&b[..len]) else { continue }; let Some(t) = d.get("t").and_then(|t| t.str()).and_then(|t| <[u8; 4]>::try_from(t).ok()) else { continue }; if wait.get(&t).is_none_or(|w| w.0 != from) { continue; } wait.remove(&t); let Some(r) = d.get("r") else { continue }; good.push(from);
            let v: Vec<SocketAddr> = r.get("values").map_or(&[][..], |v| v.list()).iter().filter_map(|x| x.str()).flat_map(|x| compact(x, x.len() == 18)).collect(); found += v.len(); self.heard(v, from.ip().is_loopback()); if let Some(x) = r.get("nodes").and_then(|x| x.str()) { for c in x.chunks_exact(26) { let id: [u8; 20] = c[..20].try_into().unwrap(); for a in compact(&c[20..], false) { if near.len() < 2000 && seen.insert(a) { near.push((far(&id), a, 0)); } } } } if found > 400 { break; }
        }
        let mut g = GOOD.lock().unwrap(); for a in good { if !g.contains(&a) { g.push(a); } } let n = g.len(); if n > 200 { g.drain(..n - 200); }
    }

    // ---- choosing what to ask for --------------------------------------------------------------
    /// The next block worth asking this peer for. Near the end, blocks others are slow with are asked for again.
    fn pick(&self, m: &Meta, s: &mut St, bits: &[u8], mine: &HashSet<(u32, u32)>) -> Option<(u32, u32)> {
        let take = |i: u32, p: &mut Partial| p.blocks.iter().position(|&b| b == 0).map(|k| { p.blocks[k] = 1; (i, k as u32) }); let n = s.have.len();
        if s.seq || !s.ends.is_empty() {   // a fixed order: the ends of files first if that is chosen, then from the start
            let ok = |i: &usize| s.want[*i] && !s.have[*i] && bit(bits, *i) && s.parts.get(&(*i as u32)).is_none_or(|p| p.blocks.contains(&0)); let first = (0..n).find(|i| s.ends.get(*i) == Some(&true) && ok(i)).or_else(|| if s.seq { (0..n).find(ok) } else { None });
            if let Some(i) = first { let k = ((m.size_of(i) + BLOCK - 1) / BLOCK) as usize; return take(i as u32, s.parts.entry(i as u32).or_insert_with(|| Partial { blocks: vec![0; k], left: k as u32, from: vec![] })); }
        }
        let mut best: Option<(u32, u32)> = None; for (&i, p) in &s.parts { if s.want[i as usize] && bit(bits, i as usize) && p.blocks.contains(&0) && best.is_none_or(|b| p.left < b.1) { best = Some((i, p.left)); } } if let Some((i, _)) = best { return take(i, s.parts.get_mut(&i).unwrap()); }
        let from = random() as usize % n.max(1); let mut rare: Option<(u16, usize)> = None; for k in 0..n { let i = (from + k) % n; if s.want[i] && !s.have[i] && bit(bits, i) && !s.parts.contains_key(&(i as u32)) && rare.is_none_or(|r| s.seen[i] < r.0) { rare = Some((s.seen[i], i)); } }
        if let Some((_, i)) = rare { let k = ((m.size_of(i) + BLOCK - 1) / BLOCK) as usize; let mut p = Partial { blocks: vec![0; k], left: k as u32, from: vec![] }; let r = take(i as u32, &mut p); s.parts.insert(i as u32, p); return r; }
        let St { parts, want, left, .. } = s; if parts.keys().filter(|i| want[**i as usize]).count() < *left { return None; } for (&i, p) in parts.iter_mut() { if want[i as usize] && bit(bits, i as usize) { if let Some(k) = (0..p.blocks.len()).find(|&k| p.blocks[k] < 3 && !mine.contains(&(i, k as u32))) { p.blocks[k] += 1; return Some((i, k as u32)); } } } None
    }
    fn release(s: &mut St, v: impl IntoIterator<Item = (u32, u32)>) { for (i, k) in v { if let Some(b) = s.parts.get_mut(&i).and_then(|p| p.blocks.get_mut(k as usize)) { if *b != TAKEN && *b > 0 { *b -= 1; } } } }

    /// Stores a block; when it completes a piece, checks the piece before anyone hears about it.
    fn block(&self, id: u64, i: u32, k: u32, data: &[u8]) -> Result<(), Error> {
        let (m, st) = (self.meta.get().unwrap(), self.store.get().unwrap()); { let mut s = self.st.lock().unwrap(); let Some(p) = s.parts.get_mut(&i) else { return Ok(()) }; let b = &mut p.blocks[k as usize]; if *b == TAKEN { return Ok(()); } *b = TAKEN; if !p.from.contains(&id) { p.from.push(id); } }
        if !st.write(i as i64 * m.piece + k as i64 * BLOCK, data)? { return Ok(()); } self.got.fetch_add(data.len() as i64, Relaxed); { let mut s = self.st.lock().unwrap(); let p = s.parts.get_mut(&i).unwrap(); p.left -= 1; if p.left > 0 { return Ok(()); } } let good = st.check(i as usize)?; let mut s = self.st.lock().unwrap(); let p = s.parts.remove(&i).unwrap();
        if good { s.have[i as usize] = true; if s.want[i as usize] { s.left = s.left.saturating_sub(1); } s.log.push(i); } else { let alone = p.from.len() == 1; for f in p.from { if let Some(a) = s.peers.get(&f).map(|p| p.addr) { if let Some(k) = s.known.get_mut(&a) { k.strikes += if alone { 3 } else { 1 }; } } } } Ok(())
    }

    // ---- one conversation ----------------------------------------------------------------------
    fn hello(&self, c: &mut TcpStream) -> io::Result<()> { let mut m = b"\x13BitTorrent protocol\0\0\0\0\0\x10\0\0".to_vec(); m.extend(self.hash); m.extend(self.me); c.write_all(&m) }
    /// Talks until either side has had enough. True if it was a real, working peer.
    fn talk(self: &Arc<Self>, mut c: TcpStream, addr: SocketAddr, ours: bool) -> bool {
        let _ = c.set_nodelay(true); let _ = c.set_write_timeout(Some(Duration::from_secs(15))); if ours && self.hello(&mut c).is_err() { return false; } let Some(h) = shake(&mut c, &self.stop) else { return false }; if h.1 != self.hash || h.2 == self.me { return false; } if !ours && self.hello(&mut c).is_err() { return false; }
        let id = self.next.fetch_add(1, Relaxed); { let mut s = self.st.lock().unwrap(); if s.peers.len() >= self.o.peers + 10 || s.known.get(&addr).is_some_and(|k| k.strikes >= 3) { return false; } s.peers.insert(id, Peer { addr, client: client(&h.2), down: 0, up: 0, was: (0, 0), rate: (0.0, 0.0), wants_us: false, give: false, choked: true, ours, done: 0.0 }); }
        let mut t = Talk { s: self, c, id, bits: vec![], counted: false, listed: false, choked: true, choking: true, interested: false, log: 0, mine: HashMap::new(), asks: VecDeque::new(), ext: h.0[5] & 0x10 != 0, size: 0, meta_id: 0, pex_id: 0, info_asked: None, pex_sent: HashSet::new(), pex_at: Instant::now() + Duration::from_secs(20), heard: Instant::now(), data: Instant::now(), said: Instant::now(), look: Instant::now(), greeted: false }; let r = t.run(); let (bits, counted, mine) = (std::mem::take(&mut t.bits), t.counted, std::mem::take(&mut t.mine));
        let mut s = self.st.lock().unwrap(); Self::release(&mut s, mine.into_keys()); if counted { for i in 0..s.seen.len() { if bit(&bits, i) { s.seen[i] = s.seen[i].saturating_sub(1); } } } s.peers.remove(&id); drop(s); if let Err(Error::Io(e)) = r { if matches!(e.raw_os_error(), Some(112 | 39)) { self.broken(Error::Fatal("The disk is full.".into())); } else if e.kind() == io::ErrorKind::PermissionDenied { self.broken(Error::Io(e)); } } true
    }
}

fn client(id: &[u8; 20]) -> String { let c = String::from_utf8_lossy(&id[1..3]).into_owned(); if id[0] != b'-' { return "Unknown".into(); } let v = |i: usize| (id[i] as char).to_digit(36).unwrap_or(0); format!("{} {}.{}.{}", match c.as_str() { "qB" => "qBittorrent", "TR" => "Transmission", "UT" => "\u{b5}Torrent", "DE" => "Deluge", "lt" | "LT" => "libtorrent", "BI" => "BiglyBT", "PD" => "PDM", "KT" => "KTorrent", "A2" => "aria2", _ => &c }, v(3), v(4), v(5)) }
fn shake(c: &mut TcpStream, stop: &Stop) -> Option<([u8; 8], [u8; 20], [u8; 20])> { let _ = c.set_read_timeout(Some(Duration::from_millis(200))); let (mut b, mut n, t) = ([0u8; 68], 0, Instant::now()); while n < 68 { if stop.stopped() || t.elapsed() > Duration::from_secs(10) { return None; } match c.read(&mut b[n..]) { Ok(0) => return None, Ok(k) => n += k, Err(e) if matches!(e.kind(), io::ErrorKind::WouldBlock | io::ErrorKind::TimedOut) => {} Err(_) => return None } if n > 0 && b[..n.min(20)] != b"\x13BitTorrent protocol"[..n.min(20)] { return None; } } Some((b[20..28].try_into().unwrap(), b[28..48].try_into().unwrap(), b[48..].try_into().unwrap())) }

struct Talk<'a> { s: &'a Arc<Swarm>, c: TcpStream, id: u64, bits: Vec<u8>, counted: bool, /** Their full list of pieces has come. */ listed: bool, /** They won't send to us. */ choked: bool, /** We won't send to them. */ choking: bool, interested: bool, log: usize, mine: HashMap<(u32, u32), Instant>, asks: VecDeque<(u32, u32, u32)>, ext: bool, /** How long they say the description is. */ size: usize, meta_id: u8, pex_id: u8, info_asked: Option<(usize, Instant)>, pex_sent: HashSet<SocketAddr>, pex_at: Instant, heard: Instant, data: Instant, said: Instant, look: Instant, greeted: bool }
const DONE: Error = Error::Early;
fn u32_at(b: &[u8], i: usize) -> Option<u32> { Some(u32::from_be_bytes(b.get(i..i + 4)?.try_into().ok()?)) }
impl Talk<'_> {
    fn send(&mut self, id: u8, parts: &[&[u8]]) -> Result<(), Error> { let n: usize = parts.iter().map(|p| p.len()).sum(); let mut m = Vec::with_capacity(n + 5); m.extend((n as u32 + 1).to_be_bytes()); m.push(id); for p in parts { m.extend(*p); } self.said = Instant::now(); self.c.write_all(&m).map_err(|_| DONE) }
    fn with<T>(&self, f: impl FnOnce(&mut Peer) -> T) -> Option<T> { self.s.st.lock().unwrap().peers.get_mut(&self.id).map(f) }
    fn run(&mut self) -> Result<(), Error> {
        if self.ext { let mut v = vec![("m", Ben::dict(vec![("ut_metadata", Ben::Int(2)), ("ut_pex", Ben::Int(1))])), ("reqq", Ben::Int(250)), ("v", Ben::Str(format!("PDM {}", env!("CARGO_PKG_VERSION")).into_bytes()))]; if self.s.o.open { v.push(("p", Ben::Int(self.s.o.port as i64))); } if let Some(m) = self.s.meta.get() { v.push(("metadata_size", Ben::Int(m.info.len() as i64))); } let b = Ben::dict(v).bytes(); self.send(20, &[&[0], &b])?; }
        let mut b: Vec<u8> = Vec::with_capacity(1 << 17); let mut tmp = vec![0u8; 1 << 17];   // more than is sent per round, so two busy sides never wait for each other
        loop {
            if self.s.stop.stopped() { return Ok(()); } self.housekeeping()?; // Even the shortest timed read takes a whole tick of the Windows clock, so don't wait at all while there is data to send.
            let more = !self.asks.is_empty() && !self.choking; if more { let _ = self.c.set_nonblocking(true); } let r = self.c.read(&mut tmp); if more { let _ = self.c.set_nonblocking(false); }
            match r { Ok(0) => return Ok(()), Ok(n) => { b.extend(&tmp[..n]); self.heard = Instant::now(); } Err(e) if matches!(e.kind(), io::ErrorKind::WouldBlock | io::ErrorKind::TimedOut) => {} Err(_) => return Ok(()) }
            let mut at = 0; while let Some(n) = u32_at(&b, at).map(|n| n as usize) { if n > 2 << 20 { return Ok(()); } if b.len() < at + 4 + n { break; } if n > 0 { let m = b[at + 4..at + 4 + n].to_vec(); self.message(m[0], &m[1..])?; } at += 4 + n; } if at > 0 { b.drain(..at); }
        }
    }
    fn message(&mut self, id: u8, b: &[u8]) -> Result<(), Error> {
        match id {
            0 => { self.choked = true; let v: Vec<_> = self.mine.drain().map(|x| x.0).collect(); let mut s = self.s.st.lock().unwrap(); Swarm::release(&mut s, v); if let Some(p) = s.peers.get_mut(&self.id) { p.choked = true; } }
            1 => { self.choked = false; self.data = Instant::now(); self.with(|p| p.choked = false); } 2 => { self.with(|p| p.wants_us = true); } 3 => { self.with(|p| p.wants_us = false); }
            4 => { let i = u32_at(b, 0).ok_or(DONE)? as usize; if i > 4_000_000 { return Err(DONE); } if self.bits.len() <= i / 8 { self.bits.resize(i / 8 + 1, 0); } if !bit(&self.bits, i) { self.bits[i / 8] |= 128 >> (i % 8); if self.counted { let mut s = self.s.st.lock().unwrap(); if i >= s.seen.len() { return Err(DONE); } s.seen[i] = s.seen[i].saturating_add(1); } } self.look = Instant::now(); }
            5 => { if self.listed || b.len() > 500_000 { return Err(DONE); } self.listed = true; if self.counted { if b.len() != self.bits.len() { return Err(DONE); } let mut s = self.s.st.lock().unwrap(); for i in 0..s.seen.len() { if bit(b, i) && !bit(&self.bits, i) { s.seen[i] = s.seen[i].saturating_add(1); } } drop(s); for (a, b) in self.bits.iter_mut().zip(b) { *a |= b; } } else { self.bits = b.to_vec(); } self.look = Instant::now(); }
            6 => { let (i, o, n) = (u32_at(b, 0).ok_or(DONE)?, u32_at(b, 4).ok_or(DONE)?, u32_at(b, 8).ok_or(DONE)?); if n == 0 || n > 131072 || self.asks.len() > 600 { return Err(DONE); } if !self.choking { self.asks.push_back((i, o, n)); } } 8 => { if let (Some(i), Some(o), Some(n)) = (u32_at(b, 0), u32_at(b, 4), u32_at(b, 8)) { self.asks.retain(|a| *a != (i, o, n)); } }
            7 => { let (i, o) = (u32_at(b, 0).ok_or(DONE)?, u32_at(b, 4).ok_or(DONE)?); let d = &b[8..]; let k = (i, o / BLOCK as u32); let m = self.s.meta.get().ok_or(DONE)?; if o as i64 % BLOCK != 0 || i as usize >= m.pieces() || d.len() as i64 != BLOCK.min(m.size_of(i as usize) - o as i64) { return Err(DONE); } if self.mine.remove(&k).is_none() { return Ok(()); } self.data = Instant::now(); let n = d.len(); self.with(|p| p.down += n as i64); self.s.block(self.id, i, k.1, d)?; (self.s.down)(n, &self.s.stop); }
            20 => self.extended(*b.first().ok_or(DONE)?, &b[1..])?, _ => {}
        } Ok(())
    }
    fn extended(&mut self, id: u8, b: &[u8]) -> Result<(), Error> {
        let Some((d, used)) = Ben::read(b) else { return Ok(()) };
        match id {
            0 => { let m = |k: &str| d.get("m").and_then(|m| m.get(k)).and_then(|n| n.int()).filter(|n| (1..256).contains(n)).unwrap_or(0) as u8; self.meta_id = m("ut_metadata"); self.pex_id = m("ut_pex"); if let Some(v) = d.get("v").and_then(|v| v.str()) { let v: String = String::from_utf8_lossy(v).chars().filter(|c| !c.is_control()).take(40).collect(); self.with(|p| p.client = v); } if let Some(n) = d.get("metadata_size").and_then(|n| n.int()).filter(|n| (1..=32 << 20).contains(n)) { self.size = n as usize; } }
            1 => if !self.s.meta.get().is_some_and(|m| m.private) { let g = |k: &str, six| d.get(k).and_then(|x| x.str()).map_or(vec![], |x| compact(x, six)); let v: Vec<_> = g("added", false).into_iter().chain(g("added6", true)).take(200).collect(); let near = self.c.peer_addr().is_ok_and(|a| a.ip().to_canonical().is_loopback()); self.s.heard(v, near); },
            2 => { let t = d.get("msg_type").and_then(|t| t.int()); let i = d.get("piece").and_then(|p| p.int()).filter(|p| *p >= 0).ok_or(DONE)? as usize;
                if t == Some(0) { let r = self.s.meta.get().and_then(|m| m.info.chunks(16384).nth(i).map(|c| (c.to_vec(), m.info.len()))); let (h, c) = match r { Some((c, n)) => (Ben::dict(vec![("msg_type", Ben::Int(1)), ("piece", Ben::Int(i as i64)), ("total_size", Ben::Int(n as i64))]), c), None => (Ben::dict(vec![("msg_type", Ben::Int(2)), ("piece", Ben::Int(i as i64))]), vec![]) }; let id = self.meta_id; if id != 0 { self.send(20, &[&[id], &h.bytes(), &c])?; } }
                else if t == Some(1) && self.s.meta.get().is_none() { self.info_asked = None; let mut s = self.s.st.lock().unwrap(); if i < s.info.len() { let want = 16384.min(s.info_size - i * 16384); if b.len() - used == want { s.info[i] = Some(b[used..].to_vec()); s.info_from.insert(self.id); s.info_at = Some(Instant::now()); } } if s.info_size > 0 && s.info.iter().all(|x| x.is_some()) { let raw: Vec<u8> = s.info.iter().flatten().flatten().copied().collect(); if Sha1::of(&raw) == self.s.hash { match Meta::from_info(&raw) { Ok(m) => { let _ = self.s.meta.set(Arc::new(m)); } Err(e) => { drop(s); self.s.broken(Error::Fatal(e)); } } } else {   // someone lied; start again, and don't go back to a person who sent all of it
                    s.info_size = 0; s.info.clear(); let from: Vec<u64> = s.info_from.drain().collect(); let n = if from.len() == 1 { 3 } else { 1 }; for f in &from { if let Some(a) = s.peers.get(f).map(|p| p.addr) { if let Some(k) = s.known.get_mut(&a) { k.strikes += n; } } } if from == [self.id] { return Err(DONE); } } } }
                else if t == Some(2) { self.info_asked = None; self.meta_id = 0; } }
            _ => {}
        } Ok(())
    }
    fn housekeeping(&mut self) -> Result<(), Error> {
        let t = Instant::now(); if t - self.heard > Duration::from_secs(150) { return Err(DONE); } if t - self.said > Duration::from_secs(90) { self.said = t; self.c.write_all(&[0; 4]).map_err(|_| DONE)?; }
        if self.s.meta.get().is_none() {   // a magnet link: get the description from people first
            if self.info_asked.is_some_and(|a| a.1.elapsed() > Duration::from_secs(15)) { return Err(DONE); } if self.meta_id != 0 && self.size > 0 && self.info_asked.is_none() { let i = { let mut s = self.s.st.lock().unwrap(); if s.info_size != self.size { if s.info_size != 0 && s.info_at.is_some_and(|a| a.elapsed() < Duration::from_secs(5)) { return Ok(()); } s.info_size = self.size; s.info = vec![None; self.size.div_ceil(16384)]; s.info_from.clear(); s.info_at = Some(t); } let v: Vec<usize> = (0..s.info.len()).filter(|&i| s.info[i].is_none()).collect(); if v.is_empty() { None } else { Some(v[random() as usize % v.len()]) } }; if let Some(i) = i { let b = Ben::dict(vec![("msg_type", Ben::Int(0)), ("piece", Ben::Int(i as i64))]).bytes(); let id = self.meta_id; self.send(20, &[&[id], &b])?; self.info_asked = Some((i, t)); } } return Ok(());
        }
        let (Some(m), Some(store)) = (self.s.meta.get().cloned(), self.s.store.get()) else { return Ok(()) };
        if !self.greeted { self.greeted = true; let v = { let s = self.s.st.lock().unwrap(); self.log = s.log.len(); if s.have.contains(&true) { Some(pack(&s.have)) } else { None } }; if let Some(v) = v { self.send(5, &[&v])?; } }
        if !self.counted { self.bits.resize(m.pieces().div_ceil(8), 0); let mut s = self.s.st.lock().unwrap(); for i in 0..m.pieces() { if bit(&self.bits, i) { s.seen[i] = s.seen[i].saturating_add(1); } } self.counted = true; self.look = t; }
        let new: Vec<u32> = { let s = self.s.st.lock().unwrap(); s.log[self.log..].to_vec() }; self.log += new.len(); for i in new { self.send(4, &[&i.to_be_bytes()])?; }
        if self.look <= t { self.look = t + Duration::from_secs(3); let (need, full) = { let mut s = self.s.st.lock().unwrap(); let n = m.pieces(); let (mut need, mut k) = (false, 0); for i in 0..n { if bit(&self.bits, i) { k += 1; need |= s.want[i] && !s.have[i]; } } if let Some(p) = s.peers.get_mut(&self.id) { p.done = k as f64 / n as f64; } (need, k == n && s.left == 0) }; if full && t - self.data > Duration::from_secs(20) { return Err(DONE); } if need != self.interested { self.interested = need; self.send(if need { 2 } else { 3 }, &[])?; } }
        let give = self.with(|p| p.give && p.wants_us).unwrap_or(false); if give == self.choking { self.choking = !give; if self.choking { self.asks.clear(); } self.send(if give { 1 } else { 0 }, &[])?; }
        if !self.choked && self.interested { let rate = self.with(|p| p.rate.0).unwrap_or(0.0); let depth = ((rate * 2.0 / BLOCK as f64) as usize).clamp(8, 250); if self.mine.len() <= depth * 3 / 4 { let mut ask = vec![]; { let mut s = self.s.st.lock().unwrap(); let mut mine: HashSet<(u32, u32)> = self.mine.keys().copied().collect(); while mine.len() < depth { match self.s.pick(&m, &mut s, &self.bits, &mine) { Some(x) => { mine.insert(x); ask.push(x); } None => break } } } if !ask.is_empty() { if self.mine.is_empty() { self.data = t; } let mut b = Vec::with_capacity(ask.len() * 17); for (i, k) in ask { let o = k as i64 * BLOCK; let n = BLOCK.min(m.size_of(i as usize) - o); b.extend(13u32.to_be_bytes()); b.push(6); b.extend(i.to_be_bytes()); b.extend((o as u32).to_be_bytes()); b.extend((n as u32).to_be_bytes()); self.mine.insert((i, k), t); } self.said = t; self.c.write_all(&b).map_err(|_| DONE)?; } } }
        if !self.mine.is_empty() && t - self.data > Duration::from_secs(45) { return Err(DONE); }
        for _ in 0..4 { if self.choking { break; } let Some((i, o, n)) = self.asks.pop_front() else { break }; if i as usize >= m.pieces() || o as i64 + n as i64 > m.size_of(i as usize) { return Err(DONE); } if !self.s.st.lock().unwrap().have[i as usize] { continue; } let mut b = vec![0; n as usize]; if store.read(i as i64 * m.piece + o as i64, &mut b).is_err() { self.s.st.lock().unwrap().have[i as usize] = false; continue; } (self.s.up)(n as usize, &self.s.stop); self.send(7, &[&i.to_be_bytes(), &o.to_be_bytes(), &b])?; self.s.given.fetch_add(n as i64, Relaxed); self.with(|p| p.up += n as i64); }
        if self.pex_id != 0 && self.pex_at <= t && !m.private { self.pex_at = t + Duration::from_secs(70); let v: Vec<SocketAddr> = self.s.st.lock().unwrap().peers.values().filter(|p| p.ours && p.addr.is_ipv4()).map(|p| p.addr).filter(|a| !self.pex_sent.contains(a)).take(50).collect(); if !v.is_empty() { let b: Vec<u8> = v.iter().flat_map(|a| { let mut x = match a.ip() { IpAddr::V4(i) => i.octets().to_vec(), _ => vec![] }; x.extend(a.port().to_be_bytes()); x }).collect(); let f = vec![0u8; v.len()]; self.pex_sent.extend(v); let id = self.pex_id; let b = Ben::dict(vec![("added", Ben::Str(b)), ("added.f", Ben::Str(f)), ("dropped", Ben::Str(vec![]))]).bytes(); self.send(20, &[&[id], &b])?; } }
        Ok(())
    }
}

/// Accepts connections from others for any running torrent. Returns the port, or None if it is taken.
pub fn listen(at: SocketAddr) -> Option<u16> {
    static OPEN: Mutex<Vec<(SocketAddr, u16)>> = Mutex::new(vec![]); let mut o = OPEN.lock().unwrap(); if at.port() != 0 { if let Some(x) = o.iter().find(|x| x.0 == at) { return Some(x.1); } } let l = TcpListener::bind(at).ok()?; let port = l.local_addr().ok()?.port(); o.push((at, port));
    static BUSY: AtomicUsize = AtomicUsize::new(0); spawn("torrent port", move || for c in l.incoming() { let Ok(c) = c else { thread::sleep(Duration::from_millis(200)); continue }; if BUSY.load(Relaxed) > 200 { continue; } BUSY.fetch_add(1, Relaxed); if !spawn("peer", move || { (move || { let a = c.peer_addr().ok()?; let mut b = [0u8; 48]; c.set_read_timeout(Some(Duration::from_secs(8))).ok()?; let mut n = 0; while n < 48 { n = c.peek(&mut b).ok()?; if n == 0 || b[..n.min(20)] != b"\x13BitTorrent protocol"[..n.min(20)] { return None; } if n < 48 { thread::sleep(Duration::from_millis(30)); } } let s = all().lock().unwrap().iter().filter_map(|w| w.upgrade()).find(|s| s.hash == b[28..48] && !s.stop.stopped() && s.store.get().is_some())?; s.live.fetch_add(1, AcqRel); s.talk(c, a, false); s.live.fetch_sub(1, AcqRel); Some(()) })(); BUSY.fetch_sub(1, Relaxed); }) { BUSY.fetch_sub(1, Relaxed); } }); Some(port)
}
