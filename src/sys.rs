//! Tot ce tine de Windows: taskbar, ferestre deschise, ecran complet, energie, meniuri.
use std::path::PathBuf;
use windows::core::*;
use windows::Win32::Foundation::*;
use windows::Win32::Graphics::Dwm::*;
use windows::Win32::Graphics::Gdi::*;
use windows::Win32::System::Com::CoTaskMemFree;
use windows::Win32::System::LibraryLoader::*;
use windows::Win32::System::Power::*;
use windows::Win32::System::Registry::*;
use windows::Win32::System::Threading::*;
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
pub fn taskbar_show(on: bool) {
    if let Some(h) = taskbar() { unsafe { let _ = ShowWindow(h, if on { SW_SHOWNOACTIVATE } else { SW_HIDE }); } }
}
/// Desktopul Windows asa cum era inainte de noi.
pub fn restore() { taskbar_show(true); work_area(false); }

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
/// Cu dock-ul nostru, ferestrele maximizate folosesc tot monitorul. La iesire punem la loc spatiul taskbar-ului.
pub fn work_area(full: bool) {
    unsafe {
        let m = MonitorFromPoint(POINT { x: 0, y: 0 }, MONITOR_DEFAULTTOPRIMARY);
        let mut i = MONITORINFO { cbSize: size_of::<MONITORINFO>() as u32, ..Default::default() };
        let _ = GetMonitorInfoW(m, &mut i);
        let mut want = i.rcMonitor;
        if !full {
            let mut t = RECT::default();
            if let Some(h) = taskbar() { let _ = GetWindowRect(h, &mut t); }
            // o bara care se ascunde singura nu ocupa loc
            let mut b = APPBARDATA { cbSize: size_of::<APPBARDATA>() as u32, ..Default::default() };
            if SHAppBarMessage(ABM_GETSTATE, &mut b) as u32 & ABS_AUTOHIDE == 0 { want.bottom -= (t.bottom - t.top).clamp(0, 200) }
        }
        if i.rcWork != want {
            let _ = SystemParametersInfoW(SPI_SETWORKAREA, 0, Some(&mut want as *mut _ as _), SYSTEM_PARAMETERS_INFO_UPDATE_FLAGS(0));
            // anuntam pe toata lumea fara sa asteptam raspuns
            let _ = SendNotifyMessageW(HWND_BROADCAST, WM_SETTINGCHANGE, WPARAM(SPI_SETWORKAREA.0 as usize), LPARAM(0));
        }
    }
}
/// "Efecte de transparenta" din Setari. Oprit inseamna ca Windows da negru in loc de blur.
pub fn transparency() -> bool {
    let (mut v, mut n) = (1u32, 4u32);
    unsafe { let _ = RegGetValueW(HKEY_CURRENT_USER, w!("Software\\Microsoft\\Windows\\CurrentVersion\\Themes\\Personalize"), w!("EnableTransparency"), RRF_RT_REG_DWORD, None, Some(&mut v as *mut _ as _), Some(&mut n)); }
    v != 0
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
/// Ce acopera monitorul principal acum, indiferent ce fereastra e activa.
/// Touch = o fereastra obisnuita ajunge peste locul dock-ului.
pub fn cover(dock: RECT) -> Cover {
    let (m, _) = primary();
    let mut out = Cover::None;
    for h in top() {
        unsafe {
            if !is_app(h) || IsIconic(h).as_bool() || GetWindowLongPtrW(h, GWL_EXSTYLE) as u32 & WS_EX_TRANSPARENT.0 != 0 { continue }
            let mut w = RECT::default();
            if DwmGetWindowAttribute(h, DWMWA_EXTENDED_FRAME_BOUNDS, &mut w as *mut _ as _, size_of::<RECT>() as u32).is_err() { continue }
            let mut x = RECT::default();
            if !IntersectRect(&mut x, &w, &m).as_bool() { continue }
            if MonitorFromWindow(h, MONITOR_DEFAULTTONEAREST) == MonitorFromPoint(POINT { x: 0, y: 0 }, MONITOR_DEFAULTTOPRIMARY) {
                if IsZoomed(h).as_bool() { return Cover::Maximized }
                if w.left <= m.left && w.top <= m.top && w.right >= m.right && w.bottom >= m.bottom { return Cover::Fullscreen }
            }
            if IntersectRect(&mut x, &w, &dock).as_bool() { out = Cover::Touch }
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
        if GetWindowLongPtrW(h, GWL_STYLE) as u32 & WS_THICKFRAME.0 != 0 { let b = 7 * windows::Win32::UI::HiDpi::GetDpiForWindow(h) as i32 / 96; r.left += b; r.right -= b; r.bottom -= b }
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
/// 0 blocheaza, 1 repaus, 2 reporneste, 3 opreste. Programele cu lucruri nesalvate sunt intrebate, nu inchise cu forta.
pub fn power(n: u8) {
    use std::os::windows::process::CommandExt;
    let off = |a: &[&str]| { let _ = std::process::Command::new("shutdown.exe").args(a).creation_flags(0x0800_0000).spawn(); };
    match n {
        0 => unsafe { let _ = windows::Win32::System::Shutdown::LockWorkStation(); },
        1 => { std::thread::spawn(|| unsafe { SetSuspendState(false, false, false) }); }
        2 => off(&["/r", "/t", "0"]),
        _ => off(&["/s", "/hybrid", "/t", "0"]),
    }
}
/// Arata fisierul in folderul lui.
pub fn reveal(p: &str) {
    use std::os::windows::process::CommandExt;
    let _ = std::process::Command::new("explorer.exe").raw_arg(format!("/select,\"{p}\"")).spawn();
}
fn is_app(h: HWND) -> bool {
    unsafe {
        if !IsWindowVisible(h).as_bool() { return false }
        let ex = GetWindowLongPtrW(h, GWL_EXSTYLE) as u32;
        let owned = GetWindow(h, GW_OWNER).is_ok_and(|o| !o.is_invalid());
        if ex & WS_EX_APPWINDOW.0 == 0 && (ex & (WS_EX_TOOLWINDOW.0 | WS_EX_NOACTIVATE.0) != 0 || owned) { return false }
        let mut cloak = 0u32;
        let _ = DwmGetWindowAttribute(h, DWMWA_CLOAKED, &mut cloak as *mut _ as _, 4);
        cloak == 0 && GetWindowTextLengthW(h) > 0 && !desktop_class(&class_of(h))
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
pub fn open_admin(target: &str) {
    unsafe { let _ = AllowSetForegroundWindow(ASFW_ANY); }
    let _ = me(&["--admin".into(), target.into()]).spawn();
}
pub fn open_here(target: &str, admin: bool) {
    let t = wide(target);
    unsafe { ShellExecuteW(None, if admin { w!("runas") } else { w!("open") }, PCWSTR(t.as_ptr()), None, None, SW_SHOWNORMAL); }
}
pub fn mouse_down_again() {
    let i = INPUT { r#type: INPUT_MOUSE, Anonymous: INPUT_0 { mi: MOUSEINPUT { dwFlags: MOUSEEVENTF_LEFTDOWN, ..Default::default() } } };
    unsafe { SendInput(&[i], size_of::<INPUT>() as i32); }
}
pub fn cursor() -> POINT { let mut p = POINT::default(); unsafe { let _ = GetCursorPos(&mut p); } p }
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
/// Meniu nativ. Textul gol inseamna separator; `true` inseamna bifat. Intoarce indexul ales.
pub fn menu(owner: HWND, items: &[(String, bool)]) -> Option<usize> {
    unsafe {
        let m = CreatePopupMenu().ok()?;
        for (i, (s, on)) in items.iter().enumerate() {
            if s.is_empty() { let _ = AppendMenuW(m, MF_SEPARATOR, 0, None); continue }
            let t = wide(&s.replace('&', "&&"));
            let _ = AppendMenuW(m, if *on { MF_CHECKED } else { MF_STRING }, i + 1, PCWSTR(t.as_ptr()));
        }
        let p = cursor();
        let _ = SetForegroundWindow(owner);
        let n = TrackPopupMenuEx(m, (TPM_RETURNCMD | TPM_BOTTOMALIGN | TPM_CENTERALIGN).0, p.x, p.y - 8, owner, None).0;
        let _ = DestroyMenu(m);
        (n > 0).then(|| n as usize - 1)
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

pub fn folder(id: &GUID) -> PathBuf {
    unsafe {
        let Ok(p) = SHGetKnownFolderPath(id, KF_FLAG_DEFAULT, None) else { return PathBuf::new() };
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
pub fn same(a: &str, b: &str) -> bool { a.eq_ignore_ascii_case(b) }
