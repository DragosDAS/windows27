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
    Some(if ok { PathBuf::from(String::from_utf16_lossy(&b[..b.iter().position(|c| *c == 0)?])) } else { PathBuf::new() })
}
unsafe fn picked(v: &IFolderView2) -> Option<PathBuf> {
    let p = v.GetSelection(false).ok()?.GetItemAt(0).ok()?.GetDisplayName(SIGDN_FILESYSPATH).ok()?;
    let s = p.to_string().ok();
    CoTaskMemFree(Some(p.0 as _));
    s.map(PathBuf::from)
}
/// Ce arata fereastra Explorer: folderul si fisierul ales. O inchide doar daca e un folder adevarat;
/// Recycle Bin, Control Panel, arhivele si cautarile raman la el.
pub fn take(h: HWND) -> Option<(PathBuf, Option<PathBuf>)> {
    unsafe {
        let t = Instant::now();
        let nap = || std::thread::sleep(Duration::from_millis(15));
        // fereastra apare inaintea folderului din ea
        let (v, d) = loop {
            if let Some(x) = view(h).and_then(|v| folder(&v).map(|d| (v, d))) { break x }
            if t.elapsed() > Duration::from_secs(4) || !IsWindow(Some(h)).as_bool() { return None }
            nap();
        };
        if !d.is_dir() { return None }
        let _ = ShowWindowAsync(h, SW_HIDE);
        // „Show in folder” alege fisierul abia dupa ce s-a deschis folderul
        let t = Instant::now();
        let f = loop { let f = picked(&v); if f.is_some() || t.elapsed() > Duration::from_millis(200) { break f } nap() };
        let _ = PostMessageW(Some(h), WM_CLOSE, WPARAM(0), LPARAM(0));
        Some((d, f))
    }
}
