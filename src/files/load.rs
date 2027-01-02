//! Tot ce dureaza: citit foldere, iconite, miniaturi, cautare. Ruleaza pe fire separate, ca fereastra sa nu astepte niciodata.
use super::{ask, bin, places, post, reel, work};
use crate::{apps, gfx::Pix, sys};
use std::collections::{HashSet, VecDeque};
use std::os::windows::fs::MetadataExt;
use std::path::{Path, PathBuf};
use std::sync::atomic::{AtomicU32, Ordering::*};
use std::sync::{Condvar, Mutex};
use windows::core::*;
use windows::Win32::Foundation::*;
use windows::Win32::Graphics::Gdi::DeleteObject;
use windows::Win32::Storage::EnhancedStorage::*;
use windows::Win32::Storage::FileSystem::*;
use windows::Win32::System::Threading::*;
use windows::Win32::UI::Shell::*;

#[derive(Clone, Default)]
pub struct Ent {
    pub path: PathBuf, pub name: String, pub dir: bool, pub size: u64,
    /// FILETIME, ora locala
    pub time: u64, pub attr: u32,
    /// la cautare: folderul in care e
    pub sub: String,
    /// la discuri: (liber, total)
    pub disk: Option<(u64, u64)>,
    /// in Cos: calea de dinainte de stergere; `sub` e folderul ei, pe scurt
    pub was: PathBuf,
}
impl Ent {
    /// E doar in cloud: fisierul se descarca abia cand il deschizi.
    pub fn away(&self) -> bool { self.attr & AWAY != 0 }
}
/// Offline, sau adus la deschidere ori la citire.
const AWAY: u32 = FILE_ATTRIBUTE_OFFLINE.0 | FILE_ATTRIBUTE_RECALL_ON_OPEN.0 | FILE_ATTRIBUTE_RECALL_ON_DATA_ACCESS.0;
#[derive(Clone, Default)]
pub struct Disk { pub root: PathBuf, pub name: String, pub free: u64, pub all: u64 }
#[derive(Clone, Default)]
pub struct Info { pub rows: Vec<(&'static str, String)>, pub pic: Option<Pix> }
pub enum Msg {
    List(u32, std::result::Result<Vec<Ent>, String>), Found(u32, Vec<Ent>, bool), Icon(String, u32, Option<Pix>), Thumb(PathBuf, u64, Option<Pix>, u64),
    Count(PathBuf, u32), Info(PathBuf, Info), Disks(Vec<Disk>, Vec<(PathBuf, String)>), Done(work::Out), Changed(u32), /** fisierul ales in Explorer, aflat dupa ce am deschis folderul */ Pick(PathBuf), /** s-a schimbat Cosul; are ceva in el? */ Bin(bool), Go(PathBuf), /** pentru previzualizare: la care cerere raspunde */ Peek(u32, super::peek::Show), Online(u32, HashSet<PathBuf>), /** cat ocupa un folder: care cerere, folderul, ora lui, octeti, gata */ Sum(u32, PathBuf, u64, u64, bool),
    /** o clipa din clipul de sub mouse; fara ea: nu mai lucreaza nimic */ Reel(u32, Option<reel::Shot>), Job(std::sync::Arc<work::Live>), Ask(ask::Quiz, std::sync::mpsc::Sender<ask::Reply>),
}
pub enum Job { Icon(String, PathBuf, u32), Thumb(PathBuf, u64, u32, (u32, u32)), Info(PathBuf, u32, (u32, u32)), Count(PathBuf) }

/// Lista veche nu mai intereseaza pe nimeni dupa ce ai schimbat folderul.
pub static GEN: AtomicU32 = AtomicU32::new(0);
pub static SEEK: AtomicU32 = AtomicU32::new(0);
static TALLY: AtomicU32 = AtomicU32::new(0);
static JOBS: Mutex<VecDeque<Job>> = Mutex::new(VecDeque::new());
static BELL: Condvar = Condvar::new();

pub fn bg(f: impl FnOnce() + Send + 'static) { let _ = std::thread::Builder::new().stack_size(1 << 20).spawn(f); }
/// Fir cu COM pornit, cum cer functiile din shell.
pub fn shell(f: impl FnOnce() + Send + 'static) {
    bg(move || unsafe { let _ = windows::Win32::System::Ole::OleInitialize(None); f(); windows::Win32::System::Ole::OleUninitialize(); })
}
/// Cate lucruri se vad intr-un folder.
pub fn inside(p: &Path) -> std::io::Result<usize> { let see = hidden_shown(); Ok(std::fs::read_dir(p)?.flatten().filter(|e| e.metadata().is_ok_and(|m| seen(m.file_attributes(), see))).count()) }
/// Fir cu COM liber, pentru ce raspunde de pe firele lui: redarea, paginile de PDF.
pub fn free(f: impl FnOnce() + Send + 'static) {
    use windows::Win32::System::Com::*;
    bg(move || unsafe { let _ = CoInitializeEx(None, COINIT_MULTITHREADED); f(); CoUninitialize(); })
}
pub fn start() {
    for _ in 0..3 {
        shell(|| loop {
            let j = { let mut q = JOBS.lock().unwrap(); loop { if let Some(j) = q.pop_front() { break j } q = BELL.wait(q).unwrap() } };
            toil(j);
        });
    }
}
/// Ce se vede acum trece in fata a ce s-a cerut mai devreme.
pub fn ask(v: Vec<Job>) { if v.is_empty() { return } let mut q = JOBS.lock().unwrap(); for j in v.into_iter().rev() { q.push_front(j) } BELL.notify_all(); }
/// La schimbarea folderului; iconitele raman, ca sunt aceleasi peste tot.
pub fn forget() { JOBS.lock().unwrap().retain(|j| matches!(j, Job::Icon(..))) }

pub fn hidden_shown() -> (bool, bool) {
    use windows::Win32::System::Registry::*;
    let get = |n: PCWSTR| unsafe { let (mut v, mut z) = (0u32, 4u32); let _ = RegGetValueW(HKEY_CURRENT_USER, w!("Software\\Microsoft\\Windows\\CurrentVersion\\Explorer\\Advanced"), n, RRF_RT_REG_DWORD, None, Some(&mut v as *mut _ as _), Some(&mut z)); v };
    (get(w!("Hidden")) == 1, get(w!("ShowSuperHidden")) == 1)
}
/// Fisierele ascunse se vad sau nu, peste tot in Windows. Explorer afla si el.
pub fn hidden_set(on: bool) {
    use windows::Win32::System::Registry::*;
    let v: u32 = if on { 1 } else { 2 };
    unsafe {
        let _ = RegSetKeyValueW(HKEY_CURRENT_USER, w!("Software\\Microsoft\\Windows\\CurrentVersion\\Explorer\\Advanced"), w!("Hidden"), REG_DWORD.0, Some(&v as *const _ as _), 4);
        windows::Win32::UI::Shell::SHChangeNotify(windows::Win32::UI::Shell::SHCNE_ASSOCCHANGED, windows::Win32::UI::Shell::SHCNF_IDLIST, None, None);
    }
}
pub fn local(t: u64) -> u64 {
    use windows::Win32::System::Time::*;
    let f = FILETIME { dwLowDateTime: t as u32, dwHighDateTime: (t >> 32) as u32 };
    let (mut a, mut b, mut o) = (SYSTEMTIME::default(), SYSTEMTIME::default(), FILETIME::default());
    unsafe { if FileTimeToSystemTime(&f, &mut a).is_err() || SystemTimeToTzSpecificLocalTime(None, &a, &mut b).is_err() || SystemTimeToFileTime(&b, &mut o).is_err() { return 0 } }
    (o.dwHighDateTime as u64) << 32 | o.dwLowDateTime as u64
}
fn ent(path: PathBuf, name: String, m: &std::fs::Metadata) -> Ent {
    let a = m.file_attributes();
    let dir = a & FILE_ATTRIBUTE_DIRECTORY.0 != 0;
    Ent { path, name, dir, size: if dir { 0 } else { m.file_size() }, time: local(m.last_write_time()), attr: a, ..Default::default() }
}
fn seen(a: u32, (hid, sys): (bool, bool)) -> bool {
    let (h, s) = (a & FILE_ATTRIBUTE_HIDDEN.0 != 0, a & FILE_ATTRIBUTE_SYSTEM.0 != 0);
    !h || (if s { sys } else { hid })
}
pub fn read(d: &Path) -> std::result::Result<Vec<Ent>, String> {
    if d.as_os_str().is_empty() {
        return Ok(disks().into_iter().map(|d| Ent { name: d.name, path: d.root, dir: true, size: d.all, disk: Some((d.free, d.all)), ..Default::default() }).collect())
    }
    if bin::is(d) { return Ok(bin::read()) }
    if let Some(n) = places::server(d) { return places::shares(&n, false) }
    let see = hidden_shown();
    let it = std::fs::read_dir(d).map_err(|e| match e.raw_os_error() {
        Some(5) => "Windows won't let you open this folder.".to_string(),
        Some(2 | 3) => "This folder no longer exists.".into(),
        Some(21) => "The drive isn't ready.".into(),
        n => n.and_then(places::wrong).unwrap_or_else(|| format!("Can't open the folder ({e}).")),
    })?;
    Ok(it.flatten().filter_map(|e| { let m = e.metadata().ok()?; seen(m.file_attributes(), see).then(|| ent(e.path(), e.file_name().to_string_lossy().into(), &m)) }).collect())
}
/// Citeste folderul; daca termina repede, lista vine direct, fara sa clipeasca nimic.
pub fn list(d: PathBuf, quick: u64) -> (u32, Option<std::result::Result<Vec<Ent>, String>>) {
    let my = GEN.fetch_add(1, SeqCst) + 1;
    let (tx, rx) = std::sync::mpsc::sync_channel(0);
    bg(move || {
        let v = read(&d);
        let all: Vec<(PathBuf, u32)> = if !d.as_os_str().is_empty() && cloud(&d) { v.iter().flatten().map(|e| (e.path.clone(), e.attr)).collect() } else { vec![] };
        // nu mai asteapta nimeni: trimitem prin posta
        if let Err(std::sync::mpsc::SendError(v)) = tx.send(v) { if GEN.load(SeqCst) == my { post(Msg::List(my, v)) } }
        // Google Drive raspunde pe rand: lista nu asteapta dupa el
        if !all.is_empty() { let s = places::online(&all, || GEN.load(SeqCst) == my); if GEN.load(SeqCst) == my { post(Msg::Online(my, s)) } }
    });
    (my, rx.recv_timeout(std::time::Duration::from_millis(quick)).ok())
}
pub fn disks() -> Vec<Disk> {
    if crate::demo() { const G: u64 = 1 << 30; return [("Windows", 'C', 212, 931), ("Projects", 'D', 640, 1863), ("Media", 'E', 1200, 3726)].iter().map(|d| Disk { name: format!("{} ({}:)", d.0, d.1), root: format!("{}:\\", d.1).into(), free: d.2 * G, all: d.3 * G }).collect() }
    let mask = unsafe { GetLogicalDrives() };
    (0..26).filter(|i| mask >> i & 1 == 1).filter_map(|i| {
        let l = (b'A' + i) as char;
        let root = format!("{l}:\\");
        let w = sys::wide(&root);
        let (mut free, mut all, mut n) = (0, 0, [0u16; 64]);
        unsafe {
            GetDiskFreeSpaceExW(PCWSTR(w.as_ptr()), Some(&mut free), Some(&mut all), None).ok()?;
            let _ = GetVolumeInformationW(PCWSTR(w.as_ptr()), Some(&mut n), None, None, None, None);
        }
        let n = String::from_utf16_lossy(&n).trim_end_matches('\0').to_string();
        Some(Disk { name: if n.is_empty() || n == "Local Disk" { format!("{l}:") } else { format!("{n} ({l}:)") }, root: root.into(), free, all })
    }).collect()
}
pub fn find_disks() { bg(|| post(Msg::Disks(disks(), places::clouds()))) }

// ---------- cautare ----------
pub fn seek(roots: Vec<PathBuf>, q: &str) -> u32 {
    let my = SEEK.fetch_add(1, SeqCst) + 1;
    let words: Vec<String> = q.to_lowercase().split_whitespace().map(String::from).collect();
    bg(move || {
        std::thread::sleep(std::time::Duration::from_millis(120));
        if roots.iter().any(|r| bin::is(r)) {
            let v = bin::read().into_iter().filter(|e| { let l = e.name.to_lowercase(); words.iter().all(|w| l.contains(w.as_str())) }).collect();
            if SEEK.load(SeqCst) == my { post(Msg::Found(my, v, true)) }
            return;
        }
        let see = hidden_shown();
        // un server nu se citeste ca un folder: cautam in ce da el
        let roots: Vec<PathBuf> = roots.into_iter().flat_map(|r| match places::server(&r) { Some(n) => places::shares(&n, false).unwrap_or_default().into_iter().map(|e| e.path).collect(), None => vec![r] }).collect();
        let (mut left, mut out, mut last) = (3000usize, vec![], std::time::Instant::now());
        let mut queue: VecDeque<(PathBuf, usize)> = roots.iter().cloned().enumerate().map(|(i, r)| (r, i)).collect();
        while let Some((d, i)) = queue.pop_front() {
            for e in std::fs::read_dir(&d).into_iter().flatten().flatten() {
                if SEEK.load(Relaxed) != my { return }
                let Ok(m) = e.metadata() else { continue };
                if !seen(m.file_attributes(), see) { continue }
                let n = e.file_name().to_string_lossy().to_string();
                if n == "$RECYCLE.BIN" || n == "System Volume Information" { continue }
                let l = n.to_lowercase();
                let p = e.path();
                // scurtaturile catre alte foldere (junction) ne-ar putea invarti in cerc; cele din cloud au si ele marcajul, dar sunt foldere adevarate
                if m.is_dir() { queue.push_back((p.clone(), i)) }
                if words.iter().all(|w| l.contains(w.as_str())) {
                    let mut x = ent(p, n, &m);
                    x.sub = d.strip_prefix(&roots[i]).map(|s| s.to_string_lossy().to_string()).unwrap_or_default();
                    out.push(x);
                    left -= 1;
                    if left == 0 { queue.clear(); break }
                }
            }
            if last.elapsed().as_millis() > 160 && !out.is_empty() { post(Msg::Found(my, std::mem::take(&mut out), false)); last = std::time::Instant::now() }
        }
        if SEEK.load(SeqCst) == my { post(Msg::Found(my, out, true)) }
    });
    my
}

// ---------- cat ocupa un folder ----------
pub fn tally_off() { TALLY.fetch_add(1, SeqCst); }
/// Aduna tot ce e in foldere, incet, pe un singur fir, si se opreste cand ai ales altceva. Pe Google Drive nu: ar intreba de fiecare.
pub fn tally(v: Vec<(PathBuf, u64)>) -> u32 {
    let my = TALLY.fetch_add(1, SeqCst) + 1;
    bg(move || {
        unsafe { let _ = SetThreadPriority(GetCurrentThread(), THREAD_PRIORITY_LOWEST); }
        for (p, t) in v {
            let (mut sum, mut go, mut last) = (0u64, vec![p.clone()], std::time::Instant::now());
            while let Some(d) = go.pop() {
                for e in std::fs::read_dir(d).into_iter().flatten().flatten() {
                    if TALLY.load(Relaxed) != my { return }
                    let Ok(m) = e.metadata() else { continue };
                    // o scurtatura catre alt folder nu ocupa nimic aici
                    if m.is_dir() { if !m.is_symlink() { go.push(e.path()) } } else { sum += m.len() }
                }
                if last.elapsed().as_millis() > 200 { post(Msg::Sum(my, p.clone(), t, sum, false)); last = std::time::Instant::now() }
            }
            post(Msg::Sum(my, p, t, sum, true))
        }
    });
    my
}

// ---------- ce se schimba in folder ----------
struct Stop(HANDLE);
unsafe impl Send for Stop {}
unsafe impl Sync for Stop {}
impl Drop for Stop { fn drop(&mut self) { unsafe { let _ = CloseHandle(self.0); } } }
pub struct Watch(std::sync::Arc<Stop>);
impl Watch {
    pub fn new(d: &Path, my: u32) -> Option<Watch> { let d = d.to_path_buf(); Self::on(move || vec![d], move || Msg::Changed(my)) }
    /// Cosul e cate un folder pe fiecare disc; ii ajunge un singur paznic.
    pub fn bin() -> Option<Watch> { Self::on(bin::fixed, || Msg::Bin(bin::full())) }
    /// Mai sta cineva de paza? Nu, daca n-a avut la ce sa se uite.
    pub fn alive(&self) -> bool { std::sync::Arc::strong_count(&self.0) > 1 }
    /// Totul pe firul lui: un hard disk adormit se trezeste in cateva secunde, iar fereastra nu le asteapta.
    fn on(d: impl FnOnce() -> Vec<PathBuf> + Send + 'static, tell: impl Fn() -> Msg + Send + 'static) -> Option<Watch> {
        unsafe {
            let stop = std::sync::Arc::new(Stop(CreateEventW(None, true, false, None).ok()?));
            let own = stop.clone();
            bg(move || {
                let (s, t) = (own.0, std::time::Instant::now());
                #[cfg(feature = "probe")]
                if let Some(n) = std::env::var("ABUR_DOARME").ok().and_then(|n| n.parse().ok()) { std::thread::sleep(std::time::Duration::from_millis(n)) }
                let all = FILE_NOTIFY_CHANGE_FILE_NAME | FILE_NOTIFY_CHANGE_DIR_NAME | FILE_NOTIFY_CHANGE_SIZE | FILE_NOTIFY_CHANGE_LAST_WRITE | FILE_NOTIFY_CHANGE_ATTRIBUTES;
                let v: Vec<HANDLE> = [s].into_iter().chain(d().iter().filter_map(|d| { let w = sys::wide(&d.to_string_lossy()); FindFirstChangeNotificationW(PCWSTR(w.as_ptr()), false, all).ok() })).collect();
                // ce s-a schimbat cat s-a trezit discul
                if v.len() > 1 && t.elapsed().as_millis() > 50 && WaitForSingleObject(s, 0) != WAIT_OBJECT_0 { post(tell()) }
                while v.len() > 1 {
                    let n = WaitForMultipleObjects(&v, false, INFINITE).0 as usize;
                    if n == 0 || n >= v.len() { break }
                    // o copiere mare anunta de sute de ori; adunam
                    if WaitForSingleObject(s, 180) == WAIT_OBJECT_0 { break }
                    if FindNextChangeNotification(v[n]).is_err() { break }
                    post(tell());
                    if WaitForSingleObject(s, 250) == WAIT_OBJECT_0 { break }
                }
                for c in &v[1..] { let _ = FindCloseChangeNotification(*c); }
            });
            Some(Watch(stop))
        }
    }
}
impl Drop for Watch { fn drop(&mut self) { unsafe { let _ = SetEvent(self.0.0); } } }

// ---------- iconite si miniaturi ----------
pub fn ext(n: &str) -> String { n.rsplit_once('.').map_or(String::new(), |x| x.1.to_lowercase()) }
pub fn is_video(e: &str) -> bool { matches!(e, "mp4" | "mov" | "mkv" | "avi" | "webm" | "m4v" | "wmv" | "mts" | "m2ts" | "mpg" | "mpeg" | "3gp" | "flv") }
pub fn is_image(e: &str) -> bool { matches!(e, "jpg" | "jpeg" | "png" | "gif" | "bmp" | "webp" | "heic" | "heif" | "tif" | "tiff" | "jfif" | "avif" | "svg" | "psd" | "raw" | "cr2" | "nef" | "arw" | "dng") }
pub fn is_audio(e: &str) -> bool { matches!(e, "mp3" | "wav" | "flac" | "m4a" | "aac" | "ogg" | "opus" | "wma" | "aif" | "aiff") }
/// Numele pe romaneste al tipului de fisier.
pub fn kind(x: &Ent) -> String {
    if x.disk.is_some() { return "Drive".into() }
    if x.dir { return "Folder".into() }
    let e = ext(&x.name);
    let u = e.to_uppercase();
    match e.as_str() {
        "" => "File".into(), "lnk" | "url" => "Shortcut".into(), "exe" => "Application".into(), "msi" | "msix" => "Installer".into(), "pdf" => "PDF document".into(),
        "doc" | "docx" => "Word document".into(), "xls" | "xlsx" => "Excel sheet".into(), "ppt" | "pptx" => "PowerPoint deck".into(), "txt" => "Text".into(),
        "zip" | "rar" | "7z" | "tar" | "gz" => format!("{u} archive"), "prproj" => "Premiere project".into(), "aep" => "After Effects project".into(), "psd" => "Photoshop image".into(),
        "dll" => "DLL library".into(), "ttf" | "otf" => "Font".into(),
        e if is_video(e) => format!("{u} video"), e if is_image(e) => format!("{u} image"), e if is_audio(e) => format!("{u} audio"),
        _ => format!("{u} file"),
    }
}
/// Sub ce nume tinem iconita: una pe tip, in afara de cele care au iconita lor.
pub fn icon_key(x: &Ent) -> String {
    if x.disk.is_some() { return x.path.to_string_lossy().into() }
    // folderele cu iconita proprie (Downloads, Music) sunt marcate ca fiind de sistem sau doar de citit
    if x.dir { return if x.attr & 5 != 0 { x.path.to_string_lossy().into() } else { "folder".into() } }
    let e = ext(&x.name);
    if matches!(e.as_str(), "exe" | "lnk" | "ico" | "url" | "cur" | "ani" | "scr" | "msi") { x.path.to_string_lossy().into() } else { format!(".{e}") }
}
unsafe fn image(p: &Path, w: u32, h: u32, f: SIIGBF) -> Option<Pix> {
    let u = sys::wide(&p.to_string_lossy());
    let i: IShellItemImageFactory = SHCreateItemFromParsingName(PCWSTR(u.as_ptr()), None).ok()?;
    let mut b = i.GetImage(SIZE { cx: w as i32, cy: h as i32 }, f);
    // prima data dupa pornire Windows poate raspunde „inca nu e gata”
    for _ in 0..40 { if !b.as_ref().is_err_and(|e| e.code() == HRESULT(0x8000_000Au32 as i32)) { break } std::thread::sleep(std::time::Duration::from_millis(15)); b = i.GetImage(SIZE { cx: w as i32, cy: h as i32 }, f); }
    #[cfg(feature = "probe")]
    if let (Err(e), true) = (&b, f == SIIGBF_ICONONLY) { crate::log(&format!("iconita {}: {e}", p.display())) }
    let b = b.ok()?;
    let out = apps::pixels(b);
    let _ = DeleteObject(b.into());
    out
}
/// Taie mijlocul la forma ceruta si il micsoreaza fix la marime, ca sa tinem in memorie cat mai putin.
pub fn cut(p: Pix, (w, h): (u32, u32)) -> Pix {
    let k = (p.w as f32 / w as f32).min(p.h as f32 / h as f32);
    let (cw, ch) = (w as f32 * k, h as f32 * k);
    let (x0, y0) = ((p.w as f32 - cw) / 2., (p.h as f32 - ch) / 2.);
    // mai mica decat locul ei: doar o taiem, o intinde placa de desen
    let (w, h) = if k < 1. { (cw.round().max(1.) as u32, ch.round().max(1.) as u32) } else { (w, h) };
    let (sx, sy) = (cw / w as f32, ch / h as f32);
    let span = |i: u32, s: f32, o: f32, max: u32| -> Vec<(usize, f32)> {
        let (a, b) = (o + i as f32 * s, (o + (i + 1) as f32 * s).min(max as f32));
        (a.floor() as u32..(b.ceil() as u32).min(max)).map(|j| (j as usize, (b.min(j as f32 + 1.) - a.max(j as f32)).max(0.))).collect()
    };
    let xs: Vec<_> = (0..w).map(|i| span(i, sx, x0, p.w)).collect();
    let mut data = Vec::with_capacity((w * h * 4) as usize);
    for y in 0..h {
        let ys = span(y, sy, y0, p.h);
        for x in &xs {
            let (mut c, mut t) = ([0f32; 4], 0.);
            for (j, wy) in &ys { for (i, wx) in x { let q = (j * p.w as usize + i) * 4; let m = wy * wx; t += m; for z in 0..4 { c[z] += p.data[q + z] as f32 * m } } }
            for z in c { data.push((z / t.max(1e-6) + 0.5) as u8) }
        }
    }
    Pix { w, h, data }
}
/// Fisierul e doar in cloud: o miniatura l-ar descarca intreg.
fn away(p: &Path) -> bool { std::fs::metadata(p).is_ok_and(|m| m.file_attributes() & AWAY != 0) }
/// Discul Google Drive descarca orice fisier citit, fara sa spuna ca e doar in cloud.
pub fn cloud(p: &Path) -> bool {
    static C: Mutex<Option<Vec<(u8, bool)>>> = Mutex::new(None);
    let Some(l) = p.to_string_lossy().bytes().next() else { return false };
    let mut c = C.lock().unwrap();
    let c = c.get_or_insert_default();
    if let Some(x) = c.iter().find(|x| x.0 == l) { return x.1 }
    let w = sys::wide(&format!("{}:\\", l as char));
    let mut n = [0u16; 64];
    unsafe { let _ = GetVolumeInformationW(PCWSTR(w.as_ptr()), Some(&mut n), None, None, None, None); }
    let y = String::from_utf16_lossy(&n).starts_with("Google Drive");
    c.push((l, y));
    y
}
/// `all`: poza intreaga cat incape in `z`; altfel umple tot locul.
pub fn thumb(p: &Path, px: u32, z: (u32, u32), all: bool) -> Option<Pix> {
    let f = SIIGBF_THUMBNAILONLY | SIIGBF_BIGGERSIZEOK | if away(p) || cloud(p) { SIIGBF_INCACHEONLY } else { SIIGBF(0) };
    unsafe { image(p, px, px, f).map(|i| {
        let a = crate::gfx::r(0., 0., z.0 as f32, z.1 as f32).hold(i.w as f32, i.h as f32);
        cut(i, if all { (a.w.round().max(1.) as u32, a.h.round().max(1.) as u32) } else { z })
    }) }
}
/// Iconita mare, sau poza pe care o da fisierul despre el.
pub fn big(p: &Path, px: u32, icon: bool) -> Option<Pix> { unsafe { image(p, px, px, if icon { SIIGBF_ICONONLY } else { SIIGBF_THUMBNAILONLY }) } }
/// Miniatura, sau iconita daca fisierul n-are asa ceva.
pub fn face(p: &Path, px: u32) -> (Option<Pix>, bool) {
    if let Some(i) = (!p.is_dir()).then(|| thumb(p, px, (px, px), false)).flatten() { return (Some(i), true) }
    (unsafe { image(p, 96, 96, SIIGBF_ICONONLY) }, false)
}
fn toil(j: Job) {
    unsafe {
        match j {
            Job::Icon(k, p, px) => { let i = if bin::is(&p) { bin::icon(px) } else { image(&p, px, px, SIIGBF_ICONONLY) }; post(Msg::Icon(k, px, i)) }
            Job::Thumb(p, t, px, z) => {
                let pic = thumb(&p, px, z, true);
                let len = if is_video(&ext(&p.to_string_lossy())) && !cloud(&p) && !away(&p) { item(&p).and_then(|i| i.GetUInt64(&PKEY_Media_Duration).ok()).unwrap_or(0) } else { 0 };
                post(Msg::Thumb(p, t, pic, len / 10_000_000))
            }
            Job::Count(p) => { let n = inside(&p); if let Ok(n) = n { post(Msg::Count(p, n as u32)) } }
            Job::Info(p, px, z) => { let i = info(&p, px, z); post(Msg::Info(p, i)) }
        }
    }
}
unsafe fn item(p: &Path) -> Option<IShellItem2> { let u = sys::wide(&p.to_string_lossy()); SHCreateItemFromParsingName(PCWSTR(u.as_ptr()), None).ok() }
pub fn mmss(s: u64) -> String { if s >= 3600 { format!("{}:{:02}:{:02}", s / 3600, s / 60 % 60, s % 60) } else { format!("{}:{:02}", s / 60, s % 60) } }
unsafe fn info(p: &Path, px: u32, z: (u32, u32)) -> Info {
    let mut o = Info { rows: vec![], pic: if p.is_dir() { None } else { thumb(p, px, z, true) } };
    let e = ext(&p.to_string_lossy());
    if cloud(p) || away(p) || p.is_dir() { return o }
    let Some(i) = item(p) else { return o };
    if is_video(&e) || is_audio(&e) { if let Ok(t) = i.GetUInt64(&PKEY_Media_Duration) { o.rows.push(("Duration", mmss(t / 10_000_000))) } }
    let (w, h) = if is_video(&e) { (i.GetUInt32(&PKEY_Video_FrameWidth), i.GetUInt32(&PKEY_Video_FrameHeight)) } else { (i.GetUInt32(&PKEY_Image_HorizontalSize), i.GetUInt32(&PKEY_Image_VerticalSize)) };
    if let (Ok(w), Ok(h)) = (w, h) {
        // telefoanele scriu clipul culcat si noteaza separat ca e rotit
        let turn = is_video(&e) && i.GetUInt32(&PKEY_Video_Orientation).is_ok_and(|a| a == 90 || a == 270);
        if w > 0 && h > 0 { o.rows.push(("Resolution", if turn { format!("{h} × {w}") } else { format!("{w} × {h}") })) }
    }
    if is_video(&e) { if let Ok(f) = i.GetUInt32(&PKEY_Video_FrameRate) { if f > 0 { o.rows.push(("Frame rate", { let f = f as f32 / 1000.; if (f - f.round()).abs() < 0.005 { format!("{f:.0}") } else { format!("{f:.2}") } })) } } }
    o
}
