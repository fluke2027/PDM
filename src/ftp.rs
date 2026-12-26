//! A small passive-mode FTP client.
use crate::{http::{unescape, Error, Info, Request, Stop, Url, CHUNK}, net::Body};
use std::{io::{self, Read, Write}, net::{SocketAddr, TcpStream, ToSocketAddrs}, sync::Arc, time::{Duration, Instant}};

pub struct Ftp { ctrl: TcpStream, line: Vec<u8>, data: Option<TcpStream>, buf: Vec<u8>, want: usize, stop: Arc<Stop> }
fn dial(a: SocketAddr) -> Result<TcpStream, Error> { let s = TcpStream::connect_timeout(&a, Duration::from_secs(20)).map_err(|_| Error::Net(12029))?; s.set_read_timeout(Some(Duration::from_millis(200)))?; s.set_write_timeout(Some(Duration::from_secs(20)))?; let _ = s.set_nodelay(true); Ok(s) }
/// Reads something, giving up when stopped or after 35 quiet seconds.
fn some(s: &mut TcpStream, b: &mut [u8], stop: &Stop) -> Result<usize, Error> { let t = Instant::now(); loop { if stop.stopped() { return Err(Error::Stopped); } match s.read(b) { Ok(n) => return Ok(n), Err(e) if matches!(e.kind(), io::ErrorKind::WouldBlock | io::ErrorKind::TimedOut | io::ErrorKind::Interrupted) => if t.elapsed().as_secs() > 35 { return Err(Error::Net(12002)); }, Err(_) => return Err(Error::Net(12030)) } } }

impl Ftp {
    fn reply(&mut self) -> Result<(u32, String), Error> {
        let mut text = String::new(); let mut code: Option<String> = None;
        loop {
            while let Some(k) = self.line.iter().position(|&c| c == b'\n') {
                let l: Vec<u8> = self.line.drain(..=k).collect(); let l = String::from_utf8_lossy(&l).trim_end().to_string(); text += &l; text.push('\n'); let head: String = l.chars().take(3).collect(); let digits = head.len() == 3 && head.bytes().all(|c| c.is_ascii_digit()); let more = l.as_bytes().get(3) == Some(&b'-');
                match &code { None if digits && more => code = Some(head), None if digits => return Ok((head.parse().unwrap(), text)), Some(c) if digits && !more && *c == head => return Ok((head.parse().unwrap(), text)), _ => {} }
            }
            if text.len() + self.line.len() > 65536 { return Err(Error::Fatal("The FTP server sent something PDM doesn't understand.".into())); } let mut b = [0; 1024]; let n = some(&mut self.ctrl, &mut b, &self.stop)?; if n == 0 { return Err(Error::Net(12030)); } self.line.extend(&b[..n]);
        }
    }
    fn cmd(&mut self, c: &str) -> Result<(u32, String), Error> { if c.chars().any(|c| c.is_control()) { return Err(Error::Fatal("That FTP address isn't valid.".into())); } self.ctrl.write_all(format!("{c}\r\n").as_bytes()).map_err(|_| Error::Net(12030))?; self.reply() }
    fn passive(&mut self) -> Result<TcpStream, Error> {
        // Only the port is taken from the server; the data always comes from the machine we already talk to.
        let mut a = self.ctrl.peer_addr()?; let (c, t) = self.cmd("EPSV")?; let port = if c == 229 { t.split("|||").nth(1).and_then(|x| x.split('|').next()).and_then(|x| x.parse().ok()) } else { let (c, t) = self.cmd("PASV")?; if c != 227 { None } else { let n: Vec<u16> = t.rsplit('(').next().unwrap_or("").split(')').next().unwrap_or("").split(',').filter_map(|x| x.trim().parse().ok()).collect(); if n.len() == 6 && n[4] < 256 && n[5] < 256 { Some(n[4] * 256 + n[5]) } else { None } } };
        a.set_port(port.ok_or_else(|| Error::Fatal("The FTP server doesn't support passive mode.".into()))?); dial(a)
    }
}
/// Logs in and starts the transfer at `from`.
pub fn open(r: &Request, from: i64, stop: &Arc<Stop>) -> Result<(Info, Ftp), Error> {
    let u = Url::parse(&r.url).filter(|u| u.ftp).ok_or_else(|| Error::Fatal("That isn't an FTP address.".into()))?; let addrs: Vec<SocketAddr> = (u.host.trim_matches(['[', ']']), u.port).to_socket_addrs().map_err(|_| Error::Net(12007))?.collect(); let mut last = Error::Net(12007); let mut ctrl = None;
    for a in addrs { if stop.stopped() { return Err(Error::Stopped); } match dial(a) { Ok(s) => { ctrl = Some(s); break; } Err(e) => last = e } } let Some(ctrl) = ctrl else { return Err(last) }; let mut f = Ftp { ctrl, line: vec![], data: None, buf: vec![], want: 16384, stop: stop.clone() };
    let busy = |c: u32| if matches!(c, 421 | 425 | 426 | 450) { Error::Status(503) } else { Error::Fatal(format!("The FTP server answered {c}.")) }; let (c, _) = f.reply()?; if c != 220 { return Err(busy(c)); }
    let (user, pass) = if r.user.is_empty() { ("anonymous", "pdm@example.com") } else { (r.user.as_str(), r.password.as_str()) }; let (mut c, _) = f.cmd(&format!("USER {user}"))?; if c == 331 { c = f.cmd(&format!("PASS {pass}"))?.0; } if c == 530 { return Err(if r.user.is_empty() { Error::Status(401) } else { Error::Fatal("The FTP server refused the login.".into()) }); } if c / 100 != 2 { return Err(busy(c)); }
    f.cmd("TYPE I")?; let path = unescape(u.path.split('?').next().unwrap_or("/")); let mut path = path.trim_start_matches('/').to_string(); if path.is_empty() || path.ends_with('/') { return Err(Error::Fatal("That is an FTP folder. Enter the address of a file.".into())); }
    let num = |t: &str| t.get(4..).and_then(|x| x.trim().parse::<i64>().ok()); let (mut c, mut t) = f.cmd(&format!("SIZE {path}"))?; if c == 550 { let p = format!("/{path}"); let x = f.cmd(&format!("SIZE {p}"))?; if x.0 == 213 { path = p; (c, t) = x; } } let size = if c == 213 { num(&t).unwrap_or(-1) } else { -1 };
    let (c, t) = f.cmd(&format!("MDTM {path}"))?; let modified = if c == 213 { t.get(4..).unwrap_or("").trim().to_string() } else { String::new() }; let rest = f.cmd(&format!("REST {}", from.max(1)))?.0 == 350; if from > 0 && !rest { return Err(Error::Fatal("This FTP server can't resume downloads. Use \"Download again\" to start over.".into())); }
    let data = f.passive()?; if from == 0 && rest { f.cmd("REST 0")?; } let (c, _) = f.cmd(&format!("RETR {path}"))?; if c == 550 { return Err(Error::Status(404)); } if c / 100 != 1 { return Err(busy(c)); } f.data = Some(data);
    Ok((Info { url: r.url.clone(), name: crate::http::name_from("", &r.url, &r.url, ""), etag: String::new(), modified, size, resumable: rest && size > 0 }, f))
}
impl Body for Ftp {
    fn read(&mut self) -> Result<&[u8], Error> {
        self.buf.resize(self.want, 0); let Some(d) = self.data.as_mut() else { return Ok(&[]) }; let n = some(d, &mut self.buf, &self.stop)?;
        if n == 0 { self.data = None; let (c, _) = self.reply()?; if c / 100 != 2 { return Err(Error::Early); } } else if n == self.want { self.want = (self.want * 2).min(CHUNK); } Ok(&self.buf[..n])
    }
    fn cap(&mut self, n: usize) { self.want = self.want.min(n.clamp(4096, CHUNK)); }
}
