//! Toate setarile, intr-un singur loc. Fiecare e un numar cu valoarea ei obisnuita si cu limitele ei; fisierul
//! `setari.json` le tine doar pe cele schimbate. Orice proces al nostru le poate citi fara sa astepte si le poate
//! schimba; celelalte afla printr-un mesaj si le citesc din nou.
use crate::sys;
use serde_json::{Map, Value};
use std::path::PathBuf;
use std::sync::atomic::{AtomicI32, AtomicU32, Ordering::*};
use windows::core::*;
use windows::Win32::Foundation::*;
use windows::Win32::UI::WindowsAndMessaging::*;

macro_rules! sets {
    ($($id:ident = $def:literal, $lo:literal, $hi:literal;)*) => {
        #[derive(Clone, Copy, PartialEq, Eq, Debug)]
        #[repr(usize)]
        pub enum S { $($id),* }
        const ALL: &[(S, &str, i32, i32, i32)] = &[$((S::$id, stringify!($id), $def, $lo, $hi)),*];
        static NOW: [AtomicI32; ALL.len()] = [$(AtomicI32::new($def)),*];
    };
}
// numele, valoarea obisnuita, cea mai mica, cea mai mare
sets! {
    // dock: marimea in procente, latura (jos, sus, stanga, dreapta), locul pe latura, distante in puncte
    Size = 100, 70, 160; Side = 0, 0, 3; Align = 1, 0, 2; Gap = 6, 0, 40; Space = 12, 4, 32; Round = 17, 0, 26;
    // dock cat toata latura, ca bara Windows; `Tuck`: cel intreg se ascunde pana il chemi
    Full = 0, 0, 1; Tuck = 0, 0, 1;
    // 0 se ascunde sub ferestre, 1 e mereu la vedere, 2 e mereu ascuns; asteptarile sunt in milisecunde
    Hide = 0, 0, 2; Wait = 90, 0, 1000; Over = 1, 0, 1; Mons = 0, 0, 1;
    BStart = 1, 0, 1; BFind = 1, 0, 1; BTray = 1, 0, 1; BSound = 1, 0, 1; BClock = 1, 0, 1;
    // desktopurile virtuale, limba tastaturii, bateria (cu procente, fara ele, deloc), pictogramele trase langa ceas
    BDesk = 0, 0, 1; BLang = 1, 0, 1; BBatt = 0, 0, 2; Near = 1, 0, 1; Run = 1, 0, 1; Glow = 1, 0, 1;
    Mark = 0, 0, 2; Running = 1, 0, 1; Again = 1, 0, 1; Middle = 0, 0, 2; Bounce = 1, 0, 1; Call = 1, 0, 1; Badge = 0, 0, 2; Wheel = 1, 0, 1; Drop = 1, 0, 1;
    // ferestrele de deasupra iconitei
    Hover = 1, 0, 1; HoverWait = 320, 0, 1500; HoverSize = 1, 0, 2; HoverPlay = 1, 0, 1; Names = 1, 0, 1;
    // ceas si vreme
    // `CalBtn`: butoanele de sub calendar
    CalBtn = 1, 0, 1;
    H12 = 0, 0, 1; Date = 0, 0, 4; Week = 0, 0, 1; Fahr = 0, 0, 1; Sky = 1, 0, 1;
    // desktop
    // `See`: ce arata widgetul cu cifre, cate un bit: procesorul, placa video, memoria, apoi discurile de la A la Z
    // `..At`: partea ecranului pe care sta fiecare, stanga sau dreapta
    ClockAt = 1, 0, 1; StatsAt = 1, 0, 1; MusicAt = 1, 0, 1;
    Clock = 1, 0, 1; Stats = 1, 0, 1; See = 39, 1, 0x1fffffff; Music = 1, 0, 1; WSize = 100, 70, 160; Lock = 0, 0, 1; Desk = 1, 0, 1; Every = 2, 1, 10; Rest = 10, 0, 60; Lyrics = 1, 0, 1;
    // Start si cautare
    // `Menu`: toate aplicatiile si cele fixate, doar cele fixate, doar toate; `Face`: doar initiala, poza, fara cont deloc
    Win = 1, 0, 1; Menu = 0, 0, 2; Dirs = 1, 0, 1; Face = 1, 0, 2; Gear = 1, 0, 1; Hot = 0, 0, 3; InFiles = 1, 0, 1; InDrives = 1, 0, 1; InCmds = 1, 0, 1; InPages = 0, 0, 2; Scrub = 1, 0, 1; InWeb = 1, 0, 1; InCalc = 1, 0, 1; Calc = 1, 0, 1; CalcLog = 1, 0, 1; Rates = 1, 0, 1; Engine = 0, 0, 2;
    // `InPages`: paginile din browser, cu istoric cu tot, doar cele salvate sau deloc
    // panoul ascuns
    Panel = 1, 0, 1; PanelWait = 160, 0, 1000; PanelEdge = 0, 0, 1; PanelTab = 0, 0, 3;
    // salvat video: cum (cel mai bun, 1080p, doar sunetul, coperta), pentru Premiere, unde, linkul luat singur, vestea la sfarsit
    Vid = 0, 0, 3; VidPrem = 0, 0, 1; VidTo = 0, 0, 2; VidClip = 1, 0, 1; VidSay = 1, 0, 1;
    // taste si sunet
    AltTab = 1, 0, 1; TabSize = 1, 0, 2; TabMin = 1, 0, 1; WinE = 1, 0, 1; WinNum = 1, 0, 1; WinV = 1, 0, 1; Links = 0, 0, 1; Snip = 1, 0, 1; PrtSc = 1, 0, 1; Ocr = 1, 0, 1; TaskKey = 1, 0, 1; VolKeys = 1, 0, 1; VolStep = 2, 1, 10;
    // fisiere
    // `Beam`: trimis si primit cu aparatele din casa; intreaba inainte; unde le pune
    Beam = 0, 0, 1; BeamAsk = 1, 0, 1; BeamTo = 0, 0, 3;
    Folders = 1, 0, 1; Picker = 1, 0, 1; Bin = 1, 0, 1; Tabs = 1, 0, 1;
    // aspect: cat de inchisa e sticla, in procente din cea obisnuita
    Dark = 100, 30, 180; Blur = 1, 0, 1; Accent = 0, 0, 9; Pace = 0, 0, 2;
    Check = 1, 0, 1;
    // programele instalate: dupa nume, marime sau data
    AppsBy = 0, 0, 2;
    // luminile de pe memorie: jocul, culorile, la intamplare, directia, viteza, luminozitatea
    Ram = 4, 0, 11; RamA = 0x00a2ff, 0, 0xffffff; RamB = 0xff2bd6, 0, 0xffffff; RamRandom = 0, 0, 1; RamWay = 1, 0, 3; RamSpeed = 1, 0, 2; RamLevel = 100, 10, 100;
    // vin singure cu Windows; stinse cat esti plecat
    RamBoot = 0, 0, 1; RamRest = 1, 0, 1;
    // lumina mouse-ului: stinsa cat esti plecat si dupa atatea minute in care sta pe loc
    MouseRest = 0, 0, 1; MouseWait = 5, 1, 30;
}

pub const COUNT: usize = ALL.len();
pub fn at(i: usize) -> S { ALL[i].0 }
pub fn n(s: S) -> i32 { NOW[s as usize].load(Relaxed) }
pub fn on(s: S) -> bool { n(s) != 0 }
pub fn def(s: S) -> i32 { ALL[s as usize].2 }
pub fn range(s: S) -> (i32, i32) { let a = &ALL[s as usize]; (a.3, a.4) }

fn file() -> PathBuf {
    // probele nu umbla la setarile omului
    #[cfg(feature = "probe")]
    if let Some(p) = std::env::var_os("ABUR_OPTIUNI") { return p.into() }
    sys::here().join("setari.json")
}
fn read() -> Option<Map<String, Value>> { serde_json::from_slice(&std::fs::read(file()).ok()?).ok() }
/// Intreg sau deloc: cine citeste intre timp vede fisierul vechi.
fn write(m: &Map<String, Value>) {
    let (Ok(b), to) = (serde_json::to_vec_pretty(m), file()) else { return };
    let new = to.with_extension("nou");
    if std::fs::write(&new, &b).is_err() || std::fs::rename(&new, &to).is_err() { let _ = std::fs::write(&to, &b); let _ = std::fs::remove_file(&new); }
}
pub fn exists() -> bool { file().exists() }
/// Citeste fisierul si spune ce s-a schimbat fata de ce stiam.
pub fn load() -> Vec<S> {
    // lipsa inseamna ca totul e ca la inceput; un fisier stricat nu schimba nimic
    let m = match read() { Some(m) => m, None if exists() => return vec![], None => Map::new() };
    ALL.iter().filter(|a| {
        let v = m.get(a.1).and_then(|v| v.as_i64()).map_or(a.2, |v| v.clamp(a.3 as i64, a.4 as i64) as i32);
        NOW[a.0 as usize].swap(v, Relaxed) != v
    }).map(|a| a.0).collect()
}
/// Le scrie pe toate odata. `quiet`: nu le mai spunem celorlalte ferestre.
pub fn put(v: &[(S, i32)], quiet: bool) {
    let mut m = read().unwrap_or_default();
    for &(s, v) in v {
        let (_, name, def, lo, hi) = ALL[s as usize];
        let v = v.clamp(lo, hi);
        NOW[s as usize].store(v, Relaxed);
        if v == def { m.remove(name); } else { m.insert(name.into(), v.into()); }
    }
    write(&m);
    if !quiet { tell(0, 0) }
}
pub fn set(s: S, v: i32) { put(&[(s, v)], false) }
/// Folderul ales pentru ce vine de pe alte aparate; singurul raspuns care nu e un numar.
pub fn beam_dir() -> Option<PathBuf> { read()?.get("BeamDir")?.as_str().map(PathBuf::from).filter(|p| p.is_absolute()) }
pub fn beam_dir_set(p: &std::path::Path) {
    let mut m = read().unwrap_or_default();
    m.insert("BeamDir".into(), p.to_string_lossy().into_owned().into());
    write(&m);
    set(S::BeamTo, 3);
}

// ---------- vestea ----------
/// Ce cerem dockului, pe langa 0 = „s-au schimbat setarile”.
pub const UPDATE: usize = 1;
pub const PLACES: usize = 2;
pub const QUIT: usize = 3;
pub const CITY: usize = 4;
/// de aici in sus: o valoare de care inca tragi, pentru setarea cu numarul care urmeaza
pub const LIVE: usize = 100;
pub fn msg() -> u32 {
    static M: AtomicU32 = AtomicU32::new(0);
    let m = M.load(Relaxed);
    if m != 0 { return m }
    let m = unsafe { RegisterWindowMessageW(w!("Abur.setari")) };
    M.store(m, Relaxed);
    m
}
/// Fereastra care tine dockul; celelalte cu acelasi nume sunt sticlele lui.
pub fn dock() -> Option<HWND> {
    let mut h = None;
    loop {
        h = unsafe { FindWindowExW(None, h, w!("Abur"), None) }.ok();
        if unsafe { GetWindowLongPtrW(h?, GWLP_USERDATA) } == 1 { return h }
    }
}
/// O valoare venita prin mesaj; intoarce setarea, daca s-a schimbat ceva.
pub fn live(i: usize, v: i32) -> Option<S> {
    let a = ALL.get(i)?;
    let v = v.clamp(a.3, a.4);
    (NOW[i].swap(v, Relaxed) != v).then_some(a.0)
}
/// Arata dockului o valoare fara sa o scrie.
pub fn show(s: S, v: i32) { if live(s as usize, v).is_some() { if let Some(h) = dock() { unsafe { let _ = PostMessageW(Some(h), msg(), WPARAM(LIVE + s as usize), LPARAM(v as isize)); } } } }
pub fn tell(what: usize, l: isize) {
    unsafe {
        let post = |h: HWND| { let _ = PostMessageW(Some(h), msg(), WPARAM(what), LPARAM(l)); };
        if let Some(h) = dock() { let _ = AllowSetForegroundWindow(ASFW_ANY); post(h) }
        if what != 0 { return }
        for c in [w!("AburFisiere"), w!("AburSarcini"), w!("AburSetari"), w!("AburCalculator")] {
            let mut h = None;
            while let Ok(x) = FindWindowExW(None, h, c, None) { post(x); h = Some(x) }
        }
    }
}

// ---------- ce folosesc toate ferestrele ----------
/// Cat de repede se misca totul: 1 e obisnuit, 0 inseamna pe loc.
pub fn pace() -> f32 { [1., 0.55, 0.][n(S::Pace) as usize] }
pub fn ms(v: i64) -> i64 { ((v as f32 * pace()) as i64).max(1) }
pub fn hue() -> u32 {
    let i = n(S::Accent) as usize;
    if i < HUES.len() { HUES[i].1 } else { sys::accent() }
}
pub const HUES: [(&str, u32); 9] = [("Sky", 0x8fc7ff), ("Violet", 0xbdb0ff), ("Pink", 0xffa9d6), ("Coral", 0xffa196), ("Amber", 0xffc07a), ("Lemon", 0xf6e27f), ("Mint", 0x95e3ac), ("Aqua", 0x84e0dc), ("Silver", 0xdfe4ee)];
/// Ora pentru ochi: 24 de ore, sau cu AM si PM alaturi.
pub fn clock(h: u16, m: u16) -> (String, &'static str) {
    if on(S::H12) { (format!("{}:{m:02}", (h + 11) % 12 + 1), if h < 12 { "AM" } else { "PM" }) } else { (format!("{h:02}:{m:02}"), "") }
}
pub fn deg(c: f32) -> f32 { if on(S::Fahr) { c * 1.8 + 32. } else { c } }
pub fn engine() -> (&'static str, &'static str) { [("Google", "https://www.google.com/search?q="), ("Bing", "https://www.bing.com/search?q="), ("DuckDuckGo", "https://duckduckgo.com/?q=")][n(S::Engine) as usize] }
pub fn look_up(q: &str) { sys::open(&format!("{}{}", engine().1, crate::net::enc(q))) }

#[cfg(test)]
mod tests {
    use super::*;
    #[test] fn every_default_is_allowed() { for (i, a) in ALL.iter().enumerate() { assert_eq!(a.0 as usize, i); assert!(a.3 <= a.2 && a.2 <= a.4, "{}", a.1); } }
    #[test] fn hours_read_well() {
        NOW[S::H12 as usize].store(1, Relaxed);
        let v = [(0, 5), (9, 30), (12, 0), (23, 59)].map(|t| { let (a, b) = clock(t.0, t.1); format!("{a} {b}") });
        NOW[S::H12 as usize].store(0, Relaxed);
        assert_eq!(v, ["12:05 AM", "9:30 AM", "12:00 PM", "11:59 PM"]);
        assert_eq!(clock(7, 4), ("07:04".into(), ""));
    }
}
