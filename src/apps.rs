//! Lista de aplicatii (din folderul virtual AppsFolder) si iconitele lor.
use crate::gfx::Pix;
use crate::sys;
use windows::core::*;
use windows::Win32::Foundation::*;
use windows::Win32::Graphics::Gdi::*;
use windows::Win32::System::Com::*;
use windows::Win32::UI::Shell::*;

#[derive(Clone, Debug, serde::Serialize, serde::Deserialize)]
pub struct App { pub name: String, pub id: String, pub target: String }

fn disp(i: &IShellItem, k: SIGDN) -> String {
    unsafe {
        let Ok(p) = i.GetDisplayName(k) else { return String::new() };
        let s = p.to_string().unwrap_or_default();
        CoTaskMemFree(Some(p.0 as _));
        s
    }
}
// PKEY_Link_TargetParsingPath
pub const TARGET: PROPERTYKEY = PROPERTYKEY { fmtid: GUID::from_u128(0xb9b4b3fc_2b51_4a42_b5d8_324146afcf25), pid: 2 };

pub fn list() -> Vec<App> {
    let go = || -> Result<Vec<App>> {
        unsafe {
            let root: IShellItem = SHGetKnownFolderItem(&FOLDERID_AppsFolder, KF_FLAG_DEFAULT, None)?;
            let en: IEnumShellItems = root.BindToHandler(None, &BHID_EnumItems)?;
            let mut out = vec![];
            loop {
                let mut one = [None];
                let mut n = 0;
                if en.Next(&mut one, Some(&mut n)).is_err() || n == 0 { break }
                let Some(i) = one[0].take() else { break };
                let target = i.cast::<IShellItem2>().and_then(|i| i.GetString(&TARGET)).map(|p| { let s = p.to_string().unwrap_or_default(); CoTaskMemFree(Some(p.0 as _)); s }).unwrap_or_default();
                let a = App { name: disp(&i, SIGDN_NORMALDISPLAY), id: disp(&i, SIGDN_PARENTRELATIVEPARSING), target };
                let l = a.name.to_lowercase();
                if !l.starts_with("uninstall") && !l.contains("readme") && !a.id.starts_with("http") { out.push(a) }
            }
            // nu e o aplicatie, dar de cautat il cauta oricine
            out.push(App { name: "Recycle Bin".into(), id: crate::files::TRASH.into(), target: String::new() });
            // scos din Windows, calculatorul nostru ramane de gasit
            if !out.iter().any(|a| is_calc(&a.id)) { if let Some(w) = std::env::var_os("SystemRoot") { out.push(App { name: "Calculator".into(), id: format!("{}\\System32\\calc.exe", w.to_string_lossy()), target: String::new() }) } }
            out.sort_by_key(|a| a.name.to_lowercase());
            Ok(out)
        }
    };
    go().unwrap_or_else(|e| { crate::log(&format!("aplicatii: {e}")); vec![] })
}

/// Calculatorul din Windows, in locul caruia se deschide al nostru.
pub fn is_calc(id: &str) -> bool { let i = id.to_lowercase(); i.contains("microsoft.windowscalculator_") || i.ends_with("\\system32\\calc.exe") }
fn stem(p: &str) -> &str { let f = p.rsplit('\\').next().unwrap_or(p); f.rsplit_once('.').map_or(f, |x| x.0) }
/// Gaseste aplicatia careia ii apartine o fereastra.
pub fn of<'a>(apps: &'a [App], w: &sys::Win) -> Option<&'a App> {
    let s = stem(&w.exe);
    // fereastra noastra de fisiere sta sub iconita File Explorer
    if w.aumid == crate::files::AUMID { return apps.iter().find(|a| a.id == "Microsoft.Windows.Explorer") }
    if w.aumid == crate::calc::win::AUMID { return apps.iter().find(|a| is_calc(&a.id)) }
    // iar cea de sarcini, sub Task Manager
    if w.aumid == crate::task::AUMID { return apps.iter().find(|a| a.target.to_lowercase().ends_with("\\taskmgr.exe")) }
    (!w.aumid.is_empty()).then(|| apps.iter().find(|a| sys::same(&a.id, &w.aumid))).flatten()
        .or_else(|| sys::same(s, "explorer").then(|| apps.iter().find(|a| a.id == "Microsoft.Windows.Explorer")).flatten())
        .or_else(|| (!w.exe.is_empty()).then(|| apps.iter().find(|a| sys::same(&a.target, &w.exe))).flatten())
        .or_else(|| (s.len() > 2).then(|| apps.iter().find(|a| sys::same(&a.name, s))).flatten())
}
pub fn exe_name(exe: &str) -> String { stem(exe).to_string() }

pub fn path(key: &str) -> String { if key.contains(":\\") && !key.starts_with('{') || key.starts_with("shell:") { key.into() } else { format!("shell:AppsFolder\\{key}") } }

/// `key` e fie un id din AppsFolder, fie calea unui fisier.
pub fn icon(key: &str, px: i32) -> Option<Pix> {
    unsafe {
        // exe-ul nostru nu are iconita; fereastra de setari o imprumuta pe cea de la Settings
        let ours = key.contains(":\\") && std::env::current_exe().is_ok_and(|e| sys::same(&e.to_string_lossy(), key));
        let p = sys::wide(&path(if ours { "windows.immersivecontrolpanel_cw5n1h2txyewy!microsoft.windows.immersivecontrolpanel" } else { key }));
        let f: IShellItemImageFactory = SHCreateItemFromParsingName(PCWSTR(p.as_ptr()), None).ok()?;
        let h = f.GetImage(SIZE { cx: px, cy: px }, SIIGBF_ICONONLY).ok()?;
        let out = pixels(h);
        let _ = DeleteObject(h.into());
        out
    }
}
pub unsafe fn from_icon(h: windows::Win32::UI::WindowsAndMessaging::HICON) -> Option<Pix> {
    let mut i = Default::default();
    windows::Win32::UI::WindowsAndMessaging::GetIconInfo(h, &mut i).ok()?;
    let mut out = pixels(i.hbmColor);
    // pictogramele vechi n-au transparenta in culori, ci o masca separata
    if let (Some(p), Some(m)) = (&mut out, pixels(i.hbmMask)) {
        if p.data.chunks(4).all(|c| c[3] == 255) && p.data.len() == m.data.len() {
            for (c, k) in p.data.chunks_mut(4).zip(m.data.chunks(4)) { if k[0] != 0 { c.fill(0) } }
        }
    }
    let _ = DeleteObject(i.hbmColor.into());
    let _ = DeleteObject(i.hbmMask.into());
    out
}
pub unsafe fn pixels(h: HBITMAP) -> Option<Pix> {
    let mut b = BITMAP::default();
    if GetObjectW(h.into(), size_of::<BITMAP>() as i32, Some(&mut b as *mut _ as _)) == 0 { return None }
    let (w, ht) = (b.bmWidth, b.bmHeight.abs());
    let mut bi = BITMAPINFO { bmiHeader: BITMAPINFOHEADER { biSize: size_of::<BITMAPINFOHEADER>() as u32, biWidth: w, biHeight: -ht, biPlanes: 1, biBitCount: 32, ..Default::default() }, ..Default::default() };
    let mut data = vec![0u8; (w * ht * 4) as usize];
    let dc = GetDC(None);
    let n = GetDIBits(dc, h, 0, ht as u32, Some(data.as_mut_ptr() as _), &mut bi, DIB_RGB_COLORS);
    ReleaseDC(None, dc);
    if n == 0 { return None }
    if data.chunks(4).all(|p| p[3] == 0) { data.chunks_mut(4).for_each(|p| p[3] = 255) }
    // siguranta: culorile trebuie sa fie premultiplicate
    if data.chunks(4).any(|p| p[0].max(p[1]).max(p[2]) > p[3]) {
        for p in data.chunks_mut(4) { let a = p[3] as u32; for k in 0..3 { p[k] = (p[k] as u32 * a / 255) as u8 } }
    }
    Some(Pix { w: w as u32, h: ht as u32, data })
}

pub fn pinned() -> Vec<String> {
    let d = sys::folder(&FOLDERID_RoamingAppData).join("Microsoft\\Internet Explorer\\Quick Launch\\User Pinned\\TaskBar");
    let mut v: Vec<String> = std::fs::read_dir(d).into_iter().flatten().flatten().filter_map(|e| e.file_name().to_str().and_then(|s| s.strip_suffix(".lnk")).map(String::from)).collect();
    v.sort_by_key(|n| if n == "File Explorer" { 0 } else { 1 });
    v
}

// ---- Proces ajutator: shell-ul Windows incarca zeci de MB, asa ca il chemam intr-un proces
// separat care se inchide imediat ce raspunde.
pub fn helper(a: &[String]) -> bool {
    use std::io::Write;
    if !matches!(a.get(1).map(String::as_str), Some("--apps" | "--icons" | "--open" | "--admin" | "--with")) { return false }
    unsafe { let _ = CoInitializeEx(None, COINIT_APARTMENTTHREADED); }
    let mut o = std::io::stdout().lock();
    match a.get(1).map(String::as_str) {
        Some("--apps") => { let _ = serde_json::to_writer(&mut o, &list()); }
        Some("--icons") => for k in &a[3..] {
            let p = icon(k, a[2].parse().unwrap_or(48)).unwrap_or(Pix { w: 0, h: 0, data: vec![] });
            let _ = o.write_all(&p.w.to_le_bytes()).and_then(|_| o.write_all(&p.h.to_le_bytes())).and_then(|_| o.write_all(&p.data));
        },
        Some("--with") if a.len() > 4 => sys::with_here(&a[2], &a[3], &a[4..]),
        Some(k @ ("--open" | "--admin")) if a.len() == 3 => sys::open_here(&a[2], k == "--admin"),
        _ => return false,
    }
    true
}
fn ask(a: &[String]) -> Vec<u8> { sys::me(a).stdout(std::process::Stdio::piped()).output().map(|o| o.stdout).unwrap_or_default() }
pub fn ask_list() -> Vec<App> { serde_json::from_slice(&ask(&["--apps".into()])).unwrap_or_default() }
pub fn ask_icons(keys: Vec<String>, px: i32) -> Vec<(String, Option<Pix>)> {
    let mut a = vec!["--icons".to_string(), px.to_string()];
    a.extend(keys.iter().cloned());
    let b = ask(&a);
    let mut i = 0;
    keys.into_iter().map(|k| {
        let n = |i: usize| b.get(i..i + 4).map_or(0, |x| u32::from_le_bytes(x.try_into().unwrap()));
        let (w, h) = (n(i), n(i + 4));
        let len = (w * h * 4) as usize;
        let d = b.get(i + 8..i + 8 + len).filter(|_| len > 0).map(|d| Pix { w, h, data: d.to_vec() });
        i += 8 + len;
        (k, d)
    }).collect()
}
