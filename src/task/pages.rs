//! Paginile care se deschid din cartonasele de sus: procesorul pe nuclee, placa video, memoria pe placute, fiecare disc, reteaua.
use super::parts::{Live, KEEP};
use super::{rate, Tasks, FAINT};
use crate::app::tick;
use crate::gfx::*;

pub const CPU: u8 = 2;
pub const GPU: u8 = 3;
pub const RAM: u8 = 4;
pub const DISK: u8 = 5;
pub const NET: u8 = 6;
const VIO: Col = rgb(0xb9a5ff, 1.);
const GOLD: Col = rgb(0xe8c877, 0.75);
const GAP: f32 = 8.;
const fn w(a: f32) -> Col { rgb(0xffffff, a) }

fn pct(v: f32) -> String { format!("{:.0}%", v * 100.) }
fn gb(v: f32) -> String { if v >= 1000. { format!("{:.1} TB", v / 1024.) } else if v >= 99.5 { format!("{v:.0} GB") } else if v >= 0.95 { format!("{v:.1} GB") } else { format!("{:.0} MB", v * 1024.) } }
fn big(b: u64) -> String { gb(b as f32 / 1073741824.) }
fn cache(b: u64) -> String { if b == 0 { String::new() } else if b >= 1 << 20 { format!("{} MB", b >> 20) } else { format!("{} KB", b >> 10) } }
fn hz(m: f32) -> String { if m >= 1. { format!("{:.2} GHz", m / 1000.) } else { String::new() } }
fn count(n: u32) -> String { let s = n.to_string(); let mut o = String::new(); for (i, c) in s.chars().enumerate() { if i > 0 && (s.len() - i) % 3 == 0 { o.push(',') } o.push(c) } o }
fn link(b: u64) -> String { if b >= 1_000_000_000 { format!("{} Gbps", (b as f64 / 1e8).round() / 10.) } else { format!("{} Mbps", b / 1_000_000) } }
fn plural(n: usize, s: &str) -> String { format!("{n} {s}{}", if n == 1 { "" } else { "s" }) }
fn join(v: &[String], by: &str) -> String { v.iter().filter(|s| !s.is_empty()).cloned().collect::<Vec<_>>().join(by) }
/// Partile placii video, fara numere la coada si fara dubluri: din cinci "Copy" ramane cea mai ocupata.
fn engines(l: &Live) -> Vec<(String, f32, Vec<f32>)> {
    let Some(card) = &l.fixed.card else { return vec![] };
    let mut v: Vec<(String, f32, Vec<f32>)> = vec![];
    for (n, e) in card.parts.iter().zip(&l.engines) {
        let n = n.trim_end_matches(|c: char| c.is_ascii_digit()).trim_end_matches(['_', ' ']).replace('_', " ");
        let n = match n.as_str() { "" => "3D".into(), "OFA" => "Optical flow".into(), "JPEG Decode" => "JPEG decode".into(), _ => n };
        match v.iter_mut().find(|x| x.0 == n) { Some(x) => { x.1 = x.1.max(e.v); for (a, b) in x.2.iter_mut().zip(&e.h) { *a = a.max(*b) } } None => v.push((n, e.v, e.h.clone())) }
    }
    // ce foloseste lumea, intai
    let at = |n: &str| ["3D", "Compute", "Video decode", "Video encode", "Copy"].iter().position(|x| *x == n).unwrap_or(9);
    v.sort_by_key(|x| at(&x.0));
    v
}

impl Tasks {
    pub(super) fn v_page(&self, c: &Ctx) {
        let l = self.list();
        let k = 1. - (1. - self.turn).powi(3);
        let (x, y, n) = (l.x, l.y - self.y + (1. - k) * 12., l.w - if self.most() > 0. { 12. } else { 0. });
        c.inside(l, || c.ghost(l, k, || {
            self.tall.set(match self.page { CPU => self.p_cpu(c, x, y, n), GPU => self.p_gpu(c, x, y, n), RAM => self.p_ram(c, x, y, n), DISK => self.p_disk(c, x, y, n), _ => self.p_net(c, x, y, n) } - y + 6.)
        }));
    }
    /// Locul ramas gol jos se imparte graficelor: cat creste fiecare din cele `rows` randuri, cel mult `most`.
    fn grow(&self, rows: usize, most: f32) -> f32 {
        let (t, rows) = (self.tall.get(), rows.max(1) as f32);
        let v = if t > 0. { ((self.list().h - (t - self.grown.get())) / rows).clamp(0., most).floor() } else { 0. };
        self.grown.set(v * rows);
        v
    }
    fn soft(&self, c: Col) -> Col { Col { a: c.a * self.late, ..c } }
    fn card(&self, c: &Ctx, a: R) { c.fill(a, 14., w(0.065)) }
    /// Numele si, in dreapta, cifra mare cu graficul ei. Toate intorc unde se termina.
    fn p_head(&self, c: &Ctx, a: R, name: &str, sub: &str, late: &str, v: &str, h: &[f32]) -> f32 {
        let g = r(a.x + a.w - 190., a.y + 4., 190., 42.);
        c.graph(h, KEEP, g, 1., acc());
        let vw = self.g.measure(v, 24., 650) + 4.;
        c.text(v, r(g.x - vw - 14., a.y + 4., vw, 42.), 24., 650, WHITE, Al::R);
        let n = a.w - 190. - vw - 40.;
        c.text(name, r(a.x + 12., a.y + 2., n, 26.), 18., 650, WHITE, Al::L);
        c.text(sub, r(a.x + 12., a.y + 27., n, 20.), 13., 500, SOFT, Al::L);
        if !late.is_empty() { c.text(&format!("·  {late}"), r(a.x + 12. + self.g.measure(sub, 13., 500) + 7., a.y + 27., 120., 20.), 13., 500, self.soft(SOFT), Al::L) }
        a.y + 56.
    }
    /// Toate amanuntele, pe coloane; ce nu se stie nu apare.
    fn p_facts(&self, c: &Ctx, x: f32, y: f32, n: f32, v: &[(&str, String)]) -> f32 {
        let v: Vec<_> = v.iter().filter(|f| !f.1.is_empty()).collect();
        if v.is_empty() { return y }
        let k = ((self.gl.w / 205.) as usize).clamp(2, 6);
        let (t, h) = (n / k as f32, v.len().div_ceil(k) as f32 * 44. + 14.);
        self.card(c, r(x, y, n, h));
        for (i, (a, b)) in v.into_iter().enumerate() {
            let p = r(x + 14. + (i % k) as f32 * t, y + 9. + (i / k) as f32 * 44., t - 20., 18.);
            c.text(a, p, 12., 500, FAINT, Al::L);
            c.text(b, r(p.x, p.y + 17., p.w, 20.), 13.5, 600, WHITE, Al::L);
        }
        y + h + GAP
    }
    /// Cartonase egale: cate pe rand, si locul fiecaruia.
    fn p_grid(n: f32, k: usize, x: f32, y: f32, h: f32) -> (impl Fn(usize) -> R, f32) {
        let t = (n - GAP * (k as f32 - 1.)) / k as f32;
        (move |i: usize| r(x + (i % k) as f32 * (t + GAP), y + (i / k) as f32 * (h + GAP), t, h), h + GAP)
    }
    fn p_mini(&self, c: &Ctx, a: R, name: &str, v: &str, h: &[f32], col: Col) {
        self.card(c, a);
        c.text(name, r(a.x + 12., a.y + 7., a.w - 80., 20.), 12.5, 600, SOFT, Al::L);
        c.text(v, r(a.x + a.w - 112., a.y + 7., 100., 20.), 13., 650, WHITE, Al::R);
        c.graph(h, KEEP, r(a.x + 12., a.y + 31., a.w - 24., a.h - 41.), 1., col);
    }

    fn p_cpu(&self, c: &Ctx, x: f32, y: f32, n: f32) -> f32 {
        let (l, st) = (&self.snap.live, &self.snap.st);
        let (p, f) = (&l.fixed.cpu, &l.perf);
        let eco = p.cores.iter().filter(|c| c.eco).count();
        let kinds = if eco > 0 { format!("{} + {}", plural(p.cores.len() - eco, "performance core"), plural(eco, "efficient core")) } else { plural(p.cores.len(), "core") };
        let mut y = self.p_head(c, r(x, y, n, 0.), &p.name, &join(&[kinds, plural(l.threads.len(), "thread")], "  ·  "), &hz(l.speed), &pct(st.cpu), &st.hcpu);
        let k = match p.cores.len() { 0 => 1, n @ 1..=4 => n, 5..=8 => 4, 9..=16 => if n > 1100. { 8 } else { 4 }, 17..=36 => 6, _ => 8 };
        let more = self.grow(p.cores.len().div_ceil(k), 100.);
        let (at, step) = Self::p_grid(n, k, x, y, 92. + more);
        for (i, q) in p.cores.iter().enumerate() {
            let a = at(i);
            if a.y > self.gl.h || a.y + a.h < 0. { continue }
            let on: Vec<_> = q.on.iter().filter_map(|t| l.threads.get(*t)).collect();
            let m = on.len().max(1) as f32;
            let v = on.iter().map(|t| t.v).sum::<f32>() / m;
            // graficul nucleului e media firelor lui
            let h: Vec<f32> = (0..on.iter().map(|t| t.h.len()).min().unwrap_or(0)).map(|i| on.iter().map(|t| t.h[i]).sum::<f32>() / m).collect();
            self.card(c, a);
            let name = format!("{} {}", if q.eco { "E-core" } else if eco > 0 { "P-core" } else { "Core" }, i + 1);
            let nw = self.g.measure(&name, 12.5, 600) + 2.;
            c.text(&name, r(a.x + 12., a.y + 7., nw, 20.), 12.5, 600, WHITE, Al::L);
            let vw = self.g.measure(&pct(v), 13., 650) + 2.;
            c.text(&pct(v), r(a.x + a.w - 12. - vw, a.y + 7., vw, 20.), 13., 650, WHITE, Al::R);
            let speed = q.on.iter().filter_map(|t| l.mhz.get(*t)).fold(0f32, |a, b| a.max(*b));
            c.text(&hz(speed), r(a.x + 12. + nw + 8., a.y + 7.5, a.w - nw - vw - 40., 20.), 12., 500, self.soft(FAINT), Al::L);
            let two = on.len() > 1;
            c.graph(&h, KEEP, r(a.x + 12., a.y + 30., a.w - 24., if two { 34. } else { 52. } + more), 1., if q.eco { VIO } else { acc() });
            // firele, cate o bara
            if two {
                let t = (a.w - 24. - 12. * (on.len() - 1) as f32) / on.len() as f32;
                for (j, o) in on.iter().enumerate() {
                    let b = r(a.x + 12. + j as f32 * (t + 12.), a.y + 69. + more, t, 16.);
                    c.text(&pct(o.v), r(b.x + b.w - 36., b.y, 36., 16.), 11.5, 500, SOFT, Al::R);
                    c.bar(r(b.x, b.y + 6., b.w - 40., 4.), o.v, if q.eco { VIO } else { acc() });
                }
            }
        }
        y += p.cores.len().div_ceil(k) as f32 * step;
        let up = if crate::demo() { 15_840 } else { tick() / 1000 };
        let day = up / 86400;
        let nums: Vec<&str> = p.model.split(' ').filter(|s| s.chars().all(|c| c.is_ascii_digit())).collect();
        self.p_facts(c, x, y, n, &[
            ("Speed now", if l.speed > 0. { hz(l.speed) } else { "–".into() }), ("Base speed", hz(p.base as f32)), ("Processes", count(f.procs)), ("Running threads", count(f.threads)),
            ("Handles", count(f.handles)), ("Up time", format!("{}{}:{:02}:{:02}", if day > 0 { format!("{day}d ") } else { String::new() }, up / 3600 % 24, up / 60 % 60, up % 60)), ("Socket", if p.packs > 1 { format!("{} x {}", p.packs, p.socket) } else { p.socket.clone() }), ("Virtualization", if p.virt { "On" } else { "Off" }.into()),
            ("L1 cache", cache(p.cache[0])), ("L2 cache", cache(p.cache[1])), ("L3 cache", cache(p.cache[2])), ("Family, model, stepping", if nums.len() == 3 { nums.join(", ") } else { String::new() }),
            ("Motherboard", p.board.clone()), ("BIOS", p.bios.clone()),
        ])
    }

    fn p_gpu(&self, c: &Ctx, x: f32, y: f32, n: f32) -> f32 {
        let (l, st) = (&self.snap.live, &self.snap.st);
        let Some(g) = &l.fixed.card else { c.text("Abur could not find a graphics card with its own memory.", r(x + 12., y + 10., n - 24., 24.), 14., 500, SOFT, Al::L); return y + 50. };
        let (k, v) = (&l.card, l.nv.as_ref());
        let sub = join(&[format!("{:.0} GB", st.vram.1), if g.driver.is_empty() { String::new() } else { format!("driver {}", g.driver) }, if st.temp > 0 { format!("{}°C", st.temp) } else { String::new() }], "  ·  ");
        let mut y = self.p_head(c, r(x, y, n, 0.), &g.name, &sub, "", &pct(st.gpu), &st.hgpu);
        let e = engines(l);
        let more = self.grow(1 + e.len().div_ceil(4), 90.);
        let (at, step) = Self::p_grid(n, 2, x, y, 84. + more);
        for (i, s, t, h) in [(0, "Dedicated memory", st.vram, &l.hvram), (1, "Shared with RAM", l.shared, &l.hshared)] {
            let a = at(i);
            self.p_mini(c, a, s, "", h, VIO);
            c.text(&format!("{} of {}", gb(t.0), gb(t.1)), r(a.x + 120., a.y + 7., a.w - 132., 20.), 13., 650, WHITE, Al::R)
        }
        y += step;
        let (at, step) = Self::p_grid(n, 4, x, y, 74. + more);
        for (i, (s, v, h)) in e.iter().enumerate() { self.p_mini(c, at(i), s, &pct(*v), h, acc()) }
        y += e.len().div_ceil(4) as f32 * step;
        let nv = |f: &dyn Fn(&super::parts::Nv) -> String| v.map(f).unwrap_or_default();
        let mhz = |now: u32, top: u32| if now == 0 { String::new() } else if top > now { format!("{now} MHz, up to {top}") } else { format!("{now} MHz") };
        self.p_facts(c, x, y, n, &[
            ("Temperature", if st.temp > 0 { format!("{}°C", st.temp) } else { String::new() }),
            ("Power", nv(&|v| if v.watts > 0. { format!("{:.0} W of {:.0} W", v.watts, v.most) } else { String::new() })).or("Power", if k.power > 0. { format!("{} of its limit", pct(k.power)) } else { String::new() }),
            ("Fan", match (k.fan, v.and_then(|v| v.fan)) { (0, Some(0)) => "Stopped".into(), (0, None) => String::new(), (0, Some(p)) => format!("{p}%"), (r, Some(p)) => format!("{} rpm, {p}%", count(r)), (r, None) => format!("{} rpm", count(r)) }),
            ("Core clock", v.map_or_else(|| mhz(k.core, 0), |v| mhz(v.core, v.core_max))), ("Memory clock", mhz(v.map_or(k.mem, |v| v.mem), 0)),
            ("Memory bus", nv(&|v| if v.bus > 0 { format!("{}-bit", v.bus) } else { String::new() })), ("CUDA cores", nv(&|v| if v.cores > 0 { count(v.cores) } else { String::new() })),
            ("PCI Express", nv(&|v| if v.pcie.0 > 0 { format!("Gen {} x{}, up to Gen {}", v.pcie.0, v.pcie.1, v.pcie_max.0) } else { String::new() })),
            ("Driver", g.driver.clone()), ("Driver date", g.date.clone()), ("Video BIOS", v.map(|v| v.bios.clone()).filter(|b| !b.is_empty()).unwrap_or_else(|| g.bios.trim_start_matches("Version").into())), ("Location", if g.bus == u32::MAX { String::new() } else { format!("PCI bus {}", g.bus) }),
        ])
    }

    fn p_ram(&self, c: &Ctx, x: f32, y: f32, n: f32) -> f32 {
        let (l, st) = (&self.snap.live, &self.snap.st);
        let (m, f) = (&l.fixed.ram, &l.perf);
        let (used, all) = st.ram;
        let full: Vec<_> = m.sticks.iter().filter(|s| s.size > 0).collect();
        let kind = full.first().map_or("", |s| s.kind);
        // toate merg la viteza celei mai lente
        let mhz = full.iter().map(|s| s.mhz).filter(|v| *v > 0).min().unwrap_or(0);
        let name = format!("{} {kind}", if m.installed > 0 { format!("{} GB", m.installed >> 30) } else { format!("{all:.0} GB") });
        let sub = join(&[if mhz > 0 { format!("{mhz} MHz") } else { String::new() }, if full.is_empty() { String::new() } else { format!("{} of {} slots used", full.len(), m.sticks.len()) }, match m.channels { 1 => "single channel".into(), 2 => "dual channel".into(), 4 => "quad channel".into(), 8 => "8 channels".into(), _ => String::new() }], "  ·  ");
        let mut y = self.p_head(c, r(x, y, n, 0.), name.trim(), &sub, "", &pct(used / all.max(1.)), &l.hram);
        // ce e in ea acum
        let free = (all - used).max(0.);
        let kept = (f.cached as f32 / 1073741824.).min(free);
        self.card(c, r(x, y, n, 66.));
        let b = r(x + 14., y + 14., n - 28., 14.);
        c.fill(b, 7., w(0.12));
        c.fill(r(b.x, b.y, (b.w * (used + kept) / all.max(1.)).max(14.), b.h), 7., Col { a: 0.5, ..VIO });
        c.fill(r(b.x, b.y, (b.w * used / all.max(1.)).max(14.), b.h), 7., acc());
        let mut tx = b.x;
        for (s, v, col) in [("In use", used, acc()), ("Kept for speed, free when needed", kept, Col { a: 0.6, ..VIO }), ("Free", free - kept, w(0.25))] {
            let t = format!("{s}  {}", gb(v));
            c.fill(r(tx, y + 43., 8., 8.), 4., col);
            let tw = self.g.measure(&t, 12.5, 550) + 2.;
            c.text(&t, r(tx + 14., y + 37., tw, 20.), 12.5, 550, SOFT, Al::L);
            tx += tw + 36.;
        }
        y += 66. + GAP;
        // placutele, in ordinea locurilor de pe placa
        if !m.sticks.is_empty() {
            let k = match m.sticks.len() { n @ 1..=4 => n.max(2), 5..=6 => 3, _ => 4 };
            let (at, step) = Self::p_grid(n, k, x, y, 142.);
            for (i, s) in m.sticks.iter().enumerate() {
                let a = at(i);
                self.card(c, a);
                let p = r(a.x + 12., a.y + 13., (a.w - 24.).min(230.), 27.);
                let on = s.size > 0;
                c.fill(p, 4., if on { Col { a: 0.2, ..acc() } } else { w(0.04) });
                if on { c.line(p.inset(0.5), 3.5, 1., Col { a: 0.35, ..acc() }) } else { c.line(p.inset(0.5), 3.5, 1., w(0.14)) }
                if on {
                    let t = (p.w - 12. - 7. * 4.) / 8.;
                    for j in 0..8 { c.fill(r(p.x + 6. + j as f32 * (t + 4.), p.y + 5., t, 11.), 1.5, rgb(0x0e1a2a, 0.75)) }
                    let pins = (p.w / 5.) as usize;
                    for j in 1..pins { if j != pins * 11 / 20 { c.fill(r(p.x + j as f32 * 5., p.y + 21., 3., 4.), 0.5, GOLD) } }
                }
                let t = |s: &str, dy: f32, size: f32, wt: u32, col: Col| c.text(s, r(a.x + 12., a.y + dy, a.w - 24., 22.), size, wt, col, Al::L);
                if !on { t("Empty slot", 48., 15., 600, FAINT); t(&s.slot, 70., 12.5, 500, FAINT); continue }
                t(&format!("{} {}", big(s.size).replace(".0 ", " "), s.kind), 46., 16., 650, WHITE);
                let sw = self.g.measure(&s.slot, 12., 500) + 2.;
                c.text(&s.slot, r(a.x + a.w - 12. - sw, a.y + 47., sw, 22.), 12., 500, FAINT, Al::R);
                t(&join(&[if s.mhz > 0 { format!("{} MHz", s.mhz) } else { String::new() }, if s.volt > 0 { format!("{:.2} V", s.volt as f32 / 1000.) } else { String::new() }], "  ·  "), 68., 13., 600, WHITE);
                t(&s.maker, 90., 12.5, 550, SOFT);
                t(&s.part, 110., 12., 500, FAINT);
            }
            y += m.sticks.len().div_ceil(k) as f32 * step;
        }
        let same = |f: &dyn Fn(&super::parts::Stick) -> String| { let mut v: Vec<String> = full.iter().map(|s| f(s)).collect(); v.dedup(); if v.len() == 1 { v.remove(0) } else { String::new() } };
        let rated = full.iter().map(|s| s.rated).filter(|v| *v > 0).min().unwrap_or(0);
        let packed = self.snap.gs.iter().find(|g| g.key == "memory compression").map_or(0, |g| g.ps.iter().map(|p| p.all).sum());
        self.p_facts(c, x, y, n, &[
            ("In use", gb(used)), ("Available", gb(free)), ("Cached", big(f.cached)), ("Compressed", if packed > 0 { big(packed) } else { String::new() }),
            ("Committed", format!("{} of {}", big(f.commit), big(f.limit))), ("Paged pool", big(f.paged)), ("Non-paged pool", big(f.fixed)), ("Reserved by hardware", if m.installed > 0 { format!("{:.0} MB", (m.installed as f32 / 1048576. - all * 1024.).max(0.)) } else { String::new() }),
            ("Speed", if mhz > 0 { format!("{mhz} MHz") } else { String::new() }), ("Fastest the sticks allow", if rated > 0 && rated != mhz { format!("{rated} MHz") } else { String::new() }), ("Form factor", same(&|s| s.form.into())), ("Error correction", if m.ecc { "Yes" } else { "No" }.into()), ("Most this board takes", if m.max > 0 { format!("{} GB", m.max >> 30) } else { String::new() }),
        ])
    }

    fn p_disk(&self, c: &Ctx, x: f32, mut y: f32, n: f32) -> f32 {
        let l = &self.snap.live;
        let more = self.grow(l.disks.len(), 90.);
        for d in l.disks.iter() {
            let Some(o) = l.io.iter().find(|o| o.id == d.id) else { continue };
            let vols = d.vols.len() as f32;
            let h = (60. + vols * 32.).max(100.) + more;
            let a = r(x, y, n, h);
            y += h + GAP;
            if a.y > self.gl.h || a.y + h < 0. { continue }
            self.card(c, a);
            let (nw, gw) = (150., ((n - 150.) * if n < 800. { 0.24 } else { 0.27 }).min(300.));
            let lw = n - nw - 2. * (gw + 16.) - 24.;
            let pic = match (d.kind, d.bus) { (_, "USB") => '\u{E88E}', _ => '\u{EDA2}' };
            c.icon(pic, r(a.x + 12., a.y + 12., 26., 34.), 20., SOFT);
            c.text(&d.name, r(a.x + 48., a.y + 9., lw - 40., 22.), 14.5, 650, WHITE, Al::L);
            c.text(&join(&[if d.bus.is_empty() { d.kind[..1].to_uppercase() + &d.kind[1..] } else { format!("{} {}", d.bus, d.kind) }, big(d.size), o.temp.map_or(String::new(), |t| format!("{t}°C"))], "  ·  "), r(a.x + 48., a.y + 30., lw - 40., 19.), 12.5, 500, SOFT, Al::L);
            for (i, v) in d.vols.iter().enumerate() {
                let t = r(a.x + 14., a.y + 56. + i as f32 * 32., lw - 10., 18.);
                let s = format!("{} free of {}", big(v.free), big(v.all));
                let sw = self.g.measure(&s, 12., 500) + 2.;
                c.text(&format!("{}:  {}", v.letter, if v.name.is_empty() { "Local Disk" } else { &v.name }), r(t.x, t.y, t.w - sw - 8., 18.), 12.5, 600, WHITE, Al::L);
                c.text(&s, r(t.x + t.w - sw, t.y, sw, 18.), 12., 500, FAINT, Al::R);
                let k = 1. - v.free as f32 / v.all.max(1) as f32;
                c.bar(r(t.x, t.y + 21., t.w, 4.), k, if k > 0.9 { rgb(0xff8f8f, 1.) } else { acc() });
            }
            let g = |i: f32| r(a.x + lw + 20. + i * (gw + 16.), a.y + 33., gw, h - 46.);
            let (p, q) = (g(0.), g(1.));
            c.text("Active time", r(p.x, a.y + 9., p.w, 20.), 12., 500, FAINT, Al::L);
            c.graph(&o.busy.h, KEEP, p, 1., acc());
            // amandoua la aceeasi scara: cel mai mult cat a mers in ultimul minut
            let top = o.hread.iter().chain(&o.hwrite).fold(1048576f32, |a, b| a.max(*b));
            c.text("Read", r(q.x, a.y + 9., 30., 20.), 12., 500, acc(), Al::L);
            c.text("Write", r(q.x + 36., a.y + 9., 40., 20.), 12., 500, VIO, Al::L);
            c.text(&rate(top), r(q.x + 76., a.y + 9., q.w - 76., 20.), 12., 500, FAINT, Al::R);
            c.graph(&o.hread, KEEP, q, top, acc());
            c.trace(&o.hwrite, KEEP, q, top, VIO);
            let t = ((h - 84.) / 2.).max(0.);
            for (i, (s, v)) in [("Active", pct(o.busy.v)), ("Read", rate(o.read)), ("Write", rate(o.write)), ("Response", if o.wait > 0. { format!("{:.1} ms", o.wait) } else { "–".into() })].into_iter().enumerate() {
                let b = r(a.x + n - nw + 12., a.y + t + 2. + i as f32 * 20., nw - 26., 20.);
                c.text(s, b, 12.5, 500, FAINT, Al::L);
                c.text(&v, b, 13., 600, WHITE, Al::R);
            }
        }
        y
    }

    fn p_net(&self, c: &Ctx, x: f32, mut y: f32, n: f32) -> f32 {
        let l = &self.snap.live;
        if l.nets.is_empty() { c.text("No network adapters.", r(x + 12., y + 10., n - 24., 24.), 14., 500, SOFT, Al::L); return y + 50. }
        let more = self.grow(l.nets.iter().filter(|d| d.up).count(), 160.);
        for d in &l.nets {
            let h = if d.up { 196. + more } else { 58. };
            let a = r(x, y, n, h);
            y += h + GAP;
            self.card(c, a);
            c.icon(if d.wifi { '\u{E701}' } else { '\u{E839}' }, r(a.x + 12., a.y + 12., 26., 34.), 18., if d.up { SOFT } else { FAINT });
            let s = if d.up { join(&[d.ip.clone(), link(d.speed)], "  ·  ") } else { "Not connected".into() };
            let sw = self.g.measure(&s, 13., 600) + 2.;
            c.text(&s, r(a.x + n - sw - 14., a.y + 10., sw, 20.), 13., 600, if d.up { WHITE } else { FAINT }, Al::R);
            c.text(&d.name, r(a.x + 48., a.y + 9., n - sw - 80., 22.), 14.5, 650, if d.up { WHITE } else { FAINT }, Al::L);
            c.text(&d.what, r(a.x + 48., a.y + 30., n - 64., 19.), 12.5, 500, FAINT, Al::L);
            if !d.up { continue }
            let t = (n - 28. - 16.) / 2.;
            for (i, (s, v, h, all, col)) in [("Receiving", d.down, &d.hdown, d.total.0, acc()), ("Sending", d.sent, &d.hsent, d.total.1, VIO)].into_iter().enumerate() {
                let b = r(a.x + 14. + i as f32 * (t + 16.), a.y + 58., t, 20.);
                let top = h.iter().fold(131072f32, |a, b| a.max(*b));
                c.text(s, b, 12.5, 600, SOFT, Al::L);
                c.text(&rate(v), b, 13., 650, WHITE, Al::R);
                c.graph(h, KEEP, r(b.x, b.y + 25., b.w, 76. + more), top, col);
                c.text(&format!("{} since the PC started", big(all)), r(b.x, b.y + 106. + more, b.w, 18.), 12., 500, FAINT, Al::L);
                c.text(&format!("scale {}", rate(top)), r(b.x, b.y + 106. + more, b.w, 18.), 12., 500, FAINT, Al::R);
            }
        }
        y
    }
}
/// A doua sursa, cand prima nu stie.
trait Or { fn or(self, k: &'static str, v: String) -> (&'static str, String); }
impl Or for (&'static str, String) { fn or(self, k: &'static str, v: String) -> (&'static str, String) { if self.1.is_empty() { (k, v) } else { self } } }

#[cfg(test)]
mod tests {
    use super::*;
    #[test] fn writes_numbers() {
        assert_eq!((count(7), count(1234), count(205328), count(1234567)), ("7".into(), "1,234".into(), "205,328".into(), "1,234,567".into()));
        assert_eq!((gb(0.02), gb(2.26), gb(930.2), gb(1862.)), ("20 MB".into(), "2.3 GB".into(), "930 GB".into(), "1.8 TB".into()));
        assert_eq!((link(1_000_000_000), link(2_500_000_000), link(866_000_000)), ("1 Gbps".into(), "2.5 Gbps".into(), "866 Mbps".into()));
        assert_eq!((cache(98304 << 10), cache(512 << 10), cache(0)), ("96 MB".into(), "512 KB".into(), String::new()));
    }
}
