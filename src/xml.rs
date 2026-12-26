//! Just enough XML for our own settings and messages.
#[derive(Debug, Default, Clone)]
pub struct Node { pub name: String, pub attrs: Vec<(String, String)>, pub kids: Vec<Node>, pub text: String }

impl Node {
    pub fn new(name: &str) -> Node { Node { name: name.into(), ..Default::default() } }
    pub fn set(&mut self, k: &str, v: impl ToString) -> &mut Node { self.attrs.push((k.into(), v.to_string())); self }
    pub fn attr(&self, k: &str) -> &str { self.attrs.iter().find(|a| a.0 == k).map_or("", |a| &a.1) }
    pub fn child(&self, k: &str) -> Option<&Node> { self.kids.iter().find(|n| n.name == k) }

    pub fn write(&self, out: &mut String) {
        out.push('<'); out.push_str(&self.name);
        for (k, v) in &self.attrs { out.push(' '); out.push_str(k); out.push_str("=\""); escape(v, out); out.push('"'); }
        if self.kids.is_empty() && self.text.is_empty() { out.push_str("/>"); return; }
        out.push('>'); escape(&self.text, out);
        for k in &self.kids { k.write(out); }
        out.push_str("</"); out.push_str(&self.name); out.push('>');
    }

    pub fn parse(s: &str) -> Option<Node> {
        let mut p = Parser { s: s.trim_start_matches('\u{feff}').as_bytes(), i: 0, left: 1_000_000 };
        p.misc(); let n = p.element(0)?; p.misc(); if p.i == p.s.len() { Some(n) } else { None }
    }
}

fn escape(v: &str, out: &mut String) {
    for c in v.chars() {
        match c {
            '&' => out.push_str("&amp;"), '<' => out.push_str("&lt;"), '>' => out.push_str("&gt;"), '"' => out.push_str("&quot;"),
            '\t' => out.push_str("&#9;"), '\n' => out.push_str("&#10;"), '\r' => out.push_str("&#13;"),
            c if c < ' ' || c == '\u{fffe}' || c == '\u{ffff}' => {}
            c => out.push(c),
        }
    }
}

struct Parser<'a> { s: &'a [u8], i: usize, /** Elements still allowed, as each takes much more memory than its text. */ left: u32 }
impl Parser<'_> {
    fn ws(&mut self) { while self.i < self.s.len() && self.s[self.i].is_ascii_whitespace() { self.i += 1; } }
    fn at(&self, t: &str) -> bool { self.s[self.i..].starts_with(t.as_bytes()) }
    fn past(&mut self, t: &str) -> Option<()> { while self.i < self.s.len() { if self.at(t) { self.i += t.len(); return Some(()); } self.i += 1; } None }
    fn misc(&mut self) { loop { self.ws(); if self.at("<?") { if self.past("?>").is_none() { return; } } else if self.at("<!--") { if self.past("-->").is_none() { return; } } else { return; } } }
    fn name(&mut self) -> Option<String> {
        let a = self.i; while self.i < self.s.len() && !matches!(self.s[self.i], b' ' | b'\t' | b'\r' | b'\n' | b'=' | b'>' | b'/' | b'<') { self.i += 1; }
        if a == self.i { None } else { String::from_utf8(self.s[a..self.i].to_vec()).ok() }
    }
    fn text(&mut self, end: u8) -> Option<String> {
        let a = self.i; while self.i < self.s.len() && self.s[self.i] != end { self.i += 1; } if self.i >= self.s.len() { return None; }
        let raw = std::str::from_utf8(&self.s[a..self.i]).ok()?; if !raw.contains('&') { return Some(raw.into()); }
        let mut out = String::with_capacity(raw.len()); let mut rest = raw;
        while let Some(k) = rest.find('&') {
            out.push_str(&rest[..k]); let e = rest[k..].find(';')? + k; let n = &rest[k + 1..e];
            out.push(match n { "amp" => '&', "lt" => '<', "gt" => '>', "quot" => '"', "apos" => '\'', _ => {
                let d = n.strip_prefix('#')?; char::from_u32(if let Some(h) = d.strip_prefix(['x', 'X']) { u32::from_str_radix(h, 16).ok()? } else { d.parse().ok()? })? } });
            rest = &rest[e + 1..];
        }
        out.push_str(rest); Some(out)
    }
    fn element(&mut self, depth: usize) -> Option<Node> {
        if depth > 20 || !self.at("<") { return None; } self.left = self.left.checked_sub(1)?; self.i += 1; let mut n = Node::new(&self.name()?);
        loop {
            self.ws(); if self.at("/>") { self.i += 2; return Some(n); } if self.at(">") { self.i += 1; break; }
            let k = self.name()?; self.ws(); if !self.at("=") { return None; } self.i += 1; self.ws();
            let q = *self.s.get(self.i)?; if q != b'"' && q != b'\'' { return None; } self.i += 1; let v = self.text(q)?; self.i += 1; n.attrs.push((k, v));
        }
        loop {
            let t = self.text(b'<')?; n.text.push_str(&t);
            if self.at("</") { self.i += 2; if self.name()? != n.name { return None; } self.ws(); if !self.at(">") { return None; } self.i += 1; break; }
            if self.at("<!--") { self.past("-->")?; continue; } n.kids.push(self.element(depth + 1)?);
        }
        if !n.kids.is_empty() { n.text = String::new(); } Some(n)
    }
}
