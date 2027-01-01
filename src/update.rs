//! Versiunile noi: intrebam GitHub daca a aparut una si, doar daca vrei, o luam si o punem in locul celei de acum.
//! Versiunea veche ramane pornita pana cand cea noua chiar merge; daca nu merge, se intoarce singura.
use crate::{net, sys};
use serde_json::Value;
use std::path::{Path, PathBuf};
use std::sync::atomic::{AtomicIsize, Ordering::SeqCst};
use std::time::Duration;
use windows::core::*;
use windows::Win32::Foundation::*;
use windows::Win32::Security::Cryptography::{BCryptHash, BCRYPT_SHA256_ALG_HANDLE};
use windows::Win32::System::Threading::*;

pub const HOME: &str = "https://github.com/DragosDAS/windows27/";
/// Cea noua a pornit si asteapta sa plece cea veche / e pe ecran de cateva secunde.
const CAME: PCWSTR = w!("Abur.schimb");
const DONE: PCWSTR = w!("Abur.gata");
const MAIN: PCWSTR = w!("Abur.unic");

#[derive(Clone, PartialEq, Debug)]
pub struct New { pub ver: String, url: String, pub size: usize, sha: String }

pub fn ver() -> String {
    #[cfg(feature = "probe")]
    if let Ok(v) = std::env::var("ABUR_VERSIUNE") { return v }
    env!("CARGO_PKG_VERSION").into()
}
/// Pentru pozele din README.
#[cfg(feature = "probe")]
pub fn sample() -> New { New { ver: "0.3.0".into(), url: String::new(), size: 1_400_000, sha: String::new() } }
pub fn page(v: &str) -> String { format!("{HOME}releases/tag/v{v}") }
fn nums(v: &str) -> Option<Vec<u32>> { v.trim().trim_start_matches('v').split('.').map(|x| x.parse().ok()).collect::<Option<Vec<u32>>>().filter(|v| v.len() == 3) }
pub fn newer(v: &str, than: &str) -> bool { matches!((nums(v), nums(than)), (Some(a), Some(b)) if a > b) }
/// Din raspunsul GitHub: doar un Abur.exe din depozitul nostru, cu amprenta lui.
fn read(j: &Value) -> Option<New> {
    let a = j["assets"].as_array()?.iter().find(|a| a["name"] == "Abur.exe")?;
    let n = New {
        ver: j["tag_name"].as_str()?.trim_start_matches('v').into(), url: a["browser_download_url"].as_str()?.into(),
        size: a["size"].as_u64()? as usize, sha: a["digest"].as_str()?.strip_prefix("sha256:")?.to_lowercase(),
    };
    (nums(&n.ver).is_some() && n.url.starts_with(HOME) && n.sha.len() == 64 && (100_000..64 << 20).contains(&n.size)).then_some(n)
}
/// Err: n-am putut intreba. Ok(None): o ai deja pe cea mai noua.
pub fn check() -> std::result::Result<Option<New>, ()> {
    let b = net::get("api.github.com", "/repos/DragosDAS/windows27/releases/latest").ok_or(())?;
    let j: Value = serde_json::from_slice(&b).map_err(|_| ())?;
    Ok(read(&j).filter(|n| newer(&n.ver, &ver())))
}
fn sha(b: &[u8]) -> String {
    let mut h = [0u8; 32];
    if unsafe { BCryptHash(BCRYPT_SHA256_ALG_HANDLE, None, b, &mut h) }.is_err() { return String::new() }
    h.iter().map(|x| format!("{x:02x}")).collect()
}

fn alive(n: PCWSTR) -> bool { unsafe { OpenMutexW(SYNCHRONIZATION_SYNCHRONIZE, false, n).map(|h| { let _ = CloseHandle(h); }).is_ok() } }
fn mark(n: PCWSTR) -> isize { unsafe { CreateMutexW(None, false, n).map_or(0, |h| h.0 as isize) } }
/// Semnul `CAME` al nostru, cat timp preluam.
static HELD: AtomicIsize = AtomicIsize::new(0);
fn exe() -> PathBuf { std::env::current_exe().unwrap_or_default() }
/// Un fisier folosit se poate redenumi, nu si sterge: cel vechi poate tine inca o fereastra de fisiere deschisa.
fn clear(p: &Path) -> bool {
    if !p.exists() || std::fs::remove_file(p).is_ok() { return true }
    (1..50).map(|i| p.with_extension(format!("old{i}"))).find(|q| !q.exists()).is_some_and(|q| std::fs::rename(p, q).is_ok())
}
/// Ce a ramas de la schimbarile trecute.
pub fn tidy() {
    let me = exe();
    for x in ["old", "new", "bad"].into_iter().map(String::from).chain((1..50).map(|i| format!("old{i}"))) { let p = me.with_extension(x); if p.exists() { let _ = std::fs::remove_file(p); } }
}
fn put(me: &Path, b: &[u8]) -> bool {
    let (new, old) = (me.with_extension("new"), me.with_extension("old"));
    if !clear(&old) || std::fs::write(&new, b).is_err() { return false }
    if std::fs::rename(me, &old).is_err() { let _ = std::fs::remove_file(&new); return false }
    if std::fs::rename(&new, me).is_err() { let _ = std::fs::rename(&old, me); return false }
    true
}
fn back(me: &Path) -> bool {
    let (bad, old) = (me.with_extension("bad"), me.with_extension("old"));
    old.exists() && clear(&bad) && std::fs::rename(me, &bad).is_ok() && (std::fs::rename(&old, me).is_ok() || { let _ = std::fs::rename(&bad, me); false })
}
pub enum Step { /** cat a venit, in octeti */ Got(usize), Start }
/// Descarca, verifica, pune in loc si porneste. Cand se intoarce cu bine, cea noua merge deja si asteapta sa plecam.
pub fn install(n: &New, tell: impl Fn(Step)) -> std::result::Result<(), &'static str> {
    let (host, path) = n.url.trim_start_matches("https://").split_once('/').ok_or("The download address looks wrong.")?;
    let b = net::pull(host, &format!("/{path}"), n.size + 1, |k| tell(Step::Got(k))).ok_or("The download stopped. Check your internet.")?;
    if b.len() < n.size { return Err("The download stopped. Check your internet.") }
    if b.len() != n.size || !b.starts_with(b"MZ") || sha(&b) != n.sha { return Err("The file arrived damaged. Nothing was changed.") }
    tell(Step::Start);
    let me = exe();
    if !put(&me, &b) { return Err("Abur can't write in its own folder.") }
    drop(b);
    let no = "The new version didn't start. Nothing was changed.";
    let Ok(mut c) = sys::me(&["--nou".into(), std::process::id().to_string()]).spawn() else { back(&me); return Err(no) };
    // un antivirus o poate tine pe loc cat o verifica
    for _ in 0..900 {
        if alive(CAME) { return Ok(()) }
        if !matches!(c.try_wait(), Ok(None)) { break }
        std::thread::sleep(Duration::from_millis(100));
    }
    let _ = c.kill();
    let _ = c.wait();
    back(&me);
    Err(no)
}
/// Versiunea noua, la pornire: asteapta sa plece cea veche.
pub fn take_over(a: &[String]) {
    if a.len() != 3 || a[1] != "--nou" { return }
    #[cfg(feature = "probe")]
    if std::env::var_os("ABUR_STRICAT").is_some_and(|x| x == "1") { std::process::exit(3) }
    HELD.store(mark(CAME), SeqCst);
    #[cfg(feature = "probe")]
    if let Ok(v) = std::env::var("ABUR_VERSIUNE_NOUA") { unsafe { std::env::set_var("ABUR_VERSIUNE", v) } }
    unsafe { if let Ok(p) = OpenProcess(PROCESS_SYNCHRONIZE, false, a[2].parse().unwrap_or(0)) { WaitForSingleObject(p, 20_000); let _ = CloseHandle(p); } }
    #[cfg(feature = "probe")]
    if std::env::var_os("ABUR_STRICAT").is_some_and(|x| x == "2") { std::process::exit(3) }
}
/// E pe ecran de cateva secunde: paznicul celei vechi poate pleca, iar semnul ramane liber pentru data viitoare.
pub fn settled() {
    let h = HELD.swap(0, SeqCst);
    if h != 0 { mark(DONE); unsafe { let _ = CloseHandle(HANDLE(h as _)); } }
}
/// Paznicul celei vechi: a preluat-o cea noua? Daca a cazut la pornire, o pune la loc pe cea veche.
pub fn handed() -> bool {
    if !alive(CAME) { return false }
    for _ in 0..240 {
        if alive(DONE) { return true }
        if !alive(CAME) {
            let ok = back(&exe());
            sys::restore();
            if ok && !alive(MAIN) { let _ = sys::me(&[]).spawn(); }
            return true;
        }
        std::thread::sleep(Duration::from_millis(125));
    }
    true
}

#[cfg(test)]
mod tests {
    use super::*;
    #[test] fn compares_versions() {
        assert!(newer("v0.3.0", "0.2.9") && newer("0.10.0", "0.9.9") && newer("1.0.0", "0.99.99"));
        assert!(!newer("0.2.0", "0.2.0") && !newer("0.1.9", "0.2.0") && !newer("maine", "0.2.0") && !newer("0.3", "0.2.0"));
    }
    #[test] fn reads_only_our_file() {
        let j = |u: &str, d: &str| serde_json::json!({"tag_name": "v9.1.0", "assets": [{"name": "alt.zip"}, {"name": "Abur.exe", "size": 1383936, "browser_download_url": u, "digest": d}]});
        let (u, d) = (format!("{HOME}releases/download/v9.1.0/Abur.exe"), format!("sha256:{}", "A".repeat(64)));
        assert_eq!(read(&j(&u, &d)).unwrap(), New { ver: "9.1.0".into(), url: u.clone(), size: 1383936, sha: "a".repeat(64) });
        assert!(read(&j("https://example.com/Abur.exe", &d)).is_none() && read(&j(&u, "")).is_none() && read(&j(&u, "sha256:12")).is_none());
        assert!(read(&serde_json::json!({"message": "Not Found"})).is_none());
    }
    #[test] fn hashes() { assert_eq!(sha(b"abc"), "ba7816bf8f01cfea414140de5dae2223b00361a396177a9cb410ff61f20015ad") }
    #[test] fn swaps_and_comes_back() {
        let d = std::env::temp_dir().join(format!("abur_schimb_{}", std::process::id()));
        std::fs::create_dir_all(&d).unwrap();
        let (me, r) = (d.join("Abur.exe"), |p: &Path| std::fs::read_to_string(p).unwrap_or_default());
        std::fs::write(&me, "veche").unwrap();
        assert!(put(&me, b"noua") && r(&me) == "noua" && r(&me.with_extension("old")) == "veche" && !me.with_extension("new").exists());
        assert!(back(&me) && r(&me) == "veche" && !me.with_extension("old").exists());
        // fara cea veche alaturi nu strica nimic
        assert!(!back(&me) && r(&me) == "veche");
        std::fs::remove_dir_all(&d).unwrap();
    }
}
