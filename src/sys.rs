//! Small helpers around Windows calls that several modules share.
use std::{ffi::c_void, fs, io, path::Path, ptr::{null, null_mut}, sync::Mutex};
use windows_sys::Win32::{Foundation::*, Security::Cryptography::*, Storage::FileSystem::*, System::{SystemInformation::*, Time::*, IO::DeviceIoControl}};

pub fn w(s: &str) -> Vec<u16> { s.encode_utf16().filter(|&c| c != 0).chain([0]).collect() }
pub fn from_w(p: &[u16]) -> String { String::from_utf16_lossy(&p[..p.iter().position(|&c| c == 0).unwrap_or(p.len())]) }
/// Wide path; long ones get the prefix that lifts the 260-character limit.
pub fn wpath(p: &Path) -> Vec<u16> {
    let s = p.to_string_lossy(); if s.len() < 240 || s.starts_with(r"\\") { w(&s) } else { w(&format!(r"\\?\{}", s.replace('/', "\\"))) }
}

pub fn windows_folder() -> std::path::PathBuf { let mut b = [0u16; 512]; unsafe { GetSystemWindowsDirectoryW(b.as_mut_ptr(), 512); } from_w(&b).into() }
/// Makes Windows load its own files from its own folder only, so one planted next to a download or next to PDM isn't used.
pub fn trust_only_windows() { use windows_sys::Win32::System::LibraryLoader::*; unsafe { SetDefaultDllDirectories(LOAD_LIBRARY_SEARCH_SYSTEM32 | LOAD_LIBRARY_SEARCH_USER_DIRS); SetDllDirectoryW(w("").as_ptr()); } }

/// The text in the system's legacy code page, or None if something doesn't fit.
pub fn ansi_bytes(s: &str) -> Option<Vec<u8>> {
    use windows_sys::Win32::Globalization::{WideCharToMultiByte, CP_ACP}; let v = w(s); let n = v.len() as i32 - 1; let mut bad = 0;
    unsafe { let k = WideCharToMultiByte(CP_ACP, 0, v.as_ptr(), n, null_mut(), 0, null(), &mut bad); if k <= 0 || bad != 0 { return None; } let mut o = vec![0u8; k as usize]; WideCharToMultiByte(CP_ACP, 0, v.as_ptr(), n, o.as_mut_ptr(), k, null(), null_mut()); Some(o) }
}

pub fn crypt(data: &[u8], protect: bool) -> Option<Vec<u8>> {
    unsafe {
        let i = CRYPT_INTEGER_BLOB { cbData: data.len() as u32, pbData: data.as_ptr() as *mut u8 }; let mut o = CRYPT_INTEGER_BLOB { cbData: 0, pbData: null_mut() };
        let ok = if protect { CryptProtectData(&i, null(), null(), null(), null(), 1, &mut o) } else { CryptUnprotectData(&i, null_mut(), null(), null(), null(), 1, &mut o) };
        if ok == 0 { return None; } let v = std::slice::from_raw_parts(o.pbData, o.cbData as usize).to_vec(); LocalFree(o.pbData as *mut c_void); Some(v)
    }
}
const B64: &[u8; 64] = b"ABCDEFGHIJKLMNOPQRSTUVWXYZabcdefghijklmnopqrstuvwxyz0123456789+/";
pub fn b64(d: &[u8]) -> String {
    let mut s = String::with_capacity(d.len().div_ceil(3) * 4);
    for c in d.chunks(3) { let n = (c[0] as u32) << 16 | (*c.get(1).unwrap_or(&0) as u32) << 8 | *c.get(2).unwrap_or(&0) as u32; for k in 0..4 { s.push(if k <= c.len() { B64[(n >> (18 - 6 * k)) as usize & 63] as char } else { '=' }); } } s
}
pub fn unb64(s: &str) -> Option<Vec<u8>> {
    let (mut o, mut n, mut k) = (Vec::with_capacity(s.len() * 3 / 4), 0u32, 0);
    for c in s.bytes().filter(|c| !c.is_ascii_whitespace() && *c != b'=') { n = n << 6 | B64.iter().position(|&b| b == c)? as u32; k += 6; if k >= 8 { k -= 8; o.push((n >> k) as u8); n &= (1 << k) - 1; } } Some(o)
}
/// Encrypts for this Windows account.
pub fn protect(s: &str) -> String { if s.is_empty() { String::new() } else { crypt(s.as_bytes(), true).map_or(String::new(), |v| b64(&v)) } }
pub fn unprotect(s: &str) -> String { if s.is_empty() { return String::new(); } unb64(s).and_then(|v| crypt(&v, false)).and_then(|v| String::from_utf8(v).ok()).unwrap_or_default() }

/// Encrypted values this Windows account can't read, because they were saved on another PC. They are written back as they were, for when PDM is home again.
static SEALED: Mutex<Vec<(String, String)>> = Mutex::new(vec![]);
pub fn unseal(key: &str, s: &str) -> String { let t = unprotect(s); if t.is_empty() && !s.is_empty() { let mut v = SEALED.lock().unwrap(); v.retain(|x| x.0 != key); v.push((key.into(), s.into())); } t }
pub fn seal(key: &str, t: &str) -> String { if t.is_empty() { SEALED.lock().unwrap().iter().find(|x| x.0 == key).map_or(String::new(), |x| x.1.clone()) } else { protect(t) } }

pub fn sha256(d: &[u8]) -> [u8; 32] { let mut o = [0u8; 32]; unsafe { BCryptHash(BCRYPT_SHA256_ALG_HANDLE, null(), 0, d.as_ptr(), d.len() as u32, o.as_mut_ptr(), 32); } o }
pub fn random_id() -> String { let mut b = [0u8; 16]; unsafe { BCryptGenRandom(null_mut(), b.as_mut_ptr(), 16, BCRYPT_USE_SYSTEM_PREFERRED_RNG); } b.iter().map(|x| format!("{x:02x}")).collect() }

/// Seconds since 1970, UTC.
pub fn now() -> i64 { std::time::SystemTime::now().duration_since(std::time::UNIX_EPOCH).map_or(0, |d| d.as_secs() as i64) }
pub fn local(t: i64) -> SYSTEMTIME {
    unsafe { let f = (t + 11_644_473_600) * 10_000_000; let ft = FILETIME { dwLowDateTime: f as u32, dwHighDateTime: (f >> 32) as u32 }; let (mut u, mut l) = (std::mem::zeroed(), std::mem::zeroed()); FileTimeToSystemTime(&ft, &mut u); SystemTimeToTzSpecificLocalTime(null(), &u, &mut l); l }
}
pub fn local_now() -> SYSTEMTIME { unsafe { let mut s = std::mem::zeroed(); GetLocalTime(&mut s); s } }
fn days(y: i64, m: i64, d: i64) -> i64 { let y = if m <= 2 { y - 1 } else { y }; let e = y.div_euclid(400); let yoe = y - e * 400; let doy = (153 * (if m > 2 { m - 3 } else { m + 9 }) + 2) / 5 + d - 1; e * 146097 + yoe * 365 + yoe / 4 - yoe / 100 + doy - 719468 }
fn secs(s: &SYSTEMTIME) -> i64 { days(s.wYear as i64, s.wMonth as i64, s.wDay as i64) * 86400 + s.wHour as i64 * 3600 + s.wMinute as i64 * 60 + s.wSecond as i64 }
pub fn iso(t: i64) -> String {
    if t <= 0 { return "0001-01-01T00:00:00.0000000".into(); } let l = local(t); let off = (secs(&l) - t) / 60; let a = off.abs();
    format!("{:04}-{:02}-{:02}T{:02}:{:02}:{:02}.0000000{}{:02}:{:02}", l.wYear, l.wMonth, l.wDay, l.wHour, l.wMinute, l.wSecond, if off < 0 { '-' } else { '+' }, a / 60, a % 60)
}
pub fn from_iso(s: &str) -> i64 {
    let g = |a: usize, b: usize| s.get(a..b).and_then(|x| x.parse::<i64>().ok()); let (Some(y), Some(mo), Some(d), Some(h), Some(mi), Some(se)) = (g(0, 4), g(5, 7), g(8, 10), g(11, 13), g(14, 16), g(17, 19)) else { return 0 };
    if y < 1971 { return 0; } let mut t = days(y, mo, d) * 86400 + h * 3600 + mi * 60 + se;
    if let Some(z) = s.get(19..).and_then(|r| r.rfind(['+', '-']).map(|k| &r[k..])) { let v = z.get(1..3).and_then(|x| x.parse::<i64>().ok()).unwrap_or(0) * 60 + z.get(4..6).and_then(|x| x.parse::<i64>().ok()).unwrap_or(0); t -= if z.starts_with('-') { -v } else { v } * 60; } t
}

/// Sparse, so writing the last part first doesn't make Windows zero-fill everything before it.
pub fn make_sparse(f: &fs::File) { use std::os::windows::io::AsRawHandle; unsafe { let mut n = 0; DeviceIoControl(f.as_raw_handle() as HANDLE, 0x900C4, null(), 0, null_mut(), 0, &mut n, null_mut()); } }
pub fn free_space(dir: &Path) -> Option<u64> { unsafe { let mut n = 0; if GetDiskFreeSpaceExW(wpath(dir).as_ptr(), &mut n, null_mut(), null_mut()) != 0 { Some(n) } else { None } } }
/// Renames without ever replacing an existing file.
pub fn move_new(a: &Path, b: &Path) -> io::Result<()> { unsafe { if MoveFileExW(wpath(a).as_ptr(), wpath(b).as_ptr(), 0) != 0 { Ok(()) } else { Err(io::Error::last_os_error()) } } }
/// Marks the file as coming from the internet so SmartScreen and Office treat it with care, as browsers do.
pub fn mark_of_the_web(p: &Path) { let mut s = p.as_os_str().to_os_string(); s.push(":Zone.Identifier"); let _ = fs::write(s, "[ZoneTransfer]\r\nZoneId=3\r\n"); }
/// Replaces a file in one step, keeping the previous version as .bak.
pub fn write_safely(p: &Path, data: &[u8]) -> io::Result<()> {
    use std::io::Write; let tmp = p.with_extension("xml.tmp"); { let mut f = fs::File::create(&tmp)?; f.write_all(data)?; f.sync_all()?; }
    unsafe { if p.exists() && ReplaceFileW(wpath(p).as_ptr(), wpath(&tmp).as_ptr(), wpath(&p.with_extension("xml.bak")).as_ptr(), 0, null(), null()) != 0 { return Ok(()); } } fs::rename(&tmp, p)
}
/// Unpacks what ffmpeg/pack.ps1 packed, with the compression that is part of Windows. Its library is loaded from the Windows folder by name, not at start, so nobody can plant another next to PDM.
pub fn unpack(d: &[u8]) -> Option<Vec<u8>> {
    use windows_sys::Win32::System::LibraryLoader::*; type New = unsafe extern "system" fn(u32, *const c_void, *mut *mut c_void) -> i32; type Run = unsafe extern "system" fn(*mut c_void, *const u8, usize, *mut u8, usize, *mut usize) -> i32; type End = unsafe extern "system" fn(*mut c_void) -> i32;
    unsafe {
        let m = LoadLibraryExW(w("cabinet.dll").as_ptr(), null_mut(), LOAD_LIBRARY_SEARCH_SYSTEM32); if m.is_null() { return None; } let f = |n: &[u8]| GetProcAddress(m, n.as_ptr()); let (new, run, end): (New, Run, End) = (std::mem::transmute(f(b"CreateDecompressor\0")?), std::mem::transmute(f(b"Decompress\0")?), std::mem::transmute(f(b"CloseDecompressor\0")?));
        let mut h = null_mut(); if new(5, null(), &mut h) == 0 { return None; } let mut n = 0; run(h, d.as_ptr(), d.len(), null_mut(), 0, &mut n); let mut o = vec![]; let ok = (1..=64 << 20).contains(&n) && { o.resize(n, 0); run(h, d.as_ptr(), d.len(), o.as_mut_ptr(), n, &mut n) != 0 }; end(h); o.truncate(n); ok.then_some(o)
    }
}
