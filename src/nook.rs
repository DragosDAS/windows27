//! Capetele dockului: pictogramele din bara pe care le-ai tras langa ceas, desktopurile virtuale, bateria si limba in
//! care scrii. Tot aici: bara de pictograme ramane deschisa cat umbli in meniul uneia.
use super::*;
use crate::menu::{gap, it, Row};
use crate::{desks, gear};

/// O pictograma trasa cu mouse-ul, din bara in dock, pe dock sau afara din el.
pub struct Haul { what: tray::Shown, from: K, p0: POINT, pub on: bool }
/// Dupa un clic dreapta pe o pictograma: ce era pe ecran, unde s-a dat clic, fereastra de dinainte, daca meniul a aparut
/// si cand s-a vazut ultima data.
pub struct Stay { was: Vec<isize>, p: POINT, back: HWND, up: bool, t: u64 }
/// Cat ocupa o pictograma tinuta in dock.
pub const NEAR: f32 = 30.;
const SHOW: f32 = 34.;

impl App {
    // ---------- pictogramele tinute langa ceas ----------
    pub fn near_up(&mut self) {
        let v = if opts::on(S::Near) && !self.cfg.tray.is_empty() { tray::near(&self.cfg.tray) } else { vec![] };
        let alike = |a: &Option<Pix>, b: &Option<Pix>| match (a, b) { (Some(a), Some(b)) => a.w == b.w && a.data == b.data, (a, b) => a.is_none() && b.is_none() };
        if v.len() == self.near.len() && v.iter().zip(&self.near).all(|(a, b)| a.0 == b.0 && a.1.is(&b.1) && a.1.tip == b.1.tip && alike(&a.1.pix, &b.1.pix)) { return }
        let moved = v.len() != self.near.len();
        self.near = v;
        if moved { self.widen() } else { self.dirty = true; self.go() }
    }
    /// Unele programe isi schimba pictograma de zeci de ori pe secunda: ne uitam de cel mult patru ori.
    pub fn near_soon(&mut self) {
        if self.near_wait { self.near_more = true; return }
        self.near_up();
        if self.cfg.tray.is_empty() { return }
        self.near_wait = true;
        timer(self.ctl, T::Near, 250);
    }
    pub fn near_timer(&mut self) { self.near_wait = false; if std::mem::take(&mut self.near_more) { self.near_soon() } }
    /// Dockul are alta lungime: se intinde sau se strange lin.
    pub fn widen(&mut self) { self.dock_fit(); self.homes(); self.dirty = true; self.go() }
    /// Ce se vede acum langa sageata; `None` e locul in care ar cadea cea trasa.
    pub fn slots(&self) -> Vec<Option<usize>> {
        let held = self.haul.as_ref().filter(|h| h.on);
        let mut v: Vec<Option<usize>> = (0..self.near.len()).filter(|i| !held.is_some_and(|h| h.what.is(&self.near[*i].1))).map(Some).collect();
        if let (Some(_), Some(g)) = (held, self.gap) { v.insert(g.min(v.len()), None) }
        v
    }
    pub fn hauled(&self, x: &tray::Shown) -> bool { self.haul.as_ref().is_some_and(|h| h.on && h.what.is(x)) }
    /// Ai apasat pe o pictograma: poate o tragi.
    pub fn haul_start(&mut self, k: K, a: Act, h: HWND) {
        if !opts::on(S::Near) { return }
        let what = match (k, a) { (K::Icons, Act::Ico(i)) => self.ico.get(i), (K::Dock, Act::Near(i)) => self.near.get(i).map(|n| &n.1), _ => None };
        let Some(what) = what.cloned() else { return };
        self.haul = Some(Haul { what, from: k, p0: sys::cursor(), on: false });
        unsafe { SetCapture(h); }
    }
    pub fn haul_move(&mut self, held: bool) {
        if !held { return self.haul_end(false) }
        let (p, s) = (sys::cursor(), self.bays[self.here()].mon.s);
        let Some(h) = &mut self.haul else { return };
        let first = !h.on;
        if first {
            if (p.x - h.p0.x).abs().max((p.y - h.p0.y).abs()) < (6. * s) as i32 { return }
            h.on = true;
            let from = h.from;
            self.tip.scale(s);
            let _ = self.tip.size(SHOW, SHOW);
            let (g, pix) = (self.tip.s, self.haul.as_ref().and_then(|h| h.what.pix.clone()));
            self.tip.draw(&self.g, |c| if let Some(p) = &pix { let d = (p.w as f32 / g).clamp(16., 20.); c.image(p, r((SHOW - d) / 2., (SHOW - d) / 2., d, d), 0.) });
            if let Some(g) = self.glass(from) { g.hover = None }
            if from == K::Icons { self.draw(K::Icons) }
        }
        let half = (SHOW * self.tip.s / 2.) as i32;
        self.tip.place(p.x - half, p.y - half, HWND_TOPMOST);
        self.tip.show(true);
        let gap = self.haul_to(p);
        if gap != self.gap || first { self.gap = gap; self.widen() }
    }
    /// A cata ar fi, daca ai lasa-o acum; `None` inseamna ca nu e deasupra dockului.
    fn haul_to(&self, p: POINT) -> Option<usize> {
        let b = self.bays.iter().find(|b| { let mut z = b.zone(self.tw); let d = (18. * b.mon.s) as i32; unsafe { let _ = InflateRect(&mut z, d, d); b.on && PtInRect(&z, p).as_bool() } })?;
        let z = b.zone(self.tw);
        let at = if b.side.up() { p.y - z.top } else { p.x - z.left } as f32 / b.dock.s;
        let n = self.slots().iter().flatten().count();
        Some((((at - self.near_from(b)) / NEAR).floor().max(0.) as usize).min(n))
    }
    pub fn haul_end(&mut self, drop: bool) {
        let Some(h) = self.haul.take() else { return };
        unsafe { let _ = ReleaseCapture(); }
        self.down = None;
        let gap = self.gap.take();
        if !h.on { return }
        self.tip.show(false);
        if drop && (gap.is_some() || h.from == K::Dock) {
            let was = self.near.iter().find(|n| n.1.is(&h.what)).map(|n| n.0.clone());
            self.cfg.tray = put(&self.cfg.tray, &self.near.iter().map(|n| n.0.clone()).collect::<Vec<_>>(), was.as_deref(), gap.map(|g| (g, h.what.key.as_str())));
            self.cfg.save();
            tray::keep(&self.cfg.tray);
            self.near_up();
        }
        self.widen();
        if self.fly == Some(K::Icons) { self.icons_fill() }
    }
    /// Panoul din care tragi s-a inchis sau dockul s-a mutat: pictograma ramane unde era.
    pub fn haul_off(&mut self, k: K) { if self.haul.as_ref().is_some_and(|h| h.from == k) { self.haul_end(false) } }
    /// Un clic pe o pictograma, din bara sau din dock; al doilea, repede, e dublu clic.
    pub fn tray_click(&mut self, n: usize, x: Option<tray::Shown>) {
        let t = tick();
        let twice = self.last.0 == n && t - self.last.1 < unsafe { GetDoubleClickTime() } as u64;
        self.last = (n, if twice { 0 } else { t });
        if let Some(x) = &x { tray::click(x, if twice { tray::Click::Double } else { tray::Click::Left }) }
    }

    // ---------- bara de pictograme ramane deschisa ----------
    pub fn tray_menu(&mut self, x: Option<tray::Shown>) {
        self.tip.show(false); self.hover_close();
        let Some(x) = x else { return };
        self.stay = Some(Stay { was: tray::seen(), p: sys::cursor(), back: self.active, up: false, t: tick() });
        self.away = 0;
        tray::click(&x, tray::Click::Right);
        if self.fly.is_some() { timer(self.ctl, T::Fly, 120) } else { self.pop = self.cur }
    }
    /// Fereastra care vine in fata tine de meniul deschis din bara, deci bara ramane.
    pub fn stays(&self, h: HWND) -> bool {
        self.fly == Some(K::Icons) && self.stay.as_ref().is_some_and(|s| h == s.back || !sys::is_app(h) || tray::menu(&s.was, s.p) == Some(h.0 as isize))
    }
    /// Cat e meniul deschis, mouse-ul poate pleca oriunde. Dupa ce se inchide, ai doua secunde sa te intorci.
    pub fn stay_tick(&mut self) -> bool {
        let near = self.fly == Some(K::Icons) && under(self.icons_w.hwnd) || under(self.dock().hwnd);
        let Some(s) = &mut self.stay else { return false };
        if tray::menu(&s.was, s.p).is_some() { (s.up, s.t) = (true, tick()); return true }
        let t = tick() - s.t;
        if t > 150 && !near && sys::button_down() || s.up && near || t > 2000 { self.stay = None }
        self.stay.is_some()
    }

    // ---------- bateria si limba ----------
    pub fn gear_up(&mut self) {
        let b = if opts::n(S::BBatt) != 2 { gear::battery() } else { None };
        let l = if opts::on(S::BLang) { gear::langs() } else { vec![] };
        if b != self.batt || l != self.langs {
            (self.batt, self.langs) = (b, l);
            self.widen();
        }
        self.lang_up();
    }
    /// Windows nu anunta sigur cand se schimba limba, asa ca ne uitam o data pe secunda, dar numai daca ai mai multe.
    pub fn lang_up(&mut self) {
        stop(self.ctl, T::Lang);
        if self.langs.len() < 2 { return }
        let n = gear::typing(unsafe { GetForegroundWindow() });
        if n != 0 && n != self.lang { self.lang = n; self.dirty = true; self.go() }
        timer(self.ctl, T::Lang, 1000);
    }
    pub fn lang_now(&self) -> Option<&gear::Lang> { self.langs.iter().find(|l| l.id == self.lang).or(self.langs.first()) }
    fn lang_set(&mut self, i: usize) {
        let Some(l) = self.langs.get(i) else { return };
        gear::type_in(self.active, l.id);
        timer(self.ctl, T::Lang, 150);
    }
    pub fn lang_next(&mut self) { let i = self.langs.iter().position(|l| l.id == self.lang).unwrap_or(0); self.lang_set((i + 1) % self.langs.len().max(1)) }
    pub fn lang_menu(&mut self) {
        self.tip.show(false);
        let mut m: Vec<Row> = self.langs.iter().map(|l| Row { on: l.id == self.lang, tag: l.short.clone(), ..it(&l.name, ' ') }).collect();
        let n = m.len();
        m.extend([gap(), it("Language settings", '\u{E713}')]);
        match self.dock_pick(m) { Some(i) if i < n => self.lang_set(i), Some(_) => sys::open("ms-settings:regionlanguage"), None => {} }
    }

    // ---------- desktopurile virtuale ----------
    pub fn desks_on(&mut self) { if opts::on(S::BDesk) { desks::start() } else { desks::stop() } }
    pub fn desks_up(&mut self, d: desks::Desks) {
        if d == self.desks { return }
        let moved = d.names.len() != self.desks.names.len();
        let other = d.now != self.desks.now;
        self.desks = d;
        if moved { self.widen() } else { self.dirty = true; self.go() }
        // ferestrele de pe desktopul cel nou
        if other { timer(self.ctl, T::Check, 120) }
    }
    pub fn desk_go(&mut self, i: usize) { self.hover_close(); if i < self.desks.names.len() { desks::go(self.desks.now, i) } }
    pub fn desk_menu(&mut self) {
        self.tip.show(false);
        let mut m = vec![it("New desktop", '\u{E710}'), it("Show all desktops", '\u{E7C4}')];
        if self.desks.names.len() > 1 { m.push(it(&format!("Close {}", self.desks.names[self.desks.now]), '\u{E711}')) }
        match self.dock_pick(m) { Some(0) => desks::add(), Some(1) => desks::all(), Some(_) => desks::close(), None => {} }
    }

    // ---------- luminozitatea ----------
    fn lamp(&self) -> isize { self.bays[self.pop].mon.id.0 as isize }
    pub fn glow_ask(&self) { if opts::on(S::Glow) { gear::glow_ask(self.lamp()) } }
    /// Cat de luminos e monitorul pe care s-a deschis panoul, daca se poate schimba.
    pub fn glow_now(&self) -> Option<f32> { if opts::on(S::Glow) { self.glow.get(&self.lamp()).copied() } else { None } }
    pub fn glow_came(&mut self, m: isize, v: Option<f32>) {
        if self.down == Some((K::Sound, Act::Glow)) { return }
        match v { Some(v) => { self.glow.insert(m, v); } None => { self.glow.remove(&m); } }
        if self.fly == Some(K::Sound) && m == self.lamp() { self.sound_fit() }
    }
    pub fn glow_to(&mut self, v: f32) {
        let m = self.lamp();
        // din unu in unu la suta: monitorul oricum nu stie mai mult
        let v = (v.clamp(0., 1.) * 100.).round() / 100.;
        if self.glow.insert(m, v) == Some(v) { return }
        gear::glow_set(m, v);
        self.draw(K::Sound);
    }

    // ---------- cat e gata ----------
    pub fn runs_up(&mut self) {
        let all = if opts::on(S::Run) { badge::runs() } else { vec![] };
        self.run_of.retain(|h, _| all.iter().any(|r| r.h == *h));
        self.runs.clear();
        for x in all {
            if !self.run_of.contains_key(&x.h) {
                // un dialog sta pe iconita ferestrei careia ii apartine
                let h = HWND(x.h as _);
                let top = unsafe { GetAncestor(h, GA_ROOTOWNER) };
                let k = self.named(&sys::who(if top.is_invalid() { h } else { top })).map(|n| n.1).unwrap_or_default();
                self.run_of.insert(x.h, k);
            }
            self.runs.push((self.run_of[&x.h].clone(), x.part, x.how));
        }
        self.dirty = true;
        self.go();
    }
}
/// Lista celor tinute in dock dupa ce una a fost lasata. `seen`: cele care se vad acum; `was`: cheia celei trase, daca era
/// deja acolo; `to`: a cata devine printre celelalte care se vad. Programele oprite raman la locul lor in lista.
fn put(all: &[String], seen: &[String], was: Option<&str>, to: Option<(usize, &str)>) -> Vec<String> {
    let seen: Vec<&String> = seen.iter().filter(|k| Some(k.as_str()) != was).collect();
    let mut v: Vec<String> = all.iter().filter(|k| Some(k.as_str()) != was).cloned().collect();
    let Some((n, key)) = to else { return v };
    v.retain(|k| k != key);
    let at = match seen.get(n) { Some(k) => v.iter().position(|x| x == *k), None => seen.last().and_then(|k| v.iter().position(|x| x == *k)).map(|i| i + 1) };
    v.insert(at.unwrap_or(v.len()), key.into());
    v
}

#[cfg(test)]
mod tests {
    use super::*;
    #[test] fn dropped_icons_land_where_you_left_them() {
        let k = |s: &str| s.split_whitespace().map(String::from).collect::<Vec<_>>();
        // una noua: la inceput, la mijloc, la coada
        assert_eq!(put(&k("a b"), &k("a b"), None, Some((0, "n"))), k("n a b"));
        assert_eq!(put(&k("a b"), &k("a b"), None, Some((1, "n"))), k("a n b"));
        assert_eq!(put(&k("a b"), &k("a b"), None, Some((2, "n"))), k("a b n"));
        assert_eq!(put(&[], &[], None, Some((0, "n"))), k("n"));
        // mutata printre celelalte
        assert_eq!(put(&k("a b c"), &k("a b c"), Some("a"), Some((2, "a"))), k("b c a"));
        assert_eq!(put(&k("a b c"), &k("a b c"), Some("c"), Some((0, "c"))), k("c a b"));
        // `x` e oprit acum, dar isi pastreaza locul
        assert_eq!(put(&k("a x b"), &k("a b"), Some("b"), Some((0, "b"))), k("b a x"));
        assert_eq!(put(&k("a x b"), &k("a b"), None, Some((1, "n"))), k("a x n b"));
        // lasata in afara dockului; una cu alt numar ia locul celei vechi
        assert_eq!(put(&k("a b"), &k("a b"), Some("a"), None), k("b"));
        assert_eq!(put(&k("a|1 b"), &k("a|1 b"), Some("a|1"), Some((1, "a|9"))), k("b a|9"));
    }
}
