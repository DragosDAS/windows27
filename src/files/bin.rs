//! Cosul. Windows tine fiecare fisier sters in doua bucati: `$R…` e chiar fisierul, iar `$I…` spune de unde e, cat
//! de mare si cand a plecat. Le citim direct, fara Explorer; de mutat le muta tot motorul Windows (`work.rs`).
use super::load::{self, Ent};
use crate::gfx::Pix;
use crate::{apps, sys};
use std::collections::HashMap;
use std::ffi::{OsStr, OsString};
use std::os::windows::ffi::OsStringExt;
use std::os::windows::fs::MetadataExt;
use std::path::{Path, PathBuf};
use std::sync::OnceLock;
use windows::core::*;
use windows::Win32::Foundation::*;
use windows::Win32::Security::*;
use windows::Win32::Storage::FileSystem::*;
use windows::Win32::System::Registry::*;
use windows::Win32::System::Threading::*;
use windows::Win32::UI::Shell::*;
use windows::Win32::UI::WindowsAndMessaging::{DestroyIcon, HICON};

/// Numele sub care il stie Windows; il tinem ca pe calea unui folder obisnuit.
pub const BIN: &str = "::{645FF040-5081-101B-9F08-00AA002F954E}";
pub const NAME: &str = "Recycle Bin";
pub fn is(p: &Path) -> bool { p.as_os_str() == BIN }

/// Folderele cunoscute, ca „Downloads” sa nu apara cu toata calea.
pub static KNOWN: OnceLock<Vec<(PathBuf, &'static str)>> = OnceLock::new();
pub fn place(p: &Path) -> String {
    for (k, n) in KNOWN.get().into_iter().flatten() { if let Ok(r) = p.strip_prefix(k) { return if r.as_os_str().is_empty() { n.to_string() } else { format!("{n}\\{}", r.display()) } } }
    p.to_string_lossy().into()
}

/// Fiecare om are Cosul lui pe fiecare disc, intr-un folder numit dupa contul lui.
pub fn sid() -> Option<&'static str> {
    static S: OnceLock<Option<String>> = OnceLock::new();
    S.get_or_init(|| unsafe {
        let (mut t, mut n, mut b) = (HANDLE::default(), 0, [0u64; 32]);
        OpenProcessToken(GetCurrentProcess(), TOKEN_QUERY, &mut t).ok()?;
        let r = GetTokenInformation(t, TokenUser, Some(b.as_mut_ptr() as _), 256, &mut n);
        let _ = CloseHandle(t);
        r.ok()?;
        let p = (*(b.as_ptr() as *const TOKEN_USER)).User.Sid.0 as *const u8;
        let a = (2..8).fold(0u64, |a, i| a << 8 | *p.add(i) as u64);
        Some((0..*p.add(1) as usize).fold(format!("S-{}-{a}", *p), |s, i| format!("{s}-{}", (p.add(8 + i * 4) as *const u32).read_unaligned())))
    }).as_deref()
}
/// In probe, un Cos de jucarie, ca sa nu-l atingem pe al omului.
#[cfg(feature = "probe")]
fn toy() -> Option<PathBuf> { std::env::var_os("ABUR_COSUL").map(PathBuf::from) }
#[cfg(not(feature = "probe"))]
fn toy() -> Option<PathBuf> { None }
pub fn dirs() -> Vec<PathBuf> {
    if let Some(d) = toy() { return vec![d] }
    let (Some(s), mask) = (sid(), unsafe { GetLogicalDrives() }) else { return vec![] };
    (0..26u8).filter(|i| mask >> i & 1 == 1).map(|i| (b'A' + i) as char)
        .filter(|l| { let w = sys::wide(&format!("{l}:\\")); unsafe { GetDriveTypeW(PCWSTR(w.as_ptr())) == 3 } })
        // pe exFAT si FAT32 nu exista drepturi, deci nici foldere pe conturi: Cosul e al tuturor
        .filter_map(|l| [format!("{l}:\\$Recycle.Bin\\{s}"), format!("{l}:\\$Recycle.Bin")].into_iter().map(PathBuf::from).find(|p| p.is_dir())).collect()
}
/// Cele care pot fi pazite: un paznic tine discul ocupat, iar unul pe USB nu s-ar mai putea scoate in siguranta.
pub fn fixed() -> Vec<PathBuf> { dirs().into_iter().filter(|d| toy().is_some() || steady(d)).collect() }
fn steady(d: &Path) -> bool {
    let w = sys::wide(&format!("\\\\.\\{}", d.to_string_lossy().chars().take(2).collect::<String>()));
    windows::core::link!("kernel32.dll" "system" fn DeviceIoControl(h: HANDLE, code: u32, i: *const core::ffi::c_void, n: u32, o: *mut core::ffi::c_void, m: u32, got: *mut u32, late: *mut core::ffi::c_void) -> BOOL);
    unsafe {
        let Ok(h) = CreateFileW(PCWSTR(w.as_ptr()), 0, FILE_SHARE_READ | FILE_SHARE_WRITE, None, OPEN_EXISTING, Default::default(), None) else { return false };
        // STORAGE_DEVICE_DESCRIPTOR: la 28 sta felul legaturii; 7 e USB
        let (ask, mut b, mut n) = ([0u32; 3], [0u32; 256], 0);
        let ok = DeviceIoControl(h, 0x2D1400, ask.as_ptr() as _, 12, b.as_mut_ptr() as _, 1024, &mut n, std::ptr::null_mut()).as_bool();
        let _ = CloseHandle(h);
        ok && n >= 32 && b[7] != 7
    }
}
/// E undeva in Cos, oricat de adanc.
pub fn holds(p: &Path) -> bool {
    p.components().nth(2).is_some_and(|c| c.as_os_str().eq_ignore_ascii_case("$Recycle.Bin")) || toy().is_some_and(|d| p.starts_with(d))
}
/// Chiar un lucru sters, nu ceva dinauntrul unui folder sters.
pub fn inside(p: &Path) -> bool { tag(p).is_some() && p.parent().is_some_and(|d| toy().is_some_and(|t| t == d) || {
    let bin = |d: &Path| d.file_name().is_some_and(|n| n.eq_ignore_ascii_case("$Recycle.Bin"));
    bin(d) || d.parent().is_some_and(bin) && d.file_name().is_some_and(|n| n.to_string_lossy().starts_with("S-1-"))
}) }
fn tag(p: &Path) -> Option<&str> { p.file_name()?.to_str()?.strip_prefix("$R") }
fn note(p: &Path) -> Option<PathBuf> { Some(p.with_file_name(format!("$I{}", tag(p)?))) }

struct Note { was: PathBuf, size: u64, time: u64 }
fn read_note(p: &Path) -> Option<Note> { parse(&std::fs::read(p).ok()?) }
fn parse(b: &[u8]) -> Option<Note> {
    let n = |a: usize| b.get(a..a + 8).map(|x| u64::from_le_bytes(x.try_into().unwrap()));
    // de la Windows 10 incoace, inaintea caii e scrisa lungimea ei
    let at = match n(0)? { 1 => 24, 2 => 28, _ => return None };
    let w: Vec<u16> = b.get(at..)?.chunks_exact(2).map(|c| u16::from_le_bytes([c[0], c[1]])).take_while(|c| *c != 0).collect();
    if w.is_empty() { return None }
    Some(Note { was: OsString::from_wide(&w).into(), size: n(8)?.min(1 << 60), time: n(16)? })
}
/// Unde era inainte sa fie sters.
pub fn was(p: &Path) -> Option<PathBuf> { if inside(p) { Some(read_note(&note(p)?)?.was) } else { None } }

pub fn read() -> Vec<Ent> {
    let mut v = vec![];
    for d in dirs() {
        let (mut body, mut notes) = (HashMap::new(), vec![]);
        for e in std::fs::read_dir(&d).into_iter().flatten().flatten() {
            let n = e.file_name();
            let Some(n) = n.to_str() else { continue };
            if let Some(t) = n.strip_prefix("$R") { if let Ok(m) = e.metadata() { body.insert(t.to_string(), m.file_attributes()); } } else if let Some(t) = n.strip_prefix("$I") { notes.push((t.to_string(), e.path())) }
        }
        for (t, p) in notes {
            let (Some(a), Some(i)) = (body.get(&t), read_note(&p)) else { continue };
            v.push(Ent {
                path: d.join(format!("$R{t}")), name: i.was.file_name().unwrap_or(OsStr::new("?")).to_string_lossy().into(), dir: a & FILE_ATTRIBUTE_DIRECTORY.0 != 0, size: i.size,
                time: load::local(i.time), attr: *a, sub: place(i.was.parent().unwrap_or(Path::new(""))), disk: None, was: i.was,
            })
        }
    }
    v
}
pub fn full() -> bool { dirs().iter().any(|d| std::fs::read_dir(d).is_ok_and(|mut d| d.any(|e| e.is_ok_and(|e| e.file_name().to_str().is_some_and(|n| n.starts_with("$R")))))) }
/// Ce a plecat din Cos nu mai are nevoie de biletul lui; fara fisier, ar ramane un rand gol. Apoi Windows isi schimba iconita.
pub fn tidy<'a>(v: impl Iterator<Item = &'a PathBuf>) {
    let mut any = false;
    for p in v.filter(|p| inside(p)) { any = true; if p.symlink_metadata().is_err() { if let Some(n) = note(p) { let _ = std::fs::remove_file(n); } } }
    if any && toy().is_none() { unsafe {
        windows::core::link!("shell32.dll" "system" fn SHUpdateRecycleBinIcon());
        SHUpdateRecycleBinIcon()
    } }
}

/// Iconita din Windows, goala sau plina; si cea aleasa de om, daca a schimbat-o.
pub fn icon(px: u32) -> Option<Pix> {
    let full = full();
    unsafe {
        let find = |h: HKEY, k: PCWSTR| {
            let (mut b, mut z) = ([0u16; 300], 600u32);
            RegGetValueW(h, k, if full { w!("full") } else { w!("empty") }, RRF_RT_REG_SZ, None, Some(b.as_mut_ptr() as _), Some(&mut z)).is_ok().then(|| PCWSTR(b.as_ptr()).to_string().unwrap_or_default())
        };
        let s = find(HKEY_CURRENT_USER, w!("Software\\Microsoft\\Windows\\CurrentVersion\\Explorer\\CLSID\\{645FF040-5081-101B-9F08-00AA002F954E}\\DefaultIcon"))
            .or_else(|| find(HKEY_CLASSES_ROOT, w!("CLSID\\{645FF040-5081-101B-9F08-00AA002F954E}\\DefaultIcon"))).filter(|s| !s.is_empty()).unwrap_or_else(|| "imageres.dll".into());
        let (f, n) = s.rsplit_once(',').and_then(|(f, n)| Some((f, n.trim().parse().ok()?))).unwrap_or((&s, if full { -54 } else { -55 }));
        let (w, mut h) = (sys::wide(f.trim_matches('"')), HICON::default());
        SHDefExtractIconW(PCWSTR(w.as_ptr()), n, 0, Some(&mut h), None, px).ok().ok()?;
        let p = if h.is_invalid() { None } else { apps::from_icon(h) };
        let _ = DestroyIcon(h);
        p
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    fn note(v: u64, path: &str) -> Vec<u8> {
        let mut b: Vec<u8> = [v, 1234, 133_000_000_000_000_000].iter().flat_map(|x| x.to_le_bytes()).collect();
        let w: Vec<u16> = path.encode_utf16().chain([0]).collect();
        if v == 2 { b.extend((w.len() as u32).to_le_bytes()) }
        b.extend(w.iter().flat_map(|c| c.to_le_bytes()));
        if v == 1 { b.resize(24 + 520, 0) }
        b
    }
    #[test]
    fn biletul_din_cos() {
        for v in [1, 2] { let n = parse(&note(v, "C:\\Poze\\șerpi 🐍.jpg")).unwrap(); assert_eq!((n.was, n.size, n.time), (PathBuf::from("C:\\Poze\\șerpi 🐍.jpg"), 1234, 133_000_000_000_000_000)) }
        for b in [vec![], vec![2; 20], note(3, "C:\\x"), note(2, "")] { assert!(parse(&b).is_none()) }
    }
    #[test]
    fn ce_e_in_cos() {
        let p = |s: &str| PathBuf::from(s);
        assert!(inside(&p("C:\\$Recycle.Bin\\S-1-5-21-1\\$RAB12.txt")) && inside(&p("d:\\$RECYCLE.BIN\\S-1-5-21-1\\$RAB12")));
        assert!(!inside(&p("C:\\$Recycle.Bin\\S-1-5-21-1\\$RAB12\\inauntru.txt")) && holds(&p("C:\\$Recycle.Bin\\S-1-5-21-1\\$RAB12\\inauntru.txt")));
        assert!(inside(&p("H:\\$RECYCLE.BIN\\$RAB12.mp4")) && !inside(&p("H:\\$RECYCLE.BIN\\$RAB12\\$Rx.txt")));
        assert!(!inside(&p("C:\\Users\\$Rest.txt")) && !holds(&p("C:\\Users\\$Recycle.Bin.txt")) && !holds(&p(BIN)));
        assert!(sid().is_some_and(|s| s.starts_with("S-1-5-")));
    }
}
