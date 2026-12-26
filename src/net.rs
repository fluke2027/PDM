//! One way to open a download, whether it comes over HTTP or FTP.
use crate::{ftp, http::{self, Error, Info, Request, Stop, Url}};
use std::sync::Arc;

pub trait Body: Send { /** The next piece; empty at the end. */ fn read(&mut self) -> Result<&[u8], Error>; /** Keeps reads small, for when a speed limit is on. */ fn cap(&mut self, n: usize); }
fn is_ftp(r: &Request) -> bool { Url::parse(&r.url).is_some_and(|u| u.ftp) }
fn changed<T>(s: &str) -> Result<T, Error> { Err(Error::Fatal(s.into())) }

/// First request: finds out the size, name and whether it can be resumed.
pub fn first(r: &Request, stop: &Arc<Stop>) -> Result<(Info, Box<dyn Body>), Error> {
    if is_ftp(r) { let (i, b) = ftp::open(r, 0, stop)?; return Ok((i, Box::new(b))); } let x = http::open_first(r, stop)?; Ok((http::describe(&x, &r.url)?, Box::new(x)))
}
/// Opens one part (or the whole file when `r.range` is None), making sure it still belongs to the same file.
pub fn part(r: &Request, size: i64, stop: &Arc<Stop>) -> Result<Box<dyn Body>, Error> {
    if is_ftp(r) { let (i, b) = ftp::open(r, r.range.map_or(0, |x| x.0), stop)?; if size > 0 && i.size >= 0 && i.size != size || r.range.is_some() && !r.if_range.is_empty() && !i.modified.is_empty() && i.modified != r.if_range { return changed("The file changed on the server, so it can't be resumed. Use \"Download again\" to start over."); } return Ok(Box::new(b)); }
    let x = http::get(r, stop)?;
    if let Some((from, _)) = r.range {
        if x.status == 200 { return changed("The file changed on the server, so it can't be resumed. Use \"Download again\" to start over."); }
        match http::content_range(x.header("Content-Range")) { Some((a, _, t)) if a == from => if t >= 0 && size >= 0 && t != size { return changed("The file changed size on the server. Use \"Download again\" to start over."); }, _ => return changed("The server sent the wrong part of the file.") }
    } else if size > 0 && x.length() >= 0 && x.length() != size { return changed("The file changed on the server. Use \"Download again\" to start over."); }
    Ok(Box::new(x))
}
/// Fetches something small, such as a web page or playlist. Returns the final address, content type and data.
pub fn all(r: &Request, max: usize, stop: &Arc<Stop>) -> Result<(String, String, Vec<u8>), Error> { let mut x = http::get(r, stop)?; let (u, t) = (x.url.text(), x.header("Content-Type").to_string()); let mut v = vec![]; loop { let b = x.read()?; if b.is_empty() { return Ok((u, t, v)); } v.extend(b); if v.len() > max { return changed("The page is too large."); } } }
