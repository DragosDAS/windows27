//! Cum ajung setarile in ce se vede: ce s-a schimbat se aplica pe loc, lin, fara repornire.
use super::*;
use windows::Win32::UI::WindowsAndMessaging::{GetPropW, SetPropW};

/// Setarile din versiunile vechi stateau in `abur.json`. Le aducem o singura data.
pub(super) fn bring(c: &Cfg) {
    if opts::exists() { return }
    let mut v = vec![];
    if c.keep { v.push((S::Rest, 0)) }
    if c.stay { v.push((S::Hide, 1)) }
    if c.glass > 0 { v.push((S::Dark, if c.glass == 1 { 60 } else { 150 })) }
    if c.explorer { v.extend([(S::Folders, 0), (S::Picker, 0)]) }
    if c.alone { v.push((S::Check, 0)) }
    for k in DESK { if c.spots.get(&format!("{k:?}")).is_some_and(|s| !s.on) { v.push((of(k), 0)) } }
    opts::put(&v, true);
}
/// Setarea care spune daca widgetul e pe desktop.
pub(super) fn of(k: K) -> S { match k { K::Clock => S::Clock, K::Stats => S::Stats, _ => S::Music } }

/// Scurtaturile pentru cautare; prima libera castiga, incepand cu cea aleasa.
pub const HOTS: [(HOT_KEY_MODIFIERS, &str); 4] = [(MOD_ALT, "Alt + Space"), (MOD_CONTROL, "Ctrl + Space"), (HOT_KEY_MODIFIERS(MOD_ALT.0 | MOD_SHIFT.0), "Alt + Shift + Space"), (HOT_KEY_MODIFIERS(MOD_ALT.0 | MOD_CONTROL.0), "Ctrl + Alt + Space")];
/// Ce scurtatura merge cu adevarat acum, intrebata din fereastra de setari.
pub fn hot_now(dock: HWND) -> Option<&'static str> { let n = unsafe { GetPropW(dock, w!("Abur.cautare")) }.0 as usize; HOTS.get(n.wrapping_sub(1)).map(|h| h.1) }

impl App {
    /// Schimba o setare chiar de aici, din dock.
    pub(super) fn tune(&mut self, s: S, v: i32) { opts::set(s, v); self.apply(&[s]) }
    /// O veste de la fereastra de setari.
    pub(super) fn told(&mut self, w: usize, l: isize) {
        match w {
            0 => { let v = opts::load(); self.apply(&v) }
            opts::UPDATE => { if self.found.is_some() { self.news_act(1) } else { self.eager = true; self.news_ask() } }
            opts::PLACES => {
                for k in DESK { self.cfg.spots.remove(&format!("{k:?}")); }
                self.place_widgets();
                self.cfg.save();
            }
            opts::QUIT => self.quit = true,
            opts::CITY => self.search_open(true),
            // o valoare de care inca tragi: se vede, dar nu e scrisa nicaieri
            n if n >= opts::LIVE => if let Some(s) = opts::live(n - opts::LIVE, l as i32) { self.apply(&[s]) },
            _ => {}
        }
    }
    fn apply(&mut self, v: &[S]) {
        if v.is_empty() { return }
        let any = |a: &[S]| a.iter().any(|s| v.contains(s));
        use S::*;
        if any(&[Accent, Dark, Blur]) { self.repaint() }
        if any(&[Menu, Dirs, Face, Gear]) { self.start_close(false) }
        if any(&[Running]) { self.refresh() }
        let moved = any(&[Side, Align, Full]) && (self.side != edge::Side::now() || any(&[Align, Full]));
        if moved {
            // pleaca dupa margine, apoi vine de pe partea cealalta
            self.start_close(false); self.fly_close(); self.hover_close(); self.panel_close(); self.tip.show(false);
            if self.drag.is_some() { self.drag_end() }
            self.away_to = Some(edge::Side::now());
            self.recheck();
            timer(self.ctl, T::Move, opts::ms(250) as u32 + 10);
        } else if any(&[Size, Gap, Space, Round, Mons, BStart, BFind, BDesk, BTray, BLang, BSound, BBatt, BClock, Date, H12]) {
            if any(&[Size, Gap, Space]) { self.hover_close(); self.fly_close() }
            self.dock_fit();
            self.homes();
            self.dirty = true;
            self.go();
            self.draw(K::Dock);
            self.recheck();
            if any(&[Size, Mons]) { timer(self.ctl, T::Sharp, 250) }
        }
        if any(&[Badge]) { self.tags_up() }
        if any(&[Run]) { self.runs_up() }
        if any(&[BDesk]) { self.desks_on() }
        if any(&[BBatt, BLang]) { self.gear_up() }
        if any(&[Near]) { self.near_up(); if self.fly == Some(K::Icons) { self.icons_fill() } }
        if any(&[Glow]) { if opts::on(Glow) { self.glow_ask() } if self.fly == Some(K::Sound) { self.sound_fit() } }
        if any(&[Mark, Call]) { if !opts::on(Call) { self.calls.clear() } self.dirty = true; self.go() }
        if any(&[PanelEdge, Panel]) { self.panel_close(); let low = panel_low(); for b in &self.bays { b.strips(low) } }
        if any(&[Tuck]) { timer(self.ctl, T::Room, 250) }
        if any(&[Desk]) { self.recheck() }
        if any(&[Hide, Tuck, Over, PanelEdge, Panel]) { for b in &mut self.bays { b.peek = false } self.recheck() }
        // cat umbli la el, dockul se arata, oricat de ascuns ar fi de obicei
        if !moved && any(&[Size, Gap, Space, Round, BStart, BFind, BDesk, BTray, BLang, BSound, BBatt, BClock, Near, Date, Mark, Badge, Dark, Accent, Blur, Running]) { self.glance() }
        if any(&[Hover, HoverSize, HoverPlay]) { self.hover_close() }
        if any(&[Clock, Stats, Music]) { self.widgets(); self.stat_arm(); self.draw(K::Clock); self.stat_tick() }
        if any(&[Clock, Sky]) && self.sky.is_none() { self.weather() }
        if any(&[H12, Fahr, Sky, Week]) { self.draw(K::Clock); if self.open { self.draw(K::Panel) } for k in [K::Cal, K::Wx] { if self.fly == Some(k) { self.draw(k) } } }
        if any(&[WSize]) { self.place_widgets() }
        if any(&[See]) { self.stats_fit(); self.stat_tick() }
        if any(&[Every]) { self.stat_arm() }
        if any(&[Lyrics]) { self.lyr.clear(); self.lyr_for.clear() }
        if any(&[Rest, Lyrics, Music]) { self.media_tick() }
        if any(&[Hot, VolKeys]) { self.hot_keys() }
        if any(&[WinV]) { if opts::on(WinV) { clip::start() } else { self.clips_close(true); clip::stop() } }
        if any(&[Bin]) { sys::bin_ours(opts::on(Bin)) }
        if any(&[Check]) { self.news_minute() }
    }
    fn glance(&mut self) {
        let i = self.here();
        if !self.bays[i].has || self.bays[i].on && !self.bays[i].peek || edge::hide() == 1 { return }
        self.bays[i].peek = true;
        self.recheck();
        timer(self.ctl, T::Peek, 1400);
    }
    /// Dockul a iesit din ecran: trece pe latura cea noua si revine.
    pub(super) fn moved(&mut self) {
        let Some(s) = self.away_to.take() else { return };
        self.side = s;
        for b in &self.bays { b.dock.show(false) }
        self.dock_fit();
        self.homes();
        self.go();
        self.recheck();
        self.glance();
        self.place_widgets();
    }
    /// Totul se deseneaza din nou, cu alta culoare sau alta sticla.
    fn repaint(&mut self) {
        self.sw.ring = None;
        self.blur();
        let open: Vec<K> = KS.into_iter().filter(|k| *k != K::Tip && *k != K::Dock && self.glass(*k).is_some_and(|g| g.shown.get())).collect();
        for k in open { self.draw(k) }
        self.draw(K::Dock);
    }
    /// Scurtatura de cautare si tastele de volum.
    pub(super) fn hot_keys(&mut self) {
        unsafe {
            for i in 1..5 { let _ = UnregisterHotKey(Some(self.ctl), i); }
            let want = opts::n(S::Hot) as usize;
            let mut got = 0;
            if want < 3 { for i in [want, 0, 2, 3] { if RegisterHotKey(Some(self.ctl), 1, HOTS[i].0 | MOD_NOREPEAT, VK_SPACE.0 as u32).is_ok() { got = i + 1; break } } }
            self.hot = if got > 0 { HOTS[got - 1].1 } else { "" };
            let _ = SetPropW(self.ctl, w!("Abur.cautare"), Some(HANDLE(got as _)));
            // tastele de volum vin la noi, deci indicatorul Windows nu mai apare peste dock
            if opts::on(S::VolKeys) { for (i, k) in [VK_VOLUME_UP, VK_VOLUME_DOWN, VK_VOLUME_MUTE].into_iter().enumerate() { let _ = RegisterHotKey(Some(self.ctl), 2 + i as i32, HOT_KEY_MODIFIERS(0), k.0 as u32); } }
        }
    }
    /// Cat e punctul asta de departe pe lungul dockului.
    pub(super) fn on_line(&self, p: (f32, f32)) -> f32 { if self.bays[self.cur].side.up() { p.1 } else { p.0 } }
    /// Meniu deschis din dock, spre mijlocul ecranului.
    pub(super) fn dock_pick(&self, m: &[(String, bool)]) -> Option<usize> {
        use crate::menu::Way;
        let b = &self.bays[self.cur];
        let (z, p, d) = (b.zone(self.tw), sys::cursor(), (7. * b.mon.s) as i32);
        let (way, at) = match b.side {
            edge::Side::Bottom => (Way::Up, POINT { x: p.x, y: z.top - d }), edge::Side::Top => (Way::Down, POINT { x: p.x, y: z.bottom + d }),
            edge::Side::Left => (Way::Right, POINT { x: z.right + d, y: p.y }), edge::Side::Right => (Way::Left, POINT { x: z.left - d, y: p.y }),
        };
        crate::menu::pick_way(&self.g, self.ctl, m, way, Some(at))
    }

    // ---------- iconite clare la orice marime ----------
    /// Iconita din dock. Cea mare, daca a venit; pana atunci cea obisnuita.
    pub(super) fn face(&self, key: &str) -> Option<Option<&Pix>> {
        let big = if self.dpx > 0 { self.icons.get(&crisp(key)).and_then(|p| p.as_ref()) } else { None };
        big.map(Some).or_else(|| self.icons.get(key).map(|p| p.as_ref()))
    }
    /// Un dock marit cere iconite mai mari, o singura data, dupa ce te-ai oprit din tras.
    pub(super) fn sharpen(&mut self) {
        stop(self.ctl, T::Sharp);
        let most = self.bays.iter().filter(|b| b.has).map(|b| b.dock.s).fold(0., f32::max);
        let px = (32. * most).ceil() as i32;
        let want = if px > (32. * self.big()) as i32 + 1 { px } else { 0 };
        if want != self.dpx {
            // cele vechi raman pana vin altele, daca erau tot mari
            if want == 0 { self.icons.retain(|k, _| !k.starts_with(BIG)) }
            self.asked.retain(|k| !k.starts_with(BIG)); self.lost.retain(|k, _| !k.starts_with(BIG));
            self.dpx = want;
            self.dirty = true; self.go(); self.draw(K::Dock);
        }
        if want == 0 { return }
        let keys: Vec<String> = self.items.iter().map(|i| i.key.clone()).filter(|k| self.asked.insert(crisp(k))).collect();
        if keys.is_empty() { return }
        std::thread::spawn(move || {
            let mut v = apps::ask_icons(keys.clone(), want);
            for k in keys { if !v.iter().any(|x| x.0 == k) { v.push((k, None)) } }
            post(Ui::Icons(v.into_iter().map(|x| (crisp(&x.0), x.1)).collect()))
        });
    }

    // ---------- widgeturile ----------
    /// Fiecare la locul lui, la marimea aleasa. Distantele fata de coltul cel mai apropiat cresc odata cu ele, ca sa
    /// nu se calce unul pe altul.
    pub(super) fn place_widgets(&mut self) {
        let (m, s, big) = (self.bays[0].mon.m, self.bays[0].mon.s, opts::n(S::WSize));
        let b = big as f32 / 100.;
        self.st.drives(opts::n(S::See));
        let tall = self.stat_h();
        let x = m.right - ((290. * b + 24.) * s) as i32;
        let mut y = m.top + (24. * s) as i32;
        let mut at = vec![];
        for (k, h) in DESK.into_iter().zip([124., tall, 148.]) {
            let mut sp = self.cfg.spots.entry(format!("{k:?}")).or_insert(Spot { x, y, on: true, z: big }).clone();
            let was = if sp.z > 0 { sp.z as f32 / 100. } else { 1. };
            // monitorul pe care l-ai pus poate fi scos: pana revine, sta pe cel principal
            let r = RECT { left: sp.x + 20, top: sp.y + 10, right: sp.x + 200, bottom: sp.y + 80 };
            let lost = unsafe { MonitorFromRect(&r, MONITOR_DEFAULTTONULL) }.is_invalid();
            if lost { (sp.x, sp.y) = (x, y) }
            y += ((h + 12.) * s * b) as i32;
            let mon = &self.bays[self.bay_at(POINT { x: sp.x + 145, y: sp.y + 60 })].mon;
            let (m, s) = (mon.m, mon.s);
            if !lost && was != b { (sp.x, sp.y) = grown((sp.x, sp.y), (290. * s, h * s), was, b, m) }
            let g = self.glass(k).unwrap();
            let new = g.s != s * b;
            g.scale(s * b);
            at.push((k, RECT { left: sp.x, top: sp.y, right: sp.x + (290. * s * b) as i32, bottom: sp.y + (h * s * b) as i32 }, new));
        }
        self.clear_way(&mut at);
        for (k, to, new) in at {
            let busy = self.glide.iter().position(|g| g.0 == k).map(|i| self.glide.swap_remove(i)).is_some();
            let from = self.stats.h;
            let grow = k == K::Stats && from != tall;
            if k == K::Stats { self.tall = None }
            let g = self.glass(k).unwrap();
            let was = g.rect();
            let far = (was.left, was.top) != (to.left, to.top);
            if (far || busy || grow) && !new && g.shown.get() && opts::pace() > 0. {
                if self.glide.is_empty() && !self.moving && !self.menu.live && !self.hov.live { self.then = std::time::Instant::now() }
                self.glide.push((k, [was.left, was.top, to.left, to.top], std::time::Instant::now()));
                if grow { self.tall = Some((from, tall)) }
            } else {
                if grow { let _ = g.size(290., tall); }
                g.place(to.left, to.top, HWND_BOTTOM);
                if grow { self.draw(k) }
            }
            if new { self.draw(k) }
        }
    }
    /// Widgetul cu cifre are alta inaltime. Marginea dinspre mijlocul ecranului se misca, iar cele lipite de ea o urmeaza.
    pub(super) fn stats_fit(&mut self) {
        let was = self.tall.map_or(self.stats.h, |t| t.1);
        self.st.drives(opts::n(S::See));
        let now = self.stat_h();
        let name = format!("{:?}", K::Stats);
        if let Some(sp) = self.cfg.spots.get(&name).cloned().filter(|_| was != now) {
            let mon = &self.bays[self.bay_at(POINT { x: sp.x + 145, y: sp.y + 60 })].mon;
            let s = mon.s * if sp.z > 0 { sp.z as f32 / 100. } else { 1. };
            let px = |v: f32| (v * s).round() as i32;
            let near: Vec<(K, i32, i32)> = [(K::Clock, 124.), (K::Music, 148.)].into_iter().filter_map(|(k, h)| { let p = self.cfg.spots.get(&format!("{k:?}"))?; ((p.x - sp.x).abs() < px(30.)).then(|| (k, p.y, p.y + px(h))) }).collect();
            let (by, v) = pushed((sp.y, sp.y + px(was)), px(now) - px(was), &near, px(30.), (mon.m.top + mon.m.bottom) / 2);
            if by != 0 { if let Some(p) = self.cfg.spots.get_mut(&name) { p.y += by } }
            for (k, d) in v { if let Some(p) = self.cfg.spots.get_mut(&format!("{k:?}")) { p.y += d } }
            self.cfg.save();
        }
        self.place_widgets();
    }
    /// Widgeturile se dau la o parte din fata dockului, toata coloana odata. Locul ales de tine ramane tinut minte.
    fn clear_way(&self, at: &mut [(K, RECT, bool)]) {
        for b in self.bays.iter().filter(|b| b.has) {
            let (z, d) = (b.zone(self.tw), (10. * b.mon.s) as i32);
            let over = |a: &RECT| a.left < z.right && a.right > z.left && a.top < z.bottom && a.bottom > z.top;
            let (x, y) = at.iter().filter(|a| over(&a.1)).fold((0, 0), |n: (i32, i32), a| match self.side {
                Side::Bottom => (0, n.1.min(z.top - d - a.1.bottom)), Side::Top => (0, n.1.max(z.bottom + d - a.1.top)),
                Side::Left => (n.0.max(z.right + d - a.1.left), 0), Side::Right => (n.0.min(z.left - d - a.1.right), 0),
            });
            if (x, y) == (0, 0) { continue }
            let m = b.mon.m;
            for a in at.iter_mut().map(|a| &mut a.1).filter(|a| a.left < m.right && a.right > m.left && a.top < m.bottom && a.bottom > m.top && a.left < z.right && a.right > z.left) { a.left += x; a.right += x; a.top += y; a.bottom += y }
        }
    }
    /// Un cadru din drumul lor: pornesc repede si se asaza incet.
    pub(super) fn glided(&mut self) {
        let long = 0.36 * opts::pace();
        for (k, p, t) in std::mem::take(&mut self.glide) {
            let n = if long > 0. { (t.elapsed().as_secs_f32() / long).min(1.) } else { 1. };
            let e = 1. - (1. - n).powi(4);
            let at = |a: i32, b: i32| a + ((b - a) as f32 * e).round() as i32;
            let tall = self.tall.filter(|_| k == K::Stats);
            let g = self.glass(k).unwrap();
            if let Some((a, b)) = tall { let _ = g.stretch(290., if n < 1. { a + (b - a) * e } else { b }); }
            let (w, h) = g.px();
            unsafe { let _ = SetWindowPos(g.hwnd, None, at(p[0], p[2]), at(p[1], p[3]), w, h, if tall.is_some() { SWP_NOZORDER | SWP_NOACTIVATE } else { SWP_NOSIZE | SWP_NOZORDER | SWP_NOACTIVATE }); }
            if tall.is_some() { self.draw(k); if n >= 1. { self.tall = None } }
            if n < 1. { self.glide.push((k, p, t)) }
        }
    }
}
/// Un widget, intre `me.0` si `me.1`, creste cu `d`: cu cat se muta el si cu cat fiecare din cele lipite de el. In
/// jumatatea de jos a ecranului creste in sus.
fn pushed(me: (i32, i32), d: i32, near: &[(K, i32, i32)], gap: i32, mid: i32) -> (i32, Vec<(K, i32)>) {
    let up = (me.0 + me.1) / 2 > mid;
    let mut v = near.to_vec();
    v.sort_by_key(|x| if up { -x.2 } else { x.1 });
    let (mut edge, mut out) = (if up { me.0 } else { me.1 }, vec![]);
    for (k, a, b) in v {
        if !(-4..=gap).contains(&if up { edge - b } else { a - edge }) { continue }
        out.push((k, if up { -d } else { d }));
        edge = if up { a } else { b };
    }
    (if up { -d } else { 0 }, out)
}
/// Coltul unui widget mutat de la marimea `was` la `now`. `size` e marimea lui obisnuita, in pixeli.
fn grown(p: (i32, i32), size: (f32, f32), was: f32, now: f32, m: RECT) -> (i32, i32) {
    let axis = |p: i32, n: f32, a: i32, b: i32| {
        let end = p as f32 + n * was;
        let to = if p as f32 + end < (a + b) as f32 { a as f32 + (p - a) as f32 * now / was } else { b as f32 - (b as f32 - end) * now / was - n * now };
        (to.round() as i32).min(b - (n * now) as i32).max(a)
    };
    (axis(p.0, size.0, m.left, m.right), axis(p.1, size.1, m.top, m.bottom))
}
pub(super) const BIG: &str = "\u{2}";
fn crisp(key: &str) -> String { format!("{BIG}{key}") }

#[cfg(test)]
mod tests {
    use super::*;
    #[test] fn neighbours_follow_the_stats() {
        // sus: ceasul sta, muzica vine dupa el; una pusa departe ramane
        assert_eq!(pushed((160, 332), -74, &[(K::Clock, 24, 148), (K::Music, 344, 492)], 30, 720), (0, vec![(K::Music, -74)]));
        assert_eq!(pushed((160, 332), 37, &[(K::Music, 600, 748)], 30, 720), (0, vec![]));
        // jos: marginea de jos ramane, iar cele de deasupra urca una dupa alta
        assert_eq!(pushed((1100, 1272), 37, &[(K::Clock, 800, 924), (K::Music, 936, 1084)], 30, 720), (-37, vec![(K::Music, -37), (K::Clock, -37)]));
    }
    #[test] fn widgets_keep_their_corner() {
        let m = RECT { left: 0, top: 0, right: 2560, bottom: 1440 };
        // lipit de dreapta sus: marginea creste odata cu el, iar cel de sub el ii face loc
        let (a, b) = (grown((2246, 24), (290., 124.), 1., 1.5, m), grown((2246, 160), (290., 172.), 1., 1.5, m));
        assert_eq!((a, b), ((2560 - 36 - 435, 36), (2560 - 36 - 435, 240)));
        assert!(a.1 + 186 <= b.1);
        // inapoi la loc
        assert_eq!(grown(b, (290., 172.), 1.5, 1., m), (2246, 160));
        // din stanga jos nu iese din ecran
        assert_eq!(grown((10, 1300), (290., 124.), 1., 1.6, m), (16, 1440 - 26 - 198));
    }
}
