//! Win+V: ce ai copiat, langa locul in care scrii. Alegi si se lipeste in fereastra din care ai venit.
use super::*;
use crate::clip::{self, Look, What};

#[derive(Default)]
pub struct Clips { pub on: bool, v: Vec<Look>, y: f32, to: f32, pub live: bool, sel: usize, pics: HashMap<u32, Pix>, /** pozele cerute deja */ asked: HashSet<u32>, back: HWND, /** coltul care sta pe loc cand lista se scurteaza; `true`: cel de jos */ at: (POINT, bool) }

pub const LW: f32 = 380.;
const TOP: f32 = 66.;
const FOOT: f32 = 46.;
/// cat e lista cand sunt multe
const TALL: f32 = 396.;
/// poza din rand
const PIC: (f32, f32) = (128., 76.);

fn high(l: &Look) -> f32 { match l.what { What::Pic => PIC.1 + 16., What::Text if l.more.is_empty() => 42., _ => 58. } }
/// Unde incepe randul `i`.
fn top(v: &[Look], i: usize) -> f32 { v[..i].iter().map(high).sum() }

impl Clips {
    fn room(&self) -> f32 { if self.v.is_empty() { 74. } else { top(&self.v, self.v.len()).min(TALL) } }
    fn most(&self) -> f32 { (top(&self.v, self.v.len()) - TALL).max(0.) }
    fn at(&self, y: f32) -> Option<usize> { let mut t = TOP - self.y; self.v.iter().position(|l| { let a = t; t += high(l); y >= a && y < t }) }
    /// Lista si randul de jos; campul de cautare il deseneaza cine il are.
    fn view(&self, c: &Ctx, icons: &HashMap<String, Option<Pix>>, all: bool) {
        let list = r(0., TOP, LW, self.room());
        c.fill(r(16., 60., LW - 32., 1.), 0., rgb(0xffffff, 0.12));
        if self.v.is_empty() { c.text(if all { "What you copy shows up here." } else { "Nothing like that." }, r(20., TOP, LW - 40., 70.), 13.5, 450, DIM, Al::C) }
        c.inside(list, || {
            let mut y = TOP - self.y;
            for (i, l) in self.v.iter().enumerate() {
                let b = r(8., y, LW - 16., high(l));
                y += b.h;
                if y <= list.y { continue }
                if b.y >= list.y + list.h { break }
                let (a, z) = (b.y.max(list.y), y.min(list.y + list.h));
                let part = |x: R| { let (p, q) = (x.y.max(a), (x.y + x.h).min(z)); r(x.x, p, x.w, (q - p).max(0.)) };
                c.hit(part(b), Act::Clip(i));
                let over = matches!(c.hover, Some(Act::Clip(n) | Act::Keep(n) | Act::Drop(n)) if n == i);
                let card = r(b.x, b.y + 1., b.w, b.h - 2.);
                if i == self.sel { c.fill(card, 12., rgb(0xffffff, 0.16)) } else if over { c.fill(card, 12., rgb(0xffffff, 0.08)) }
                // butoanele apar doar pe randul la care te uiti; acul ramane pe cele fixate
                let show = over || i == self.sel;
                let end = b.x + b.w - if show { 72. } else if l.pin { 40. } else { 12. };
                let two = |x: f32, col: Col| {
                    let (w, m) = (end - x, b.y + b.h / 2.);
                    if l.more.is_empty() { return c.text(&l.text, r(x, b.y, w, b.h - 1.), 13.5, 500, col, Al::L) }
                    c.text(&l.text, r(x, m - 20., w, 20.), 13.5, 500, col, Al::L);
                    c.text(&l.more, r(x, m - 1., w, 19.), 12.5, 400, if l.what == What::Text { SOFT } else { DIM }, Al::L);
                };
                match l.what {
                    What::Text if l.link => { c.icon('\u{E71B}', r(b.x + 10., b.y, 22., b.h), 14., acc()); two(b.x + 40., WHITE) }
                    What::Text => two(b.x + 14., WHITE),
                    What::Files => {
                        let ic = r(b.x + 10., b.y + (b.h - 32.) / 2., 32., 32.);
                        match clip::text(l.id).as_deref().and_then(|t| t.lines().next()).and_then(|p| icons.get(p)) { Some(Some(p)) => c.image(p, ic, 0.), Some(None) => c.icon('\u{E8A5}', ic, 19., acc()), None => {} }
                        two(b.x + 54., WHITE);
                    }
                    What::Pic => {
                        let f = r(b.x + 8., b.y + 8., PIC.0, PIC.1);
                        c.fill(f, 8., rgb(0xffffff, 0.06));
                        if let Some(p) = self.pics.get(&l.id) { c.image(p, f.hold(p.w as f32, p.h as f32), 6.) }
                        two(f.x + f.w + 14., WHITE);
                    }
                }
                let m = b.y + b.h / 2. - 14.;
                if show { c.ibtn(part(r(b.x + b.w - 66., m, 28., 28.)), if l.pin { '\u{E77A}' } else { '\u{E718}' }, 13., Act::Keep(i), false); c.ibtn(part(r(b.x + b.w - 36., m, 28., 28.)), '\u{E711}', 11., Act::Drop(i), false) }
                else if l.pin { c.icon('\u{E718}', r(b.x + b.w - 36., m, 28., 28.), 13., acc()) }
            }
        });
        if self.most() > 0. {
            let n = (TALL * TALL / top(&self.v, self.v.len())).max(36.);
            c.fill(r(LW - 6., TOP + (TALL - n) * self.y / self.most(), 3., n), 1.5, rgb(0xffffff, 0.26));
        }
        let y = TOP + list.h + 4.;
        c.fill(r(16., y, LW - 32., 1.), 0., rgb(0xffffff, 0.12));
        c.text("Shift + Enter pastes only the text", r(20., y + 1., 240., FOOT - 7.), 12., 400, DIM, Al::L);
        if self.v.iter().any(|l| !l.pin) { c.pill(r(LW - 90., y + 7., 76., 28.), "Clear all", Act::Wipe, false) }
    }
}

/// Unde se scrie acum in fereastra `h`: locul cursorului de text, daca programul il spune.
unsafe fn caret(h: HWND) -> Option<POINT> {
    let mut i = GUITHREADINFO { cbSize: size_of::<GUITHREADINFO>() as u32, ..Default::default() };
    GetGUIThreadInfo(GetWindowThreadProcessId(h, None), &mut i).ok()?;
    if i.hwndCaret.is_invalid() || i.rcCaret.bottom <= i.rcCaret.top { return None }
    let mut p = POINT { x: i.rcCaret.left, y: i.rcCaret.bottom };
    ClientToScreen(i.hwndCaret, &mut p).as_bool().then_some(p)
}

impl App {
    pub fn clips_key(&mut self) { if self.clips.on { self.clips_close(true) } else { self.clips_open() } }
    fn clips_open(&mut self) {
        // fereastra in care se lipeste; daca in fata e ceva de-al nostru, cea de dinainte
        let f = unsafe { GetForegroundWindow() };
        let mut pid = 0;
        unsafe { GetWindowThreadProcessId(f, Some(&mut pid)); }
        let back = if pid == std::process::id() { self.active } else { f };
        self.start_close(false); if self.search.shown.get() { self.search_close() }
        self.fly_close(); self.panel_close(); self.hover_close(); self.tip.show(false); self.switch_end();
        self.host = K::Clips;
        self.city = false; self.city_msg = ""; self.q.clear(); self.files.clear(); self.pages = vec![]; self.res.clear();
        self.clips = Clips { on: true, back, ..Default::default() };
        let at = unsafe { caret(back) }.unwrap_or_else(sys::cursor);
        self.pop = self.bay_at(at);
        let mut mi = MONITORINFO { cbSize: size_of::<MONITORINFO>() as u32, ..Default::default() };
        unsafe { let _ = GetMonitorInfoW(self.bays[self.pop].mon.id, &mut mi); }
        let s = self.spot().1;
        self.clips_w.scale(s);
        self.clips_fill();
        // loc pentru toata lista, ca sa nu iasa din ecran cand mai vine ceva
        let (m, d, w, h) = (mi.rcWork, (8. * s) as i32, (LW * s) as i32, ((TOP + TALL + FOOT) * s) as i32);
        // daca sub cursor nu incape, sta deasupra randului in care scrii
        let over = at.y - (32. * s) as i32;
        let up = at.y + d + h > m.bottom && over - self.clips_w.px().1 > m.top;
        self.clips.at = (POINT { x: (at.x - d).min(m.right - w - d).max(m.left + d), y: if up { over } else { (at.y + d).min(m.bottom - h - d).max(m.top + d) } }, up);
        self.clips_place();
        let _ = self.clips_w.fade(&self.g, 110);
        self.clips_w.show(true);
        self.off = 0.; self.lit = true; self.idle = 0; self.blink();
        sys::front(self.clips_w.hwnd);
    }
    fn clips_place(&self) { let (p, up) = self.clips.at; self.clips_w.place(p.x, if up { p.y - self.clips_w.px().1 } else { p.y }, HWND_TOPMOST) }
    /// `back`: fereastra de dinainte redevine activa.
    pub fn clips_close(&mut self, back: bool) {
        if !self.clips.on { return }
        let to = self.clips.back;
        self.clips = Clips::default();
        if self.host == K::Clips { stop(self.ctl, T::Blink); if self.pull { self.let_go() } self.q.clear() }
        self.tip.show(false);
        if back && !to.is_invalid() { unsafe { let _ = SetForegroundWindow(to); } }
        self.clips_w.show(false);
        self.clips_w.hover = None;
        self.clips_w.free();
        self.faces_off();
        timer(self.ctl, T::Trim, 5_000);
    }
    /// Lista din nou: s-a scris altceva in cautare sau s-a copiat ceva intre timp.
    pub fn clips_fill(&mut self) {
        if !self.clips.on { return }
        let v = clip::list(&self.q.s);
        let s = self.clips_w.s;
        let want: Vec<u32> = v.iter().filter(|l| l.what == What::Pic).map(|l| l.id).filter(|i| self.clips.asked.insert(*i)).collect();
        if !want.is_empty() { clip::faces(want, ((PIC.0 * s) as u32, (PIC.1 * s) as u32)) }
        let f: Vec<String> = v.iter().filter(|l| l.what == What::Files).filter_map(|l| clip::text(l.id)?.lines().next().map(|s| s.to_string())).collect();
        for k in &f { if !self.faces.contains(k) { self.faces.push(k.clone()) } }
        self.want_icons(f, 32);
        let c = &mut self.clips;
        c.v = v;
        c.sel = c.sel.min(c.v.len().saturating_sub(1));
        c.to = c.to.min(c.most()); c.y = c.y.min(c.most());
        let h = TOP + c.room() + FOOT;
        if self.clips_w.h != h { let _ = self.clips_w.size(LW, h); if self.clips_w.shown.get() { self.clips_place() } }
        self.draw(K::Clips);
    }
    pub fn clips_face(&mut self, id: u32, p: Pix) { if self.clips.on { self.clips.pics.insert(id, p); self.draw(K::Clips) } }
    pub fn clips_wheel(&mut self, d: i16) { self.clips.to = (self.clips.to - d as f32 / 120. * 90.).clamp(0., self.clips.most()); self.clips_wake() }
    fn clips_wake(&mut self) { if !self.clips.live && !self.moving { self.then = std::time::Instant::now() } self.clips.live = true }
    pub fn clips_step(&mut self, dt: f32) {
        let to = self.clips.to;
        self.clips.live = ease(&mut self.clips.y, to, 1. - (-dt / 0.06).exp(), 0.4);
        // ce e sub mouse se schimba si cand sta mouse-ul pe loc
        let (c, w) = (sys::cursor(), self.clips_w.rect());
        let p = ((c.x - w.left) as f32 / self.clips_w.s, (c.y - w.top) as f32 / self.clips_w.s);
        if p.0 >= 8. && p.0 < LW - 8. && p.1 >= TOP && p.1 < TOP + self.clips.room() { self.clips_w.hover = self.clips.at(p.1).map(Act::Clip) }
        self.draw(K::Clips);
    }
    fn clips_sel(&mut self, i: usize) {
        let c = &mut self.clips;
        if c.v.is_empty() { return }
        c.sel = i.min(c.v.len() - 1);
        let (t, h) = (top(&c.v, c.sel), high(&c.v[c.sel]));
        c.to = c.to.min(t).max(t + h - TALL).clamp(0., c.most());
        if c.to != c.y { self.clips_wake() }
        self.draw(K::Clips);
    }
    /// Spune daca tasta a fost pentru lista, nu pentru textul cautat.
    pub fn clips_press(&mut self, v: VIRTUAL_KEY, shift: bool) -> bool {
        let (i, n) = (self.clips.sel, self.clips.v.len().max(1));
        match v {
            VK_DOWN => self.clips_sel((i + 1) % n), VK_UP => self.clips_sel((i + n - 1) % n),
            VK_TAB => self.clips_sel(if shift { i + n - 1 } else { i + 1 } % n),
            VK_NEXT => self.clips_sel(i + 6), VK_PRIOR => self.clips_sel(i.saturating_sub(6)),
            VK_RETURN => self.clips_take(i, shift),
            // cand nu mai e nimic de sters din text, sterge randul
            VK_DELETE if !shift && self.q.picked().is_empty() && self.q.cur == self.q.s.len() => self.clips_act(Act::Drop(i)),
            _ => return false,
        }
        true
    }
    fn clips_take(&mut self, i: usize, plain: bool) {
        let (Some(id), to) = (self.clips.v.get(i).map(|l| l.id), self.clips.back) else { return };
        self.clips_close(true);
        clip::paste(id, plain, to);
    }
    pub fn clips_act(&mut self, a: Act) {
        match a {
            Act::Clip(i) => return self.clips_take(i, crate::keys::down(VK_SHIFT)),
            Act::Keep(i) => if let Some(l) = self.clips.v.get(i) { clip::pin(l.id) },
            Act::Drop(i) => if let Some(l) = self.clips.v.get(i) { clip::drop(l.id) },
            _ => clip::wipe(),
        }
        self.clips_fill();
    }
    pub fn clips_menu(&mut self) {
        let Some(Act::Clip(i) | Act::Keep(i) | Act::Drop(i)) = self.clips_w.hover else { return };
        let Some(l) = self.clips.v.get(i).cloned() else { return };
        self.clips_sel(i);
        let mut m = vec![("Paste", 0, '\u{E77F}')];
        if l.what == What::Text { m.push(("Paste only the text", 1, '\u{E8D2}')) }
        if l.link { m.push(("Open link", 2, '\u{E774}')) }
        if l.what == What::Files { m.push(("Show in folder", 3, '\u{E8DA}')) }
        m.extend([("", 9, ' '), if l.pin { ("Unpin", 4, '\u{E77A}') } else { ("Pin", 4, '\u{E718}') }, ("Delete", 5, '\u{E74D}')]);
        let Some(n) = crate::menu::pick(&self.g, self.clips_w.hwnd, crate::menu::list(&m), false) else { return };
        // cat a stat meniul deschis putea veni altceva in lista
        let (Some(i), t) = (self.clips.v.iter().position(|x| x.id == l.id), clip::text(l.id).unwrap_or_default()) else { return };
        match m[n].1 {
            k @ (0 | 1) => self.clips_take(i, k == 1),
            2 => { self.clips_close(false); sys::open(t.trim()) }
            3 => { self.clips_close(false); sys::reveal(t.lines().next().unwrap_or_default()) }
            4 => self.clips_act(Act::Keep(i)),
            _ => self.clips_act(Act::Drop(i)),
        }
    }
    pub fn v_clips(&self, c: &Ctx) { self.v_field(c, "Search what you copied"); self.clips.view(c, &self.icons, self.q.s.is_empty()) }
}
