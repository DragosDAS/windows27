//! Alt+Tab: ferestrele deschise, in ordinea in care le-ai folosit, cu imaginea lor vie.
use super::*;
use crate::keys::{self, Key};

pub struct Card { h: HWND, name: String, key: String, r: R, v: R, seen: bool }
#[derive(Default)]
pub struct Switch { pub on: bool, cards: Vec<Card>, sel: usize, at: POINT, pics: Option<Pics>, pub ring: Option<Ring>, pub mru: Vec<HWND> }

const PAD: f32 = 14.;
const HEAD: f32 = 36.;
const FADE: i64 = 110;

impl App {
    pub fn key(&mut self, k: Key, at: usize) {
        let n = self.sw.cards.len();
        match k {
            Key::Tasks => { if self.menu.on { self.start_close(false) } crate::task::open() }
            Key::Calc => { if self.menu.on { self.start_close(false) } crate::calc::win::open(true) }
            Key::Clips => self.clips_key(),
            // meniul deschis ramane in poza
            Key::Snip => crate::shot::open(0),
            // in ordinea din dock; dupa ultima iconita nu e nimic de facut
            Key::Nth => if at % 100 < self.items.len() {
                if self.menu.on { self.start_close(false) }
                if at < 100 { self.click(at) } else { self.launch(at - 100) }
            },
            Key::Start => { self.switch_end(); if self.menu.on { self.start_close(true) } else { self.start_open() } }
            Key::Files => { if self.menu.on { self.start_close(false) } sys::open("shell:AppsFolder\\Microsoft.Windows.Explorer") }
            Key::Next | Key::Prev if !self.sw.on => self.switch_begin(k == Key::Next),
            _ if !self.sw.on => {}
            Key::Next | Key::Right => self.switch_to((self.sw.sel + 1) % n),
            Key::Prev | Key::Left => self.switch_to((self.sw.sel + n - 1) % n),
            Key::Up | Key::Down => {
                // cea mai apropiata fereastra din randul vecin
                let a = self.sw.cards[self.sw.sel].r;
                let far = |r: &R| ((r.x + r.w / 2.) - (a.x + a.w / 2.)).abs();
                let row = self.sw.cards.iter().map(|c| c.r.y).filter(|y| if k == Key::Down { *y > a.y } else { *y < a.y }).min_by(|p, q| (p - a.y).abs().total_cmp(&(q - a.y).abs()));
                if let Some(i) = row.and_then(|y| (0..n).filter(|i| self.sw.cards[*i].r.y == y).min_by(|p, q| far(&self.sw.cards[*p].r).total_cmp(&far(&self.sw.cards[*q].r)))) { self.switch_to(i) }
            }
            Key::Go => self.switch_go(),
            Key::Cancel => self.switch_end(),
            Key::Shut => self.switch_shut(self.sw.sel),
        }
    }
    /// Tine minte ordinea in care au fost folosite ferestrele.
    pub fn used(&mut self, h: HWND) {
        let h = unsafe { GetAncestor(h, GA_ROOTOWNER) };
        self.sw.mru.retain(|x| *x != h);
        self.sw.mru.insert(0, h);
    }
    pub fn put_away(&mut self, h: HWND) { if let Some(i) = self.sw.mru.iter().position(|x| *x == h) { let x = self.sw.mru.remove(i); self.sw.mru.push(x) } }
    fn switch_list(&mut self) -> Vec<(HWND, String, String)> {
        let all = sys::order();
        self.sw.mru.retain(|h| all.contains(h));
        for h in &all { if !self.sw.mru.contains(h) { self.sw.mru.push(*h) } }
        // cele minimizate pot lipsi
        let min = opts::on(S::TabMin);
        self.sw.mru.iter().filter(|h| min || !unsafe { IsIconic(**h).as_bool() }).map(|h| (*h, sys::title_of(*h), self.items.iter().find(|i| i.wins.contains(h)).map(|i| i.key.clone()).unwrap_or_default())).collect()
    }
    fn switch_begin(&mut self, fwd: bool) {
        self.fly_close(); self.panel_close(); self.hover_close(); self.tip.show(false);
        if self.menu.on { self.start_close(false) }
        self.sw.on = true;
        self.pop = self.here();
        let s = self.spot().1;
        if s != self.switch_w.s {
            self.switch_w.scale(s);
            if let (Some(d), Ok(c)) = (self.sw.ring.take(), self.switch_w.body.Children()) { let _ = c.Remove(&d.vis); }
        }
        self.switch_fill();
        let n = self.sw.cards.len();
        if n == 0 { return self.switch_end() }
        let fg = unsafe { GetAncestor(GetForegroundWindow(), GA_ROOTOWNER) };
        let first = self.sw.cards[0].h == fg;
        self.sw.sel = if !fwd { n - 1 } else if first { 1 % n } else { 0 };
        self.sw.at = sys::cursor();
        // la o apasare scurta schimbam direct, fara sa clipeasca nimic pe ecran
        timer(self.ctl, T::Switch, 70);
    }
    /// Alege cea mai mare dimensiune la care incap toate.
    fn switch_fill(&mut self) {
        let list = self.switch_list();
        let (m, s) = self.spot();
        let (mw, mh) = ((m.right - m.left) as f32 / s * 0.88 - 2. * PAD, (m.bottom - m.top) as f32 / s * 0.84 - 2. * PAD);
        let (gap, asp): (f32, Vec<f32>) = (8., list.iter().map(|x| { let (w, h) = sys::full_size(x.0); w as f32 / h as f32 }).collect());
        let (mut rows, mut ph) = (vec![], 0.);
        let big = [0.75, 1., 1.3][opts::n(S::TabSize) as usize];
        for h in [176f32, 156., 136., 116., 96., 76., 60.].map(|h| (h * big).round()) {
            ph = h;
            rows = vec![vec![]];
            let mut x = 0.;
            for (i, a) in asp.iter().enumerate() {
                let w = (a * h).clamp(132., h * 2.1).round() + 16.;
                if x + w > mw && x > 0. { rows.push(vec![]); x = 0. }
                rows.last_mut().unwrap().push((i, x, w));
                x += w + gap;
            }
            if rows.len() as f32 * (HEAD + h + 8. + gap) - gap <= mh && (rows.len() <= 2 || h <= 136. * big) { break }
        }
        let wide = |r: &Vec<(usize, f32, f32)>| r.last().map_or(0., |l| l.1 + l.2);
        let w = rows.iter().map(wide).fold(0., f32::max);
        let mut list: Vec<Option<(HWND, String, String)>> = list.into_iter().map(Some).collect();
        self.sw.cards.clear();
        for (k, row) in rows.iter().enumerate() {
            let y = PAD + k as f32 * (HEAD + ph + 8. + gap);
            if y + HEAD + ph > mh + PAD + 8. { break }
            for &(i, x, cw) in row {
                let (h, name, key) = list[i].take().unwrap();
                let r = r((PAD + (w - wide(row)) / 2. + x).round(), y, cw, HEAD + ph + 8.);
                // imaginea isi pastreaza proportiile, la mijlocul locului ei
                let (bw, bh) = (cw - 16., ph);
                let (vw, vh) = if asp[i] * bh <= bw { ((asp[i] * bh).round(), bh) } else { (bw, (bw / asp[i]).round()) };
                let v = R { x: r.x + 8. + ((bw - vw) / 2.).round(), y: r.y + HEAD + ((bh - vh) / 2.).round(), w: vw, h: vh };
                self.sw.cards.push(Card { h, name, key, r, v, seen: true });
            }
        }
        let shown = self.sw.cards.iter().map(|c| c.r.y + c.r.h).fold(0., f32::max);
        if !self.sw.cards.is_empty() { let _ = self.switch_w.size(w + 2. * PAD, shown + PAD); }
        let k: Vec<String> = self.sw.cards.iter().map(|c| c.key.clone()).filter(|k| !k.is_empty()).collect();
        self.want_icons(k, 32);
    }
    pub fn switch_show(&mut self) {
        if !self.sw.on { return }
        #[cfg(feature = "probe")]
        let t = std::time::Instant::now();
        let first = !self.switch_w.shown.get();
        let (m, s) = self.spot();
        let (w, h) = self.switch_w.px();
        self.switch_w.hover = None;
        if self.sw.ring.is_none() {
            let go = || -> Result<Ring> { let r = Ring::new(&self.g, 13. * s)?; self.switch_w.body.Children()?.InsertAtTop(&r.vis)?; Ok(r) };
            match go() { Ok(d) => self.sw.ring = Some(d), Err(e) => crate::log(&format!("alt+tab: {e}")) }
        }
        let px = |a: R| R { x: (a.x * s).round(), y: (a.y * s).round(), w: (a.w * s).round(), h: (a.h * s).round() };
        self.sw.pics = None;
        match Pics::new(self.pics, 0, if first { FADE } else { 0 }) {
            Ok(mut p) => { for c in &mut self.sw.cards { c.seen = !(sys::class_of(c.h) == "AburFisiere" && unsafe { IsIconic(c.h).as_bool() }) && p.add(c.h, px(c.v), 7. * s) } p.done(); self.sw.pics = Some(p) }
            Err(e) => crate::log(&format!("alt+tab: {e}")),
        }
        self.switch_ring(false);
        self.draw(K::Switch);
        self.switch_w.place((m.left + m.right - w) / 2, (m.top + m.bottom - h) / 2, HWND_TOPMOST);
        if first { let _ = self.switch_w.fade(&self.g, FADE); }
        self.switch_w.show(true);
        unsafe { let _ = SetWindowPos(self.pics, Some(HWND_TOPMOST), (m.left + m.right - w) / 2, (m.top + m.bottom - h) / 2, w, h, SWP_NOACTIVATE | SWP_SHOWWINDOW); }
        timer(self.ctl, T::Hold, 150);
        #[cfg(feature = "probe")]
        {
            crate::log(&format!("alt+tab: {} ferestre, {} cu imagine, pregatit in {:?}", self.sw.cards.len(), self.sw.cards.iter().filter(|c| c.seen).count(), t.elapsed()));
        }
    }
    fn switch_ring(&self, glide: bool) {
        let (Some(d), Some(c), s) = (&self.sw.ring, self.sw.cards.get(self.sw.sel), self.switch_w.s) else { return };
        let a = c.r.inset(1.);
        let _ = d.to(&self.g, R { x: a.x * s, y: a.y * s, w: a.w * s, h: a.h * s }, glide);
    }
    pub fn switch_to(&mut self, i: usize) {
        #[cfg(feature = "probe")]
        crate::log(&format!("alt+tab ales {} din {}", i, self.sw.cards.len()));
        if i != self.sw.sel { self.sw.sel = i; self.switch_ring(true) } }
    /// Mouse-ul conteaza doar dupa ce l-ai miscat, nu pentru ca panoul a aparut sub el.
    pub fn switch_hover(&mut self, l: isize) {
        let p = sys::cursor();
        if p == self.sw.at { return }
        self.sw.at = p;
        let h = self.switch_w.at(self.switch_w.pt(l)).map(|x| x.1);
        if h == self.switch_w.hover { return }
        self.switch_w.hover = h;
        if let Some(Act::Win(i) | Act::Shut(i)) = h { self.switch_to(i) }
        self.draw(K::Switch);
    }
    /// Plasa de siguranta: daca eliberarea tastei Alt n-a ajuns la noi, nu ramanem pe ecran.
    pub fn switch_hold(&mut self) {
        if !self.sw.on { return }
        let out = unsafe { !PtInRect(&self.switch_w.rect(), sys::cursor()).as_bool() };
        if keys::held() && !keys::down(VK_MENU) { self.switch_go() } else if sys::button_down() && out { self.switch_end() } else { timer(self.ctl, T::Hold, 150) }
    }
    pub fn switch_go(&mut self) {
        let h = self.sw.cards.get(self.sw.sel).map(|c| c.h);
        self.switch_end();
        if let Some(h) = h { self.raise(h) }
    }
    pub fn switch_pick(&mut self, i: usize) { self.sw.sel = i; self.switch_go() }
    pub fn switch_shut(&mut self, i: usize) {
        if let Some(c) = self.sw.cards.get(i) { unsafe { let _ = PostMessageW(Some(c.h), WM_CLOSE, WPARAM(0), LPARAM(0)); } }
        timer(self.ctl, T::Check, 250);
    }
    /// S-a inchis sau a aparut o fereastra cat timp panoul e deschis.
    pub fn switch_again(&mut self) {
        if !self.sw.on || !self.switch_w.shown.get() { return }
        let had: Vec<HWND> = self.sw.cards.iter().map(|c| c.h).collect();
        let now = self.switch_list();
        if now.len() == had.len() && now.iter().all(|x| had.contains(&x.0)) { return }
        let keep = had.get(self.sw.sel).copied();
        let old = self.sw.sel;
        self.switch_fill();
        if self.sw.cards.is_empty() { return self.switch_end() }
        self.sw.sel = self.sw.cards.iter().position(|c| Some(c.h) == keep).unwrap_or(old.min(self.sw.cards.len() - 1));
        self.switch_show();
    }
    pub fn switch_end(&mut self) {
        if !self.sw.on { return }
        self.sw.on = false;
        keys::closed();
        stop(self.ctl, T::Switch); stop(self.ctl, T::Hold);
        self.sw.cards.clear();
        if self.switch_w.shown.get() {
            self.switch_w.show(false);
            unsafe { let _ = ShowWindow(self.pics, SW_HIDE); }
            self.sw.pics = None;
            self.switch_w.free();
            timer(self.ctl, T::Trim, 5_000);
        }
    }
    pub fn v_switch(&self, c: &Ctx) {
        for (i, x) in self.sw.cards.iter().enumerate() {
            let a = x.r;
            let over = c.hit(a, Act::Win(i)) || c.hover == Some(Act::Shut(i));
            let pic = self.icons.get(&x.key).and_then(|p| p.as_ref());
            let tx = if let Some(p) = pic { c.sprite(p, r(a.x + 6., a.y + 2., 32., 32.), 0.5625, 1.); a.x + 38. } else { a.x + 12. };
            c.text(&x.name, r(tx, a.y + 4., a.x + a.w - tx - if over { 36. } else { 10. }, 28.), 12.5, 550, WHITE, Al::L);
            if !x.seen {
                c.fill(x.v, 7., rgb(0xffffff, 0.07));
                if let Some(p) = pic { c.image(p, r(x.v.x + x.v.w / 2. - 16., x.v.y + x.v.h / 2. - 16., 32., 32.), 0.) }
            }
            if over {
                let b = r(a.x + a.w - 33., a.y + 6., 25., 25.);
                let h = c.hit(b, Act::Shut(i));
                c.fill(b, 12.5, if h { rgb(0xe5484d, 1.) } else { rgb(0xffffff, 0.14) });
                c.icon('\u{E711}', b, 9.5, WHITE);
            }
        }
    }
}
