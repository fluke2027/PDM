//! Finds links in web pages, walks through a site, expands numbered addresses, and reads and writes link lists.
use crate::{config::{has_type, Settings}, engine::{request, Data, Item, Status}, http::{is_url, is_web, name_from, Error, Stop, Url}, net, xml::Node};
use std::{collections::{HashSet, VecDeque}, sync::Arc, time::Duration};

#[derive(Clone, Debug, PartialEq, Default)] pub struct Link { pub url: String, pub name: String, pub text: String, pub from: String }
impl Link { pub fn new(url: &str, text: &str, from: &str) -> Link { Link { name: name_from("", url, url, ""), url: url.into(), text: text.split_whitespace().collect::<Vec<_>>().join(" ").chars().take(200).collect(), from: from.into() } } }

fn entities(s: &str) -> String { let mut o = String::new(); let mut r = s; while let Some(k) = r.find('&') { o.push_str(&r[..k]); r = &r[k..]; let e = r.char_indices().take(10).find(|c| c.1 == ';').map(|c| c.0); let c = e.and_then(|e| match &r[1..e] { "amp" => Some('&'), "lt" => Some('<'), "gt" => Some('>'), "quot" => Some('"'), "apos" => Some('\''), "nbsp" => Some(' '), n => n.strip_prefix('#').and_then(|d| if let Some(h) = d.strip_prefix(['x', 'X']) { u32::from_str_radix(h, 16).ok() } else { d.parse().ok() }).and_then(char::from_u32) }); if let (Some(c), Some(e)) = (c, e) { o.push(c); r = &r[e + 1..]; } else { o.push('&'); r = &r[1..]; } } o.push_str(r); o }

/// Every address a page refers to, in order, without repeats. Tolerates untidy HTML.
pub fn links(html: &str, page: &str) -> Vec<Link> {
    let Some(mut base) = Url::parse(page) else { return vec![] }; let (mut v, mut seen, b, mut i): (Vec<Link>, HashSet<String>, _, _) = (vec![], HashSet::new(), html.as_bytes(), 0); let low = html.to_ascii_lowercase(); let ws = |c: u8| c.is_ascii_whitespace();
    while let Some(k) = html[i..].find('<') {
        i += k + 1; if html[i..].starts_with("!--") { match html[i..].find("-->") { Some(e) => { i += e + 3; continue; } None => break } }
        let t = i; while i < b.len() && b[i].is_ascii_alphanumeric() { i += 1; } let tag = html[t..i].to_ascii_lowercase(); if tag.is_empty() { continue; } let mut at: Vec<(String, String)> = vec![];
        loop {
            while i < b.len() && (ws(b[i]) || b[i] == b'/') { i += 1; } if i >= b.len() || b[i] == b'>' { i = (i + 1).min(b.len()); break; }
            let a = i; while i < b.len() && !ws(b[i]) && !matches!(b[i], b'=' | b'>' | b'/') { i += 1; } if a == i { i += 1; while !html.is_char_boundary(i) { i += 1; } continue; } let n = html[a..i].to_ascii_lowercase(); while i < b.len() && ws(b[i]) { i += 1; } if b.get(i) != Some(&b'=') { continue; } i += 1; while i < b.len() && ws(b[i]) { i += 1; }
            let val = match b.get(i) { Some(&q @ (b'"' | b'\'')) => { i += 1; let a = i; while i < b.len() && b[i] != q { i += 1; } let v = &html[a..i]; i = (i + 1).min(b.len()); v } _ => { let a = i; while i < b.len() && !ws(b[i]) && b[i] != b'>' { i += 1; } &html[a..i] } }; at.push((n, entities(val)));
        }
        if tag == "script" || tag == "style" { let end = format!("</{tag}"); match low[i..].find(&end) { Some(e) => i += e, None => break } }
        let g = |k: &str| at.iter().find(|a| a.0 == k).map_or("", |a| a.1.trim()); if tag == "base" { if let Some(u) = base.join(g("href")) { base = u; } continue; }
        let text = if tag == "a" { let mut z = (i + 3000).min(b.len()); while !html.is_char_boundary(z) { z -= 1; } let e = i + low[i..z].find("</a").unwrap_or(0); let mut o = String::new(); let mut inside = false; for c in html[i..e].chars() { match c { '<' => inside = true, '>' => { inside = false; o.push(' '); } c if !inside => o.push(c), _ => {} } } entities(&o) } else { g("alt").to_string() };
        let set: Vec<String> = match tag.as_str() { "a" | "area" => vec![g("href").into()], "iframe" | "frame" | "embed" | "audio" | "track" => vec![g("src").into()], "video" => vec![g("src").into(), g("poster").into()], "img" | "source" => [g("src"), g("data-src")].into_iter().map(String::from).chain(g("srcset").split(',').filter_map(|x| x.split_whitespace().next()).map(String::from)).collect(), "link" => vec![g("href").into()], _ => vec![] };
        for u in set { if u.is_empty() || u.starts_with(['#']) { continue; } if let Some(u) = base.join(&u) { let u = u.text(); if seen.insert(u.clone()) { v.push(Link::new(&u, &text, page)); } } } if v.len() > 50_000 { break; }
    } v
}

#[derive(Clone)] pub struct Plan { pub start: String, pub types: String, pub depth: u32, pub same_site: bool, pub pages: usize, pub user: String, pub password: String }
/// Walks a site from its start page, reporting matching files as they turn up. `found` gets new links and the number of pages read.
pub fn crawl(p: &Plan, c: &Settings, stop: &Arc<Stop>, mut found: impl FnMut(Vec<Link>, usize)) -> Result<usize, Error> {
    let host = Url::parse(&p.start).ok_or_else(|| Error::Fatal("That isn't a web address.".into()))?; let port = |u: &Url| if matches!(u.port, 80 | 443) { 0 } else { u.port }; let (host, door) = (host.host.clone(), port(&host)); let site = host.trim_start_matches("www.").to_string(); let d = Data { url: p.start.clone(), user: p.user.clone(), password: p.password.clone(), ..Default::default() }; let (mut todo, mut seen, mut hits, mut n) = (VecDeque::from([(p.start.clone(), 0)]), HashSet::from([p.start.clone()]), HashSet::new(), 0);
    let all = p.types.trim().is_empty() || p.types.trim() == "*"; let page = |u: &str| { let f = name_from("", u, u, ""); !f.contains('.') || has_type("html htm php asp aspx jsp xhtml shtml", &f) }; let near = |u: &str| Url::parse(u).is_some_and(|u| port(&u) == door && (u.host == host || u.host.trim_start_matches("www.") == site || u.host.ends_with(&format!(".{site}"))));
    while let Some((u, depth)) = todo.pop_front() {
        if n >= p.pages { break; } if n > 0 && !stop.sleep(Duration::from_millis(150)) { return Err(Error::Stopped); }   // easy on the server
        let (last, ctype, body) = match net::all(&request(&d, c, &u), 8 << 20, stop) { Ok(x) => x, Err(Error::Stopped) => return Err(Error::Stopped), Err(e) => { if n == 0 { return Err(e); } continue; } }; n += 1; if !ctype.is_empty() && !ctype.to_ascii_lowercase().contains("html") { if n == 1 { return Err(Error::Fatal("That address is a file, not a web page.".into())); } continue; }
        let mut new = vec![]; for l in links(&String::from_utf8_lossy(&body), &last) { if !is_web(&l.url) { continue; } let is_page = page(&l.url); let file = if all { !is_page } else { has_type(&p.types, &l.name) }; if file { if hits.insert(l.url.clone()) { new.push(l); } } else if is_page && depth < p.depth && (!p.same_site || near(&l.url)) && seen.insert(l.url.clone()) { todo.push_back((l.url, depth + 1)); } } found(new, n);
    } Ok(n)
}

/// Turns "http://x/img*.jpg" into numbered (or lettered) addresses. `from` and `to` are numbers, padded to `digits`, or single letters.
pub fn batch(pattern: &str, from: &str, to: &str, digits: usize) -> Result<Vec<String>, String> {
    let pattern = pattern.trim(); if pattern.matches('*').count() != 1 { return Err("Put one * in the address where the number goes, like https://example.com/photo*.jpg".into()); } if !is_url(&pattern.replace('*', "1")) { return Err("That isn't an address PDM can download from.".into()); }
    let one = |s: &str| { let mut c = s.trim().chars(); match (c.next(), c.next()) { (Some(a), None) if a.is_ascii_alphabetic() => Some(a), _ => None } };
    let v: Vec<String> = if let (Some(a), Some(b)) = (one(from), one(to)) { if a.is_ascii_lowercase() != b.is_ascii_lowercase() || a > b { return Err("Use letters in order, like a to f.".into()); } (a..=b).map(String::from).collect() } else { let (Ok(a), Ok(b)) = (from.trim().parse::<u64>(), to.trim().parse::<u64>()) else { return Err("Enter the first and last number, such as 1 and 24.".into()) }; if a > b { return Err("The first number has to be smaller than the last.".into()); } if b - a >= 10_000 { return Err("That's more than 10,000 files. Split it into smaller batches.".into()); } let w = digits.min(20); (a..=b).map(|n| format!("{n:0w$}")).collect() };
    Ok(v.iter().map(|x| pattern.replace('*', x)).collect())
}

/// Reads PDM's own list, an .ef2 list, or plain text with one address per line.
pub fn import(text: &str) -> Vec<Data> {
    let t = text.trim_start_matches('\u{feff}'); if t.trim_start().starts_with("<?xml") || t.trim_start().starts_with("<pdm") { let Some(x) = Node::parse(t).filter(|x| x.name == "pdm") else { return vec![] }; return x.kids.iter().filter(|k| k.name == "d" && (is_url(k.attr("url")) || crate::bt::is_magnet(k.attr("url")))).map(|k| Data { url: k.attr("url").into(), file: if k.attr("file").is_empty() { String::new() } else { crate::http::safe_name(k.attr("file")) }, category: k.attr("cat").into(), description: k.attr("desc").into(), referer: k.attr("ref").into(), kind: match k.attr("kind") { "hls" => "hls", "dash" => "dash", crate::tube::KIND => crate::tube::KIND, _ if crate::bt::is_magnet(k.attr("url")) => "torrent", _ => "" }.into(), video: k.attr("video").into(), audio: k.attr("audio").into(), ..Default::default() }).collect(); }
    let magnet = |u: &str| crate::bt::is_magnet(u) && crate::bt::Magnet::parse(u).is_ok(); let (mut v, mut cur): (Vec<Data>, Option<Data>) = (vec![], None); let mut seen = HashSet::new();
    for l in t.lines().map(|l| l.trim()) { match (l, &mut cur) { ("<", _) => cur = Some(Data::default()), (">", c) => if let Some(d) = c.take() { if is_url(&d.url) && seen.insert(d.url.clone()) { v.push(d); } }, (l, Some(d)) => if d.url.is_empty() { d.url = l.into(); } else if let Some((k, x)) = l.split_once(':') { let x = x.trim(); match k.to_ascii_lowercase().as_str() { "referer" if is_web(x) => d.referer = x.into(), "user-agent" => d.agent = x.into(), "cookie" => if let Some(u) = Url::parse(&d.url) { d.cookies = x.split(';').filter_map(|c| c.trim().split_once('=')).map(|(n, val)| format!("{}\t/\t{}\t1\t{n}\t{val}\n", u.host, u.https as u8)).collect(); }, _ => {} } }, (l, None) => for u in l.split_whitespace() { if is_url(u) && seen.insert(u.to_string()) { v.push(Data { url: u.into(), ..Default::default() }); } else if magnet(u) && seen.insert(u.to_string()) { v.push(Data { url: u.into(), kind: "torrent".into(), ..Default::default() }); } } } if v.len() >= 20_000 { break; } } v
}
/// Writes the list for import later. Logins and cookies are left out.
pub fn export(items: &[Arc<Item>], plain: bool) -> String {
    if plain { return items.iter().map(|i| i.get().url.clone() + "\r\n").collect(); } let mut x = Node::new("pdm"); for i in items { let d = i.get(); let mut n = Node::new("d"); n.set("url", &d.url).set("file", &d.file).set("cat", &d.category).set("desc", &d.description).set("ref", &d.referer).set("done", d.status == Status::Complete).set("kind", &d.kind).set("video", &d.video).set("audio", &d.audio); x.kids.push(n); } let mut s = String::from("<?xml version=\"1.0\" encoding=\"utf-8\"?>\r\n"); x.write(&mut s); s
}
