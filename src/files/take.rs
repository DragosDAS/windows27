//! Folderele deschise de alte programe: Windows le arata in Explorer, iar noi le mutam in fereastra noastra.
use crate::sys;
use std::path::PathBuf;
use std::time::{Duration, Instant};
use windows::core::*;
use windows::Win32::Foundation::*;
use windows::Win32::System::Com::*;
use windows::Win32::System::Variant::VARIANT;
use windows::Win32::System::SystemInformation::GetTickCount;
use windows::Win32::UI::Shell::*;
use windows::Win32::UI::WindowsAndMessaging::*;

const MARK: PCWSTR = w!("AburExplorer");
/// „Open in Windows Explorer”: urmatoarea fereastra a lui ramane deschisa.
pub fn spare() { unsafe { let _ = SetPropW(GetDesktopWindow(), MARK, Some(HANDLE((GetTickCount() | 1) as usize as _))); } }
/// E a noastra de luat? Cea ceruta anume, din meniul nostru, nu.
pub fn wanted(h: HWND) -> bool {
    if sys::class_of(h) != "CabinetWClass" { return false }
    let t = unsafe { RemovePropW(GetDesktopWindow(), MARK) }.map_or(0, |t| t.0 as usize as u32);
    t == 0 || unsafe { GetTickCount() }.wrapping_sub(t) > 8000
}
const VEIL: PCWSTR = w!("AburVal");
pub fn veiled(h: HWND) -> bool { unsafe { !GetPropW(h, VEIL).is_invalid() } }
/// Nu se vede cat aflam ce arata. Ramane activa, ca fereastra noastra sa poata veni in fata dupa ea.
pub fn veil(h: HWND) {
    unsafe {
        let ex = GetWindowLongPtrW(h, GWL_EXSTYLE);
        if ex & WS_EX_LAYERED.0 as isize != 0 || SetPropW(h, VEIL, Some(HANDLE(1 as _))).is_err() { return }
        SetWindowLongPtrW(h, GWL_EXSTYLE, ex | WS_EX_LAYERED.0 as isize);
        let _ = SetLayeredWindowAttributes(h, COLORREF(0), 0, LWA_ALPHA);
    }
    // orice s-ar intampla cu procesul care o ia, nu ramane nevazuta
    let n = h.0 as isize;
    std::thread::spawn(move || { std::thread::sleep(Duration::from_secs(6)); unveil(HWND(n as _)) });
}
pub fn unveil(h: HWND) {
    unsafe {
        if RemovePropW(h, VEIL).is_err() { return }
        let _ = SetLayeredWindowAttributes(h, COLORREF(0), 255, LWA_ALPHA);
        SetWindowLongPtrW(h, GWL_EXSTYLE, GetWindowLongPtrW(h, GWL_EXSTYLE) & !(WS_EX_LAYERED.0 as isize));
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
/// Ce arata fereastra Explorer: folderul si fisierul ales. O inchide doar daca e un folder adevarat;
/// Control Panel, arhivele si cautarile raman la el.
pub fn take(h: HWND) -> Option<(PathBuf, Option<PathBuf>)> {
    let r = grab(h);
    if r.is_none() { unveil(h) }
    r
}
fn grab(h: HWND) -> Option<(PathBuf, Option<PathBuf>)> {
    unsafe {
        let t = Instant::now();
        let nap = || std::thread::sleep(Duration::from_millis(15));
        // fereastra apare inaintea folderului din ea
        let (v, d) = loop {
            if let Some(x) = view(h).and_then(|v| folder(&v).map(|d| (v, d))) { break x }
            if t.elapsed() > Duration::from_secs(4) || !IsWindow(Some(h)).as_bool() { return None }
            nap();
        };
        let bin = super::bin::is(&d);
        if !bin && !d.is_dir() { return None }
        let _ = ShowWindowAsync(h, SW_HIDE);
        // „Show in folder” alege fisierul abia dupa ce s-a deschis folderul
        let t = Instant::now();
        let f = if bin { None } else { loop { let f = picked(&v); if f.is_some() || t.elapsed() > Duration::from_millis(200) { break f } nap() } };
        let _ = PostMessageW(Some(h), WM_CLOSE, WPARAM(0), LPARAM(0));
        Some((d, f))
    }
}
