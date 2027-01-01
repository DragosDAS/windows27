//! Locuri care nu sunt pe discurile tale: servere din retea si folderele tinute de Dropbox, OneDrive si altii.
use super::load::Ent;
use crate::sys;
use std::collections::HashSet;
use std::path::{Path, PathBuf};
use windows::core::*;
use windows::Win32::NetworkManagement::NetManagement::NetApiBufferFree;
use windows::Win32::Storage::FileSystem::*;
use windows::Win32::System::Registry::*;

/// Numele serverului, daca e scris doar el: `\\server`. Pentru Windows asta nu e un folder.
pub fn server(p: &Path) -> Option<String> {
    let s = p.to_string_lossy();
    let n = s.strip_prefix("\\\\")?.trim_end_matches('\\');
    (!n.is_empty() && n != "?" && n != "." && !n.contains(['\\', '/'])).then(|| n.to_string())
}
/// Folderul de deasupra; deasupra primului folder de pe un server e serverul, iar deasupra lui, This PC.
pub fn above(p: &Path) -> PathBuf {
    if server(p).is_some() { return PathBuf::new() }
    if let Some(u) = p.parent() { return u.into() }
    let s = p.to_string_lossy();
    s.strip_prefix("\\\\").and_then(|s| s.split_once('\\')).map(|s| PathBuf::from(format!("\\\\{}", s.0))).filter(|u| server(u).is_some()).unwrap_or_default()
}
/// Ultimul nume din cale; `\\server\poze` n-are nume de folder pentru Rust.
pub fn tail(p: &Path) -> String {
    p.file_name().map_or_else(|| p.to_string_lossy().trim_end_matches('\\').rsplit('\\').next().unwrap_or_default().to_string(), |n| n.to_string_lossy().into())
}
/// Ce foldere da serverul. `all`: si cele ascunse, cu $ la coada.
pub fn shares(n: &str, all: bool) -> std::result::Result<Vec<Ent>, String> {
    let root = format!("\\\\{n}");
    let (w, mut b, mut len, mut tot) = (sys::wide(&root), std::ptr::null_mut(), 0, 0);
    let e = unsafe { NetShareEnum(PCWSTR(w.as_ptr()), 1, &mut b, u32::MAX, &mut len, &mut tot, None) };
    let mut v = vec![];
    if e == 0 && !b.is_null() {
        for i in unsafe { std::slice::from_raw_parts(b as *const SHARE_INFO_1, len as usize) } {
            let s = unsafe { i.shi1_netname.to_string() }.unwrap_or_default();
            // restul sunt imprimante si canale de comunicare
            if i.shi1_type.0 & 0xff == 0 && (all || !s.ends_with('$')) { v.push(Ent { path: format!("{root}\\{s}").into(), name: s, dir: true, ..Default::default() }) }
        }
    }
    if !b.is_null() { unsafe { NetApiBufferFree(Some(b as _)); } }
    if e == 0 { Ok(v) } else { Err(wrong(e as i32).unwrap_or_else(|| format!("Can't open the server ({}).", std::io::Error::from_raw_os_error(e as i32)))) }
}
/// Erorile de retea, pe intelesul tuturor.
pub fn wrong(e: i32) -> Option<String> {
    Some(match e {
        5 | 86 | 1219 | 1326..=1331 | 1907 => "This server wants a user name and password. Open it once in Windows Explorer to sign in.",
        51 | 53 | 64 | 67 | 121 | 1203 | 1231 | 1232 | 1722 => "Can't find this server or folder on the network.",
        _ => return None,
    }.into())
}
fn text(k: &str, n: PCWSTR) -> Option<String> {
    let (k, mut b) = (sys::wide(k), [0u16; 1024]);
    let mut z = size_of_val(&b) as u32;
    unsafe { RegGetValueW(HKEY_CURRENT_USER, PCWSTR(k.as_ptr()), n, RRF_RT_REG_SZ | RRF_RT_REG_EXPAND_SZ, None, Some(b.as_mut_ptr() as _), Some(&mut z)) }.ok().ok()?;
    Some(String::from_utf16_lossy(&b[..(z as usize / 2).saturating_sub(1)])).filter(|s| !s.is_empty())
}
/// Folderele pe care programele de cloud le-au pus in stanga, in Windows Explorer: (cale, nume).
pub fn clouds() -> Vec<(PathBuf, String)> { if crate::demo() { return vec![] } clouds_in("Software\\Microsoft\\Windows\\CurrentVersion\\Explorer\\Desktop\\NameSpace", "Software\\Classes\\CLSID") }
fn clouds_in(list: &str, ids: &str) -> Vec<(PathBuf, String)> {
    let (mut v, w, mut k) = (vec![], sys::wide(list), HKEY::default());
    unsafe {
        if RegOpenKeyExW(HKEY_CURRENT_USER, PCWSTR(w.as_ptr()), None, KEY_READ, &mut k).is_err() { return v }
        for i in 0.. {
            let (mut n, mut l) = ([0u16; 256], 256);
            if RegEnumKeyExW(k, i, Some(PWSTR(n.as_mut_ptr())), &mut l, None, None, None, None).is_err() { break }
            let c = format!("{ids}\\{}", String::from_utf16_lossy(&n[..l as usize]));
            let Some(p) = text(&format!("{c}\\Instance\\InitPropertyBag"), w!("TargetFolderPath")).map(PathBuf::from) else { continue };
            // scos din stanga in Windows: nu-l punem nici noi
            let (u, mut on, mut z) = (sys::wide(&c), 0u32, 4u32);
            let _ = RegGetValueW(HKEY_CURRENT_USER, PCWSTR(u.as_ptr()), w!("System.IsPinnedToNameSpaceTree"), RRF_RT_REG_DWORD, None, Some(&mut on as *mut _ as _), Some(&mut z));
            if on == 0 || !p.is_dir() || v.iter().any(|x: &(PathBuf, String)| x.0 == p) { continue }
            let s = text(&c, PCWSTR::null()).unwrap_or_else(|| tail(&p));
            v.push((p, s));
        }
        let _ = RegCloseKey(k);
    }
    v.sort_by_key(|x| x.1.to_lowercase());
    v
}
/// Ce e doar in cloud pe discul Google Drive. El nu pune marcajul Windows pe fisiere, dar are un semn pentru
/// iconitele din Explorer: il intrebam pe acela. `go`: mai intereseaza pe cineva?
pub fn online(v: &[(PathBuf, u32)], go: impl Fn() -> bool) -> HashSet<PathBuf> {
    use windows::Win32::System::Com::*;
    use windows::Win32::UI::Shell::IShellIconOverlayIdentifier;
    let mut out = HashSet::new();
    unsafe {
        let (list, mut k, mut id) = (w!("SOFTWARE\\Microsoft\\Windows\\CurrentVersion\\Explorer\\ShellIconOverlayIdentifiers"), HKEY::default(), [0u16; 64]);
        if RegOpenKeyExW(HKEY_LOCAL_MACHINE, list, None, KEY_READ, &mut k).is_err() { return out }
        for i in 0.. {
            let (mut n, mut l, mut z) = ([0u16; 256], 256, size_of_val(&id) as u32);
            if RegEnumKeyExW(k, i, Some(PWSTR(n.as_mut_ptr())), &mut l, None, None, None, None).is_err() { break }
            // numele incepe cu spatii, ca sa fie primul in lista Windows
            if String::from_utf16_lossy(&n[..l as usize]).trim() == "GoogleDriveCloudOverlayIconHandler" { let _ = RegGetValueW(k, PCWSTR(n.as_ptr()), None, RRF_RT_REG_SZ, None, Some(id.as_mut_ptr() as _), Some(&mut z)); break }
        }
        let _ = RegCloseKey(k);
        let Ok(c) = CLSIDFromString(PCWSTR(id.as_ptr())) else { return out };
        let com = CoInitializeEx(None, COINIT_APARTMENTTHREADED).is_ok();
        if let Ok(o) = CoCreateInstance::<_, IShellIconOverlayIdentifier>(&c, None, CLSCTX_INPROC_SERVER) {
            for (p, a) in v {
                if !go() { break }
                let u = sys::wide(&p.to_string_lossy());
                // „nu” e tot un raspuns bun (S_FALSE), deci ne uitam la codul intreg
                if (Interface::vtable(&o).IsMemberOf)(o.as_raw(), PCWSTR(u.as_ptr()), *a).0 == 0 { out.insert(p.clone()); }
            }
        }
        if com { CoUninitialize() }
    }
    out
}

#[cfg(test)]
mod tests {
    use super::*;
    #[test]
    fn ways() {
        let p = |s: &str| PathBuf::from(s);
        for (s, n) in [("\\\\nas", Some("nas")), ("\\\\192.168.1.5\\", Some("192.168.1.5")), ("\\\\nas\\poze", None), ("\\\\?\\", None), ("C:\\", None), ("", None), ("\\\\", None)] { assert_eq!(server(&p(s)).as_deref(), n, "{s}") }
        for (s, u, t) in [("\\\\nas\\poze\\vara", "\\\\nas\\poze", "vara"), ("\\\\nas\\poze", "\\\\nas", "poze"), ("\\\\nas\\poze\\", "\\\\nas", "poze"), ("\\\\nas", "", "nas"), ("C:\\a", "C:\\", "a"), ("C:\\", "", "C:")] {
            assert_eq!(above(&p(s)), p(u), "{s}"); assert_eq!(tail(&p(s)), t, "{s}");
        }
    }
    #[test]
    fn own_shares() {
        let v = shares("localhost", true).unwrap();
        assert!(v.iter().any(|e| e.name == "C$" && e.path == Path::new("\\\\localhost\\C$") && e.dir));
        assert!(shares("localhost", false).unwrap().iter().all(|e| !e.name.ends_with('$')));
        assert!(!v.iter().any(|e| e.name == "IPC$"));
    }
    #[test]
    fn cloud_folders() {
        let (root, d) = ("Software\\Abur-test", std::env::temp_dir().join("abur-cloud-test"));
        std::fs::create_dir_all(&d).unwrap();
        let set = |k: &str, n: PCWSTR, t: REG_VALUE_TYPE, b: &[u8]| unsafe { let w = sys::wide(&format!("{root}\\{k}")); assert!(RegSetKeyValueW(HKEY_CURRENT_USER, PCWSTR(w.as_ptr()), n, t.0, Some(b.as_ptr() as _), b.len() as u32).is_ok()) };
        let z = |s: &str| sys::wide(s).iter().flat_map(|c| c.to_le_bytes()).collect::<Vec<u8>>();
        for (id, name, on, to) in [("{1}", "Dropbox", 1u32, d.clone()), ("{2}", "Hidden", 0, std::env::temp_dir()), ("{3}", "Gone", 1, d.join("no"))] {
            set(&format!("list\\{id}"), PCWSTR::null(), REG_SZ, &z(name)); set(&format!("ids\\{id}"), PCWSTR::null(), REG_SZ, &z(name));
            set(&format!("ids\\{id}"), w!("System.IsPinnedToNameSpaceTree"), REG_DWORD, &on.to_le_bytes());
            set(&format!("ids\\{id}\\Instance\\InitPropertyBag"), w!("TargetFolderPath"), REG_EXPAND_SZ, &z(&to.to_string_lossy()));
        }
        let v = clouds_in(&format!("{root}\\list"), &format!("{root}\\ids"));
        let w = sys::wide(root);
        unsafe { let _ = RegDeleteTreeW(HKEY_CURRENT_USER, PCWSTR(w.as_ptr())); }
        let _ = std::fs::remove_dir(&d);
        assert_eq!(v, [(d, "Dropbox".to_string())]);
    }
}
