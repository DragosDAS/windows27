//! Semnele pe care aplicatiile si le pun pe butonul din bara: cate mesaje necitite ai, de exemplu.
//! Windows le trimite ferestrei scrise in proprietatea "TaskbandHWND" a barei. Bara noastra invizibila (tray.rs) o are pe
//! a ei: tinem minte semnul si dam totul mai departe celei din Explorer, deci Windows ramane la zi.
use crate::{app, apps, gfx::Pix, sys};
use std::path::PathBuf;
use std::sync::Mutex;
use windows::core::*;
use windows::Win32::Foundation::*;
use windows::Win32::UI::WindowsAndMessaging::*;

/// Semnul unei ferestre; ultimul pus e la coada.
#[derive(Clone)]
pub struct Tag { pub h: isize, pid: u32, pub pix: Pix }
static ALL: Mutex<Vec<Tag>> = Mutex::new(vec![]);

const PROP: PCWSTR = w!("TaskbandHWND");
/// ITaskbarList3::SetOverlayIcon: fereastra si pictograma, 0 cand semnul pleaca.
const OVER: u32 = WM_USER + 79;
/// ITaskbarList3::SetProgressValue: cate parti din 65534 sunt gata.
const PART: u32 = WM_USER + 64;
/// ITaskbarList3::SetProgressState: 0 nimic, 1 nu se stie cat, 2 merge, 4 a dat gres, 8 pe pauza.
const STATE: u32 = WM_USER + 65;
/// Cat e gata din ce face o fereastra: o descarcare, o copiere, o randare.
#[derive(Clone, Copy, PartialEq, Debug)]
pub struct Run { pub h: isize, pid: u32, pub part: f32, pub how: How }
#[derive(Clone, Copy, PartialEq, Debug, Default)]
pub enum How { #[default] Going, Busy, Failed, Paused }
static RUNS: Mutex<Vec<Run>> = Mutex::new(vec![]);
pub fn runs() -> Vec<Run> { RUNS.lock().unwrap().clone() }
/// Mai mare de atat nu se deseneaza niciodata.
const SIDE: u32 = 48;

/// Pe firul barei noastre, inainte sa o gaseasca aplicatiile.
pub unsafe fn join(bar: HWND, me: HINSTANCE) {
    let c = WNDCLASSW { lpfnWndProc: Some(band), hInstance: me, lpszClassName: w!("AburBand"), ..Default::default() };
    RegisterClassW(&c);
    let Ok(h) = CreateWindowExW(WS_EX_TOOLWINDOW | WS_EX_NOACTIVATE, w!("AburBand"), None, WS_POPUP, 0, 0, 0, 0, None, None, Some(me), None) else { return };
    // o aplicatie isi pune semnul o singura data, deci dupa o repornire il stim doar din fisier
    let old = file().and_then(|f| std::fs::read(f).ok()).map_or(vec![], |b| read(&b));
    *ALL.lock().unwrap() = old.into_iter().filter(alive).collect();
    let _ = SetPropW(bar, PROP, Some(HANDLE(h.0)));
    app::post(app::Ui::Tags);
}
pub unsafe fn leave(bar: HWND) { if let Ok(h) = RemovePropW(bar, PROP) { let _ = DestroyWindow(HWND(h.0)); } }
pub fn all() -> Vec<Tag> { ALL.lock().unwrap().clone() }
/// Uita semnele ferestrelor inchise; spune daca a plecat vreunul.
pub fn tidy() -> bool {
    let mut v = ALL.lock().unwrap();
    let n = v.len();
    v.retain(alive);
    let less = v.len() != n;
    if less { save(&v) }
    drop(v);
    let mut v = RUNS.lock().unwrap();
    let n = v.len();
    v.retain(|r| owner(r.h) == r.pid);
    less || v.len() != n
}
fn owner(h: isize) -> u32 { let mut pid = 0; unsafe { GetWindowThreadProcessId(HWND(h as _), Some(&mut pid)); } pid }
fn alive(t: &Tag) -> bool { owner(t.h) == t.pid }

unsafe extern "system" fn band(h: HWND, m: u32, w: WPARAM, l: LPARAM) -> LRESULT {
    if m < WM_USER { return DefWindowProcW(h, m, w, l) }
    match m { OVER => put(w.0 as isize, l.0), PART => run(w.0 as isize, Some(l.0 as u32 as f32 / 65534.), None), STATE => run(w.0 as isize, None, Some(l.0 as u32)), _ => {} }
    let Some(t) = sys::taskbar().map(|b| GetPropW(b, PROP)).filter(|t| !t.is_invalid()) else { return LRESULT(0) };
    let mut r = 0usize;
    SendMessageTimeoutW(HWND(t.0), m, w, l, SMTO_ABORTIFHUNG | SMTO_BLOCK, 3000, Some(&mut r));
    LRESULT(r as isize)
}
/// Unele programe trimit de zeci de ori pe secunda: spunem mai departe doar cand se schimba ceva ce se vede.
unsafe fn run(h: isize, part: Option<f32>, state: Option<u32>) {
    let mut v = RUNS.lock().unwrap();
    let at = v.iter().position(|r| r.h == h);
    let was = at.map(|i| v[i]);
    let Some(new) = next(was.map(|r| (r.part, r.how)), part, state) else { if let Some(i) = at { v.remove(i); drop(v); app::post(app::Ui::Runs) } return };
    if was.is_some_and(|r| r.how == new.1 && (r.part - new.0).abs() < 0.01 && !(new.0 >= 1. && r.part < 1.)) { return }
    let r = Run { h, pid: was.map_or_else(|| owner(h), |r| r.pid), part: new.0, how: new.1 };
    if r.pid == 0 { return }
    match at { Some(i) => v[i] = r, None => v.push(r) }
    drop(v);
    app::post(app::Ui::Runs);
}
/// Ce urmeaza dupa un mesaj; `None`: nu mai e nimic de aratat.
fn next(was: Option<(f32, How)>, part: Option<f32>, state: Option<u32>) -> Option<(f32, How)> {
    let (p, how) = was.unwrap_or_default();
    // un numar trimis cand nu se stia cat mai e inseamna ca acum se stie
    if let Some(n) = part { return Some((n.clamp(0., 1.), if how == How::Busy { How::Going } else { how })) }
    let how = match state? { 1 => How::Busy, 2 => How::Going, 4 => How::Failed, 8 => How::Paused, _ => return None };
    Some((p, how))
}
/// Pictograma e a aplicatiei, care o sterge imediat ce raspundem: o copiem acum.
unsafe fn put(h: isize, icon: isize) {
    let pix = if icon == 0 { None } else { apps::from_icon(HICON(icon as _)).map(|p| small(p, SIDE)) };
    #[cfg(feature = "probe")]
    crate::log(&format!("SEMN {h:x} {:?}", pix.as_ref().map(|p| (p.w, p.h))));
    let pid = owner(h);
    let mut v = ALL.lock().unwrap();
    let old = v.iter().position(|t| t.h == h).map(|i| v.remove(i));
    if old.is_none() && pix.is_none() { return }
    if let Some(pix) = pix { if pid != 0 { v.push(Tag { h, pid, pix }) } }
    save(&v);
    drop(v);
    app::post(app::Ui::Tags);
}
/// Media patratelelor: o pictograma de 256 tine un sfert de MB si oricum se vede la 18 puncte.
fn small(p: Pix, side: u32) -> Pix {
    let k = p.w.max(p.h) / side;
    if k < 2 { return p }
    let (w, h) = ((p.w / k).max(1), (p.h / k).max(1));
    let mut data = Vec::with_capacity((w * h * 4) as usize);
    for y in 0..h { for x in 0..w {
        let (x0, x1, y0, y1) = (x * p.w / w, (x + 1) * p.w / w, y * p.h / h, (y + 1) * p.h / h);
        let mut s = [0u32; 4];
        for j in y0..y1 { for i in x0..x1 { let at = ((j * p.w + i) * 4) as usize; for (s, b) in s.iter_mut().zip(&p.data[at..at + 4]) { *s += *b as u32 } } }
        let n = (x1 - x0) * (y1 - y0);
        data.extend(s.map(|s| ((s + n / 2) / n) as u8));
    } }
    Pix { w, h, data }
}

fn file() -> Option<PathBuf> {
    // probele nu se uita la semnele tale si nu scriu peste ele
    #[cfg(feature = "probe")]
    if std::env::var_os("ABUR_DEMO").is_some() { return std::env::var_os("ABUR_SEMNE").map(|p| p.into()) }
    Some(sys::here().join("semne.bin"))
}
fn save(v: &[Tag]) {
    let Some(f) = file() else { return };
    let _ = if v.is_empty() { std::fs::remove_file(f) } else { std::fs::write(f, write(v)) };
}
fn write(v: &[Tag]) -> Vec<u8> {
    let mut b = vec![];
    for t in v { b.extend((t.h as i64).to_le_bytes()); for n in [t.pid, t.pix.w, t.pix.h] { b.extend(n.to_le_bytes()) } b.extend(&t.pix.data) }
    b
}
/// Un fisier taiat la jumatate da doar ce e intreg.
fn read(mut b: &[u8]) -> Vec<Tag> {
    let mut v = vec![];
    while b.len() >= 20 {
        let n = |at: usize| u32::from_le_bytes(b[at..at + 4].try_into().unwrap());
        let (h, pid, pw, ph) = (i64::from_le_bytes(b[..8].try_into().unwrap()) as isize, n(8), n(12), n(16));
        if pw == 0 || ph == 0 || pw >= SIDE * 2 || ph >= SIDE * 2 { break }
        let len = (pw * ph * 4) as usize;
        let Some(data) = b.get(20..20 + len) else { break };
        v.push(Tag { h, pid, pix: Pix { w: pw, h: ph, data: data.to_vec() } });
        b = &b[20 + len..];
    }
    v
}

#[cfg(test)]
mod tests {
    use super::*;
    fn one(w: u32, h: u32, c: u8) -> Pix { Pix { w, h, data: vec![c; (w * h * 4) as usize] } }
    #[test] fn comes_back_from_the_file() {
        let v = vec![Tag { h: 0x1809a4, pid: 77, pix: one(16, 16, 9) }, Tag { h: -5, pid: 1, pix: one(51, 51, 200) }];
        let b = write(&v);
        let back = read(&b);
        assert_eq!(back.iter().map(|t| (t.h, t.pid, t.pix.w, t.pix.data.len())).collect::<Vec<_>>(), [(0x1809a4, 77, 16, 1024), (-5, 1, 51, 51 * 51 * 4)]);
        assert!(back[1].pix.data.iter().all(|c| *c == 200));
        // taiat, gol sau plin cu altceva
        assert_eq!(read(&b[..b.len() - 1]).len(), 1);
        assert_eq!(read(&[]).len(), 0);
        assert_eq!(read(&[255; 64]).len(), 0);
    }
    #[test] fn progress_follows_the_app() {
        let n = |w, p, s| next(w, p, s);
        assert_eq!(n(None, Some(0.37), None), Some((0.37, How::Going)));
        assert_eq!(n(None, None, Some(1)), Some((0., How::Busy)));
        assert_eq!(n(Some((0., How::Busy)), Some(0.2), None), Some((0.2, How::Going)));
        // pe pauza ramane pe pauza, chiar daca mai vine un numar
        assert_eq!(n(Some((0.5, How::Paused)), Some(0.51), None), Some((0.51, How::Paused)));
        assert_eq!(n(Some((0.5, How::Paused)), None, Some(2)), Some((0.5, How::Going)));
        assert_eq!(n(Some((1., How::Going)), None, Some(0)), None);
        assert_eq!(n(None, None, Some(0)), None);
    }
    #[test] fn big_pictures_are_made_small() {
        let p = small(one(256, 256, 120), SIDE);
        assert_eq!((p.w, p.h, p.data.len()), (51, 51, 51 * 51 * 4));
        assert!(p.data.iter().all(|c| *c == 120));
        // cele mici raman cum sunt
        assert_eq!(small(one(48, 48, 1), SIDE).w, 48);
        assert_eq!(small(one(95, 20, 1), SIDE).w, 95);
        // alb langa transparent: pe margine iese jumatate
        let mut q = one(96, 96, 0);
        for y in 0..96 { for x in 0..47 { for k in 0..4 { q.data[(y * 96 + x) * 4 + k] = 255 } } }
        let q = small(q, SIDE);
        assert_eq!([q.data[22 * 4], q.data[23 * 4], q.data[24 * 4]], [255, 128, 0]);
    }
}
