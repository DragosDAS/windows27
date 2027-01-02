//! Cardul cu vremea pe ore si pe zile, deschis din ceasul de pe desktop.
use super::*;

pub const WW: f32 = 404.;
pub const WH: f32 = 462.;
/// cate ore incap
const HOURS: usize = 12;

fn unix() -> i64 { std::time::SystemTime::now().duration_since(std::time::UNIX_EPOCH).map_or(0, |d| d.as_secs() as i64) }

/// Vreme inventata, pentru poze.
#[cfg(feature = "probe")]
pub fn sample() -> net::Weather {
    let (t, c) = (unix() / 3600 * 3600, [61, 61, 3, 3, 2, 2, 1, 0, 0, 0, 1, 3]);
    let d = [(61, 6., -1., 80), (3, 7., 0., 20), (1, 9., 1., 0), (0, 11., 2., 0), (2, 10., 3., 0), (71, 2., -4., 60), (71, 0., -6., 70)];
    net::Weather {
        now: 3.4, code: 61, day: true, hi: 6., lo: -1., off: 7200,
        hours: (0..12).map(|i| net::Hour { t: t + i as i64 * 3600, temp: 3.4 - 2.6 * (i as f32 * 0.5).sin(), code: c[i], day: (7..19).contains(&((t / 3600 + 2 + i as i64) % 24)), rain: [80, 60, 30, 10, 0, 0, 0, 0, 0, 0, 0, 0][i] }).collect(),
        days: d.iter().enumerate().map(|(i, d)| net::Day { t: (t + 7200) / 86400 * 86400 - 7200 + i as i64 * 86400, code: d.0, hi: d.1, lo: d.2, rain: d.3 }).collect(),
    }
}

impl App {
    pub(super) fn sky_open(&mut self) { if self.cfg.city.is_empty() { self.search_open(true) } else { self.fly_open(K::Wx) } }
    /// Langa ceas: sub el, sau deasupra daca jos nu e loc.
    pub(super) fn sky_place(&mut self) {
        let (c, s) = (self.clock.rect(), self.clock.s);
        let m = self.spot().0;
        self.wx.scale(s);
        let _ = self.wx.size(WW, WH);
        let ((w, h), gap) = (self.wx.px(), (10. * s) as i32);
        let y = if c.bottom + gap + h <= m.bottom { c.bottom + gap } else { c.top - gap - h };
        self.wx.place(c.left.min(m.right - w - gap).max(m.left + gap), y.max(m.top + gap), HWND_TOPMOST);
        self.draw(K::Wx);
    }
    pub(super) fn v_wx(&self, c: &Ctx) {
        let pill = |c: &Ctx| c.pill(r(WW - 126., WH - 44., 110., 30.), "Change city", Act::City, false);
        let Some(k) = &self.sky else {
            c.text("Loading weather…", r(0., 0., WW, WH - 50.), 14., 500, SOFT, Al::C);
            return pill(c);
        };
        let (ic, name) = net::sky(k.code, k.day);
        c.icon(ic, r(18., 14., 52., 52.), 34., acc());
        c.text(&format!("{:.0}°", opts::deg(k.now)), r(80., 10., 90., 58.), 40., 400, WHITE, Al::L);
        c.text(&self.cfg.city, r(170., 16., WW - 190., 24.), 15., 650, WHITE, Al::R);
        c.text(&format!("{name}  ·  {:.0}° / {:.0}°", opts::deg(k.hi), opts::deg(k.lo)), r(170., 40., WW - 190., 22.), 13., 450, SOFT, Al::R);
        // ---------- ore ----------
        let now = unix();
        let box_ = r(12., 80., WW - 24., 96.);
        c.fill(box_, 16., rgb(0xffffff, 0.06));
        let cw = (box_.w - 8.) / HOURS as f32;
        for (i, h) in k.hours.iter().filter(|h| h.t + 3600 > now).take(HOURS).enumerate() {
            let x = box_.x + 4. + i as f32 * cw;
            let t = if i == 0 { "Now".into() } else { { let n = (h.t + k.off).rem_euclid(86400) / 3600; if opts::on(S::H12) { format!("{} {}", (n + 11) % 12 + 1, if n < 12 { "AM" } else { "PM" }) } else { format!("{n:02}") } } };
            c.text(&t, r(x, 87., cw, 18.), 11.5, if i == 0 { 650 } else { 450 }, if i == 0 { WHITE } else { SOFT }, Al::C);
            c.icon(net::sky(h.code, h.day).0, r(x, 106., cw, 24.), 15., acc());
            c.text(&format!("{:.0}°", opts::deg(h.temp)), r(x, 131., cw, 18.), 12.5, 600, WHITE, Al::C);
            if h.rain >= 10 { c.text(&format!("{}%", h.rain), r(x, 150., cw, 16.), 10.5, 500, Col { a: 0.95, ..acc() }, Al::C) }
        }
        // ---------- zile ----------
        let (lo, hi) = k.days.iter().fold((f32::MAX, f32::MIN), |a, d| (a.0.min(d.lo), a.1.max(d.hi)));
        let at = |v: f32| (v - lo) / (hi - lo).max(1.);
        let today = (now + k.off).div_euclid(86400);
        for (i, d) in k.days.iter().filter(|d| (d.t + k.off).div_euclid(86400) >= today).take(7).enumerate() {
            let y = 186. + i as f32 * 32.;
            let n = (d.t + k.off).div_euclid(86400);
            c.text(if n == today { "Today" } else { DAYS[(n + 4).rem_euclid(7) as usize] }, r(20., y, 92., 30.), 13.5, if n == today { 650 } else { 500 }, WHITE, Al::L);
            c.icon(net::sky(d.code, true).0, r(114., y, 30., 30.), 16., acc());
            if d.rain >= 10 { c.text(&format!("{}%", d.rain), r(144., y, 40., 30.), 11.5, 500, Col { a: 0.95, ..acc() }, Al::L) }
            c.text(&format!("{:.0}°", opts::deg(d.lo)), r(182., y, 36., 30.), 13., 450, SOFT, Al::R);
            let b = r(228., y + 12.5, 118., 5.);
            c.fill(b, 2.5, rgb(0xffffff, 0.1));
            let (p, q) = (at(d.lo) * b.w, at(d.hi) * b.w);
            c.fill(r(b.x + p.min(b.w - 5.), b.y, (q - p).max(5.), b.h), 2.5, acc());
            c.text(&format!("{:.0}°", opts::deg(d.hi)), r(350., y, 36., 30.), 13., 600, WHITE, Al::R);
        }
        c.text("Weather by Open-Meteo", r(20., WH - 44., 200., 29.), 11.5, 450, DIM, Al::L);
        pill(c);
    }
}
