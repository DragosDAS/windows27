//! Ce are in plus un laptop sau o tastatura cu mai multe limbi: bateria, luminozitatea ecranului si limba in care scrii.
//! Nimic nu ruleaza in fundal: totul se citeste cand e nevoie de el.
use crate::app::{post, Ui};
use std::sync::Mutex;
use windows::core::*;
use windows::Win32::Devices::Display::*;
use windows::Win32::Foundation::*;
use windows::Win32::Globalization::*;
use windows::Win32::Graphics::Gdi::*;
use windows::Win32::System::Com::*;
use windows::Win32::System::Power::{GetSystemPowerStatus, SYSTEM_POWER_STATUS};
use windows::Win32::System::Variant::VARIANT;
use windows::Win32::System::Wmi::*;
use windows::Win32::UI::Input::KeyboardAndMouse::{GetKeyboardLayout, GetKeyboardLayoutList, HKL};
use windows::Win32::UI::WindowsAndMessaging::*;

// ---------- bateria ----------
/// Cate procente mai are, daca e in priza si, cand Windows stie, cate minute mai tine.
#[derive(Clone, Copy, PartialEq, Debug)]
pub struct Batt { pub pct: u8, pub plug: bool, pub left: Option<u32> }
pub fn battery() -> Option<Batt> {
    #[cfg(feature = "probe")]
    if let Ok(s) = std::env::var("ABUR_BATERIE") { let v: Vec<u32> = s.split(',').filter_map(|n| n.parse().ok()).collect(); return Some(Batt { pct: *v.first()? as u8, plug: *v.get(1)? != 0, left: v.get(2).copied() }) }
    let mut s = SYSTEM_POWER_STATUS::default();
    unsafe { GetSystemPowerStatus(&mut s).ok()?; }
    sense(s.BatteryFlag, s.BatteryLifePercent, s.ACLineStatus, s.BatteryLifeTime)
}
fn sense(flag: u8, pct: u8, ac: u8, secs: u32) -> Option<Batt> {
    // 128 inseamna fara baterie, 255 ca nu se stie nimic
    if flag & 128 != 0 || pct > 100 { return None }
    Some(Batt { pct, plug: ac == 1, left: (ac != 1 && secs != u32::MAX && secs > 0).then_some(secs / 60) })
}
impl Batt {
    pub fn icon(&self) -> char {
        let n = (self.pct as u32 + 5) / 10;
        char::from_u32(match (self.plug, n) { (false, 10..) => 0xE83F, (false, n) => 0xE850 + n, (true, 10..) => 0xEA93, (true, 9) => 0xE83E, (true, n) => 0xE85A + n }).unwrap_or('\u{E83F}')
    }
    pub fn low(&self) -> bool { self.pct <= 20 && !self.plug }
    pub fn words(&self) -> String {
        let m = self.left.map(|m| if m >= 60 { format!(", {} h {} min left", m / 60, m % 60) } else { format!(", {m} min left") }).unwrap_or_default();
        format!("Battery {}%{}", self.pct, if self.plug { if self.pct >= 100 { ", full" } else { ", plugged in" }.into() } else { m })
    }
}

// ---------- limba tastaturii ----------
#[derive(Clone, PartialEq, Debug)]
pub struct Lang { pub id: isize, pub short: String, pub name: String }
pub fn langs() -> Vec<Lang> {
    #[cfg(feature = "probe")]
    if let Ok(s) = std::env::var("ABUR_TASTE") { return s.split(',').enumerate().filter_map(|(i, n)| named(i as isize + 1, &crate::sys::wide(n))).collect() }
    let mut v = [HKL::default(); 32];
    let n = unsafe { GetKeyboardLayoutList(Some(&mut v)) } as usize;
    v[..n.min(32)].iter().filter_map(|h| {
        let mut b = [0u16; 85];
        // jumatatea de jos e limba, cea de sus tastatura
        (unsafe { LCIDToLocaleName(h.0 as usize as u32 & 0xffff, Some(&mut b), 0) } > 0).then(|| named(h.0 as isize, &b))?
    }).collect()
}
fn named(id: isize, loc: &[u16]) -> Option<Lang> {
    let get = |t: u32| { let mut b = [0u16; 128]; let n = unsafe { GetLocaleInfoEx(PCWSTR(loc.as_ptr()), t, Some(&mut b)) }; (n > 1).then(|| String::from_utf16_lossy(&b[..n as usize - 1])) };
    Some(Lang { id, short: get(LOCALE_SISO639LANGNAME)?.to_uppercase(), name: get(LOCALE_SENGLISHDISPLAYNAME)? })
}
#[cfg(feature = "probe")]
static FAKE: std::sync::atomic::AtomicIsize = std::sync::atomic::AtomicIsize::new(1);
/// Limba in care scrie fereastra `h`; 0 cand nu se poate afla.
pub fn typing(h: HWND) -> isize {
    #[cfg(feature = "probe")]
    if std::env::var_os("ABUR_TASTE").is_some() { return FAKE.load(std::sync::atomic::Ordering::SeqCst) }
    unsafe { let t = GetWindowThreadProcessId(h, None); if t == 0 { 0 } else { GetKeyboardLayout(t).0 as isize } }
}
pub fn type_in(h: HWND, id: isize) {
    #[cfg(feature = "probe")]
    if std::env::var_os("ABUR_TASTE").is_some() { return FAKE.store(id, std::sync::atomic::Ordering::SeqCst) }
    unsafe { let _ = PostMessageW(Some(h), WM_INPUTLANGCHANGEREQUEST, WPARAM(0), LPARAM(id)); }
}

// ---------- luminozitatea ----------
/// Cat de luminos e monitorul, de la 0 la 1. Cele de birou raspund prin cablul lor, cel al laptopului prin Windows.
pub fn glow(m: isize) -> Option<f32> {
    #[cfg(feature = "probe")]
    if let Ok(s) = std::env::var("ABUR_LUMINA") { return s.parse().ok() }
    unsafe {
        let m = HMONITOR(m as _);
        if inside(m) { return panel(None).ok() }
        wire(m, |h| {
            let (mut lo, mut now, mut hi) = (0, 0, 0);
            (GetMonitorBrightness(h, &mut lo, &mut now, &mut hi) != 0 && hi > lo).then(|| (now.saturating_sub(lo)) as f32 / (hi - lo) as f32)
        })
    }
}
/// Ce mai e de trimis unui monitor; cat tragi de bara conteaza doar ultima valoare, ca raspunde greu.
static NEXT: Mutex<(bool, Option<(isize, f32)>)> = Mutex::new((false, None));
pub fn glow_set(m: isize, v: f32) {
    let mut n = NEXT.lock().unwrap();
    n.1 = Some((m, v.clamp(0., 1.)));
    if std::mem::replace(&mut n.0, true) { return }
    drop(n);
    let _ = std::thread::Builder::new().stack_size(256 << 10).spawn(|| loop {
        let (m, v) = { let mut n = NEXT.lock().unwrap(); match n.1.take() { Some(x) => x, None => { n.0 = false; return } } };
        #[cfg(feature = "probe")]
        if crate::demo() { crate::log(&format!("LUMINA {m:x} {v:.2}")); continue }
        unsafe {
            let m = HMONITOR(m as _);
            if inside(m) { let _ = panel(Some((v * 100.).round() as u8)); continue }
            wire(m, |h| {
                let (mut lo, mut now, mut hi) = (0, 0, 0);
                if GetMonitorBrightness(h, &mut lo, &mut now, &mut hi) == 0 { return None }
                let to = lo + (v * (hi - lo) as f32).round() as u32;
                if to != now { SetMonitorBrightness(h, to); }
                Some(())
            });
        }
    });
}
pub fn glow_ask(m: isize) { let _ = std::thread::Builder::new().stack_size(256 << 10).spawn(move || post(Ui::Glow(m, glow(m)))); }
unsafe fn wire<T>(m: HMONITOR, f: impl FnOnce(HANDLE) -> Option<T>) -> Option<T> {
    let mut n = 0;
    GetNumberOfPhysicalMonitorsFromHMONITOR(m, &mut n).ok()?;
    let mut v = vec![PHYSICAL_MONITOR::default(); n as usize];
    GetPhysicalMonitorsFromHMONITOR(m, &mut v).ok()?;
    let r = v.first().and_then(|p| { let h = p.hPhysicalMonitor; f(h) });
    let _ = DestroyPhysicalMonitors(&v);
    r
}
/// E ecranul laptopului?
unsafe fn inside(m: HMONITOR) -> bool {
    let mut i = MONITORINFOEXW::default();
    i.monitorInfo.cbSize = size_of::<MONITORINFOEXW>() as u32;
    GetMonitorInfoW(m, &mut i as *mut _ as _).as_bool() && crate::screen::built_in(&i.szDevice)
}
/// Ecranul laptopului, prin WMI: citeste, sau pune `to` la suta.
unsafe fn panel(to: Option<u8>) -> Result<f32> {
    let _ = CoInitializeEx(None, COINIT_MULTITHREADED);
    let no = BSTR::new();
    let l: IWbemLocator = CoCreateInstance(&WbemLocator, None, CLSCTX_INPROC_SERVER)?;
    let s = l.ConnectServer(&BSTR::from("ROOT\\WMI"), &no, &no, &no, 0, &no, None)?;
    // 10 si 0: parola Windows a contului, fara alte drepturi
    CoSetProxyBlanket(&s, 10, 0, None, RPC_C_AUTHN_LEVEL_CALL, RPC_C_IMP_LEVEL_IMPERSONATE, None, EOAC_NONE)?;
    let first = |q: &str| -> Result<IWbemClassObject> {
        let e = s.ExecQuery(&BSTR::from("WQL"), &BSTR::from(q), WBEM_FLAG_FORWARD_ONLY | WBEM_FLAG_RETURN_IMMEDIATELY, None)?;
        let (mut v, mut n) = ([None], 0);
        e.Next(4000, &mut v, &mut n).ok()?;
        v[0].take().ok_or_else(|| E_FAIL.into())
    };
    let get = |o: &IWbemClassObject, n: PCWSTR| -> Result<VARIANT> { let mut v = VARIANT::default(); o.Get(n, 0, &mut v, None, None)?; Ok(v) };
    let Some(to) = to else { return Ok(u32::try_from(&get(&first("SELECT CurrentBrightness FROM WmiMonitorBrightness WHERE Active=TRUE")?, w!("CurrentBrightness"))?)? as f32 / 100.) };
    let (name, how) = (BSTR::from("WmiMonitorBrightnessMethods"), BSTR::from("WmiSetBrightness"));
    let path = BSTR::from(get(&first("SELECT * FROM WmiMonitorBrightnessMethods WHERE Active=TRUE")?, w!("__PATH"))?.to_string());
    let (mut class, mut ask) = (None, None);
    s.GetObject(&name, WBEM_GENERIC_FLAG_TYPE(0), None, Some(&mut class), None)?;
    class.ok_or(Error::from(E_FAIL))?.GetMethod(PCWSTR(how.as_ptr()), 0, &mut ask, std::ptr::null_mut())?;
    let ask = ask.ok_or(Error::from(E_FAIL))?.SpawnInstance(0)?;
    ask.Put(w!("Timeout"), 0, &VARIANT::from(0i32), 0)?;
    ask.Put(w!("Brightness"), 0, &VARIANT::from(to), 0)?;
    s.ExecMethod(&path, &how, WBEM_GENERIC_FLAG_TYPE(0), None, &ask, None, None)?;
    Ok(to as f32 / 100.)
}

#[cfg(test)]
mod tests {
    use super::*;
    #[test] fn a_battery_reads_well() {
        assert_eq!(sense(128, 255, 1, u32::MAX), None);
        assert_eq!(sense(255, 255, 255, u32::MAX), None);
        let b = sense(1, 83, 0, 12_000).unwrap();
        assert_eq!((b.words(), b.icon(), b.low()), ("Battery 83%, 3 h 20 min left".into(), '\u{E858}', false));
        assert_eq!(sense(8, 40, 1, u32::MAX).unwrap().words(), "Battery 40%, plugged in");
        assert_eq!(sense(0, 100, 1, u32::MAX).unwrap().words(), "Battery 100%, full");
        let b = sense(2, 9, 0, 900).unwrap();
        assert_eq!((b.words(), b.icon(), b.low()), ("Battery 9%, 15 min left".into(), '\u{E851}', true));
        // toate cele unsprezece desene, in priza si fara
        for p in 0..=100 { for plug in [false, true] { let c = Batt { pct: p, plug, left: None }.icon() as u32; assert!((0xE850..=0xE862).contains(&c) || [0xE83E, 0xE83F, 0xEA93].contains(&c), "{p} {plug} {c:x}") } }
    }
    #[test] fn a_language_has_a_short_name() {
        let n = |s: &str| named(1, &crate::sys::wide(s)).map(|l| (l.short, l.name));
        assert_eq!(n("ro-RO"), Some(("RO".into(), "Romanian (Romania)".into())));
        assert_eq!(n("en-US"), Some(("EN".into(), "English (United States)".into())));
        // macar una are orice calculator
        // cu multe teste pornite deodata, Windows raspunde 0 in prima clipa a procesului
        let t = std::time::Instant::now();
        while langs().is_empty() && t.elapsed().as_secs() < 3 { std::thread::sleep(std::time::Duration::from_millis(20)) }
        assert!(!langs().is_empty());
        eprintln!("limbile dupa {:?}", t.elapsed());
    }
}
