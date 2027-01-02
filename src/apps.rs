//! Lista de aplicatii (din folderul virtual AppsFolder) si iconitele lor.
use crate::gfx::Pix;
use crate::sys;
use std::path::{Path, PathBuf};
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
/// Scurtaturile si programele: trase pe dock, raman fixate acolo.
pub fn keeps(p: &Path) -> bool { p.extension().is_some_and(|e| ["lnk", "exe", "url", "appref-ms"].iter().any(|x| e.eq_ignore_ascii_case(x))) }
/// Numele si id-ul sub care se fixeaza un fisier. Id-ul e cel al ferestrei pe care o deschide, ca aplicatia sa nu apara
/// de doua ori; cand nu exista asa ceva (un joc, o pagina, un profil de browser), pastram scurtatura in `dir`.
pub fn keep(apps: &[App], p: &Path, dir: &Path) -> Option<(String, String)> {
    let (name, full) = (p.file_stem()?.to_string_lossy().trim_end_matches(" - Shortcut").to_string(), p.to_string_lossy().to_string());
    let app = |a: &App| (a.name.clone(), a.id.clone());
    let program = |exe: &str| of(apps, &sys::Win { h: Default::default(), exe: exe.into(), aumid: String::new() }).map_or_else(|| (name.clone(), exe.to_string()), app);
    let is = |e: &str| p.extension().is_some_and(|x| x.eq_ignore_ascii_case(e));
    if is("exe") { return Some(program(&full)) }
    if is("lnk") {
        let (to, args, id) = link(p);
        let same = |a: &&App| !id.is_empty() && sys::same(&a.id, &id) || !to.is_empty() && (sys::same(&a.id, &to) || sys::same(&a.target, &to) && sys::same(&a.name, &name));
        if let Some(a) = apps.iter().find(same) { return Some(app(a)) }
        // scurtaturile unui instalator arata spre un program care tine doar iconita
        if args.is_empty() && !to.to_lowercase().contains("\\windows\\installer\\") && Path::new(&to).is_absolute() && Path::new(&to).exists() {
            return Some(if to.to_lowercase().ends_with(".exe") { program(&to) } else { (name, to) })
        }
    }
    copy(p, dir).inspect_err(|e| crate::log(&format!("scurtatura {full}: {e}"))).ok().map(|c| (name, c.to_string_lossy().into()))
}
/// Unde duce o scurtatura: programul, ce ii spune, si id-ul aplicatiei, daca are.
fn link(p: &Path) -> (String, String, String) {
    const ARGS: PROPERTYKEY = PROPERTYKEY { fmtid: GUID::from_u128(0x436f2667_14e2_4feb_b30a_146c53b5b674), pid: 100 };
    let w = sys::wide(&p.to_string_lossy());
    let i: Result<IShellItem2> = unsafe { SHCreateItemFromParsingName(PCWSTR(w.as_ptr()), None) };
    let get = |k: &PROPERTYKEY| i.as_ref().ok().and_then(|i| unsafe { let p = i.GetString(k).ok()?; let s = p.to_string().unwrap_or_default(); CoTaskMemFree(Some(p.0 as _)); Some(s.trim().to_string()) }).unwrap_or_default();
    (get(&TARGET), get(&ARGS), get(&windows::Win32::Storage::EnhancedStorage::PKEY_AppUserModel_ID))
}
/// O copie a noastra, ca fixarea sa nu dispara odata cu scurtatura de pe desktop.
fn copy(p: &Path, dir: &Path) -> std::io::Result<PathBuf> {
    if p.parent() == Some(dir) { return Ok(p.into()) }
    std::fs::create_dir_all(dir)?;
    let b = std::fs::read(p)?;
    let part = |s: Option<&std::ffi::OsStr>| s.unwrap_or_default().to_string_lossy().into_owned();
    let (s, e) = (part(p.file_stem()), part(p.extension()));
    for n in 1.. {
        let to = dir.join(if n == 1 { format!("{s}.{e}") } else { format!("{s} ({n}).{e}") });
        match std::fs::read(&to) { Ok(x) if x == b => return Ok(to), Ok(_) => continue, Err(_) => { std::fs::write(&to, &b)?; return Ok(to) } }
    }
    unreachable!()
}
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
        // in dock, fereastra de setari arata ca Settings, nu ca exe-ul nostru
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
/// None cand ajutorul n-a putut porni deloc: exe-ul e chiar atunci inlocuit, sau calculatorul abia se trezeste. Mai
/// incearca de cateva ori, ca lipsa raspunsului sa nu ramana raspuns. Se cheama numai de pe alt fir.
fn ask(a: &[String]) -> Option<Vec<u8>> {
    for wait in [300, 1000, 3000, 0] {
        #[cfg(feature = "probe")]
        let off = std::env::var_os("ABUR_ICOANE").is_some_and(|p| std::path::Path::new(&p).exists());
        #[cfg(not(feature = "probe"))]
        let off = false;
        if !off { if let Ok(o) = sys::me(a).stdout(std::process::Stdio::piped()).output() { return Some(o.stdout) } }
        std::thread::sleep(std::time::Duration::from_millis(wait));
    }
    None
}
pub fn ask_list() -> Vec<App> { ask(&["--apps".into()]).and_then(|b| serde_json::from_slice(&b).ok()).unwrap_or_default() }
/// Cheile care lipsesc din raspuns au ramas neintrebate; cele cu None chiar n-au iconita.
pub fn ask_icons(keys: Vec<String>, px: i32) -> Vec<(String, Option<Pix>)> {
    gather(keys, |k| ask(&[&["--icons".to_string(), px.to_string()], k].concat()))
}
/// Daca ajutorul cade la o iconita, o ia de la ea; cade si a doua oara, trece peste ea, ca sa nu le piarda pe celelalte.
fn gather(keys: Vec<String>, get: impl Fn(&[String]) -> Option<Vec<u8>>) -> Vec<(String, Option<Pix>)> {
    let (mut out, mut again) = (Vec::with_capacity(keys.len()), false);
    while out.len() < keys.len() {
        let left = &keys[out.len()..];
        let Some(b) = get(left) else { break };
        let v = pictures(&b);
        let n = v.len().min(left.len());
        out.extend(left.iter().cloned().zip(v));
        if n > 0 { again = false } else if again { out.push((left[0].clone(), None)); again = false } else { again = true }
    }
    out
}
/// Pozele intregi dintr-un raspuns; una fara marime inseamna ca nu exista.
fn pictures(mut b: &[u8]) -> Vec<Option<Pix>> {
    let mut v = vec![];
    while let Some((n, rest)) = b.split_at_checked(8) {
        let (w, h) = (u32::from_le_bytes(n[..4].try_into().unwrap()), u32::from_le_bytes(n[4..].try_into().unwrap()));
        let Some((d, rest)) = (w as usize).checked_mul(h as usize).and_then(|n| n.checked_mul(4)).and_then(|n| rest.split_at_checked(n)) else { break };
        v.push((!d.is_empty()).then(|| Pix { w, h, data: d.to_vec() }));
        b = rest;
    }
    v
}

#[cfg(test)]
mod tests {
    use super::*;
    #[test] fn a_dropped_shortcut_finds_its_app() {
        let d = std::env::temp_dir().join(format!("abur-scurtaturi-{}", std::process::id()));
        let (from, to) = (d.join("de"), d.join("in"));
        std::fs::create_dir_all(&from).unwrap();
        let app = |name: &str, id: &str, target: &str| App { name: name.into(), id: id.into(), target: target.into() };
        let apps = [app("Paint", "Paint.Id", "C:\\Apps\\paint.exe"), app("Notes", "Notes.Id", "")];
        let pin = |p: &Path| keep(&apps, p, &to).unwrap();
        // aceeasi cheie ca a ferestrei: dupa cale, dupa nume, sau chiar calea
        assert_eq!(pin(Path::new("c:\\apps\\PAINT.exe")), ("Paint".into(), "Paint.Id".into()));
        assert_eq!(pin(Path::new("D:\\x\\notes.exe")).1, "Notes.Id");
        assert_eq!(pin(Path::new("D:\\x\\Joc.exe")), ("Joc".into(), "D:\\x\\Joc.exe".into()));
        // un joc din Steam: pastram o copie, o singura data
        let u = from.join("Joc mare - Shortcut.url");
        std::fs::write(&u, "[InternetShortcut]\nURL=steam://rungameid/1").unwrap();
        let (n, k) = pin(&u);
        assert_eq!((n.as_str(), k == pin(&u).1, Path::new(&k).parent() == Some(to.as_path())), ("Joc mare", true, true));
        std::fs::write(&u, "[InternetShortcut]\nURL=steam://rungameid/2").unwrap();
        assert!(pin(&u).1.ends_with("Joc mare - Shortcut (2).url"));
        assert_eq!(pin(Path::new(&k)).1, k);
        assert!(keeps(&u) && keeps(Path::new("a.LNK")) && !keeps(Path::new("a.txt")) && !keeps(Path::new("lnk")));
        std::fs::remove_dir_all(&d).unwrap();
    }
    use std::cell::Cell;
    fn keys(s: &str) -> Vec<String> { s.chars().map(String::from).collect() }
    fn one(k: &str) -> Vec<u8> { if k == "-" { vec![0; 8] } else { [&1u32.to_le_bytes()[..], &1u32.to_le_bytes(), &[k.as_bytes()[0]; 4]].concat() } }
    fn seen(v: Vec<(String, Option<Pix>)>) -> String { v.into_iter().map(|(k, p)| match p { Some(p) if p.data == [k.as_bytes()[0]; 4] => k, Some(_) => "!".into(), None => "?".into() }).collect() }
    #[test] fn icons_come_back_in_order() {
        assert_eq!(seen(gather(keys("ab-c"), |k| Some(k.iter().flat_map(|k| one(k)).collect()))), "ab?c");
    }
    #[test] fn one_bad_icon_does_not_take_the_others() {
        // ajutorul moare de fiecare data la x, dupa ce a scris o bucata din el
        let n = Cell::new(0);
        let v = gather(keys("abxcd"), |k| { n.set(n.get() + 1); let mut o = vec![]; for k in k { let p = one(k); if k == "x" { o.extend(&p[..9]); break } o.extend(p) } Some(o) });
        assert_eq!((seen(v).as_str(), n.get()), ("ab?cd", 4));
    }
    #[test] fn no_answer_is_not_an_answer() {
        assert!(gather(keys("ab"), |_| None).is_empty());
        let n = Cell::new(0);
        let v = gather(keys("abc"), |k| { n.set(n.get() + 1); (n.get() == 1).then(|| one(&k[0])) });
        assert_eq!(seen(v), "a");
    }
}
