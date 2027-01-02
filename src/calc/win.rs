//! Fereastra calculatorului: obisnuit, stiintific, programator, conversii si date. E un proces separat, deci inchisa
//! nu costa nimic; deschisa si lasata in pace nu face nimic pana n-o atingi.
use super::days::{self, Day};
use super::num::{Bad, Dec, ONE};
use super::pad::{self, dress, Pad, Past, K, V};
use super::units::{self, Unit, KINDS};
use super::{bits, power, show};
use crate::app::Act;
use crate::edit::{Field, To};
use crate::gfx::*;
use crate::{menu, opts, opts::S, sys};
use std::cell::RefCell;
use std::path::PathBuf;
use std::sync::atomic::{AtomicIsize, Ordering::SeqCst};
use std::time::Instant;
use windows::core::*;
use windows::Win32::Foundation::*;
use windows::Win32::Graphics::Dwm::*;
use windows::Win32::Graphics::Gdi::*;
use windows::Win32::System::Com::*;
use windows::Win32::System::LibraryLoader::GetModuleHandleW;
use windows::Win32::System::SystemInformation::GetLocalTime;
use windows::Win32::UI::Controls::WM_MOUSELEAVE;
use windows::Win32::UI::HiDpi::*;
use windows::Win32::UI::Input::KeyboardAndMouse::*;
use windows::Win32::UI::Shell::*;
use windows::Win32::UI::WindowsAndMessaging::*;

#[derive(Clone, Copy, PartialEq, Debug)]
pub enum A {
    Mode(u8), Key(u8), Mem(u8), Min, Max, Close, Pin, /** istoricul, un rand din el, sters, golit */ Log, Past(u16), Drop(u16), Wipe, Roll,
    /** ce scrii, si rezultatul */ Line, Out, Base(u8), Bit(u8),
    /** felul unitatii, unitatile, cardul in care scrii, rand din lista, cauta din nou cursul */ Kind, Unit(u8), Side(u8), Row(u16), Shut, Again,
    /** date: felul, data aleasa, o zi, luna vecina, azi, cat adaugi */ Tab(u8), Day(u8), Cell(u8), Month(i8), Today, Step(u8, i8), By(u8),
}
#[derive(Clone, Copy, PartialEq)]
enum C { K(K), Second, Deg, Word, Swap }
/// Ce scrie pe tasta, ce face, ce devine cu „2nd”, cat de lata e si cum arata (0 cifra, 1 functie, 2 semn, 3 egal).
struct Key { t: &'static str, k: C, two: Option<(&'static str, K)>, w: u8, tone: u8 }
const fn n(t: &'static str, c: char) -> Key { Key { t, k: C::K(K::Num(c)), two: None, w: 1, tone: 0 } }
const fn o(t: &'static str, k: K) -> Key { Key { t, k: C::K(k), two: None, w: 1, tone: 2 } }
const fn f(t: &'static str, k: K) -> Key { Key { t, k: C::K(k), two: None, w: 1, tone: 1 } }
const fn t(t1: &'static str, k: K, t2: &'static str, k2: K) -> Key { Key { t: t1, k: C::K(k), two: Some((t2, k2)), w: 1, tone: 1 } }
const fn x(t: &'static str, k: C) -> Key { Key { t, k, two: None, w: 1, tone: 1 } }
const BACK: &str = "\u{E94F}";
const ADD: Key = o("+", K::Bin("+"));
const SUB: Key = o("−", K::Bin("−"));
const MUL: Key = o("×", K::Bin("×"));
const DIV: Key = o("÷", K::Bin("÷"));
const AC: Key = f("AC", K::Clear);
const DEL: Key = f(BACK, K::Back);
const SIGN: Key = Key { tone: 0, ..f("±", K::Sign) };
const EQ: Key = Key { tone: 3, ..o("=", K::Eq) };
const EQ2: Key = Key { w: 2, ..EQ };
const PLAIN: &[Key] = &[
    f("(", K::Open), f(")", K::Shut), f("x²", K::Post("²")), f("√x", K::Pre("√(")), AC, DEL, f("%", K::Post("%")), DIV, n("7", '7'), n("8", '8'), n("9", '9'), MUL, n("4", '4'), n("5", '5'), n("6", '6'), SUB, n("1", '1'), n("2", '2'), n("3", '3'), ADD, SIGN, n("0", '0'), n(".", '.'), EQ,
];
const SCI: &[Key] = &[
    x("2nd", C::Second), x("Deg", C::Deg), f("EXP", K::Bin("E")), AC, DEL,
    t("sin", K::Pre("sin("), "sin⁻¹", K::Pre("sin⁻¹(")), t("cos", K::Pre("cos("), "cos⁻¹", K::Pre("cos⁻¹(")), t("tan", K::Pre("tan("), "tan⁻¹", K::Pre("tan⁻¹(")), f("π", K::Con("π")), f("e", K::Con("e")),
    t("x²", K::Post("²"), "sinh", K::Pre("sinh(")), t("x³", K::Post("³"), "cosh", K::Pre("cosh(")), t("xʸ", K::Bin("^"), "tanh", K::Pre("tanh(")), t("10ˣ", K::Pre("10^("), "2ˣ", K::Pre("2^(")), f("eˣ", K::Pre("e^(")),
    t("√x", K::Pre("√("), "⌊x⌋", K::Pre("floor(")), t("∛x", K::Pre("∛("), "⌈x⌉", K::Pre("ceil(")), f("ʸ√x", K::Bin(" root ")), t("log", K::Pre("log("), "log₂", K::Pre("log₂(")), f("ln", K::Pre("ln(")),
    f("(", K::Open), f(")", K::Shut), f("n!", K::Post("!")), f("1/x", K::Post("^−1")), DIV, n("7", '7'), n("8", '8'), n("9", '9'), f("%", K::Post("%")), MUL, n("4", '4'), n("5", '5'), n("6", '6'), f("mod", K::Bin(" mod ")), SUB, n("1", '1'), n("2", '2'), n("3", '3'), f("|x|", K::Pre("abs(")), ADD, SIGN, n("0", '0'), n(".", '.'), EQ2,
];
const PROG: &[Key] = &[
    n("A", 'A'), f("AND", K::Bin(" AND ")), f("<<", K::Bin(" << ")), f(">>", K::Bin(" >> ")), AC, DEL, n("B", 'B'), f("OR", K::Bin(" OR ")), f("(", K::Open), f(")", K::Shut), f("mod", K::Bin(" mod ")), DIV, n("C", 'C'), f("XOR", K::Bin(" XOR ")), n("7", '7'), n("8", '8'), n("9", '9'), MUL,
    n("D", 'D'), f("NOT", K::Pre("NOT ")), n("4", '4'), n("5", '5'), n("6", '6'), SUB, n("E", 'E'), SIGN1, n("1", '1'), n("2", '2'), n("3", '3'), ADD, n("F", 'F'), x("64-bit", C::Word), Key { w: 2, ..n("0", '0') }, EQ2,
];
const SIGN1: Key = f("±", K::Sign);
const CONV: &[Key] = &[n("7", '7'), n("8", '8'), n("9", '9'), DEL, n("4", '4'), n("5", '5'), n("6", '6'), AC, n("1", '1'), n("2", '2'), n("3", '3'), x("\u{E8CB}", C::Swap), SIGN, n("0", '0'), n(".", '.'), EQ];
const MODES: [(&str, char); 5] = [("Standard", '\u{E8EF}'), ("Scientific", 'π'), ("Programmer", '\u{E943}'), ("Convert", '\u{E8AB}'), ("Date", '\u{E787}')];
const BASES: [(&str, u32); 4] = [("HEX", 16), ("DEC", 10), ("OCT", 8), ("BIN", 2)];
const MEMS: [&str; 5] = ["MC", "MR", "M+", "M−", "MS"];
const STEPS: [&str; 3] = ["Years", "Months", "Days"];

const CLASS: PCWSTR = w!("AburCalculator");
pub const AUMID: &str = "Abur.Calculator";
const A_FIT: u32 = WM_APP + 2;
const A_RATE: u32 = WM_APP + 3;
const A_MENU: u32 = WM_APP + 4;
#[cfg(feature = "probe")]
const A_TEST: u32 = WM_APP + 9;
const RAD: f32 = 26.;
const TOP: f32 = 98.;
/// Istoricul sta in dreapta cand are loc.
const SIDE: f32 = 264.;
const WIDE: f32 = 660.;
const T_TIDY: usize = 1;
const T_SAID: usize = 2;
const T_HOLD: usize = 3;
const FAINT: Col = rgb(0xffffff, 0.66);
const RED: Col = rgb(0xff9a93, 1.);
static WND: AtomicIsize = AtomicIsize::new(0);

/// Lista care acopera tastele: felurile de masura sau unitatile.
struct Pick { /** 0 feluri, 1 din, 2 in */ what: u8, ed: Field, hot: usize }
struct When { add: bool, a: Day, b: Day, side: u8, y: i32, m: u32, by: [i32; 3], foc: u8, new: bool }
struct Calc {
    g: Gfx, h: HWND, gl: Glass, shade: Shade, comma: bool, first: usize,
    mode: usize, /** obisnuit si stiintific, programator, conversii */ pads: [Pad; 3], second: bool, mem: Option<Dec>,
    past: Vec<Past>, log: bool, /** al catelea rand din istoric e pe ecran, cu sageata sus */ back: Option<usize>,
    kind: usize, pairs: Vec<(String, String)>, units: Vec<Unit>, side: u8, pick: Option<Pick>, /** 1 cere cursul, 2 n-a mers */ rate: u8,
    when: When,
    // miscare: celula aleasa, pagina, rezultatul care urca, lista care se deschide, tastele apasate
    seg: [f32; 5], turn: f32, flip: f32, over: f32, heat: [f32; 48],
    y: f32, to: f32, roll: Option<f32>, hold: Option<A>, drag: bool, said: bool, pin: bool, front: bool,
    live: bool, then: Instant, at: (f32, f32), inside: bool, stale: bool,
}
thread_local! { static APP: RefCell<Option<Box<Calc>>> = const { RefCell::new(None) }; }
fn with<T>(f: impl FnOnce(&mut Calc) -> T) -> Option<T> { APP.with(|a| a.try_borrow_mut().ok().and_then(|mut a| a.as_mut().map(|a| f(a)))) }

/// Porneste calculatorul; `key`: din tasta de pe tastatura, care il aduce in fata pe cel deschis.
pub fn open(key: bool) {
    unsafe { let _ = AllowSetForegroundWindow(ASFW_ANY); }
    let _ = sys::me(&["--calculator".into(), if key { "tasta".into() } else { String::new() }]).spawn();
}
pub fn main(a: &[String]) -> bool {
    if a.get(1).is_none_or(|x| x != "--calculator") { return false }
    std::panic::set_hook(Box::new(|i| crate::log(&format!("calculator, panica: {i}"))));
    if let Err(e) = run(a.get(2).is_some_and(|x| x == "tasta")) { crate::log(&format!("calculator: {e}")) }
    true
}
fn run(key: bool) -> Result<()> {
    unsafe {
        let old = FindWindowW(CLASS, None).ok();
        if let (Some(h), true) = (old, key) {
            if IsIconic(h).as_bool() { let _ = ShowWindowAsync(h, SW_RESTORE); }
            sys::front(h);
            return Ok(());
        }
        let _ = SetProcessDpiAwarenessContext(DPI_AWARENESS_CONTEXT_PER_MONITOR_AWARE_V2);
        let _ = CoInitializeEx(None, COINIT_APARTMENTTHREADED);
        opts::load();
        let id = sys::wide(AUMID);
        let _ = SetCurrentProcessExplicitAppUserModelID(PCWSTR(id.as_ptr()));
        let me: HINSTANCE = GetModuleHandleW(None)?.into();
        RegisterClassW(&WNDCLASSW { style: CS_DBLCLKS, lpfnWndProc: Some(proc), hInstance: me, lpszClassName: CLASS, hCursor: LoadCursorW(None, IDC_ARROW)?, ..Default::default() });
        RegisterClassW(&WNDCLASSW { lpfnWndProc: Some(plain), hInstance: me, lpszClassName: w!("AburUmbra"), ..Default::default() });
        let (m, s) = sys::primary();
        let sv = Save::read();
        let (w, h) = (((sv.w * s) as i32).min((m.right - m.left) * 9 / 10), ((sv.h * s) as i32).min((m.bottom - m.top) * 88 / 100));
        // inca unul nu se aseaza exact peste cel deschis
        let (mut px, mut py) = ((m.left + m.right - w) / 2, (m.top + m.bottom - h) / 2);
        let mut q = RECT::default();
        if old.is_some_and(|o| !IsIconic(o).as_bool() && GetWindowRect(o, &mut q).is_ok()) { (px, py) = (q.left + (34. * s) as i32, q.top + (34. * s) as i32); if px + w > m.right || py + h > m.bottom { (px, py) = (m.left + (40. * s) as i32, m.top + (40. * s) as i32) } }
        let h = CreateWindowExW(WS_EX_NOREDIRECTIONBITMAP, CLASS, w!("Calculator"), WS_OVERLAPPEDWINDOW, px, py, w, h, None, None, Some(me), None)?;
        WND.store(h.0 as isize, SeqCst);
        if let Ok(st) = PropertiesSystem::SHGetPropertyStoreForWindow::<PropertiesSystem::IPropertyStore>(h) { let _ = st.SetValue(&windows::Win32::Storage::EnhancedStorage::PKEY_AppUserModel_ID, &AUMID.into()); let _ = st.Commit(); }
        let _ = SetWindowPos(h, None, 0, 0, 0, 0, SWP_FRAMECHANGED | SWP_NOMOVE | SWP_NOSIZE | SWP_NOZORDER | SWP_NOACTIVATE);
        let (round, none) = (DWMWCP_DONOTROUND, 0xFFFF_FFFEu32);
        let _ = DwmSetWindowAttribute(h, DWMWA_WINDOW_CORNER_PREFERENCE, &round as *const _ as _, 4);
        let _ = DwmSetWindowAttribute(h, DWMWA_BORDER_COLOR, &none as *const _ as _, 4);
        let sh = CreateWindowExW(WS_EX_NOREDIRECTIONBITMAP | WS_EX_LAYERED | WS_EX_TRANSPARENT | WS_EX_NOACTIVATE | WS_EX_TOOLWINDOW, w!("AburUmbra"), w!(""), WS_POPUP, 0, 0, 1, 1, None, None, Some(me), None)?;
        let g = Gfx::new()?;
        let shade = Shade::new(&g, sh, s, RAD, 1.)?;
        let mut gl = Glass::new(&g, h, sv.w, sv.h, s, RAD)?;
        gl.veil = 0.58;
        gl.set_blur(sys::transparency());
        let (comma, today) = (sys::comma(), today());
        let mut pads = [Pad::new(comma, None), Pad::new(comma, Some((sv.base, sv.word))), Pad::new(comma, None)];
        pads[0].deg = sv.deg;
        pads[2].set(V::D(ONE), "");
        let mut seg = [0.; 5];
        seg[sv.mode] = 1.;
        let me = Calc {
            g, h, gl, shade, comma, first: week_start(), mode: sv.mode, pads, second: false, mem: None, past: sv.past, log: false, back: None, kind: sv.kind, pairs: sv.pairs, units: vec![], side: 0, pick: None, rate: 0,
            when: When { add: false, a: today, b: today, side: 1, y: today.y, m: today.m, by: [0; 3], foc: 2, new: true }, seg, turn: 1., flip: 1., over: 0., heat: [0.; 48],
            y: 0., to: 0., roll: None, hold: None, drag: false, said: false, pin: false, front: true, live: false, then: Instant::now(), at: (-1., -1.), inside: false, stale: true,
        };
        APP.set(Some(Box::new(me)));
        with(|t| { t.measure(); t.fit() });
        let _ = ShowWindow(h, SW_SHOW);
        sys::front(h);
        with(|t| t.fit());
        let mut m = MSG::default();
        loop {
            if with(|t| t.live) == Some(true) {
                if !PeekMessageW(&mut m, None, 0, 0, PM_REMOVE).as_bool() { with(|t| t.frame()); let _ = DwmFlush(); continue }
            } else if !PeekMessageW(&mut m, None, 0, 0, PM_REMOVE).as_bool() {
                with(|t| t.flush());
                if !GetMessageW(&mut m, None, 0, 0).as_bool() { break }
            }
            if m.message == WM_QUIT { break }
            let _ = TranslateMessage(&m);
            DispatchMessageW(&m);
        }
        menu::gone_all();
        APP.with(|a| { if let Ok(mut a) = a.try_borrow_mut() { a.take(); } });
        Ok(())
    }
}
fn today() -> Day { let t = unsafe { GetLocalTime() }; Day { y: t.wYear as i32, m: t.wMonth as u32, d: t.wDay as u32 } }
fn locale(what: u32) -> String {
    let mut b = [0u16; 16];
    let n = unsafe { windows::Win32::Globalization::GetLocaleInfoEx(PCWSTR::null(), what, Some(&mut b)) };
    String::from_utf16_lossy(&b[..(n.max(1) - 1) as usize])
}
/// Banii tarii alese in Windows; limba poate fi alta.
fn money() -> String {
    use windows::Win32::Globalization::*;
    let mut b = [0u16; 8];
    let n = unsafe { GetGeoInfoW(GetUserGeoID(GEOCLASS_NATION), GEO_CURRENCYCODE, Some(&mut b), 0) };
    let s = String::from_utf16_lossy(&b[..(n.max(1) - 1) as usize]);
    if s.len() == 3 { s } else { locale(LOCALE_SINTLSYMBOL) }
}
/// Cu ce zi incepe saptamana; 0 e luni.
fn week_start() -> usize { locale(windows::Win32::Globalization::LOCALE_IFIRSTDAYOFWEEK).parse::<usize>().unwrap_or(0) % 7 }

// ---------- ce se pastreaza ----------
struct Save { mode: usize, deg: bool, base: u32, word: u32, kind: usize, pairs: Vec<(String, String)>, w: f32, h: f32, past: Vec<Past> }
const KEEP: usize = 100;
fn file() -> PathBuf {
    #[cfg(feature = "probe")]
    if let Some(p) = std::env::var_os("ABUR_CALCULE") { return p.into() }
    sys::here().join("calcule.json")
}
impl Save {
    fn read() -> Save { Save::of(&std::fs::read(file()).ok().and_then(|b| serde_json::from_slice(&b).ok()).unwrap_or_default()) }
    fn of(v: &serde_json::Value) -> Save {
        let n = |k: &str, d: u64, hi: u64| v[k].as_u64().filter(|x| *x <= hi).unwrap_or(d) as usize;
        let s = |v: &serde_json::Value| v.as_str().unwrap_or("").to_string();
        let mut pairs: Vec<(String, String)> = (0..KINDS.len()).map(|i| (s(&v["pairs"][i][0]), s(&v["pairs"][i][1]))).collect();
        if pairs[0].0.is_empty() { let h = money(); pairs[0] = if h == "EUR" || h.is_empty() { ("USD".into(), "EUR".into()) } else { ("EUR".into(), h) } }
        let base = n("base", 10, 16) as u32;
        let word = n("word", 64, 64) as u32;
        let size = |k: &str, d: f32, lo: f32| v[k].as_f64().map_or(d, |x| (x as f32).clamp(lo, 1600.));
        Save {
            mode: n("mode", 0, 4), deg: v["deg"].as_bool().unwrap_or(true), base: if BASES.iter().any(|b| b.1 == base) { base } else { 10 }, word: if matches!(word, 8 | 16 | 32) { word } else { 64 }, kind: n("kind", 1, 12), pairs, w: size("w", 376., 344.), h: size("h", 640., 560.),
            past: v["past"].as_array().map_or(vec![], |a| a.iter().take(KEEP).filter_map(|p| Some(Past { q: p["q"].as_str()?.into(), a: p["a"].as_str()?.into(), base: p["b"].as_u64().unwrap_or(0) as u32 })).collect()),
        }
    }
    fn json(&self) -> serde_json::Value {
        serde_json::json!({ "mode": self.mode, "deg": self.deg, "base": self.base, "word": self.word, "kind": self.kind, "pairs": self.pairs, "w": self.w, "h": self.h, "past": self.past.iter().map(|p| serde_json::json!({ "q": p.q, "a": p.a, "b": p.base })).collect::<Vec<_>>() })
    }
    fn write(&self) {
        let new = file().with_extension("nou");
        if std::fs::write(&new, self.json().to_string()).is_err() || std::fs::rename(&new, file()).is_err() { let _ = std::fs::remove_file(&new); }
    }
}

unsafe extern "system" fn plain(h: HWND, m: u32, w: WPARAM, l: LPARAM) -> LRESULT { DefWindowProcW(h, m, w, l) }
unsafe extern "system" fn proc(h: HWND, m: u32, w: WPARAM, l: LPARAM) -> LRESULT {
    if let Some(r) = crate::grow::on(h, m, w, &|f| { with(|t| f(&t.g, &t.gl)); }) { return r }
    match m {
        // toata fereastra e continut; rama o desenam noi
        WM_NCCALCSIZE if w.0 != 0 => {
            if IsZoomed(h).as_bool() {
                let p = &mut *(l.0 as *mut NCCALCSIZE_PARAMS);
                let mut i = MONITORINFO { cbSize: size_of::<MONITORINFO>() as u32, ..Default::default() };
                let _ = GetMonitorInfoW(MonitorFromRect(&p.rgrc[0], MONITOR_DEFAULTTONEAREST), &mut i);
                p.rgrc[0] = i.rcWork;
            }
            return LRESULT(0);
        }
        WM_GETMINMAXINFO => {
            let s = GetDpiForWindow(h).max(96) as f32 / 96.;
            (*(l.0 as *mut MINMAXINFO)).ptMinTrackSize = POINT { x: (344. * s) as i32, y: (560. * s) as i32 };
            return LRESULT(0);
        }
        WM_NCACTIVATE => return LRESULT(1),
        WM_NCPAINT => return LRESULT(0),
        WM_ERASEBKGND => return LRESULT(1),
        WM_PAINT => { let mut p = PAINTSTRUCT::default(); BeginPaint(h, &mut p); let _ = EndPaint(h, &p); return LRESULT(0) }
        WM_NCHITTEST => return LRESULT(with(|t| t.zone(l.0)).unwrap_or(HTCLIENT) as isize),
        WM_DESTROY => { PostQuitMessage(0); return LRESULT(0) }
        A_MENU => { offer(h); return LRESULT(0) }
        _ => {}
    }
    match with(|t| { let r = t.on(m, w, l); if m == WM_SIZE { t.flush() } r }) {
        Some(Some(r)) => return r,
        None if m == WM_SIZE || m == WM_WINDOWPOSCHANGED => { let _ = PostMessageW(Some(h), A_FIT, WPARAM(0), LPARAM(0)); }
        _ => {}
    }
    DefWindowProcW(h, m, w, l)
}
/// Meniul de la clic dreapta. Ruleaza cu starea libera.
fn offer(own: HWND) {
    let Some((what, can)) = with(|t| (t.copied(), sys::clipboard().is_some_and(|s| !s.trim().is_empty()))) else { return };
    let g: menu::G = &|f| { with(|t| f(&t.g)); };
    let v = vec![menu::Row { off: what.is_empty(), ..menu::row(1, "Copy", '\u{E8C8}', "Ctrl+C") }, menu::Row { off: !can, ..menu::row(2, "Paste", '\u{E77F}', "Ctrl+V") }];
    let n = menu::run(g, menu::Ask { own, at: sys::cursor(), way: menu::Way::Free, late: None, sub: &|_| {} }, v);
    with(|t| match n { Some(1) => t.copy(), Some(2) => t.paste(), _ => {} });
}
fn xy(l: isize) -> POINT { POINT { x: (l as i16) as i32, y: ((l >> 16) as i16) as i32 } }
fn held(v: VIRTUAL_KEY) -> bool { unsafe { GetKeyState(v.0 as i32) < 0 } }
fn ease(v: f32) -> f32 { 1. - (1. - v).powi(3) }
fn mix(a: Col, b: Col, k: f32) -> Col { let m = |x: f32, y: f32| x + (y - x) * k; Col { r: m(a.r, b.r), g: m(a.g, b.g), b: m(a.b, b.b), a: m(a.a, b.a) } }
fn between(a: R, b: R, k: f32) -> R { let m = |x: f32, y: f32| x + (y - x) * k; r(m(a.x, b.x), m(a.y, b.y), m(a.w, b.w), m(a.h, b.h)) }

impl Calc {
    fn on(&mut self, m: u32, w: WPARAM, l: LPARAM) -> Option<LRESULT> {
        let ok = Some(LRESULT(0));
        let p = (xy(l.0).x as f32 / self.gl.s, xy(l.0).y as f32 / self.gl.s);
        unsafe {
            match m {
                _ if m == opts::msg() => { opts::load(); self.gl.set_blur(sys::transparency()); if !opts::on(S::CalcLog) { self.keep(|v| v.clear()) } self.ask(); self.draw(); ok }
                A_FIT => { self.fit(); ok }
                A_RATE => { self.rate = if w.0 == 1 { 0 } else { 2 }; self.measure(); self.draw(); ok }
                #[cfg(feature = "probe")]
                A_TEST => { self.test(w.0, l.0); ok }
                WM_SIZE => { if w.0 as u32 == SIZE_MINIMIZED { self.shade.show(&self.g, false); self.g.tidy() } else { self.fit() } ok }
                WM_WINDOWPOSCHANGED => { let p = &*(l.0 as *const WINDOWPOS); if p.flags.0 & SWP_HIDEWINDOW.0 != 0 { self.shade.show(&self.g, false) } else if !IsIconic(self.h).as_bool() { self.shade.fit(self.h) } None }
                WM_DPICHANGED => { let q = &*(l.0 as *const RECT); self.gl.s = (w.0 & 0xFFFF) as f32 / 96.; (self.gl.w, self.gl.h) = (0., 0.); let _ = SetWindowPos(self.h, None, q.left, q.top, q.right - q.left, q.bottom - q.top, SWP_NOZORDER | SWP_NOACTIVATE); self.fit(); ok }
                WM_SETTINGCHANGE => { self.gl.set_blur(sys::transparency()); self.draw(); None }
                WM_ACTIVATE => { self.front = w.0 & 0xFFFF != 0; if self.front { self.ask() } self.draw(); None }
                WM_TIMER => {
                    match w.0 {
                        T_HOLD => if let Some(a) = self.hold { SetTimer(Some(self.h), T_HOLD, 55, None); self.act(a) } else { let _ = KillTimer(Some(self.h), T_HOLD); },
                        t => { let _ = KillTimer(Some(self.h), t); if t == T_TIDY { self.g.tidy() } else { self.said = false; self.draw() } }
                    }
                    ok
                }
                WM_CLOSE | WM_ENDSESSION => { self.save(); if m == WM_CLOSE { let _ = ShowWindow(self.shade.hwnd, SW_HIDE); } None }
                WM_MOUSEMOVE => {
                    if !std::mem::replace(&mut self.inside, true) { let mut t = TRACKMOUSEEVENT { cbSize: size_of::<TRACKMOUSEEVENT>() as u32, dwFlags: TME_LEAVE, hwndTrack: self.h, dwHoverTime: 0 }; let _ = TrackMouseEvent(&mut t); }
                    self.at = p;
                    if self.drag { let i = self.index(p.0); self.pad_mut().ed.set(i, true); self.draw() } else if let Some(k) = self.roll { let (a, b) = self.thumb(); let l = self.list(); self.to = ((p.1 - k - l.y) / (l.h - b.h).max(1.) * a).clamp(0., a); self.y = self.to; self.draw() } else { self.hover() }
                    ok
                }
                WM_MOUSELEAVE => { self.inside = false; self.at = (-1., -1.); self.hover(); ok }
                WM_NCMOUSEMOVE => {
                    self.at = if w.0 as u32 == HTMAXBUTTON { let mut t = TRACKMOUSEEVENT { cbSize: size_of::<TRACKMOUSEEVENT>() as u32, dwFlags: TME_LEAVE | TME_NONCLIENT, hwndTrack: self.h, dwHoverTime: 0 }; let _ = TrackMouseEvent(&mut t); self.to_client(xy(l.0)) } else { (-1., -1.) };
                    self.hover(); None
                }
                WM_NCMOUSELEAVE => { self.at = (-1., -1.); self.hover(); None }
                WM_NCLBUTTONDOWN if w.0 as u32 == HTMAXBUTTON => ok,
                WM_NCLBUTTONUP if w.0 as u32 == HTMAXBUTTON => { self.act(A::Max); ok }
                WM_LBUTTONDOWN | WM_LBUTTONDBLCLK => {
                    self.at = p;
                    if let Some((_, Act::C(a))) = self.gl.at(p) {
                        match a {
                            A::Line => { let i = self.index(p.0); let e = &mut self.pad_mut().ed; if m == WM_LBUTTONDBLCLK { e.word(i) } else { e.set(i, held(VK_SHIFT)); self.drag = true; SetCapture(self.h); } self.draw() }
                            A::Roll => { let (_, b) = self.thumb(); self.roll = Some(if b.has(p) { p.1 - b.y } else { b.h / 2. }); SetCapture(self.h); let _ = self.on(WM_MOUSEMOVE, w, l); }
                            a => {
                                // tasta de sters si butoanele + si − merg mai departe cat le tii apasate
                                let again = matches!(a, A::Step(..) | A::Month(_)) || matches!(a, A::Key(i) if self.keys().get(i as usize).is_some_and(|k| k.k == C::K(K::Back)));
                                if again { self.hold = Some(a); SetCapture(self.h); SetTimer(Some(self.h), T_HOLD, 420, None); }
                                self.act(a)
                            }
                        }
                    }
                    ok
                }
                WM_LBUTTONUP | WM_CAPTURECHANGED => { if self.hold.take().is_some() | self.roll.take().is_some() | std::mem::take(&mut self.drag) { let _ = KillTimer(Some(self.h), T_HOLD); let _ = ReleaseCapture(); self.hover(); self.draw() } ok }
                WM_RBUTTONUP => { if self.mode < 4 && self.pick.is_none() { let _ = PostMessageW(Some(self.h), A_MENU, WPARAM(0), LPARAM(0)); } ok }
                WM_MOUSEWHEEL => { self.wheel((w.0 >> 16) as i16 as f32 / 120.); ok }
                WM_SYSKEYDOWN => None,
                WM_KEYDOWN => self.key(VIRTUAL_KEY(w.0 as u16)).then_some(LRESULT(0)),
                WM_CHAR => { if !held(VK_CONTROL) && w.0 >= 32 { self.char(w.0 as u16) } ok }
                _ => None,
            }
        }
    }
    fn to_client(&self, mut p: POINT) -> (f32, f32) { unsafe { let _ = ScreenToClient(self.h, &mut p); } (p.x as f32 / self.gl.s, p.y as f32 / self.gl.s) }
    /// Ce e sub mouse pentru Windows: margine de tras, bara de titlu sau continut.
    fn zone(&self, l: isize) -> u32 {
        let p = self.to_client(xy(l));
        let (w, h) = (self.gl.w, self.gl.h);
        if unsafe { !IsZoomed(self.h).as_bool() } {
            let side = |v: f32, n: f32, d: f32| if v < d { 0 } else if v >= n - d { 2 } else { 1 };
            let (x, y) = (side(p.0, w, 6.), side(p.1, h, 6.));
            if x != 1 || y != 1 { return [[HTTOPLEFT, HTTOP, HTTOPRIGHT], [HTLEFT, HTCLIENT, HTRIGHT], [HTBOTTOMLEFT, HTBOTTOM, HTBOTTOMRIGHT]][if x == 1 { y } else { side(p.1, h, 16.) }][if y == 1 { x } else { side(p.0, w, 16.) }] }
        }
        match self.gl.at(p) { Some((_, Act::C(A::Max))) => HTMAXBUTTON, None if p.1 < 52. => HTCAPTION, _ => HTCLIENT }
    }
    fn fit(&mut self) {
        unsafe {
            let mut c = RECT::default();
            let _ = GetClientRect(self.h, &mut c);
            if c.right < 50 || c.bottom < 50 || IsIconic(self.h).as_bool() { return }
            let (z, s) = (IsZoomed(self.h).as_bool(), self.gl.s);
            self.gl.round(if z { 0. } else { RAD });
            let _ = self.gl.size(c.right as f32 / s, c.bottom as f32 / s);
            self.to = self.to.clamp(0., self.most()); self.y = self.y.clamp(0., self.most());
            self.draw();
            if IsWindowVisible(self.h).as_bool() { self.shade.fit(self.h); self.shade.show(&self.g, !z) }
        }
    }
    fn saved(&self) -> Save {
        let (b, w) = self.pads[1].prog.unwrap_or((10, 64));
        let z = unsafe { IsZoomed(self.h).as_bool() || IsIconic(self.h).as_bool() };
        let (w0, h0) = if z { let o = Save::read(); (o.w, o.h) } else { (self.gl.w, self.gl.h) };
        Save { mode: self.mode, deg: self.pads[0].deg, base: b, word: w, kind: self.kind, pairs: self.pairs.clone(), w: w0.round(), h: h0.round(), past: self.past.clone() }
    }
    fn save(&self) { let past = if opts::on(S::CalcLog) { Save::read().past } else { vec![] }; Save { past, ..self.saved() }.write() }
    /// Schimba istoricul. Alta fereastra poate sa-l fi schimbat intre timp, deci il citim intai.
    fn keep(&mut self, f: impl FnOnce(&mut Vec<Past>)) {
        let on = opts::on(S::CalcLog);
        if on { self.past = Save::read().past }
        f(&mut self.past);
        self.past.truncate(KEEP);
        if on || self.past.is_empty() { self.saved().write() }
        self.to = self.to.min(self.most()); self.y = self.y.min(self.most());
    }

    // ---------- ce e pe ecran ----------
    fn pad(&self) -> &Pad { &self.pads[[0, 0, 1, 2, 2][self.mode]] }
    fn pad_mut(&mut self) -> &mut Pad { &mut self.pads[[0, 0, 1, 2, 2][self.mode]] }
    fn keys(&self) -> &'static [Key] { [PLAIN, SCI, PROG, CONV, &[]][self.mode] }
    fn docked(&self) -> bool { self.mode < 3 && self.gl.w >= WIDE }
    fn body(&self) -> R {
        let w = if self.docked() { self.gl.w - SIDE } else { self.gl.w } - 28.;
        // conversiile si datele nu se intind la nesfarsit
        let n = if self.mode > 2 { w.min(540.) } else { w };
        r((14. + (w - n) / 2.).round(), TOP, n, self.gl.h - TOP - 14.)
    }
    /// (afisajul, ce e sub el, tastele)
    fn parts(&self) -> (R, R, R) {
        let b = self.body();
        let (a, m) = match self.mode {
            0 => ((b.h * 0.25).clamp(104., 190.), 36.), 1 => ((b.h * 0.2).clamp(98., 150.), 32.),
            2 => ((b.h * 0.15).clamp(84., 120.), 4. * 24. + 12. + self.bit_rows() as f32 * 21. + 8.),
            3 => (46. + 2. * self.card() + 8., 34.), _ => (b.h, 0.),
        };
        (r(b.x, b.y, b.w, a), r(b.x, b.y + a, b.w, m), r(b.x, b.y + a + m, b.w, b.h - a - m))
    }
    fn card(&self) -> f32 { (self.body().h * 0.17).clamp(84., 120.) }
    fn bit_rows(&self) -> usize { self.pads[1].prog.map_or(64, |p| p.1).div_ceil(16) as usize }
    fn spots(&self) -> Vec<R> {
        let (a, v) = (self.parts().2, self.keys());
        let cols = [4, 5, 6, 4, 1][self.mode];
        let rows = v.iter().map(|k| k.w as usize).sum::<usize>().div_ceil(cols);
        let gap = if self.mode == 0 || self.mode == 3 { 7. } else { 6. };
        let (w, h) = ((a.w - gap * (cols - 1) as f32) / cols as f32, (a.h - gap * (rows - 1) as f32) / rows as f32);
        let mut i = 0;
        v.iter().map(|k| { let b = r(a.x + (i % cols) as f32 * (w + gap), a.y + (i / cols) as f32 * (h + gap), w * k.w as f32 + gap * (k.w - 1) as f32, h); i += k.w as usize; b }).collect()
    }
    /// Lista deschisa peste taste sau istoricul din dreapta: unde sta, cat e de lunga.
    fn sheet(&self) -> R {
        if self.pick.is_none() && self.docked() { return r(self.gl.w - SIDE + 4., 58., SIDE - 18., self.gl.h - 58. - 14.) }
        let (b, a) = (self.body(), self.parts().0);
        if self.pick.is_some() { b } else { r(b.x, a.y + a.h, b.w, b.h - a.h) }
    }
    fn list(&self) -> R { let s = self.sheet(); r(s.x, s.y + 44., s.w, s.h - 44. - 6.) }
    fn tall(&self) -> f32 { match &self.pick { Some(p) => self.found(p).len() as f32 * 40., None => self.past.len() as f32 * 60. } }
    fn most(&self) -> f32 { (self.tall() - self.list().h).max(0.) }
    fn thumb(&self) -> (f32, R) { let (l, m) = (self.list(), self.most()); let h = (l.h * l.h / (l.h + m)).max(30.); (m, r(l.x + l.w - 6., l.y + if m > 0. { self.y / m * (l.h - h) } else { 0. }, 4., h)) }
    fn covered(&self) -> bool { self.pick.is_some() || self.log && self.mode < 3 && !self.docked() }

    // ---------- conversii ----------
    /// Unitatile felului ales; cele tinute minte care nu mai exista se inlocuiesc.
    fn measure(&mut self) {
        self.units = units::all(self.kind);
        if self.units.is_empty() { return }
        let (a, b) = if self.kind == 0 { (0, units::home("RON")) } else { units::first(self.kind) };
        let has = |s: &str| self.units.iter().any(|u| u.sym == s);
        let p = &mut self.pairs[self.kind];
        if !has(&p.0) { p.0 = self.units[a].sym.into() }
        if !has(&p.1) { p.1 = self.units[b].sym.into() }
    }
    fn unit(&self, side: u8) -> Option<Unit> { let p = &self.pairs[self.kind]; let s = if side == 0 { &p.0 } else { &p.1 }; self.units.iter().find(|u| u.sym == *s).copied() }
    fn typed(&self) -> Option<Dec> { match self.pads[2].value() { Some(V::D(d)) => Some(d), _ => None } }
    /// Valoarea de pe cardul in care nu scrii.
    fn other(&self) -> Option<std::result::Result<Dec, Bad>> { let v = units::turn(self.typed()?, &self.unit(self.side)?, &self.unit(1 - self.side)?); Some(if self.kind == 0 { v.map(units::coins) } else { v }) }
    /// Cere cursul, daca esti la valute si cel stiut e vechi.
    fn ask(&mut self) {
        if self.mode != 3 || self.kind != 0 || self.rate == 1 || !opts::on(S::Rates) || !units::stale() { return }
        self.rate = 1;
        std::thread::spawn(|| { let ok = units::fetch(); unsafe { let _ = PostMessageW(Some(HWND(WND.load(SeqCst) as _)), A_RATE, WPARAM(ok as usize), LPARAM(0)); } });
    }
    fn found(&self, p: &Pick) -> Vec<(usize, &'static str, &'static str, Option<char>)> {
        let q = p.ed.s.trim().to_lowercase();
        let hit = |a: &str, b: &str| q.is_empty() || a.to_lowercase().split(' ').any(|w| w.starts_with(&q)) || a.to_lowercase().starts_with(&q) || b.to_lowercase().starts_with(&q);
        if p.what == 0 { KINDS.iter().enumerate().filter(|(_, k)| hit(k.0, "")).map(|(i, k)| (i, k.0, "", Some(k.1))).collect() } else { self.units.iter().enumerate().filter(|(_, u)| hit(u.name, u.sym)).map(|(i, u)| (i, u.name, u.sym, None)).collect() }
    }
    fn choose(&mut self, i: usize) {
        let Some(p) = self.pick.take() else { return };
        match p.what {
            0 => { self.kind = i; self.rate = 0; self.measure(); self.turn = 0.; self.ask() }
            w => if let Some(u) = self.units.get(i) {
                let (new, pair) = (u.sym.to_string(), &mut self.pairs[self.kind]);
                // aceeasi unitate pe amandoua nu spune nimic: fac schimb
                let (me, it) = if w == 1 { (&mut pair.0, &mut pair.1) } else { (&mut pair.1, &mut pair.0) };
                if *it == new { std::mem::swap(me, it) } else { *me = new }
            },
        }
        (self.y, self.to) = (0., 0.);
        self.save(); self.wake(); self.draw();
    }

    // ---------- ce apesi ----------
    fn press(&mut self, k: K) {
        // conversiile nu intra in istoric
        if let Some(p) = self.pad_mut().press(k).filter(|_| self.mode < 3) {
            self.flip = 0.; self.back = None;
            self.keep(|v| { if v.first() != Some(&p) { v.insert(0, p) } });
            if !self.docked() && self.log { self.y = 0.; self.to = 0. }
            self.wake();
        }
        self.draw();
    }
    fn warm(&mut self, i: usize) { if i < self.heat.len() { self.heat[i] = 1.; self.wake() } }
    /// Tasta care face `k`, ca sa se lumineze si cand scrii de la tastatura.
    fn flash(&mut self, k: K) { let two = self.second; if let Some(i) = self.keys().iter().position(|x| x.k == C::K(k) || two && x.two.is_some_and(|t| t.1 == k)) { self.warm(i) } }
    fn value(&self) -> Option<Dec> { match self.pad().value() { Some(V::D(d)) => Some(d), _ => None } }
    fn act(&mut self, a: A) {
        unsafe {
            match a {
                A::Min => { let _ = ShowWindow(self.h, SW_MINIMIZE); }
                A::Max => { let _ = ShowWindow(self.h, if IsZoomed(self.h).as_bool() { SW_RESTORE } else { SW_MAXIMIZE }); }
                A::Close => { let _ = PostMessageW(Some(self.h), WM_CLOSE, WPARAM(0), LPARAM(0)); }
                A::Pin => { self.pin = !self.pin; let _ = SetWindowPos(self.h, Some(if self.pin { HWND_TOPMOST } else { HWND_NOTOPMOST }), 0, 0, 0, 0, SWP_NOMOVE | SWP_NOSIZE | SWP_NOACTIVATE); }
                A::Mode(m) => self.go(m as usize),
                A::Log => { self.pick = None; self.log = !self.log; self.over = 0.; (self.y, self.to) = (0., 0.); self.wake() }
                A::Key(i) => {
                    let Some(k) = self.keys().get(i as usize) else { return };
                    self.warm(i as usize);
                    match k.k {
                        C::K(k1) => { let k = k.two.filter(|_| self.second).map_or(k1, |t| t.1); if k == K::Bin("E") { self.exp() } else { self.press(k) } }
                        C::Second => self.second = !self.second,
                        C::Deg => { let p = self.pad_mut(); p.deg = !p.deg; self.save() }
                        C::Word => { let p = self.pad_mut(); if let Some((b, w)) = p.prog { p.recast(b, if w == 8 { 64 } else { w / 2 }) } self.save() }
                        C::Swap => { let p = &mut self.pairs[self.kind]; std::mem::swap(&mut p.0, &mut p.1); self.save() }
                    }
                }
                A::Mem(i) => {
                    let v = self.value().unwrap_or_default();
                    match i { 0 => self.mem = None, 1 => if let Some(m) = self.mem { self.pad_mut().give(V::D(m)) }, 2 => self.mem = Some(self.mem.unwrap_or_default().add(v)), 3 => self.mem = Some(self.mem.unwrap_or_default().sub(v)), _ => self.mem = Some(v) }
                }
                A::Past(i) => if let Some(p) = self.past.get(i as usize).cloned() {
                    if p.base > 0 { if self.mode != 2 { self.go(2) } let w = self.pads[1].prog.map_or(64, |p| p.1); self.pads[1].recast(p.base, w) } else if self.mode == 2 { self.go(0) }
                    let q = self.pad_mut();
                    if let Ok((v, _)) = q.eval(&p.q).or_else(|_| q.eval(&p.a)) { q.set(v, &p.q) }
                    self.flip = 1.;
                    if !self.docked() { self.log = false }
                },
                A::Drop(i) => { let it = self.past.get(i as usize).cloned(); self.keep(|v| if let Some(j) = v.iter().position(|p| Some(p) == it.as_ref()) { v.remove(j); }) }
                A::Wipe => self.keep(|v| v.clear()),
                A::Out => self.copy(),
                A::Base(i) => { let b = BASES[i as usize].1; let p = self.pad_mut(); if let Some((_, w)) = p.prog { p.recast(b, w) } self.save() }
                A::Bit(i) => { let p = self.pad_mut(); let w = p.prog.map_or(64, |p| p.1); let v = match p.value() { Some(V::I(v)) => v, _ => 0 }; p.set(V::I(bits::fit(v ^ (1i64 << i), w)), ""); self.flip = 1. }
                A::Kind => self.choice(0), A::Unit(s) => self.choice(s + 1),
                A::Side(s) => if s != self.side { let v = self.other().and_then(|v| v.ok()); self.side = s; if let Some(v) = v { self.pads[2].set(V::D(v), "") } },
                A::Row(i) => return self.choose(i as usize),
                A::Shut => { self.pick = None; self.wake() }
                A::Again => { self.rate = 1; std::thread::spawn(|| { let ok = units::fetch(); let _ = PostMessageW(Some(HWND(WND.load(SeqCst) as _)), A_RATE, WPARAM(ok as usize), LPARAM(0)); }); }
                A::Tab(t) => { self.when.add = t == 1; if t == 1 { self.look(0) } self.turn = 0.35; self.wake() }
                A::Day(s) => self.look(s),
                A::Cell(i) => { let d = Day::of(self.grid() + i as i64); self.pick_day(d) }
                A::Month(k) => { let d = Day { y: self.when.y, m: self.when.m, d: 1 }.months(k as i32); if (1..=9999).contains(&d.y) { (self.when.y, self.when.m) = (d.y, d.m) } }
                A::Today => self.pick_day(today()),
                A::Step(i, k) => { let b = &mut self.when.by[i as usize]; *b = (*b + k as i32).clamp(-9999, 9999); self.when.foc = i; self.when.new = true }
                A::By(i) => { self.when.foc = i; self.when.new = true }
                A::Line | A::Roll => {}
            }
        }
        self.draw();
    }
    fn exp(&mut self) { let p = self.pad_mut(); if p.out.is_none() && p.ed.s.ends_with(|c: char| c.is_ascii_digit()) { p.ed.typed(b'E' as u16); } self.draw() }
    fn go(&mut self, m: usize) {
        if m == self.mode || m >= MODES.len() { return }
        (self.mode, self.pick, self.second, self.back) = (m, None, false, None);
        (self.turn, self.y, self.to, self.heat) = (0., 0., 0., [0.; 48]);
        if m == 3 { self.measure() }
        self.ask(); self.save(); self.wake(); self.draw();
    }
    fn choice(&mut self, what: u8) {
        if what > 0 && self.units.is_empty() { return }
        let mut p = Pick { what, ed: Field::default(), hot: 0 };
        let now = match what { 0 => self.kind, w => { let u = self.unit(w - 1); self.units.iter().position(|x| Some(*x) == u).unwrap_or(0) } };
        p.hot = now;
        self.pick = Some(p);
        self.over = 0.;
        self.to = (now as f32 * 40. - self.list().h / 2. + 20.).clamp(0., self.most()); self.y = self.to;
        self.wake();
    }
    fn look(&mut self, s: u8) { let w = &mut self.when; w.side = s; let d = if s == 0 { w.a } else { w.b }; (w.y, w.m) = (d.y, d.m) }
    fn pick_day(&mut self, d: Day) { if !(1..=9999).contains(&d.y) { return } let w = &mut self.when; if w.side == 0 || w.add { w.a = d } else { w.b = d } (w.y, w.m) = (d.y, d.m) }
    /// Prima zi din tabelul lunii.
    fn grid(&self) -> i64 { let d = Day { y: self.when.y, m: self.when.m, d: 1 }; d.n() - ((d.week() + 7 - self.first) % 7) as i64 }
    fn wheel(&mut self, k: f32) {
        let hot = self.gl.at(self.at).map(|x| x.1);
        if self.pick.is_some() || self.docked() && self.at.0 > self.gl.w - SIDE || self.covered() { self.to = (self.to - k * 80.).clamp(0., self.most()); self.wake() }
        else if self.mode == 4 {
            let k = if k > 0. { 1 } else { -1 };
            match hot { Some(Act::C(A::Step(i, _) | A::By(i))) => self.act(A::Step(i, k)), _ if self.at.1 > self.cal().y => self.act(A::Month(-k)), _ => {} }
        }
    }
    fn char(&mut self, u: u16) {
        let c = char::from_u32(u as u32).unwrap_or('\0');
        if let Some(p) = &mut self.pick { if p.ed.typed(u) { p.hot = 0; (self.y, self.to) = (0., 0.); self.draw() } return }
        if self.mode == 4 {
            let w = &mut self.when;
            if !w.add { return }
            let b = &mut w.by[w.foc as usize];
            match c { '0'..='9' => { let d = c as i32 - 48; let v = if std::mem::take(&mut w.new) { d } else { b.abs() * 10 + d }; *b = if v > 9999 { *b } else if *b < 0 && v != d { -v } else { v } } '-' => *b = -*b, _ => return }
            return self.draw();
        }
        let base = if self.mode == 2 { self.pad().prog.map_or(10, |p| p.0) } else { 0 };
        match pad::of(c, base) { Some(k) => { self.flash(k); self.press(k) } None => { self.pad_mut().typed(u); self.draw() } }
    }
    /// Textul care se copiaza: ce ai ales, altfel rezultatul.
    fn copied(&self) -> String {
        if self.mode > 3 { return self.answer().0 }
        let p = self.pad();
        if !p.ed.picked().is_empty() && p.out.is_none() { return p.ed.picked().replace('−', "-") }
        let v = if self.mode == 3 { self.other().and_then(|v| v.ok()).map(V::D) } else { match p.live() { Some(Ok(v)) => Some(v), _ => p.value() } };
        v.map_or(String::new(), |v| p.text(v).replace('−', "-"))
    }
    fn copy(&mut self) { let s = self.copied(); if !s.is_empty() && sys::copy(self.h, &s) { self.said = true; unsafe { SetTimer(Some(self.h), T_SAID, 1100, None); } self.draw() } }
    fn paste(&mut self) { if self.mode < 4 { if let Some(t) = sys::clipboard() { self.pad_mut().paste(&t); self.draw() } } }
    fn key(&mut self, v: VIRTUAL_KEY) -> bool {
        let (ctrl, shift) = (held(VK_CONTROL), held(VK_SHIFT));
        if ctrl && !held(VK_MENU) {
            match v {
                VK_C | VK_INSERT => self.copy(), VK_V => self.paste(), VK_W => self.act(A::Close), VK_H if self.mode < 3 => if !self.docked() { self.act(A::Log) }, VK_T => self.act(A::Pin),
                VK_1 | VK_2 | VK_3 | VK_4 | VK_5 => self.go((v.0 - VK_1.0) as usize),
                _ if self.mode == 4 => return false,
                VK_X => { self.copy(); self.press(K::Clear) }
                VK_A => { let p = self.pad_mut(); if p.out.is_none() { p.ed.all() } }
                VK_Z | VK_Y => { let p = self.pad_mut(); if p.out.take().is_some() { p.press(K::Clear); } p.ed.back(v == VK_Y || shift); p.bad = None }
                VK_LEFT | VK_RIGHT => { let p = self.pad_mut(); if p.out.is_none() { p.ed.go(if v == VK_LEFT { To::WordLeft } else { To::WordRight }, shift) } }
                VK_BACK => { let p = self.pad_mut(); if p.out.is_some() { p.press(K::Clear); } else { p.ed.del(To::WordLeft); } }
                _ => return false,
            }
            self.draw();
            return true;
        }
        if self.pick.is_some() {
            let n = self.pick.as_ref().map_or(0, |p| self.found(p).len());
            let Some(p) = &mut self.pick else { return false };
            match v {
                VK_ESCAPE => { if p.ed.s.is_empty() { self.pick = None } else { p.ed.clear() } self.wake() }
                VK_UP => p.hot = p.hot.saturating_sub(1), VK_DOWN => p.hot = (p.hot + 1).min(n.saturating_sub(1)),
                VK_BACK => { p.ed.del(To::Left); p.hot = 0 } VK_LEFT => p.ed.go(To::Left, shift), VK_RIGHT => p.ed.go(To::Right, shift),
                VK_RETURN => { let i = self.pick.as_ref().and_then(|p| self.found(p).get(p.hot).map(|x| x.0)); if let Some(i) = i { self.choose(i) } return true }
                _ => return false,
            }
            if let Some(p) = &self.pick { let (y, l) = (p.hot as f32 * 40., self.list().h); self.to = self.to.clamp((y + 40. - l).max(0.), y).clamp(0., self.most()) }
            self.wake(); self.draw();
            return true;
        }
        if v == VK_ESCAPE && self.covered() { self.log = false; self.draw(); return true }
        if self.mode == 4 {
            let w = &mut self.when;
            if !w.add { let k = match v { VK_LEFT => -1, VK_RIGHT => 1, VK_UP => -7, VK_DOWN => 7, _ => 0 }; if k != 0 { let d = if w.side == 0 { w.a } else { w.b }; self.pick_day(Day::of(d.n() + k)) } else if v == VK_TAB { let s = 1 - w.side; self.look(s) } else if v == VK_PRIOR || v == VK_NEXT { self.act(A::Month(if v == VK_PRIOR { -1 } else { 1 })) } else { return false } }
            else {
                match v { VK_TAB => { w.foc = (w.foc + if shift { 2 } else { 1 }) % 3; w.new = true } VK_UP => self.act(A::Step(self.when.foc, 1)), VK_DOWN => self.act(A::Step(self.when.foc, -1)), VK_BACK => w.by[w.foc as usize] /= 10, VK_DELETE | VK_ESCAPE => w.by = [0; 3], VK_PRIOR => self.act(A::Month(-1)), VK_NEXT => self.act(A::Month(1)), _ => return false }
            }
            self.draw();
            return true;
        }
        let p = self.pad_mut();
        let out = p.out.is_some();
        match v {
            VK_RETURN => { self.flash(K::Eq); self.press(K::Eq) }
            VK_ESCAPE => { self.flash(K::Clear); self.press(K::Clear) }
            VK_BACK => { self.flash(K::Back); self.press(K::Back) }
            VK_DELETE => if out { self.press(K::Clear) } else { p.bad = None; p.ed.del(To::Right); },
            VK_F9 => { self.flash(K::Sign); self.press(K::Sign) }
            // sageata te duce inapoi in socoteala din care a iesit rezultatul
            VK_LEFT | VK_HOME if out && !p.src.is_empty() => { p.press(K::Back); if v == VK_HOME { p.ed.go(To::Home, shift) } }
            VK_LEFT | VK_RIGHT | VK_HOME | VK_END => if !out { p.ed.go(match v { VK_LEFT => To::Left, VK_RIGHT => To::Right, VK_HOME => To::Home, _ => To::End }, shift) },
            VK_UP | VK_DOWN if self.mode < 3 => {
                let (prog, up) = (self.mode == 2, v == VK_UP);
                let v: Vec<usize> = (0..self.past.len()).filter(|i| (self.past[*i].base > 0) == prog).collect();
                let at = self.back.and_then(|b| v.iter().position(|i| *i == b));
                let Some(i) = v.get(match at { None => 0, Some(i) if up => (i + 1).min(v.len() - 1), Some(i) => i.saturating_sub(1) }).copied() else { return false };
                let q = self.past[i].clone();
                self.back = Some(i);
                let p = self.pad_mut();
                if let Some((_, w)) = p.prog { p.recast(q.base, w) }
                p.press(K::Clear); p.ed.paste(&q.q);
            }
            _ => return false,
        }
        self.draw();
        true
    }

    // ---------- miscare ----------
    fn wake(&mut self) { if !self.live { self.live = true; self.then = Instant::now() } }
    fn frame(&mut self) {
        let dt = self.then.elapsed().as_secs_f32().min(0.05);
        self.then = Instant::now();
        // fara animatii totul ajunge la loc din primul cadru
        let dt = if opts::pace() > 0. { dt / opts::pace() } else { 10. };
        let mut busy = false;
        let mut near = |v: &mut f32, to: f32, t: f32, min: f32| { if (to - *v).abs() < min { *v = to } else { *v += (to - *v) * (1. - (-dt / t).exp()); busy = true } };
        for i in 0..5 { near(&mut self.seg[i], (i == self.mode) as u8 as f32, 0.06, 0.004) }
        near(&mut self.y, self.to, 0.055, 0.4);
        for h in &mut self.heat { if *h > 0. { near(h, 0., 0.09, 0.02) } }
        for (v, t) in [(&mut self.turn, 0.22), (&mut self.flip, 0.26), (&mut self.over, 0.2)] { if *v < 1. { *v = (*v + dt / t).min(1.); busy = true } }
        self.live = busy;
        self.draw();
        if !busy { self.hover(); unsafe { SetTimer(Some(self.h), T_TIDY, 1500, None); } }
        self.flush();
    }
    fn hover(&mut self) { let h = self.gl.at(self.at).map(|x| x.1); if h != self.gl.hover { self.gl.hover = h; self.draw() } }
    fn draw(&mut self) { self.stale = true }
    fn flush(&mut self) {
        if !std::mem::take(&mut self.stale) { return }
        // SAFETY: desenul citeste restul starii, nu sticla pe care o deseneaza.
        let gl = unsafe { &mut *(&mut self.gl as *mut Glass) };
        let me = &*self;
        gl.draw(&me.g, |c| me.view(c));
    }

    // ---------- desen ----------
    /// Marimea cu care `s` incape pe latimea `w`.
    fn size(&self, s: &str, max: f32, min: f32, w: f32) -> f32 { self.fits(s, max, min, w, 450) }
    fn fits(&self, s: &str, max: f32, min: f32, w: f32, weight: u32) -> f32 { let m = self.g.measure(s, max, weight); if m <= w { max } else { ((max * w / m * 2.).floor() / 2.).max(min) } }
    /// Cand nu incape, se vede sfarsitul.
    fn tail(&self, s: &str, z: f32, weight: u32, w: f32) -> String {
        let all = self.g.measure(s, z, weight);
        if all <= w { return s.into() }
        let i = self.g.index(s, all - w + z, z, weight);
        format!("…{}", s[i..].trim_start_matches(|c: char| c.is_whitespace()))
    }
    /// Randul in care scrii: dreptunghiul, textul, pozitiile, marimea literelor si de unde incepe.
    fn line(&self) -> (R, String, Vec<usize>, f32, f32) {
        let p = self.pad();
        let (s, at) = dress(&p.ed.s, p.prog);
        let (a, max, left) = if self.mode == 3 { let c = self.side_rect(self.side); (r(c.x + 16., c.y + c.h - 50., c.w - 32., 42.), 32., true) } else { let m = self.rows().1; (m, self.big(), false) };
        let z = self.size(&s, max, 19., a.w);
        let (w, cur) = (self.g.measure(&s, z, 450), self.g.caret(&s, at[p.ed.cur], z, 450));
        // prea lung si asa: ramane la vedere bucata cu cursorul
        let x = if w <= a.w - 2. { if left { 0. } else { a.w - w - 2. } } else { let x = a.w - w - 2.; if cur + x < 24. { (24. - cur).min(0.) } else { x } };
        (a, s, at, z, a.x + x)
    }
    fn index(&self, px: f32) -> usize {
        let (_, s, at, z, x) = self.line();
        let i = self.g.index(&s, px - x, z, 450);
        let e = &self.pad().ed;
        let j = e.s.char_indices().map(|c| c.0).chain([e.s.len()]).min_by_key(|j| at[*j].abs_diff(i)).unwrap_or(0);
        e.snap(j)
    }
    /// Cele trei randuri ale afisajului: socoteala trecuta, cea de acum, cat face.
    fn rows(&self) -> (R, R, R) { let a = self.parts().0; let low = (a.h * 0.25).clamp(24., 34.); let top = if self.mode == 2 { 20. } else { 24. }; (r(a.x + 8., a.y, a.w - 16., top), r(a.x + 8., a.y + top, a.w - 16., a.h - top - low), r(a.x + 8., a.y + a.h - low - 4., a.w - 16., low)) }
    fn big(&self) -> f32 { (self.rows().1.h * 0.78).clamp(26., 64.).round() }

    fn view(&self, c: &Ctx) {
        let w = self.gl.w;
        let act = |a| Act::C(a);
        c.text("Calculator", r(24., 11., 150., 34.), 15., 650, WHITE, Al::L);
        let zoomed = unsafe { IsZoomed(self.h).as_bool() };
        for (i, (ch, a)) in [('\u{E921}', A::Min), (if zoomed { '\u{E923}' } else { '\u{E922}' }, A::Max), ('\u{E8BB}', A::Close)].into_iter().enumerate() {
            let b = r(w - 120. + i as f32 * 36., 11., 34., 33.);
            if c.hit(b, act(a)) { c.fill(b, 11., if a == A::Close { rgb(0xe5484d, 0.92) } else { rgb(0xffffff, 0.12) }) }
            c.icon(ch, b, 10., WHITE);
        }
        let small = |x: f32, ch: char, a: A, on: bool| { let b = r(x, 11., 34., 33.); let h = c.hit(b, act(a)); if on || h { c.fill(b, 11., rgb(0xffffff, if on { 0.16 } else { 0.10 })) } c.icon(ch, b, 14., if on { acc() } else if h { WHITE } else { SOFT }) };
        small(w - 164., if self.pin { '\u{E842}' } else { '\u{E718}' }, A::Pin, self.pin);
        if self.mode < 3 && !self.docked() { small(w - 200., '\u{E81C}', A::Log, self.log) }
        self.v_modes(c);
        let b = self.body();
        let e = ease(self.turn);
        let dy = (1. - e) * 12.;
        c.ghost(r(b.x - 8., b.y - 4., b.w + 16., b.h + 12.), e, || match self.mode { 3 => self.v_conv(c, dy), 4 => self.v_date(c, dy), _ => self.v_calc(c, dy) });
        if self.docked() { c.fill(r(w - SIDE - 2., 62., 1., self.gl.h - 62. - 18.), 0., rgb(0xffffff, 0.10)); self.v_log(c, 0.) }
        if self.said { let s = "Copied"; let (tw, a) = (self.g.measure(s, 12.5, 600) + 44., self.parts().0); let b = r(a.x + 2., if self.mode == 4 { TOP + 40. } else { a.y }, tw, 27.); c.fill(b, 13.5, rgb(0x20242c, 0.96)); c.fill(b, 13.5, rgb(0xffffff, 0.14)); c.icon('\u{E73E}', r(b.x + 9., b.y, 18., b.h), 11., acc()); c.text(s, r(b.x + 31., b.y - 0.5, tw, b.h), 12.5, 600, WHITE, Al::L) }
    }
    /// Cele cinci moduri; cel ales e mai lat si isi spune numele.
    fn v_modes(&self, c: &Ctx) {
        let a = r(14., 52., if self.docked() { self.gl.w - SIDE } else { self.gl.w } - 28., 35.);
        c.fill(a, 17.5, rgb(0xffffff, 0.06));
        let full = a.w >= 560.;
        let (least, all) = (if full { a.w / 5. } else { (a.w - 138.) / 4. }, self.seg.iter().sum::<f32>().max(0.01));
        let extra = a.w - least * 5.;
        let mut x = a.x;
        for (i, (s, ch)) in MODES.iter().enumerate() {
            let w = least + extra * self.seg[i] / all;
            let (q, k) = (r(x, a.y, w, a.h), self.seg[i]);
            let h = c.hit(q, Act::C(A::Mode(i as u8)));
            let p = q.inset(3.);
            if k > 0.01 { c.fill(p, 14.5, rgb(0xffffff, 0.15 * k)) }
            if h && k < 0.99 { c.fill(p, 14.5, rgb(0xffffff, 0.07 * (1. - k))) }
            let named = if full { 1. } else { k };
            let tw = self.g.measure(s, 12.5, 600);
            let all = 18. + (7. + tw) * named;
            let ix = q.x + (q.w - all) / 2.;
            let col = mix(if h { WHITE } else { DIM }, acc(), k);
            if *ch == 'π' { c.text("π", r(ix - 2., q.y - 1.5, 22., q.h), 18., 600, col, Al::C) } else { c.icon(*ch, r(ix, q.y, 18., q.h), 14., col) }
            if named > 0.4 { c.inside(r(q.x, q.y, q.w - 4., q.h), || c.text(s, r(ix + 25., q.y - 0.5, tw + 4., q.h), 12.5, 600, Col { a: 0.95 * ((named - 0.4) / 0.6), ..if k > 0.5 || h { WHITE } else { DIM } }, Al::L)) }
            x += w;
        }
    }
    fn v_calc(&self, c: &Ctx, dy: f32) {
        self.v_show(c);
        let (_, m, _) = self.parts();
        let m = r(m.x, m.y + dy, m.w, m.h);
        if self.covered() { let e = ease(self.over); let s = self.sheet(); return c.ghost(r(s.x - 4., s.y, s.w + 8., s.h + 10.), e, || self.v_log(c, (1. - e) * 16.)) }
        if self.mode == 2 { self.v_bases(c, m) } else {
            let w = m.w / 5.;
            for (i, s) in MEMS.iter().enumerate() {
                let b = r(m.x + i as f32 * w, m.y, w, m.h - 6.);
                let can = i > 1 || self.mem.is_some();
                let h = can && c.hit(b, Act::C(A::Mem(i as u8)));
                if h { c.fill(b.inset(1.), 10., rgb(0xffffff, 0.10)) }
                c.text(s, b, 12.5, 600, if !can { rgb(0xffffff, 0.26) } else if h { WHITE } else { DIM }, Al::C);
            }
        }
        self.v_keys(c, dy);
    }
    fn v_show(&self, c: &Ctx) {
        let p = self.pad();
        let (top, mid, low) = self.rows();
        if let Some(m) = self.mem.filter(|_| self.mode < 2) {
            let s = format!("M  {}", show(m, self.comma, 10).0);
            let w = (self.g.measure(&s, 12., 600) + 18.).min(150.);
            if !self.said { c.fill(r(top.x - 4., top.y + 1., w, 22.), 11., rgb(0xffffff, 0.09)); c.text(&s, r(top.x + 5., top.y + 0.5, w - 14., 22.), 12., 600, DIM, Al::L) }
        }
        match p.out {
            Some(v) => {
                let e = if p.src.is_empty() { 1. } else { ease(self.flip) };
                let (s, big) = (p.pretty(v), self.big());
                let z = self.size(&s, big, 15., mid.w);
                if !p.src.is_empty() {
                    let q = dress(&p.src, p.prog).0;
                    let from = self.size(&q, big, 19., mid.w);
                    let a = between(mid, r(top.x + 120., top.y, top.w - 120., top.h), e);
                    let t = ((from + (14. - from) * e) * 2.).round() / 2.;
                    c.text(&self.tail(&format!("{q} ="), t, 450, a.w), a, t, 450, mix(WHITE, FAINT, e), Al::R);
                }
                let a = between(low, mid, e);
                let hot = c.hit(r(mid.x - 4., mid.y, mid.w + 8., mid.h), Act::C(A::Out));
                if hot && e >= 1. { c.fill(r(mid.x - 6., mid.y + 2., mid.w + 12., mid.h - 2.), 13., rgb(0xffffff, 0.06)) }
                c.text(&s, a, ((19. + (z - 19.) * e) * 2.).round() / 2., 450, mix(DIM, WHITE, e), Al::R);
            }
            None => {
                c.hit(r(mid.x - 6., mid.y, mid.w + 12., mid.h), Act::C(A::Line));
                if p.ed.s.is_empty() { c.text("0", mid, self.big(), 450, rgb(0xffffff, 0.5), Al::R) } else { self.v_line(c) }
                match (p.bad, p.live()) {
                    (Some(b), _) | (None, Some(Err(b))) => c.text(b.say(), low, 14., 500, RED, Al::R),
                    (None, Some(Ok(v))) => {
                        let s = p.pretty(v);
                        let z = self.size(&s, 19., 12., low.w);
                        let w = self.g.measure(&s, z, 450) + 16.;
                        let h = c.hit(r(low.x + low.w - w + 6., low.y, w, low.h), Act::C(A::Out));
                        c.text(&s, low, z, 450, if h { WHITE } else { DIM }, Al::R)
                    }
                    _ => {}
                }
            }
        }
    }
    fn v_line(&self, c: &Ctx) {
        let (a, s, at, z, x) = self.line();
        let e = &self.pad().ed;
        // inceputul iesit din vedere lasa trei puncte
        let cut = if x < a.x - 1. { c.text("…", r(a.x - 2., a.y, 20., a.h), z, 450, FAINT, Al::L); z * 0.95 } else { 0. };
        c.inside(r(a.x - 2. + cut, a.y, a.w + 4. - cut, a.h), || {
            let px = |i: usize| x + self.g.caret(&s, at[i], z, 450);
            let (i, j) = e.sel();
            let t = z * 1.24;
            if i != j { c.fill(r(px(i), a.y + (a.h - t) / 2., px(j) - px(i), t), 4., Col { a: 0.42, ..acc() }) }
            c.text(&s, r(x, a.y, 9000., a.h), z, 450, WHITE, Al::L);
            if self.front && i == j { c.fill(r(px(e.cur).round(), a.y + (a.h - t) / 2. + 1., 2., t - 2.), 1., acc()) }
        });
    }
    fn v_keys(&self, c: &Ctx, dy: f32) {
        let base = if self.mode == 2 { self.pad().prog.map_or(10, |p| p.0) } else { 36 };
        for (i, (k, b)) in self.keys().iter().zip(self.spots()).enumerate() {
            let b = r(b.x, b.y + dy * (0.6 + 0.1 * (i / 4) as f32), b.w, b.h);
            let off = matches!(k.k, C::K(K::Num(c)) if c != '.' && c.to_digit(36).is_some_and(|d| d >= base));
            let (t, _) = k.two.filter(|_| self.second).unwrap_or((k.t, K::Eq));
            let t = match k.k { C::Deg if !self.pad().deg => "Rad", C::Word => match self.pad().prog { Some((_, 8)) => "8-bit", Some((_, 16)) => "16-bit", Some((_, 32)) => "32-bit", _ => t }, C::K(K::Num('.')) if self.comma => ",", _ => t };
            let hot = !off && c.hit(b, Act::C(A::Key(i as u8)));
            let (heat, on) = (self.heat[i], k.k == C::Second && self.second);
            let q = b.inset(heat * 1.5);
            let rad = (b.h * 0.34).clamp(9., 20.);
            if k.tone == 3 { c.fill(q, rad, if hot { lit() } else { acc() }); if heat > 0. { c.fill(q, rad, rgb(0xffffff, 0.28 * heat)) } }
            else { c.fill(q, rad, rgb(0xffffff, if off { 0.03 } else { [0.115, 0.06, 0.06][k.tone as usize] + if hot { 0.075 } else { 0. } + if on { 0.12 } else { 0. } + 0.17 * heat })) }
            let col = if off { rgb(0xffffff, 0.22) } else { match k.tone { 3 => rgb(0x0d1a2b, 1.), 2 => acc(), 1 if on => acc(), 1 => SOFT, _ => WHITE } };
            let z = (b.h * if k.tone == 1 { 0.36 } else { 0.44 }).clamp(13., if k.tone == 1 { 17. } else { 24. });
            let ch = t.chars().next().unwrap_or(' ');
            if ('\u{E000}'..'\u{F900}').contains(&ch) { c.icon(ch, q, z.min(18.), col) } else {
                let z = if t.len() > 3 { z.min(13.5) } else if k.tone == 1 && t.chars().count() > 2 { z.min(15.) } else { z };
                c.text(t, r(q.x, q.y - 1., q.w, q.h), (z * 2.).round() / 2., if k.tone == 1 { 500 } else { 550 }, col, Al::C)
            }
        }
    }
    /// Aceeasi valoare in toate bazele, si bitii ei.
    fn v_bases(&self, c: &Ctx, m: R) {
        let p = self.pad();
        let (base, word) = p.prog.unwrap_or((10, 64));
        let v = match p.live() { Some(Ok(V::I(v))) => v, _ => match p.value() { Some(V::I(v)) => v, _ => 0 } };
        for (i, (s, b)) in BASES.iter().enumerate() {
            let a = r(m.x, m.y + i as f32 * 24., m.w, 23.);
            let (on, h) = (*b == base, c.hit(a, Act::C(A::Base(i as u8))));
            if on || h { c.fill(a, 8., rgb(0xffffff, if on { 0.11 } else { 0.06 })) }
            if on { c.fill(r(a.x + 1., a.y + 5., 3., a.h - 10.), 1.5, acc()) }
            c.text(s, r(a.x + 12., a.y, 40., a.h), 11.5, 650, if on { acc() } else { FAINT }, Al::L);
            let t = bits::show(v, *b, word, true);
            // din cele lungi conteaza sfarsitul
            let w = a.w - 66.;
            let mut t = t.as_str();
            let mut cut = false;
            while self.g.measure(t, 13., 500) > w - if cut { 14. } else { 0. } { let Some(i) = t.find('\u{2009}') else { break }; t = &t[i + 3..]; cut = true }
            c.text(&if cut { format!("… {t}") } else { t.to_string() }, r(a.x + 54., a.y, w, a.h), 13., 500, if on || h { WHITE } else { SOFT }, Al::L);
        }
        let (y, rows) = (m.y + 4. * 24. + 8., self.bit_rows());
        let (lead, gap) = (24., 10.);
        let cell = ((m.w - lead - 3. * gap) / 16.).min(26.);
        for row in 0..rows {
            let cols = word.min(16) as usize;
            let y = y + row as f32 * 21.;
            let first = (rows - row) * 16 - 1 - (16 - cols);
            c.text(&first.to_string(), r(m.x + 2., y, 20., 20.), 10., 500, rgb(0xffffff, 0.32), Al::L);
            for k in 0..cols {
                let bit = first - k;
                let b = r(m.x + lead + k as f32 * cell + (k / 4) as f32 * gap, y, cell, 20.);
                let (on, h) = (v >> bit & 1 == 1, c.hit(b, Act::C(A::Bit(bit as u8))));
                if h { c.fill(b.inset(1.), 5., rgb(0xffffff, 0.13)) }
                c.text(if on { "1" } else { "0" }, b, 13., if on { 650 } else { 450 }, if on { acc() } else if h { WHITE } else { rgb(0xffffff, 0.38) }, Al::C);
            }
        }
    }
    /// Titlul listei din lateral sau de peste taste, si placa ei.
    fn plate(&self, c: &Ctx, s: R) { c.fill(s, 18., rgb(0xffffff, 0.05)) }
    fn v_log(&self, c: &Ctx, dy: f32) {
        let (s, l) = (self.sheet(), self.list());
        let s = r(s.x, s.y + dy, s.w, s.h);
        let dock = self.docked();
        if !dock { self.plate(c, s) }
        c.text("History", r(s.x + 16., s.y + 5., 120., 34.), 14., 650, WHITE, Al::L);
        if !self.past.is_empty() { let b = r(s.x + s.w - 42., s.y + 6., 32., 32.); c.ibtn(b, '\u{E74D}', 13., Act::C(A::Wipe), false) }
        else { return c.text("Nothing here yet", r(s.x, s.y + 40., s.w, (s.h - 80.).min(200.)), 13., 500, FAINT, Al::C) }
        c.inside(r(l.x, l.y + dy, l.w, l.h), || for (i, p) in self.past.iter().enumerate() {
            let a = r(l.x + 6., (l.y + dy + i as f32 * 60. - self.y).round(), l.w - 18., 58.);
            if a.y + a.h < l.y || a.y > l.y + l.h { continue }
            let cut = |b: R| { let y = b.y.max(l.y); r(b.x, y, b.w, (b.y + b.h).min(l.y + l.h) - y) };
            let h = c.hit(cut(a), Act::C(A::Past(i as u16)));
            let x = r(a.x + 4., a.y + 15., 28., 28.);
            let hx = c.hit(cut(x), Act::C(A::Drop(i as u16)));
            if h || hx { c.fill(a, 13., rgb(0xffffff, 0.08)) }
            let prog = (p.base > 0).then_some((p.base, 64));
            let t = r(a.x + 12., a.y + 5., a.w - 24., 22.);
            let t = if h || hx { r(t.x + 24., t.y, t.w - 24., t.h) } else { t };
            c.text(&self.tail(&format!("{} =", dress(&p.q, prog).0), 12.5, 450, t.w), t, 12.5, 450, FAINT, Al::R);
            let v = match self.pads[0].eval(&p.a) {
                // pe cele prea lungi le rotunjim, ca sa nu se piarda exponentul
                Ok((V::D(d), _)) if p.base == 0 => { let s = show(d, self.comma, 16).0; if self.g.measure(&s, 14., 550) <= t.w { s } else { power(d.near(10), self.comma).0 } }
                _ => dress(&p.a, prog).0,
            };
            c.text(&v, r(t.x, a.y + 25., t.w, 26.), self.fits(&v, 18., 12., t.w, 550), 550, WHITE, Al::R);
            if h || hx { if hx { c.fill(x, 9., rgb(0xffffff, 0.14)) } c.icon('\u{E711}', x, 10., if hx { WHITE } else { DIM }) }
        });
        self.v_bar(c);
    }
    fn v_bar(&self, c: &Ctx) {
        if self.most() <= 0. { return }
        let (l, b) = (self.list(), self.thumb().1);
        let h = c.hit(r(l.x + l.w - 11., l.y, 12., l.h), Act::C(A::Roll)) || self.roll.is_some();
        c.fill(b, 2., rgb(0xffffff, if h { 0.5 } else { 0.25 }));
    }
    fn v_pick(&self, c: &Ctx, p: &Pick, dy: f32) {
        let (s, l) = (self.sheet(), self.list());
        let s = r(s.x, s.y + dy, s.w, s.h);
        self.plate(c, s);
        let q = r(s.x + 8., s.y + 7., s.w - 52., 32.);
        c.fill(q, 16., rgb(0xffffff, 0.09));
        c.icon('\u{E721}', r(q.x + 8., q.y, 20., q.h), 12., FAINT);
        let t = r(q.x + 33., q.y, q.w - 44., q.h);
        c.inside(t, || { if p.ed.s.is_empty() { c.text(["Find a measure", "Convert from", "Convert to"][p.what as usize], r(t.x + 3., t.y, t.w, t.h), 13., 400, FAINT, Al::L) } else { c.text(&p.ed.s, r(t.x, t.y, 9000., t.h), 13., 500, WHITE, Al::L) } c.fill(r((t.x + self.g.caret(&p.ed.s, p.ed.cur, 13., 500)).round(), t.y + 7., 1.5, 18.), 0., acc()) });
        c.ibtn(r(s.x + s.w - 40., s.y + 7., 32., 32.), '\u{E711}', 11., Act::C(A::Shut), false);
        let v = self.found(p);
        if v.is_empty() { return c.text("Nothing found", r(s.x, s.y + 50., s.w, 120.), 13., 500, FAINT, Al::C) }
        let now = match p.what { 0 => Some(self.kind), w => { let u = self.unit(w - 1); self.units.iter().position(|x| Some(*x) == u) } };
        c.inside(r(l.x, l.y + dy, l.w, l.h), || for (n, (i, name, sym, ch)) in v.iter().enumerate() {
            let a = r(l.x + 6., (l.y + dy + n as f32 * 40. - self.y).round(), l.w - 18., 38.);
            if a.y + a.h < l.y || a.y > l.y + l.h { continue }
            let y = a.y.max(l.y);
            let h = c.hit(r(a.x, y, a.w, (a.y + a.h).min(l.y + l.h) - y), Act::C(A::Row(*i as u16)));
            if h || n == p.hot { c.fill(a, 11., rgb(0xffffff, if h { 0.13 } else { 0.08 })) }
            let on = now == Some(*i);
            let x = if let Some(ch) = ch { c.icon(*ch, r(a.x + 10., a.y, 22., a.h), 15., if on { acc() } else { SOFT }); a.x + 42. } else { a.x + 14. };
            c.text(name, r(x, a.y - 0.5, a.w - 90., a.h), 13.5, if on { 650 } else { 500 }, if on { acc() } else { WHITE }, Al::L);
            c.text(sym, r(a.x + a.w - 92., a.y - 0.5, 80., a.h), 12.5, 500, FAINT, Al::R);
        });
        self.v_bar(c);
    }

    // ---------- conversii ----------
    fn side_rect(&self, s: u8) -> R { let (b, h) = (self.body(), self.card()); r(b.x, b.y + 46. + s as f32 * (h + 8.), b.w, h) }
    fn v_conv(&self, c: &Ctx, dy: f32) {
        if let Some(p) = &self.pick { let e = ease(self.over); let b = self.body(); return c.ghost(r(b.x - 4., b.y - 4., b.w + 8., b.h + 12.), e, || self.v_pick(c, p, (1. - e) * 16.)) }
        let b = self.body();
        let (name, ch) = KINDS[self.kind];
        let w = self.g.measure(name, 14., 600) + 70.;
        let k = r(b.x, b.y + 2., w, 35.);
        let h = c.hit(k, Act::C(A::Kind));
        c.fill(k, 17.5, rgb(0xffffff, if h { 0.17 } else { 0.10 }));
        c.icon(ch, r(k.x + 12., k.y, 20., k.h), 15., acc());
        c.text(name, r(k.x + 40., k.y - 0.5, w, k.h), 14., 600, WHITE, Al::L);
        c.icon('\u{E70D}', r(k.x + w - 26., k.y + 1., 14., k.h), 9., DIM);
        let (_, m, _) = self.parts();
        if self.units.is_empty() {
            let a = r(b.x, b.y + 46., b.w, 2. * self.card() + 8.);
            self.plate(c, a);
            let (t, s) = match self.rate { 1 => ("Getting the rates…", ""), _ if !opts::on(S::Rates) => ("Currency rates are off", "Turn them on in Abur settings, under Calculator."), _ => ("Couldn't get the rates", "Check the internet connection.") };
            c.text(t, r(a.x, a.y + a.h / 2. - 46., a.w, 26.), 15., 600, WHITE, Al::C);
            c.text(s, r(a.x, a.y + a.h / 2. - 20., a.w, 22.), 12.5, 400, FAINT, Al::C);
            if self.rate != 1 && opts::on(S::Rates) { c.pill(r(a.x + a.w / 2. - 52., a.y + a.h / 2. + 12., 104., 32.), "Try again", Act::C(A::Again), false) }
        } else {
            let other = self.other();
            for s in 0..2u8 {
                let (a, on) = (self.side_rect(s), s == self.side);
                let h = c.hit(a, Act::C(if on { A::Line } else { A::Side(s) }));
                c.fill(a, 18., rgb(0xffffff, if on { 0.105 } else if h { 0.085 } else { 0.05 }));
                if on { c.line(a.inset(0.5), 17.5, 1., Col { a: 0.5, ..acc() }) }
                let Some(u) = self.unit(s) else { continue };
                let w = self.g.measure(u.name, 13., 600).min(a.w - 120.) + 42.;
                let q = r(a.x + 8., a.y + 8., w, 27.);
                let hu = c.hit(q, Act::C(A::Unit(s)));
                c.fill(q, 13.5, rgb(0xffffff, if hu { 0.18 } else { 0.09 }));
                c.text(u.name, r(q.x + 11., q.y - 0.5, w - 32., q.h), 13., 600, WHITE, Al::L);
                c.icon('\u{E70D}', r(q.x + w - 22., q.y + 1., 12., q.h), 8., DIM);
                c.text(u.sym, r(a.x + a.w - 96., a.y + 8., 80., 27.), 13., 500, FAINT, Al::R);
                let t = r(a.x + 16., a.y + a.h - 50., a.w - 32., 42.);
                if on {
                    let p = &self.pads[2];
                    match p.out { Some(v) => c.text(&p.pretty(v), t, self.size(&p.pretty(v), 32., 15., t.w), 450, WHITE, Al::L), None if p.ed.s.is_empty() => c.text("0", t, 32., 450, rgb(0xffffff, 0.5), Al::L), None => self.v_line(c) }
                    // o socoteala scrisa direct aici isi arata si rezultatul
                    if let Some(Ok(v)) = p.live() { let s = format!("= {}", p.pretty(v)); c.text(&s, r(a.x + a.w - 190., a.y + 8., 130., 27.), 13., 500, DIM, Al::R) }
                } else {
                    match other { Some(Ok(v)) => { let v = show(v, self.comma, if self.kind == 0 { 16 } else { 12 }).0; c.text(&v, t, self.size(&v, 32., 15., t.w), 450, SOFT, Al::L) } Some(Err(e)) => c.text(e.say(), t, 15., 500, RED, Al::L), None => c.text("0", t, 32., 450, rgb(0xffffff, 0.4), Al::L) }
                }
            }
            if let (Some(a), Some(b)) = (self.unit(0), self.unit(1)) {
                let mut s = units::turn(ONE, &a, &b).map_or(String::new(), |v| format!("1 {} = {} {}", a.sym, show(v, self.comma, 7).0, b.sym));
                if self.kind == 0 { if self.rate == 1 { s += " · updating…" } else if let Some(d) = units::rates().and_then(|r| day(&r.day)) { s += &format!(" · rate from {}", d.short()) } }
                c.text(&s, r(m.x + 6., m.y, m.w - 12., m.h - 4.), 12.5, 500, FAINT, Al::L);
            }
        }
        self.v_keys(c, dy);
    }

    // ---------- date ----------
    fn answer(&self) -> (String, String) {
        let w = &self.when;
        if w.add {
            let d = w.a.shift(w.by[0], w.by[1], w.by[2]);
            let n = d.n() - today().n();
            let s = |n: i64| if n == 1 { "" } else { "s" };
            return (d.say(), match n { 0 => "That's today".into(), 1 => "That's tomorrow".into(), -1 => "That was yesterday".into(), n if n > 0 => format!("In {} day{}", dress(&n.to_string(), None).0, s(n)), n => format!("{} day{} ago", dress(&(-n).to_string(), None).0, s(-n)) });
        }
        let ([y, m, k, d], all) = days::between(w.a, w.b);
        let first = days::spell(&[(y, "year"), (m, "month"), (k, "week"), (d, "day")]);
        if all == 0 { return (first, "No days between them".into()) }
        let work = days::work(w.a, w.b);
        (first, format!("{} day{} · {} weekday{}", dress(&all.to_string(), None).0, if all == 1 { "" } else { "s" }, dress(&work.to_string(), None).0, if work == 1 { "" } else { "s" }))
    }
    fn cal(&self) -> R { let b = self.body(); let y = b.y + if self.when.add { 242. } else { 184. }; r(b.x, y, b.w, b.y + b.h - y) }
    fn v_date(&self, c: &Ctx, dy: f32) {
        let (b, w) = (self.body(), &self.when);
        let half = (b.w - 6.) / 2.;
        for (i, s) in ["Between dates", "Add or subtract"].iter().enumerate() {
            let a = r(b.x + i as f32 * (half + 6.), b.y, half, 32.);
            let (on, h) = ((i == 1) == w.add, c.hit(a, Act::C(A::Tab(i as u8))));
            c.fill(a, 16., rgb(0xffffff, if on { 0.16 } else if h { 0.10 } else { 0.05 }));
            c.text(s, r(a.x, a.y - 0.5, a.w, a.h), 12.5, 600, if on || h { WHITE } else { DIM }, Al::C);
        }
        let (big, small) = self.answer();
        let y = b.y + 40.;
        c.text(&big, r(b.x + 4., y, b.w - 8., 34.), self.size(&big, 22., 13., b.w - 8.), 600, WHITE, Al::L);
        c.text(&small, r(b.x + 4., y + 32., b.w - 8., 22.), 13., 500, FAINT, Al::L);
        let y = y + 64. + dy * 0.5;
        let card = |a: R, s: u8, head: &str, d: Day| {
            let (on, h) = (w.side == s, c.hit(a, Act::C(A::Day(s))));
            c.fill(a, 16., rgb(0xffffff, if on { 0.105 } else if h { 0.085 } else { 0.05 }));
            if on { c.line(a.inset(0.5), 15.5, 1., Col { a: 0.5, ..acc() }) }
            c.text(head, r(a.x + 14., a.y + 8., a.w - 20., 18.), 12., 600, FAINT, Al::L);
            c.text(&format!("{}, {}", &days::WEEK[d.week()][..3], d.short()), r(a.x + 14., a.y + 27., a.w - 20., 24.), 15., 600, WHITE, Al::L);
        };
        if w.add {
            card(r(b.x, y, b.w, 60.), 0, "Starting from", w.a);
            let n = (b.w - 12.) / 3.;
            for i in 0..3u8 {
                let a = r(b.x + i as f32 * (n + 6.), y + 68., n, 58.);
                let (on, h) = (w.foc == i, c.hit(a, Act::C(A::By(i))));
                c.fill(a, 16., rgb(0xffffff, if on { 0.105 } else if h { 0.085 } else { 0.05 }));
                c.text(STEPS[i as usize], r(a.x, a.y + 5., a.w, 18.), 12., 600, if on { acc() } else { FAINT }, Al::C);
                let v = w.by[i as usize];
                c.text(&if v < 0 { format!("−{}", -v) } else { v.to_string() }, r(a.x + 28., a.y + 22., a.w - 56., 30.), 19., 600, WHITE, Al::C);
                for (k, ch, x) in [(-1, '\u{E738}', a.x + 4.), (1, '\u{E710}', a.x + a.w - 32.)] { c.ibtn(r(x, a.y + 23., 28., 28.), ch, 10., Act::C(A::Step(i, k)), false) }
            }
        } else { card(r(b.x, y, half, 60.), 0, "From", w.a); card(r(b.x + half + 6., y, half, 60.), 1, "To", w.b) }
        self.v_cal(c, dy);
    }
    fn v_cal(&self, c: &Ctx, dy: f32) {
        let (a, w, now) = (self.cal(), &self.when, today());
        let a = r(a.x, a.y + dy, a.w, a.h);
        c.text(&format!("{} {}", days::MONTHS[w.m as usize - 1], w.y), r(a.x + 6., a.y, 200., 32.), 15., 650, WHITE, Al::L);
        let end = a.x + a.w;
        for (k, ch, x) in [(-1, '\u{E76B}', end - 68.), (1, '\u{E76C}', end - 34.)] { c.ibtn(r(x, a.y, 32., 32.), ch, 11., Act::C(A::Month(k)), false) }
        if (w.y, w.m) != (now.y, now.m) { let q = r(end - 138., a.y + 2., 62., 28.); c.pill(q, "Today", Act::C(A::Today), false) }
        let cw = a.w / 7.;
        for i in 0..7 { c.text(&days::WEEK[(i + self.first) % 7][..2], r(a.x + i as f32 * cw, a.y + 36., cw, 20.), 11.5, 600, FAINT, Al::C) }
        let (from, top) = (self.grid(), a.y + 58.);
        let ch = ((a.y + a.h - dy - top) / 6.).min(46.);
        let (x, y) = if w.add { let n = w.a.shift(w.by[0], w.by[1], w.by[2]).n(); (w.a.n(), n) } else { (w.a.n(), w.b.n()) };
        let (lo, hi) = (x.min(y), x.max(y));
        for i in 0..42i64 {
            let n = from + i;
            let d = Day::of(n);
            let b = r(a.x + (i % 7) as f32 * cw, top + (i / 7) as f32 * ch, cw, ch);
            let m = (ch.min(cw) - 4.).min(38.);
            let o = r(b.x + (b.w - m) / 2., b.y + (b.h - m) / 2., m, m);
            // zilele dintre cele doua date, legate intr-o banda
            if n >= lo && n <= hi && lo != hi { let (l, e) = (if n == lo { o.x + m / 2. } else { b.x }, if n == hi { o.x + m / 2. } else { b.x + b.w }); c.fill(r(l, o.y + 3., e - l, m - 6.), 0., Col { a: 0.16, ..acc() }) }
            let (h, on) = (c.hit(b, Act::C(A::Cell(i as u8))), n == x || n == y);
            if on { c.fill(o, m / 2., if h { lit() } else { acc() }) } else if h { c.fill(o, m / 2., rgb(0xffffff, 0.14)) }
            if n == now.n() && !on { c.line(o.inset(0.75), m / 2., 1.5, acc()) }
            c.text(&d.d.to_string(), r(o.x, o.y - 0.5, o.w, o.h), 13.5, if on { 650 } else { 500 }, if on { rgb(0x0d1a2b, 1.) } else if d.m != w.m { rgb(0xffffff, 0.30) } else { SOFT }, Al::C);
        }
    }
    /// 0 scrie in jurnal tot ce se poate apasa si ce e pe ecran; 1 deseneaza intr-un fisier; 2 modul.
    #[cfg(feature = "probe")]
    fn test(&mut self, w: usize, l: isize) {
        match w {
            0 => {
                let p = self.pad();
                let val = match p.live() { Some(Ok(v)) => p.text(v), Some(Err(b)) => b.say().into(), None => String::new() };
                let o = match self.other() { Some(Ok(v)) => show(v, self.comma, 12).1, _ => String::new() };
                let mut s = format!("CALC mod={} scris=[{}] din=[{}] gata={} acum=[{val}] rau={:?} ales=[{}] istoric={} deschis={} celalalt=[{o}] unitati={:?} curs={} data={:?} mem={:?} sus={} viu={} copiat=[{}] inalt={}\n", self.mode, p.ed.s, p.src, p.out.is_some(), p.bad, p.ed.picked(), self.past.len(), self.covered(), self.pairs[self.kind], self.rate, self.answer(), self.mem.map(|m| show(m, false, 16).1), self.to, self.live, self.copied(), self.gl.h);
                for (b, a) in &self.gl.hits { if let Act::C(a) = a {
                    let n = match a { A::Key(i) => self.keys().get(*i as usize).map_or("", |k| k.t).to_string(), A::Row(i) => self.pick.as_ref().map_or(String::new(), |p| if p.what == 0 { KINDS[*i as usize].0.into() } else { self.units[*i as usize].name.into() }), A::Past(i) => self.past[*i as usize].q.clone(), _ => String::new() };
                    s += &format!("  {a:?} {},{} {n}\n", ((b.x + b.w / 2.) * self.gl.s) as i32, ((b.y + b.h / 2.) * self.gl.s) as i32)
                } }
                crate::log(&(s + "GATA"));
            }
            1 => { let p = format!("{}{l}", std::env::var("ABUR_POZA").unwrap_or_default()); self.flush(); let me = &*self; me.gl.dump(&me.g, &p, |c| me.view(c)); crate::log("POZA") }
            _ => self.go(l as usize),
        }
    }
}
/// „2027-01-02”
fn day(s: &str) -> Option<Day> { let mut i = s.split('-').map(|x| x.parse::<i32>().ok()); Some(Day { y: i.next()??, m: i.next()?.filter(|m| (1..=12).contains(m))? as u32, d: i.next()?.filter(|d| (1..=31).contains(d))? as u32 }) }

#[cfg(test)]
mod tests {
    use super::*;
    #[test] fn keys_fill_their_rows() {
        for (v, cols) in [(PLAIN, 4), (SCI, 5), (PROG, 6), (CONV, 4)] {
            let mut i = 0;
            for k in v { assert!(i % cols + k.w as usize <= cols, "{} iese din rand", k.t); i += k.w as usize }
            assert_eq!(i % cols, 0); assert!(v.len() <= 48);
        }
    }
    #[test] fn saved_and_read() {
        let s = Save::of(&serde_json::Value::Null);
        assert_eq!((s.mode, s.base, s.word, s.kind, s.pairs.len(), s.w, s.past.len()), (0, 10, 64, 1, 13, 376., 0));
        let s = Save { mode: 2, deg: false, base: 16, word: 8, w: 500., past: vec![Past { q: "1+1".into(), a: "2".into(), base: 0 }], ..s };
        let t = Save::of(&s.json());
        assert_eq!((t.mode, t.deg, t.base, t.word, t.w, t.past, t.pairs), (2, false, 16, 8, 500., s.past, s.pairs));
        let t = Save::of(&serde_json::json!({ "mode": 99, "base": 7, "word": 12, "w": -5, "past": [1, { "q": "x" }], "pairs": "?" }));
        assert_eq!((t.mode, t.base, t.word, t.w, t.past.len()), (0, 10, 64, 344., 0));
        assert_eq!(day("2027-01-02"), Some(Day { y: 2027, m: 1, d: 2 })); assert_eq!(day("2027-13-02"), None); assert_eq!(day(""), None);
    }
}
