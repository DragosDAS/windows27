//! Unde sta dockul: pe ce latura a ecranului, in ce loc de pe ea si cat de mare. Totul se socoteste „pe lungul”
//! lui (de la primul buton la ultimul) si „pe latul” lui (dinspre ecran spre margine), iar aici se face din asta
//! un loc adevarat, oricare ar fi latura.
use super::*;
use opts::S;

#[derive(Clone, Copy, PartialEq, Debug)]
pub enum Side { Bottom, Top, Left, Right }
impl Side {
    pub fn now() -> Side { [Side::Bottom, Side::Top, Side::Left, Side::Right][opts::n(S::Side) as usize] }
    /// Butoanele stau unul sub altul.
    pub fn up(self) -> bool { matches!(self, Side::Left | Side::Right) }
    /// Incotro e marginea ecranului.
    pub fn out(self) -> (f32, f32) { match self { Side::Bottom => (0., 1.), Side::Top => (0., -1.), Side::Left => (-1., 0.), Side::Right => (1., 0.) } }
    /// Coltul din care creste ce se deschide langa dock.
    pub fn root(self) -> (f32, f32) { let o = self.out(); (0.5 + o.0 / 2., 0.5 + o.1 / 2.) }
    /// Ce e la `a` pe lung si la `b` pe lat, intr-un dock lat de `deep`.
    pub fn map(self, a: f32, b: f32, la: f32, lb: f32, deep: f32) -> R {
        match self { Side::Bottom => r(a, b, la, lb), Side::Top => r(a, deep - b - lb, la, lb), Side::Right => r(b, a, lb, la), Side::Left => r(deep - b - lb, a, lb, la) }
    }
}
pub fn cell() -> f32 { 32. + opts::n(S::Space) as f32 }
pub fn full() -> bool { opts::on(S::Full) }
/// Cel intreg sta lipit de margine si are colturi drepte.
pub fn gap() -> f32 { if full() { 0. } else { opts::n(S::Gap) as f32 } }
fn round() -> f32 { if full() { 0. } else { opts::n(S::Round) as f32 } }
/// Cand se ascunde, ca la `S::Hide`: cel intreg ori e mereu la vedere, ori mereu ascuns.
pub fn hide() -> i32 { if full() { 1 + opts::n(S::Tuck) } else { opts::n(S::Hide) } }
pub fn big() -> f32 { opts::n(S::Size) as f32 / 100. }

/// Un monitor cu dockul lui si cu fasiile de la margini. `on`: dockul se vede; `peek`: l-ai chemat tu peste o
/// fereastra; `cov`: ce e acoperit acolo; `win`: lungimea ferestrei dockului, mai lunga decat sticla.
pub struct Bay { pub mon: sys::Mon, pub dock: Glass, pub trig: HWND, pub foot: HWND, pub on: bool, pub peek: bool, pub cov: Cover, win: i32, pub side: Side, at: f32, gap: f32, /** pe monitorul asta e dock */ pub has: bool, /** tine toata latura */ full: bool, /** fasia pe care i-am cerut-o lui Windows doar pentru el */ kept: Option<RECT> }
impl Bay {
    pub fn new(g: &Gfx, mon: sys::Mon) -> Result<Bay> {
        let edge = |k| -> Result<HWND> { let h = window(k, WS_EX_NOACTIVATE | WS_EX_LAYERED | WS_EX_TOPMOST)?; unsafe { SetLayeredWindowAttributes(h, COLORREF(0), 1, LWA_ALPHA)?; } Ok(h) };
        let mut dock = Glass::new(g, window(K::Dock, WS_EX_NOACTIVATE | WS_EX_NOREDIRECTIONBITMAP | WS_EX_TOPMOST)?, 400., DOCK_H, mon.s, round())?;
        dock.veil = 0.34;
        dock.set_blur(sys::transparency());
        let foot = edge(K::Foot)?;
        ferry::open(dock.hwnd, K::Dock); ferry::open(foot, K::Foot);
        Ok(Bay { mon, dock, trig: edge(K::Trig)?, foot, on: false, peek: false, cov: Cover::None, win: 0, side: Side::Bottom, at: 0.5, gap: 0., has: true, full: false, kept: None })
    }
    pub fn close(mut self) { self.keep(None); ferry::close(self.dock.hwnd); ferry::close(self.foot); unsafe { let v = [self.dock.hwnd, self.trig, self.foot]; drop(self); for h in v { let _ = DestroyWindow(h); } } }
    /// Capetele laturii pe care sta.
    fn line(&self) -> (i32, i32) { let m = self.mon.m; if self.side.up() { (m.top, m.bottom) } else { (m.left, m.right) } }
    fn free(&self) -> i32 { let l = self.line(); l.1 - l.0 - if self.at == 0.5 { 0 } else { 2 * (self.gap * self.mon.s) as i32 } }
    /// De unde pana unde ajunge ceva lung de `n` pixeli.
    fn run(&self, n: i32) -> (i32, i32) {
        let (a, b) = self.line();
        let g = (self.gap * self.mon.s) as i32;
        if self.at == 0. { (a + g, a + g + n) } else if self.at == 1. { (b - g - n, b - g) } else { let x = (a + b) / 2; (x - n / 2, x - n / 2 + n) }
    }
    /// O bucata din banda de langa margine, groasa de `deep` pixeli.
    fn band(&self, run: (i32, i32), deep: i32) -> RECT {
        let m = self.mon.m;
        match self.side {
            Side::Bottom => RECT { left: run.0, right: run.1, top: m.bottom - deep, bottom: m.bottom },
            Side::Top => RECT { left: run.0, right: run.1, top: m.top, bottom: m.top + deep },
            Side::Left => RECT { left: m.left, right: m.left + deep, top: run.0, bottom: run.1 },
            Side::Right => RECT { left: m.right - deep, right: m.right, top: run.0, bottom: run.1 },
        }
    }
    /// Cat e de lung, in puncte: cat ii trebuie, sau toata latura.
    pub fn long(&self, tw: f32) -> f32 { let l = self.line(); if self.full { (l.1 - l.0) as f32 / self.dock.s } else { tw } }
    /// Cere locul dockului, ca ferestrele maximizate sa se opreasca la el, sau il da inapoi.
    pub fn keep(&mut self, a: Option<RECT>) {
        if self.kept == a { return }
        sys::claim(self.dock.hwnd, self.side as u32, self.kept.is_some(), a);
        self.kept = a;
    }
    pub fn kept(&self) -> Option<isize> { self.kept.map(|_| self.dock.hwnd.0 as isize) }
    /// Explorer a repornit: nu mai stie ce i-am cerut.
    pub fn lost(&mut self) { self.kept = None }
    /// Locul dockului pe ecran, cu tot cu golul pana la margine, cand sticla are lungimea `tw`.
    pub fn zone(&self, tw: f32) -> RECT { let s = self.dock.s; self.band(if self.full { self.line() } else { self.run((tw * s) as i32 & !1) }, ((DOCK_H + self.gap) * s) as i32) }
    /// Ce e pe dock la `a` pe lung si `b` pe lat, in pixeli de ecran.
    pub fn bit(&self, tw: f32, a: f32, b: f32, la: f32, lb: f32) -> RECT {
        let (z, s) = (self.zone(tw), self.dock.s);
        let q = self.side.map(a, b, la, lb, DOCK_H + self.gap);
        // la dreapta si jos golul e dupa sticla, la stanga si sus e inaintea ei; harta numara de la marginea benzii
        let x = z.left + (q.x * s) as i32;
        let y = z.top + (q.y * s) as i32;
        RECT { left: x, top: y, right: x + (q.w * s) as i32, bottom: y + (q.h * s) as i32 }
    }
    /// Coltul unei ferestre de `w` pe `h` pixeli, asezata langa dock in dreptul punctului `c` de pe lungul lui.
    pub fn perch(&self, tw: f32, c: i32, w: i32, h: i32, gap: i32) -> (i32, i32) {
        let (z, m) = (self.zone(tw), self.mon.m);
        let (x, y) = match self.side { Side::Bottom => (c - w / 2, z.top - h - gap), Side::Top => (c - w / 2, z.bottom + gap), Side::Left => (z.right + gap, c - h / 2), Side::Right => (z.left - w - gap, c - h / 2) };
        (x.min(m.right - w - 6).max(m.left + 6), y.min(m.bottom - h - 6).max(m.top + 6))
    }
    /// In dreptul cui se deschide Start: mijlocul dockului, sau capatul la care stau iconitele in cel intreg.
    pub fn middle(&self, tw: f32) -> i32 { let (a, b) = self.line(); if self.full { a + ((b - a) as f32 * self.at) as i32 } else { self.along(self.zone(tw)) } }
    /// Mijlocul unui loc, pe lungul dockului.
    pub fn along(&self, a: RECT) -> i32 { if self.side.up() { (a.top + a.bottom) / 2 } else { (a.left + a.right) / 2 } }
    /// Dreptunghiul, intins cu `d` pixeli dinspre dock spre ecran.
    pub fn reach(&self, mut a: RECT, d: i32) -> RECT { match self.side { Side::Bottom => a.top -= d, Side::Top => a.bottom += d, Side::Left => a.right += d, Side::Right => a.left -= d } a }
    /// Aseaza dockul dupa setari. `dw`: cat e sticla acum; `tw`: cat va fi; `calm`: nu e in miscare.
    pub fn settle(&mut self, g_: &Gfx, side: Side, mut dw: f32, mut tw: f32, calm: bool) {
        self.full = full();
        let was = (self.dock.lead * self.dock.s, self.dock.pad * self.dock.s);
        (self.side, self.at, self.gap) = (side, opts::n(S::Align) as f32 / 2., gap());
        let up = self.side.up();
        let g = self.gap;
        (self.dock.foot, self.dock.pad, self.dock.lead, self.dock.tail) = match self.side { Side::Bottom => (g, 0., 0., 0.), Side::Top => (0., g, 0., 0.), Side::Left => (0., 0., g, 0.), Side::Right => (0., 0., 0., g) };
        let long = self.free();
        // cand nu incape, dockul se micsoreaza
        self.dock.scale((self.mon.s * big()).min((long - 16) as f32 / tw));
        self.dock.round(round());
        let s = self.dock.s;
        (dw, tw) = (self.long(dw), self.long(tw));
        self.win = if self.full { long } else { (long * 6 / 10).max((tw.max(dw) * s) as i32 + 40).min(long) & !1 };
        let a = self.band(self.run(self.win), ((DOCK_H + g) * s).ceil() as i32);
        self.dock.sit(self.win, calm, up, self.at);
        // suprafata se face o data, cat cea mai mare lungime de pe drum
        let most = tw.max(dw);
        if self.length() != dw || calm { self.grow(most); self.grow(dw) }
        unsafe { let _ = SetWindowPos(self.dock.hwnd, Some(HWND_TOPMOST), a.left, a.top, a.right - a.left, a.bottom - a.top, SWP_NOACTIVATE); }
        self.dock.sit(self.win, calm, up, self.at);
        self.dock.trim(self.win, most, self.at);
        if self.on && was != (self.dock.lead * s, self.dock.pad * s) { self.home(g_) }
    }
    fn length(&self) -> f32 { if self.side.up() { self.dock.h } else { self.dock.w } }
    pub fn grow(&mut self, dw: f32) { let dw = self.long(dw); let _ = if self.side.up() { self.dock.stretch(DOCK_H, dw) } else { self.dock.stretch(dw, DOCK_H) }; }
    pub fn sit(&mut self, calm: bool) { self.dock.sit(self.win, calm, self.side.up(), self.at) }
    pub fn trim(&self, tw: f32) { self.dock.trim(self.win, self.long(tw), self.at) }
    /// Vine de dincolo de margine sau pleaca acolo.
    pub fn slide(&self, g: &Gfx, on: bool) {
        let (o, far) = (self.side.out(), DOCK_H + self.gap + 4.);
        let home = (self.dock.lead, self.dock.pad);
        let away = (home.0 + o.0 * far, home.1 + o.1 * far);
        let _ = if on { self.dock.slip(g, away, home, 340) } else { self.dock.slip(g, home, away, 240) };
    }
    /// E la vedere si i s-a schimbat golul de la margine: sticla trece direct la locul ei.
    fn home(&self, g: &Gfx) { let h = (self.dock.lead, self.dock.pad); let _ = self.dock.slip(g, h, h, 1); }
    /// Fasiile care cheama dockul si panoul ascuns.
    pub fn strips(&self, low: bool) {
        let (m, n) = (self.mon.m, self.mon.m.right - self.mon.m.left);
        let (a, b) = self.line();
        let (l, w) = (b - a, if self.full { b - a } else { (b - a) * 6 / 10 });
        let x = a + if self.at == 0. { 0 } else if self.at == 1. { l - w } else { l / 5 };
        let f = self.band((x, x + w), 2);
        unsafe {
            let _ = SetWindowPos(self.foot, Some(HWND_TOPMOST), f.left, f.top, f.right - f.left, f.bottom - f.top, SWP_NOACTIVATE);
            let _ = SetWindowPos(self.trig, Some(HWND_TOPMOST), m.left + n * 3 / 8, if low { m.bottom - 2 } else { m.top }, n / 4, 2, SWP_NOACTIVATE);
        }
    }
}

/// Panoul ascuns vine de jos? Pe latura dockului s-ar calca unul pe altul, deci atunci trece in partea cealalta.
pub fn panel_low() -> bool { match Side::now() { Side::Top => true, Side::Bottom => false, _ => opts::n(S::PanelEdge) == 1 } }

// ---------- ce e pe dock ----------
/// Butoanele, de la un capat la altul; intre desktopuri si iconitele din bara stau aplicatiile. Pictogramele trase langa
/// ceas vin imediat dupa sageata si nu sunt aici, ca numarul lor se schimba.
pub const BITS: [S; 8] = [S::BStart, S::BFind, S::BDesk, S::BTray, S::BLang, S::BSound, S::BBatt, S::BClock];
pub type Bits = [f32; 8];
/// Primul buton de dupa aplicatii.
const TAIL: usize = 3;
/// Randurile ceasului din dock: ce scrie, cat de mare si cat de gros.
pub fn watch(up: bool) -> Vec<(String, f32, u32)> {
    let t = unsafe { GetLocalTime() };
    let (a, b) = opts::clock(t.wHour, t.wMinute);
    let mut v = vec![(if up || b.is_empty() { a } else { format!("{a} {b}") }, if up && !b.is_empty() { 13.5 } else { 14. }, 600)];
    if up && !b.is_empty() { v.push((b.into(), 11.5, 600)) }
    let m = &MON[t.wMonth as usize - 1][..3];
    let d = match opts::n(S::Date) { 0 => format!("{} {m}", t.wDay), 1 => format!("{m} {}", t.wDay), 2 => format!("{} {}", &DAYS[t.wDayOfWeek as usize][..3], t.wDay), 3 => format!("{:02}.{:02}", t.wDay, t.wMonth), _ => return v };
    v.push((d, 12., 400));
    v
}
/// In dockul intreg, cat e de la capat pana la primul buton. Coada, de `tail`, sta mereu la celalalt capat; restul sta
/// la inceput, la mijlocul ecranului sau langa ea. `n`: lungimea dockului; `l`: cat i-ar ajunge.
fn start(n: f32, l: f32, tail: f32, at: f32) -> f32 { ((n - l + tail) * at).min(n - l).max(0.) }
fn most(v: &[f32], near: f32) -> f32 { v.iter().copied().fold((near / nook::NEAR).min(1.), f32::max) }
impl App {
    fn sizes(&self) -> Bits {
        let up = self.side.up();
        let batt = match (opts::n(S::BBatt), up) { (0, true) => 42., (0, false) => 62., _ => 30. };
        [42., 42., 28. * self.desks.names.len().max(1) as f32 + 2., 30., 32., 30., batt, if up { 10. + 16. * watch(up).len() as f32 } else { 76. }]
    }
    /// Cat ar trebui sa se vada din fiecare: cel pornit din setari, dar numai daca are ce arata.
    pub fn want(&self) -> Bits { BITS.map(|s| match s { S::BLang => self.langs.len() > 1, S::BBatt => self.batt.is_some(), s => opts::on(s) } as i32 as f32) }
    /// Cat ocupa pictogramele de langa ceas dupa ce se opreste totul.
    fn near_want(&self) -> f32 { self.slots().len() as f32 * nook::NEAR }
    /// Cat e pana la prima iconita si de la ultima pana la capat. `v`: cat se vede din fiecare buton.
    fn ends(&self, v: &Bits, near: f32) -> (f32, f32) {
        let z = self.sizes();
        let sum = |a: usize, b: usize| (a..b).map(|i| v[i] * z[i]).sum::<f32>();
        // linia dintre ele apare odata cu primul buton de langa ea
        (8. + sum(0, TAIL) + 9. * most(&v[..TAIL], 0.), 9. * most(&v[TAIL..], near) + sum(TAIL, 8) + near + 8.)
    }
    pub fn lead(&self) -> f32 { self.ends(&self.bits, self.near_w).0 + self.off(&self.bays[self.cur], self.dw, &self.bits, self.near_w) }
    fn off(&self, b: &Bay, l: f32, v: &Bits, near: f32) -> f32 { if b.full { start(b.long(l), l, self.ends(v, near).1, b.at) } else { 0. } }
    /// Lungimea spre care merge dockul.
    pub fn dock_len(&self) -> f32 { let (a, b) = self.ends(&self.want(), self.near_want()); (a + cell() * (self.items.len() + self.slot.is_some() as usize) as f32 + b).max(64.) }
    /// De unde incep pictogramele de langa ceas, pe lungul dockului, dupa ce se opreste totul.
    pub fn near_from(&self, b: &Bay) -> f32 { let (v, n) = (self.want(), self.near_want()); b.long(self.tw) - self.ends(&v, n).1 + 9. * most(&v[TAIL..], n) + v[TAIL] * self.sizes()[TAIL] }
    /// Miscarea lor; spune daca mai au drum.
    pub fn near_step(&mut self, k: f32) -> bool {
        let (want, near) = (self.want(), self.near_want());
        let mut busy = ease(&mut self.near_w, near, k, 0.3);
        for (b, w) in self.bits.iter_mut().zip(want) { busy |= ease(b, w, k, 0.01) }
        busy
    }
    /// Locul iconitei `i` pe ecran, asa cum va fi dupa ce se opreste totul.
    pub fn icon_at(&self, b: &Bay, i: usize, all: bool) -> RECT {
        let (v, n) = (self.want(), self.near_want());
        let a = self.ends(&v, n).0 + self.off(b, self.tw, &v, n) + i as f32 * cell();
        if all { b.bit(self.tw, a, 0., cell(), DOCK_H + gap()) } else { b.bit(self.tw, a + (cell() - 32.) / 2., 8., 32., 32.) }
    }
    /// `here`: mouse-ul e pe dockul asta, deci aici se vad lumina si apasarea.
    pub fn v_dock(&self, c: &Ctx, b: &Bay, here: bool) {
        let (side, size, z) = (b.side, cell(), self.sizes());
        let at = |a: f32, b: f32, la: f32, lb: f32| side.map(a, b, la, lb, DOCK_H);
        let wh = |a| rgb(0xffffff, a);
        // un buton: lumina lui si locul in care se deseneaza; clicul prinde pana la marginea ecranului
        let but = |x: f32, w: f32, k: f32, a: Act, f: &dyn Fn(R)| {
            if k < 0.02 { return }
            let b_ = at(x, 5., w, 42.);
            let h = k > 0.9 && c.hit(at(x, 0., w, DOCK_H + b.gap), a);
            c.ghost(b_, k, || { if h { c.fill(b_.inset(1.), 11., wh(0.13)) } f(b_) });
        };
        let bar = |x: f32, k: f32| if k > 0.02 { c.fill(at(x, 15., 1., 22.), 0., wh(0.18 * k)) };
        let v = &self.bits;
        let near = self.near_w;
        let off = self.off(b, self.dw, v, near);
        let mut x = 8. + off;
        but(x, z[0], v[0], Act::Start, &|b| for (i, j) in [(0., 0.), (1., 0.), (0., 1.), (1., 1.)] { c.fill(r(b.x + 12.5 + i * 9., b.y + 12.5 + j * 9., 8., 8.), 1.8, acc()) });
        x += z[0] * v[0];
        but(x, z[1], v[1], Act::Find, &|b| c.icon('\u{E721}', b, 17., WHITE));
        x += z[1] * v[1];
        // desktopurile virtuale, cu numarul lor
        if v[2] > 0.02 { for i in 0..self.desks.names.len() {
            let on = i == self.desks.now;
            but(x + 1. + i as f32 * 28. * v[2], 28., v[2], Act::Desk(i), &|b| { let n = r(b.x + (b.w - 24.) / 2., b.y + (b.h - 24.) / 2., 24., 24.); if on { c.fill(n, 8., wh(0.2)) } c.text(&format!("{}", i + 1), r(n.x, n.y, n.w, n.h - 1.), 13., 600, if on { WHITE } else { SOFT }, Al::C) });
        } }
        x += z[2] * v[2];
        bar(x + 4., most(&v[..TAIL], 0.));
        x = self.ends(v, near).0 + off;
        let held = self.drag.as_ref().filter(|d| d.on).map(|d| d.i);
        let one = |it: &Item, m: &Mv, on: bool, up: bool| {
            let (up, lit, p) = if here { (up, m.lit, m.p) } else { (false, 0., 1.) };
            let wide = (size - 2.).min(46.);
            let b_ = at(x + m.x + (size - wide) / 2., 6., wide, 40.);
            if m.call > 0. { c.fill(b_, 11., Col { a: 0.26 * m.call, ..CALL }) }
            if up { c.fill(b_, 11., wh(0.24)) } else if lit > 0. { c.fill(b_, 11., wh(0.13 * lit)) }
            let (q, al) = (p * (0.4 + 0.6 * m.s), m.s);
            let ic = at(x + m.x + (size - 32.) / 2., 8. + m.hop, 32., 32.);
            if al > 0. {
                match self.face(&it.key) {
                    Some(Some(p)) => c.sprite(p, ic, q, al),
                    Some(None) => { c.fill(ic.inset(2. + 16. * (1. - q)), 8., wh(0.18 * al)); c.text(&it.name.chars().take(1).collect::<String>().to_uppercase(), ic, 14., 600, wh(0.96 * al), Al::C) }
                    None => {}
                }
            }
            // cat e gata, ca in bara Windows: verde la ea, culoarea ta aici
            let w = m.rk * al;
            if w > 0.02 {
                let (y, k) = (ic.y + ic.h - 6., match m.how { badge::How::Failed => rgb(0xff6b6b, 1.), badge::How::Paused => rgb(0xffc07a, 1.), badge::How::Busy => Col { a: 0.5, ..acc() }, _ => acc() });
                let part = if m.how == badge::How::Busy { 1. } else { m.run.clamp(0., 1.) };
                c.fill(r(ic.x + 1., y, 30., 7.), 3.5, rgb(0x0b0d12, 0.82 * w));
                c.fill(r(ic.x + 3., y + 2., 26., 3.), 1.5, wh(0.2 * w));
                if part > 0. { c.fill(r(ic.x + 3., y + 2., (26. * part).max(3.), 3.), 1.5, Col { a: k.a * w, ..k }) }
            }
            if let (Some(t), true) = (&m.tag, m.ts > 0.02) {
                // pe coltul iconitei, ca in bara Windows; se misca odata cu ea
                let (q, s) = (p * m.ts, b.dock.s);
                // multe aplicatii trimit doar 16 pixeli: intinsi putin s-ar vedea moale, deci ii aratam unul la unul
                let own = t.w as f32 / s;
                let n = if t.w == t.h && (own - 18.).abs() < 3. { own } else { 18. };
                let y = if opts::n(S::Badge) == 1 { ic.y + ic.h - 5. - n / 2. } else { ic.y + 4. - n / 2. };
                let even = |v: f32| (v * s).round() / s;
                c.sprite(t, r(even(ic.x + ic.w - 3. - n / 2.), even(y), n, n), q, al * m.ts.min(1.));
            }
            let w = m.bar * m.s;
            if w > 0.5 { c.fill(at(x + m.x + (size - w) / 2., 43., w, 3.), 1.5, if m.call > 0.5 { CALL } else if on { acc() } else { SOFT }) }
        };
        // aici cade scurtatura pe care o tragi
        if let Some(i) = self.slot { c.fill(at(x + i as f32 * size + (size - 36.) / 2., 6., 36., 36.), 10., rgb(0xffffff, 0.12)) }
        for g in &self.gone { one(&g.0, &g.1, false, false) }
        for i in 0..self.items.len() { c.hit(at(x + i as f32 * size, 0., size, DOCK_H + b.gap), Act::Item(i)); }
        // cea trasa se deseneaza ultima, ca sa treaca peste celelalte
        for i in (0..self.items.len()).filter(|i| Some(*i) != held).chain(held) { one(&self.items[i], &self.mv[i], self.items[i].wins.contains(&self.active), Some(i) == held) }
        // partea de la coada tine de marginea sticlei, deci merge odata cu ea
        x = b.long(self.dw) - self.ends(v, near).1;
        bar(x + 4., most(&v[TAIL..], near));
        x += 9. * most(&v[TAIL..], near);
        but(x, z[3], v[3], Act::Tray, &|b| c.icon(match side { Side::Bottom => '\u{E70E}', Side::Top => '\u{E70D}', Side::Left => '\u{E76C}', Side::Right => '\u{E76B}' }, b, 11., WHITE));
        x += z[3] * v[3];
        // pictogramele trase langa ceas; cele care n-au inca loc raman ascunse pana se intinde dockul
        let ds = b.dock.s;
        for (i, s) in self.slots().into_iter().enumerate() {
            let k = (near / nook::NEAR - i as f32).clamp(0., 1.);
            let x = x + i as f32 * nook::NEAR;
            let Some(n) = s else { if k > 0.02 { let b = at(x + 2., 13., nook::NEAR - 4., 26.); c.fill(b, 8., wh(0.14 * k)) } continue };
            but(x, nook::NEAR, k, Act::Near(n), &|b| if let Some(p) = &self.near[n].1.pix {
                let d = (p.w as f32 / ds).clamp(16., 20.);
                let even = |v: f32| (v * ds).round() / ds;
                c.image(p, r(even(b.x + (b.w - d) / 2.), even(b.y + (b.h - d) / 2.), d, d), 0.)
            });
        }
        x += near;
        but(x, z[4], v[4], Act::Lang, &|b| if let Some(l) = self.lang_now() { c.text(&l.short, r(b.x, b.y, b.w, b.h - 1.), 12.5, 600, WHITE, Al::C) });
        x += z[4] * v[4];
        but(x, z[5], v[5], Act::Quick, &|b| c.icon('\u{E767}', b, 15., WHITE));
        x += z[5] * v[5];
        but(x, z[6], v[6], Act::Batt, &|b| if let Some(t) = &self.batt {
            let k = if t.low() { rgb(0xff8f87, 1.) } else { WHITE };
            let p = format!("{}%", t.pct);
            match (opts::n(S::BBatt), side.up()) {
                (0, true) => { c.icon(t.icon(), r(b.x, b.y + 2., b.w, 20.), 17., k); c.text(&p, r(b.x - 4., b.y + b.h - 20., b.w + 8., 16.), 11., 600, k, Al::C) }
                (0, false) => { c.icon(t.icon(), r(b.x + 3., b.y, 24., b.h), 17., k); c.text(&p, r(b.x + 27., b.y, b.w - 27., b.h - 1.), 12., 600, k, Al::L) }
                _ => c.icon(t.icon(), b, 17., k),
            }
        });
        x += z[6] * v[6];
        but(x, z[7], v[7], Act::Clock, &|b| {
            let t = watch(side.up());
            let mut y = b.y + (b.h - 2. - 16. * t.len() as f32) / 2.;
            for (i, (s, n, g)) in t.iter().enumerate() { c.text(s, r(b.x - 4., y, b.w + 8., 18.), *n, *g, if i == 0 { WHITE } else { SOFT }, Al::C); y += 16. }
        });
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    #[test] fn a_whole_dock_keeps_its_ends() {
        // 1536 de puncte, iconite cat 300 si o coada de 150
        assert_eq!([0., 0.5, 1.].map(|at| start(1536., 450., 150., at)), [0., 618., 1086.]);
        // cu multe iconite mijlocul se opreste la coada, iar cand nu mai e loc deloc incepe de la capat
        assert_eq!(start(1536., 1400., 150., 0.5), 136.);
        assert_eq!(start(1000., 1100., 150., 0.5), 0.);
    }
}
