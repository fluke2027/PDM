//! Embeds the icon, manifest and version as a resource object, written by hand so no extra tools are needed.
use std::{env, fs, path::Path};

fn wide(s: &str) -> Vec<u8> { s.encode_utf16().chain([0]).flat_map(|c| c.to_le_bytes()).collect() }
fn pad(v: &mut Vec<u8>) { while v.len() % 4 != 0 { v.push(0); } }
fn block(key: &str, vlen: u16, text: bool, value: &[u8], kids: &[Vec<u8>]) -> Vec<u8> {
    let mut v = vec![0, 0]; v.extend(vlen.to_le_bytes()); v.extend((text as u16).to_le_bytes()); v.extend(wide(key)); pad(&mut v); v.extend(value); for k in kids { pad(&mut v); v.extend(k); } let n = v.len() as u16; v[..2].copy_from_slice(&n.to_le_bytes()); v
}
fn version() -> Vec<u8> {
    let p = |k: &str| env::var(k).unwrap().parse::<u32>().unwrap(); let (a, b, c) = (p("CARGO_PKG_VERSION_MAJOR"), p("CARGO_PKG_VERSION_MINOR"), p("CARGO_PKG_VERSION_PATCH")); let mut f: Vec<u8> = vec![];
    for x in [0xFEEF04BDu32, 0x10000, a << 16 | b, c << 16, a << 16 | b, c << 16, 0x3f, 0, 0x40004, 1, 0, 0, 0] { f.extend(x.to_le_bytes()); }
    let ver = env::var("CARGO_PKG_VERSION").unwrap(); let s: Vec<Vec<u8>> = [("FileDescription", "PDM"), ("ProductName", "PDM"), ("FileVersion", &ver), ("ProductVersion", &ver), ("OriginalFilename", "PDM.exe"), ("LegalCopyright", "MIT licence")].iter().map(|(k, v)| block(k, v.len() as u16 + 1, true, &wide(v), &[])).collect();
    block("VS_VERSION_INFO", 52, false, &f, &[block("StringFileInfo", 0, true, &[], &[block("040904B0", 0, true, &[], &s)]), block("VarFileInfo", 0, true, &[], &[block("Translation", 4, false, &[9, 4, 0xB0, 4], &[])])])
}
fn main() {
    println!("cargo:rerun-if-changed=build.rs"); println!("cargo:rerun-if-changed=assets/pdm.ico"); println!("cargo:rerun-if-changed=assets/app.manifest");
    let ico = fs::read("assets/pdm.ico").unwrap(); let n = u16::from_le_bytes([ico[4], ico[5]]) as usize; let mut group = ico[..6].to_vec(); let mut icons = vec![];
    for i in 0..n { let e = &ico[6 + 16 * i..22 + 16 * i]; let g = |k: usize| u32::from_le_bytes(e[k..k + 4].try_into().unwrap()) as usize; group.extend(&e[..12]); group.extend((i as u16 + 1).to_le_bytes()); icons.push((i as u32 + 1, ico[g(12)..g(12) + g(8)].to_vec())); }
    let types: Vec<(u32, Vec<(u32, Vec<u8>)>)> = vec![(3, icons), (14, vec![(1, group)]), (16, vec![(1, version())]), (24, vec![(1, fs::read("assets/app.manifest").unwrap())])];
    // Three directory levels (type, id, language), then the data entries, then the data.
    let count: usize = types.iter().map(|t| t.1.len()).sum(); let l2 = 16 + 8 * types.len(); let l3 = l2 + types.iter().map(|t| 16 + 8 * t.1.len()).sum::<usize>(); let ent = l3 + 24 * count; let mut at = ent + 16 * count;
    let (mut d1, mut d2, mut d3, mut de, mut data, mut rel) = (vec![], vec![], vec![], vec![], vec![], vec![]); let dir = |v: &mut Vec<u8>, n: usize| { v.extend([0u8; 14]); v.extend((n as u16).to_le_bytes()); }; let e = |v: &mut Vec<u8>, id: u32, off: u32| { v.extend(id.to_le_bytes()); v.extend(off.to_le_bytes()); };
    dir(&mut d1, types.len()); let mut k = 0;
    for (t, items) in &types { e(&mut d1, *t, (l2 + d2.len()) as u32 | 1 << 31); dir(&mut d2, items.len()); for (id, b) in items {
        e(&mut d2, *id, (l3 + 24 * k) as u32 | 1 << 31); dir(&mut d3, 1); e(&mut d3, 1033, (ent + 16 * k) as u32); rel.push((ent + 16 * k) as u32); for x in [at as u32, b.len() as u32, 0, 0] { de.extend(x.to_le_bytes()); } data.extend(b); at += b.len(); while at % 8 != 0 { data.push(0); at += 1; } k += 1; } }
    let raw: Vec<u8> = [d1, d2, d3, de, data].concat(); let (rp, sp) = (60 + raw.len() as u32, 60 + raw.len() as u32 + 10 * rel.len() as u32); let mut o: Vec<u8> = vec![];
    o.extend(0x8664u16.to_le_bytes()); o.extend(1u16.to_le_bytes()); for x in [0u32, sp, 1, 0] { o.extend(x.to_le_bytes()); } o.extend(b".rsrc\0\0\0"); for x in [0u32, 0, raw.len() as u32, 60, rp, 0] { o.extend(x.to_le_bytes()); } o.extend((rel.len() as u16).to_le_bytes()); o.extend(0u16.to_le_bytes()); o.extend(0x40400040u32.to_le_bytes());
    o.extend(raw); for r in rel { o.extend(r.to_le_bytes()); o.extend(0u32.to_le_bytes()); o.extend(3u16.to_le_bytes()); } o.extend(b".rsrc\0\0\0"); o.extend(0u32.to_le_bytes()); o.extend(1u16.to_le_bytes()); o.extend(0u16.to_le_bytes()); o.extend([3, 0]); o.extend(4u32.to_le_bytes());
    let p = Path::new(&env::var("OUT_DIR").unwrap()).join("resources.o"); fs::write(&p, o).unwrap(); println!("cargo:rustc-link-arg={}", p.display());
}
