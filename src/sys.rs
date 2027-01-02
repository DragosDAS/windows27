//! Tot ce tine de Windows: taskbar, ferestre deschise, ecran complet, energie, meniuri.
use std::path::PathBuf;
use std::sync::atomic::{AtomicBool, AtomicU32, Ordering::SeqCst};
use windows::core::*;
use windows::Win32::Foundation::*;
use windows::Win32::Graphics::Dwm::*;
use windows::Win32::Graphics::Gdi::*;
use windows::Win32::System::Com::CoTaskMemFree;
use windows::Win32::System::LibraryLoader::*;
use windows::Win32::System::Power::*;
use windows::Win32::System::Registry::*;
use windows::Win32::System::Threading::*;
use windows::Win32::UI::Accessibility::{SetWinEventHook, UnhookWinEvent, HWINEVENTHOOK};
use windows::Win32::UI::Input::KeyboardAndMouse::*;
use windows::Win32::UI::Shell::*;
use windows::Win32::UI::WindowsAndMessaging::*;

pub fn wide(s: &str) -> Vec<u16> { s.encode_utf16().chain([0]).collect() }
pub fn here() -> PathBuf { std::env::current_exe().ok().and_then(|p| p.parent().map(|p| p.to_path_buf())).unwrap_or_default() }

/// Bara din Explorer. Fereastra noastra cu acelasi nume (vezi tray.rs) nu are zona de notificari.
pub fn taskbar() -> Option<HWND> {
    unsafe {
        let mut h = None;
        loop {
            h = FindWindowExW(None, h, w!("Shell_TrayWnd"), None).ok();
            if FindWindowExW(Some(h?), None, w!("TrayNotifyWnd"), None).is_ok() { return h }
        }
    }
}
/// Bara principala si cele de pe celelalte monitoare.
fn bars() -> Vec<HWND> {
    let (mut v, mut h): (Vec<HWND>, _) = (taskbar().into_iter().collect(), None);
    unsafe { while let Ok(x) = FindWindowExW(None, h, w!("Shell_SecondaryTrayWnd"), None) { v.push(x); h = Some(x) } }
    v
}
pub fn is_bar(h: HWND) -> bool { Some(h) == taskbar() || class_of(h) == "Shell_SecondaryTrayWnd" }
/// Fara sa asteptam: barele sunt ale altui program, care poate fi blocat.
pub fn taskbar_show(on: bool) { for h in bars() { unsafe { let _ = ShowWindowAsync(h, if on { SW_SHOWNOACTIVATE } else { SW_HIDE }); } } }
/// Explorer isi arata singur barele inapoi: cand conectezi un monitor, cand o aplicatie isi pune iconita. Un fir mic le
/// ascunde pe loc, oricat de ocupata ar fi restul aplicatiei. Chemata din nou dupa ce a repornit Explorer.
static KEEP: AtomicBool = AtomicBool::new(false);
static KEEPER: AtomicU32 = AtomicU32::new(0);
pub fn taskbar_keep() {
    KEEP.store(true, SeqCst);
    unsafe extern "system" fn shown(_: HWINEVENTHOOK, _: u32, h: HWND, obj: i32, _: i32, _: u32, _: u32) {
        if obj == 0 && KEEP.load(SeqCst) && is_bar(h) { let _ = ShowWindowAsync(h, SW_HIDE); }
    }
    unsafe extern "system" fn made(_: HWINEVENTHOOK, _: u32, h: HWND, obj: i32, _: i32, _: u32, _: u32) { if obj == 0 { crate::files::take::born(h) } }
    let t = KEEPER.load(SeqCst);
    if t != 0 { unsafe { let _ = PostThreadMessageW(t, WM_APP, WPARAM(0), LPARAM(0)); } return }
    let _ = std::thread::Builder::new().stack_size(64 * 1024).spawn(|| unsafe {
        KEEPER.store(GetCurrentThreadId(), SeqCst);
        // tot el vede si ferestrele abia create: cele cu foldere ale lui Explorer se deschid la noi
        SetWinEventHook(EVENT_OBJECT_CREATE, EVENT_OBJECT_CREATE, None, Some(made), 0, 0, WINEVENT_OUTOFCONTEXT | WINEVENT_SKIPOWNPROCESS);
        let mut m = MSG::default();
        loop {
            let mut pid = 0;
            let tid = taskbar().map_or(0, |h| GetWindowThreadProcessId(h, Some(&mut pid)));
            let k = SetWinEventHook(EVENT_OBJECT_SHOW, EVENT_OBJECT_SHOW, None, Some(shown), pid, tid, WINEVENT_OUTOFCONTEXT);
            if KEEP.load(SeqCst) { taskbar_show(false) }
            loop { if !GetMessageW(&mut m, None, 0, 0).as_bool() { return } if m.hwnd.is_invalid() && m.message == WM_APP { break } DispatchMessageW(&m); }
            let _ = UnhookWinEvent(k);
        }
    });
}
/// Desktopul Windows asa cum era inainte de noi.
pub fn restore() { KEEP.store(false, SeqCst); taskbar_show(true); taskbar_auto(false); bin_ours(false); }

/// Un monitor: dreptunghiul intreg, scara, si numele dupa care il recunoastem cand revine.
#[derive(Clone, PartialEq)]
pub struct Mon { pub id: HMONITOR, pub name: [u16; 32], pub m: RECT, pub s: f32 }
fn mon(id: HMONITOR) -> Option<(Mon, RECT)> {
    unsafe {
        let mut i = MONITORINFOEXW { monitorInfo: MONITORINFO { cbSize: size_of::<MONITORINFOEXW>() as u32, ..Default::default() }, ..Default::default() };
        if !GetMonitorInfoW(id, &mut i as *mut _ as _).as_bool() { return None }
        let (mut x, mut y) = (96, 96);
        let _ = windows::Win32::UI::HiDpi::GetDpiForMonitor(id, windows::Win32::UI::HiDpi::MDT_EFFECTIVE_DPI, &mut x, &mut y);
        Some((Mon { id, name: i.szDevice, m: i.monitorInfo.rcMonitor, s: x as f32 / 96. }, i.monitorInfo.rcWork))
    }
}
fn screens() -> Vec<(Mon, RECT)> {
    unsafe extern "system" fn cb(h: HMONITOR, _: HDC, _: *mut RECT, l: LPARAM) -> BOOL { (*(l.0 as *mut Vec<HMONITOR>)).push(h); BOOL(1) }
    let mut v: Vec<HMONITOR> = vec![];
    unsafe { let _ = EnumDisplayMonitors(None, None, Some(cb), LPARAM(&mut v as *mut _ as isize)); }
    v.into_iter().filter_map(mon).collect()
}
/// Toate monitoarele, cel principal primul; coltul lui e mereu in 0,0.
#[cfg(feature = "probe")]
pub static FAKE: std::sync::atomic::AtomicUsize = std::sync::atomic::AtomicUsize::new(0);
pub fn monitors() -> Vec<Mon> {
    let mut v: Vec<Mon> = screens().into_iter().map(|x| x.0).collect();
    v.sort_by_key(|m| ((m.m.left, m.m.top) != (0, 0), m.m.left, m.m.top));
    #[cfg(feature = "probe")]
    if v.len() == 1 && FAKE.load(std::sync::atomic::Ordering::SeqCst) == 3 { v.push(Mon { m: RECT { left: -1920, top: 0, right: 0, bottom: 1080 }, name: [1; 32], ..v[0].clone() }) }
    #[cfg(feature = "probe")]
    if v.len() > 1 { match FAKE.load(std::sync::atomic::Ordering::SeqCst) { 1 => { v.pop(); } 2 => v.last_mut().unwrap().s = 1.25, _ => {} } }
    v
}
/// Monitorul principal: dreptunghi complet si scara.
pub fn primary() -> (RECT, f32) {
    unsafe {
        let m = MonitorFromPoint(POINT { x: 0, y: 0 }, MONITOR_DEFAULTTOPRIMARY);
        let mut i = MONITORINFO { cbSize: size_of::<MONITORINFO>() as u32, ..Default::default() };
        let _ = GetMonitorInfoW(m, &mut i);
        let (mut x, mut y) = (96, 96);
        let _ = windows::Win32::UI::HiDpi::GetDpiForMonitor(m, windows::Win32::UI::HiDpi::MDT_EFFECTIVE_DPI, &mut x, &mut y);
        (i.rcMonitor, x as f32 / 96.)
    }
}

/// Ne inscriem doar ca sa aflam cand intra ceva pe ecran complet; nu ocupam loc.
pub fn appbar(hwnd: HWND, msg: u32, on: bool) {
    unsafe {
        let mut d = APPBARDATA { cbSize: size_of::<APPBARDATA>() as u32, hWnd: hwnd, uCallbackMessage: msg, ..Default::default() };
        SHAppBarMessage(if on { ABM_NEW } else { ABM_REMOVE }, &mut d);
    }
}
/// O fasie de la marginea ecranului doar pentru `h`: ferestrele maximizate se opresc la ea. Explorer o tine minte, deci
/// nu ne certam cu el. `edge`: jos, sus, stanga, dreapta; `had`: avea deja una.
pub fn claim(h: HWND, edge: u32, had: bool, a: Option<RECT>) {
    unsafe {
        let mut d = APPBARDATA { cbSize: size_of::<APPBARDATA>() as u32, hWnd: h, ..Default::default() };
        let Some(a) = a else { SHAppBarMessage(ABM_REMOVE, &mut d); return };
        if !had { SHAppBarMessage(ABM_NEW, &mut d); }
        (d.uEdge, d.rc) = ([ABE_BOTTOM, ABE_TOP, ABE_LEFT, ABE_RIGHT][edge as usize & 3], a);
        crate::tray::claim(&mut d);
    }
}
/// Cat suntem porniti, bara din Explorer "se ascunde singura": asa chiar el lasa tot ecranul ferestrelor maximizate.
/// Daca am schimba noi spatiul de lucru, el l-ar pune la loc si ne-am certa la nesfarsit.
/// Fisierul spune ca setarea e schimbata de noi, ca sa o punem la loc si dupa o cadere sau o pana de curent.
pub fn taskbar_auto(on: bool) {
    if taskbar().is_none() { return }
    let ask = |m: u32, v: u32| unsafe { SHAppBarMessage(m, &mut APPBARDATA { cbSize: size_of::<APPBARDATA>() as u32, lParam: LPARAM(v as isize), ..Default::default() }) as u32 };
    let (now, mark) = (ask(ABM_GETSTATE, 0), here().join("abur.bara"));
    if on {
        if now & ABS_AUTOHIDE == 0 && std::fs::write(&mark, "").is_ok() { ask(ABM_SETSTATE, now | ABS_AUTOHIDE); }
    } else if mark.exists() {
        ask(ABM_SETSTATE, now & !ABS_AUTOHIDE);
        let _ = std::fs::remove_file(mark);
    }
}
/// "Efecte de transparenta" din Setari. Oprit inseamna ca Windows da negru in loc de blur.
pub fn transparency() -> bool {
    let (mut v, mut n) = (1u32, 4u32);
    unsafe { let _ = RegGetValueW(HKEY_CURRENT_USER, w!("Software\\Microsoft\\Windows\\CurrentVersion\\Themes\\Personalize"), w!("EnableTransparency"), RRF_RT_REG_DWORD, None, Some(&mut v as *mut _ as _), Some(&mut n)); }
    v != 0
}
/// Culoarea aleasa in Windows, deschisa cat sa se vada bine pe sticla inchisa.
pub fn accent() -> u32 {
    let (mut v, mut n) = (0u32, 4u32);
    let ok = unsafe { RegGetValueW(HKEY_CURRENT_USER, w!("Software\\Microsoft\\Windows\\DWM"), w!("AccentColor"), RRF_RT_REG_DWORD, None, Some(&mut v as *mut _ as _), Some(&mut n)).is_ok() };
    if !ok { return 0x8fc7ff }
    // Windows o scrie pe dos: albastru, verde, rosu
    let c = [v & 255, v >> 8 & 255, v >> 16 & 255].map(|x| x as f32);
    let k = ((168. - (0.3 * c[0] + 0.59 * c[1] + 0.11 * c[2])) / (255. - (0.3 * c[0] + 0.59 * c[1] + 0.11 * c[2])).max(1.)).clamp(0., 1.);
    c.iter().fold(0, |a, x| a << 8 | (x + (255. - x) * k).round() as u32)
}
/// Un joc tine cursorul ascuns sau inchis in fereastra lui.
pub fn playing() -> bool {
    unsafe {
        let mut c = CURSORINFO { cbSize: size_of::<CURSORINFO>() as u32, ..Default::default() };
        if GetCursorInfo(&mut c).is_ok() && c.flags.0 & 1 == 0 { return true }
        let mut r = RECT::default();
        GetClipCursor(&mut r).is_ok() && r.right - r.left < GetSystemMetrics(SM_CXVIRTUALSCREEN)
    }
}

pub fn class_of(h: HWND) -> String {
    let mut b = [0u16; 64];
    let n = unsafe { GetClassNameW(h, &mut b) } as usize;
    String::from_utf16_lossy(&b[..n])
}
pub fn title_of(h: HWND) -> String {
    let mut b = [0u16; 256];
    let n = unsafe { GetWindowTextW(h, &mut b) } as usize;
    String::from_utf16_lossy(&b[..n])
}
fn desktop_class(c: &str) -> bool { matches!(c, "Progman" | "WorkerW" | "Shell_TrayWnd" | "Shell_SecondaryTrayWnd") }
pub fn is_desktop(h: HWND) -> bool { matches!(class_of(h).as_str(), "Progman" | "WorkerW") }

#[derive(Clone, Copy, PartialEq, Debug)]
pub enum Cover { None, Touch, Maximized, Fullscreen }
/// Un browser maximizat isi trece clipul pe tot ecranul fara sa iasa din maximizat: doar isi scoate rama. Cele cu
/// WS_POPUP n-au avut-o niciodata, deci la ele nu inseamna nimic.
fn bare(h: HWND) -> bool { unsafe { GetWindowLongPtrW(h, GWL_STYLE) as u32 & (WS_CAPTION.0 | WS_THICKFRAME.0 | WS_POPUP.0) == 0 } }
/// Cat ocupa o fereastra din monitorul ei: 0 o parte, 1 maximizata, 2 tot, peste orice.
pub fn reach(h: HWND) -> u8 {
    unsafe {
        let (mut w, mut i) = (RECT::default(), MONITORINFO { cbSize: size_of::<MONITORINFO>() as u32, ..Default::default() });
        let _ = (GetWindowRect(h, &mut w), GetMonitorInfoW(MonitorFromWindow(h, MONITOR_DEFAULTTONEAREST), &mut i));
        let (z, m) = (IsZoomed(h).as_bool(), i.rcMonitor);
        if w.left <= m.left && w.top <= m.top && w.right >= m.right && w.bottom >= m.bottom && (!z || bare(h)) { 2 } else { z as u8 }
    }
}
/// Ce acopera acum fiecare monitor, indiferent ce fereastra e activa: (monitorul, dreptunghiul lui, locul dock-ului).
/// Touch = o fereastra obisnuita ajunge peste locul dock-ului.
pub fn covers(v: &[(HMONITOR, RECT, RECT)]) -> Vec<Cover> {
    let mut out = vec![Cover::None; v.len()];
    let done = |c: &Cover| matches!(c, Cover::Maximized | Cover::Fullscreen);
    for h in top() {
        if out.iter().all(done) { break }
        unsafe {
            if !is_app(h) || IsIconic(h).as_bool() || GetWindowLongPtrW(h, GWL_EXSTYLE) as u32 & WS_EX_TRANSPARENT.0 != 0 { continue }
            let mut w = RECT::default();
            if DwmGetWindowAttribute(h, DWMWA_EXTENDED_FRAME_BOUNDS, &mut w as *mut _ as _, size_of::<RECT>() as u32).is_err() { continue }
            let (mut x, on) = (RECT::default(), MonitorFromWindow(h, MONITOR_DEFAULTTONEAREST));
            for (c, (id, m, dock)) in out.iter_mut().zip(v) {
                if done(c) || !IntersectRect(&mut x, &w, m).as_bool() { continue }
                let all = w.left <= m.left && w.top <= m.top && w.right >= m.right && w.bottom >= m.bottom;
                if on == *id && IsZoomed(h).as_bool() && !(all && bare(h)) { *c = Cover::Maximized }
                else if all { *c = Cover::Fullscreen }
                // marginea invizibila a unei ferestre maximizate alaturi nu conteaza
                else if !(on != *id && IsZoomed(h).as_bool()) && IntersectRect(&mut x, &w, dock).as_bool() { *c = Cover::Touch }
            }
        }
    }
    out
}
fn top() -> Vec<HWND> {
    unsafe extern "system" fn cb(h: HWND, l: LPARAM) -> BOOL { (*(l.0 as *mut Vec<HWND>)).push(h); BOOL(1) }
    let mut all: Vec<HWND> = vec![];
    unsafe { let _ = EnumWindows(Some(cb), LPARAM(&mut all as *mut _ as isize)); }
    all
}

pub struct Win { pub h: HWND, pub exe: String, pub aumid: String }
pub fn windows() -> Vec<Win> {
    top().into_iter().filter(|h| is_app(*h)).map(|h| { let (exe, aumid) = ident(h); Win { h, exe, aumid } }).collect()
}
/// A cui e o fereastra, chiar si ascunsa.
pub fn who(h: HWND) -> Win { let (exe, aumid) = ident(h); Win { h, exe, aumid } }
/// Ferestrele aplicatiilor, de sus in jos.
pub fn order() -> Vec<HWND> { top().into_iter().filter(|h| is_app(*h)).collect() }
/// Marimea ferestrei cand e deschisa, chiar daca acum e minimizata.
/// Unde va sta pe ecran o fereastra minimizata dupa deschidere si daca e maximizata. Jocurile care umplu
/// ecranul raman in seama Windows.
pub fn landing(h: HWND) -> Option<(RECT, bool)> {
    unsafe {
        let mut p = WINDOWPLACEMENT { length: size_of::<WINDOWPLACEMENT>() as u32, ..Default::default() };
        GetWindowPlacement(h, &mut p).ok()?;
        let mut r = p.rcNormalPosition;
        let mut i = MONITORINFO { cbSize: size_of::<MONITORINFO>() as u32, ..Default::default() };
        if !GetMonitorInfoW(MonitorFromRect(&r, MONITOR_DEFAULTTONEAREST), &mut i).as_bool() { return None }
        if p.flags.0 & WPF_RESTORETOMAXIMIZED.0 != 0 { return Some((i.rcWork, true)) }
        // pozitia e fata de zona de lucru, nu fata de ecran
        let (dx, dy) = (i.rcWork.left - i.rcMonitor.left, i.rcWork.top - i.rcMonitor.top);
        r = RECT { left: r.left + dx, top: r.top + dy, right: r.right + dx, bottom: r.bottom + dy };
        let m = i.rcMonitor;
        if r.left <= m.left && r.top <= m.top && r.right >= m.right && r.bottom >= m.bottom { return None }
        // marginea invizibila de care tragi ca sa redimensionezi
        if GetWindowLongPtrW(h, GWL_STYLE) as u32 & WS_THICKFRAME.0 != 0 && class_of(h) != "AburFisiere" { let b = 7 * windows::Win32::UI::HiDpi::GetDpiForWindow(h) as i32 / 96; r.left += b; r.right -= b; r.bottom -= b }
        (r.right - r.left > 60 && r.bottom - r.top > 40).then_some((r, false))
    }
}
pub fn full_size(h: HWND) -> (i32, i32) {
    unsafe {
        let mut r = RECT::default();
        if IsIconic(h).as_bool() {
            let mut p = WINDOWPLACEMENT { length: size_of::<WINDOWPLACEMENT>() as u32, ..Default::default() };
            let _ = GetWindowPlacement(h, &mut p);
            r = p.rcNormalPosition;
            if p.flags.0 & WPF_RESTORETOMAXIMIZED.0 != 0 {
                let mut i = MONITORINFO { cbSize: size_of::<MONITORINFO>() as u32, ..Default::default() };
                let _ = GetMonitorInfoW(MonitorFromRect(&r, MONITOR_DEFAULTTONEAREST), &mut i);
                r = i.rcWork;
            }
        } else if DwmGetWindowAttribute(h, DWMWA_EXTENDED_FRAME_BOUNDS, &mut r as *mut _ as _, size_of::<RECT>() as u32).is_err() { let _ = GetWindowRect(h, &mut r); }
        ((r.right - r.left).max(1), (r.bottom - r.top).max(1))
    }
}
/// De cate ori a fost pornita fiecare aplicatie, din evidenta Windows. Numele sunt scrise acolo cu ROT13.
pub fn used() -> Vec<(String, u32)> {
    let mut out = vec![];
    for id in ["{CEBFF5CD-ACE2-4F4F-9178-9926F41749EA}", "{F4E57C4B-2036-45F0-A9AB-443BCFE33D9F}"] {
        let path = wide(&format!("Software\\Microsoft\\Windows\\CurrentVersion\\Explorer\\UserAssist\\{id}\\Count"));
        unsafe {
            let mut k = HKEY::default();
            if RegOpenKeyExW(HKEY_CURRENT_USER, PCWSTR(path.as_ptr()), None, KEY_READ, &mut k).is_err() { continue }
            for i in 0.. {
                let (mut n, mut nl, mut d, mut dl) = ([0u16; 600], 600u32, [0u8; 128], 128u32);
                let e = RegEnumValueW(k, i, Some(PWSTR(n.as_mut_ptr())), &mut nl, None, None, Some(d.as_mut_ptr()), Some(&mut dl));
                if e == ERROR_MORE_DATA { continue }
                if e.is_err() { break }
                let name: String = String::from_utf16_lossy(&n[..nl as usize]).chars().map(|c| match c { 'a'..='z' => ((c as u8 - b'a' + 13) % 26 + b'a') as char, 'A'..='Z' => ((c as u8 - b'A' + 13) % 26 + b'A') as char, c => c }).collect();
                if dl >= 8 { out.push((name, u32::from_le_bytes(d[4..8].try_into().unwrap()))) }
            }
            let _ = RegCloseKey(k);
        }
    }
    out.sort_by_key(|x| std::cmp::Reverse(x.1));
    out
}
pub fn user() -> String {
    use windows::Win32::Security::Authentication::Identity::*;
    let (mut b, mut n) = ([0u16; 128], 128u32);
    let ok = unsafe { GetUserNameExW(NameDisplay, Some(PWSTR(b.as_mut_ptr())), &mut n) };
    if ok && n > 0 { String::from_utf16_lossy(&b[..n as usize]).trim_end_matches('\0').to_string() } else { std::env::var("USERNAME").unwrap_or_default() }
}
/// Poza contului. Windows o tine gata facuta in mai multe marimi; o luam pe cea mai mica din care `px` pixeli ies clar.
pub fn face(px: u32) -> Option<PathBuf> {
    #[cfg(feature = "probe")]
    if let Some(p) = std::env::var_os("ABUR_FATA") { return Some(p.into()) }
    if crate::demo() { return None }
    let k = wide(&format!("SOFTWARE\\Microsoft\\Windows\\CurrentVersion\\AccountPicture\\Users\\{}", crate::files::bin::sid()?));
    let get = |n: u32| {
        let (v, mut b) = (wide(&format!("Image{n}")), [0u16; 520]);
        let mut z = size_of_val(&b) as u32;
        unsafe { RegGetValueW(HKEY_LOCAL_MACHINE, PCWSTR(k.as_ptr()), PCWSTR(v.as_ptr()), RRF_RT_REG_SZ, None, Some(b.as_mut_ptr() as _), Some(&mut z)) }.ok().ok()?;
        Some(PathBuf::from(String::from_utf16_lossy(&b[..(z as usize / 2).saturating_sub(1)]))).filter(|p| p.is_file())
    };
    const ALL: [u32; 7] = [64, 96, 192, 240, 448, 48, 40];
    ALL.into_iter().filter(|n| *n >= 2 * px).chain(ALL.into_iter().rev().filter(|n| *n < 2 * px)).find_map(get)
}
/// 0 blocheaza, 1 repaus, 2 reporneste, 3 opreste, 4 iese din cont. Programele cu lucruri nesalvate sunt intrebate, nu inchise cu forta.
pub fn power(n: u8) {
    use std::os::windows::process::CommandExt;
    let off = |a: &[&str]| { let _ = std::process::Command::new("shutdown.exe").args(a).creation_flags(0x0800_0000).spawn(); };
    match n {
        0 => unsafe { let _ = windows::Win32::System::Shutdown::LockWorkStation(); },
        1 => { std::thread::spawn(|| unsafe { SetSuspendState(false, false, false) }); }
        2 => off(&["/r", "/t", "0"]),
        4 => unsafe { let _ = windows::Win32::System::Shutdown::ExitWindowsEx(windows::Win32::System::Shutdown::EWX_LOGOFF, windows::Win32::System::Shutdown::SHUTDOWN_REASON(0)); },
        _ => off(&["/s", "/hybrid", "/t", "0"]),
    }
}
/// Arata fisierul in folderul lui.
/// Folderul in care e fisierul, cu el ales.
pub fn reveal(p: &str) {
    unsafe { let _ = AllowSetForegroundWindow(ASFW_ANY); }
    let _ = me(&["--arata".into(), p.into()]).spawn();
}
pub fn is_app(h: HWND) -> bool {
    unsafe {
        if !IsWindowVisible(h).as_bool() { return false }
        let ex = GetWindowLongPtrW(h, GWL_EXSTYLE) as u32;
        let owned = GetWindow(h, GW_OWNER).is_ok_and(|o| !o.is_invalid());
        if ex & WS_EX_APPWINDOW.0 == 0 && (ex & (WS_EX_TOOLWINDOW.0 | WS_EX_NOACTIVATE.0) != 0 || owned) { return false }
        let mut cloak = 0u32;
        let _ = DwmGetWindowAttribute(h, DWMWA_CLOAKED, &mut cloak as *mut _ as _, 4);
        cloak == 0 && !crate::files::take::veiled(h) && GetWindowTextLengthW(h) > 0 && !desktop_class(&class_of(h))
    }
}
fn ident(h: HWND) -> (String, String) {
    unsafe {
        let mut aumid = String::new();
        if let Ok(st) = PropertiesSystem::SHGetPropertyStoreForWindow::<PropertiesSystem::IPropertyStore>(h) {
            if let Ok(v) = st.GetValue(&windows::Win32::Storage::EnhancedStorage::PKEY_AppUserModel_ID) { aumid = v.to_string() }
        }
        let mut pid = 0;
        GetWindowThreadProcessId(h, Some(&mut pid));
        (exe_of(pid), aumid)
    }
}
/// Programul caruia ii apartine fereastra.
pub fn exe_at(h: HWND) -> String { ident(h).0 }
pub fn exe_of(pid: u32) -> String {
    unsafe {
        let Ok(p) = OpenProcess(PROCESS_QUERY_LIMITED_INFORMATION, false, pid) else { return String::new() };
        let mut b = [0u16; 512];
        let mut n = b.len() as u32;
        let ok = QueryFullProcessImageNameW(p, PROCESS_NAME_WIN32, PWSTR(b.as_mut_ptr()), &mut n).is_ok();
        let _ = CloseHandle(p);
        if ok { String::from_utf16_lossy(&b[..n as usize]) } else { String::new() }
    }
}

/// Aduce o fereastra de-a noastra in fata, gata de scris in ea.
pub fn front(h: HWND) {
    unsafe {
        SendInput(&[INPUT { r#type: INPUT_MOUSE, ..Default::default() }], size_of::<INPUT>() as i32);
        let _ = ShowWindow(h, SW_SHOW);
        let _ = SetForegroundWindow(h);
        let _ = SetFocus(Some(h));
    }
}
pub fn activate(h: HWND) {
    unsafe {
        #[cfg(feature = "probe")]
        let t = std::time::Instant::now();
        if IsIconic(h).as_bool() { let _ = ShowWindowAsync(h, SW_RESTORE); }
        // o fereastra blocata de un dialog al ei: in fata trebuie sa vina dialogul
        let pop = GetLastActivePopup(h);
        let h = if pop != h && IsWindowVisible(pop).as_bool() { pop } else { h };
        // Windows lasa sa schimbe fereastra activa doar programul care a trimis ultima miscare; asta e una goala
        SendInput(&[INPUT { r#type: INPUT_MOUSE, ..Default::default() }], size_of::<INPUT>() as i32);
        #[cfg(feature = "probe")]
        let a = t.elapsed();
        let _ = SetForegroundWindow(h);
        #[cfg(feature = "probe")]
        crate::log(&format!("activare {}: restaurare {:?}, focus {:?}", crate::app::tick(), a, t.elapsed() - a));
    }
}
pub fn me(a: &[String]) -> std::process::Command {
    use std::os::windows::process::CommandExt;
    let mut c = std::process::Command::new(std::env::current_exe().unwrap_or_default());
    c.args(a).creation_flags(0x0800_0000);
    c
}
/// Deschide prin procesul ajutator, care are voie sa aduca fereastra in fata.
pub fn open(target: &str) {
    unsafe { let _ = AllowSetForegroundWindow(ASFW_ANY); }
    let _ = me(&["--open".into(), target.into()]).spawn();
}
/// Windows scrie zecimalele cu virgula?
pub fn comma() -> bool {
    let mut b = [0u16; 4];
    unsafe { windows::Win32::Globalization::GetLocaleInfoEx(PCWSTR::null(), windows::Win32::Globalization::LOCALE_SDECIMAL, Some(&mut b)); }
    b[0] == ',' as u16
}
/// Deschide fisierele cu aplicatia `key` din AppsFolder; `exe` e programul ei, cand il stim.
pub fn open_with(key: &str, exe: &str, files: &[std::path::PathBuf]) {
    unsafe { let _ = AllowSetForegroundWindow(ASFW_ANY); }
    let mut a = vec!["--with".to_string(), key.into(), exe.into()];
    // linia de comanda are o limita
    let mut n = 0;
    for f in files { let s = f.to_string_lossy().to_string(); n += s.len() + 3; if n > 28_000 { break } a.push(s) }
    let _ = me(&a).spawn();
}
pub fn with_here(key: &str, exe: &str, files: &[String]) {
    unsafe {
        let go = || -> Result<()> {
            if key.contains('!') {
                let ids: Vec<_> = files.iter().map(|f| { let u = wide(f); ILCreateFromPathW(PCWSTR(u.as_ptr())) as *const _ }).filter(|p: &*const Common::ITEMIDLIST| !p.is_null()).collect();
                let v = SHCreateShellItemArrayFromIDLists(&ids);
                for i in ids { ILFree(Some(i)) }
                let m: IApplicationActivationManager = windows::Win32::System::Com::CoCreateInstance(&ApplicationActivationManager, None, windows::Win32::System::Com::CLSCTX_ALL)?;
                let _ = windows::Win32::System::Com::CoAllowSetForegroundWindow(&m, None);
                return m.ActivateForFile(&HSTRING::from(key), &v?, w!("open")).map(|_| ());
            }
            if exe.is_empty() { return Err(E_FAIL.into()) }
            let (e, p) = (wide(exe), wide(&files.iter().map(|f| format!("\"{f}\"")).collect::<Vec<_>>().join(" ")));
            let d = wide(&std::path::Path::new(exe).parent().map(|p| p.to_string_lossy().to_string()).unwrap_or_default());
            let m = MonitorFromPoint(cursor(), MONITOR_DEFAULTTONEAREST);
            let mut i = SHELLEXECUTEINFOW { cbSize: size_of::<SHELLEXECUTEINFOW>() as u32, fMask: SEE_MASK_HMONITOR, lpVerb: w!("open"), lpFile: PCWSTR(e.as_ptr()), lpParameters: PCWSTR(p.as_ptr()), lpDirectory: PCWSTR(d.as_ptr()), nShow: SW_SHOWNORMAL.0, Anonymous: SHELLEXECUTEINFOW_0 { hMonitor: HANDLE(m.0) }, ..Default::default() };
            ShellExecuteExW(&mut i)
        };
        // aplicatia nu stie fisierul asta: macar o deschidem
        if let Err(e) = go() { crate::log(&format!("deschis cu {key}: {e}")); open_here(&crate::apps::path(key), false) }
    }
}
pub fn open_admin(target: &str) {
    unsafe { let _ = AllowSetForegroundWindow(ASFW_ANY); }
    let _ = me(&["--admin".into(), target.into()]).spawn();
}
pub fn open_here(target: &str, admin: bool) {
    let t = wide(target);
    unsafe {
        // programul se deschide pe monitorul pe care ai dat clic
        let m = MonitorFromPoint(cursor(), MONITOR_DEFAULTTONEAREST);
        let mut i = SHELLEXECUTEINFOW { cbSize: size_of::<SHELLEXECUTEINFOW>() as u32, fMask: SEE_MASK_HMONITOR, lpVerb: if admin { w!("runas") } else { w!("open") }, lpFile: PCWSTR(t.as_ptr()), nShow: SW_SHOWNORMAL.0, Anonymous: SHELLEXECUTEINFOW_0 { hMonitor: HANDLE(m.0) }, ..Default::default() };
        let _ = ShellExecuteExW(&mut i);
    }
}
pub fn mouse_down_again() {
    let i = INPUT { r#type: INPUT_MOUSE, Anonymous: INPUT_0 { mi: MOUSEINPUT { dwFlags: MOUSEEVENTF_LEFTDOWN, ..Default::default() } } };
    unsafe { SendInput(&[i], size_of::<INPUT>() as i32); }
}
/// Pe desktopul ascuns al probelor mouse-ul nu exista; il punem noi unde trebuie.
#[cfg(feature = "probe")]
pub static MOUSE: std::sync::atomic::AtomicI64 = std::sync::atomic::AtomicI64::new(i64::MIN);
pub fn cursor() -> POINT {
    #[cfg(feature = "probe")]
    { let l = MOUSE.load(std::sync::atomic::Ordering::SeqCst); if l != i64::MIN { return POINT { x: l as i16 as i32, y: (l >> 16) as i16 as i32 } } }
    let mut p = POINT::default(); unsafe { let _ = GetCursorPos(&mut p); } p
}
pub fn button_down() -> bool { unsafe { GetAsyncKeyState(VK_LBUTTON.0 as i32) < 0 } }

pub fn dark_menus() {
    unsafe {
        if let Ok(m) = LoadLibraryW(w!("uxtheme.dll")) {
            if let Some(f) = GetProcAddress(m, PCSTR(135 as *const u8)) {
                let f: extern "system" fn(i32) -> i32 = std::mem::transmute(f);
                f(2);
            }
        }
    }
}
const HIGH: GUID = GUID::from_u128(0x8c5e7fda_e8bf_4a96_9a85_a6e23a8c635c);
pub fn power_get() -> Option<GUID> {
    unsafe {
        let mut p: *mut GUID = std::ptr::null_mut();
        if PowerGetActiveScheme(None, &mut p).is_err() || p.is_null() { return None }
        let g = *p;
        let _ = LocalFree(Some(HLOCAL(p as _)));
        Some(g)
    }
}
pub fn power_high() -> bool { unsafe { PowerSetActiveScheme(None, Some(&HIGH)).is_ok() } }
pub fn power_set(g: &GUID) { unsafe { let _ = PowerSetActiveScheme(None, Some(g)); } }

const RUN: PCWSTR = w!("Software\\Microsoft\\Windows\\CurrentVersion\\Run");
pub fn autostart() -> bool { unsafe { RegGetValueW(HKEY_CURRENT_USER, RUN, w!("Abur"), RRF_RT_REG_SZ, None, None, None).is_ok() } }
pub fn autostart_set(on: bool) {
    unsafe {
        if on {
            let v = wide(&format!("\"{}\"", std::env::current_exe().unwrap_or_default().display()));
            let _ = RegSetKeyValueW(HKEY_CURRENT_USER, RUN, w!("Abur"), REG_SZ.0, Some(v.as_ptr() as _), (v.len() * 2) as u32);
        } else { let _ = RegDeleteKeyValueW(HKEY_CURRENT_USER, RUN, w!("Abur")); }
    }
}

/// Iconita Cosului de pe desktop deschide fereastra noastra cat timp mergem; la iesire ramane ca inainte. Scriem doar la
/// omul asta, si nu calcam peste alt program care a facut deja la fel.
pub fn bin_ours(on: bool) {
    const AT: &str = "Software\\Classes\\CLSID\\{645FF040-5081-101B-9F08-00AA002F954E}";
    if crate::demo() { return }
    unsafe {
        let key = |s: &str| wide(&format!("{AT}{s}"));
        let cmd = key("\\shell\\open\\command");
        let (mut b, mut z) = ([0u16; 700], 1400u32);
        let now = RegGetValueW(HKEY_CURRENT_USER, PCWSTR(cmd.as_ptr()), None, RRF_RT_REG_SZ, None, Some(b.as_mut_ptr() as _), Some(&mut z)).is_ok().then(|| PCWSTR(b.as_ptr()).to_string().unwrap_or_default());
        if now.as_ref().is_some_and(|n| !n.ends_with(" --cos")) { return }
        if on {
            let put = |n: PCWSTR, v: &str| { let v = wide(v); let _ = RegSetKeyValueW(HKEY_CURRENT_USER, PCWSTR(cmd.as_ptr()), n, REG_SZ.0, Some(v.as_ptr() as _), (v.len() * 2) as u32); };
            put(PCWSTR::null(), &format!("\"{}\" --cos", std::env::current_exe().unwrap_or_default().display()));
            put(w!("DelegateExecute"), "");
        } else if now.is_some() {
            let _ = RegDeleteTreeW(HKEY_CURRENT_USER, PCWSTR(key("\\shell\\open").as_ptr()));
            // ramasitele goale pleaca si ele; daca altcineva a mai scris ceva acolo, raman
            for s in ["\\shell", ""] {
                let (k, mut h, mut a, mut v) = (key(s), HKEY::default(), 1, 1);
                if RegOpenKeyExW(HKEY_CURRENT_USER, PCWSTR(k.as_ptr()), None, KEY_READ, &mut h).is_err() { continue }
                let _ = RegQueryInfoKeyW(h, None, None, None, Some(&mut a), None, None, Some(&mut v), None, None, None, None);
                let _ = RegCloseKey(h);
                if a == 0 && v == 0 { let _ = RegDeleteKeyW(HKEY_CURRENT_USER, PCWSTR(k.as_ptr())); }
            }
        }
    }
}

pub fn folder(id: &GUID) -> PathBuf { known(id, KF_FLAG_DEFAULT) }
/// La fel, dar il face daca inca nu e.
pub fn folder_made(id: &GUID) -> PathBuf { known(id, KF_FLAG_CREATE) }
fn known(id: &GUID, f: KNOWN_FOLDER_FLAG) -> PathBuf {
    unsafe {
        let Ok(p) = SHGetKnownFolderPath(id, f, None) else { return PathBuf::new() };
        let s = p.to_string().unwrap_or_default();
        CoTaskMemFree(Some(p.0 as _));
        s.into()
    }
}
pub fn copy(h: HWND, s: &str) -> bool {
    use windows::Win32::System::{DataExchange::*, Memory::*};
    let u = wide(s);
    unsafe {
        if OpenClipboard(Some(h)).is_err() { return false }
        let ok = EmptyClipboard().is_ok() && GlobalAlloc(GMEM_MOVEABLE, u.len() * 2).is_ok_and(|g| {
            let p = GlobalLock(g) as *mut u16;
            if p.is_null() { return false }
            p.copy_from_nonoverlapping(u.as_ptr(), u.len());
            let _ = GlobalUnlock(g);
            SetClipboardData(13, Some(HANDLE(g.0))).is_ok()
        });
        let _ = CloseClipboard();
        ok
    }
}
pub fn clipboard() -> Option<String> {
    use windows::Win32::System::{DataExchange::*, Memory::*};
    unsafe {
        OpenClipboard(None).ok()?;
        let out = GetClipboardData(13).ok().and_then(|h| {
            let g = HGLOBAL(h.0);
            let p = GlobalLock(g) as *const u16;
            if p.is_null() { return None }
            let s = PCWSTR(p).to_string().ok();
            let _ = GlobalUnlock(g);
            s
        });
        let _ = CloseClipboard();
        out
    }
}
/// Da inapoi sistemului paginile folosite doar la pornire.
pub fn trim() { unsafe { let _ = SetProcessWorkingSetSize(GetCurrentProcess(), usize::MAX, usize::MAX); } }
/// Secunde de la 1970.
/// Tine COM pornit cat traieste procesul. Fara asta, cand se inchide alt fir, Windows descarca biblioteca pe care tocmai o folosim.
pub fn com() { static ONCE: std::sync::Once = std::sync::Once::new(); ONCE.call_once(|| unsafe { let _ = windows::Win32::System::Com::CoIncrementMTAUsage(); }) }
pub fn now() -> u64 { std::time::SystemTime::now().duration_since(std::time::UNIX_EPOCH).map_or(0, |d| d.as_secs()) }
pub fn same(a: &str, b: &str) -> bool { a.eq_ignore_ascii_case(b) }
