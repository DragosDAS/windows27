//! Ferestrele unei aplicatii, cu imaginea lor vie, cat stai cu mouse-ul pe iconita ei din dock. Exista doar cat
//! sunt pe ecran: imaginile le deseneaza DWM, iar la inchidere se elibereaza tot.
use super::*;

pub struct Card { pub h: HWND, name: String, r: R, v: R, seen: bool }
/// `w` si `x`: latimea sticlei acum si mijlocul ei pe lungul dockului; `tw` si `to`: unde se duc; `k`: cat se vede din continut.
#[derive(Default)]
pub struct Hover { pub on: bool, pub live: bool, key: String, pub cards: Vec<Card>, x: f32, to: f32, w: f32, tw: f32, h: f32, k: f32, pics: Option<Pics>, away: u8, /** randul cu muzica, dedesubt */ pub play: bool }

const PAD: f32 = 8.;
const HEAD: f32 = 32.;
const GAP_: f32 = 4.;
const GONE: u32 = 130;
/// Randul cu ce canta, si cat de ingusta poate fi sticla cu el.
const PLAY: f32 = 42.;
const PLAY_W: f32 = 264.;

/// Aplicatia `src`, asa cum si-o spune lui Windows, e cea cu iconita `key` sau cu programul `exe`?
fn sings(src: &str, key: &str, exe: &str) -> bool {
    let (s, k) = (src.to_lowercase(), key.to_lowercase());
    let stem = |p: &str| { let n = p.rsplit(['\\', '/']).next().unwrap_or(p).to_lowercase(); n.strip_suffix(".exe").map_or(n.clone(), |n| n.into()) };
    if s.is_empty() { return false }
    if s == k || stem(&s) == stem(&k) || !exe.is_empty() && stem(&s) == stem(exe) { return true }
    // un profil de Chrome tine de Chrome; un site pus ca aplicatie are iconita lui
    s.strip_prefix(&k).is_some_and(|r| (r.starts_with('.') || r.starts_with('!')) && !r.contains("_crx_"))
}

impl App {
    fn hover_of(&self) -> Option<usize> { self.items.iter().position(|i| i.key == self.hov.key) }
    /// Canta ceva in aplicatia `i`, sau e doar pe pauza?
    fn plays(&self, i: usize) -> bool {
        if !opts::on(S::HoverPlay) { return false }
        let (Some(n), it) = (&self.now, &self.items[i]) else { return false };
        // cea care e chiar iconita muzicii castiga; abia apoi ne uitam la programul ferestrei
        if n.title.is_empty() { return false }
        sings(&n.src, &it.key, "") || it.wins.first().is_some_and(|h| sings(&n.src, &it.key, &sys::who(*h).exe)) && !self.items.iter().enumerate().any(|(j, o)| j != i && sings(&n.src, &o.key, ""))
    }
    fn hovers(&self, i: usize) -> bool { !self.items[i].wins.is_empty() || self.plays(i) }
    /// S-a schimbat melodia, sau s-a oprit.
    pub fn hover_media(&mut self) {
        if !self.hov.on { return }
        let Some(i) = self.hover_of() else { return };
        if !self.hovers(i) { self.hover_close() } else if self.plays(i) != self.hov.play { self.hover_fill(i, false) } else if self.hov.play { self.draw(K::Hover) }
    }
    /// Iconita de sub mouse s-a schimbat. Spune daca ferestrele ei sunt deja (sau raman) pe ecran.
    pub fn hover_next(&mut self, i: Option<usize>) -> bool {
        let some = i.filter(|i| self.hovers(*i));
        // oprite din setari apar doar cand tragi un fisier, ca sa ai unde sa-l lasi
        if !self.hov.on { if some.is_some() && opts::on(S::Hover) { timer(self.ctl, T::Show, opts::n(S::HoverWait).max(1) as u32) } else { stop(self.ctl, T::Show) } return false }
        match some { Some(i) => { if self.items[i].key != self.hov.key { self.hover_open(i) } true } None => { self.hover_close(); false } }
    }
    pub fn hover_open(&mut self, i: usize) {
        if self.drag.is_some() || self.menu.on || self.fly.is_some() || self.sw.on || !self.bays[self.cur].on || !self.hovers(i) { return }
        let first = !self.hov.on;
        if first { stop(self.ctl, T::HoverGone); self.hov = Default::default(); }
        self.tip.show(false);
        self.pop = self.cur;
        self.hov.on = true;
        self.hov.key = self.items[i].key.clone();
        self.hov.away = 0;
        self.hover_fill(i, first);
        timer(self.ctl, T::Show, 120);
    }
    /// Cartonasele aplicatiei `i`, toate pe un rand, cat de mari incap.
    fn hover_fill(&mut self, i: usize, first: bool) {
        let b = &self.bays[self.pop];
        let (m, s, up) = (b.mon.m, b.mon.s, b.side.up());
        let z = b.zone(self.tw);
        let most = (m.right - m.left - if up { z.right - z.left } else { 0 }) as f32 / s - 24.;
        let big = [0.75, 1., 1.4][opts::n(S::HoverSize) as usize];
        let wins = self.items[i].wins.clone();
        let asp: Vec<f32> = wins.iter().map(|h| { let (w, h) = sys::full_size(*h); w as f32 / h as f32 }).collect();
        let (mut ph, mut wide) = (0., vec![]);
        for h in [132f32, 116., 100., 84., 68., 56.].map(|h| (h * big).round()) {
            ph = h;
            wide = asp.iter().map(|a| (a * h).clamp(128f32.min(h * 1.5), h * 1.9).round() + 16.).collect();
            if wide.iter().sum::<f32>() + GAP_ * (wide.len() as f32 - 1.) + 2. * PAD <= most { break }
        }
        self.hov.cards.clear();
        let mut x = PAD;
        for ((h, cw), a) in wins.into_iter().zip(wide).zip(asp) {
            if x + cw + PAD > most { break }
            let r = r(x, PAD, cw, HEAD + ph + 8.);
            let (bw, bh) = (cw - 16., ph);
            let (vw, vh) = if a * bh <= bw { ((a * bh).round(), bh) } else { (bw, (bw / a).round()) };
            let v = R { x: r.x + 8. + ((bw - vw) / 2.).round(), y: r.y + HEAD + ((bh - vh) / 2.).round(), w: vw, h: vh };
            self.hov.cards.push(Card { h, name: sys::title_of(h), r, v, seen: true });
            x += cw + GAP_;
        }
        let b = &self.bays[self.pop];
        let at = b.along(self.icon_at(b, i, true)) as f32;
        let root = b.side.root();
        let play = self.plays(i);
        let v = &mut self.hov;
        v.play = play;
        let some = !v.cards.is_empty();
        (v.tw, v.h) = (if some { x - GAP_ + PAD } else { 0. }, 2. * PAD + if some { HEAD + ph + 8. } else { 0. } + if play { PLAY + if some { GAP_ } else { 0. } } else { 0. });
        // o fereastra ingusta sta la mijloc deasupra melodiei
        if play && v.tw < PLAY_W { let d = ((PLAY_W - v.tw) / 2.).round(); if some { for c in &mut v.cards { c.r.x += d; c.v.x += d } } v.tw = PLAY_W }
        let half = if up { v.h } else { v.tw } * s / 2.;
        let (a, e) = if up { (m.top as f32, m.bottom as f32) } else { (m.left as f32, m.right as f32) };
        v.to = at.clamp(a + half + 6. * s, (e - half - 6. * s).max(a + half + 6. * s));
        if first { (v.x, v.w, v.k) = (v.to, v.tw, 1.) } else { v.k = 0. }
        let (w, tw, h) = (v.w, v.tw, v.h);
        self.hover_w.scale(s);
        self.hover_w.hover = None;
        // suprafata se face o data, cat cea mai mare latime de pe drum
        let _ = self.hover_w.stretch(w.max(tw), h);
        let _ = self.hover_w.stretch(w, h);
        self.hov.pics = None;
        let px = |a: R| R { x: (a.x * s).round(), y: (a.y * s).round(), w: (a.w * s).round(), h: (a.h * s).round() };
        // la trecerea de pe alta iconita apar dupa ce sticla s-a asezat
        match Pics::new(self.sheet, if first { 40 } else { 90 }, 130) {
            Ok(mut p) => { for c in &mut self.hov.cards { c.seen = !(crate::grow::ours(c.h) && unsafe { IsIconic(c.h).as_bool() }) && p.add(c.h, px(c.v), 7. * s) } p.done(); self.hov.pics = Some(p) }
            Err(e) => crate::log(&format!("ferestre: {e}")),
        }
        self.hover_place();
        self.draw(K::Hover);
        if first {
            let _ = self.hover_w.pop(&self.g, true, 200, root);
            self.hover_w.show(true);
            unsafe { let _ = ShowWindow(self.sheet, SW_SHOWNOACTIVATE); }
        } else if !self.hov.live { self.hov.live = true; if !self.moving && !self.menu.live { self.then = std::time::Instant::now() } }
        #[cfg(feature = "probe")]
        crate::log(&format!("ferestre: {} de la {}, {} cu imagine, {}x{}", self.hov.cards.len(), self.items[i].name, self.hov.cards.iter().filter(|c| c.seen).count(), tw, h));
    }
    /// Imaginile stau imediat deasupra sticlei si merg odata cu ea.
    fn hover_place(&self) {
        let (v, s, b) = (&self.hov, self.hover_w.s, &self.bays[self.pop]);
        let (z, gap) = (b.zone(self.tw), 8. * s);
        let high = (v.h * s).ceil() as i32;
        let at = |w: f32| match b.side {
            Side::Bottom => ((v.x - w * s / 2.).round() as i32, z.top - (v.h * s + gap) as i32),
            Side::Top => ((v.x - w * s / 2.).round() as i32, z.bottom + gap as i32),
            Side::Left => (z.right + gap as i32, (v.x - v.h * s / 2.).round() as i32),
            Side::Right => (z.left - (w * s + gap).round() as i32, (v.x - v.h * s / 2.).round() as i32),
        };
        let (x, y) = at(v.tw);
        unsafe { let _ = SetWindowPos(self.sheet, Some(HWND_TOPMOST), x, y, (v.tw * s).ceil() as i32, high, SWP_NOACTIVATE); }
        let (x, y) = at(v.w);
        self.hover_w.place(x, y, self.sheet);
    }
    pub fn hover_step(&mut self, dt: f32) {
        let k = |t: f32| 1. - (-dt / t).exp();
        let v = &mut self.hov;
        let mut busy = ease(&mut v.x, v.to, k(0.05), 0.5);
        busy |= ease(&mut v.w, v.tw, k(0.05), 0.5);
        busy |= ease(&mut v.k, 1., k(0.07), 0.01);
        v.live = busy;
        let (w, h) = (v.w, v.h);
        let _ = self.hover_w.stretch(w, h);
        self.hover_place();
        self.draw(K::Hover);
    }
    /// Cat sunt pe ecran ne uitam din cand in cand unde e mouse-ul; cand pleaca de tot, se inchid.
    pub fn hover_tick(&mut self) {
        if !self.hov.on {
            if let Some(Act::Item(i)) = self.dock().hover { if !sys::button_down() || self.load.is_some() { self.hover_open(i) } }
            return;
        }
        let (c, s) = (sys::cursor(), self.hover_w.s);
        let (b, d) = (&self.bays[self.pop], (12. * s) as i32);
        let (icon, z) = (self.hover_of().map(|i| b.reach(self.icon_at(b, i, true), d)), b.zone(self.tw));
        let mut w = self.hover_w.rect();
        unsafe { let _ = InflateRect(&mut w, d, d); }
        match b.side { Side::Bottom => w.bottom = w.bottom.min(z.top), Side::Top => w.top = w.top.max(z.bottom), Side::Left => w.left = w.left.max(z.right), Side::Right => w.right = w.right.min(z.left) }
        let near = icon.into_iter().chain([w]).any(|r| unsafe { PtInRect(&r, c) }.as_bool());
        self.hov.away = if near { 0 } else { self.hov.away + 1 };
        if self.hov.away >= 3 || self.hov.away > 0 && sys::button_down() && self.load.is_none() { return self.hover_close() }
        let new: Vec<Option<String>> = self.hov.cards.iter().map(|c| Some(sys::title_of(c.h)).filter(|t| *t != c.name && !t.is_empty())).collect();
        if new.iter().any(|n| n.is_some()) { for (c, n) in self.hov.cards.iter_mut().zip(new) { if let Some(n) = n { c.name = n } } self.draw(K::Hover) }
        timer(self.ctl, T::Show, 120);
    }
    /// S-a schimbat ceva in dock: s-a inchis sau a aparut o fereastra.
    pub fn hover_again(&mut self) {
        if !self.hov.on { return }
        let Some(i) = self.hover_of().filter(|i| self.hovers(*i)) else { return self.hover_close() };
        if !self.items[i].wins.iter().copied().take(self.hov.cards.len().max(1)).eq(self.hov.cards.iter().map(|c| c.h)) || self.items[i].wins.len() != self.hov.cards.len() { self.hover_fill(i, false) }
    }
    pub fn hover_close(&mut self) {
        stop(self.ctl, T::Show);
        if !self.hov.on { return }
        self.hov.on = false;
        self.hov.live = false;
        self.hover_w.hover = None;
        let _ = self.hover_w.pop(&self.g, false, GONE as i64 - 10, self.bays[self.pop].side.root());
        if let Some(p) = &self.hov.pics { p.leave(GONE as i64 - 50) }
        timer(self.ctl, T::HoverGone, GONE);
        if self.bays.iter().any(|b| b.peek) { timer(self.ctl, T::Peek, 380) }
    }
    pub fn hover_gone(&mut self) {
        if self.hov.on { return }
        self.hover_w.show(false);
        unsafe { let _ = ShowWindow(self.sheet, SW_HIDE); }
        self.hov = Default::default();
        self.hover_w.free();
        timer(self.ctl, T::Trim, 5_000);
    }
    pub fn hover_pick(&mut self, i: usize) {
        let Some(h) = self.hov.cards.get(i).map(|c| c.h) else { return };
        self.hover_close();
        self.raise(h);
    }
    pub fn hover_shut(&mut self, i: usize) {
        if let Some(c) = self.hov.cards.get(i) { unsafe { let _ = PostMessageW(Some(c.h), WM_CLOSE, WPARAM(0), LPARAM(0)); } }
        timer(self.ctl, T::Check, 250);
    }
    pub fn v_hover(&self, c: &Ctx) {
        let v = &self.hov;
        // la un dock din margine sticla creste dinspre el, nu din mijloc
        let dx = ((self.hover_w.w - v.tw) * match self.bays[self.pop].side { Side::Left => 0., Side::Right => 1., _ => 0.5 }).round();
        let pic = self.icons.get(&v.key).and_then(|p| p.as_ref());
        c.ghost(r(0., 0., self.hover_w.w, v.h), v.k, || { if v.play { self.v_play(c, r(PAD + dx, v.h - PAD - PLAY, v.tw - 2. * PAD, PLAY)) } for (i, x) in v.cards.iter().enumerate() {
            let a = R { x: x.r.x + dx, ..x.r };
            let p = R { x: x.v.x + dx, ..x.v };
            let over = c.hit(a, Act::Pick(i)) || c.hover == Some(Act::End(i));
            if over { c.fill(a, 12., rgb(0xffffff, 0.15)) } else if x.h == self.active { c.fill(a, 12., rgb(0xffffff, 0.07)) }
            let call = self.calls.contains(&(x.h.0 as isize));
            if call { c.fill(r(a.x + 10., a.y + 13., 7., 7.), 3.5, CALL) }
            let tx = a.x + if call { 23. } else { 10. };
            c.text(&x.name, r(tx, a.y + 1., a.x + a.w - tx - if over { 34. } else { 10. }, 30.), 12.5, 550, WHITE, Al::L);
            c.fill(p, 7., rgb(0xffffff, 0.06));
            if !x.seen { if let Some(q) = pic { c.image(q, r(p.x + p.w / 2. - 16., p.y + p.h / 2. - 16., 32., 32.), 0.) } }
            if over {
                let b = r(a.x + a.w - 31., a.y + 4., 25., 25.);
                let h = c.hit(b, Act::End(i));
                c.fill(b, 12.5, if h { rgb(0xe5484d, 1.) } else { rgb(0xffffff, 0.14) });
                c.icon('\u{E711}', b, 9.5, WHITE);
            }
        } });
    }
    /// Ce canta in aplicatia asta, cu butoanele ei.
    fn v_play(&self, c: &Ctx, b: R) {
        let Some(n) = &self.now else { return };
        c.fill(b, 11., rgb(0xffffff, 0.07));
        let w = b.w - 12. - 3. * 32. - 12.;
        if n.artist.is_empty() { c.text(&n.title, r(b.x + 12., b.y, w, b.h - 1.), 12.5, 600, WHITE, Al::L) } else {
            c.text(&n.title, r(b.x + 12., b.y + 4., w, 18.), 12.5, 600, WHITE, Al::L);
            c.text(&n.artist, r(b.x + 12., b.y + 20., w, 17.), 11.5, 450, SOFT, Al::L);
        }
        for (i, (ic, a)) in [('\u{E892}', Act::Prev), (if n.playing { '\u{E769}' } else { '\u{E768}' }, Act::Play), ('\u{E893}', Act::Next)].into_iter().enumerate() {
            c.ibtn(r(b.x + b.w - 5. - (3 - i) as f32 * 32., b.y + 5., 32., 32.), ic, if i == 1 { 15. } else { 12.5 }, a, false);
        }
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    #[test] fn music_finds_its_app() {
        for (src, key, exe, ok) in [
            ("Spotify.exe", "Spotify", "", true), ("Spotify.exe", "SpotifyAB.SpotifyMusic_zpdnekdrzrea0!Spotify", "C:\\x\\Spotify.exe", true),
            ("SpotifyAB.SpotifyMusic_zpdnekdrzrea0!Spotify", "SpotifyAB.SpotifyMusic_zpdnekdrzrea0!Spotify", "", true),
            ("Chrome", "Chrome", "", true), ("Chrome.UserData.Profile1", "Chrome", "", true), ("Chrome._crx_abc", "Chrome", "", false), ("Chrome._crx_abc", "Chrome._crx_abc", "", true),
            ("vlc.exe", "{6D809377-6AF0-444B-8957-A3773F02200E}\\VideoLAN\\VLC\\vlc.exe", "", true), ("Chrome", "MSEdge", "C:\\x\\msedge.exe", false), ("", "", "", false),
        ] { assert_eq!(sings(src, key, exe), ok, "{src} {key}") }
    }
}
