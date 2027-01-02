//! Ce are in plus un laptop sau o tastatura cu mai multe limbi: bateria, luminozitatea ecranului si limba in care scrii.
//! Nimic nu ruleaza in fundal: totul se citeste cand e nevoie de el.
use crate::app::{post, Ui};
use std::sync::Mutex;
use std::time::{Duration, Instant};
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
/// Ce stim despre un monitor: pana la cat numara el, ce i-ai cerut ultima oara si daca mai e de trimis.
struct Lamp { m: isize, top: u32, want: f32, at: Option<Instant>, todo: bool, /** ultimul raspuns bun */ last: Option<f32>, /** cati asteapta acum un raspuns */ asks: u32 }
static LAMPS: Mutex<(bool, Vec<Lamp>)> = Mutex::new((false, vec![]));
fn lamp<T>(m: isize, f: impl FnOnce(&mut Lamp) -> T) -> T {
    let l = &mut LAMPS.lock().unwrap().1;
    let i = l.iter().position(|x| x.m == m).unwrap_or(l.len());
    if i == l.len() { l.push(Lamp { m, top: 0, want: 0., at: None, todo: false, last: None, asks: 0 }) }
    f(&mut l[i])
}
/// Cat de luminos e monitorul, de la 0 la 1. Cele de birou raspund prin cablul lor, cel al laptopului prin Windows.
pub fn glow(m: isize) -> Option<f32> {
    lamp(m, |l| l.asks += 1);
    let now = look(m);
    lamp(m, |l| { l.asks -= 1; if now.is_some() { l.last = now } l.now() })
}
/// Ce stim acum, fara sa intrebam. None: inca asteptam raspunsul; Some(None): monitorul tace.
pub fn heard(m: isize) -> Option<Option<f32>> { lamp(m, |l| { let v = l.now(); (v.is_some() || l.asks == 0).then_some(v) }) }
impl Lamp {
    /// Cat abia i-am cerut altceva, monitorul poate raspunde inca cu ce era; iar daca acum tace, ramane ce stiam.
    fn now(&self) -> Option<f32> { self.at.filter(|t| t.elapsed() < Duration::from_secs(3)).map(|_| self.want).or(self.last) }
}
fn look(m: isize) -> Option<f32> {
    #[cfg(feature = "probe")]
    if let Ok(s) = std::env::var("ABUR_LUMINA") {
        // cate una de monitor; „-” nu raspunde, „0.3@900” raspunde dupa 900 ms
        let i = crate::sys::monitors().iter().position(|x| x.id.0 as isize == m).unwrap_or(0);
        let (v, ms) = s.split(',').nth(i).or(s.split(',').last()).map(|v| v.split_once('@').unwrap_or((v, "0")))?;
        std::thread::sleep(Duration::from_millis(ms.parse().unwrap_or(0)));
        return v.parse().ok()
    }
    unsafe {
        let h = HMONITOR(m as _);
        if inside(h) { return panel(None).ok() }
        let (now, top) = wire(h, |h| level(h))?;
        lamp(m, |l| l.top = top);
        Some((now as f32 / top as f32).min(1.))
    }
}
/// Numarul luminozitatii in limba monitoarelor, DDC/CI.
const LIGHT: u8 = 0x10;
/// Cat e acum si pana la cat merge. Unele tac cate o secunda intreaga, din cand in cand, oricum le-ai intreba.
unsafe fn level(h: HANDLE) -> Option<(u32, u32)> {
    let till = Instant::now() + Duration::from_millis(2200);
    loop {
        match once(h) { Ok(v) => return Some(v), Err(no) => if no || Instant::now() > till { return None } }
        std::thread::sleep(Duration::from_millis(30))
    }
}
/// O singura intrebare. Err(true): nu are rost sa mai incercam, n-are fir pentru asa ceva sau n-are luminozitate.
unsafe fn once(h: HANDLE) -> std::result::Result<(u32, u32), bool> {
    let (mut now, mut top) = (0, 0);
    if GetVCPFeatureAndVCPFeatureReply(h, LIGHT, None, &mut now, Some(&mut top)) == 0 { return Err(matches!(GetLastError().0, 0xC0262580 | 0xC0262581 | 0xC0262584)) }
    if top > 0 { Ok((now, top)) } else { Err(true) }
}
/// Cat tragi de bara conteaza doar ultima valoare, ca monitorul raspunde greu.
pub fn glow_set(m: isize, v: f32) {
    lamp(m, |l| (l.want, l.at, l.todo) = (v.clamp(0., 1.), Some(Instant::now()), true));
    if std::mem::replace(&mut LAMPS.lock().unwrap().0, true) { return }
    let _ = std::thread::Builder::new().stack_size(256 << 10).spawn(|| loop {
        let (m, v, mut top) = {
            let mut l = LAMPS.lock().unwrap();
            match l.1.iter_mut().find(|x| x.todo) { Some(x) => { x.todo = false; (x.m, x.want, x.top) } None => { l.0 = false; return } }
        };
        #[cfg(feature = "probe")]
        if crate::demo() || std::env::var_os("ABUR_LUMINA").is_some() { crate::log(&format!("LUMINA {m:x} {v:.2}")); continue }
        unsafe {
            let h = HMONITOR(m as _);
            if inside(h) { let _ = panel(Some((v * 100.).round() as u8)); continue }
            wire(h, |h| {
                if top == 0 { top = level(h)?.1 }
                let (till, mut off) = (Instant::now() + Duration::from_millis(2500), 0);
                while off < 3 && Instant::now() < till {
                    let to = (v * top as f32).round() as u32;
                    SetVCPFeature(h, LIGHT, to);
                    // comanda se poate pierde pe drum: cand nu mai vine alta, ne uitam daca a ajuns
                    if lamp(m, |l| l.todo) { break }
                    match once(h) { Ok(x) if x == (to, top) => break, Ok(x) => { top = x.1; off += 1 } Err(true) => break, Err(_) => std::thread::sleep(Duration::from_millis(30)) }
                }
                lamp(m, |l| { l.top = top; l.last = Some(v) });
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
