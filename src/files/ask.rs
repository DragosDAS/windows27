//! Ferestrele noastre pentru operatiile cu fisiere, in locul celor vechi din Explorer: intrebarea cand numele exista
//! deja, stersul definitiv, ce n-a mers, si cartonasul cu progresul. Stau pe firul ferestrei de fisiere si o urmeaza.
use super::view::{bytes, when};
use super::work::Live;
use super::*;
use std::sync::mpsc::Sender;
use std::sync::Arc;
use std::time::{Duration, Instant};

#[derive(Clone, Copy, PartialEq, Debug)]
pub enum Pick { Stop, Skip, Both, Over }
pub struct Reply { pub pick: Pick, pub all: bool }
/// Un fisier asa cum il arata o intrebare. `shot`: poza e din el, nu iconita tipului.
pub struct Face { pub path: PathBuf, pub name: String, pub dir: bool, pub size: u64, pub time: u64, pub pic: Option<Pix>, pub shot: bool }
impl Face {
    pub fn of(p: &Path) -> Face {
        use std::os::windows::fs::MetadataExt;
        let m = std::fs::metadata(p).ok();
        let (pic, shot) = load::face(p, 128);
        Face { path: p.into(), name: work::name(p), dir: p.is_dir(), size: m.as_ref().map_or(0, |m| m.len()), time: m.map_or(0, |m| load::local(m.last_write_time())), pic, shot }
    }
}
pub enum Quiz {
    /// `i` din `n`; `twins`: amandoua sunt fisiere, deci unul il poate inlocui pe celalalt; `bin`: cel vechi ajunge in Cos
    Clash { new: Face, old: Face, at: String, i: usize, n: usize, twins: bool, bin: bool },
    Kill { face: Option<Face>, n: usize, why: Option<&'static str> },
    Empty { n: usize, size: u64 },
    /// `to`: unde se intoarce, cand e acelasi loc pentru toate
    Back { face: Option<Face>, n: usize, to: Option<String> },
    Fail { verb: &'static str, list: Vec<(String, String)>, n: usize, admin: bool },
}
struct Btn { pick: Pick, text: &'static str, look: u8 }
const PLAIN: u8 = 0;
const MAIN: u8 = 1;
const RED: u8 = 2;
impl Quiz {
    fn buttons(&self, all: bool) -> Vec<Btn> {
        let b = |pick, text, look| Btn { pick, text, look };
        match self {
            Quiz::Clash { twins: true, .. } => vec![b(Pick::Skip, if all { "Skip all" } else { "Skip" }, PLAIN), b(Pick::Both, "Keep both", PLAIN), b(Pick::Over, if all { "Replace all" } else { "Replace" }, MAIN)],
            Quiz::Clash { .. } => vec![b(Pick::Skip, if all { "Skip all" } else { "Skip" }, PLAIN), b(Pick::Both, "Keep both", MAIN)],
            Quiz::Kill { .. } => vec![b(Pick::Stop, "Cancel", PLAIN), b(Pick::Over, "Delete", RED)],
            Quiz::Empty { .. } => vec![b(Pick::Stop, "Cancel", PLAIN), b(Pick::Over, "Empty", RED)],
            Quiz::Back { .. } => vec![b(Pick::Stop, "Cancel", PLAIN), b(Pick::Over, "Restore", MAIN)],
            Quiz::Fail { admin, .. } => vec![b(Pick::Skip, "Skip", PLAIN), b(Pick::Over, if *admin { "Continue as administrator" } else { "Try again" }, MAIN)],
        }
    }
    /// Ce inseamna Esc.
    fn esc(&self) -> Pick { if matches!(self, Quiz::Fail { .. }) { Pick::Skip } else { Pick::Stop } }
    fn many(&self) -> bool { matches!(self, Quiz::Clash { n, .. } if *n > 1) }
    /// Mai vin altele dupa asta, deci se poate raspunde o data pentru toate.
    fn more(&self) -> bool { matches!(self, Quiz::Clash { i, n, .. } if i + 1 < *n) }
    fn size(&self) -> (f32, f32) {
        match self {
            Quiz::Clash { .. } => (548., if self.many() { 300. } else { 262. }),
            Quiz::Kill { .. } | Quiz::Empty { .. } | Quiz::Back { .. } => (430., 176.),
            Quiz::Fail { list, n, .. } => (470., 64. + 12. + list.len() as f32 * 48. + 4. + if *n > list.len() { 26. } else { 0. } + 18. + 38. + 22.),
        }
    }
}

const QUIT: usize = 20;
const TICK: usize = 21;
const SEE: usize = 30;
const RAD: f32 = 22.;
const A_FRONT: u32 = WM_APP + 1;
const A_BACK: u32 = WM_APP + 2;

pub struct Dlg { gl: Glass, sh: Shade, q: Quiz, tx: Option<Sender<Reply>>, all: bool, focus: usize, keys: bool, down: Option<Act>, wait: Option<Instant>, off: (i32, i32), k: f32 }
/// O operatie in curs, cu ce arata cartonasul despre ea.
pub struct Task { live: Arc<Live>, calm: Instant, shown: Option<Instant>, seen: f32, turn: u64, past: VecDeque<(Instant, u64)>, text: (String, String), told: Option<Instant> }
pub struct Card { gl: Glass, sh: Shade, down: Option<Act> }
const CARD_W: f32 = 352.;
const TASK_H: f32 = 78.;
/// Ce dureaza mai putin de atat nu mai arata nimic.
const SOON: Duration = Duration::from_millis(400);

/// Taie mijlocul unui nume lung; capatul spune ce fel de fisier e.
pub fn short(g: &Gfx, s: &str, size: f32, weight: u32, max: f32) -> String {
    if g.measure(s, size, weight) <= max { return s.into() }
    let c: Vec<char> = s.chars().collect();
    let cut = |n: usize| { let t = (n * 2 / 5).min(14); format!("{}…{}", c[..n - t].iter().collect::<String>().trim_end(), c[c.len() - t..].iter().collect::<String>().trim_start()) };
    let (mut a, mut b) = (1, c.len());
    while a < b { let m = (a + b).div_ceil(2); if g.measure(&cut(m), size, weight) <= max { a = m } else { b = m - 1 } }
    cut(a)
}
fn left(s: f64) -> String {
    let s = s.ceil() as u64;
    if s < 60 { format!("{} s left", s.max(1)) } else if s < 3600 { format!("{} min left", s.div_ceil(60)) } else { format!("{} h {} min left", s / 3600, s / 60 % 60) }
}
const fn w(a: f32) -> Col { rgb(0xffffff, a) }
const INK: Col = w(0.95);
const FAINT: Col = w(0.64);

unsafe extern "system" fn proc(h: HWND, m: u32, wp: WPARAM, l: LPARAM) -> LRESULT {
    match m {
        WM_ERASEBKGND => return LRESULT(1),
        WM_PAINT => { let _ = ValidateRect(Some(h), None); return LRESULT(0) }
        WM_MOUSEACTIVATE if GetWindowLongPtrW(h, GWL_EXSTYLE) as u32 & WS_EX_NOACTIVATE.0 != 0 => return LRESULT(MA_NOACTIVATE as isize),
        WM_TIMER if wp.0 == 9 => { menu::gone(h); return LRESULT(0) }
        // focusul se muta cu starea ferestrei libera, ca fereastra de fisiere sa afle si ea
        A_FRONT => {
            let (mut a, mut b) = (0, 0);
            GetWindowThreadProcessId(GetForegroundWindow(), Some(&mut a)); GetWindowThreadProcessId(h, Some(&mut b));
            if a == b || wp.0 != 0 { sys::front(h) }
            return LRESULT(0);
        }
        A_BACK => { if GetForegroundWindow() == h { if let Ok(o) = GetWindow(h, GW_OWNER) { if IsWindowVisible(o).as_bool() { let _ = SetForegroundWindow(o); } } } return LRESULT(0) }
        WM_NCLBUTTONDBLCLK | WM_NCRBUTTONDOWN | WM_NCRBUTTONUP => return LRESULT(0),
        _ => {}
    }
    match with(|f| f.small(h, m, wp, l)) { Some(Some(r)) => r, _ => DefWindowProcW(h, m, wp, l) }
}
/// O fereastra mica de sticla legata de cea de fisiere. Nu e „deasupra tuturor”: sta doar peste a ei.
pub fn pane(g: &Gfx, own: HWND, (x, y): (i32, i32), (w, h): (f32, f32), s: f32, rad: f32, quiet: bool) -> Result<(Glass, Shade)> {
    unsafe {
        static ONCE: std::sync::Once = std::sync::Once::new();
        let me: HINSTANCE = GetModuleHandleW(None)?.into();
        ONCE.call_once(|| { RegisterClassW(&WNDCLASSW { lpfnWndProc: Some(proc), hInstance: me, lpszClassName: w!("AburIntrebare"), hCursor: LoadCursorW(None, IDC_ARROW).unwrap_or_default(), ..Default::default() }); });
        let ex = WS_EX_NOREDIRECTIONBITMAP | WS_EX_TOOLWINDOW;
        let hw = CreateWindowExW(if quiet { ex | WS_EX_NOACTIVATE } else { ex }, w!("AburIntrebare"), w!("Files"), WS_POPUP, x, y, (w * s).ceil() as i32, (h * s).ceil() as i32, Some(own), None, Some(me), None)?;
        let (no, none) = (DWMWCP_DONOTROUND, 0xFFFF_FFFEu32);
        let _ = DwmSetWindowAttribute(hw, DWMWA_WINDOW_CORNER_PREFERENCE, &no as *const _ as _, 4);
        let _ = DwmSetWindowAttribute(hw, DWMWA_BORDER_COLOR, &none as *const _ as _, 4);
        let sh = CreateWindowExW(ex | WS_EX_LAYERED | WS_EX_TRANSPARENT | WS_EX_NOACTIVATE, w!("AburUmbra"), w!(""), WS_POPUP, 0, 0, 1, 1, Some(own), None, Some(me), None)?;
        let sh = Shade::new(g, sh, s, rad, 0.6)?;
        let mut gl = Glass::new(g, hw, w, h, s, rad)?;
        gl.veil = 0.66;
        gl.set_blur(sys::transparency());
        Ok((gl, sh))
    }
}

fn thumb(c: &Ctx, f: &Face, a: R) {
    match &f.pic {
        Some(p) if f.shot => { c.cover(p, a, 10., 1.); c.line(a.inset(0.5), 9.5, 1., w(0.12)) }
        Some(p) => { let d = (a.w - 48.) / 2.; c.cover(p, a.inset(d), 0., 1.) }
        None => c.icon(if f.dir { '\u{E8B7}' } else { '\u{E8A5}' }, a, 30., w(0.8)),
    }
}
/// Intrebarile cu doua raspunsuri arata la fel: ce e, ce se intampla, de ce sa te gandesti.
fn plea(c: &Ctx, f: Option<&Face>, ch: char, tint: Col, tw: f32, [t, a, b]: [&str; 3]) {
    let q = r(24., 26., 56., 56.);
    if let Some(f) = f { thumb(c, f, q) } else { c.fill(q, 28., Col { a: 0.16, ..tint }); c.icon(ch, q, 22., tint) }
    c.text(t, r(98., 23., tw, 26.), 17., 600, INK, Al::L);
    c.text(a, r(98., 51., tw, 20.), 13.5, 400, w(0.88), Al::L);
    c.text(b, r(98., 73., tw, 20.), 12.5, 400, FAINT, Al::L);
}
impl Dlg {
    fn left_cancel(&self) -> bool { matches!(self.q, Quiz::Clash { .. }) }
    fn draw(&mut self, g: &Gfx) {
        let cancel = self.left_cancel();
        let Dlg { gl, q, all, focus, keys, wait, k, .. } = self;
        let q = &*q;
        let (wd, h) = (gl.w, gl.h);
        let (btns, n) = { let b = q.buttons(*all); let n = b.len(); (b, n) };
        let ring = |c: &Ctx, a: R, i: usize, rad: f32| if *keys && *focus == i { c.line(a.inset(-3.), rad + 3., 1.5, Col { a: 0.9, ..lit() }) };
        gl.draw(g, |c| {
            c.ghost(r(0., 0., wd, h), *k, || match q {
                Quiz::Clash { new, old, at, i, n: of, twins, bin } => {
                    let max = wd - 48. - g.measure("“” is already in ", 17., 600) - g.measure(&short(g, at, 17., 600, 150.), 17., 600);
                    c.text(&format!("“{}” is already in {}", short(g, &new.name, 17., 600, max), short(g, at, 17., 600, 150.)), r(24., 22., wd - 48., 26.), 17., 600, INK, Al::L);
                    let twin = *twins && new.size == old.size && new.time.abs_diff(old.time) <= 20_000_000;
                    let s = if !*twins { if old.dir { "There's a folder with this name." } else { "There's a file with this name." }.to_string() } else if twin { "They have the same size and date, so they're probably the same.".into() } else if *bin { "Which one do you want? The replaced one goes to the Recycle Bin.".into() } else { "Which one do you want? The replaced one is gone for good.".into() };
                    c.text(&if *of > 1 { format!("{} of {of}  ·  {s}", *i + 1) } else { s }, r(24., 49., wd - 48., 20.), 13., 400, FAINT, Al::L);
                    let cw = (wd - 48. - 12.) / 2.;
                    for (j, (f, o)) in [(new, old), (old, new)].into_iter().enumerate() {
                        let a = r(24. + j as f32 * (cw + 12.), 84., cw, 92.);
                        let hot = c.hit(a, Act::Row(SEE + j));
                        c.fill(a, 16., w(if hot { 0.11 } else { 0.065 })); c.line(a.inset(0.5), 15.5, 1., w(0.09));
                        thumb(c, f, r(a.x + 14., a.y + 14., 64., 64.));
                        let (x, tw) = (a.x + 92., a.w - 92. - 12.);
                        c.text(if j > 0 { "Already here" } else if bin::inside(&f.path) { "From the Bin" } else { "New" }, r(x, a.y + 13., tw, 18.), 12., 600, FAINT, Al::L);
                        let late = f.time > o.time + 20_000_000 && o.time > 0;
                        let tag = match (*twins && late, *twins && f.size > o.size) { (true, true) => "newer, larger", (true, _) => "newer", (_, true) => "larger", _ => "" };
                        if !tag.is_empty() { c.text(tag, r(x, a.y + 13., tw, 18.), 12., 600, acc(), Al::R) }
                        c.text(&if f.dir { "Folder".into() } else { bytes(f.size) }, r(x, a.y + 33., tw, 22.), 15., 600, INK, Al::L);
                        c.text(&when(f.time), r(x, a.y + 57., tw, 18.), 12., 400, FAINT, Al::L);
                    }
                    if q.more() {
                        let a = r(24., 192., 20., 20.);
                        let t = if *of - *i - 1 == 1 { "Do the same for the other one".to_string() } else { format!("Do the same for the other {}", *of - *i - 1) };
                        let hot = c.hit(r(18., 186., 40. + g.measure(&t, 13., 400), 32.), Act::Row(TICK));
                        if *all { c.fill(a, 6., acc()); c.icon('\u{E73E}', a, 12., rgb(0x0d1a2b, 1.)) } else { c.fill(a, 6., w(if hot { 0.16 } else { 0.08 })); c.line(a.inset(0.5), 5.5, 1., w(0.3)) }
                        ring(c, a, n + 1, 6.);
                        c.text(&t, r(54., 191., wd - 78., 22.), 13., 400, w(0.9), Al::L);
                    }
                }
                Quiz::Kill { face, n: of, why } => {
                    let tw = wd - 98. - 24.;
                    let t = match face { Some(f) if f.dir => "Delete this folder forever?".to_string(), Some(_) => "Delete this file forever?".into(), None => format!("Delete {of} items forever?") };
                    let (a, b) = match face { Some(f) => (short(g, &f.name, 13.5, 400, tw), why.map_or("You can't undo this.".into(), |y| format!("{y} You can't undo this."))), None => (why.unwrap_or("They won't go to the Recycle Bin.").into(), "You can't undo this.".into()) };
                    plea(c, face.as_ref(), '\u{E74D}', rgb(0xffb0a6, 1.), tw, [&t, &a, &b]);
                }
                Quiz::Empty { n, size } => plea(c, None, '\u{E74D}', rgb(0xffb0a6, 1.), wd - 122., ["Empty the Recycle Bin?", &format!("{} will be deleted forever{}.", view::many(*n), if *size > 0 { format!(", {}", bytes(*size)) } else { String::new() }), "You can't undo this."]),
                Quiz::Back { face, n, to } => {
                    let t = match face { Some(f) if f.dir => "Restore this folder?".to_string(), Some(_) => "Restore this file?".into(), None => format!("Restore {n} items?") };
                    let to = match (to, face) { (Some(d), Some(_)) => format!("It goes back to {d}."), (Some(d), None) => format!("They go back to {d}."), _ => "They go back where they were.".into() };
                    let (a, b) = match face { Some(f) => (short(g, &f.name, 13.5, 400, wd - 122.), to), None => (to, String::new()) };
                    plea(c, face.as_ref(), '\u{E7A7}', acc(), wd - 122., [&t, &a, &b]);
                }
                Quiz::Fail { verb, list, n: of, .. } => {
                    c.text(&if *of == 1 { format!("This wasn't {verb}") } else { format!("{of} items weren't {verb}") }, r(24., 22., wd - 48., 26.), 17., 600, INK, Al::L);
                    let a = r(24., 64., wd - 48., list.len() as f32 * 48. + 12.);
                    c.fill(a, 16., w(0.065)); c.line(a.inset(0.5), 15.5, 1., w(0.09));
                    for (i, (name, why)) in list.iter().enumerate() {
                        let y = a.y + 6. + i as f32 * 48.;
                        if i > 0 { c.fill(r(a.x + 16., y - 0.5, a.w - 32., 1.), 0., w(0.07)) }
                        c.text(&short(g, name, 13.5, 600, a.w - 32.), r(a.x + 16., y + 5., a.w - 32., 20.), 13.5, 600, INK, Al::L);
                        c.text(why, r(a.x + 16., y + 24., a.w - 32., 18.), 12.5, 400, FAINT, Al::L);
                    }
                    if *of > list.len() { c.text(&format!("and {} more", *of - list.len()), r(40., a.y + a.h + 6., wd - 80., 20.), 12.5, 400, FAINT, Al::L) }
                }
            });
            let y = h - 22. - 38.;
            let mut x = wd - 24.;
            let dim = if wait.is_some() { 0.55 } else { 1. };
            for (i, b) in btns.iter().enumerate().rev() {
                let bw = (g.measure(b.text, 13.5, 600) + 36.).max(96.);
                x -= bw;
                let a = r(x, y, bw, 38.);
                let hot = c.hit(a, Act::Row(i)) && wait.is_none();
                match b.look {
                    MAIN => { c.fill(a, 12., if hot { Col { a: dim, ..lit() } } else { Col { a: dim, ..acc() } }); c.text(b.text, r(a.x, a.y - 0.5, a.w, a.h), 13.5, 600, rgb(0x0d1a2b, 1.), Al::C) }
                    RED => { c.fill(a, 12., if hot { rgb(0xffb5ab, dim) } else { rgb(0xff9a8e, dim) }); c.text(b.text, r(a.x, a.y - 0.5, a.w, a.h), 13.5, 600, rgb(0x2b0d09, 1.), Al::C) }
                    _ => { c.fill(a, 12., w(if hot { 0.17 } else { 0.1 })); c.line(a.inset(0.5), 11.5, 1., w(0.08)); c.text(b.text, r(a.x, a.y - 0.5, a.w, a.h), 13.5, 600, w(0.95 * dim), Al::C) }
                }
                ring(c, a, i, 12.);
                x -= 9.;
            }
            if cancel {
                let a = r(14., y, g.measure("Cancel", 13.5, 400) + 22., 38.);
                let hot = c.hit(a, Act::Row(QUIT));
                if hot { c.fill(a, 12., w(0.09)) }
                c.text("Cancel", r(a.x, a.y - 0.5, a.w, a.h), 13.5, 400, w(if hot { 0.95 } else { 0.7 }), Al::C);
                ring(c, a, n, 12.);
            }
        });
    }
    /// Locurile prin care trece Tab, in ordine.
    fn stops(&self) -> usize { self.q.buttons(self.all).len() + self.left_cancel() as usize + self.q.more() as usize }
}

impl Files {
    fn mid(&self, (wd, h): (f32, f32), off: (i32, i32)) -> (i32, i32) {
        unsafe {
            let (mut a, s) = (RECT::default(), self.gl.s);
            let _ = GetWindowRect(self.h, &mut a);
            let (pw, ph) = ((wd * s).ceil() as i32, (h * s).ceil() as i32);
            let mut i = MONITORINFO { cbSize: size_of::<MONITORINFO>() as u32, ..Default::default() };
            let _ = GetMonitorInfoW(MonitorFromRect(&a, MONITOR_DEFAULTTONEAREST), &mut i);
            let b = i.rcWork;
            (((a.left + a.right - pw) / 2 + off.0).clamp(b.left, (b.right - pw).max(b.left)), ((a.top + a.bottom - ph) / 2 + off.1).clamp(b.top, (b.bottom - ph).max(b.top)))
        }
    }
    fn nook(&self, n: usize) -> (i32, i32) {
        unsafe {
            let (mut a, s) = (RECT::default(), self.gl.s);
            let _ = GetWindowRect(self.h, &mut a);
            (a.right - ((CARD_W + 24.) * s) as i32, a.bottom - ((n as f32 * TASK_H + 8. + 24.) * s) as i32)
        }
    }
    /// Fereastra de fisiere s-a miscat: ale ei vin dupa ea.
    pub fn small_follow(&mut self) {
        if self.quit { return }
        if let Some(d) = &self.dlg { let (x, y) = self.mid((d.gl.w, d.gl.h), d.off); d.gl.place(x, y, HWND_TOP); d.sh.fit(d.gl.hwnd) }
        if let Some(c) = &self.card { let (x, y) = self.nook(self.tasks.iter().filter(|t| t.shown.is_some()).count().max(1)); c.gl.place(x, y, HWND_TOP); c.sh.fit(c.gl.hwnd) }
    }
    /// Alt monitor, alta scara: se refac la marimea noua.
    pub fn small_scale(&mut self) {
        if let Some(c) = self.card.take() { menu::bury(&self.g, c.gl, c.sh); self.card_fit() }
        if let Some(mut d) = self.dlg.take() {
            let at = self.mid(d.q.size(), d.off);
            if let Ok((gl, sh)) = pane(&self.g, self.h, at, d.q.size(), self.gl.s, RAD, false) { let (a, b) = (std::mem::replace(&mut d.gl, gl), std::mem::replace(&mut d.sh, sh)); menu::bury(&self.g, a, b); d.draw(&self.g); self.dlg = Some(d); self.dlg_show(false) }
        }
    }

    // ---------- intrebarea ----------
    pub fn quiz(&mut self, q: Quiz, tx: Sender<Reply>) {
        match &mut self.dlg {
            // urmatoarea din aceeasi serie intra in fereastra deja deschisa
            Some(d) if d.wait.is_some() && matches!(q, Quiz::Clash { i, .. } if i > 0) => {
                d.q = q; d.tx = Some(tx); d.wait = None; d.all = false; d.k = 0.;
                if !d.keys { d.focus = d.q.buttons(false).len() - 1 }
                d.gl.hover = None;
                d.draw(&self.g);
                self.beat();
                self.small_hover();
            }
            Some(_) => self.line.push_back((q, tx)),
            None => {
                let z = q.size();
                let at = self.mid(z, (0, 0));
                match pane(&self.g, self.h, at, z, self.gl.s, RAD, false) {
                    Ok((gl, sh)) => {
                        let focus = q.buttons(false).len() - 1;
                        let mut d = Dlg { gl, sh, q, tx: Some(tx), all: false, focus, keys: false, down: None, wait: None, off: (0, 0), k: 1. };
                        d.draw(&self.g);
                        self.dlg = Some(d);
                        self.dlg_show(true);
                    }
                    Err(e) => { crate::log(&format!("intrebare: {e}")); let _ = tx.send(Reply { pick: Pick::Stop, all: false }); }
                }
            }
        }
    }
    fn dlg_show(&self, new: bool) {
        let Some(d) = &self.dlg else { return };
        d.sh.fit(d.gl.hwnd);
        if new { let _ = d.gl.pop(&self.g, true, 210, (0.5, 0.5)); }
        d.gl.show(true);
        d.sh.show(&self.g, true);
        // o intrebare venita imediat dupa comanda ia focusul; una venita mai tarziu, doar daca esti tot la noi
        let fresh = self.tasks.iter().any(|t| t.live.asks.load(SeqCst) && t.live.born.elapsed() < Duration::from_millis(1500));
        unsafe { let _ = PostMessageW(Some(d.gl.hwnd), A_FRONT, WPARAM(fresh as usize), LPARAM(0)); }
    }
    pub fn dlg_answer(&mut self, p: Pick) {
        let Some(d) = &mut self.dlg else { return };
        let more = d.q.more() && p != Pick::Stop && !d.all;
        #[cfg(feature = "probe")]
        crate::log(&format!("raspuns {p:?} toate={} mai sunt={more}", d.all));
        if let Some(tx) = d.tx.take() { let _ = tx.send(Reply { pick: p, all: d.all }); } else if p != Pick::Stop { return }
        if more { d.wait = Some(Instant::now()); d.draw(&self.g); return }
        self.dlg_shut();
    }
    fn dlg_shut(&mut self) {
        if let Some(d) = self.dlg.take() {
            unsafe { let _ = PostMessageW(Some(d.gl.hwnd), A_BACK, WPARAM(0), LPARAM(0)); }
            menu::bury(&self.g, d.gl, d.sh);
        }
        if let Some((q, tx)) = self.line.pop_front() { self.quiz(q, tx) }
    }
    fn dlg_go(&mut self, i: usize) {
        let Some(d) = &mut self.dlg else { return };
        if d.wait.is_some() && i != QUIT { return }
        match i {
            QUIT => { let p = d.q.esc(); self.dlg_answer(p) }
            TICK => { d.all = !d.all; d.draw(&self.g) }
            i if i >= SEE => {
                // clic pe un card: il deschide, ca sa vezi care e care
                let p = if let Quiz::Clash { new, old, .. } = &d.q { if i == SEE { new.path.clone() } else { old.path.clone() } } else { return };
                if p.is_dir() { let _ = sys::me(&["--fisiere".into(), arg(&p)]).spawn(); } else { run_file(self.h, p) }
            }
            i => if let Some(b) = d.q.buttons(d.all).get(i) { let p = b.pick; self.dlg_answer(p) },
        }
    }
    fn dlg_key(&mut self, k: VIRTUAL_KEY) {
        let Some(d) = &mut self.dlg else { return };
        let (n, all) = (d.q.buttons(d.all).len(), d.stops());
        let shift = unsafe { GetKeyState(VK_SHIFT.0 as i32) } < 0;
        let real = |i: usize| if i < n { i } else if i == n && matches!(d.q, Quiz::Clash { .. }) { QUIT } else { TICK };
        let go = match k {
            VK_ESCAPE => Some(QUIT),
            VK_TAB => { d.focus = if shift { (d.focus + 1) % all } else { (d.focus + all - 1) % all }; d.keys = true; None }
            VK_LEFT | VK_UP => { d.focus = (d.focus + all - 1) % all; d.keys = true; None }
            VK_RIGHT | VK_DOWN => { d.focus = (d.focus + 1) % all; d.keys = true; None }
            VK_RETURN | VK_SPACE => Some(real(d.focus)),
            k => {
                // litera cu care incepe butonul
                let c = char::from_u32(k.0 as u32).unwrap_or(' ');
                if c == 'A' && d.q.more() { Some(TICK) } else { d.q.buttons(d.all).iter().position(|b| b.text.starts_with(c)) }
            }
        };
        match go { Some(i) => self.dlg_go(i), None => d.draw(&self.g) }
    }

    // ---------- mesajele ferestrelor mici ----------
    fn small(&mut self, h: HWND, m: u32, wp: WPARAM, l: LPARAM) -> Option<LRESULT> {
        if self.peek.as_ref().is_some_and(|k| k.gl.hwnd == h) { return self.peek_msg(h, m, wp, l) }
        let ok = Some(LRESULT(0));
        let dlg = self.dlg.as_ref().is_some_and(|d| d.gl.hwnd == h);
        if !dlg && self.card.as_ref().is_none_or(|c| c.gl.hwnd != h) { return None }
        let p = { let gl = if dlg { &self.dlg.as_ref()?.gl } else { &self.card.as_ref()?.gl }; gl.pt(l.0) };
        unsafe {
            match m {
                WM_NCHITTEST => {
                    let mut q = xy(l.0);
                    let _ = ScreenToClient(h, &mut q);
                    let gl = if dlg { &self.dlg.as_ref()?.gl } else { &self.card.as_ref()?.gl };
                    let on = gl.at((q.x as f32 / gl.s, q.y as f32 / gl.s)).is_some();
                    // de restul o poti trage; cartonasul se misca numai cand a ramas singur
                    Some(LRESULT(if on || !dlg && !self.quit { HTCLIENT } else { HTCAPTION } as isize))
                }
                WM_WINDOWPOSCHANGED => {
                    if dlg { let d = self.dlg.as_ref()?; d.sh.fit(h); let (a, z) = (d.gl.rect(), (d.gl.w, d.gl.h)); let c = self.mid(z, (0, 0)); self.dlg.as_mut()?.off = (a.left - c.0, a.top - c.1) } else { self.card.as_ref()?.sh.fit(h) }
                    ok
                }
                WM_MOUSEMOVE => {
                    let mut t = TRACKMOUSEEVENT { cbSize: size_of::<TRACKMOUSEEVENT>() as u32, dwFlags: TME_LEAVE, hwndTrack: h, dwHoverTime: 0 };
                    let _ = TrackMouseEvent(&mut t);
                    self.small_over(dlg, Some(p)); ok
                }
                WM_MOUSELEAVE | WM_NCMOUSEMOVE => { self.small_over(dlg, None); None }
                WM_LBUTTONDOWN | WM_LBUTTONDBLCLK => {
                    let a = if dlg { self.dlg.as_ref()?.gl.at(p) } else { self.card.as_ref()?.gl.at(p) }.map(|x| x.1);
                    if dlg { self.dlg.as_mut()?.down = a } else { self.card.as_mut()?.down = a }
                    ok
                }
                WM_LBUTTONUP => {
                    let a = if dlg { self.dlg.as_ref()?.gl.at(p) } else { self.card.as_ref()?.gl.at(p) }.map(|x| x.1);
                    let was = if dlg { self.dlg.as_mut()?.down.take() } else { self.card.as_mut()?.down.take() };
                    if let (Some(Act::Row(i)), true) = (a, a == was) { if dlg { self.dlg_go(i) } else { self.task_go(i) } }
                    ok
                }
                WM_KEYDOWN if dlg => { self.dlg_key(VIRTUAL_KEY(wp.0 as u16)); ok }
                WM_CHAR | WM_SYSCHAR => ok,
                WM_CLOSE => { if dlg { self.dlg_go(QUIT) } ok }
                _ => None,
            }
        }
    }
    fn small_over(&mut self, dlg: bool, p: Option<(f32, f32)>) {
        let gl = if dlg { self.dlg.as_mut().map(|d| &mut d.gl) } else { self.card.as_mut().map(|c| &mut c.gl) };
        let Some(gl) = gl else { return };
        let a = p.and_then(|p| gl.at(p)).map(|x| x.1);
        if a == gl.hover { return }
        gl.hover = a;
        if dlg { if let Some(d) = &mut self.dlg { d.draw(&self.g) } } else { self.card_draw() }
    }
    /// Ce e sub mouse dupa ce s-a schimbat continutul.
    fn small_hover(&mut self) {
        let Some(d) = &self.dlg else { return };
        let (c, b) = (sys::cursor(), d.gl.rect());
        let p = ((c.x - b.left) as f32 / d.gl.s, (c.y - b.top) as f32 / d.gl.s);
        self.small_over(true, Some(p));
    }

    // ---------- progresul ----------
    fn beat(&self) { unsafe { SetTimer(Some(self.h), T_WORK, 33, None); } }
    pub fn task(&mut self, live: Arc<Live>) {
        self.tasks.push(Task { live, calm: Instant::now(), shown: None, seen: 0., turn: 0, past: VecDeque::new(), text: Default::default(), told: None });
        self.beat();
    }
    fn task_go(&mut self, i: usize) {
        let Some(t) = self.tasks.iter_mut().filter(|t| t.shown.is_some()).nth(i / 2) else { return };
        if i % 2 == 0 { let h = !t.live.hold.load(SeqCst); t.live.hold.store(h, SeqCst); t.past.clear() } else { t.live.stop.store(true, SeqCst); t.live.hold.store(false, SeqCst) }
        t.told = None;
        self.work();
        self.card_draw();
    }
    /// La fiecare bataie cat lucreaza ceva: cine apare, cat a mers, cine a terminat.
    pub fn work(&mut self) {
        let now = Instant::now();
        let mut draw = false;
        if let Some(d) = &mut self.dlg {
            if d.k < 1. { d.k = (d.k + 0.22).min(1.); d.draw(&self.g) }
            // n-a mai venit urmatoarea intrebare
            if d.wait.is_some_and(|t| t.elapsed() > Duration::from_secs(2)) { self.dlg_shut() }
        }
        let had = self.tasks.iter().filter(|t| t.shown.is_some()).count();
        for t in &mut self.tasks {
            let l = &t.live;
            let (end, stop, hold) = (l.end.load(SeqCst), l.stop.load(SeqCst), l.hold.load(SeqCst));
            if l.asks.load(SeqCst) && t.shown.is_none() { t.calm = now }
            if t.shown.is_none() && !end && now - t.calm >= SOON { t.shown = Some(now) }
            if t.shown.is_none() { continue }
            let (cur, all) = (l.cur.load(Relaxed), l.all.load(Relaxed));
            let turn = l.turn.load(Relaxed);
            if turn != t.turn { t.turn = turn; t.past.clear(); t.seen = 0.; }
            let to = if end && !stop { 1. } else if all > 0 { (cur as f64 / all as f64) as f32 } else { l.part.load(Relaxed) as f32 / 1000. };
            let next = if to < t.seen { t.seen } else if to - t.seen < 0.0008 { to } else { t.seen + (to - t.seen) * if end { 0.3 } else { 0.16 } };
            if (next - t.seen).abs() > 0.0002 { t.seen = next; draw = true }
            if !hold && t.past.back().is_none_or(|p| now - p.0 > Duration::from_millis(200)) { t.past.push_back((now, cur)); while t.past.len() > 20 { t.past.pop_front(); } }
            if t.told.is_none_or(|x| now - x > Duration::from_millis(500)) {
                t.told = Some(now);
                let (done, items) = (l.done.load(Relaxed), l.items.load(Relaxed));
                let a = if stop { "Stopping…".into() } else if hold { "Paused".into() } else if end { "Done".into() } else if all > 0 { format!("{} of {}", bytes(cur), bytes(all)) } else if items > 1 { format!("{done} of {items}") } else { "Getting ready…".to_string() };
                let mut b = String::new();
                if let (Some(x), Some(y), false) = (t.past.front(), t.past.back(), stop || hold || end || all == 0) {
                    let dt = (y.0 - x.0).as_secs_f64();
                    if dt > 0.7 && y.1 > x.1 { let v = (y.1 - x.1) as f64 / dt; b = format!("{}/s  ·  {}", bytes(v as u64), left((all - cur.min(all)) as f64 / v)) }
                }
                if t.text != (a.clone(), b.clone()) { t.text = (a, b); draw = true }
            }
        }
        // ce a aparut ramane macar cat sa-l vezi si ajunge pana la capat
        self.tasks.retain(|t| !t.live.end.load(SeqCst) || t.shown.is_some_and(|s| now - s < Duration::from_millis(700) || !t.live.stop.load(SeqCst) && t.seen < 0.995));
        let has = self.tasks.iter().filter(|t| t.shown.is_some()).count();
        if had != has || has > 0 && self.card.is_none() { self.card_fit() } else if draw { self.card_draw() }
        if self.tasks.is_empty() && self.dlg.as_ref().is_none_or(|d| d.k >= 1. && d.wait.is_none()) {
            unsafe { let _ = KillTimer(Some(self.h), T_WORK); }
            // inchisa in timpul lucrului: pleaca abia acum
            if self.quit && self.busy == 0 && self.dlg.is_none() { unsafe { SetTimer(Some(self.h), T_BYE, 260, None); } }
        }
    }
    fn card_fit(&mut self) {
        let n = self.tasks.iter().filter(|t| t.shown.is_some()).count();
        if n == 0 { if let Some(c) = self.card.take() { menu::bury(&self.g, c.gl, c.sh) } return }
        let h = n as f32 * TASK_H + 8.;
        let at = self.nook(n);
        if let Some(c) = &mut self.card {
            let b = c.gl.rect();
            let _ = c.gl.stretch(CARD_W, h);
            let at = if self.quit { (b.left, b.bottom - c.gl.px().1) } else { at };
            c.gl.place(at.0, at.1, HWND_TOP); c.sh.fit(c.gl.hwnd);
            return self.card_draw();
        }
        match pane(&self.g, self.h, at, (CARD_W, h), self.gl.s, RAD, true) {
            Ok((gl, sh)) => {
                self.card = Some(Card { gl, sh, down: None });
                self.card_draw();
                let c = self.card.as_ref().unwrap();
                c.sh.fit(c.gl.hwnd);
                let _ = c.gl.pop(&self.g, true, 210, (0.5, 1.));
                c.gl.show(true);
                c.sh.show(&self.g, true);
            }
            Err(e) => crate::log(&format!("cartonas: {e}")),
        }
    }
    fn card_draw(&mut self) {
        let Files { card: Some(Card { gl, .. }), tasks, g, .. } = self else { return };
        let wd = gl.w;
        gl.draw(g, |c| for (i, t) in tasks.iter().filter(|t| t.shown.is_some()).enumerate() {
            let y = 4. + i as f32 * TASK_H;
            if i > 0 { c.fill(r(20., y - 0.5, wd - 40., 1.), 0., w(0.08)) }
            let l = &t.live;
            let (hold, stop, end) = (l.hold.load(SeqCst), l.stop.load(SeqCst), l.end.load(SeqCst));
            c.text(&format!("{} {}", l.verb, short(g, &l.what, 13.5, 600, wd - 40. - 74. - g.measure(l.verb, 13.5, 600))), r(20., y + 9., wd - 100., 22.), 13.5, 600, INK, Al::L);
            if !stop && !end {
                c.ibtn(r(wd - 20. - 58., y + 6., 27., 27.), if hold { '\u{E768}' } else { '\u{E769}' }, 11.5, Act::Row(i * 2), false);
                c.ibtn(r(wd - 20. - 24., y + 6., 27., 27.), '\u{E711}', 11., Act::Row(i * 2 + 1), false);
            }
            c.bar(r(20., y + 40., wd - 40., 6.), t.seen, if hold || stop { w(0.5) } else { acc() });
            c.text(&t.text.0, r(20., y + 51., wd - 40., 18.), 12., 400, FAINT, Al::L);
            c.text(&t.text.1, r(20., y + 51., wd - 40., 18.), 12., 400, FAINT, Al::R);
        });
    }
    /// Inchisa in timp ce lucreaza: fereastra dispare, treaba merge pana la capat si cartonasul ramane.
    /// `true`: se poate inchide de tot.
    pub fn leave_now(&mut self) -> bool {
        if self.quit { return self.busy == 0 }
        self.peek_close();
        self.remember();
        unsafe { let _ = ShowWindow(self.shade.hwnd, SW_HIDE); }
        if self.busy == 0 { return true }
        self.quit = true;
        let wait = std::mem::take(&mut self.line);
        for (_, tx) in wait { let _ = tx.send(Reply { pick: Pick::Stop, all: false }); }
        self.dlg_answer(Pick::Stop);
        unsafe { let _ = ShowWindow(self.h, SW_HIDE); }
        self.beat();
        false
    }
    pub fn bye(&mut self) {
        unsafe {
            let _ = KillTimer(Some(self.h), T_BYE);
            if self.busy > 0 || !self.tasks.is_empty() || self.dlg.is_some() { return self.beat() }
            let _ = PostMessageW(Some(self.h), WM_CLOSE, WPARAM(0), LPARAM(0));
        }
    }
    /// Pentru probe: ce e pe ferestrele mici si unde.
    #[cfg(feature = "probe")]
    pub fn small_state(&self) -> String {
        let mut t = String::new();
        let mut put = |n: &str, gl: &Glass| {
            let b = gl.rect();
            t += &format!("{n} {:x} {},{} {}x{}\n", gl.hwnd.0 as isize, b.left, b.top, b.right - b.left, b.bottom - b.top);
            for (a, f) in &gl.hits { t += &format!("  {f:?} {},{}\n", ((a.x + a.w / 2.) * gl.s) as i32, ((a.y + a.h / 2.) * gl.s) as i32) }
        };
        if let Some(d) = &self.dlg { put("INTREBARE", &d.gl) }
        if let Some(c) = &self.card { put("CARTONAS", &c.gl) }
        if let Some(d) = &self.dlg { t += &match &d.q { Quiz::Clash { new, old, at, i, n, twins, bin } => format!("  acelasi nume: {} in {at}, {} din {n}, fisiere={twins} cos={bin}, {} / {}\n", new.name, i + 1, new.size, old.size), Quiz::Kill { n, why, .. } => format!("  sters de tot: {n}, {why:?}\n"), Quiz::Empty { n, size } => format!("  goleste: {n}, {size}\n"), Quiz::Back { n, to, .. } => format!("  la loc: {n}, {to:?}\n"), Quiz::Fail { verb, list, n, admin } => format!("  n-a mers ({verb}) {n}, admin={admin}: {list:?}\n") } }
        for k in &self.tasks { t += &format!("  lucreaza {} {} vazut={} {:.3} {:?}\n", k.live.verb, k.live.what, k.shown.is_some(), k.seen, k.text) }
        t
    }
}
