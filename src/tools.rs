//! Unelte: curatat fisiere temporare, cautat fisiere.
use crate::app::{post, Ui};
use crate::{opts, sys};
use std::os::windows::ffi::OsStringExt;
use std::path::{Path, PathBuf};
use std::sync::atomic::{AtomicU32, Ordering::*};
use std::time::{Duration, SystemTime};
use windows::core::PCWSTR;
use windows::Win32::Storage::FileSystem::*;
use windows::Win32::System::Threading::{GetCurrentThread, SetThreadPriority, THREAD_PRIORITY_BELOW_NORMAL};
use windows::Win32::UI::Shell::*;

fn bg(f: impl FnOnce() + Send + 'static) { std::thread::Builder::new().stack_size(512 << 10).spawn(f).ok(); }

/// Doar fisiere din %TEMP% neatinse de cel putin doua zile.
fn temp(dir: &Path, del: bool, depth: u32) -> u64 {
    let old = SystemTime::now() - Duration::from_secs(2 * 86400);
    let mut sum = 0;
    for e in std::fs::read_dir(dir).into_iter().flatten().flatten() {
        let Ok(m) = e.metadata() else { continue };
        if m.file_type().is_symlink() { continue }
        if m.is_dir() {
            if depth < 12 { sum += temp(&e.path(), del, depth + 1) }
        } else if m.modified().is_ok_and(|t| t < old) && m.created().is_ok_and(|t| t < old) && (!del || std::fs::remove_file(e.path()).is_ok()) { sum += m.len() }
    }
    sum
}
pub fn clean(del: bool) { bg(move || post(Ui::Temp(temp(&std::env::temp_dir(), del, 0), del))) }

/// Felul discului, asa cum il spune GetDriveTypeW.
const DRIVE_REMOVABLE: u32 = 2;
const DRIVE_FIXED: u32 = 3;
pub static GEN: AtomicU32 = AtomicU32::new(0);
/// Cauta direct pe disc, fara index tinut in memorie. O cautare noua o opreste pe cea veche.
pub fn find(q: String) {
    let my = GEN.fetch_add(1, SeqCst) + 1;
    bg(move || {
        std::thread::sleep(Duration::from_millis(140));
        let words: Vec<String> = q.to_lowercase().split_whitespace().map(String::from).collect();
        let mut out = vec![];
        let own = [&FOLDERID_Desktop, &FOLDERID_Downloads, &FOLDERID_Documents, &FOLDERID_Pictures, &FOLDERID_Videos, &FOLDERID_Music].map(sys::folder);
        for f in &own { walk(f, &words, &mut out, my, 0) }
        if GEN.load(SeqCst) != my { return }
        // restul discurilor: doar cand te-ai oprit din scris si mai e loc pentru rezultate
        let more = opts::on(opts::S::InDrives) && out.len() < MOST && q.chars().count() >= 3;
        post(Ui::Files(my, out.clone(), more));
        if !more { return }
        std::thread::sleep(Duration::from_millis(350));
        if GEN.load(SeqCst) != my { return }
        unsafe { let _ = SetThreadPriority(GetCurrentThread(), THREAD_PRIORITY_BELOW_NORMAL); }
        far(drives(), &own, &words, &mut out, my);
        if GEN.load(SeqCst) == my { post(Ui::Files(my, out, false)) }
    });
}
/// Cate fisiere ajung, cu totul.
const MOST: usize = 6;
/// Discurile din calculator; cele din retea si CD-urile raspund prea greu.
pub fn drives() -> Vec<PathBuf> {
    #[cfg(feature = "probe")]
    if let Some(p) = std::env::var_os("ABUR_DISCURI") { return std::env::split_paths(&p).collect() }
    let all = unsafe { GetLogicalDrives() };
    (0..26).filter(|i| all & 1 << i != 0).map(|i| format!("{}:\\", (b'A' + i as u8) as char)).filter(|d| matches!(unsafe { GetDriveTypeW(PCWSTR(sys::wide(d).as_ptr())) }, DRIVE_FIXED | DRIVE_REMOVABLE)).map(PathBuf::from).collect()
}
/// Ce e intr-un folder: numele cu litere mici (scrise in `low`, mereu acelasi loc), numele adevarat si daca e folder.
/// Windows le da in calupuri mari. Scurtaturile spre alte foldere nu se pun ca foldere, ca ne-ar plimba in cerc.
fn each(d: &Path, low: &mut String, mut f: impl FnMut(&str, &[u16], bool) -> bool) {
    let p = d.join("*");
    let s = p.to_string_lossy();
    // asa merg si caile lungi
    let w = sys::wide(&if s.as_bytes().get(1) == Some(&b':') { format!("\\\\?\\{s}") } else { s.into() });
    let mut x = WIN32_FIND_DATAW::default();
    unsafe {
        let Ok(h) = FindFirstFileExW(PCWSTR(w.as_ptr()), FindExInfoBasic, &mut x as *mut _ as _, FindExSearchNameMatch, None, FIND_FIRST_EX_LARGE_FETCH) else { return };
        loop {
            let n = &x.cFileName[..x.cFileName.iter().position(|c| *c == 0).unwrap_or(0)];
            if !matches!(n, [] | [46] | [46, 46]) {
                low.clear();
                for c in char::decode_utf16(n.iter().copied()).map(|c| c.unwrap_or('\u{FFFD}')) { if c.is_ascii() { low.push(c.to_ascii_lowercase()) } else { low.extend(c.to_lowercase()) } }
                let link = x.dwFileAttributes & FILE_ATTRIBUTE_REPARSE_POINT.0 != 0 && x.dwReserved0 & 0x2000_0000 != 0;
                if !f(low, n, x.dwFileAttributes & FILE_ATTRIBUTE_DIRECTORY.0 != 0 && !link) { break }
            }
            if FindNextFileW(h, &mut x).is_err() { break }
        }
        let _ = FindClose(h);
    }
}
/// Foldere in care nu ai pus tu nimic, sau in care sunt zeci de mii de bucati fara nume.
fn dull(name: &str, top: bool) -> bool {
    name.starts_with(['.', '$']) || matches!(name, "node_modules" | "target" | "__pycache__" | "appdata" | "system volume information") || top && matches!(name, "windows" | "windows.old" | "programdata" | "recovery" | "perflogs")
}
/// Pe toate discurile, de sus in jos: ce e mai la suprafata vine primul. Ce s-a gasit se arata pe loc.
fn far(tops: Vec<PathBuf>, own: &[PathBuf], words: &[String], out: &mut Vec<PathBuf>, my: u32) {
    let mut line: std::collections::VecDeque<(PathBuf, u32)> = tops.into_iter().map(|d| (d, 0)).collect();
    let (mut told, mut low) = (std::time::Instant::now(), String::new());
    while let Some((d, depth)) = line.pop_front() {
        let had = out.len();
        each(&d, &mut low, |n, name, dir| {
            if GEN.load(Relaxed) != my { return false }
            let hit = words.iter().all(|w| n.contains(w.as_str()));
            // calea se scrie doar pentru cele de care e nevoie, ca sunt milioane
            if !hit && !dir || dull(n, depth == 0) { return true }
            let p = d.join(std::ffi::OsString::from_wide(name));
            if hit && !out.contains(&p) { out.push(p.clone()) }
            // folderele tale au fost deja cautate
            if dir && depth < 12 && !own.contains(&p) { line.push_back((p, depth + 1)) }
            out.len() < MOST
        });
        if out.len() >= MOST || GEN.load(Relaxed) != my { return }
        if out.len() != had && told.elapsed() > Duration::from_millis(120) { told = std::time::Instant::now(); post(Ui::Files(my, out.clone(), true)) }
    }
}
fn walk(d: &Path, words: &[String], out: &mut Vec<PathBuf>, my: u32, depth: u32) {
    let (mut subs, mut low) = (vec![], String::new());
    each(d, &mut low, |n, name, dir| {
        if out.len() >= MOST || GEN.load(Relaxed) != my { return false }
        if n.starts_with(['.', '$']) || n == "desktop.ini" { return true }
        let p = || d.join(std::ffi::OsString::from_wide(name));
        if words.iter().all(|w| n.contains(w.as_str())) { out.push(p()) }
        if dir && !matches!(n, "node_modules" | "target" | "__pycache__") { subs.push(p()) }
        true
    });
    if depth < 5 && out.len() < MOST && GEN.load(Relaxed) == my { for s in subs { walk(&s, words, out, my, depth + 1) } }
}

#[cfg(test)]
mod tests {
    use super::*;
    #[test] fn drives_are_searched_from_the_top() {
        let d = std::env::temp_dir().join(format!("abur_discuri_{}", std::process::id()));
        let mk = |p: &str| { let p = d.join(p); std::fs::create_dir_all(p.parent().unwrap()).unwrap(); std::fs::write(p, "x").unwrap() };
        for p in ["Games/Deep/Deeper/needle deep.txt", "Needle top.txt", "Windows/needle system.txt", "Games/node_modules/needle junk.js", "Mine/needle mine.txt", "Games/Windows/needle game.txt"] { mk(p) }
        let (my, mut out) = (GEN.load(SeqCst), vec![]);
        far(vec![d.clone()], &[d.join("Mine")], &["needle".into(), "e".into()], &mut out, my);
        let v: Vec<String> = out.iter().map(|p| p.strip_prefix(&d).unwrap().to_string_lossy().replace('\\', "/")).collect();
        let _ = std::fs::remove_dir_all(&d);
        // cele de deasupra intai; fara Windows de pe disc, fara gunoi si fara folderul deja cautat
        assert_eq!(v, ["Needle top.txt", "Games/Windows/needle game.txt", "Games/Deep/Deeper/needle deep.txt"]);
    }
}
