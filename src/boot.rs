//! Programele care pornesc odata cu Windows: cele din registru si cele din folderul Startup.
use crate::sys::{folder, wide};
use windows::core::*;
use windows::Win32::Foundation::*;
use windows::Win32::System::Environment::ExpandEnvironmentStringsW;
use windows::Win32::System::Registry::*;
use windows::Win32::System::SystemInformation::GetSystemTimeAsFileTime;
use windows::Win32::UI::Shell::{FOLDERID_CommonStartup, FOLDERID_Startup};

pub struct Boot { pub name: String, pub path: String, pub on: bool, /// pentru toata lumea: o schimba doar un administrator
    pub all: bool, key: String, list: &'static str }
const AT: &str = "Software\\Microsoft\\Windows\\CurrentVersion";

fn root(all: bool) -> HKEY { if all { HKEY_LOCAL_MACHINE } else { HKEY_CURRENT_USER } }
/// Aici tine Windows minte ce ai oprit; primul octet fara sot inseamna oprit.
fn on(all: bool, list: &str, key: &str) -> bool {
    let (p, k) = (wide(&format!("{AT}\\Explorer\\StartupApproved\\{list}")), wide(key));
    let (mut b, mut n) = ([0u8; 64], 64);
    unsafe { RegGetValueW(root(all), PCWSTR(p.as_ptr()), PCWSTR(k.as_ptr()), RRF_RT_REG_BINARY, None, Some(b.as_mut_ptr() as _), Some(&mut n)).is_err() || b[0] & 1 == 0 }
}
/// Programul dintr-o linie de comanda, cu sau fara ghilimele.
fn exe(s: &str) -> String {
    let s = s.trim();
    if let Some(q) = s.strip_prefix('"') { return q.split('"').next().unwrap_or("").into() }
    // to_ascii_lowercase pastreaza lungimea, deci locul gasit e bun si in textul dat
    s.to_ascii_lowercase().find(".exe").map_or(s, |i| &s[..i + 4]).into()
}
/// Discord si altele pornesc printr-un "Update.exe" al lor; programul adevarat e langa el, in cel mai nou folder "app-".
fn real(cmd: &str, path: &str) -> Option<String> {
    let s = cmd.split_once("--processStart ")?.1.trim_start();
    let name = s.strip_prefix('"').map_or_else(|| s.split(' ').next(), |q| q.split('"').next())?;
    let dir = std::path::Path::new(path).parent()?;
    std::fs::read_dir(dir).ok()?.flatten()
        .filter(|d| d.file_name().to_string_lossy().starts_with("app-")).map(|d| d.path().join(name)).filter(|p| p.is_file())
        .max_by_key(|p| p.metadata().and_then(|m| m.modified()).ok())
        .or_else(|| Some(dir.join(name)).filter(|p| p.is_file())).map(|p| p.to_string_lossy().into())
}
fn full(s: &str) -> String {
    let (s, mut b) = (wide(s), vec![0u16; 4096]);
    let n = unsafe { ExpandEnvironmentStringsW(PCWSTR(s.as_ptr()), Some(&mut b)) } as usize;
    String::from_utf16_lossy(&b[..n.clamp(1, b.len()) - 1])
}
fn run(all: bool, sub: &str, list: &'static str, out: &mut Vec<Boot>) {
    let p = wide(sub);
    unsafe {
        let mut k = HKEY::default();
        if RegOpenKeyExW(root(all), PCWSTR(p.as_ptr()), None, KEY_READ, &mut k).is_err() { return }
        for i in 0.. {
            let (mut n, mut nl, mut d, mut dl) = ([0u16; 600], 600u32, vec![0u16; 4096], 8192u32);
            let e = RegEnumValueW(k, i, Some(PWSTR(n.as_mut_ptr())), &mut nl, None, None, Some(d.as_mut_ptr() as _), Some(&mut dl));
            if e == ERROR_MORE_DATA { continue }
            if e.is_err() { break }
            let key = String::from_utf16_lossy(&n[..nl as usize]);
            let cmd = full(String::from_utf16_lossy(&d[..dl as usize / 2]).trim_end_matches('\0'));
            let path = exe(&cmd);
            let path = real(&cmd, &path).unwrap_or(path);
            if path.is_empty() || key.is_empty() { continue }
            out.push(Boot { name: crate::task::title(&path).unwrap_or_else(|| key.clone()), on: on(all, list, &key), path, all, key, list });
        }
        let _ = RegCloseKey(k);
    }
}
pub fn list() -> Vec<Boot> {
    let mut v = vec![];
    run(false, &format!("{AT}\\Run"), "Run", &mut v);
    run(true, &format!("{AT}\\Run"), "Run", &mut v);
    run(true, "Software\\WOW6432Node\\Microsoft\\Windows\\CurrentVersion\\Run", "Run32", &mut v);
    for (id, all) in [(FOLDERID_Startup, false), (FOLDERID_CommonStartup, true)] {
        for f in std::fs::read_dir(folder(&id)).into_iter().flatten().flatten() {
            let (p, key) = (f.path(), f.file_name().to_string_lossy().to_string());
            if key.eq_ignore_ascii_case("desktop.ini") { continue }
            v.push(Boot { name: p.file_stem().unwrap_or_default().to_string_lossy().into(), path: p.to_string_lossy().into(), on: on(all, "StartupFolder", &key), all, key, list: "StartupFolder" });
        }
    }
    v.sort_by_key(|b| b.name.to_lowercase());
    v
}
/// La fel cum o face Windows: programul ramane in lista, doar nu mai porneste.
pub fn set(b: &Boot, yes: bool) -> bool {
    let (p, k) = (wide(&format!("{AT}\\Explorer\\StartupApproved\\{}", b.list)), wide(&b.key));
    let mut v = [0u8; 12];
    v[0] = if yes { 2 } else { 3 };
    unsafe {
        if !yes { let t = GetSystemTimeAsFileTime(); v[4..8].copy_from_slice(&t.dwLowDateTime.to_le_bytes()); v[8..].copy_from_slice(&t.dwHighDateTime.to_le_bytes()) }
        RegSetKeyValueW(root(b.all), PCWSTR(p.as_ptr()), PCWSTR(k.as_ptr()), REG_BINARY.0, Some(v.as_ptr() as _), 12).is_ok()
    }
}

#[cfg(test)]
mod tests {
    #[test] fn finds_what_an_updater_starts() {
        let d = std::env::temp_dir().join(format!("abur-test-{}", std::process::id()));
        for a in ["app-1", "app-2"] { std::fs::create_dir_all(d.join(a)).unwrap(); std::fs::write(d.join(a).join("X y.exe"), "").unwrap(); std::thread::sleep(std::time::Duration::from_millis(30)) }
        let up = d.join("Update.exe").to_string_lossy().to_string();
        let got = [super::real(&format!("\"{up}\" --processStart \"X y.exe\" --process-start-args \"-a\""), &up), super::real(&format!("\"{up}\" --processStart no.exe"), &up), super::real(&format!("\"{up}\" -silent"), &up)];
        let want = d.join("app-2").join("X y.exe").to_string_lossy().to_string();
        std::fs::remove_dir_all(&d).unwrap();
        assert_eq!(got, [Some(want), None, None]);
    }
    #[test] fn finds_the_program() {
        for (s, e) in [("\"C:\\A b\\x.exe\" -silent", "C:\\A b\\x.exe"), ("C:\\A b\\x.EXE --hidden", "C:\\A b\\x.EXE"), (" C:\\x y.cmd", "C:\\x y.cmd"), ("", "")] { assert_eq!(super::exe(s), e) }
        assert!(super::full("%windir%\\x").ends_with("\\x") && !super::full("%windir%").contains('%'));
    }
}
