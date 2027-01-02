//! Istoricul clipboardului. Are firul si fereastra lui (nevazuta): cititul asteapta uneori dupa programul din care ai
//! copiat, iar dockul n-are voie sa stea dupa el. Totul e tinut in memorie; pe disc ajung doar cele fixate, incuiate de
//! Windows cu contul tau.
use crate::app::{post, Ui};
use crate::files::pic;
use crate::gfx::Pix;
use crate::{keys, links, opts, opts::S, sys};
use std::path::PathBuf;
use std::sync::atomic::{AtomicIsize, AtomicU32, Ordering::*};
use std::sync::Mutex;
use windows::core::*;
use windows::Win32::Foundation::*;
use windows::Win32::Security::Cryptography::*;
use windows::Win32::System::Com::*;
use windows::Win32::System::DataExchange::*;
use windows::Win32::System::LibraryLoader::GetModuleHandleW;
use windows::Win32::System::Memory::*;
use windows::Win32::System::Ole::*;
use windows::Win32::UI::Shell::{DragQueryFileW, SHCreateMemStream, CFSTR_PREFERREDDROPEFFECT, DROPFILES, HDROP};
use windows::Win32::UI::WindowsAndMessaging::*;

/// Cate tinem, fara cele fixate, si cat pot ocupa impreuna.
pub const MOST: usize = 50;
const ROOM: usize = 32 << 20;
/// Peste atat nu mai e ceva ce lipesti de doua ori.
const TEXT: usize = 4 << 20;
const RICH: usize = 1 << 20;
const SHOT: usize = 200 << 20;

#[derive(Clone, Copy, PartialEq, Debug)]
pub enum What { Text, Pic, Files }
/// `text`: textul intreg, sau caile fisierelor, una pe rand. `html` si `rtf` tin culorile si tabelele textului.
#[derive(Clone)]
struct Clip { id: u32, pin: bool, what: What, text: String, html: Vec<u8>, rtf: Vec<u8>, png: Vec<u8> }
/// Cat trebuie ca sa fie aratat in lista.
#[derive(Clone, PartialEq, Debug)]
pub struct Look { pub id: u32, pub pin: bool, pub what: What, pub text: String, pub more: String, pub link: bool }
impl Clip {
    fn size(&self) -> usize { self.text.len() + self.html.len() + self.rtf.len() + self.png.len() }
    fn same(&self, b: &Clip) -> bool { self.what == b.what && self.text == b.text && self.png == b.png }
    fn has(&self, q: &str) -> bool {
        if self.what == What::Pic { return "picture image screenshot".split(' ').any(|w| w.starts_with(q)) }
        // un text urias nu tine cautarea pe loc
        let mut n = self.text.len().min(200_000);
        while !self.text.is_char_boundary(n) { n -= 1 }
        self.text[..n].to_lowercase().contains(q)
    }
    fn look(&self) -> Look {
        let (text, more) = match self.what {
            What::Text => brief(&self.text),
            What::Pic => { let (w, h) = dims(&self.png); ("Picture".into(), format!("{w} × {h}")) }
            What::Files => {
                let v: Vec<PathBuf> = self.text.lines().map(PathBuf::from).collect();
                let name = |p: &PathBuf| p.file_name().map_or(p.to_string_lossy(), |n| n.to_string_lossy()).into_owned();
                let first = v.first().map(name).unwrap_or_default();
                match v.len() { 1 => (first, v[0].parent().map(|p| p.to_string_lossy().into_owned()).unwrap_or_default()), n => (first, format!("and {} more", n - 1)) }
            }
        };
        Look { id: self.id, pin: self.pin, what: self.what, text, more, link: self.what == What::Text && link(&self.text) }
    }
}
/// Primele doua randuri cu ceva scris pe ele; un singur rand lung se rupe in doua.
fn brief(s: &str) -> (String, String) {
    let mut it = s.lines().map(|l| l.chars().filter(|c| !c.is_control() || *c == '\t').skip_while(|c| c.is_whitespace()).take(160).map(|c| if c == '\t' { ' ' } else { c }).collect::<String>().trim_end().to_string()).filter(|l| !l.is_empty());
    let (a, b) = (it.next().unwrap_or_default(), it.next().unwrap_or_default());
    const COLS: usize = 46;
    if !b.is_empty() || link(s) || a.chars().count() <= COLS { return (a, b) }
    let most = a.char_indices().nth(COLS + 1).map_or(a.len(), |c| c.0);
    a[..most].rfind(' ').map_or((a.clone(), b), |i| (a[..i].into(), a[i + 1..].into()))
}
pub fn link(s: &str) -> bool {
    let s = s.trim();
    let web = ["https://", "http://"].iter().any(|p| s.get(..p.len()).is_some_and(|a| a.eq_ignore_ascii_case(p)));
    // semnele care nu se vad sau intorc scrisul pe dos ar arata alt loc decat cel in care duce
    web && s.len() < 2048 && !s.contains(|c: char| c.is_whitespace() || c.is_control() || matches!(c, '\u{ad}' | '\u{61c}' | '\u{200b}'..='\u{200f}' | '\u{202a}'..='\u{202e}' | '\u{2060}'..='\u{206f}' | '\u{feff}'))
}
/// Latimea si inaltimea stau la inceputul oricarui PNG.
fn dims(p: &[u8]) -> (u32, u32) { let n = |i: usize| p.get(i..i + 4).map_or(0, |b| u32::from_be_bytes(b.try_into().unwrap())); (n(16), n(20)) }

static BOOK: Mutex<Vec<Clip>> = Mutex::new(vec![]);
static NEXT: AtomicU32 = AtomicU32::new(1);
static WND: AtomicIsize = AtomicIsize::new(0);
enum Job { /** id, fara culori si tabele, fereastra in care se lipeste */ Paste(u32, bool, isize), Keep }
static JOBS: Mutex<Vec<Job>> = Mutex::new(vec![]);
const A_JOB: u32 = WM_APP + 1;
const A_STOP: u32 = WM_APP + 2;

fn job(j: Job) { JOBS.lock().unwrap().push(j); unsafe { let _ = PostMessageW(Some(HWND(WND.load(SeqCst) as _)), A_JOB, WPARAM(0), LPARAM(0)); } }
/// Ce se potriveste cu `q`: intai cele fixate, apoi de la cel mai nou.
pub fn list(q: &str) -> Vec<Look> {
    let (b, q) = (BOOK.lock().unwrap(), q.trim().to_lowercase());
    let v: Vec<&Clip> = b.iter().filter(|c| q.is_empty() || c.has(&q)).collect();
    v.iter().filter(|c| c.pin).chain(v.iter().filter(|c| !c.pin)).map(|c| c.look()).collect()
}
pub fn text(id: u32) -> Option<String> { BOOK.lock().unwrap().iter().find(|c| c.id == id).map(|c| c.text.clone()) }
pub fn pin(id: u32) { if let Some(c) = BOOK.lock().unwrap().iter_mut().find(|c| c.id == id) { c.pin = !c.pin } trim(&mut BOOK.lock().unwrap()); job(Job::Keep) }
pub fn drop(id: u32) { BOOK.lock().unwrap().retain(|c| c.id != id); job(Job::Keep) }
/// Le uita pe toate, in afara de cele fixate.
pub fn wipe() { BOOK.lock().unwrap().retain(|c| c.pin) }
/// Il pune in clipboard si apasa Ctrl+V in fereastra `to`.
pub fn paste(id: u32, plain: bool, to: HWND) { job(Job::Paste(id, plain, to.0 as isize)) }
/// Miniaturile pozelor, una cate una, pe alt fir: altfel lista ar aparea abia dupa ce sunt toate gata.
pub fn faces(ids: Vec<u32>, room: (u32, u32)) {
    std::thread::spawn(move || unsafe {
        let _ = CoInitializeEx(None, COINIT_MULTITHREADED);
        for id in ids {
            let Some(p) = BOOK.lock().unwrap().iter().find(|c| c.id == id).map(|c| c.png.clone()) else { continue };
            if let Some(p) = shrink(&p, room) { post(Ui::Shot(id, p)) }
        }
    });
}
fn shrink(p: &[u8], room: (u32, u32)) -> Option<Pix> { Some(pic::stream(&unsafe { SHCreateMemStream(Some(p)) }?, room).ok()?.0) }

/// Ce e la fel urca in capul listei, nu apare a doua oara.
fn add(v: &mut Vec<Clip>, mut c: Clip) {
    if let Some(i) = v.iter().position(|x| x.same(&c)) { let o = v.remove(i); (c.id, c.pin) = (o.id, o.pin) }
    v.insert(0, c);
    trim(v);
}
fn trim(v: &mut Vec<Clip>) {
    let (mut n, mut all) = (0, 0);
    v.retain(|c| { if c.pin { return true } n += 1; all += c.size(); n <= MOST && (all <= ROOM || n == 1) });
}

// ---------- firul ----------
/// Merge doar cat e nevoie de el: pentru istoric sau pentru linkurile curate.
pub fn sync() { if opts::on(S::WinV) || opts::on(S::Links) { start() } else { stop() } }
fn start() {
    if WND.swap(1, SeqCst) != 0 { return }
    let _ = std::thread::Builder::new().stack_size(512 * 1024).spawn(|| unsafe {
        let _ = CoInitializeEx(None, COINIT_MULTITHREADED);
        let Ok(me) = GetModuleHandleW(None) else { return };
        RegisterClassW(&WNDCLASSW { lpfnWndProc: Some(proc), hInstance: me.into(), lpszClassName: w!("AburCopiate"), ..Default::default() });
        let Ok(h) = CreateWindowExW(WINDOW_EX_STYLE(0), w!("AburCopiate"), None, WINDOW_STYLE(0), 0, 0, 0, 0, Some(HWND_MESSAGE), None, Some(me.into()), None) else { return WND.store(0, SeqCst) };
        WND.store(h.0 as isize, SeqCst);
        *BOOK.lock().unwrap() = if !opts::on(S::WinV) { vec![] } else { std::fs::read(file()).ok().and_then(|b| lock(&b, false)).map(|b| unpack(&b)).unwrap_or_default() };
        #[cfg(feature = "probe")]
        let made_up = sample();
        #[cfg(not(feature = "probe"))]
        let made_up = false;
        if !made_up { let _ = AddClipboardFormatListener(h); take(h, false) }
        let mut m = MSG::default();
        while GetMessageW(&mut m, None, 0, 0).as_bool() { DispatchMessageW(&m); }
    });
}
/// Un istoric inventat, pentru poze; ce ai copiat tu nu se citeste.
#[cfg(feature = "probe")]
fn sample() -> bool {
    let Some(p) = std::env::var_os("ABUR_COPIATE") else { return false };
    let c = |what, text: &str, png: Vec<u8>, pin| Clip { id: NEXT.fetch_add(1, SeqCst), pin, what, text: text.into(), html: vec![], rtf: vec![], png };
    *BOOK.lock().unwrap() = vec![
        c(What::Text, "Thanks for your message! I'll get back to you tomorrow.", vec![], true),
        c(What::Text, "https://github.com/DragosDAS/windows27", vec![], false),
        c(What::Pic, "", std::fs::read(p).unwrap_or_default(), false),
        c(What::Files, "C:\\Users\\Public\\Summer trip\\Golden lake.jpg\nC:\\Users\\Public\\Summer trip\\Pine valley.jpg", vec![], false),
        c(What::Text, "Meeting moved to Thursday, 10:30", vec![], false),
    ];
    true
}
/// Oprit din setari: uitam tot ce s-a copiat; cele fixate raman pe disc.
pub fn stop() {
    let h = WND.swap(0, SeqCst);
    if h > 1 { unsafe { let _ = PostMessageW(Some(HWND(h as _)), A_STOP, WPARAM(0), LPARAM(0)); } }
}
unsafe extern "system" fn proc(h: HWND, m: u32, w: WPARAM, l: LPARAM) -> LRESULT {
    match m {
        // unele programe il umplu din mai multe miscari; il citim cand s-au linistit
        WM_CLIPBOARDUPDATE => { SetTimer(Some(h), 1, 80, None); }
        WM_TIMER => { let _ = KillTimer(Some(h), 1); take(h, true) }
        A_JOB => {
            // luate intai: cat asteptam fereastra in care se lipeste, restul aplicatiei poate pune altele
            let v = std::mem::take(&mut *JOBS.lock().unwrap());
            for j in v {
                match j {
                    Job::Paste(id, plain, to) => {
                        let Some(c) = BOOK.lock().unwrap().iter().find(|c| c.id == id).cloned() else { continue };
                        if write(h, &c, plain) && to != 0 { press(HWND(to as _)) }
                    }
                    Job::Keep => save(),
                }
            }
        }
        A_STOP => { let _ = RemoveClipboardFormatListener(h); if WND.load(SeqCst) == 0 { BOOK.lock().unwrap().clear() } let _ = DestroyWindow(h); PostQuitMessage(0) }
        _ => return DefWindowProcW(h, m, w, l),
    }
    LRESULT(0)
}
/// Lipeste abia dupa ce fereastra dinainte e iar in fata; altfel literele ar ajunge in alta parte.
unsafe fn press(to: HWND) {
    for _ in 0..50 {
        if GetForegroundWindow() == to { std::thread::sleep(std::time::Duration::from_millis(30)); return keys::paste() }
        std::thread::sleep(std::time::Duration::from_millis(10));
    }
}

// ---------- citit si scris ----------
unsafe fn named(n: PCWSTR) -> u32 { RegisterClipboardFormatW(n) }
/// Semnul pe ce punem noi: in el sta numarul din istoric.
unsafe fn mine() -> u32 { named(w!("Abur.istoric")) }
unsafe fn has(f: u32) -> bool { IsClipboardFormatAvailable(f).is_ok() }
/// Alt program il poate tine deschis o clipa.
unsafe fn open(h: HWND) -> bool { (0..12).any(|i| { if i > 0 { std::thread::sleep(std::time::Duration::from_millis(15)) } OpenClipboard(Some(h)).is_ok() }) }
unsafe fn bytes(f: u32, most: usize) -> Option<Vec<u8>> {
    if !has(f) { return None }
    let g = HGLOBAL(GetClipboardData(f).ok()?.0);
    let n = GlobalSize(g);
    if n == 0 || n > most { return None }
    let p = GlobalLock(g) as *const u8;
    if p.is_null() { return None }
    let v = std::slice::from_raw_parts(p, n).to_vec();
    let _ = GlobalUnlock(g);
    Some(v)
}
/// Managerele de parole spun asa ca nu vor sa fie tinut minte ce au pus.
unsafe fn secret() -> bool {
    let may = named(MAY);
    // daca nu se poate citi raspunsul, e nu
    has(named(NEVER)) || has(named(w!("Clipboard Viewer Ignore"))) || has(may) && bytes(may, 64).is_none_or(|v| v.iter().take(4).all(|b| *b == 0))
}
const NEVER: PCWSTR = w!("ExcludeClipboardContentFromMonitorProcessing");
const MAY: PCWSTR = w!("CanIncludeInClipboardHistory");
/// Pune textul fara sa ramana in vreun istoric, nici in al nostru, nici in cel din Windows.
pub fn quiet(h: HWND, s: &str) -> bool {
    let (t, no) = (s.encode_utf16().chain([0]).flat_map(u16::to_le_bytes).collect(), vec![0u8; 4]);
    unsafe { fill(h, &[(CF_UNICODETEXT.0 as u32, t), (named(NEVER), no.clone()), (named(MAY), no.clone()), (named(w!("CanUploadToCloudClipboard")), no)]) }
}
/// `now`: chiar acum s-a copiat ceva; la pornire clipboardul ramane cum e.
unsafe fn take(h: HWND, now: bool) {
    let Some((own, mut c)) = read(h) else { return };
    if let Some(c) = c.as_mut().filter(|c| now && c.what == What::Text && opts::on(S::Links)) {
        // pus la loc cu numarul lui, deci nu ne mai trezeste inca o data
        if let Some(s) = links::clean(&c.text) { let new = Clip { text: s, html: vec![], rtf: vec![], ..c.clone() }; if write(h, &new, true) { *c = new } }
    }
    if !opts::on(S::WinV) { return }
    {
        let mut b = BOOK.lock().unwrap();
        match (own, c) {
            (Some(id), _) => if let Some(i) = b.iter().position(|c| c.id == id) { let c = b.remove(i); b.insert(0, c) },
            (_, Some(c)) => add(&mut b, c),
            _ => return,
        }
    }
    post(Ui::Clips);
}
/// Numarul, daca vine chiar din istoric, sau ce s-a copiat acum.
unsafe fn read(h: HWND) -> Option<(Option<u32>, Option<Clip>)> {
    if !open(h) { return None }
    let (mut own, mut c, mut shot) = (None, Clip { id: 0, pin: false, what: What::Text, text: String::new(), html: vec![], rtf: vec![], png: vec![] }, None);
    if !secret() {
        own = bytes(mine(), 64).and_then(|v| Some(u32::from_le_bytes(v.get(..4)?.try_into().ok()?)));
        if own.is_some() {} else if has(CF_HDROP.0 as u32) {
            c.what = What::Files;
            if let Ok(g) = GetClipboardData(CF_HDROP.0 as u32) { c.text = dropped(HDROP(g.0)).join("\n") }
        } else if pic::there() {
            c.what = What::Pic;
            shot = pic::held(SHOT);
        } else if let Some(v) = bytes(CF_UNICODETEXT.0 as u32, TEXT * 2) {
            let u: Vec<u16> = v.chunks_exact(2).map(|b| u16::from_le_bytes([b[0], b[1]])).take_while(|c| *c != 0).collect();
            c.text = String::from_utf16_lossy(&u);
            if !c.text.trim().is_empty() {
                c.html = bytes(named(w!("HTML Format")), RICH).unwrap_or_default();
                c.rtf = bytes(named(w!("Rich Text Format")), RICH).unwrap_or_default();
            }
        }
    }
    let _ = CloseClipboard();
    if own.is_some() { return Some((own, None)) }
    // impachetatul dureaza, deci il facem dupa ce am dat drumul clipboardului
    if let Some(s) = shot { c.png = pic::packed(s)? }
    if c.text.trim().is_empty() && c.png.is_empty() || c.png.len() > ROOM { return None }
    c.id = NEXT.fetch_add(1, SeqCst);
    Some((None, Some(c)))
}
unsafe fn dropped(h: HDROP) -> Vec<String> {
    (0..DragQueryFileW(h, u32::MAX, None)).map(|i| { let mut b = vec![0u16; DragQueryFileW(h, i, None) as usize + 1]; let n = DragQueryFileW(h, i, Some(&mut b)) as usize; String::from_utf16_lossy(&b[..n]) }).collect()
}
unsafe fn write(h: HWND, c: &Clip, plain: bool) -> bool {
    let wide = |s: &str| s.encode_utf16().chain([0]).flat_map(u16::to_le_bytes).collect::<Vec<u8>>();
    let mut v: Vec<(u32, Vec<u8>)> = match c.what {
        What::Text => vec![(CF_UNICODETEXT.0 as u32, wide(&c.text))],
        What::Files => {
            let d = DROPFILES { pFiles: size_of::<DROPFILES>() as u32, fWide: true.into(), ..Default::default() };
            let mut b = std::slice::from_raw_parts(&d as *const _ as *const u8, size_of::<DROPFILES>()).to_vec();
            for p in c.text.lines() { b.extend(wide(p)) }
            b.extend([0, 0]);
            vec![(CF_HDROP.0 as u32, b), (named(CFSTR_PREFERREDDROPEFFECT), DROPEFFECT_COPY.0.to_le_bytes().to_vec())]
        }
        // poza asa cum e, cu tot cu transparenta, si una obisnuita pentru programele vechi
        What::Pic => { let Some(d) = shrink(&c.png, (u32::MAX, u32::MAX)).map(|p| dib(&p)) else { return false }; vec![(named(w!("PNG")), c.png.clone()), (CF_DIB.0 as u32, d)] }
    };
    if !plain {
        if !c.html.is_empty() { v.push((named(w!("HTML Format")), c.html.clone())) }
        if !c.rtf.is_empty() { v.push((named(w!("Rich Text Format")), c.rtf.clone())) }
    }
    v.push((mine(), c.id.to_le_bytes().to_vec()));
    fill(h, &v)
}
/// O captura: istoricul o ia apoi ca pe orice poza copiata.
pub fn shot(h: HWND, png: &[u8], p: &Pix) -> bool { unsafe { fill(h, &[(named(w!("PNG")), png.to_vec()), (CF_DIB.0 as u32, dib(p))]) } }
unsafe fn fill(h: HWND, v: &[(u32, Vec<u8>)]) -> bool {
    if !open(h) { return false }
    let mut ok = EmptyClipboard().is_ok();
    for (i, (f, b)) in v.iter().enumerate() {
        let put = ok && GlobalAlloc(GMEM_MOVEABLE, b.len()).is_ok_and(|g| {
            let p = GlobalLock(g) as *mut u8;
            if p.is_null() { let _ = GlobalFree(Some(g)); return false }
            p.copy_from_nonoverlapping(b.as_ptr(), b.len());
            let _ = GlobalUnlock(g);
            SetClipboardData(*f, Some(HANDLE(g.0))).is_ok()
        });
        if i == 0 { ok = put }
    }
    let _ = CloseClipboard();
    ok
}
/// Un BMP fara inceput, cu randurile de jos in sus; ce e transparent devine alb.
fn dib(p: &Pix) -> Vec<u8> {
    let mut o = Vec::with_capacity(40 + p.data.len());
    for n in [40, p.w, p.h, 1 | 32 << 16, 0, p.data.len() as u32, 0, 0, 0, 0] { o.extend(u32::to_le_bytes(n)) }
    for l in p.data.chunks_exact(p.w as usize * 4).rev() { for c in l.chunks_exact(4) { let a = 255 - c[3]; o.extend([c[0].saturating_add(a), c[1].saturating_add(a), c[2].saturating_add(a), 255]) } }
    o
}

// ---------- cele fixate ----------
fn file() -> PathBuf {
    #[cfg(feature = "probe")]
    if let Some(p) = std::env::var_os("ABUR_PRINSE") { return p.into() }
    sys::here().join("prinse.bin")
}
fn save() {
    let v: Vec<Clip> = BOOK.lock().unwrap().iter().filter(|c| c.pin).cloned().collect();
    let to = file();
    if v.is_empty() { let _ = std::fs::remove_file(&to); return }
    // intreg sau deloc, ca la setari
    if let (Some(b), new) = (lock(&pack(&v), true), to.with_extension("nou")) { if std::fs::write(&new, &b).is_err() || std::fs::rename(&new, &to).is_err() { let _ = std::fs::remove_file(&new); } }
}
fn pack(v: &[Clip]) -> Vec<u8> {
    let mut o = vec![];
    for c in v { o.push(c.what as u8); for b in [c.text.as_bytes(), &c.html, &c.rtf, &c.png] { o.extend((b.len() as u32).to_le_bytes()); o.extend(b) } }
    o
}
fn unpack(mut b: &[u8]) -> Vec<Clip> {
    fn cut<'a>(b: &mut &'a [u8]) -> Option<&'a [u8]> { let n = u32::from_le_bytes(b.get(..4)?.try_into().ok()?) as usize; let v = b.get(4..4usize.checked_add(n)?)?; *b = &b[4 + n..]; Some(v) }
    let mut o = vec![];
    while let Some((k, rest)) = b.split_first() {
        b = rest;
        let what = match k { 0 => What::Text, 1 => What::Pic, 2 => What::Files, _ => break };
        let (Some(t), Some(h), Some(r), Some(p)) = (cut(&mut b), cut(&mut b), cut(&mut b), cut(&mut b)) else { break };
        o.push(Clip { id: NEXT.fetch_add(1, SeqCst), pin: true, what, text: String::from_utf8_lossy(t).into(), html: h.into(), rtf: r.into(), png: p.into() });
    }
    o
}
/// Incuiat de Windows: numai contul tau, de pe PC-ul asta, il poate citi.
fn lock(b: &[u8], on: bool) -> Option<Vec<u8>> {
    unsafe {
        let (i, mut o) = (CRYPT_INTEGER_BLOB { cbData: b.len() as u32, pbData: b.as_ptr() as _ }, CRYPT_INTEGER_BLOB::default());
        if on { CryptProtectData(&i, None, None, None, None, CRYPTPROTECT_UI_FORBIDDEN, &mut o) } else { CryptUnprotectData(&i, None, None, None, None, CRYPTPROTECT_UI_FORBIDDEN, &mut o) }.ok()?;
        let v = std::slice::from_raw_parts(o.pbData, o.cbData as usize).to_vec();
        let _ = LocalFree(Some(HLOCAL(o.pbData as _)));
        Some(v)
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    fn clip(s: &str) -> Clip { Clip { id: NEXT.fetch_add(1, SeqCst), pin: false, what: What::Text, text: s.into(), html: vec![], rtf: vec![], png: vec![] } }
    #[test] fn the_same_thing_moves_up() {
        let mut v = vec![];
        for s in ["a", "b", "c", "a"] { add(&mut v, clip(s)) }
        assert_eq!(v.iter().map(|c| c.text.as_str()).collect::<Vec<_>>(), ["a", "c", "b"]);
        assert_eq!(v[0].id, v.iter().map(|c| c.id).min().unwrap());
    }
    #[test] fn old_ones_go_and_pinned_stay() {
        let mut v = vec![];
        add(&mut v, clip("first")); v[0].pin = true;
        for i in 0..80 { add(&mut v, clip(&i.to_string())) }
        assert_eq!((v.len(), v.last().unwrap().text.as_str(), v[0].text.as_str()), (MOST + 1, "first", "79"));
        // cele mari ies inainte sa fie prea multe; cea mai noua ramane oricum
        for n in 1..3 { add(&mut v, Clip { png: vec![n; ROOM * 2 / 3], ..clip("") }) }
        assert_eq!(v.len(), 2);
    }
    #[test] fn rows_read_well() {
        assert_eq!(brief("\r\n   fn main() {\r\n\r\n\tlet x = 1;\r\n}"), ("fn main() {".into(), "let x = 1;".into()));
        assert_eq!(brief("One long line of text that does not fit in the width of the list"), ("One long line of text that does not fit in the".into(), "width of the list".into()));
        assert!(link(" https://example.com/a?b=c ") && !link("https://example.com and more") && !link("example.com"));
        let f = Clip { what: What::Files, text: "C:\\a\\one.txt\nC:\\a\\two.txt\nC:\\a\\three.txt".into(), ..clip("") }.look();
        assert_eq!((f.text.as_str(), f.more.as_str()), ("one.txt", "and 2 more"));
    }
    #[test] fn pinned_come_back_from_disk() {
        let v = [Clip { html: vec![1, 2], rtf: vec![3], ..clip("șir") }, Clip { what: What::Pic, png: vec![9; 30], ..clip("") }];
        let b = lock(&pack(&v), true).unwrap();
        assert!(!b.windows(4).any(|w| w == "șir".as_bytes()));
        let o = unpack(&lock(&b, false).unwrap());
        assert!(o.len() == 2 && o.iter().zip(&v).all(|(a, b)| a.same(b) && a.html == b.html && a.rtf == b.rtf && a.pin));
        assert_eq!(unpack(&pack(&v)[..30]).len(), 1);
        assert!(lock(b"altceva", false).is_none());
    }
    /// Clipboardul adevarat al celui care ruleaza testele nu e atins: proba are statia ei de ferestre.
    #[test] fn goes_through_the_clipboard() {
        use windows::Win32::System::StationsAndDesktops::*;
        std::thread::spawn(|| unsafe {
            let _ = CoInitializeEx(None, COINIT_MULTITHREADED);
            let old = GetProcessWindowStation().unwrap();
            let ws = CreateWindowStationW(None, 0, 0x37F, None).unwrap();
            SetProcessWindowStation(ws).unwrap();
            let d = CreateDesktopW(w!("proba"), None, None, DESKTOP_CONTROL_FLAGS(0), 0x1FF, None).unwrap();
            SetThreadDesktop(d).unwrap();
            let h = CreateWindowExW(WINDOW_EX_STYLE(0), w!("STATIC"), None, WINDOW_STYLE(0), 0, 0, 0, 0, None, None, None, None).unwrap();
            // statia poate fi aceeasi cu a altei probe, care a lasat ceva in ea
            assert!(open(h)); EmptyClipboard().unwrap(); CloseClipboard().unwrap();
            assert!(read(h).is_none());
            // textul, cu si fara culori
            let c = Clip { html: b"Version:0.9".to_vec(), rtf: b"{\\rtf1}".to_vec(), ..clip("doi\r\nșase") };
            let set = |f: u32, b: &[u8]| { let g = GlobalAlloc(GMEM_MOVEABLE, b.len()).unwrap(); (GlobalLock(g) as *mut u8).copy_from_nonoverlapping(b.as_ptr(), b.len()); let _ = GlobalUnlock(g); SetClipboardData(f, Some(HANDLE(g.0))).unwrap(); };
            let unmark = |h: HWND| { // ca si cum l-ar fi copiat alt program: fara semnul nostru
                assert!(open(h));
                let v: Vec<(u32, Vec<u8>)> = [CF_UNICODETEXT.0 as u32, CF_HDROP.0 as u32, CF_DIB.0 as u32, named(w!("PNG")), named(w!("HTML Format")), named(w!("Rich Text Format"))].into_iter().filter_map(|f| Some((f, bytes(f, SHOT)?))).collect();
                EmptyClipboard().unwrap();
                for (f, b) in v { set(f, &b) }
                CloseClipboard().unwrap();
            };
            assert!(write(h, &c, false));
            assert_eq!(read(h).unwrap().0, Some(c.id));
            unmark(h);
            let o = read(h).unwrap().1.unwrap();
            assert!(o.same(&c) && o.html.starts_with(b"Version") && o.rtf.starts_with(b"{\\rtf1}"));
            assert!(write(h, &c, true)); unmark(h);
            let o = read(h).unwrap().1.unwrap();
            assert!(o.same(&c) && o.html.is_empty() && o.rtf.is_empty());
            // fisiere
            let f = Clip { what: What::Files, text: "C:\\Windows\\notepad.exe\nC:\\Windows\\ș.txt".into(), ..clip("") };
            assert!(write(h, &f, false)); unmark(h);
            assert!(read(h).unwrap().1.unwrap().same(&f));
            // o poza de 3x2, cu un punct transparent, si aceeasi poza venita numai ca BMP
            let p = Pix { w: 3, h: 2, data: [[255u8, 0, 0, 255], [0, 255, 0, 255], [0, 0, 255, 255], [0, 0, 0, 0], [9, 8, 7, 255], [1, 2, 3, 255]].concat() };
            assert!(open(h)); EmptyClipboard().unwrap(); set(CF_DIB.0 as u32, &dib(&p)); CloseClipboard().unwrap();
            let o = read(h).unwrap().1.unwrap();
            assert_eq!((o.what, dims(&o.png), o.look().more.as_str()), (What::Pic, (3, 2), "3 × 2"));
            let back = shrink(&o.png, (u32::MAX, u32::MAX)).unwrap();
            assert_eq!((&back.data[..12], &back.data[12..16], &back.data[16..]), (&p.data[..12], [255u8; 4].as_slice(), &p.data[16..]));
            assert!(write(h, &o, false)); unmark(h);
            assert!(read(h).unwrap().1.unwrap().same(&o));
            // parolele si golurile nu se tin minte
            for (f, v) in [(w!("ExcludeClipboardContentFromMonitorProcessing"), [1u8, 0, 0, 0]), (w!("CanIncludeInClipboardHistory"), [0; 4])] {
                assert!(write(h, &c, true)); unmark(h);
                assert!(open(h)); set(named(f), &v); CloseClipboard().unwrap();
                assert!(read(h).is_none());
            }
            assert!(write(h, &clip(" \r\n"), true)); unmark(h);
            assert!(read(h).is_none());
            let _ = DestroyWindow(h);
            let _ = SetProcessWindowStation(old);
        }).join().unwrap();
    }
}
