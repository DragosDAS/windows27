//! Programele instalate: din registru (cele obisnuite) si din Microsoft Store, cat ocupa fiecare si cum se scot.
//! Nu stergem noi nimic: fiecare program e scos de dezinstalatorul lui, iar cele din Store de Windows.
use crate::{apps, lean, sys};
use std::path::{Path, PathBuf};
use std::time::{Duration, Instant};
use windows::core::*;
use windows::ApplicationModel::PackageSignatureKind;
use windows::Management::Deployment::PackageManager;
use windows::Win32::Foundation::*;
use windows::Win32::System::Com::*;
use windows::Win32::System::Registry::*;
use windows::Win32::System::Threading::*;
use windows::Win32::System::Time::FileTimeToSystemTime;
use windows::Win32::UI::Shell::*;
use windows::Win32::UI::WindowsAndMessaging::SW_SHOWNORMAL;

/// Comanda programului, pachetul MSI sau numele intreg din Store.
#[derive(Clone, PartialEq, Debug)]
enum How { Run(String), Msi(String), Store(String) }
#[derive(Clone, PartialEq, Debug)]
pub struct Prog {
    /// cheia din registru sau numele pachetului: nu se repeta
    pub key: String, pub name: String, pub by: String, /** pentru `apps::icon` */ pub icon: String,
    /// an, luna si zi intr-un numar; 0 cand nu se stie
    pub day: u32, /** 0: nu se stie, sau inca se masoara */ pub size: u64,
    /// driver sau bucata de care au nevoie alte programe
    pub part: bool,
    dir: String, how: How,
}
/// Ce afla fereastra pe rand, de pe alt fir.
pub enum Tell { List(Vec<Prog>), Size(String, u64), /** dezinstalatorul s-a inchis; textul spune ce n-a mers */ End(String, &'static str), /** nu mai e nimic de masurat */ Done }

const ROOT: &str = "Software\\Microsoft\\Windows\\CurrentVersion\\Uninstall";
const ROOTS: [(HKEY, REG_SAM_FLAGS, &str); 3] = [(HKEY_LOCAL_MACHINE, KEY_WOW64_64KEY, "64"), (HKEY_LOCAL_MACHINE, KEY_WOW64_32KEY, "32"), (HKEY_CURRENT_USER, KEY_WOW64_64KEY, "me")];
/// Fara ele Windows nu mai poate instala sau pazi nimic.
const KEEP: [&str; 4] = ["Microsoft.WindowsStore", "Microsoft.StorePurchaseApp", "Microsoft.DesktopAppInstaller", "Microsoft.SecHealthUI"];
/// Dupa cuvintele astea din nume se cunosc driverele si bucatile comune.
const PARTS: [&str; 21] = ["driver", "redistributable", "runtime", ".net ", "physx", "directx", "software development kit", "sdk", "targeting pack", "webview2", "gameinput", "clr types", "xna framework", "openal", "vulkan", "frameview", "compatibility fix", "update health", "services for", "xbox service", "vs_"];

/// O cheie deschisa; se inchide singura.
struct Key(HKEY);
impl Drop for Key { fn drop(&mut self) { unsafe { let _ = RegCloseKey(self.0); } } }
impl Key {
    fn open(root: HKEY, path: &str, how: REG_SAM_FLAGS) -> Option<Key> {
        let (p, mut k) = (sys::wide(path), HKEY::default());
        unsafe { RegOpenKeyExW(root, PCWSTR(p.as_ptr()), None, KEY_READ | how, &mut k) }.is_ok().then_some(Key(k))
    }
    fn names(&self) -> Vec<String> {
        (0..).map_while(|i| { let (mut b, mut n) = ([0u16; 256], 256u32); unsafe { RegEnumKeyExW(self.0, i, Some(PWSTR(b.as_mut_ptr())), &mut n, None, None, None, None) }.is_ok().then(|| String::from_utf16_lossy(&b[..n as usize])) }).collect()
    }
    fn text(&self, name: &str) -> String {
        let (n, mut b, mut z) = (sys::wide(name), vec![0u16; 2048], 4096u32);
        if unsafe { RegGetValueW(self.0, None, PCWSTR(n.as_ptr()), RRF_RT_REG_SZ, None, Some(b.as_mut_ptr() as _), Some(&mut z)) }.is_err() { return String::new() }
        String::from_utf16_lossy(&b[..b.iter().position(|c| *c == 0).unwrap_or(0)]).trim().to_string()
    }
    fn num(&self, name: &str) -> u32 {
        let (n, mut v, mut z) = (sys::wide(name), 0u32, 4u32);
        unsafe { let _ = RegGetValueW(self.0, None, PCWSTR(n.as_ptr()), RRF_RT_REG_DWORD, None, Some(&mut v as *mut _ as _), Some(&mut z)); }
        v
    }
    /// Cand a fost scrisa ultima oara.
    fn day(&self) -> u32 { let mut t = FILETIME::default(); if unsafe { RegQueryInfoKeyW(self.0, None, None, None, None, None, None, None, None, None, None, Some(&mut t)) }.is_err() { return 0 } day(t) }
}
fn day(t: FILETIME) -> u32 { let mut s = SYSTEMTIME::default(); if unsafe { FileTimeToSystemTime(&t, &mut s) }.is_err() { return 0 } s.wYear as u32 * 10000 + s.wMonth as u32 * 100 + s.wDay as u32 }
/// „2 Jan 2026”
pub fn date(d: u32) -> String { crate::files::MON.get((d / 100 % 100).wrapping_sub(1) as usize).map_or(String::new(), |m| format!("{} {m} {}", d % 100, d / 10000)) }
/// Scrisa de program, in felurite chipuri; o credem doar pe cea obisnuita.
fn dated(s: &str) -> Option<u32> { s.parse::<u32>().ok().filter(|d| s.len() == 8 && (19900101..21000101).contains(d) && (1..=12).contains(&(d / 100 % 100)) && (1..=31).contains(&(d % 100))) }

fn from_registry(root: HKEY, path: &str, view: REG_SAM_FLAGS, tag: &str) -> Vec<Prog> {
    let Some(k) = Key::open(root, path, view) else { return vec![] };
    k.names().into_iter().filter_map(|id| {
        let k = Key::open(k.0, &id, view)?;
        let (name, cmd) = (k.text("DisplayName"), k.text("UninstallString"));
        // bucatile unui program mai mare, actualizarile si ce nu se lasa scos
        if name.is_empty() || k.num("SystemComponent") == 1 || k.num("NoRemove") == 1 || !k.text("ParentKeyName").is_empty() || k.text("ReleaseType").contains("Update") { return None }
        let how = match guid(&cmd).filter(|_| cmd.to_ascii_lowercase().starts_with("msiexec")).or_else(|| (k.num("WindowsInstaller") == 1).then(|| guid(&id)).flatten()) { Some(g) => How::Msi(g), None if cmd.is_empty() => return None, None => How::Run(cmd) };
        let low = name.to_lowercase();
        let mut icon = picture(&k.text("DisplayIcon"));
        if let (false, How::Msi(g)) = (Path::new(&icon).is_file(), &how) { icon = Key::open(HKEY_LOCAL_MACHINE, &format!("SOFTWARE\\Classes\\Installer\\Products\\{}", packed(g)), view).map_or(String::new(), |k| picture(&k.text("ProductIcon"))) }
        if !Path::new(&icon).is_file() { icon.clear() }
        Some(Prog { icon, by: k.text("Publisher"), day: dated(&k.text("InstallDate")).unwrap_or_else(|| k.day()), size: k.num("EstimatedSize") as u64 * 1024, part: PARTS.iter().any(|p| low.contains(p)), dir: k.text("InstallLocation"), key: format!("{tag}\\{id}"), name, how })
    }).collect()
}
/// `{…}` dintr-un text, daca arata ca un cod de produs.
fn guid(s: &str) -> Option<String> { let a = s.find('{')?; s.get(a..a + 38).filter(|g| g.ends_with('}') && g[1..37].bytes().enumerate().all(|(i, c)| if matches!(i, 8 | 13 | 18 | 23) { c == b'-' } else { c.is_ascii_hexdigit() })).map(Into::into) }
/// Codul, asa cum il scrie Windows Installer in cheile lui: fiecare bucata de la coada la cap.
fn packed(g: &str) -> String {
    let h: Vec<char> = g.chars().filter(|c| c.is_ascii_hexdigit()).collect();
    let mut at = 0;
    [8, 4, 4, 2, 2, 2, 2, 2, 2, 2, 2].iter().flat_map(|n| { at += n; h[at - n..at].iter().rev() }).collect()
}
/// „"C:\…\a.exe",0” → calea fisierului.
fn picture(s: &str) -> String {
    let s = s.trim();
    if let Some(r) = s.strip_prefix('"') { return r.split('"').next().unwrap_or("").into() }
    match s.rsplit_once(',') { Some((a, n)) if n.trim().trim_start_matches('-').chars().all(|c| c.is_ascii_digit()) => a.trim().into(), _ => s.into() }
}
fn from_store() -> Vec<Prog> {
    sys::com();
    let go = || -> Result<Vec<Prog>> {
        let mut v = vec![];
        for p in PackageManager::new()?.FindPackagesByUserSecurityId(&HSTRING::new())? {
            let one = || -> Result<Option<Prog>> {
                let id = p.Id()?;
                if p.IsFramework()? || p.IsResourcePackage()? || p.SignatureKind()? == PackageSignatureKind::System || KEEP.iter().any(|k| id.Name().is_ok_and(|n| n == *k)) { return Ok(None) }
                // fara o intrare in Start e o bucata a altui program
                let e = p.GetAppListEntries()?;
                if e.Size()? == 0 { return Ok(None) }
                let (full, t) = (id.FullName()?.to_string(), p.InstalledDate().map_or(0, |d| d.UniversalTime as u64));
                Ok(Some(Prog { key: full.clone(), name: p.DisplayName()?.to_string(), by: p.PublisherDisplayName().map(|s| s.to_string()).unwrap_or_default(), icon: e.GetAt(0)?.AppUserModelId()?.to_string(), day: day(FILETIME { dwLowDateTime: t as u32, dwHighDateTime: (t >> 32) as u32 }), size: 0, part: false, dir: p.InstalledPath().map(|s| s.to_string()).unwrap_or_default(), how: How::Store(full) }))
            };
            if let Ok(Some(p)) = one() { if !p.name.is_empty() && !p.name.starts_with("ms-resource:") { v.push(p) } }
        }
        Ok(v)
    };
    go().unwrap_or_default()
}
/// Toate, dupa nume. Dureaza, deci se cheama de pe alt fir.
pub fn list() -> Vec<Prog> {
    let mut v: Vec<Prog> = vec![];
    // acelasi program scris de doua ori, cum fac unele pentru 32 si 64 de biti
    for p in ROOTS.iter().flat_map(|r| from_registry(r.0, ROOT, r.1, r.2)).chain(from_store()) { if !v.iter().any(|o| o.name == p.name && o.how == p.how) { v.push(p) } }
    v.sort_by_cached_key(|p| p.name.to_lowercase());
    v
}
/// Citeste lista, apoi, cu `deep`, masoara ce nu si-a spus marimea. `old`: cele masurate deja.
pub fn read(old: Vec<(String, u64)>, deep: bool, say: impl Fn(Tell)) {
    let mut v = list();
    for p in v.iter_mut().filter(|p| p.size == 0) { if let Some(o) = old.iter().find(|o| o.0 == p.key) { p.size = o.1 } }
    // fara iconita lui, o luam pe cea din Start
    if v.iter().any(|p| p.icon.is_empty()) {
        let all = apps::ask_list();
        // „Blender” si „Blender 5.2”, oricare din ele e cel scurt
        let near = |a: &str, b: &str| a.len() > 3 && b.strip_prefix(a).is_some_and(|r| r.starts_with(' '));
        for p in v.iter_mut().filter(|p| p.icon.is_empty()) { if let Some(a) = all.iter().find(|a| sys::same(&a.name, &p.name)).or_else(|| all.iter().find(|a| near(&a.name, &p.name) || near(&p.name, &a.name))) { p.icon = a.id.clone() } }
    }
    let rest: Vec<(String, PathBuf)> = v.iter().filter(|p| deep && p.size == 0).filter_map(|p| Some((p.key.clone(), own_folder(&p.dir)?))).collect();
    say(Tell::List(v));
    for (k, d) in rest { let n = weigh(&d); if n > 0 { say(Tell::Size(k, n)) } }
}
/// Folderul programului, doar daca e chiar al lui: unele scriu „C:\Program Files” sau „C:\”.
fn own_folder(s: &str) -> Option<PathBuf> {
    let mut p = PathBuf::from(s.trim_matches('"').trim_end_matches('\\'));
    if p.is_file() { p.pop(); }
    if !p.is_absolute() || p.components().count() < 4 && p.parent().is_none_or(|d| d.parent().is_none() && [&FOLDERID_ProgramFiles, &FOLDERID_ProgramFilesX86, &FOLDERID_ProgramData, &FOLDERID_Windows, &FOLDERID_UserProfiles].iter().any(|f| sys::same(&sys::folder(f).to_string_lossy(), &p.to_string_lossy()))) { return None }
    let low = p.to_string_lossy().to_lowercase();
    // acolo sta doar dezinstalatorul, nu programul
    if low.contains("\\installer") { return None }
    let inside = |f: &GUID| sys::folder(f).to_string_lossy().to_lowercase().starts_with(&low);
    (p.is_dir() && ![&FOLDERID_System, &FOLDERID_Desktop, &FOLDERID_LocalAppData, &FOLDERID_RoamingAppData, &FOLDERID_ProgramFilesCommon, &FOLDERID_ProgramFilesCommonX86].iter().any(|f| inside(f))).then_some(p)
}
/// Cat ocupa un folder. Trimiterile spre alte foldere nu se urmeaza.
fn weigh(d: &Path) -> u64 {
    let (mut todo, mut n) = (vec![d.to_path_buf()], 0);
    while let Some(d) = todo.pop() {
        for e in std::fs::read_dir(d).into_iter().flatten().flatten() {
            let Ok(t) = e.file_type() else { continue };
            if t.is_dir() { todo.push(e.path()) } else if t.is_file() { n += e.metadata().map_or(0, |m| m.len()) }
        }
    }
    n
}

// ---------- scosul ----------
/// Programul si ce urmeaza dupa el. Fara ghilimele, calea se termina la primul `.exe` care chiar exista.
fn split(s: &str) -> Option<(String, String)> {
    let s = s.trim();
    if let Some(r) = s.strip_prefix('"') { let (a, b) = r.split_once('"')?; return Some((a.into(), b.trim().into())) }
    let low = s.to_ascii_lowercase();
    let ends: Vec<usize> = low.match_indices(".exe").map(|m| m.0 + 4).filter(|e| s[*e..].chars().next().is_none_or(|c| c.is_whitespace())).collect();
    let e = ends.iter().find(|e| Path::new(&s[..**e]).is_file()).or(ends.first()).copied().unwrap_or_else(|| s.find(' ').unwrap_or(s.len()));
    Some((s[..e].into(), s[e..].trim().into()))
}
fn alive(key: &str) -> bool { key.split_once('\\').and_then(|(t, id)| ROOTS.iter().find(|r| r.2 == t).map(|r| Key::open(r.0, &format!("{ROOT}\\{id}"), r.1).is_some())).unwrap_or(false) }
/// Porneste dezinstalatorul si asteapta sa se vada ca programul a plecat. `own`: fereastra peste care apare intrebarea Windows.
pub fn remove(p: Prog, own: isize, say: impl Fn(Tell)) {
    let (exe, args) = match &p.how {
        How::Store(full) => { let ok = lean::remove(full); return say(Tell::End(p.key.clone(), if ok { "" } else { "Windows didn't let it go." })) }
        How::Msi(g) => (sys::folder(&FOLDERID_System).join("msiexec.exe").to_string_lossy().into_owned(), format!("/x{g}")),
        How::Run(c) => match split(c) { Some(x) => x, None => return say(Tell::End(p.key.clone(), "Its uninstaller is missing.")) },
    };
    let h = match launch(&exe, &args, own) { Ok(h) => h, Err(e) => return say(Tell::End(p.key.clone(), if e.code() == ERROR_CANCELLED.to_hresult() { "" } else { "Its uninstaller is missing." })) };
    // multi dezinstalatori pornesc o copie a lor si se inchid pe loc, deci ne uitam dupa cheie, nu dupa proces
    let (since, mut told, mut left) = (Instant::now(), false, 90);
    while alive(&p.key) && since.elapsed() < Duration::from_secs(1200) && left > 0 {
        let over = h.is_invalid() || unsafe { WaitForSingleObject(h, 2000) } == WAIT_OBJECT_0;
        // s-a inchis si programul e tot aici: ori lucreaza copia lui, ori te-ai razgandit; trei minute ajung
        if over { left -= 1; std::thread::sleep(Duration::from_secs(2)) }
        // unii, ca Steam, raman deschisi; randul nu poate astepta dupa ei
        if !told && (over || since.elapsed() > Duration::from_secs(90)) { told = true; if alive(&p.key) { say(Tell::End(p.key.clone(), "")) } }
    }
    unsafe { let _ = CloseHandle(h); }
    say(Tell::End(p.key.clone(), ""));
}
fn launch(exe: &str, args: &str, own: isize) -> Result<HANDLE> {
    // nu din folderul lui: cat ar sta cineva in el, n-ar putea fi sters
    let dir = sys::folder(&FOLDERID_System).to_string_lossy().into_owned();
    let (e, a, d) = (sys::wide(exe), sys::wide(args), sys::wide(&dir));
    unsafe {
        let _ = CoInitializeEx(None, COINIT_APARTMENTTHREADED);
        let mut i = SHELLEXECUTEINFOW { cbSize: size_of::<SHELLEXECUTEINFOW>() as u32, fMask: SEE_MASK_NOCLOSEPROCESS | SEE_MASK_NOASYNC | SEE_MASK_FLAG_NO_UI, hwnd: HWND(own as _), lpFile: PCWSTR(e.as_ptr()), lpParameters: PCWSTR(a.as_ptr()), nShow: SW_SHOWNORMAL.0, ..Default::default() };
        if !dir.is_empty() { i.lpDirectory = PCWSTR(d.as_ptr()) }
        ShellExecuteExW(&mut i)?;
        Ok(i.hProcess)
    }
}

/// Niciun test nu porneste vreun dezinstalator si nu scoate nimic.
#[cfg(test)]
mod tests {
    use super::*;
    #[test] fn commands_are_cut_right() {
        let v = |s: &str| split(s).unwrap();
        let s = |a: &str, b: &str| (a.to_string(), b.to_string());
        assert_eq!(v(r#""C:\Program Files\Git\unins000.exe" /LOG"#), s(r"C:\Program Files\Git\unins000.exe", "/LOG"));
        assert_eq!(v(r#""C:\a b\steam.exe" steam://uninstall/730"#), s(r"C:\a b\steam.exe", "steam://uninstall/730"));
        assert_eq!(v(r"C:\Program Files\OBS\uninstall.exe"), s(r"C:\Program Files\OBS\uninstall.exe", ""));
        assert_eq!(v(r"C:\Windows\System32\rundll32.exe a.dll,Go b.exe"), s(r"C:\Windows\System32\rundll32.exe", "a.dll,Go b.exe"));
        assert_eq!(v(r#"rundll32 "a.dll",Go"#), s("rundll32", r#""a.dll",Go"#));
        // un folder cu „.exe” in nume: conteaza fisierul care exista
        let d = std::env::temp_dir().join("abur-test-prog.exe d");
        std::fs::create_dir_all(&d).unwrap();
        let f = d.join("un.exe"); std::fs::write(&f, "").unwrap();
        assert_eq!(v(&format!("{} /S", f.display())), (f.to_string_lossy().into_owned(), "/S".into()));
        let _ = std::fs::remove_file(&f); let _ = std::fs::remove_dir(&d);
    }
    #[test] fn small_things() {
        let g = "{1D8E6291-B0D5-35EC-8441-6616F567A0F7}";
        assert_eq!(guid(&format!("MsiExec.exe /I{g}")).as_deref(), Some(g));
        assert_eq!(guid("{ă scurt}"), None);
        assert_eq!(packed(g), "1926E8D15D0BCE53481466615F760A7F");
        for (a, b) in [(r#""C:\a b\q.exe",0"#, r"C:\a b\q.exe"), (r"C:\a, b\q.exe,-101", r"C:\a, b\q.exe"), (r"C:\a\q.ico", r"C:\a\q.ico"), ("", "")] { assert_eq!(picture(a), b) }
        assert_eq!((dated("20260312"), dated("3/12/2026"), dated("20261399")), (Some(20260312), None, None));
        for s in ["", "C:\\", "C:\\Program Files", "C:\\Program Files (x86)\\", "C:\\Windows", "C:\\Windows\\System32", "C:\\Users", "relativ", "C:\\nu-exista\\deloc"] { assert_eq!(own_folder(s), None, "{s}") }
    }
    /// Citit dintr-o cheie a testului, cu programe inventate.
    #[test] fn reads_a_made_up_list() {
        const K: &str = "Software\\Abur-test-prog";
        let set = |id: &str, v: &[(&str, &str)], n: &[(&str, u32)]| unsafe {
            let k = sys::wide(&format!("{K}\\{id}"));
            for (a, b) in v { let (a, b) = (sys::wide(a), sys::wide(b)); RegSetKeyValueW(HKEY_CURRENT_USER, PCWSTR(k.as_ptr()), PCWSTR(a.as_ptr()), REG_SZ.0, Some(b.as_ptr() as _), b.len() as u32 * 2).ok().unwrap() }
            for (a, b) in n { let a = sys::wide(a); RegSetKeyValueW(HKEY_CURRENT_USER, PCWSTR(k.as_ptr()), PCWSTR(a.as_ptr()), REG_DWORD.0, Some(b as *const _ as _), 4).ok().unwrap() }
        };
        set("unu", &[("DisplayName", "Unu"), ("UninstallString", "\"C:\\unu\\un.exe\" /x"), ("Publisher", "Noi"), ("InstallDate", "20260102")], &[("EstimatedSize", 2048)]);
        set("{1D8E6291-B0D5-35EC-8441-6616F567A0F7}", &[("DisplayName", "Doi Runtime"), ("UninstallString", "MsiExec.exe /I{1D8E6291-B0D5-35EC-8441-6616F567A0F7}")], &[("WindowsInstaller", 1)]);
        set("ascuns", &[("DisplayName", "Trei"), ("UninstallString", "x.exe")], &[("SystemComponent", 1)]);
        set("fix", &[("DisplayName", "Patru"), ("UninstallString", "x.exe")], &[("NoRemove", 1)]);
        set("bucata", &[("DisplayName", "Cinci"), ("UninstallString", "x.exe"), ("ParentKeyName", "unu")], &[]);
        set("fara", &[("DisplayName", "Sase")], &[]);
        let v = from_registry(HKEY_CURRENT_USER, K, KEY_WOW64_64KEY, "me");
        unsafe { let _ = RegDeleteTreeW(HKEY_CURRENT_USER, w!("Software\\Abur-test-prog")); }
        assert_eq!(v.iter().map(|p| (p.name.as_str(), p.part)).collect::<Vec<_>>().len(), 2);
        let (u, d) = (v.iter().find(|p| p.name == "Unu").unwrap(), v.iter().find(|p| p.part).unwrap());
        assert_eq!((u.size, u.day, u.by.as_str(), u.key.as_str()), (2 << 20, 20260102, "Noi", "me\\unu"));
        assert_eq!(d.how, How::Msi("{1D8E6291-B0D5-35EC-8441-6616F567A0F7}".into()));
        assert!(d.day > 20260101);
    }
    #[test] fn the_real_list_makes_sense() {
        let v = list();
        for (i, p) in v.iter().enumerate() { assert!(!p.name.is_empty() && v[..i].iter().all(|o| o.key != p.key), "{}", p.key) }
        assert!(v.iter().filter(|p| !matches!(p.how, How::Store(_))).all(|p| alive(&p.key)));
        assert!(!alive("me\\nu-exista-deloc") && !alive("fara"));
    }
}
