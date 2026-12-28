//! Reads the playlists of streaming video (HLS and DASH). Copy-protected and live streams are refused.
use crate::{http::Url, xml::Node};
use std::{ffi::c_void, ptr::{null, null_mut}};

#[derive(Clone, Debug, PartialEq)] pub struct Part { pub url: String, pub range: Option<(i64, i64)>, pub key: Option<(String, [u8; 16])> }
/// One choice in the quality list. For HLS these are playlist addresses, for DASH track names.
#[derive(Clone, Debug, PartialEq)] pub struct Quality { pub label: String, pub video: String, pub audio: String, pub rate: i64, pub height: i64 }
pub const PROTECTED: &str = "This video is copy-protected, so PDM can't download it."; pub const LIVE: &str = "This is a live stream. PDM can only download finished videos.";

pub fn kind_of(url: &str, ctype: &str) -> &'static str { if crate::tube::id(url).is_some() { return crate::tube::KIND; } let t = ctype.to_ascii_lowercase(); let p = Url::parse(url).map_or(String::new(), |u| u.path.split('?').next().unwrap_or("").to_ascii_lowercase()); if t.contains("mpegurl") || p.ends_with(".m3u8") { "hls" } else if t.contains("dash+xml") || p.ends_with(".mpd") { "dash" } else { "" } }
fn join(base: &str, u: &str) -> Result<String, String> { Url::parse(base).and_then(|b| b.join(u)).filter(|u| !u.ftp).map(|u| u.text()).ok_or_else(|| "The video's playlist has an address PDM can't read.".into()) }
fn attrs(s: &str) -> Vec<(String, String)> { let (mut v, mut q, mut cur) = (vec![], false, String::new()); for c in s.chars().chain([',']) { if c == '"' { q = !q; } else if c == ',' && !q { if let Some((k, x)) = cur.split_once('=') { v.push((k.trim().to_string(), x.to_string())); } cur.clear(); } else { cur.push(c); } } v }
fn get<'a>(v: &'a [(String, String)], k: &str) -> &'a str { v.iter().find(|x| x.0 == k).map_or("", |x| &x.1) }
fn mbps(n: i64) -> String { if n <= 0 { String::new() } else if n < 1_000_000 { format!(" ({} kbps)", n / 1000) } else { format!(" ({:.1} Mbps)", n as f64 / 1e6) } }

/// The qualities on offer, best first.
pub fn qualities(kind: &str, text: &str, base: &str) -> Result<Vec<Quality>, String> {
    let mut v = vec![];
    if kind == "dash" {
        let t = tracks(text, base)?; let mut a: Vec<&Track> = t.iter().filter(|t| t.audio).collect(); a.sort_by_key(|t| -t.rate); let best = a.first().map_or(String::new(), |t| t.id.clone());
        for x in t.iter().filter(|t| !t.audio) { v.push(Quality { label: format!("{}{}", if x.height > 0 { format!("{}p", x.height) } else { "Video".into() }, mbps(x.rate)), video: x.id.clone(), audio: best.clone(), rate: x.rate, height: x.height }); } for x in a { v.push(Quality { label: format!("Sound only{}", mbps(x.rate)), video: String::new(), audio: x.id.clone(), rate: x.rate, height: -1 }); }
    } else {
        if !text.trim_start_matches('\u{feff}').trim_start().starts_with("#EXTM3U") { return Err("This isn't a video playlist.".into()); } if text.contains("#EXT-X-SESSION-KEY") && protected_key(text, "#EXT-X-SESSION-KEY:") { return Err(PROTECTED.into()); } let mut sound: Vec<(String, String, bool)> = vec![]; let mut next: Option<Vec<(String, String)>> = None; let mut found = vec![];
        for l in text.lines().map(|l| l.trim()) { if let Some(a) = l.strip_prefix("#EXT-X-MEDIA:") { let a = attrs(a); if get(&a, "TYPE") == "AUDIO" && !get(&a, "URI").is_empty() { sound.push((get(&a, "GROUP-ID").into(), join(base, get(&a, "URI"))?, get(&a, "DEFAULT") == "YES")); } } else if let Some(a) = l.strip_prefix("#EXT-X-STREAM-INF:") { next = Some(attrs(a)); } else if !l.is_empty() && !l.starts_with('#') { if let Some(a) = next.take() { found.push((a, join(base, l)?)); } } }
        for (a, u) in found { let rate = get(&a, "BANDWIDTH").parse().unwrap_or(0); let h = get(&a, "RESOLUTION").split_once('x').and_then(|x| x.1.parse().ok()).unwrap_or(0); let c = get(&a, "CODECS"); let only = h == 0 && !c.is_empty() && c.split(',').all(|c| c.trim().starts_with("mp4a") || c.trim().starts_with("ac-3") || c.trim().starts_with("ec-3") || c.trim().starts_with("opus")); let g = get(&a, "AUDIO"); let s = sound.iter().filter(|s| s.0 == g).max_by_key(|s| s.2).map_or(String::new(), |s| s.1.clone());
            if only { v.push(Quality { label: format!("Sound only{}", mbps(rate)), video: String::new(), audio: u, rate, height: -1 }); } else { v.push(Quality { label: format!("{}{}", if h > 0 { format!("{h}p") } else { "Video".into() }, mbps(rate)), audio: if s == u { String::new() } else { s }, video: u, rate, height: h }); } }
        if v.is_empty() { if text.contains("#EXTINF") { hls_parts(text, base)?; v.push(Quality { label: "Original quality".into(), video: base.into(), audio: String::new(), rate: 0, height: 0 }); } }
    }
    if v.is_empty() { return Err("PDM couldn't find a video in this playlist.".into()); } v.sort_by_key(|q| (-q.height, -q.rate)); v.dedup_by(|a, b| a.label == b.label && a.audio == b.audio); Ok(v)
}
fn protected_key(text: &str, tag: &str) -> bool { text.lines().filter_map(|l| l.trim().strip_prefix(tag)).any(|a| { let a = attrs(a); let f = get(&a, "KEYFORMAT"); !matches!(get(&a, "METHOD"), "NONE" | "AES-128") || !matches!(f, "" | "identity") }) }

pub fn hls_parts(text: &str, base: &str) -> Result<Vec<Part>, String> {
    if protected_key(text, "#EXT-X-KEY:") { return Err(PROTECTED.into()); } if !text.contains("#EXT-X-ENDLIST") { return Err(LIVE.into()); }
    let (mut v, mut seq, mut key, mut range, mut last): (Vec<Part>, u128, Option<(String, Option<[u8; 16]>)>, Option<(i64, i64)>, (String, i64)) = (vec![], 0, None, None, (String::new(), 0));
    let span = |s: &str, u: &str, last: &(String, i64)| -> Option<(i64, i64)> { let (n, o) = s.split_once('@').map_or((s, None), |x| (x.0, Some(x.1))); let n: i64 = n.trim().parse().ok().filter(|n| *n > 0)?; let o = match o { Some(o) => o.trim().parse().ok()?, None if last.0 == u => last.1, None => 0 }; Some((o, o.checked_add(n)? - 1)) }; let mut want: Option<String> = None;
    for l in text.lines().map(|l| l.trim()) {
        if let Some(n) = l.strip_prefix("#EXT-X-MEDIA-SEQUENCE:") { seq = n.trim().parse().unwrap_or(0); } else if let Some(a) = l.strip_prefix("#EXT-X-KEY:") { let a = attrs(a); key = if get(&a, "METHOD") == "NONE" { None } else { let iv = get(&a, "IV").trim_start_matches("0x").trim_start_matches("0X"); let iv = if iv.is_empty() { None } else { Some(u128::from_str_radix(iv, 16).map_err(|_| "The video's playlist has a key PDM can't read.")?.to_be_bytes()) }; Some((join(base, get(&a, "URI"))?, iv)) }; }
        else if let Some(b) = l.strip_prefix("#EXT-X-BYTERANGE:") { want = Some(b.into()); }
        else if let Some(a) = l.strip_prefix("#EXT-X-MAP:") { let a = attrs(a); let u = join(base, get(&a, "URI"))?; let b = get(&a, "BYTERANGE"); let r = if b.is_empty() { None } else { Some(span(b, &u, &last).ok_or("The video's playlist has a bad range.")?) }; v.push(Part { url: u, range: r, key: key.clone().and_then(|(u, iv)| iv.map(|iv| (u, iv))) }); }
        else if !l.is_empty() && !l.starts_with('#') { let u = join(base, l)?; if let Some(b) = want.take() { let r = span(&b, &u, &last).ok_or("The video's playlist has a bad range.")?; last = (u.clone(), r.1 + 1); range = Some(r); } v.push(Part { url: u, range: range.take(), key: key.as_ref().map(|(u, iv)| (u.clone(), iv.unwrap_or(seq.to_be_bytes()))) }); seq = seq.wrapping_add(1); if v.len() > 100_000 { return Err("This playlist is too long.".into()); } }
    }
    if v.is_empty() { Err("This playlist is empty.".into()) } else { Ok(v) }
}

pub struct Track { pub id: String, pub audio: bool, pub rate: i64, pub height: i64, pub parts: Vec<Part> }
fn seconds(s: &str) -> f64 { let (mut n, mut t, mut time) = (String::new(), 0.0, false); for c in s.chars() { match c { 'P' => {} 'T' => time = true, '0'..='9' | '.' => n.push(c), _ => { let x: f64 = n.parse().unwrap_or(0.0); n.clear(); t += x * match c { 'D' => 86400.0, 'H' => 3600.0, 'M' if time => 60.0, 'S' => 1.0, _ => 0.0 }; } } } t }
fn local(n: &Node) -> &str { n.name.rsplit(':').next().unwrap_or("") }
fn kids<'a>(n: &'a Node, k: &'a str) -> impl Iterator<Item = &'a Node> { n.kids.iter().filter(move |x| local(x) == k) }
fn fill(t: &str, id: &str, rate: i64, num: i64, time: i64) -> String {
    let mut o = String::new(); let mut p = t.split('$'); o.push_str(p.next().unwrap_or("")); while let Some(k) = p.next() { let (n, w) = k.split_once('%').map_or((k, 0), |(n, f)| (n, f.trim_start_matches('0').trim_end_matches('d').parse::<usize>().unwrap_or(0).min(20))); match n { "" => o.push('$'), "RepresentationID" => o.push_str(id), "Number" => o += &format!("{num:0w$}"), "Time" => o += &format!("{time:0w$}"), "Bandwidth" => o += &format!("{rate:0w$}"), _ => {} } o.push_str(p.next().unwrap_or("")); } o
}
pub fn tracks(text: &str, base: &str) -> Result<Vec<Track>, String> {
    let m = Node::parse(text).filter(|m| local(m) == "MPD").ok_or("This isn't a video playlist PDM understands.")?; if m.attr("type") == "dynamic" { return Err(LIVE.into()); } let ps: Vec<&Node> = kids(&m, "Period").collect(); if ps.len() != 1 { return Err("This video comes in several separate sections, which PDM can't join.".into()); } let p = ps[0];
    let total = if p.attr("duration").is_empty() { seconds(m.attr("mediaPresentationDuration")) } else { seconds(p.attr("duration")) }; let rebase = |b: &str, n: &Node| -> Result<String, String> { kids(n, "BaseURL").next().map_or(Ok(b.to_string()), |x| join(b, x.text.trim())) }; let b1 = rebase(&rebase(base, &m)?, p)?; let mut out: Vec<Track> = vec![]; let mut locked = false; let mut all = 0;
    for s in kids(p, "AdaptationSet") { let b2 = rebase(&b1, s)?;
        for r in kids(s, "Representation") {
            let both = |k: &str| { let v = r.attr(k); if v.is_empty() { s.attr(k) } else { v } }; let mime = format!("{} {}", both("mimeType"), s.attr("contentType")); let audio = mime.contains("audio"); if !audio && !mime.contains("video") { continue; } if kids(s, "ContentProtection").next().is_some() || kids(r, "ContentProtection").next().is_some() { locked = true; continue; }
            let b = rebase(&b2, r)?; let rate = r.attr("bandwidth").parse().unwrap_or(0); let id = r.attr("id"); let mut parts = vec![]; let span = |s: &str| s.split_once('-').and_then(|(a, b)| Some((a.parse().ok()?, b.parse().ok()?))); let find = |k: &str| [r, s, p].into_iter().filter_map(|n| kids(n, k).next().cloned()).collect::<Vec<_>>(); let t = find("SegmentTemplate"); let list = find("SegmentList");
            if !t.is_empty() {
                let a = |k: &str| t.iter().map(|n| n.attr(k)).find(|v| !v.is_empty()).unwrap_or(""); let scale: f64 = a("timescale").parse().unwrap_or(1.0); let mut num: i64 = a("startNumber").parse().unwrap_or(1); if !a("initialization").is_empty() { parts.push(Part { url: join(&b, &fill(a("initialization"), id, rate, 0, 0))?, range: None, key: None }); } let media = a("media"); if media.is_empty() { return Err("PDM can't read this kind of video playlist.".into()); }
                let mut add = |num: i64, time: i64| -> Result<(), String> { parts.push(Part { url: join(&b, &fill(media, id, rate, num, time))?, range: None, key: None }); if parts.len() > 100_000 || all + parts.len() > 300_000 { Err("This playlist is too long.".into()) } else { Ok(()) } };
                if let Some(l) = t.iter().find_map(|n| kids(n, "SegmentTimeline").next()) { let v: Vec<&Node> = kids(l, "S").collect(); let mut time = 0i64; let end = (total * scale) as i64 + v.first().map_or(0, |s| s.attr("t").parse().unwrap_or(0)); for (k, s) in v.iter().enumerate() { if let Ok(t) = s.attr("t").parse() { time = t; } let d: i64 = s.attr("d").parse().ok().filter(|d| *d > 0).ok_or("The video's playlist has a bad duration.")?; let mut n: i64 = s.attr("r").parse().unwrap_or(0); if n < 0 { let stop = v.get(k + 1).and_then(|x| x.attr("t").parse().ok()).unwrap_or(end); n = ((stop as i128 - time as i128 + d as i128 - 1) / d as i128 - 1).clamp(-1, 1 << 40) as i64; } for _ in 0..=n { add(num, time)?; num = num.wrapping_add(1); time = time.checked_add(d).ok_or("The video's playlist has a bad duration.")?; } } }
                else { let d: f64 = a("duration").parse().ok().filter(|d| *d > 0.0).ok_or("The video's playlist has a bad duration.")?; let n = (total * scale / d - 0.001).ceil() as i64; if n <= 0 { return Err("The video's playlist has no length.".into()); } for k in 0..n { add(num.wrapping_add(k), k.saturating_mul(d as i64))?; } }
            } else if let Some(l) = list.first() { if let Some(i) = kids(l, "Initialization").next() { parts.push(Part { url: if i.attr("sourceURL").is_empty() { b.clone() } else { join(&b, i.attr("sourceURL"))? }, range: span(i.attr("range")), key: None }); } for x in kids(l, "SegmentURL") { parts.push(Part { url: if x.attr("media").is_empty() { b.clone() } else { join(&b, x.attr("media"))? }, range: span(x.attr("mediaRange")), key: None }); } } else { parts.push(Part { url: b, range: None, key: None }); }
            all += parts.len(); if out.len() >= 500 || all > 300_000 { return Err("This playlist is too long.".into()); }
            out.push(Track { id: if id.is_empty() || out.iter().any(|t| t.id == id) { format!("{id}#{}", out.len()) } else { id.into() }, audio, rate, height: both("height").parse().unwrap_or(0), parts });
        } }
    if out.is_empty() { Err(if locked { PROTECTED } else { "PDM couldn't find a video in this playlist." }.into()) } else { Ok(out) }
}

/// Undoes the standard AES-128 scrambling some HLS playlists use.
pub fn decrypt(data: &[u8], key: &[u8], iv: &[u8; 16]) -> Option<Vec<u8>> {
    use windows_sys::Win32::Security::Cryptography::*; if key.len() != 16 || data.is_empty() || data.len() % 16 != 0 { return None; }
    unsafe { let mut k = null_mut(); if BCryptGenerateSymmetricKey(BCRYPT_AES_CBC_ALG_HANDLE, &mut k, null_mut(), 0, key.as_ptr(), 16, 0) != 0 { return None; } let mut v = *iv; let mut o = vec![0u8; data.len()]; let mut n = 0; let e = BCryptDecrypt(k, data.as_ptr(), data.len() as u32, null::<c_void>(), v.as_mut_ptr(), 16, o.as_mut_ptr(), o.len() as u32, &mut n, BCRYPT_BLOCK_PADDING); BCryptDestroyKey(k); if e != 0 { return None; } o.truncate(n as usize); Some(o) }
}

/// The small FFmpeg that comes inside PDM, built by ffmpeg/build.sh, and its SHA-256.
static OWN: &[u8] = include_bytes!("../assets/ffmpeg.lzms"); static OWN_SHA: &[u8; 32] = include_bytes!("../assets/ffmpeg.sha256");
pub const LICENCE: &str = include_str!("../ffmpeg/LICENCE.txt");
/// FFmpeg: the one chosen in Options, or else PDM's own.
pub fn ffmpeg(home: &std::path::Path, set: &str) -> Option<std::path::PathBuf> { if !set.trim().is_empty() { if let Some(p) = program(set, "ffmpeg.exe") { return Some(p); } } own_ffmpeg(home) }
/// Unpacks PDM's own FFmpeg the first time, or when the one that is there isn't exactly it.
fn own_ffmpeg(home: &std::path::Path) -> Option<std::path::PathBuf> {
    static ONE: std::sync::Mutex<()> = std::sync::Mutex::new(()); let _g = ONE.lock().unwrap_or_else(|e| e.into_inner()); let d = crate::tube::folder(home); let p = d.join("ffmpeg.exe"); let right = |b: &[u8]| crate::sys::sha256(b) == *OWN_SHA; if std::fs::read(&p).is_ok_and(|b| right(&b)) { return Some(p); }
    let b = crate::sys::unpack(OWN).filter(|b| right(b))?; std::fs::create_dir_all(&d).ok()?; let _ = std::fs::write(d.join("FFmpeg licence.txt"), LICENCE); let new = d.join(format!("ffmpeg.new-{}", &crate::sys::random_id()[..8])); let r = std::fs::write(&new, b).and_then(|_| crate::tube::swap(&new, &p)); if r.is_err() { let _ = std::fs::remove_file(new); return None; } Some(p)
}
/// Finds a program PDM works with: the file or folder that was set, or else next to PDM, on the PATH, or among Scoop's.
pub fn program(set: &str, name: &str) -> Option<std::path::PathBuf> {
    let ok = |p: std::path::PathBuf| if p.is_file() { Some(p) } else { None }; if !set.trim().is_empty() { let p = std::path::PathBuf::from(set.trim()); return ok(p.clone()).or_else(|| ok(p.join(name))); }
    std::env::current_exe().ok().and_then(|e| ok(e.with_file_name(name))).or_else(|| std::env::split_paths(&std::env::var_os("PATH")?).filter(|d| d.is_absolute()).find_map(|d| ok(d.join(name)))).or_else(|| ok(std::path::PathBuf::from(std::env::var_os("USERPROFILE")?).join(r"scoop\shims").join(name)))
}
