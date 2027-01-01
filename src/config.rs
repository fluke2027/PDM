//! Settings, and the user's own categories, queues and site logins.
use crate::{sys::{seal, unseal}, xml::Node};

pub trait Field: Sized { fn read(s: &str) -> Option<Self>; fn show(&self) -> String; }
impl Field for String { fn read(s: &str) -> Option<String> { Some(s.into()) } fn show(&self) -> String { self.clone() } }
impl Field for bool { fn read(s: &str) -> Option<bool> { Some(s.trim().eq_ignore_ascii_case("true")) } fn show(&self) -> String { if *self { "True" } else { "False" }.into() } }
impl Field for i32 { fn read(s: &str) -> Option<i32> { s.trim().parse().ok() } fn show(&self) -> String { self.to_string() } }
impl Field for u32 { fn read(s: &str) -> Option<u32> { s.trim().parse().ok() } fn show(&self) -> String { self.to_string() } }
impl Field for i64 { fn read(s: &str) -> Option<i64> { s.trim().parse().ok() } fn show(&self) -> String { self.to_string() } }
/// Text that is encrypted for this Windows account wherever it is stored.
#[derive(Clone, Default, PartialEq)] pub struct Secret(pub String);
impl Field for Secret { fn read(s: &str) -> Option<Secret> { Some(Secret(unseal("proxy", s))) } fn show(&self) -> String { seal("proxy", &self.0) } }

/// Lists are stored one entry per line, with tabs between the parts.
trait Entry: Sized { fn parts(&self) -> Vec<String>; fn from(p: &[&str]) -> Option<Self>; }
impl<T: Entry> Field for Vec<T> {
    fn read(s: &str) -> Option<Vec<T>> { Some(s.lines().filter(|l| !l.is_empty()).filter_map(|l| T::from(&l.split('\t').collect::<Vec<_>>())).collect()) }
    fn show(&self) -> String { self.iter().map(|e| e.parts().iter().map(|p| p.replace(['\t', '\n', '\r'], " ")).collect::<Vec<_>>().join("\t") + "\n").collect() }
}

#[derive(Clone, PartialEq, Debug)] pub struct Category { pub name: String, pub types: String, pub folder: String }
impl Entry for Category { fn parts(&self) -> Vec<String> { vec![self.name.clone(), self.types.clone(), self.folder.clone()] } fn from(p: &[&str]) -> Option<Category> { Some(Category { name: Some(p[0].trim()).filter(|n| !n.is_empty() && *n != GENERAL)?.into(), types: p.get(1)?.to_string(), folder: p.get(2).unwrap_or(&"").to_string() }) } }
pub const GENERAL: &str = "General";
pub const DEFAULT_CATEGORIES: [(&str, &str); 6] = [("Compressed", "zip rar 7z gz tar bz2 xz zst tgz cab iso img"), ("Documents", "pdf doc docx xls xlsx ppt pptx txt rtf odt ods epub mobi csv"), ("Music", "mp3 wav flac m4a aac ogg opus wma mka"), ("Programs", "exe msi msix appx apk jar deb rpm dmg"), ("Video", "mp4 mkv avi mov wmv webm flv m4v mpg mpeg ts 3gp"), ("Torrents", "torrent")];
pub fn default_categories() -> Vec<Category> { DEFAULT_CATEGORIES.iter().map(|(n, t)| Category { name: n.to_string(), types: t.to_string(), folder: String::new() }).collect() }
/// Tidies a list of file types: "*.ZIP, .rar;7z" becomes "zip rar 7z".
pub fn tidy_types(s: &str) -> String { let mut v: Vec<String> = vec![]; for t in s.split([' ', ',', ';', '\t', '\r', '\n']) { let t = t.trim().trim_start_matches(['*', '.']).to_ascii_lowercase(); if !t.is_empty() && t.len() <= 12 && t.chars().all(|c| c.is_alphanumeric() || c == '_' || c == '-') && !v.contains(&t) { v.push(t); } } v.join(" ") }
pub fn has_type(types: &str, file: &str) -> bool { file.rsplit_once('.').is_some_and(|(_, e)| !e.is_empty() && types.split(' ').any(|t| t.eq_ignore_ascii_case(e))) }

pub const MAIN: &str = "Main download queue";
#[derive(Clone, Copy, PartialEq, Debug)] pub enum After { Nothing, Exit, Sleep, ShutDown }
impl After { pub const ALL: [(After, &'static str); 4] = [(After::Nothing, "Do nothing"), (After::Exit, "Exit PDM"), (After::Sleep, "Put the PC to sleep"), (After::ShutDown, "Shut down the PC")]; pub fn text(self) -> &'static str { Self::ALL.iter().find(|a| a.0 == self).unwrap().1 } pub fn from_text(t: &str) -> After { Self::ALL.iter().find(|a| a.1 == t).map_or(After::Nothing, |a| a.0) } }
/// `days` has one bit per weekday, Sunday first. `once` is a date like 2026-12-31, or empty for every chosen day.
#[derive(Clone, PartialEq, Debug)] pub struct Queue { pub name: String, pub parallel: u32, pub start_on: bool, pub start: String, pub stop_on: bool, pub stop: String, pub days: u32, pub once: String, pub after: After }
impl Queue { pub fn new(name: &str) -> Queue { Queue { name: name.into(), parallel: 3, start_on: false, start: "02:00".into(), stop_on: false, stop: "07:00".into(), days: 127, once: String::new(), after: After::Nothing } }
    /// Whether the queue should start in this minute.
    pub fn due(&self, date: &str, weekday: u32, time: &str) -> bool { self.start_on && self.start == time && if self.once.is_empty() { self.days >> weekday & 1 == 1 } else { self.once == date } } }
impl Entry for Queue {
    fn parts(&self) -> Vec<String> { vec![self.name.clone(), self.parallel.to_string(), self.start_on.show(), self.start.clone(), self.stop_on.show(), self.stop.clone(), self.days.to_string(), self.once.clone(), format!("{:?}", self.after)] }
    fn from(p: &[&str]) -> Option<Queue> { if p.len() < 9 || p[0].is_empty() { return None; } Some(Queue { name: p[0].into(), parallel: p[1].parse::<u32>().ok()?.clamp(1, 20), start_on: p[2] == "True", start: p[3].into(), stop_on: p[4] == "True", stop: p[5].into(), days: p[6].parse().ok()?, once: p[7].into(), after: match p[8] { "Exit" => After::Exit, "Sleep" => After::Sleep, "ShutDown" => After::ShutDown, _ => After::Nothing } }) }
}

#[derive(Clone, PartialEq)] pub struct Login { pub site: String, pub user: String, pub password: String }
impl Entry for Login { fn parts(&self) -> Vec<String> { vec![self.site.clone(), self.user.clone(), seal(&format!("{}|{}", self.site, self.user), &self.password)] } fn from(p: &[&str]) -> Option<Login> { if p.len() < 3 || p[0].is_empty() { return None; } Some(Login { site: p[0].into(), user: p[1].into(), password: unseal(&format!("{}|{}", p[0], p[1]), p[2]) }) } }

pub fn login_for<'a>(logins: &'a [Login], host: &str) -> Option<&'a Login> { logins.iter().filter(|l| { let s = l.site.trim_start_matches('.'); host.eq_ignore_ascii_case(s) || host.len() > s.len() && host.to_ascii_lowercase().ends_with(&format!(".{}", s.to_ascii_lowercase())) }).max_by_key(|l| l.site.len()) }

macro_rules! settings { ($($f:ident $n:literal $t:ty = $d:expr;)*) => {
    #[derive(Clone)] pub struct Settings { $(pub $f: $t,)* }
    impl Default for Settings { fn default() -> Self { Settings { $($f: $d,)* } } }
    impl Settings {
        pub fn load(&mut self, x: &Node) { $(if let Some(v) = x.child($n) { if let Some(v) = <$t as Field>::read(&v.text) { self.$f = v; } })* }
        pub fn save(&self) -> Node { let mut x = Node::new("settings"); $({ let mut n = Node::new($n); n.text = self.$f.show(); x.kids.push(n); })* x }
    } } }
settings! {
    base_folder "BaseFolder" String = String::new(); connections "Connections" u32 = 8; retries "MaxRetries" u32 = 10; speed_limit "SpeedLimit" i64 = 0; limit_on "LimitOn" bool = false; theme "Theme" String = "System".into(); look "Interface" String = "Classic".into(); category_folders "CategoryFolders" bool = true; place "Place" String = String::new(); downloads "Downloads" String = String::new(); torrents_own "TorrentCategory" bool = false;
    show_progress "ShowProgress" bool = true; show_complete "ShowComplete" bool = true; close_to_tray "CloseToTray" bool = true; tray_told "TrayTold" bool = false; hide_told "HideTold" bool = false; watch_clipboard "WatchClipboard" bool = false; agent "UserAgent" String = AGENT.into(); columns "Columns" String = String::new(); window "Window" String = String::new(); progress_size "ProgressSize" String = String::new();
    categories "Categories" Vec<Category> = default_categories(); queues "Queues" Vec<Queue> = vec![]; logins "Logins" Vec<Login> = vec![];
    proxy_mode "ProxyMode" String = "System".into(); proxy "Proxy" String = String::new(); proxy_user "ProxyUser" String = String::new(); proxy_password "ProxyPassword" Secret = Secret::default();
    cap_on "DataCapOn" bool = false; cap_mb "DataCapMB" i64 = 5120; cap_hours "DataCapHours" u32 = 4; cap_start "DataCapStart" i64 = 0; cap_used "DataCapUsed" i64 = 0;
    capture_types "CaptureTypes" String = default_capture(); capture_from_mb "CaptureFromMB" u32 = 5; capture_skip "CaptureSkipSites" String = String::new(); skip_key "SkipKey" String = "Alt".into(); video_button "VideoButton" bool = true;
    sounds "Sounds" bool = false; scan_on "VirusScan" bool = true; scanner "Scanner" String = String::new(); scanner_args "ScannerArguments" String = String::new(); ffmpeg "FFmpeg" String = String::new(); ytdlp "YtDlp" String = String::new(); tube_quality "YouTubeQuality" String = "1080".into(); drop_box "DropBox" bool = false; drop_at "DropBoxPosition" String = String::new();
    torrent_peers "TorrentPeers" u32 = 60; upload_limit "UploadLimit" i64 = 0; seed_on "Seed" bool = true; seed_percent "SeedPercent" u32 = 100; dht "FindPeers" bool = true; listen_on "AcceptPeers" bool = false; listen_port "PeerPort" u32 = 51423;
    files_panel "TorrentFiles" bool = true; files_height "TorrentFilesHeight" i32 = 230; update_on "Updates" bool = true; update_last "UpdatesChecked" i64 = 0; update_skip "UpdatesSkip" String = String::new(); resume "Resume" String = String::new();
}
pub const AGENT: &str = "Mozilla/5.0 (Windows NT 10.0; Win64; x64) PDM/1.7";
/// Everything in the default categories except plain text, which browsers show themselves.
pub fn default_capture() -> String { DEFAULT_CATEGORIES.iter().flat_map(|c| c.1.split(' ')).filter(|t| !matches!(*t, "txt" | "csv" | "rtf")).collect::<Vec<_>>().join(" ") }

/// The Downloads folder of whoever is using this PC.
pub fn own_downloads() -> String { std::path::PathBuf::from(std::env::var_os("USERPROFILE").unwrap_or_default()).join("Downloads").display().to_string() }
impl Settings {
    /// Repairs anything missing or out of range after loading.
    pub fn settle(&mut self) {
        if self.base_folder.is_empty() { self.base_folder = own_downloads(); }
        self.connections = self.connections.clamp(1, 32); self.files_height = self.files_height.clamp(100, 4000); self.retries = self.retries.min(100); self.cap_hours = self.cap_hours.clamp(1, 24 * 31); self.cap_mb = self.cap_mb.clamp(1, 100_000_000); self.torrent_peers = self.torrent_peers.clamp(5, 300); self.seed_percent = self.seed_percent.clamp(10, 100_000); self.listen_port = self.listen_port.clamp(1024, 65535); if AGENT.rsplit_once('/').is_some_and(|(a, _)| self.agent.starts_with(a)) { self.agent = AGENT.into(); }
        if !self.queues.iter().any(|q| q.name == MAIN) { self.queues.insert(0, Queue::new(MAIN)); }
    }
    pub fn category_of(&self, file: &str) -> String { self.categories.iter().find(|c| has_type(&c.types, file)).map_or(GENERAL, |c| &c.name).into() }
    /// Torrents go to the category that has the type "torrent". Without one, the largest file decides.
    pub fn category_of_torrent(&self, largest: &str) -> String { Some(self.category_of("x.torrent")).filter(|c| c != GENERAL).unwrap_or_else(|| self.category_of(largest)) }
    /// Gives settings from before 1.3.1 a category for torrents, once: someone who deletes it doesn't get it back. True if that was now.
    pub fn add_torrents(&mut self) -> bool {
        if std::mem::replace(&mut self.torrents_own, true) { return false; } let (n, t) = DEFAULT_CATEGORIES[5]; if self.category_of("x.torrent") == GENERAL { match self.categories.iter_mut().find(|c| c.name.eq_ignore_ascii_case(n)) { Some(c) => c.types = format!("{} {t}", c.types).trim().into(), None => self.categories.push(Category { name: n.into(), types: t.into(), folder: String::new() }) } } true
    }
    pub fn category_names(&self) -> Vec<String> { self.categories.iter().map(|c| c.name.clone()).chain([GENERAL.into()]).collect() }
    pub fn folder_for(&self, category: &str) -> std::path::PathBuf { let b = std::path::PathBuf::from(&self.base_folder); match self.categories.iter().find(|c| c.name == category) { Some(c) if !c.folder.is_empty() => c.folder.clone().into(), Some(c) if self.category_folders => b.join(crate::http::clean_name(&c.name)), _ => b } }
    /// The saved login for a server, if any. "example.com" also covers its subdomains.
    pub fn login_for(&self, host: &str) -> Option<&Login> { login_for(&self.logins, host) }
    pub fn queue(&self, name: &str) -> Option<&Queue> { self.queues.iter().find(|q| q.name == name) }
    pub fn proxy_settings(&self) -> crate::http::Proxy { match self.proxy_mode.as_str() { "None" => crate::http::Proxy::Direct, "Manual" if !self.proxy.trim().is_empty() => crate::http::Proxy::Named { at: self.proxy.trim().into(), user: self.proxy_user.clone(), password: self.proxy_password.0.clone() }, _ => crate::http::Proxy::System } }
}
