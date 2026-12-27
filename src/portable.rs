//! The portable version: a copy of PDM that keeps its settings, list and torrents in a folder beside itself, and can be carried to another PC.
use std::{fs, path::{Path, PathBuf}};

pub const DATA: &str = "PDM-Data";
/// Where a copy keeps its data if it is portable: when its name says so, or when it already has a data folder, so that renaming it loses nothing.
/// The installed copy and setup never are.
pub fn folder(exe: &Path, installed: Option<&Path>) -> Option<PathBuf> {
    let dir = exe.parent()?; let name = exe.file_stem()?.to_string_lossy().to_lowercase(); if name.contains("setup") || installed.is_some_and(|i| crate::install::same(&i.join("PDM.exe"), exe)) { return None; }
    let d = dir.join(DATA); (name.contains("portable") || d.is_dir()).then_some(d)
}
/// Makes the folder, and makes sure that something can be saved there.
pub fn ready(d: &Path) -> std::io::Result<()> { fs::create_dir_all(d)?; let t = d.join(format!("test-{}", crate::sys::random_id())); fs::write(&t, "PDM")?; fs::remove_file(t) }

/// What is left of `p` below `base`, whatever the case.
fn below(p: &Path, base: &Path) -> Option<PathBuf> { let mut c = p.components(); for b in base.components() { if c.next()?.as_os_str().to_string_lossy().to_lowercase() != b.as_os_str().to_string_lossy().to_lowercase() { return None; } } Some(c.as_path().into()) }
/// A path as it is now that a folder has moved: what was inside it, or on the same drive if that drive has another letter here.
pub fn follow(p: &Path, was: &Path, now: &Path) -> PathBuf {
    if let Some(r) = below(p, was) { return if r.as_os_str().is_empty() { now.into() } else { now.join(r) }; } let root = |p: &Path| p.ancestors().last().map(PathBuf::from).unwrap_or_default(); let (old, new) = (root(was), root(now));
    if let Some(r) = below(p, &old).filter(|_| below(&old, &new).is_none()) { let to = new.join(r); if !old.exists() || !p.exists() && to.exists() { return to; } } p.into()
}
