//! Folderele deschise de alte programe: Windows le arata in Explorer, iar noi le mutam in fereastra noastra.
use super::load::Msg;
use crate::opts::{self, S};
use crate::sys;
use std::path::PathBuf;
use std::time::{Duration, Instant};
use windows::core::*;
use windows::Win32::Foundation::*;
use windows::Win32::System::Com::*;
use windows::Win32::System::Variant::VARIANT;
use windows::Win32::System::Threading::*;
use windows::Win32::System::SystemInformation::GetTickCount;
use windows::Win32::UI::Shell::*;
use windows::Win32::UI::WindowsAndMessaging::*;

const MARK: PCWSTR = w!("AburExplorer");
/// „Open in Windows Explorer”: urmatoarea fereastra a lui ramane deschisa.
pub fn spare() { unsafe { let _ = SetPropW(GetDesktopWindow(), MARK, Some(HANDLE((GetTickCount() | 1) as usize as _))); } }
const KIND: &str = "CabinetWClass";
/// Aflam de ea de cand o creeaza Explorer, cu cateva sute de milisecunde inainte s-o arate. Daca se lasa asteptat vestea,
/// vine si de la Windows, dupa ce a aparut; a doua oara nu mai face nimic.
pub fn born(h: HWND) {
    const SEEN: PCWSTR = w!("AburVazut");
    if !opts::on(S::Folders) || sys::class_of(h) != KIND { return }
    unsafe { if !GetPropW(h, SEEN).is_invalid() || SetPropW(h, SEEN, Some(HANDLE(1 as _))).is_err() || !wanted() { return } }
    let n = h.0 as isize;
    std::thread::spawn(move || {
        let (h, mut pid) = (HWND(n as _), 0);
        unsafe { GetWindowThreadProcessId(h, Some(&mut pid)); }
        // alt proces, ca sa nu asteptam dupa Explorer; porneste primul, fiindca nici valul nu se pune cat e el ocupat
        let Ok(mut p) = sys::me(&["--iau".into(), n.to_string()]).spawn() else { return };
        veil(h);
        // orice s-ar intampla cu procesul care o ia, nu ramane nevazuta
        let t = Instant::now();
        while unsafe { IsWindow(Some(h)) }.as_bool() && t.elapsed() < Duration::from_secs(20) {
            if matches!(p.try_wait(), Ok(Some(_)) | Err(_)) { break }
            std::thread::sleep(Duration::from_millis(100));
        }
        if unsafe { GetPropW(h, VEIL) }.0 as usize == DONE { shut(h) } else { unveil(h) }
        // inchisa de noi sau de om, dupa ea nu ramane un proces degeaba; una pastrata de Explorer isi vede de treaba
        let t = Instant::now();
        while unsafe { IsWindow(Some(h)) }.as_bool() { if t.elapsed() > Duration::from_secs(5) { return } nap() }
        unsafe { leftover(pid) }
    });
}
/// E a noastra de luat? Cea ceruta anume, din meniul nostru, nu.
fn wanted() -> bool {
    let t = unsafe { RemovePropW(GetDesktopWindow(), MARK) }.map_or(0, |t| t.0 as usize as u32);
    t == 0 || unsafe { GetTickCount() }.wrapping_sub(t) > 8000
}
const VEIL: PCWSTR = w!("AburVal");
/// Ce e pe val: folderul ei s-a deschis la noi, deci orice s-ar intampla se inchide.
const DONE: usize = 2;
pub fn veiled(h: HWND) -> bool { unsafe { !GetPropW(h, VEIL).is_invalid() } }
/// Nu se vede cat aflam ce arata. Ramane activa, ca fereastra noastra sa poata veni in fata dupa ea.
fn veil(h: HWND) {
    unsafe {
        let ex = GetWindowLongPtrW(h, GWL_EXSTYLE);
        if ex & WS_EX_LAYERED.0 as isize != 0 || veiled(h) || SetPropW(h, VEIL, Some(HANDLE(1 as _))).is_err() { return }
        SetWindowLongPtrW(h, GWL_EXSTYLE, ex | WS_EX_LAYERED.0 as isize);
        let _ = SetLayeredWindowAttributes(h, COLORREF(0), 0, LWA_ALPHA);
        // intre timp am aflat deja ca ramane la Explorer
        if !veiled(h) { bare(h) }
    }
}
unsafe fn bare(h: HWND) {
    let _ = SetLayeredWindowAttributes(h, COLORREF(0), 255, LWA_ALPHA);
    SetWindowLongPtrW(h, GWL_EXSTYLE, GetWindowLongPtrW(h, GWL_EXSTYLE) & !(WS_EX_LAYERED.0 as isize));
}
fn unveil(h: HWND) {
    unsafe {
        if RemovePropW(h, VEIL).is_ok() { bare(h) }
    }
}
unsafe fn view(h: HWND) -> Option<IFolderView2> {
    let all: IShellWindows = CoCreateInstance(&ShellWindows, None, CLSCTX_ALL).ok()?;
    (0..all.Count().ok()?).rev().find_map(|i| {
        let b: IShellBrowser = all.Item(&VARIANT::from(i)).ok()?.cast::<IServiceProvider>().ok()?.QueryService(&SID_STopLevelBrowser).ok()?;
        if GetAncestor(b.GetWindow().ok()?, GA_ROOT) != h { return None }
        b.QueryActiveShellView().ok()?.cast().ok()
    })
}
unsafe fn folder(v: &IFolderView2) -> Option<PathBuf> {
    let id = v.GetFolder::<IPersistFolder2>().ok()?.GetCurFolder().ok()?;
    let mut b = [0u16; 1024];
    let ok = SHGetPathFromIDListEx(id, &mut b, GPFIDL_DEFAULT).as_bool();
    CoTaskMemFree(Some(id as _));
    if ok { return Some(PathBuf::from(String::from_utf16_lossy(&b[..b.iter().position(|c| *c == 0)?]))) }
    // fara cale pe disc: dintre ele avem doar Cosul
    let p = v.GetFolder::<IShellItem>().ok()?.GetDisplayName(SIGDN_DESKTOPABSOLUTEPARSING).ok()?;
    let s = p.to_string().unwrap_or_default();
    CoTaskMemFree(Some(p.0 as _));
    Some(if sys::same(&s, super::bin::BIN) { PathBuf::from(super::bin::BIN) } else { PathBuf::new() })
}
unsafe fn picked(v: &IFolderView2) -> Option<PathBuf> {
    let p = v.GetSelection(false).ok()?.GetItemAt(0).ok()?.GetDisplayName(SIGDN_FILESYSPATH).ok()?;
    let s = p.to_string().ok();
    CoTaskMemFree(Some(p.0 as _));
    s.map(PathBuf::from)
}
/// Ce folder arata fereastra Explorer. Doar daca e unul adevarat; Control Panel, arhivele si cautarile raman la el.
pub fn take(h: HWND) -> Option<PathBuf> {
    let r = folder_of(h).filter(|d| super::bin::is(d) || d.is_dir());
    unsafe { if r.is_some() { let _ = SetPropW(h, VEIL, Some(HANDLE(DONE as _))); } else { unveil(h) } }
    r
}
fn nap() { std::thread::sleep(Duration::from_millis(15)) }
fn folder_of(h: HWND) -> Option<PathBuf> {
    let (t, mut up) = (Instant::now(), None);
    unsafe {
        // pana apare fereastra, Explorer poate sta mult; dupa aceea raspunde repede
        while IsWindow(Some(h)).as_bool() && t.elapsed() < Duration::from_secs(15) && up.is_none_or(|u: Instant| u.elapsed() < Duration::from_secs(4)) {
            if let Some(d) = view(h).and_then(|v| folder(&v)) { return Some(d) }
            if up.is_none() && IsWindowVisible(h).as_bool() { up = Some(Instant::now()) }
            nap();
        }
    }
    None
}
/// Cat se deschide fereastra noastra (`own`), aflam si fisierul ales in cea din Explorer (`ask`), apoi o inchidem.
pub fn rest(h: HWND, own: HWND, ask: bool) {
    let (t, mut up, mut f) = (Instant::now(), None, None);
    unsafe {
        while IsWindow(Some(h)).as_bool() && t.elapsed() < Duration::from_secs(8) {
            if up.is_none() && IsWindowVisible(h).as_bool() { up = Some(Instant::now()) }
            // „Show in folder” alege fisierul abia dupa ce s-a deschis folderul
            if ask && f.is_none() { f = view(h).and_then(|v| picked(&v)); if let Some(f) = &f { super::post(Msg::Pick(f.clone())) } }
            // inchisa inainte sa apuce sa apara, Explorer ar putea s-o arate dupa aceea
            if up.is_some_and(|u: Instant| u.elapsed().as_millis() > if ask && f.is_none() { 250 } else { 60 }) { break }
            nap();
        }
        // cand a aparut, oricat de nevazuta, ne-a luat locul din fata
        if GetForegroundWindow() == h { sys::front(own) }
        shut(h);
    }
}
fn shut(h: HWND) { unsafe { let _ = ShowWindowAsync(h, SW_HIDE); let _ = PostMessageW(Some(h), WM_CLOSE, WPARAM(0), LPARAM(0)); } }
/// Un program care cere „explorer.exe folder” porneste de fiecare data alt proces, de vreo 100 MB, care ramane si dupa
/// ce i se inchide fereastra. Il incheiem daca a fost pornit chiar pentru ea si nu mai are nimic deschis.
unsafe fn leftover(pid: u32) {
    let (mut bar, mut exe, mut n) = (0, [0u16; 300], 300);
    let Some(x) = sys::taskbar() else { return };
    GetWindowThreadProcessId(x, Some(&mut bar));
    if pid == 0 || pid == bar { return }
    let Ok(p) = OpenProcess(PROCESS_QUERY_LIMITED_INFORMATION | PROCESS_TERMINATE, false, pid) else { return };
    let (mut born, mut b, mut c, mut d) = Default::default();
    let now = windows::Win32::System::SystemInformation::GetSystemTimeAsFileTime();
    let num = |t: FILETIME| (t.dwHighDateTime as i64) << 32 | t.dwLowDateTime as i64;
    let ours = QueryFullProcessImageNameW(p, PROCESS_NAME_WIN32, PWSTR(exe.as_mut_ptr()), &mut n).is_ok()
        && String::from_utf16_lossy(&exe[..n as usize]).to_ascii_lowercase().ends_with("\\explorer.exe")
        && GetProcessTimes(p, &mut born, &mut b, &mut c, &mut d).is_ok() && num(now) - num(born) < 60 * 10_000_000;
    if ours {
        std::thread::sleep(Duration::from_millis(1500));
        if !busy(pid) { let _ = TerminateProcess(p, 0); }
    }
    let _ = CloseHandle(p);
}
/// Mai are vreo fereastra, aratata sau pe cale sa apara?
unsafe fn busy(pid: u32) -> bool {
    unsafe extern "system" fn each(h: HWND, l: LPARAM) -> BOOL {
        let w = &mut *(l.0 as *mut (u32, bool));
        let mut pid = 0;
        GetWindowThreadProcessId(h, Some(&mut pid));
        if pid == w.0 && (IsWindowVisible(h).as_bool() || sys::class_of(h) == KIND) { w.1 = true }
        BOOL(!w.1 as i32)
    }
    let mut w = (pid, false);
    let _ = EnumWindows(Some(each), LPARAM(&mut w as *mut _ as _));
    w.1
}
