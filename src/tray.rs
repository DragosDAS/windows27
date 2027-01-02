//! Pictogramele sistem, primite direct de la aplicatii.
//! O aplicatie isi trimite pictograma ferestrei "Shell_TrayWnd". Punem una a noastra, invizibila, in fata
//! celei din Explorer: tinem minte ce trece pe aici si dam totul mai departe, deci Windows ramane la zi.
//! Are firul ei, ca o aplicatie sa nu astepte niciodata dupa desenele noastre.
use crate::{app, badge, gfx::Pix, sys};
use std::sync::atomic::{AtomicBool, AtomicIsize, AtomicPtr, Ordering::*};
use std::sync::Mutex;
use windows::core::*;
use windows::Win32::Foundation::*;
use windows::Win32::System::DataExchange::COPYDATASTRUCT;
use windows::Win32::System::LibraryLoader::GetModuleHandleW;
use windows::Win32::UI::Shell::{SHAppBarMessage, ABM_SETPOS, APPBARDATA};
use windows::Win32::UI::WindowsAndMessaging::*;

#[derive(Clone, Default, PartialEq)]
struct Id { h: isize, uid: u32, guid: [u8; 16] }
#[derive(Clone, Default)]
struct Ico { id: Id, /** numele programului, fara folder: la fiecare versiune noua folderul poate fi altul */ exe: String, msg: u32, ver: u32, tip: String, hidden: bool, icon: isize }
/// Ce ajunge la desen. `key`: cum o recunoastem si dupa o repornire.
#[derive(Clone)]
pub struct Shown { id: Id, pub key: String, pub tip: String, pub pix: Option<Pix> }
impl Shown { pub fn is(&self, o: &Shown) -> bool { same(&self.id, &o.id) } }

static ALL: Mutex<Vec<Ico>> = Mutex::new(vec![]);
static EARLY: AtomicIsize = AtomicIsize::new(0);
static WND: AtomicIsize = AtomicIsize::new(0);
/// Lista e pe ecran, deci schimbarile trebuie desenate.
pub static OPEN: AtomicBool = AtomicBool::new(false);
/// Cele tinute in dock: si schimbarile lor trebuie desenate.
static KEEP: Mutex<Vec<String>> = Mutex::new(vec![]);
/// Am spus deja ca s-a schimbat ceva, iar dockul inca nu s-a uitat.
static TOLD: AtomicBool = AtomicBool::new(false);
pub fn keep(v: &[String]) { *KEEP.lock().unwrap() = v.to_vec() }
pub fn heard() { TOLD.store(false, SeqCst) }
fn kept(exe: &str) -> bool { KEEP.lock().unwrap().iter().any(|k| k.split('|').next() == Some(exe)) }
/// Unde s-a dat ultimul clic: acolo isi deschid unele aplicatii fereastra.
static LAST: Mutex<(Option<Id>, POINT)> = Mutex::new((None, POINT { x: 0, y: 0 }));

pub fn start() {
    let _ = std::thread::Builder::new().stack_size(128 * 1024).spawn(|| unsafe {
        let Ok(me) = GetModuleHandleW(None) else { return };
        let c = WNDCLASSW { lpfnWndProc: Some(host), hInstance: me.into(), lpszClassName: w!("Shell_TrayWnd"), ..Default::default() };
        RegisterClassW(&c);
        let Ok(h) = CreateWindowExW(WS_EX_TOOLWINDOW | WS_EX_TOPMOST | WS_EX_NOACTIVATE, w!("Shell_TrayWnd"), None, WS_POPUP, 0, 0, 0, 0, None, None, Some(me.into()), None) else { return };
        let _ = ChangeWindowMessageFilterEx(h, WM_COPYDATA, MSGFLT_ALLOW, None);
        badge::join(h, me.into());
        WND.store(h.0 as isize, SeqCst);
        front();
        // "bara a fost refacuta": aplicatiile isi trimit din nou pictogramele, acum la noi
        let _ = SendNotifyMessageW(HWND_BROADCAST, RegisterWindowMessageW(w!("TaskbarCreated")), WPARAM(0), LPARAM(0));
        // in primele secunde raspund toate aplicatiile deodata, deci verificam des; apoi deloc
        SetTimer(Some(h), 1, 50, None);
        let mut m = MSG::default();
        while GetMessageW(&mut m, None, 0, 0).as_bool() { DispatchMessageW(&m); }
    });
}
/// Aplicatiile gasesc prima fereastra din stiva, deci ramanem deasupra celei din Explorer.
pub fn front() {
    let h = WND.load(SeqCst);
    if h != 0 { unsafe { let _ = SetWindowPos(HWND(h as _), Some(HWND_TOPMOST), 0, 0, 0, 0, SWP_NOMOVE | SWP_NOSIZE | SWP_NOACTIVATE); } }
}
/// O aplicatie si-a luat pictograma: poate s-a inchis, iar daca statea ascunsa nu aflam altfel.
const GONE: usize = 2;
const PLACE: u32 = 0xBFF0;
static BAR: AtomicPtr<APPBARDATA> = AtomicPtr::new(std::ptr::null_mut());
/// Cere un loc la marginea ecranului. Prin fereastra noastra, Explorer raspunde "da" si nu face nimic: memoria comuna e
/// a procesului nostru, nu a lui. Asa ca firul ei se da o clipa in spatele barei lui.
pub fn claim(d: &mut APPBARDATA) {
    let h = WND.load(SeqCst);
    if h == 0 { unsafe { SHAppBarMessage(ABM_SETPOS, d); } return }
    BAR.store(d, SeqCst);
    unsafe { SendMessageW(HWND(h as _), PLACE, None, None); }
    BAR.store(std::ptr::null_mut(), SeqCst);
}
pub fn close() { let h = WND.swap(0, SeqCst); if h != 0 { unsafe { let _ = SendMessageW(HWND(h as _), WM_CLOSE, None, None); } } }

unsafe extern "system" fn host(h: HWND, m: u32, w: WPARAM, l: LPARAM) -> LRESULT {
    match m {
        WM_COPYDATA if l.0 != 0 => {
            let c = &*(l.0 as *const COPYDATASTRUCT);
            let b = if c.lpData.is_null() { &[][..] } else { std::slice::from_raw_parts(c.lpData as *const u8, c.cbData as usize) };
            if c.dwData == 3 { if let Some(r) = place(b) { return r } }
            let real = forward(m, w, l);
            if c.dwData == 1 && b.len() > 8 && u(b, 4) == 2 { SetTimer(Some(h), GONE, 1500, None); }
            return if c.dwData == 1 && take(b) { LRESULT(1) } else { real };
        }
        WM_TIMER if w.0 == GONE => { let _ = KillTimer(Some(h), GONE); if badge::tidy() { app::post(app::Ui::Tags) } return LRESULT(0) }
        WM_TIMER => { front(); if EARLY.fetch_add(1, SeqCst) > 200 { let _ = KillTimer(Some(h), 1); } return LRESULT(0) }
        WM_CLOSE => { badge::leave(h); let _ = DestroyWindow(h); return LRESULT(0) }
        WM_DESTROY => { PostQuitMessage(0); return LRESULT(0) }
        PLACE => {
            let d = BAR.swap(std::ptr::null_mut(), SeqCst);
            if !d.is_null() {
                let _ = SetWindowPos(h, Some(HWND_BOTTOM), 0, 0, 0, 0, SWP_NOMOVE | SWP_NOSIZE | SWP_NOACTIVATE);
                SHAppBarMessage(ABM_SETPOS, d);
                front();
            }
            return LRESULT(0);
        }
        WM_COMMAND => return forward(m, w, l),
        _ if m >= WM_USER && m < 0xC000 => return forward(m, w, l),
        _ => {}
    }
    DefWindowProcW(h, m, w, l)
}
unsafe fn forward(m: u32, w: WPARAM, l: LPARAM) -> LRESULT {
    let Some(t) = sys::taskbar() else { return LRESULT(0) };
    let mut r = 0usize;
    SendMessageTimeoutW(t, m, w, l, SMTO_ABORTIFHUNG | SMTO_BLOCK, 3000, Some(&mut r));
    // Explorer se ridica singur in fata cand primeste ceva
    if m == WM_COPYDATA { front() }
    LRESULT(r as isize)
}
fn u(b: &[u8], at: usize) -> u32 { b.get(at..at + 4).map_or(0, |x| u32::from_le_bytes(x.try_into().unwrap())) }
fn guid(b: &[u8], at: usize) -> [u8; 16] { b.get(at..at + 16).map_or([0; 16], |x| x.try_into().unwrap()) }
fn same(a: &Id, b: &Id) -> bool { if a.guid != [0; 16] || b.guid != [0; 16] { a.guid == b.guid } else { a.h == b.h && a.uid == b.uid } }

/// Structura e cea pe 32 de biti, aceeasi pentru orice aplicatie.
unsafe fn take(b: &[u8]) -> bool {
    if b.len() < 296 || u(b, 0) != 0x34753423 { return false }
    let (op, f) = (u(b, 4), u(b, 20));
    let id = Id { h: u(b, 12) as i32 as isize, uid: u(b, 16), guid: if f & 0x20 != 0 { guid(b, 944) } else { [0; 16] } };
    #[cfg(feature = "probe")]
    { let mut pid = 0; GetWindowThreadProcessId(HWND(id.h as _), Some(&mut pid)); crate::log(&format!("T op={op} f={f:x} pid={pid} h={:x} uid={} icon={:x} g={}", id.h, id.uid, u(b, 28), id.guid != [0; 16])) }
    let mut v = ALL.lock().unwrap();
    let at = v.iter().position(|i| same(&i.id, &id));
    let mut exe = String::new();
    let ok = match (op, at) {
        (0 | 1, at) => {
            // o modificare pentru ceva nevazut inca e buna daca spune si cum raspundem la clic
            if at.is_none() && op == 1 && f & 1 == 0 { return false }
            let n = at.unwrap_or_else(|| { v.push(Ico { id: id.clone(), ..Default::default() }); v.len() - 1 });
            let i = &mut v[n];
            if id.h != 0 { i.id.h = id.h; i.id.uid = id.uid }
            if i.exe.is_empty() { i.exe = program(i.id.h) }
            exe = i.exe.clone();
            if f & 1 != 0 { i.msg = u(b, 24) }
            if f & 2 != 0 {
                if i.icon != 0 { let _ = DestroyIcon(HICON(i.icon as _)); }
                i.icon = CopyIcon(HICON(u(b, 28) as i32 as isize as _)).map_or(0, |x| x.0 as isize);
            }
            if f & 4 != 0 { let t: Vec<u16> = b[32..288].chunks(2).map(|c| u16::from_le_bytes([c[0], c[1]])).take_while(|c| *c != 0).collect(); i.tip = String::from_utf16_lossy(&t) }
            if f & 8 != 0 && u(b, 292) & 1 != 0 { i.hidden = u(b, 288) & 1 != 0 }
            true
        }
        (2, Some(n)) => { let i = v.remove(n); exe = i.exe; if i.icon != 0 { let _ = DestroyIcon(HICON(i.icon as _)); } true }
        (4, Some(n)) => { v[n].ver = u(b, 808); true }
        _ => false,
    };
    drop(v);
    if ok && op < 3 && (OPEN.load(SeqCst) || kept(&exe)) && !TOLD.swap(true, SeqCst) { app::post(app::Ui::Tray) }
    ok
}
/// Programul unei pictograme, doar numele lui.
fn program(h: isize) -> String {
    let mut pid = 0;
    unsafe { GetWindowThreadProcessId(HWND(h as _), Some(&mut pid)); }
    let p = sys::exe_of(pid);
    p.rsplit('\\').next().unwrap_or("").to_lowercase()
}
fn key(i: &Ico) -> String {
    if i.id.guid == [0; 16] { format!("{}|{}", i.exe, i.id.uid) } else { format!("{}|{}", i.exe, i.id.guid.iter().map(|b| format!("{b:02x}")).collect::<String>()) }
}
/// Care dintre cele tinute in dock sunt acum pornite, in ordinea lor. Unele programe isi schimba numarul pictogramei la
/// fiecare pornire: daca au una singura, tot aceea e.
pub fn near(keys: &[String]) -> Vec<(String, Shown)> {
    let all = list();
    let at = pair(keys, &all.iter().map(|s| s.key.as_str()).collect::<Vec<_>>());
    at.into_iter().zip(keys).filter_map(|(i, k)| Some((k.clone(), all[i?].clone()))).collect()
}
fn pair(keys: &[String], all: &[&str]) -> Vec<Option<usize>> {
    let exe = |k: &str| k.split('|').next().unwrap_or("").to_string();
    let mut v: Vec<Option<usize>> = keys.iter().map(|k| all.iter().position(|a| a == k)).collect();
    for (n, k) in keys.iter().enumerate() {
        if v[n].is_some() { continue }
        let mine: Vec<usize> = (0..all.len()).filter(|i| exe(all[*i]) == exe(k)).collect();
        if let [i] = mine[..] { if !v.contains(&Some(i)) { v[n] = Some(i) } }
    }
    v
}
/// Ferestrele de pe ecran, ca sa stim dupa aceea ce a aparut.
pub fn seen() -> Vec<isize> {
    unsafe extern "system" fn each(h: HWND, l: LPARAM) -> BOOL { if IsWindowVisible(h).as_bool() { (*(l.0 as *mut Vec<isize>)).push(h.0 as isize) } TRUE }
    let mut v: Vec<isize> = vec![];
    unsafe { let _ = EnumWindows(Some(each), LPARAM(&mut v as *mut _ as isize)); }
    v
}
/// E deschis meniul pictogramei? Poate fi cel din Windows sau o fereastra mica a ei, aparuta langa locul clicului.
pub fn menu(was: &[isize], p: POINT) -> Option<isize> {
    seen().into_iter().filter(|h| !was.contains(h)).find(|h| unsafe {
        let (h, mut r, mut pid) = (HWND(*h as _), RECT::default(), 0);
        GetWindowThreadProcessId(h, Some(&mut pid));
        if pid == std::process::id() || GetWindowRect(h, &mut r).is_err() { return false }
        if sys::class_of(h) == "#32768" { return true }
        let (w, t) = (r.right - r.left, r.bottom - r.top);
        w > 20 && t > 20 && w < 700 && p.x >= r.left - 16 && p.x <= r.right + 16 && p.y >= r.top - 16 && p.y <= r.bottom + 16
    })
}
/// "Unde e pictograma mea?" -> unde ai dat clic.
fn place(b: &[u8]) -> Option<LRESULT> {
    if b.len() < 40 { return None }
    let id = Id { h: u(b, 16) as i32 as isize, uid: u(b, 20), guid: guid(b, 24) };
    let (last, p) = &*LAST.lock().unwrap();
    if !same(last.as_ref()?, &id) { return None }
    let d = if u(b, 4) == 1 { -12 } else { 12 };
    Some(LRESULT((((p.y + d) as u16 as u32) << 16 | (p.x + d) as u16 as u32) as isize))
}

pub fn list() -> Vec<Shown> {
    let mut v = ALL.lock().unwrap();
    // aplicatiile cazute nu isi mai sterg singure pictograma
    v.retain(|i| unsafe { let ok = IsWindow(Some(HWND(i.id.h as _))).as_bool(); if !ok && i.icon != 0 { let _ = DestroyIcon(HICON(i.icon as _)); } ok });
    v.iter().filter(|i| !i.hidden && i.icon != 0).map(|i| Shown { id: i.id.clone(), key: key(i), tip: i.tip.replace("\r", "").replace('\n', "  ·  ").trim().to_string(), pix: unsafe { crate::apps::from_icon(HICON(i.icon as _)) } }).collect()
}
#[derive(Clone, Copy, PartialEq)]
pub enum Click { Left, Double, Right }
pub fn click(s: &Shown, c: Click) {
    let Some(i) = ALL.lock().unwrap().iter().find(|i| same(&i.id, &s.id)).cloned() else { return };
    let (h, p) = (HWND(i.id.h as _), sys::cursor());
    *LAST.lock().unwrap() = (Some(i.id.clone()), p);
    unsafe {
        let mut pid = 0;
        GetWindowThreadProcessId(h, Some(&mut pid));
        // altfel meniul ei nu s-ar inchide cand dai clic in alta parte
        let _ = AllowSetForegroundWindow(pid);
        let send = |m: u32| {
            let (w, l) = if i.ver >= 4 { ((p.y as u16 as usize) << 16 | p.x as u16 as usize, ((i.id.uid & 0xffff) << 16 | m) as isize) } else { (i.id.uid as usize, m as isize) };
            if let Err(e) = SendNotifyMessageW(h, i.msg, WPARAM(w), LPARAM(l)) { crate::log(&format!("pictograma {}: {e}", i.tip)) }
        };
        match c {
            Click::Left => { send(WM_LBUTTONDOWN); send(WM_LBUTTONUP); if i.ver >= 3 { send(WM_USER) } }
            Click::Double => { send(WM_LBUTTONDBLCLK); send(WM_LBUTTONUP) }
            Click::Right => { send(WM_RBUTTONDOWN); send(WM_RBUTTONUP); if i.ver >= 3 { send(WM_CONTEXTMENU) } }
        }
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    #[test] fn kept_icons_are_found_again() {
        let k = |v: &[&str]| v.iter().map(|s| s.to_string()).collect::<Vec<_>>();
        // aceeasi, oriunde ar fi in lista
        assert_eq!(pair(&k(&["steam.exe|1", "a.exe|7"]), &["x.exe|1", "a.exe|7", "steam.exe|1"]), [Some(2), Some(1)]);
        // alt numar dupa repornire, dar e singura a programului
        assert_eq!(pair(&k(&["chat.exe|3"]), &["chat.exe|9", "x.exe|3"]), [Some(0)]);
        // doua ale aceluiasi program: nu ghicim
        assert_eq!(pair(&k(&["p.exe|3"]), &["p.exe|1", "p.exe|2"]), [None]);
        // una tinuta de doua ori, sau un program oprit
        assert_eq!(pair(&k(&["p.exe|1", "p.exe|5", "gone.exe|1"]), &["p.exe|1"]), [Some(0), None, None]);
    }
}
