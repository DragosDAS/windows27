//! Meniul nostru de click dreapta, pe sticla. Apare imediat cu randurile lui; ce vine mai tarziu (optiunile altor
//! programe, pe care Windows le incarca greu) se adauga dedesubt, fara sa miste ce e deja sub mouse.
use crate::gfx::*;
use crate::sys;
use std::cell::RefCell;
use std::sync::atomic::{AtomicIsize, AtomicU32, Ordering::*};
use std::sync::Mutex;
use std::time::{Duration, Instant};
use windows::core::*;
use windows::Win32::Foundation::*;
use windows::Win32::Graphics::Dwm::*;
use windows::Win32::Graphics::Gdi::*;
use windows::Win32::System::LibraryLoader::GetModuleHandleW;
use windows::Win32::UI::Input::KeyboardAndMouse::*;
use windows::Win32::UI::WindowsAndMessaging::*;

/// Meniul Windows din spatele unui rand care se deschide, si pozitia randului in el.
pub type Sub = (isize, u16);
#[derive(Clone, Default)]
pub struct Row { pub id: usize, pub text: String, pub hint: String, pub glyph: Option<char>, pub pic: Option<Pix>, pub on: bool, pub off: bool, pub bold: bool, pub gap: bool, pub sub: Option<Sub>, pub tag: String }
pub fn row(id: usize, text: &str, glyph: char, hint: &str) -> Row { Row { id, text: text.into(), hint: hint.into(), glyph: (glyph != ' ').then_some(glyph), ..Default::default() } }
pub fn gap() -> Row { Row { gap: true, ..Default::default() } }
/// Un rand ales dupa locul lui in lista, pentru meniurile simple.
pub fn it(text: &str, glyph: char) -> Row { row(0, text, glyph, "") }
/// Randuri scrise ca (text, ce face, semn); textul gol inseamna separator.
pub fn list<T>(v: &[(&str, T, char)]) -> Vec<Row> { v.iter().map(|x| if x.0.is_empty() { gap() } else { it(x.0, x.2) }).collect() }
/// Semnul unui rand care vine fara iconita de la Windows sau de la alt program: intai dupa numele comenzii, acelasi in
/// orice limba, apoi dupa cuvintele din text. Un cuvant se potriveste de la inceputul lui („View”, nu „Preview”).
pub fn sign(verb: &str, text: &str) -> Option<char> {
    const VERBS: [(&str, char); 16] = [("openas", '\u{E7AC}'), ("openwith", '\u{E7AC}'), ("runas", '\u{E7EF}'), ("runasuser", '\u{E7EF}'), ("edit", '\u{E70F}'), ("print", '\u{E749}'), ("printto", '\u{E749}'), ("play", '\u{E768}'),
        ("previousversions", '\u{E81C}'), ("link", '\u{E71B}'), ("find", '\u{E721}'), ("setdesktopwallpaper", '\u{E91B}'), ("rotate90", '\u{E7AD}'), ("rotate270", '\u{E7AD}'), ("extract", '\u{F012}'), ("properties", '\u{E946}')];
    const WORDS: [(&str, char); 66] = [("favorite", '\u{E734}'), ("troubleshoot", '\u{E90F}'), ("cut", '\u{E8C6}'), ("paste", '\u{E77F}'), ("undo", '\u{E7A7}'), ("redo", '\u{E7A6}'), ("refresh", '\u{E72C}'), ("eject", '\u{F847}'), ("open with", '\u{E7AC}'), ("choose another", '\u{E7AC}'), ("send to", '\u{E724}'), ("give access", '\u{E72D}'), ("previous version", '\u{E81C}'), ("next desktop", '\u{E91B}'), ("new folder", '\u{E8F4}'),
        ("shortcut", '\u{E71B}'), ("link", '\u{E71B}'), ("defender", '\u{EA18}'), ("scan", '\u{EA18}'), ("administrator", '\u{E7EF}'), ("terminal", '\u{E756}'), ("powershell", '\u{E756}'), ("command", '\u{E756}'), ("store", '\u{E719}'),
        ("cast", '\u{EC16}'), ("share", '\u{E72D}'), ("library", '\u{E8F1}'), ("extract", '\u{F012}'), ("unzip", '\u{F012}'), ("compress", '\u{F012}'), ("archive", '\u{F012}'), ("zip", '\u{F012}'), ("7z", '\u{F012}'), ("rar", '\u{F012}'),
        ("print", '\u{E749}'), ("rotate", '\u{E7AD}'), ("background", '\u{E91B}'), ("wallpaper", '\u{E91B}'), ("play", '\u{E768}'), ("queue", '\u{E768}'), ("download", '\u{E896}'), ("upload", '\u{E898}'), ("sync", '\u{E895}'), ("back up", '\u{E895}'),
        ("email", '\u{E715}'), ("mail", '\u{E715}'), ("unpin", '\u{E77A}'), ("pin", '\u{E718}'), ("delete", '\u{E74D}'), ("remove", '\u{E74D}'), ("rename", '\u{E8AC}'), ("copy", '\u{E8C8}'), ("move", '\u{E8DE}'), ("compare", '\u{E8AB}'),
        ("edit", '\u{E70F}'), ("settings", '\u{E713}'), ("options", '\u{E713}'), ("customize", '\u{E713}'), ("properties", '\u{E946}'), ("search", '\u{E721}'), ("sort", '\u{E8CB}'), ("group", '\u{E8CB}'), ("view", '\u{E8A9}'), ("new", '\u{E710}'), ("open", '\u{E8E5}'), ("browse", '\u{E8E5}')];
    let (v, t) = (verb.to_lowercase(), text.to_lowercase());
    let has = |k: &str| t.match_indices(k).any(|(i, _)| !t[..i].chars().next_back().is_some_and(char::is_alphanumeric));
    VERBS.iter().find(|x| x.0 == v).or_else(|| WORDS.iter().find(|x| has(x.0))).map(|x| x.1)
}
/// Randurile altora, toate cu un semn. `all`: si cele necunoscute, chiar daca in lista asta nimeni n-are iconita.
pub fn signed(mut v: Vec<Row>, all: bool) -> Vec<Row> {
    let all = all || has_icons(&v);
    for r in &mut v { if all && !r.gap && !r.faced() && !r.on { r.glyph = Some('\u{ECAA}') } }
    v
}
impl Row {
    fn faced(&self) -> bool { self.glyph.is_some() || self.pic.is_some() || !self.tag.is_empty() }
    /// Bifa sta in locul semnului, iar cand randul are si semn, in dreapta.
    fn both(&self) -> bool { self.on && self.faced() }
}
/// Incotro se deschide fata de punct: liber (in dreapta si in jos), sau centrat spre o parte, ca din dock.
#[derive(Clone, Copy, PartialEq)]
pub enum Way { Free, Up, Down, Left, Right }
pub struct Ask<'a> {
    pub own: HWND, pub at: POINT, pub way: Way,
    /// mai vin randuri, prin `feed`; numarul spune ce fel de meniu e, ca sa-i tinem minte inaltimea
    pub late: Option<(u32, usize)>,
    pub sub: &'a dyn Fn(Sub),
}
pub type G<'a> = &'a dyn Fn(&mut dyn FnMut(&Gfx));

const ROW: f32 = 32.;
const GAP: f32 = 11.;
const PAD: f32 = 7.;
const RAD: f32 = 15.;
const A_IN: u32 = WM_APP + 1;
static NOW: AtomicU32 = AtomicU32::new(0);
static ROOT: AtomicIsize = AtomicIsize::new(0);
static IN: Mutex<Vec<(isize, Vec<Row>)>> = Mutex::new(vec![]);
/// cat de inalt a iesit ultima data fiecare fel de meniu
static TALL: [AtomicU32; 4] = [const { AtomicU32::new(0) }; 4];
pub fn next() -> u32 { IN.lock().unwrap().clear(); NOW.fetch_add(1, SeqCst) + 1 }
/// De pe orice fir: randurile venite tarziu (`key` 0) sau cele dintr-un submeniu.
pub fn feed(gen: u32, key: isize, v: Vec<Row>) {
    if gen != NOW.load(SeqCst) { return }
    IN.lock().unwrap().push((key, v));
    let h = ROOT.load(SeqCst);
    if h != 0 { unsafe { let _ = PostMessageW(Some(HWND(h as _)), A_IN, WPARAM(0), LPARAM(0)); } }
}

struct Pop { gl: Glass, sh: Shade, rows: Vec<Row>, hot: Option<usize>, y: f32, to: f32, tall: f32, max: f32, x: i32, top: i32, right: bool, from: usize, fade: (usize, f32) }
thread_local! { static GHOSTS: RefCell<Vec<(Glass, Shade)>> = const { RefCell::new(vec![]) } }

fn has_icons(v: &[Row]) -> bool { v.iter().any(|r| r.faced() || r.on) }
/// Locul bifelor din dreapta.
fn ticks(v: &[Row]) -> f32 { if v.iter().any(Row::both) { 24. } else { 0. } }
fn step(r: &Row) -> f32 { if r.gap { GAP } else { ROW } }
fn size(g: &Gfx, v: &[Row]) -> (f32, f32) {
    let x = if has_icons(v) { 43. } else { 17. };
    let w = v.iter().map(|r| g.measure(&r.text, 13.5, if r.bold { 600 } else { 400 }) + if r.hint.is_empty() { 0. } else { g.measure(&r.hint, 12., 400) + 30. } + if r.sub.is_some() { 26. } else { 0. }).fold(0., f32::max);
    ((x + w + ticks(v) + 20.).clamp(150., 430.).ceil(), v.iter().map(step).sum::<f32>() + PAD * 2.)
}
impl Pop {
    fn new(g: &Gfx, own: HWND, rows: Vec<Row>, at: POINT, flip: i32, way: Way, keep: f32, from: usize) -> Result<Pop> {
        unsafe {
            static ONCE: std::sync::Once = std::sync::Once::new();
            let me: HINSTANCE = GetModuleHandleW(None)?.into();
            ONCE.call_once(|| {
                let arrow = LoadCursorW(None, IDC_ARROW).unwrap_or_default();
                RegisterClassW(&WNDCLASSW { lpfnWndProc: Some(proc), hInstance: me, lpszClassName: w!("AburMeniu"), hCursor: arrow, ..Default::default() });
                RegisterClassW(&WNDCLASSW { lpfnWndProc: Some(proc), hInstance: me, lpszClassName: w!("AburMeniuUmbra"), ..Default::default() });
            });
            let mon = MonitorFromPoint(at, MONITOR_DEFAULTTONEAREST);
            let mut i = MONITORINFO { cbSize: size_of::<MONITORINFO>() as u32, ..Default::default() };
            let _ = GetMonitorInfoW(mon, &mut i);
            let (mut dx, mut dy) = (96, 96);
            let _ = windows::Win32::UI::HiDpi::GetDpiForMonitor(mon, windows::Win32::UI::HiDpi::MDT_EFFECTIVE_DPI, &mut dx, &mut dy);
            let s = dx as f32 / 96.;
            let m = (8. * s) as i32;
            let b = RECT { left: i.rcMonitor.left + m, top: i.rcMonitor.top + m, right: i.rcMonitor.right - m, bottom: i.rcMonitor.bottom - m };
            let (w, tall) = size(g, &rows);
            let px = |v: f32| (v * s).ceil() as i32;
            let want = px(tall.max(keep)).min(b.bottom - b.top);
            let (up, side) = (way == Way::Up, matches!(way, Way::Left | Way::Right));
            let top = if up { at.y - px(tall) } else { (if side { at.y - px(tall) / 2 } else { at.y }).min(b.bottom - want) }.max(b.top);
            let max = if up { at.y - top } else { b.bottom - top } as f32 / s;
            let h = tall.min(max);
            let right = way == Way::Free && at.x + px(w) > b.right;
            let x = if up || way == Way::Down { at.x - px(w) / 2 } else if way == Way::Left { at.x - px(w) } else if right { flip - px(w) } else { at.x };
            let x = x.min(b.right - px(w)).max(b.left);
            let ex = WS_EX_NOREDIRECTIONBITMAP | WS_EX_TOPMOST | WS_EX_TOOLWINDOW | WS_EX_NOACTIVATE;
            let hw = CreateWindowExW(ex, w!("AburMeniu"), w!(""), WS_POPUP, x, top, px(w), px(h), Some(own), None, Some(me), None)?;
            let (no, none) = (DWMWCP_DONOTROUND, 0xFFFF_FFFEu32);
            let _ = DwmSetWindowAttribute(hw, DWMWA_WINDOW_CORNER_PREFERENCE, &no as *const _ as _, 4);
            let _ = DwmSetWindowAttribute(hw, DWMWA_BORDER_COLOR, &none as *const _ as _, 4);
            let sh = CreateWindowExW(ex | WS_EX_LAYERED | WS_EX_TRANSPARENT, w!("AburMeniuUmbra"), w!(""), WS_POPUP, 0, 0, 1, 1, Some(own), None, Some(me), None)?;
            let sh = Shade::new(g, sh, s, RAD, 0.42)?;
            let mut gl = Glass::new(g, hw, w, h, s, RAD)?;
            gl.veil = 0.66;
            gl.set_blur(sys::transparency());
            let mut p = Pop { gl, sh, rows, hot: None, y: 0., to: 0., tall, max, x: if right { x + px(w) } else { x }, top, right, from, fade: (usize::MAX, 1.) };
            p.draw(g);
            p.put();
            let _ = p.gl.pop(g, true, 190, (match way { Way::Up | Way::Down => 0.5, Way::Left => 1., _ if right => 1., _ => 0. }, if up { 1. } else { ((at.y - top) as f32 / px(h) as f32).clamp(0., 1.) }));
            p.gl.show(true);
            p.sh.show(g, true);
            Ok(p)
        }
    }
    fn put(&self) {
        let x = if self.right { self.x - self.gl.px().0 } else { self.x };
        self.gl.place(x, self.top, HWND_TOPMOST);
        self.sh.fit(self.gl.hwnd);
    }
    fn end(&self) -> f32 { (self.tall - self.gl.h).max(0.) }
    fn draw(&mut self, g: &Gfx) {
        let (more, tall) = (self.end() > 0.5, self.tall);
        let Pop { gl, rows, hot, y: off, fade, .. } = self;
        let (w, h) = (gl.w, gl.h);
        let wh = |a| rgb(0xffffff, a);
        gl.draw(g, |c| {
            let (x, tick) = (if has_icons(rows) { 43. } else { 17. }, ticks(rows));
            c.inside(r(0., 1., w, h - 2.), || {
                let mut y = PAD - *off;
                for (i, v) in rows.iter().enumerate() {
                    let at = y;
                    y += step(v);
                    if y < 0. || at > h { continue }
                    let k = if i >= fade.0 { fade.1 } else { 1. };
                    if v.gap { c.fill(r(15., at + GAP / 2. - 0.5, w - 30., 1.), 0., wh(0.11 * k)); continue }
                    if *hot == Some(i) { c.fill(r(6., at, w - 12., ROW), 9., wh(if v.off { 0.05 } else { 0.12 })) }
                    let a = k * if v.off { 0.38 } else { 1. };
                    if v.on && !v.both() { c.icon('\u{E73E}', r(14., at, 20., ROW), 13., wh(0.95 * a)) }
                    else if !v.tag.is_empty() { c.text(&v.tag, r(8., at - 0.5, 32., ROW), 10.5, 600, wh(0.86 * a), Al::C) }
                    else if let Some(p) = &v.pic { let (pw, ph) = (p.w as f32, p.h as f32); let q = (18. / pw.max(ph)).min(1. / gl_s(pw)); let (pw, ph) = (pw * q, ph * q); c.sprite(p, r((24. - pw / 2.).round(), (at + (ROW - ph) / 2.).round(), pw, ph), 1., a) }
                    else if let Some(ch) = v.glyph { c.icon(ch, r(14., at, 20., ROW), 15., wh(0.86 * a)) }
                    let end = w - 18. - tick - if v.sub.is_some() { 18. } else { 0. };
                    if v.both() { c.icon('\u{E73E}', r(w - 36., at, 20., ROW), 12., wh(0.95 * a)) }
                    c.text(&v.text, r(x, at - 0.5, end - x - if v.hint.is_empty() { 0. } else { g.measure(&v.hint, 12., 400) + 14. }, ROW), 13.5, if v.bold { 600 } else { 400 }, wh(0.95 * a), Al::L);
                    if !v.hint.is_empty() { c.text(&v.hint, r(x, at - 0.5, end - x, ROW), 12., 400, wh(0.5 * a), Al::R) }
                    if v.sub.is_some() { c.icon('\u{E76C}', r(w - 30., at, 14., ROW), 10., wh(0.6 * a)) }
                }
            });
            if more { let n = (h - 20.) * h / tall; c.fill(r(w - 5., 10. + (h - 20. - n) * *off / (tall - h), 2.5, n), 1.25, wh(0.3)) }
        });
    }
    fn at(&self, p: POINT) -> Option<Option<usize>> {
        let b = self.gl.rect();
        if p.x < b.left || p.x >= b.right || p.y < b.top || p.y >= b.bottom { return None }
        let mut y = (p.y - b.top) as f32 / self.gl.s + self.y - PAD;
        if y < 0. { return Some(None) }
        for (i, v) in self.rows.iter().enumerate() { let h = step(v); if y < h { return Some((!v.gap).then_some(i)) } y -= h }
        Some(None)
    }
    fn see(&mut self, i: usize) {
        let y: f32 = self.rows[..i].iter().map(step).sum();
        self.to = self.to.max(y + ROW + PAD * 2. - self.gl.h).min(y).clamp(0., self.end());
    }
    fn close(self, g: &Gfx) { bury(g, self.gl, self.sh) }
}
/// Se stinge incet, apoi dispare; fereastra ei cheama `gone` la ceasul 9.
pub fn bury(g: &Gfx, gl: Glass, sh: Shade) {
    unsafe {
        let h = gl.hwnd;
        let _ = gl.pop(g, false, 110, (0.5, 0.));
        let _ = ShowWindow(sh.hwnd, SW_HIDE);
        // cat se stinge nu mai primeste clicuri
        SetWindowLongPtrW(h, GWL_EXSTYLE, GetWindowLongPtrW(h, GWL_EXSTYLE) | (WS_EX_TRANSPARENT | WS_EX_LAYERED).0 as isize);
        GHOSTS.with_borrow_mut(|v| v.push((gl, sh)));
        SetTimer(Some(h), 9, 130, None);
    }
}
unsafe fn lay((gl, sh): (Glass, Shade)) { let (h, s) = (gl.hwnd, sh.hwnd); drop(gl); drop(sh); let _ = DestroyWindow(s); let _ = DestroyWindow(h); }
/// La iesire nu mai asteptam sa se stinga: una cu un clip in ea tine procesul agatat in Windows zeci de secunde.
pub fn gone_all() { for g in GHOSTS.with_borrow_mut(std::mem::take) { unsafe { lay(g) } } }
pub fn gone(h: HWND) {
    unsafe {
        let _ = KillTimer(Some(h), 9);
        let g = GHOSTS.with_borrow_mut(|v| v.iter().position(|x| x.0.hwnd == h).map(|i| v.remove(i)));
        if let Some(g) = g { lay(g) }
    }
}
/// Iconitele mici raman la marimea lor, cele mari se micsoreaza.
fn gl_s(w: f32) -> f32 { if w <= 18. { 1. } else { w / 18. } }

unsafe extern "system" fn proc(h: HWND, m: u32, w: WPARAM, l: LPARAM) -> LRESULT {
    match m {
        WM_MOUSEACTIVATE => return LRESULT(MA_NOACTIVATE as isize),
        WM_ERASEBKGND => return LRESULT(1),
        WM_PAINT => { let _ = ValidateRect(Some(h), None); return LRESULT(0) }
        WM_TIMER if w.0 == 9 => { gone(h); return LRESULT(0) }
        _ => {}
    }
    DefWindowProcW(h, m, w, l)
}

/// Meniu simplu. Intoarce locul randului ales, cu tot cu separatoare.
pub fn pick(g: &Gfx, own: HWND, items: Vec<Row>, up: bool) -> Option<usize> { pick_way(g, own, items, if up { Way::Up } else { Way::Free }, None) }
/// `at`: locul de langa care creste; altfel, langa mouse.
pub fn pick_way(g: &Gfx, own: HWND, items: Vec<Row>, way: Way, at: Option<POINT>) -> Option<usize> {
    let v = items.into_iter().enumerate().map(|(id, r)| Row { id, ..r }).collect();
    unsafe { let _ = SetForegroundWindow(own); }
    let p = sys::cursor();
    let (x, y) = match way { Way::Up => (0, -10), Way::Down => (0, 10), Way::Left => (-10, 0), Way::Right => (10, 0), Way::Free => (0, 0) };
    run(&|f| f(g), Ask { own, at: at.unwrap_or(POINT { x: p.x + x, y: p.y + y }), way, late: None, sub: &|_| {} }, v)
}

pub fn run(g: G, a: Ask, mut rows: Vec<Row>) -> Option<usize> {
    #[cfg(feature = "probe")]
    {
        crate::log(&format!("MENIU {}", rows.iter().map(|r| r.text.to_string()).collect::<Vec<_>>().join("|")));
        crate::log(&format!("MENIU fara semn: {}", rows.iter().filter(|r| !r.gap && !r.faced()).map(|r| r.text.to_string()).collect::<Vec<_>>().join("|")));
    }
    unsafe {
        let mut late = None;
        let mut keep = 0.;
        if let Some((_, kind)) = a.late {
            // cand programele raspund repede, meniul apare din prima intreg
            // intr-un proces abia deschis nu au cum sa raspunda atat de repede, deci nu le asteptam
            let t = Instant::now();
            let most = Duration::from_millis(if crate::files::ops::COLD.load(SeqCst) { 20 } else { 140 });
            while IN.lock().unwrap().is_empty() && t.elapsed() < most { std::thread::sleep(Duration::from_millis(4)) }
            let first = { let mut q = IN.lock().unwrap(); if q.is_empty() { None } else { Some(q.remove(0).1) } };
            match first {
                Some(v) => if !v.is_empty() { if !rows.is_empty() { rows.push(gap()) } rows.extend(v) },
                None => {
                    late = Some(rows.len());
                    if !rows.is_empty() { rows.push(gap()) }
                    rows.push(Row { off: true, ..row(0, "Loading app options…", '\u{E712}', "") });
                    let own: f32 = rows.iter().map(step).sum();
                    keep = match TALL[kind].load(SeqCst) { 0 => own + 340., n => n as f32 };
                }
            }
        }
        if rows.is_empty() { return None }
        let mut pops: Vec<Pop> = vec![];
        let fg = GetForegroundWindow();
        g(&mut |g| match Pop::new(g, a.own, std::mem::take(&mut rows), a.at, a.at.x, a.way, keep, 0) { Ok(p) => pops.push(p), Err(e) => crate::log(&format!("meniu: {e}")) });
        if pops.is_empty() { return None }
        let root = pops[0].gl.hwnd;
        ROOT.store(root.0 as isize, SeqCst);
        if !IN.lock().unwrap().is_empty() { let _ = PostMessageW(Some(root), A_IN, WPARAM(0), LPARAM(0)); }
        let clicked = || [VK_LBUTTON, VK_RBUTTON, VK_MBUTTON].iter().fold(false, |a, v| GetAsyncKeyState(v.0 as i32) as u16 & 0x8001 != 0 || a);
        clicked();
        SetTimer(Some(root), 1, 30, None);
        // crestere: cand a inceput, de la ce marime si pana la care
        let mut grow: Option<(Instant, (f32, f32), (f32, f32))> = None;
        // ce submeniu asteptam, si daca l-am cerut din taste
        let mut wait: Option<(usize, usize, bool)> = None;
        let mut due: Option<(Instant, usize, Option<usize>)> = None;
        let mut last = sys::cursor();
        let mut then = Instant::now();
        let mut m = MSG::default();
        let mut again = None;
        let out = loop {
            let live = grow.is_some() || pops.iter().any(|p| p.y != p.to);
            if live {
                let dt = then.elapsed().as_secs_f32().min(0.05);
                then = Instant::now();
                g(&mut |g| {
                    if let Some((t, from, to)) = grow {
                        let k = (t.elapsed().as_secs_f32() / 0.17).min(1.);
                        let e = 1. - (1. - k).powi(3);
                        let p = &mut pops[0];
                        let _ = p.gl.stretch((from.0 + (to.0 - from.0) * e).round(), (from.1 + (to.1 - from.1) * e).round());
                        p.fade.1 = e;
                        p.put(); p.draw(g);
                        if k >= 1. { grow = None }
                    }
                    for p in &mut pops { if p.y != p.to { p.y += (p.to - p.y) * (1. - (-dt * 18.).exp()); if (p.y - p.to).abs() < 0.4 { p.y = p.to } p.draw(g) } }
                });
                if !PeekMessageW(&mut m, None, 0, 0, PM_REMOVE).as_bool() { let _ = DwmFlush(); continue }
            } else { then = Instant::now(); if !GetMessageW(&mut m, None, 0, 0).as_bool() { m.message = WM_QUIT } }
            let over = |pops: &[Pop], p: POINT| (0..pops.len()).rev().find_map(|i| pops[i].at(p).map(|r| (i, r)));
            // deschide submeniul randului sau alege randul
            let mut go: Option<(usize, usize, bool)> = None;
            let was: Vec<Option<usize>> = pops.iter().map(|p| p.hot).collect();
            match m.message {
                WM_QUIT => { PostQuitMessage(m.wParam.0 as i32); break None }
                A_IN if m.hwnd == root => {
                    let v = std::mem::take(&mut *IN.lock().unwrap());
                    for (key, v) in v {
                        if key == 0 {
                            // a doua oara se adauga doar la capat: ce e sub mouse ramane pe loc
                            let p = &mut pops[0];
                            let n = late.take().unwrap_or(p.rows.len());
                            if v.is_empty() && n == p.rows.len() { continue }
                            p.rows.truncate(n);
                            if !v.is_empty() { if n > 0 { p.rows.push(gap()) } p.rows.extend(v) }
                            if p.hot.is_some_and(|h| h >= n) { p.hot = None }
                            p.fade = (n, 0.);
                            g(&mut |g| { let (w, t) = size(g, &p.rows); p.tall = t; grow = Some((Instant::now(), (p.gl.w, p.gl.h), (w, t.min(p.max)))); });
                        } else if let Some((pi, ri, keys)) = wait.filter(|w| w.0 < pops.len() && pops[w.0].rows[w.1].sub.is_some_and(|s| s.0 == key)) {
                            wait = None;
                            if v.is_empty() { continue }
                            g(&mut |g| {
                                while pops.len() > pi + 1 { pops.pop().unwrap().close(g) }
                                let p = &mut pops[pi];
                                p.hot = Some(ri); p.draw(g);
                                let b = p.gl.rect();
                                let y: f32 = p.rows[..ri].iter().map(step).sum::<f32>() - p.y;
                                let d = (5. * p.gl.s) as i32;
                                match Pop::new(g, a.own, v.clone(), POINT { x: b.right - d, y: b.top + (y * p.gl.s) as i32 }, b.left + d, Way::Free, 0., ri) {
                                    Ok(mut c) => { if keys { c.hot = c.rows.iter().position(|r| !r.gap); c.draw(g) } pops.push(c) }
                                    Err(e) => crate::log(&format!("submeniu: {e}")),
                                }
                            });
                        }
                    }
                    continue;
                }
                WM_TIMER if m.hwnd == root && m.wParam.0 == 1 => {
                    if GetForegroundWindow() != fg { break None }
                    let p = sys::cursor();
                    // clic in alt program care nu ia focusul (dock-ul, de exemplu)
                    if clicked() && over(&pops, p).is_none() && GetWindowThreadProcessId(WindowFromPoint(p), None) != windows::Win32::System::Threading::GetCurrentThreadId() { break None }
                    if let Some((i, _)) = over(&pops, p) {
                        let q = &mut pops[i];
                        let b = q.gl.rect();
                        let e = (20. * q.gl.s) as i32;
                        if q.end() > 0. { if p.y < b.top + e { q.to = (q.to - 34.).max(0.) } else if p.y > b.bottom - e { q.to = (q.to + 34.).min(q.end()) } }
                    }
                    if let Some((t, pi, ri)) = due { if Instant::now() >= t {
                        due = None;
                        if pi + 1 < pops.len() && ri != Some(pops[pi + 1].from) { g(&mut |g| while pops.len() > pi + 1 { pops.pop().unwrap().close(g) }) }
                        if pi + 1 == pops.len() { if let Some(ri) = ri { if pops[pi].rows[ri].sub.is_some() { go = Some((pi, ri, false)) } } }
                    } }
                }
                WM_MOUSEMOVE | WM_NCMOUSEMOVE => {
                    if m.pt == last { continue }
                    last = m.pt;
                    match over(&pops, m.pt) {
                        Some((i, r)) => {
                            if pops[i].hot != r || i + 1 < pops.len() { due = Some((Instant::now() + Duration::from_millis(if i + 1 < pops.len() { 240 } else { 130 }), i, r)) }
                            pops[i].hot = r;
                            // drumul spre submeniu trece si peste alte randuri; randul lui ramane aprins
                            for j in 0..i { pops[j].hot = Some(pops[j + 1].from) }
                            if i + 1 < pops.len() && r.is_none() { pops[i].hot = Some(pops[i + 1].from) }
                        }
                        None => { due = None; let n = pops.len() - 1; pops[n].hot = None }
                    }
                }
                WM_LBUTTONDOWN | WM_RBUTTONDOWN | WM_MBUTTONDOWN | WM_LBUTTONDBLCLK | WM_RBUTTONDBLCLK | WM_NCLBUTTONDOWN | WM_NCRBUTTONDOWN | WM_NCLBUTTONDBLCLK | WM_NCMBUTTONDOWN | WM_XBUTTONDOWN =>
                    if over(&pops, m.pt).is_none() { again = Some(m); break None },
                WM_LBUTTONUP | WM_RBUTTONUP => if let Some((i, Some(r))) = over(&pops, m.pt) { go = Some((i, r, false)) },
                WM_MBUTTONUP | WM_NCLBUTTONUP | WM_NCRBUTTONUP | WM_KEYUP | WM_SYSKEYUP | WM_CHAR | WM_SYSCHAR | WM_DEADCHAR | WM_CONTEXTMENU => {}
                WM_MOUSEWHEEL => if let Some((i, _)) = over(&pops, m.pt) { let p = &mut pops[i]; p.to = (p.to - (m.wParam.0 >> 16) as i16 as f32 * 0.7).clamp(0., p.end()) },
                WM_KEYDOWN | WM_SYSKEYDOWN => {
                    due = None;
                    let n = pops.len() - 1;
                    let p = &mut pops[n];
                    let ok: Vec<usize> = (0..p.rows.len()).filter(|i| !p.rows[*i].gap).collect();
                    let at = p.hot.and_then(|h| ok.iter().position(|i| *i == h));
                    let to = |i: usize| ok.get(i).copied();
                    match VIRTUAL_KEY(m.wParam.0 as u16) {
                        VK_ESCAPE | VK_LEFT if n > 0 => { g(&mut |g| pops.pop().unwrap().close(g)); continue }
                        VK_ESCAPE | VK_MENU | VK_F10 | VK_APPS => break None,
                        VK_DOWN | VK_TAB => p.hot = to(at.map_or(0, |i| (i + 1) % ok.len())),
                        VK_UP => p.hot = to(at.map_or(ok.len() - 1, |i| (i + ok.len() - 1) % ok.len())),
                        VK_HOME => p.hot = to(0),
                        VK_END => p.hot = to(ok.len() - 1),
                        VK_RIGHT => if let Some(i) = p.hot.filter(|i| p.rows[*i].sub.is_some()) { go = Some((n, i, true)) },
                        VK_RETURN | VK_SPACE => if let Some(i) = p.hot { go = Some((n, i, true)) },
                        k => if let Some(c) = char::from_u32(MapVirtualKeyW(k.0 as u32, MAPVK_VK_TO_CHAR) & 0xFFFF).filter(|c| c.is_alphanumeric()) {
                            let c = c.to_lowercase().next().unwrap();
                            let from = at.map_or(0, |i| i + 1);
                            if let Some(i) = (0..ok.len()).map(|i| ok[(i + from) % ok.len()]).find(|i| p.rows[*i].text.to_lowercase().starts_with(c)) { p.hot = Some(i) }
                        },
                    }
                    if let Some(h) = pops[n].hot { pops[n].see(h) }
                }
                _ => { let _ = TranslateMessage(&m); DispatchMessageW(&m); if !IsWindow(Some(a.own)).as_bool() { break None } continue }
            }
            if let Some((pi, ri, keys)) = go {
                let v = &pops[pi].rows[ri];
                if let Some(s) = v.sub { if !v.off && (pi + 1 == pops.len() || pops[pi + 1].from != ri) { wait = Some((pi, ri, keys)); (a.sub)(s) } }
                else if !v.off { break Some(v.id) }
            }
            if pops.iter().zip(&was).any(|(p, w)| p.hot != *w) { g(&mut |g| for (i, p) in pops.iter_mut().enumerate() { if was.get(i).is_some_and(|w| *w != p.hot) { p.draw(g) } }) }
        };
        ROOT.store(0, SeqCst);
        let _ = KillTimer(Some(root), 1);
        if let (Some((_, kind)), None) = (a.late, late) { TALL[kind].store(pops[0].tall as u32, SeqCst) }
        g(&mut |g| while let Some(p) = pops.pop() { p.close(g) });
        // clicul dat in alta parte a ferestrei noastre isi face treaba
        if let Some(m) = again { DispatchMessageW(&m); }
        out
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    #[test] fn rows_from_others_get_an_icon() {
        // numele comenzii e mai tare decat textul, in orice limba
        assert_eq!(sign("openas", "Deschidere cu"), Some('\u{E7AC}'));
        assert_eq!(sign("PreviousVersions", "ceva"), Some('\u{E81C}'));
        assert_eq!(sign("", "Open with"), Some('\u{E7AC}'));
        assert_eq!(sign("", "Open in Terminal"), Some('\u{E756}'));
        assert_eq!(sign("", "Add to \"poze.rar\""), Some('\u{F012}'));
        assert_eq!(sign("", "Scan with Microsoft Defender..."), Some('\u{EA18}'));
        assert_eq!(sign("", "Unpin from taskbar"), Some('\u{E77A}'));
        // doar de la inceputul unui cuvant
        assert_eq!(sign("", "Preview"), None);
        assert_eq!(sign("", "Renew"), None);
        let v = |s: &[&str]| s.iter().map(|t| Row { glyph: sign("", t), text: t.to_string(), ..Default::default() }).collect::<Vec<_>>();
        let g = |v: Vec<Row>| v.iter().map(|r| r.glyph).collect::<Vec<_>>();
        assert_eq!(g(signed(v(&["Ceva", "Edit"]), false)), [Some('\u{ECAA}'), Some('\u{E70F}')]);
        assert_eq!(g(signed(v(&["Ceva", "Altceva"]), false)), [None, None]);
        assert_eq!(g(signed(v(&["Ceva"]), true)), [Some('\u{ECAA}')]);
    }
    #[test] fn a_tick_never_hides_the_icon() {
        let on = |r: Row| Row { on: true, ..r };
        assert!(on(it("a", '\u{E713}')).both() && !on(it("a", ' ')).both() && !it("a", '\u{E713}').both());
        assert_eq!((ticks(&[it("a", 'x')]), ticks(&[it("a", 'x'), on(it("b", 'x'))]), ticks(&[on(it("b", ' '))])), (0., 24., 0.));
        // separatoarele raman la locul lor in numaratoare
        assert_eq!(list(&[("Open", 0, 'x'), ("", 9, ' '), ("Copy", 2, 'y')]).iter().map(|r| r.gap).collect::<Vec<_>>(), [false, true, false]);
    }
}
