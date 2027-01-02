//! Ecranele si fundalul Windows-ului: ce se poate alege pentru fiecare si alegerea ta. Totul merge pe alt fir, fiindca
//! Windows raspunde uneori abia dupa o secunda, cat se stinge si se aprinde ecranul.
use crate::gfx::Pix;
use crate::{files, gear, lean, ram, sys, text};
use std::path::{Path, PathBuf};
use std::sync::atomic::{AtomicBool, Ordering::SeqCst};
use std::sync::{mpsc, Mutex};
use std::time::{Duration, Instant};
use windows::core::*;
use windows::Win32::Devices::Display::*;
use windows::Win32::Foundation::*;
use windows::Win32::Graphics::Gdi::*;
use windows::Win32::System::Com::*;
use windows::Win32::UI::Shell::Common::COMDLG_FILTERSPEC;
use windows::Win32::UI::Shell::*;
use windows::Win32::UI::WindowsAndMessaging::*;

#[derive(Clone, Copy, PartialEq, Debug)]
pub enum K { Glow, Size, Rate, Scale, Turn, Photo, Fit, Apps, Bar, Clear, Text(text::T), Ram(ram::R) }
/// Latime, inaltime, de cate ori pe secunda, cum e intors. La scara si la poza conteaza doar primul numar.
type Val = [i32; 4];
#[derive(Clone)]
pub struct One { pub text: String, pub hint: &'static str, v: Val }
impl One { pub fn new(text: &str, hint: &'static str, v: i32) -> One { One { text: text.into(), hint, v: [v, 0, 0, 0] } } pub fn is(&self) -> i32 { self.v[0] } }
#[derive(Clone)]
pub enum How {
    /** raspunsurile si cel de acum */ List(Vec<One>, usize), Flip(bool), Photo(Option<Pix>),
    Bar { range: (i32, i32), step: i32, /** cum e de la inceput, daca exista asa ceva */ def: Option<i32>, val: i32, say: fn(i32) -> String },
    /** o culoare, aleasa de pe curcubeu */ Tint(u32), /** butonul si daca se poate apasa */ Push(&'static str, bool),
    /** desenul care arata ce ai ales */ Show, /** doar o vorba */ Word,
}
/// Un rand din pagina. `on`: 0 e al ecranului, 1 al fundalului, 2 al scrisului, 3 al luminilor.
#[derive(Clone)]
pub struct Set { pub on: u8, pub head: String, pub name: &'static str, pub note: String, pub how: How, pub what: K, pub dev: [u16; 32] }
/// Ce era inainte si ce e acum: cat nu ai spus ca vezi bine, Windows nu tine minte schimbarea.
#[derive(Clone)]
pub struct Back { dev: [u16; 32], was: Val, now: Val }
pub enum Done { Ok, /** trebuie intrebat daca se vede */ Wait(Back), No }

const THEME: &str = "Software\\Microsoft\\Windows\\CurrentVersion\\Themes\\Personalize";
/// Scarile din Windows; un ecran le are doar pe cele dintre limitele lui.
const SCALES: [i32; 12] = [100, 125, 150, 175, 200, 225, 250, 300, 350, 400, 450, 500];
const FITS: [(&str, DESKTOP_WALLPAPER_POSITION); 6] = [("Fill", DWPOS_FILL), ("Fit", DWPOS_FIT), ("Stretch", DWPOS_STRETCH), ("Tile", DWPOS_TILE), ("Center", DWPOS_CENTER), ("Span", DWPOS_SPAN)];
/// Poza mica de pe pagina, in pixeli.
const FACE: (u32, u32) = (256, 144);

pub fn read() -> Vec<Set> {
    unsafe { let _ = CoInitializeEx(None, COINIT_APARTMENTTHREADED); }
    let mut v = displays(lamps());
    // scrisul are un grup pentru fiecare ecran, cu aceleasi titluri
    let mut each: Vec<(String, [u16; 32])> = vec![];
    for s in &v { if each.last().is_none_or(|e| e.1 != s.dev) { each.push((s.head.clone(), s.dev)) } }
    v.extend(wall());
    v.extend(text::rows(&each));
    v.extend(ram::rows());
    v
}

// ---------- ecranele ----------
struct Scr { inner: bool, dev: [u16; 32], name: String, at: (LUID, u32), /** marimea pentru care e facut */ best: (i32, i32) }
unsafe fn ask<T: Default>(t: i32, at: (LUID, u32)) -> Option<T> {
    // fiecare intrebare incepe cu acelasi antet
    let mut q = T::default();
    let h = &mut q as *mut T as *mut DISPLAYCONFIG_DEVICE_INFO_HEADER;
    *h = DISPLAYCONFIG_DEVICE_INFO_HEADER { r#type: DISPLAYCONFIG_DEVICE_INFO_TYPE(t), size: size_of::<T>() as u32, adapterId: at.0, id: at.1 };
    (DisplayConfigGetDeviceInfo(h) == 0).then_some(q)
}
/// E ecranul laptopului, nu unul legat cu cablu?
pub fn built_in(dev: &[u16; 32]) -> bool { screens().iter().any(|s| s.inner && s.dev == *dev) }
fn screens() -> Vec<Scr> {
    unsafe {
        let (mut p, mut m) = (0, 0);
        if GetDisplayConfigBufferSizes(QDC_ONLY_ACTIVE_PATHS, &mut p, &mut m).is_err() { return vec![] }
        let (mut ps, mut ms) = (vec![DISPLAYCONFIG_PATH_INFO::default(); p as usize], vec![DISPLAYCONFIG_MODE_INFO::default(); m as usize]);
        if QueryDisplayConfig(QDC_ONLY_ACTIVE_PATHS, &mut p, ps.as_mut_ptr(), &mut m, ms.as_mut_ptr(), None).is_err() { return vec![] }
        let mut v: Vec<Scr> = vec![];
        for p in &ps[..p as usize] {
            let (at, to) = ((p.sourceInfo.adapterId, p.sourceInfo.id), (p.targetInfo.adapterId, p.targetInfo.id));
            let Some(s) = ask::<DISPLAYCONFIG_SOURCE_DEVICE_NAME>(DISPLAYCONFIG_DEVICE_INFO_GET_SOURCE_NAME.0, at) else { continue };
            // doua ecrane cu aceeasi imagine sunt unul singur
            if v.iter().any(|x| x.dev == s.viewGdiDeviceName) { continue }
            let t = ask::<DISPLAYCONFIG_TARGET_DEVICE_NAME>(DISPLAYCONFIG_DEVICE_INFO_GET_TARGET_NAME.0, to).unwrap_or_default();
            let b = ask::<DISPLAYCONFIG_TARGET_PREFERRED_MODE>(DISPLAYCONFIG_DEVICE_INFO_GET_TARGET_PREFERRED_MODE.0, to).unwrap_or_default();
            let n = String::from_utf16_lossy(&t.monitorFriendlyDeviceName);
            let n = n.trim_end_matches('\0').trim();
            let n = if t.outputTechnology == DISPLAYCONFIG_OUTPUT_TECHNOLOGY_INTERNAL { "Built-in screen" } else if n.is_empty() { "Screen" } else { n };
            // in poze nu apar monitoarele de pe calculatorul pe care au fost facute
            let n = if crate::demo() { ["Side screen", "Studio OLED"][v.len() % 2] } else { n };
            let inner = matches!(t.outputTechnology, DISPLAYCONFIG_OUTPUT_TECHNOLOGY_INTERNAL | DISPLAYCONFIG_OUTPUT_TECHNOLOGY_DISPLAYPORT_EMBEDDED | DISPLAYCONFIG_OUTPUT_TECHNOLOGY_UDI_EMBEDDED | DISPLAYCONFIG_OUTPUT_TECHNOLOGY_LVDS);
            v.push(Scr { inner, dev: s.viewGdiDeviceName, name: n.into(), at, best: (b.width as i32, b.height as i32) });
        }
        v
    }
}
fn mode(dev: &[u16; 32], i: ENUM_DISPLAY_SETTINGS_MODE) -> Option<DEVMODEW> {
    let mut m = DEVMODEW { dmSize: size_of::<DEVMODEW>() as u16, ..Default::default() };
    unsafe { EnumDisplaySettingsExW(PCWSTR(dev.as_ptr()), i, &mut m, ENUM_DISPLAY_SETTINGS_FLAGS(0)) }.as_bool().then_some(m)
}
fn val(m: &DEVMODEW) -> Val { [m.dmPelsWidth as i32, m.dmPelsHeight as i32, m.dmDisplayFrequency as i32, unsafe { m.Anonymous1.Anonymous2.dmDisplayOrientation.0 } as i32] }
/// Marimile, de la cea mai mare. Fiecare pastreaza frecventa de acum daca o are; altfel, cea mai apropiata de sub ea.
fn sizes(all: &[Val], now: Val) -> Vec<Val> {
    let mut v: Vec<(i32, i32)> = all.iter().map(|m| (m[0], m[1])).filter(|s| s.0.min(s.1) >= 600).chain([(now[0], now[1])]).collect();
    v.sort_by_key(|s| (-s.0, -s.1)); v.dedup();
    v.into_iter().map(|(w, h)| {
        let hz = || all.iter().filter(move |m| (m[0], m[1]) == (w, h)).map(|m| m[2]);
        [w, h, hz().filter(|z| *z <= now[2]).max().or(hz().min()).unwrap_or(now[2]), now[3]]
    }).collect()
}
fn rates(all: &[Val], now: Val) -> Vec<Val> {
    let mut v: Vec<i32> = all.iter().filter(|m| m[..2] == now[..2]).map(|m| m[2]).chain([now[2]]).collect();
    v.sort_by_key(|z| -z); v.dedup();
    v.into_iter().map(|z| [now[0], now[1], z, now[3]]).collect()
}
/// Cele patru pozitii. Intors pe o parte, latimea devine inaltime.
fn turns(now: Val) -> Vec<One> {
    // un ecran facut in picioare e „Portrait” cand nu e intors deloc
    let tall = (now[0] < now[1]) != (now[3] & 1 == 1);
    (0..4).map(|t| {
        let (w, h) = if (t ^ now[3]) & 1 == 1 { (now[1], now[0]) } else { (now[0], now[1]) };
        One { text: ["Landscape", "Portrait", "Landscape, upside down", "Portrait, upside down"][if tall { [1, 0, 3, 2][t as usize] } else { t as usize }].into(), hint: "", v: [w, h, now[2], t] }
    }).collect()
}
/// Windows numara scarile de la cea recomandata: minus una, zero, plus una.
#[repr(C)]
#[derive(Default)]
struct Dpi { h: DISPLAYCONFIG_DEVICE_INFO_HEADER, min: i32, cur: i32, max: i32 }
#[repr(C)]
struct DpiSet { h: DISPLAYCONFIG_DEVICE_INFO_HEADER, to: i32 }
fn scales(min: i32, cur: i32, max: i32) -> (Vec<One>, usize) {
    let (own, n) = (min.unsigned_abs() as usize, SCALES.len() as i32);
    let v: Vec<One> = SCALES[..(max - min + 1).clamp(1, n) as usize].iter().enumerate().map(|(i, s)| One { text: format!("{s}%"), hint: if i == own { "Recommended" } else { "" }, v: [i as i32 + min, 0, 0, 0] }).collect();
    let at = ((cur - min).max(0) as usize).min(v.len() - 1);
    (v, at)
}
/// Luminozitatea fiecarui ecran, ceruta deodata: un monitor raspunde abia dupa vreo zecime de secunda.
fn lamps() -> Vec<([u16; 32], isize, mpsc::Receiver<()>)> {
    sys::monitors().into_iter().map(|m| {
        let ((tx, rx), id) = (mpsc::channel(), m.id.0 as isize);
        // un raspuns intarziat se pune pe rand cand vine
        std::thread::spawn(move || { gear::glow(id); if tx.send(()).is_err() { crate::setup::shone() } });
        (m.name, id, rx)
    }).collect()
}
/// Cat tragi de bara, se vede pe loc.
pub fn glow(dev: &[u16; 32], v: i32) { if let Some(m) = monitor(dev) { gear::glow_set(m, v as f32 / 100.) } }
/// Randul luminozitatii, dupa ce stim despre monitor.
pub fn lit(m: isize) -> (String, How) {
    match gear::heard(m) {
        Some(Some(k)) => (String::new(), How::Bar { range: (0, 100), step: 1, def: None, val: (k * 100.).round() as i32, say: |v| format!("{v}%") }),
        Some(None) => ("This monitor doesn't answer. Some need DDC/CI turned on in their own menu.".into(), How::Word),
        None => ("Asking the monitor…".into(), How::Word),
    }
}
/// Monitorul cu numele asta, daca mai e legat.
pub fn monitor(dev: &[u16; 32]) -> Option<isize> { sys::monitors().iter().find(|m| m.name == *dev).map(|m| m.id.0 as isize) }
fn displays(lamps: Vec<([u16; 32], isize, mpsc::Receiver<()>)>) -> Vec<Set> {
    // pagina nu sta dupa unul care tace
    let till = Instant::now() + Duration::from_millis(400);
    let mut all: Vec<(Scr, DEVMODEW)> = screens().into_iter().filter_map(|s| { let m = mode(&s.dev, ENUM_CURRENT_SETTINGS)?; Some((s, m)) }).collect();
    // cel principal sta mereu in 0,0
    let at = |m: &DEVMODEW| { let p = unsafe { m.Anonymous1.Anonymous2.dmPosition }; (p.x, p.y) };
    all.sort_by_key(|x| { let p = at(&x.1); (p != (0, 0), p) });
    let (n, mut v) = (all.len(), vec![]);
    for (i, (s, m)) in all.iter().enumerate() {
        let now = val(m);
        let head = if n == 1 { s.name.clone() } else { format!("{}. {}{}", i + 1, s.name, if i == 0 { ", the main one" } else { "" }) };
        let mut modes: Vec<Val> = vec![];
        for i in 0.. {
            let Some(m) = mode(&s.dev, ENUM_DISPLAY_SETTINGS_MODE(i)) else { break };
            // imaginile intretesute si cele cu putine culori sunt pentru televizoare vechi
            if m.dmBitsPerPel == 32 && unsafe { m.Anonymous2.dmDisplayFlags } & 2 == 0 { modes.push(val(&m)) }
        }
        let lamp = lamps.iter().find(|l| l.0 == s.dev);
        if let Some(l) = lamp { let _ = l.2.recv_timeout(till.saturating_duration_since(Instant::now())); }
        let (note, how) = lit(lamp.map_or(0, |l| l.1));
        v.push(Set { on: 0, head: head.clone(), name: "Brightness", note, how, what: K::Glow, dev: s.dev });
        let mut add = |name, note: &str, what, (l, at): (Vec<One>, usize)| v.push(Set { on: 0, head: head.clone(), name, note: note.into(), how: How::List(l, at), what, dev: s.dev });
        let best = if now[3] & 1 == 1 { (s.best.1, s.best.0) } else { s.best };
        let here = |v: &[Val], k: usize| v.iter().position(|x| x[..=k] == now[..=k]).unwrap_or(0);
        let l = sizes(&modes, now);
        add("Resolution", "", K::Size, (l.iter().map(|v| One { text: format!("{} × {}", v[0], v[1]), hint: if (v[0], v[1]) == best { "Recommended" } else { "" }, v: *v }).collect(), here(&l, 1)));
        if let Some(d) = unsafe { ask::<Dpi>(-3, s.at) } { add("Scale", "How big text, apps and everything else are.", K::Scale, scales(d.min, d.cur, d.max)) }
        let l = rates(&modes, now);
        add("Refresh rate", "", K::Rate, (l.iter().map(|v| One { text: if v[2] < 2 { "Default".into() } else { format!("{} Hz", v[2]) }, hint: "", v: *v }).collect(), here(&l, 2)));
        add("Orientation", "", K::Turn, (turns(now), now[3].clamp(0, 3) as usize));
    }
    v
}
/// `how` zero: doar pana te razgandesti sau iesi din cont.
fn show(dev: &[u16; 32], v: Val, how: CDS_TYPE) -> bool {
    let Some(mut m) = mode(dev, ENUM_CURRENT_SETTINGS) else { return false };
    (m.dmPelsWidth, m.dmPelsHeight, m.dmDisplayFrequency) = (v[0] as u32, v[1] as u32, v[2] as u32);
    m.Anonymous1.Anonymous2.dmDisplayOrientation = DEVMODE_DISPLAY_ORIENTATION(v[3] as u32);
    m.dmFields = DM_PELSWIDTH | DM_PELSHEIGHT | DM_DISPLAYFREQUENCY | DM_DISPLAYORIENTATION;
    unsafe { ChangeDisplaySettingsExW(PCWSTR(dev.as_ptr()), Some(&m), None, how, None) == DISP_CHANGE_SUCCESSFUL }
}
/// Schimbarea la care inca nu ai raspuns. E scrisa inainte sa fie facuta: oricum s-ar inchide fereastra, stim ce dam inapoi.
static OPEN: Mutex<Option<Back>> = Mutex::new(None);
static SHUT: AtomicBool = AtomicBool::new(false);
pub fn undo(b: &Back) {
    // intai tot ce stie Windows, ca si celelalte ecrane sa se intoarca la locul lor; apoi ecranul asta, daca fusese schimbat de altcineva
    unsafe { ChangeDisplaySettingsExW(PCWSTR::null(), None, None, CDS_TYPE(0), None); }
    if mode(&b.dev, ENUM_CURRENT_SETTINGS).is_none_or(|m| val(&m) != b.was) { show(&b.dev, b.was, CDS_TYPE(0)); }
    *OPEN.lock().unwrap() = None;
}
pub fn keep(b: &Back) -> bool { let mut o = OPEN.lock().unwrap(); let ok = show(&b.dev, b.now, CDS_UPDATEREGISTRY); if ok { *o = None } ok }
/// La inchidere: fara raspuns, ecranul e iar cum a fost, iar o schimbare abia ceruta nu se mai face.
pub fn leave() {
    SHUT.store(true, SeqCst);
    let b = OPEN.lock().unwrap().clone();
    if let Some(b) = b { undo(&b) }
}
/// La fel, dintr-o cadere: daca lacatul e luat, nu asteptam dupa el.
pub fn fall() { SHUT.store(true, SeqCst); if let Ok(Some(b)) = OPEN.try_lock().map(|mut b| b.take()) { unsafe { ChangeDisplaySettingsExW(PCWSTR::null(), None, None, CDS_TYPE(0), None); } show(&b.dev, b.was, CDS_TYPE(0)); } }

// ---------- fundalul si culorile ----------
fn desk() -> Result<IDesktopWallpaper> { unsafe { CoCreateInstance(&DesktopWallpaper, None, CLSCTX_ALL) } }
unsafe fn text(p: PWSTR) -> String { let s = p.to_string().unwrap_or_default(); CoTaskMemFree(Some(p.0 as _)); s }
/// Poza de acum; cu cate una pe fiecare ecran, cea de pe primul.
unsafe fn photo(d: &IDesktopWallpaper) -> PathBuf {
    let s = d.GetWallpaper(PCWSTR::null()).map(|p| text(p)).unwrap_or_default();
    if !s.is_empty() { return s.into() }
    d.GetMonitorDevicePathAt(0).and_then(|m| { let r = d.GetWallpaper(PCWSTR(m.0)); CoTaskMemFree(Some(m.0 as _)); r }).map(|p| text(p)).unwrap_or_default().into()
}
fn wall() -> Vec<Set> {
    let mut v = vec![];
    let mut add = |head: &str, name, note: String, what, how| v.push(Set { on: 1, head: head.into(), name, note, how, what, dev: [0; 32] });
    match desk() {
        Ok(d) => unsafe {
            let p = photo(&d);
            let slides = d.GetStatus().is_ok_and(|s| s.0 & DSS_SLIDESHOW.0 != 0);
            let name = p.file_name().map_or(String::new(), |n| n.to_string_lossy().into_owned());
            add("Background", "Picture", if slides { format!("A slide show, now at {name}") } else if name.is_empty() { "None, just a color.".into() } else { name }, K::Photo, How::Photo((!p.as_os_str().is_empty()).then(|| files::face(&p, FACE)).flatten()));
            let now = d.GetPosition().unwrap_or(DWPOS_FILL);
            add("Background", "How it fits", String::new(), K::Fit, How::List(FITS.iter().map(|f| One { text: f.0.into(), hint: "", v: [f.1 .0, 0, 0, 0] }).collect(), FITS.iter().position(|f| f.1 == now).unwrap_or(0)));
        },
        Err(e) => crate::log(&format!("fundal: {e}")),
    }
    let dark = |n| How::Flip(lean::read(THEME, n) == Some(0));
    add("Colors", "Dark mode in apps", "In those that follow Windows.".into(), K::Apps, dark("AppsUseLightTheme"));
    add("Colors", "Dark mode in Windows", "In its taskbar, Start and menus.".into(), K::Bar, dark("SystemUsesLightTheme"));
    add("Colors", "Transparency", "Abur's glass needs it too.".into(), K::Clear, How::Flip(sys::transparency()));
    v
}
/// Alege o poza. Fereastra de ales e a noastra, daca ai lasat-o sa tina locul celei din Windows.
unsafe fn choose(own: HWND) -> Option<PathBuf> {
    let d: IFileOpenDialog = CoCreateInstance(&FileOpenDialog, None, CLSCTX_ALL).ok()?;
    let _ = d.SetFileTypes(&[COMDLG_FILTERSPEC { pszName: w!("Pictures"), pszSpec: w!("*.jpg;*.jpeg;*.jfif;*.png;*.bmp;*.gif;*.tif;*.tiff;*.webp;*.heic;*.heif;*.avif") }]);
    let _ = d.SetTitle(w!("Choose a background"));
    let _ = d.SetOptions(FOS_FILEMUSTEXIST | FOS_FORCEFILESYSTEM | FOS_NOCHANGEDIR);
    d.Show(Some(own)).ok()?;
    d.GetResult().and_then(|i| i.GetDisplayName(SIGDN_FILESYSPATH)).ok().map(|p| text(p).into())
}
/// Alege un folder, pornind din `at`.
pub fn folder(own: HWND, title: PCWSTR, at: Option<PathBuf>) -> Option<PathBuf> {
    unsafe {
        let _ = CoInitializeEx(None, COINIT_APARTMENTTHREADED);
        let d: IFileOpenDialog = CoCreateInstance(&FileOpenDialog, None, CLSCTX_ALL).ok()?;
        let _ = d.SetTitle(title);
        let _ = d.SetOptions(FOS_PICKFOLDERS | FOS_PATHMUSTEXIST | FOS_FORCEFILESYSTEM | FOS_NOCHANGEDIR);
        if let Some(p) = at { let p = sys::wide(&p.to_string_lossy()); if let Ok(i) = SHCreateItemFromParsingName::<_, _, IShellItem>(PCWSTR(p.as_ptr()), None) { let _ = d.SetFolder(&i); } }
        d.Show(Some(own)).ok()?;
        d.GetResult().and_then(|i| i.GetDisplayName(SIGDN_FILESYSPATH)).ok().map(|p| text(p).into())
    }
}
fn hang(p: &Path) -> Result<()> { let p = sys::wide(&p.to_string_lossy()); unsafe { desk()?.SetWallpaper(PCWSTR::null(), PCWSTR(p.as_ptr())) } }
/// Le spune tuturor ferestrelor ca s-au schimbat culorile; una blocata nu ne tine in loc.
fn tell() { unsafe { SendMessageTimeoutW(HWND_BROADCAST, WM_SETTINGCHANGE, WPARAM(0), LPARAM(w!("ImmersiveColorSet").0 as isize), SMTO_ABORTIFHUNG, 200, None); } }

/// Alege raspunsul `n`; la comutatoare, 1 inseamna pornit.
pub fn set(s: &Set, n: usize, own: HWND) -> Done {
    unsafe { let _ = CoInitializeEx(None, COINIT_APARTMENTTHREADED); }
    let v = match &s.how { How::List(l, _) => match l.get(n) { Some(o) => o.v, None => return Done::No }, _ => [n as i32, 0, 0, 0] };
    let ok = |b| if b { Done::Ok } else { Done::No };
    let flip = |k, on: bool| { lean::write(THEME, k, Some(on as u32)); tell(); Done::Ok };
    match s.what {
        K::Size | K::Rate | K::Turn => {
            let Some(was) = mode(&s.dev, ENUM_CURRENT_SETTINGS).map(|m| val(&m)) else { return Done::No };
            if was == v { return Done::Ok }
            if !show(&s.dev, v, CDS_TEST) { return Done::No }
            let b = Back { dev: s.dev, was, now: v };
            // lacatul sta inchis cat se schimba ecranul, ca inchiderea ferestrei sa vina ori inainte, ori dupa
            let mut o = OPEN.lock().unwrap();
            if SHUT.load(SeqCst) { return Done::No }
            *o = Some(b.clone());
            if show(&s.dev, v, CDS_TYPE(0)) { Done::Wait(b) } else { *o = None; Done::No }
        }
        K::Scale => {
            let Some(x) = screens().into_iter().find(|x| x.dev == s.dev) else { return Done::No };
            let q = DpiSet { h: DISPLAYCONFIG_DEVICE_INFO_HEADER { r#type: DISPLAYCONFIG_DEVICE_INFO_TYPE(-4), size: size_of::<DpiSet>() as u32, adapterId: x.at.0, id: x.at.1 }, to: v[0] };
            ok(unsafe { DisplayConfigSetDeviceInfo(&q as *const _ as _) } == 0)
        }
        K::Photo => match unsafe { choose(own) } { Some(p) => ok(hang(&p).inspect_err(|e| crate::log(&format!("fundal: {e}"))).is_ok()), None => Done::Ok },
        K::Fit => ok(desk().and_then(|d| unsafe { d.SetPosition(DESKTOP_WALLPAPER_POSITION(v[0])) }).is_ok()),
        K::Apps => flip("AppsUseLightTheme", n == 0),
        K::Bar => flip("SystemUsesLightTheme", n == 0),
        K::Clear => flip("EnableTransparency", n != 0),
        // astea se schimba pe loc, din fereastra
        K::Glow | K::Text(_) | K::Ram(_) => Done::No,
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    const ALL: [Val; 6] = [[1920, 1080, 60, 0], [1920, 1080, 144, 0], [3840, 2160, 30, 0], [3840, 2160, 60, 0], [1280, 720, 75, 0], [640, 480, 60, 0]];
    #[test] fn a_new_size_keeps_the_rate_it_can() {
        let v = sizes(&ALL, [1920, 1080, 144, 0]);
        assert_eq!(v, [[3840, 2160, 60, 0], [1920, 1080, 144, 0], [1280, 720, 75, 0]]);
        assert_eq!(sizes(&ALL, [1920, 1080, 60, 0])[2], [1280, 720, 75, 0]);
        // marimea de acum apare si cand Windows n-o are in lista
        assert!(sizes(&ALL, [1000, 700, 60, 0]).contains(&[1000, 700, 60, 0]));
    }
    #[test] fn rates_are_those_of_this_size() { assert_eq!(rates(&ALL, [1920, 1080, 60, 0]).iter().map(|v| v[2]).collect::<Vec<_>>(), [144, 60]) }
    #[test] fn turning_swaps_the_sides() {
        let v = turns([1920, 1080, 60, 0]);
        assert_eq!((v[1].v, v[1].text.as_str()), ([1080, 1920, 60, 1], "Portrait"));
        let v = turns([1080, 1920, 60, 1]);
        assert_eq!((v[0].v, v[1].text.as_str()), ([1920, 1080, 60, 0], "Portrait"));
        assert_eq!(turns([800, 1280, 60, 0])[0].text, "Portrait");
    }
    #[test] fn scales_count_from_the_recommended_one() {
        let (v, at) = scales(-1, 0, 2);
        assert_eq!((v.iter().map(|o| o.text.as_str()).collect::<Vec<_>>(), at, v[1].hint, v[3].v[0]), (vec!["100%", "125%", "150%", "175%"], 1, "Recommended", 2));
        assert_eq!(scales(0, 9, 1).1, 1);
    }
}
