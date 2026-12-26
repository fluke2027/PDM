//! Checks finished files with Windows Defender or another scanner, and a few other Windows services: sounds, startup, sleep.
use crate::{config::{After, Settings}, sys::*};
use std::{ffi::c_void, os::windows::process::CommandExt, path::{Path, PathBuf}, process::{Command, Stdio}, ptr::{null, null_mut}};
use windows_sys::Win32::{Foundation::*, Media::Audio::*, Security::*, System::{Power::SetSuspendState, Registry::*, Shutdown::*, Threading::*}};

#[derive(Debug, PartialEq, Clone)] pub enum Verdict { Clean, Removed, Threat, Failed(String) }
impl Verdict { pub fn note(&self) -> String { match self { Verdict::Clean => "Scanned: no threats found".into(), Verdict::Removed => "Threat found and removed".into(), Verdict::Threat => "Warning: threat found".into(), Verdict::Failed(e) => format!("Not scanned: {e}") } } }
fn defender() -> Option<PathBuf> { let dir = |v: &str, p: &str| std::env::var_os(v).map(|d| Path::new(&d).join(p)); let mut v: Vec<PathBuf> = std::fs::read_dir(dir("ProgramData", r"Microsoft\Windows Defender\Platform")?).into_iter().flatten().flatten().map(|e| e.path().join("MpCmdRun.exe")).filter(|p| p.is_file()).collect(); v.sort(); v.pop().or_else(|| dir("ProgramFiles", r"Windows Defender\MpCmdRun.exe").filter(|p| p.is_file())) }
/// Puts the file where %1 stands, always inside quotes so its name can't become extra arguments.
fn place(args: &str, file: &str) -> String { let mut o = String::new(); let mut v = args.split("%1"); o.push_str(v.next().unwrap_or("")); let mut any = false; for r in v { any = true; if o.matches('"').count() % 2 == 1 { o += file; } else { o += &format!("\"{file}\""); } o.push_str(r); } if !any { o += &format!(" \"{file}\""); } o }
/// Scans one file and waits for the answer. Call from a background thread.
pub fn scan(c: &Settings, file: &Path) -> Verdict {
    let own = !c.scanner.trim().is_empty(); let Some(exe) = (if own { Some(PathBuf::from(c.scanner.trim())).filter(|p| p.is_file()) } else { defender() }) else { return Verdict::Failed(if own { "the scanner in Options wasn't found" } else { "Windows Defender isn't available" }.into()) };
    // Windows runs batch files through cmd.exe, where a file name could contain commands.
    if !exe.extension().is_some_and(|e| e.eq_ignore_ascii_case("exe") || e.eq_ignore_ascii_case("com")) { return Verdict::Failed("the scanner in Options has to be a program (.exe)".into()); }
    let mut k = Command::new(exe); if own { let a = if c.scanner_args.trim().is_empty() { "\"%1\"".to_string() } else { c.scanner_args.clone() }; let p = file.display().to_string(); k.raw_arg(place(&a, &p)); } else { k.args(["-Scan", "-ScanType", "3", "-File"]).arg(file); }
    match k.stdin(Stdio::null()).creation_flags(0x0800_0000).output() { Err(e) => Verdict::Failed(e.to_string()), Ok(o) => { let code = o.status.code().unwrap_or(-1); let t = String::from_utf8_lossy(&o.stdout).to_ascii_lowercase(); if !file.exists() { Verdict::Removed } else if code == 0 { Verdict::Clean } else if own { Verdict::Failed(format!("the scanner answered {code}")) } else if t.contains("threat") && !t.contains("no threats") { Verdict::Threat } else { Verdict::Failed("Windows Defender couldn't check it".into()) } } }
}

pub fn sound(good: bool) { unsafe { PlaySoundW(w(if good { "SystemAsterisk" } else { "SystemHand" }).as_ptr(), null_mut(), SND_ALIAS | SND_ASYNC | SND_NODEFAULT); } }

const RUN: &str = r"Software\Microsoft\Windows\CurrentVersion\Run";
/// Ways to start with Windows, and the command line switch for each.
pub const STARTS: [(&str, &str); 3] = [("Hidden in the tray", " --tray"), ("Minimized on the taskbar", " --min"), ("With its window open", "")];
const OFF: &str = r"Software\Microsoft\Windows\CurrentVersion\Explorer\StartupApproved\Run";
/// How PDM starts with Windows, if it does. Windows' own Startup list can turn it off too.
pub fn startup() -> Option<usize> {
    let mut b = [0u16; 1100]; let mut n = 2200; if unsafe { RegGetValueW(HKEY_CURRENT_USER, w(RUN).as_ptr(), w("PDM").as_ptr(), RRF_RT_REG_SZ, null_mut(), b.as_mut_ptr() as *mut c_void, &mut n) } != 0 { return None; }
    let mut x = [0u8; 12]; let mut k = 12; if unsafe { RegGetValueW(HKEY_CURRENT_USER, w(OFF).as_ptr(), w("PDM").as_ptr(), RRF_RT_REG_BINARY, null_mut(), x.as_mut_ptr() as *mut c_void, &mut k) } == 0 && x[0] & 1 == 1 { return None; }
    let c = from_w(&b); let r = c.strip_prefix('"')?.split_once('"')?.1; STARTS.iter().position(|s| s.1 == r)
}
pub fn start_with_windows(exe: &Path, how: Option<usize>) { unsafe { RegDeleteKeyValueW(HKEY_CURRENT_USER, w(OFF).as_ptr(), w("PDM").as_ptr()); if let Some(i) = how { let v = w(&format!("\"{}\"{}", exe.display(), STARTS[i.min(2)].1)); RegSetKeyValueW(HKEY_CURRENT_USER, w(RUN).as_ptr(), w("PDM").as_ptr(), REG_SZ, v.as_ptr() as *const c_void, v.len() as u32 * 2); } else { RegDeleteKeyValueW(HKEY_CURRENT_USER, w(RUN).as_ptr(), w("PDM").as_ptr()); } } }
/// Takes back what `offer_for_torrents` told Windows.
pub fn forget_torrents() { unsafe { for k in [r"Software\Classes\PDM.Torrent", r"Software\Classes\PDM.Magnet", r"Software\PDM"] { RegDeleteTreeW(HKEY_CURRENT_USER, w(k).as_ptr()); } RegDeleteKeyValueW(HKEY_CURRENT_USER, w(r"Software\Classes\.torrent\OpenWithProgids").as_ptr(), w("PDM.Torrent").as_ptr()); RegDeleteKeyValueW(HKEY_CURRENT_USER, w(r"Software\RegisteredApplications").as_ptr(), w("PDM").as_ptr()); } }

/// Offers PDM to Windows as a program for magnet links and .torrent files. Windows lets only the user make it the default.
pub fn offer_for_torrents() {
    let c = format!("\"{}\" \"%1\"", crate::browser::exe().display()); let icon = format!("{},0", crate::browser::exe().display()); let k = r"Software\Classes\"; let caps = r"Software\PDM\Capabilities";
    for (key, name, v) in [(format!("{k}PDM.Torrent"), "", "Torrent"), (format!(r"{k}PDM.Torrent\DefaultIcon"), "", &icon), (format!(r"{k}PDM.Torrent\shell\open\command"), "", &c), (format!("{k}PDM.Magnet"), "", "Magnet link"), (format!("{k}PDM.Magnet"), "URL Protocol", ""), (format!(r"{k}PDM.Magnet\shell\open\command"), "", &c), (format!(r"{k}.torrent\OpenWithProgids"), "PDM.Torrent", ""),
        (caps.into(), "ApplicationName", "PDM"), (caps.into(), "ApplicationDescription", "Fast downloads, videos and torrents"), (format!(r"{caps}\FileAssociations"), ".torrent", "PDM.Torrent"), (format!(r"{caps}\URLAssociations"), "magnet", "PDM.Magnet"), (r"Software\RegisteredApplications".into(), "PDM", caps)] { let v = w(v); let n = w(name); unsafe { RegSetKeyValueW(HKEY_CURRENT_USER, w(&key).as_ptr(), if name.is_empty() { null() } else { n.as_ptr() }, REG_SZ, v.as_ptr() as *const c_void, v.len() as u32 * 2); } }
    unsafe { use windows_sys::Win32::UI::{Shell::*, WindowsAndMessaging::SW_SHOWNORMAL}; SHChangeNotify(SHCNE_ASSOCCHANGED as i32, SHCNF_IDLIST, null(), null()); ShellExecuteW(null_mut(), null(), w("ms-settings:defaultapps?registeredAppUser=PDM").as_ptr(), null(), null(), SW_SHOWNORMAL); }
}

/// Puts the PC to sleep or shuts it down. Open programs still get to object, so unsaved work isn't lost.
pub fn power(a: After) {
    unsafe {
        let mut t = null_mut(); if OpenProcessToken(GetCurrentProcess(), TOKEN_ADJUST_PRIVILEGES | TOKEN_QUERY, &mut t) != 0 { let mut p: TOKEN_PRIVILEGES = std::mem::zeroed(); p.PrivilegeCount = 1; p.Privileges[0].Attributes = SE_PRIVILEGE_ENABLED; if LookupPrivilegeValueW(null(), w("SeShutdownPrivilege").as_ptr(), &mut p.Privileges[0].Luid) != 0 { AdjustTokenPrivileges(t, 0, &p, 0, null_mut(), null_mut()); } CloseHandle(t); }
        match a { After::Sleep => { SetSuspendState(0, 0, 0); } After::ShutDown => { InitiateSystemShutdownExW(null(), null(), 0, 0, 0, SHTDN_REASON_FLAG_PLANNED); } _ => {} }
    }
}
