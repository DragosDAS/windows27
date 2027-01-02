//! Luminile se sting cat nu esti la PC: cat merge protectorul de ecran, cat ecranele sunt stinse sau PC-ul doarme, iar
//! la mouse si dupa cateva minute in care n-a fost atins. Nu ramane nimic pornit pentru asta: aflam de la Windows, ne
//! uitam o data pe minut, iar cat esti plecat o data pe secunda daca te-ai intors.
use crate::opts::{self, S};
use crate::{hidpp, ram, sys};
use std::sync::{Condvar, Mutex};
use std::time::{Duration, Instant};
use windows::core::BOOL;
use windows::Win32::Foundation::*;
use windows::Win32::System::Power::*;
use windows::Win32::System::SystemServices::GUID_CONSOLE_DISPLAY_STATE;
use windows::Win32::UI::Input::KeyboardAndMouse::*;
use windows::Win32::UI::Input::*;
use windows::Win32::UI::WindowsAndMessaging::*;

struct Rest {
    h: isize, timer: usize, /** ecranele sunt stinse */ dark: bool, /** ora la care a adormit PC-ul */ slept: Option<u32>, gone: bool,
    /** mouse-ul: unde era, cand l-am vazut ultima oara folosit, daca s-a miscat de la ultima privire */ at: POINT, used: u64, moved: bool, hears: bool,
    /** ce am stins noi */ ram: bool, mouse: bool,
}
static R: Mutex<Rest> = Mutex::new(Rest { h: 0, timer: 0, dark: false, slept: None, gone: false, at: POINT { x: 0, y: 0 }, used: 0, moved: false, hears: false, ram: false, mouse: false });

/// Cat tine un minut; probele il pot face mai scurt.
fn minute_ms() -> u64 {
    #[cfg(feature = "probe")]
    if let Some(v) = std::env::var("ABUR_MINUT").ok().and_then(|v| v.parse().ok()) { return v }
    60_000
}
fn saver() -> bool {
    #[cfg(feature = "probe")]
    if let Ok(p) = std::env::var("ABUR_PLECAT") { return std::path::Path::new(&p).exists() }
    let mut v = BOOL(0);
    unsafe { let _ = SystemParametersInfoW(SPI_GETSCREENSAVERRUNNING, 0, Some(&mut v as *mut _ as _), Default::default()); }
    v.as_bool()
}
fn input() -> u32 { let mut l = LASTINPUTINFO { cbSize: size_of::<LASTINPUTINFO>() as u32, dwTime: 0 }; unsafe { let _ = GetLastInputInfo(&mut l); } l.dwTime }
/// Cere Windows sa ne spuna la prima miscare, oriunde ar fi mouse-ul, sau ii spune ca am aflat.
fn hear(r: &mut Rest, on: bool) {
    if r.hears == on { return }
    let d = RAWINPUTDEVICE { usUsagePage: 1, usUsage: 2, dwFlags: if on { RIDEV_INPUTSINK } else { RIDEV_REMOVE }, hwndTarget: if on { HWND(r.h as _) } else { HWND::default() } };
    r.hears = on && unsafe { RegisterRawInputDevices(&[d], size_of::<RAWINPUTDEVICE>() as u32) }.is_ok();
    if !on { unsafe { let _ = RegisterRawInputDevices(&[d], size_of::<RAWINPUTDEVICE>() as u32); } }
}
impl Rest {
    fn apply(&mut self) {
        let still = crate::app::tick() - self.used >= opts::n(S::MouseWait) as u64 * minute_ms();
        let (ram, mouse) = (self.gone && opts::on(S::RamBoot) && opts::on(S::RamRest), opts::on(S::MouseRest) && (self.gone || still));
        ask((ram != self.ram).then_some(!ram), (mouse != self.mouse).then_some(!mouse));
        (self.ram, self.mouse) = (ram, mouse);
    }
    fn look(&mut self) {
        // trezit de un ceas al Windows-ului, nu de tine: luminile raman stinse pana apesi ceva
        if self.slept.is_some_and(|t| input().wrapping_sub(t) as i32 > 0) { self.slept = None }
        let gone = self.slept.is_some() || self.dark || saver();
        if self.gone && !gone { self.used = crate::app::tick() }
        self.gone = gone;
        self.apply();
        if gone { unsafe { SetTimer(Some(HWND(self.h as _)), self.timer, 1000, None); } }
    }
}

/// `h` si `timer`: fereastra dockului si ceasul cu care se cheama singur inapoi.
pub fn start(h: HWND, timer: usize) {
    { let mut r = R.lock().unwrap(); (r.h, r.timer, r.used, r.at) = (h.0 as isize, timer, crate::app::tick(), sys::cursor()); }
    unsafe {
        let _ = RegisterSuspendResumeNotification(HANDLE(h.0), DEVICE_NOTIFY_WINDOW_HANDLE);
        let _ = RegisterPowerSettingNotification(HANDLE(h.0), &GUID_CONSOLE_DISPLAY_STATE, DEVICE_NOTIFY_WINDOW_HANDLE);
    }
    // dupa o repornire luminile revin: memoria prin Abur, mouse-ul daca a ramas stins de data trecuta
    ask((opts::on(S::RamBoot) && !ram::alive()).then_some(true), hidpp::owed().then_some(true));
}
/// Din minut in minut: s-a mai miscat mouse-ul?
pub fn minute() {
    let mut r = R.lock().unwrap();
    if r.h == 0 { return }
    let p = sys::cursor();
    if std::mem::take(&mut r.moved) || (p.x, p.y) != (r.at.x, r.at.y) { (r.at, r.used) = (p, crate::app::tick()) }
    hear(&mut r, opts::on(S::MouseRest));
    r.look();
}
/// S-a schimbat ceva: alta fereastra in fata, alte setari, sau a trecut secunda.
pub fn look() { let mut r = R.lock().unwrap(); if r.h != 0 { if !opts::on(S::MouseRest) { hear(&mut r, false) } r.look() } }
/// Mouse-ul s-a miscat. Nu mai ascultam pana la minutul urmator: altfel ne-ar trezi la fiecare pixel.
pub fn stirred() {
    let mut r = R.lock().unwrap();
    hear(&mut r, false);
    (r.moved, r.used) = (true, crate::app::tick());
    r.apply();
    // abia acum se inchide protectorul
    if r.gone { unsafe { SetTimer(Some(HWND(r.h as _)), r.timer, 120, None); } }
}
/// Vestile despre curent. Intoarce daca a fost doar despre ecrane.
pub unsafe fn power(w: u32, l: isize) -> bool {
    match w {
        PBT_POWERSETTINGCHANGE if l != 0 => {
            let p = &*(l as *const POWERBROADCAST_SETTING);
            // proba isi spune singura cand pleaca omul
            if cfg!(feature = "probe") && std::env::var_os("ABUR_PLECAT").is_some() { return true }
            if p.PowerSetting == GUID_CONSOLE_DISPLAY_STATE { let mut r = R.lock().unwrap(); r.dark = p.Data[0] == 0; r.look() }
            return true;
        }
        PBT_APMSUSPEND => {
            { let mut r = R.lock().unwrap(); r.slept = Some(input()); r.look() }
            // Windows ne lasa doua secunde inainte sa adoarma
            settle(1700);
        }
        PBT_APMRESUMESUSPEND => { let mut r = R.lock().unwrap(); r.slept = None; r.look() }
        PBT_APMRESUMEAUTOMATIC => look(),
        _ => {}
    }
    false
}
/// Abur se inchide: ce am stins se aprinde la loc.
pub fn end() {
    { let mut r = R.lock().unwrap(); if !r.ram && !r.mouse { return } ask(r.ram.then_some(true), r.mouse.then_some(true)); (r.ram, r.mouse, r.h) = (false, false, 0) }
    settle(1500);
}

// ---------- cine le stinge ----------
/// Ce trebuie facut, pe alt fir si pe rand: conteaza doar ultima cerere.
struct Job { ram: Option<bool>, mouse: Option<bool>, busy: bool }
static JOB: (Mutex<Job>, Condvar) = (Mutex::new(Job { ram: None, mouse: None, busy: false }), Condvar::new());
fn ask(ram: Option<bool>, mouse: Option<bool>) {
    if ram.or(mouse).is_none() { return }
    let mut j = JOB.0.lock().unwrap();
    (j.ram, j.mouse) = (ram.or(j.ram), mouse.or(j.mouse));
    if !std::mem::replace(&mut j.busy, true) { std::thread::spawn(work); }
}
fn work() {
    loop {
        let (ram, mouse) = { let mut j = JOB.0.lock().unwrap(); let v = (j.ram.take(), j.mouse.take()); if v == (None, None) { j.busy = false; JOB.1.notify_all(); return } v };
        if let Some(on) = mouse { again(on, |on| if on { hidpp::light() } else { hidpp::dim() }) }
        if let Some(on) = ram { again(on, ram::play) }
    }
}
/// Imediat dupa pornire sau dupa somn s-ar putea sa nu raspunda inca; renuntam daca intre timp s-a cerut altceva.
fn again(on: bool, f: fn(bool) -> bool) {
    for n in 0..if on { 6 } else { 2 } {
        if n > 0 { std::thread::sleep(Duration::from_millis(700)) }
        if f(on) { return }
        let j = JOB.0.lock().unwrap();
        if j.ram.or(j.mouse).is_some() { return }
    }
}
fn settle(ms: u64) {
    let end = Instant::now() + Duration::from_millis(ms);
    let mut j = JOB.0.lock().unwrap();
    while j.busy { let left = end.saturating_duration_since(Instant::now()); if left.is_zero() { return } j = JOB.1.wait_timeout(j, left).unwrap().0 }
}
