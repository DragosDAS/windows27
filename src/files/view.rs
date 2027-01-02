//! Cum arata: asezarea in pagina, desenul ramei, al fisierelor si al barei de jos.
use super::*;
use windows::Win32::System::SystemInformation::GetSystemTimeAsFileTime;
use windows::Win32::System::Time::FileTimeToSystemTime;

pub const BAR_W: f32 = 620.;
pub const BAR_H: f32 = 120.;
pub const FADE: u64 = 180;
const CARD_H: f32 = 64.;
const DISK_H: f32 = 78.;
const ROW_H: f32 = 40.;
pub const LABEL: f32 = 44.;
pub const MON: [&str; 12] = ["Jan", "Feb", "Mar", "Apr", "May", "Jun", "Jul", "Aug", "Sep", "Oct", "Nov", "Dec"];
pub const INK: Col = rgb(0xffffff, 0.95);
pub const FAINT: Col = rgb(0xffffff, 0.66);
pub const fn w(a: f32) -> Col { rgb(0xffffff, a) }

// ---------- cuvinte si numere ----------
pub fn many(n: usize) -> String { if n == 1 { "1 item".into() } else { format!("{} items", thousands(n)) } }
fn thousands(n: usize) -> String { if n < 1000 { n.to_string() } else { format!("{},{:03}", n / 1000, n % 1000) } }
pub fn bytes(b: u64) -> String {
    if b < 1024 { return if b == 1 { "1 byte".into() } else { format!("{b} bytes") } }
    let (mut v, mut u) = (b as f64 / 1024., 0);
    while v >= 999.5 && u < 3 { v /= 1024.; u += 1 }
    let n = ["KB", "MB", "GB", "TB"][u];
    if v < 10. { let t = format!("{v:.1}"); format!("{} {n}", t.trim_end_matches(".0")) } else { format!("{v:.0} {n}") }
}
const DAY: u64 = 864_000_000_000;
fn now() -> u64 { let t = unsafe { GetSystemTimeAsFileTime() }; load::local((t.dwHighDateTime as u64) << 32 | t.dwLowDateTime as u64) }
fn parts(t: u64) -> SYSTEMTIME { let f = FILETIME { dwLowDateTime: t as u32, dwHighDateTime: (t >> 32) as u32 }; let mut s = SYSTEMTIME::default(); unsafe { let _ = FileTimeToSystemTime(&f, &mut s); } s }
pub fn when(t: u64) -> String {
    if t == 0 { return String::new() }
    let (n, s) = (now(), parts(t));
    let d = (n / DAY) as i64 - (t / DAY) as i64;
    let hm = format!("{:02}:{:02}", s.wHour, s.wMinute);
    match d { 0 => format!("today, {hm}"), 1 => format!("yesterday, {hm}"), _ => { let y = if s.wYear == parts(n).wYear { String::new() } else { format!(" {}", s.wYear) }; format!("{} {}{y}, {hm}", s.wDay, MON[(s.wMonth as usize).clamp(1, 12) - 1]) } }
}
fn group(t: u64, n: u64) -> String {
    let d = (n / DAY) as i64 - (t / DAY) as i64;
    let (y, this) = (parts(t).wYear, parts(n).wYear);
    match d { ..=0 => "Today".into(), 1 => "Yesterday".into(), 2..=6 => "Last 7 days".into(), 7..=29 => "Last 30 days".into(), _ if y == this => "This year".into(), _ => y.to_string() }
}
/// Folderele intai, apoi dupa ce ai ales; numele cu cifre vin in ordinea cifrelor (2 inainte de 10).
/// In Cos tipul lasa locul folderului de unde vine, iar in lista nu mai conteaza ce e folder: ultimul sters e primul.
pub fn sort(v: &mut Vec<Ent>, k: Look, bin: bool) {
    let mut a: Vec<(Vec<u16>, String, Ent)> = v.drain(..).map(|e| (sys::wide(&e.name), if k.by == 2 { if bin { e.sub.to_lowercase() } else { load::ext(&e.name) } } else { String::new() }, e)).collect();
    a.sort_by(|a, b| {
        let name = || unsafe { StrCmpLogicalW(PCWSTR(a.0.as_ptr()), PCWSTR(b.0.as_ptr())) }.cmp(&0);
        let o = match k.by { 1 => a.2.time.cmp(&b.2.time), 2 => a.1.cmp(&b.1), 3 => a.2.size.cmp(&b.2.size), _ => name() };
        let o = if k.down { o.reverse() } else { o };
        if bin && k.list { std::cmp::Ordering::Equal } else { b.2.dir.cmp(&a.2.dir) }.then(if a.2.disk.is_some() { a.2.path.cmp(&b.2.path) } else { o }).then_with(name)
    });
    v.extend(a.into_iter().map(|x| x.2));
}
fn grid(w: f32, min: f32, gap: f32) -> (usize, f32) { let n = ((w + gap) / (min + gap)).floor().max(1.); (n as usize, (w - gap * (n - 1.)) / n) }

impl Files {
    // ---------- asezare ----------
    pub fn layout(&mut self) {
        let l = self.lay();
        self.lw = l.w;
        self.settle(u64::MAX);
        self.reel_off(false);
        // bucatile vechi pleaca in acelasi cadru in care vin cele noi, deci nu clipeste nimic
        if let Ok(k) = self.flow.Children() { for (_, t) in self.tiles.drain() { let _ = k.Remove(&t.vis); } }
        self.hot = None;
        let (n, nd) = (self.ents.len(), self.ents.iter().filter(|e| e.dir).count());
        let mut v: Vec<Line> = vec![];
        let mut y = 0.;
        let head = |v: &mut Vec<Line>, y: &mut f32, t: String, a: usize, more: bool| { let h = if v.is_empty() { 30. } else { 46. }; v.push(Line { y: *y, h, kind: Kind::Head, a, b: a, text: t, more }); *y += h };
        if self.look.list && !self.pc() {
            y = 4.;
            for i in 0..n { v.push(Line { y, h: ROW_H, kind: Kind::Row, a: i, b: i + 1, text: String::new(), more: false }); y += ROW_H }
        } else {
            if nd > 0 {
                let pc = self.pc();
                let (c, _) = grid(l.w, 224., 12.);
                // multe foldere ar impinge fisierele de azi mult in jos: aratam doua randuri si restul la cerere
                let many = nd > c * 3 && n > nd;
                let shown = if many && !self.wide { c * 2 } else { nd };
                let t = if pc { "Drives".into() } else if many { format!("Folders\u{1}{}", if self.wide { "Show less".into() } else { format!("Show all {nd}") }) } else { "Folders".into() };
                head(&mut v, &mut y, t, 0, many);
                let h = if pc { DISK_H } else { CARD_H };
                let mut i = 0;
                while i < shown { let b = (i + c).min(shown); v.push(Line { y, h, kind: Kind::Card, a: i, b, text: String::new(), more: false }); y += h + 12.; i = b }
                y -= 12.;
            }
            let (c, cw) = grid(l.w, 170., 14.);
            let h = (cw * 108. / 186.).round() + LABEL;
            let days = self.look.by == 1 && self.seek.is_none();
            let today = now();
            let mut i = nd;
            if !days && n > nd { head(&mut v, &mut y, if self.seek.is_some() { "Files found" } else { "Files" }.into(), i, false) }
            let mut last = String::new();
            while i < n {
                let g = if days { group(self.ents[i].time, today) } else { String::new() };
                if g != last { if !last.is_empty() { y -= 14. } head(&mut v, &mut y, g.clone(), i, false); last = g.clone() }
                let mut b = i;
                while b < n && b - i < c && (!days || group(self.ents[b].time, today) == g) { b += 1 }
                v.push(Line { y, h, kind: Kind::Cell, a: i, b, text: String::new(), more: false });
                y += h + 14.;
                i = b;
            }
        }
        self.tall = if v.is_empty() { 0. } else { y + 66. };
        self.lines = v;
    }
    pub fn line_of(&self, i: usize) -> Option<usize> { let n = self.lines.partition_point(|l| l.b <= i); self.lines.get(n).filter(|l| l.a <= i && i < l.b).map(|_| n) }
    pub fn ent_shown(&self, i: usize) -> bool { self.line_of(i).is_some() }
    /// Locul unui fisier, fata de inceputul listei.
    pub fn cell(&self, n: usize, i: usize) -> R {
        let (x, k) = (&self.lines[n], (i - self.lines[n].a) as f32);
        match x.kind { Kind::Card => { let (_, c) = grid(self.lw, 224., 12.); r(k * (c + 12.), x.y, c, x.h) } Kind::Cell => { let (_, c) = grid(self.lw, 170., 14.); r(k * (c + 14.), x.y, c, x.h) } _ => r(0., x.y, self.lw, x.h) }
    }
    pub fn side_disks(&self) -> Vec<Disk> { self.disks.iter().filter(|d| !d.name.starts_with("Google Drive")).cloned().collect() }
    fn side_tall(&self) -> f32 { self.places.len() as f32 * 38. + 36. + self.side_disks().len() as f32 * 46. + if self.cfg.pins.is_empty() { 0. } else { 34. } }
    fn side_box(&self) -> R { let s = self.lay().side; r(s.x, s.y + 60., s.w, s.h - 68.) }
    pub fn side_most(&self) -> f32 { (self.side_tall() - self.side_box().h).max(0.) }
    /// Drumul pana aici: (nume, cale). La cautare intra si folderul in care cauti.
    pub fn crumbs(&self) -> Vec<(String, PathBuf)> {
        let d = self.dir();
        let mut v: Vec<(String, PathBuf)> = std::iter::successors(Some(d.to_path_buf()), |p| Some(places::above(p)).filter(|u| !u.as_os_str().is_empty())).skip(if self.seek.is_some() { 0 } else { 1 }).filter(|p| !p.as_os_str().is_empty()).map(|p| (self.name_of(&p), p)).collect();
        if !d.as_os_str().is_empty() || self.seek.is_some() { v.push(("This PC".into(), PathBuf::new())) }
        v.reverse();
        v
    }

    // ---------- campuri de scris ----------
    fn find_box(&self) -> R { let s = self.lay().side; r(s.x + 10., s.y + 12., s.w - 20., 38.) }
    fn tools_x(&self) -> f32 { let l = self.lay(); l.x + l.w - 78. - 2. * 50. }
    pub fn path_box(&self) -> R { let l = self.lay(); r(l.x - 2., 90., self.tools_x() - l.x - 14., 40.) }
    pub fn pen_box(&self) -> Option<R> {
        let Focus::Name(p) = &self.focus else { return None };
        let i = self.ents.iter().position(|e| e.path == *p)?;
        let n = self.line_of(i)?;
        let (c, l) = (self.cell(n, i), self.lay());
        let b = match self.lines[n].kind { Kind::Card => r(c.x + 61., c.y + 9., c.w - 70., 28.), Kind::Cell => r(c.x - 3., c.y + c.h - LABEL + 8., c.w + 6., 30.), _ => r(c.x + 38., c.y + 6., self.name_w() + 4., 28.) };
        Some(r(b.x + l.x, b.y + l.top - self.y, b.w, b.h))
    }
    pub fn ed_font(&self) -> (f32, u32, f32) { match &self.focus { Focus::Find => (13.5, 450, self.find_box().w - 70.), Focus::Path => (14.5, 500, self.path_box().w - 26.), Focus::Called => (14., 500, self.called_box().w - 24.), _ => (13., 600, self.pen_box().map_or(100., |b| b.w - 16.)) } }
    fn ed_x(&self) -> f32 { match &self.focus { Focus::Find => self.find_box().x + 38., Focus::Path => self.path_box().x + 13., Focus::Called => self.called_box().x + 12., _ => self.pen_box().map_or(0., |b| b.x + 8.) } }
    pub fn text_index(&self, p: (f32, f32)) -> usize { let (s, w, _) = self.ed_font(); self.ed.snap(self.g.index(&self.ed.s, p.0 - self.ed_x() + self.off, s, w)) }
    /// Textul cu ce e ales si cursorul; `a` e locul textului.
    pub fn v_edit(&self, c: &Ctx, a: R, hint: &str) {
        let (size, wgt, _) = self.ed_font();
        let t = &self.ed.s;
        let at = |i| a.x - self.off + self.g.caret(t, i, size, wgt);
        c.inside(r(a.x - 1., a.y, a.w + 2., a.h), || {
            let (x, y) = self.ed.sel();
            let (h, m) = (size * 1.5, a.y + a.h / 2.);
            if x != y { let l = at(x); c.fill(r(l, m - h / 2., at(y) - l, h), 3., Col { a: 0.42, ..acc() }) }
            if t.is_empty() { c.text(hint, a, size, 400, FAINT, Al::L) } else { c.text(t, r(a.x - self.off, a.y, 9000., a.h), size, wgt, WHITE, Al::L) }
            if self.lit { c.fill(r(at(self.ed.cur).round(), m - h / 2. + 1., 1.5, h - 2.), 0., acc()) }
        });
    }
    /// Doar bucata in care se scrie.
    pub fn chrome_ed(&mut self) {
        match &self.focus {
            Focus::List => {}
            Focus::Find => { let b = self.find_box(); self.chrome(Some(b)) }
            Focus::Path => { let b = self.path_box(); self.chrome(Some(b)) }
            Focus::Called => self.foot_fit(),
            Focus::Name(_) => {
                let (Some(b), l) = (self.pen_box(), self.lay()) else { return };
                if self.pen.as_ref().is_none_or(|t| (t.w - b.w).abs() > 0.5) {
                    let Ok(k) = self.over.Children() else { return };
                    if let Some(t) = self.pen.take() { let _ = k.Remove(&t.vis); }
                    self.pen = Tile::new(&self.g, b.w, b.h, self.gl.s).ok();
                    if let Some(t) = &self.pen { let _ = k.InsertAtTop(&t.vis); }
                }
                let Some(t) = &self.pen else { return };
                t.at(b.x - l.x + OUT, b.y - l.top + self.y);
                t.draw(&self.g, 0., 0., |c| {
                    let a = r(0., 0., b.w, b.h);
                    c.fill(a, 9., rgb(0x1b1d28, 1.)); c.line(a.inset(0.75), 8.5, 1.5, acc());
                    self.v_edit(c, r(8., 0., b.w - 16., b.h - 1.), "");
                });
            }
        }
    }

    // ---------- fisierele ----------
    pub fn paint_of(&mut self, i: usize) { if let Some(n) = self.line_of(i) { self.paint(n) } }
    pub fn paint(&mut self, n: usize) { self.stale.insert(n); }
    pub fn paint_now(&mut self, n: usize) {
        let (Some(t), Some(x)) = (self.tiles.get(&n), self.lines.get(n)) else { return };
        t.draw(&self.g, OUT, OUT - x.y, |c| self.v_part(c, n));
    }
    fn v_part(&self, c: &Ctx, n: usize) {
        let x = &self.lines[n];
        match x.kind {
            Kind::Head => {
                let (a, b) = x.text.split_once('\u{1}').unwrap_or((&x.text, ""));
                let y = x.y + x.h - 30.;
                c.text(a, r(0., y, 300., 20.), 13., 600, INK, Al::L);
                if !b.is_empty() { c.text(b, r(self.g.measure(a, 13., 600) + 14., y, 300., 20.), 12.5, 500, acc(), Al::L) }
            }
            Kind::Card => for i in x.a..x.b { self.v_card(c, i, self.cell(n, i)) },
            Kind::Cell => for i in x.a..x.b { self.v_cell(c, i, self.cell(n, i)) },
            Kind::Row => self.v_row(c, x.a, self.cell(n, x.a)),
        }
    }
    fn icon_of(&self, e: &Ent, dip: f32) -> Option<&Pix> { self.icons.get(&(load::icon_key(e), (dip * self.gl.s) as u32))?.as_ref() }
    fn away(&self, e: &Ent) -> bool { e.away() || self.online.contains(&e.path) }
    fn naming(&self, e: &Ent) -> bool { matches!(&self.focus, Focus::Name(p) if *p == e.path) }
    /// Ce e decupat sau ascuns se vede mai sters.
    fn strength(&self, e: &Ent) -> f32 { if self.cut.contains(&e.path) { 0.42 } else if e.attr & 2 != 0 { 0.6 } else { 1. } }
    fn aimed(&self, i: usize) -> bool { self.aim.as_ref().is_some_and(|a| a.1 == Some(i)) }
    fn v_card(&self, c: &Ctx, i: usize, b: R) {
        let (e, sel, hot, k) = (&self.ents[i], self.sel[i], self.hot == Some(i), self.strength(&self.ents[i]));
        c.fill(b, 16., if sel { Col { a: 0.22, ..acc() } } else { w(if hot { 0.11 } else { 0.055 }) });
        if sel || self.aimed(i) { c.line(b.inset(1.), 15., 2., acc()) } else { c.line(b.inset(0.5), 15.5, 1., w(0.07)) }
        let ic = r(b.x + 14., (b.y + (b.h - 42.) / 2.).round(), 42., 42.);
        if let Some(p) = self.icon_of(e, 42.) { c.sprite(p, ic, 1., k) }
        let (x, tw) = (b.x + 69., b.w - 69. - 12.);
        if let Some((free, all)) = e.disk {
            c.text(&e.name, r(x, b.y + 11., tw, 19.), 13.5, 600, INK, Al::L);
            self.v_bar(c, r(x, b.y + 36., tw - 4., 4.), free, all);
            return c.text(&format!("{} free of {}", bytes(free), bytes(all)), r(x, b.y + 46., tw, 18.), 12., 400, FAINT, Al::L);
        }
        if !self.naming(e) { c.text(&e.name, r(x, b.y + 13., tw, 19.), 13.5, 600, Col { a: 0.95 * k, ..WHITE }, Al::L) }
        let t = if self.seek.is_some() || self.bin() { if e.sub.is_empty() { "here".into() } else { e.sub.clone() } } else { self.counts.get(&e.path).map_or(String::new(), |n| if *n == 0 { "empty".into() } else { many(*n as usize) }) };
        self.v_away(c, e, &t, r(x, b.y + 32., tw, 18.), 12.5);
    }
    fn v_bar(&self, c: &Ctx, a: R, free: u64, all: u64) {
        let v = if all == 0 { 0. } else { 1. - free as f32 / all as f32 };
        c.fill(a, a.h / 2., w(0.14));
        // aproape plin: se vede
        let (p, q) = if v > 0.92 { (rgb(0xff9d8f, 1.), rgb(0xff7f9a, 1.)) } else { (acc(), rgb(0xb9a6ff, 1.)) };
        let f = r(a.x, a.y, (a.w * v).max(a.h), a.h);
        c.side(f, a.h / 2., p, q);
    }
    fn v_cell(&self, c: &Ctx, i: usize, b: R) {
        let (e, sel, hot, k) = (&self.ents[i], self.sel[i], self.hot == Some(i), self.strength(&self.ents[i]));
        let p = r(b.x, b.y, b.w, b.h - LABEL);
        if self.thumbs.get(&e.path).is_some_and(|t| t.on && t.pic.is_some()) { c.fill(p, 14., w(0.05)); self.v_pic(c, e, p); if hot && !sel { c.fill(p, 14., w(0.08)); c.line(p.inset(0.5), 13.5, 1., w(0.12)) } } else {
            c.fill(p, 14., w(if hot { 0.095 } else { 0.05 }));
            if let Some(q) = self.icon_of(e, 62.) { c.sprite(q, r((p.x + (p.w - 62.) / 2.).round(), (p.y + (p.h - 62.) / 2.).round(), 62., 62.), 1., k) }
            c.line(p.inset(0.5), 13.5, 1., w(if hot { 0.2 } else { 0.1 }));
        }
        if sel { c.line(p.inset(-1.), 15., 2., rgb(0x10131d, 1.)); c.line(p.inset(-3.25), 17.25, 2.5, acc()) }
        if self.naming(e) { return }
        c.text(show(e), r(b.x, p.y + p.h + 8., b.w, 18.), 13., 600, Col { a: 0.95 * k, ..WHITE }, Al::L);
        let t = if self.seek.is_some() || self.bin() { if e.sub.is_empty() { bytes(e.size) } else { format!("{} · {}", bytes(e.size), e.sub) } } else { bytes(e.size) };
        self.v_away(c, e, &t, r(b.x, p.y + p.h + 25., b.w, 17.), 12.);
    }
    /// Randul mic de sub nume; cu un nor in fata daca e doar in cloud.
    fn v_away(&self, c: &Ctx, e: &Ent, t: &str, a: R, size: f32) {
        let d = if self.away(e) { c.icon('\u{E753}', r(a.x, a.y + 0.5, 15., a.h), 12., FAINT); 20. } else { 0. };
        c.text(t, r(a.x + d, a.y, a.w - d, a.h), size, 400, FAINT, Al::L);
    }
    /// Miniatura cu tot ce sta pe ea: semnul de redare si durata.
    pub fn v_pic(&self, c: &Ctx, e: &Ent, p: R) {
        let Some((t, q)) = self.thumbs.get(&e.path).and_then(|t| t.pic.as_ref().map(|q| (t, q))) else { return };
        let o = p.hold(q.w as f32, q.h as f32);
        let d = if o.w < p.w - 1. || o.h < p.h - 1. { 8. } else { 14. };
        c.cover(q, o, d, self.strength(e));
        c.line(o.inset(0.5), d - 0.5, 1., w(0.1));
        if !load::is_video(&load::ext(&e.name)) { return }
        let g = r(p.x + 8., p.y + p.h - 27., 18., 18.);
        c.icon('\u{F5B0}', r(g.x + 0.5, g.y + 1., g.w, g.h), 13., rgb(0x000000, 0.45)); c.icon('\u{F5B0}', g, 13., WHITE);
        if t.len > 0 { let s = load::mmss(t.len); let tw = self.g.measure(&s, 11.5, 600) + 14.; let q = r(p.x + p.w - 8. - tw, p.y + p.h - 27., tw, 19.); c.fill(q, 7., rgb(0x08090f, 0.68)); c.text(&s, r(q.x, q.y - 0.5, q.w, q.h), 11.5, 600, WHITE, Al::C) }
    }
    /// Coloanele listei: (unde incep, cat de late, titlu, dupa ce sorteaza).
    fn cols(&self) -> Vec<(f32, f32, &'static str, u8)> {
        let (t, bin) = (self.lw, self.bin());
        let mut v = vec![(t - 104., 92., "Size", 3)];
        let mut x = t - 104.;
        // o cale are nevoie de mai mult loc decat un tip
        if t >= 640. { let n = if bin { (t * 0.27).clamp(164., 300.) } else { 164. }; x -= n + 12.; v.push((x, n, if bin { "Original location" } else if self.seek.is_some() { "Folder" } else { "Type" }, 2)) }
        if t >= 480. { x -= 164.; v.push((x, 152., if bin { "Deleted" } else { "Modified" }, 1)) }
        v.push((46., x - 46. - 16., "Name", 0));
        v
    }
    fn name_w(&self) -> f32 { self.cols().last().unwrap().1 }
    fn v_row(&self, c: &Ctx, i: usize, b: R) {
        let (e, sel, hot, k) = (&self.ents[i], self.sel[i], self.hot == Some(i), self.strength(&self.ents[i]));
        let m = r(b.x, b.y + 1., b.w, b.h - 2.);
        if sel { c.fill(m, 11., Col { a: 0.24, ..acc() }) } else if hot { c.fill(m, 11., w(0.08)) }
        if self.aimed(i) || sel && self.cur == Some(i) { c.line(m.inset(0.75), 10.5, 1.5, Col { a: if self.aimed(i) { 1. } else { 0.7 }, ..acc() }) }
        if let Some(p) = self.icon_of(e, 24.) { c.sprite(p, r(b.x + 11., b.y + 8., 24., 24.), 1., k) }
        for (x, tw, _, by) in self.cols() {
            let a = r(b.x + x, b.y, tw, b.h - 1.);
            match by {
                0 => if !self.naming(e) { let a = if self.away(e) { c.icon('\u{E753}', r(a.x + a.w - 16., a.y, 16., a.h), 12.5, FAINT); r(a.x, a.y, a.w - 24., a.h) } else { a }; c.text(show(e), a, 13.5, 500, Col { a: 0.95 * k, ..WHITE }, Al::L) },
                1 => c.text(&when(e.time), a, 12.5, 400, FAINT, Al::L),
                2 => c.text(&if self.seek.is_some() || self.bin() { if e.sub.is_empty() { "here".into() } else { e.sub.clone() } } else { load::kind(e) }, a, 12.5, 400, FAINT, Al::L),
                _ => if !e.dir || e.size > 0 { c.text(&bytes(e.size), a, 12.5, 400, FAINT, Al::R) },
            }
        }
    }

    // ---------- rama ----------
    pub fn chrome(&mut self, part: Option<R>) {
        let all = r(0., 0., self.gl.w, self.gl.h);
        let mut a = part.unwrap_or(all);
        // doua bucati care se ating devin una
        while let Some(i) = self.rects.iter().position(|b| a.x < b.x + b.w && b.x < a.x + a.w && a.y < b.y + b.h && b.y < a.y + a.h) {
            let b = self.rects.swap_remove(i);
            let (x, y) = (a.x.min(b.x), a.y.min(b.y));
            a = r(x, y, (a.x + a.w).max(b.x + b.w) - x, (a.y + a.h).max(b.y + b.h) - y);
        }
        self.rects.push(a);
    }
    pub fn chrome_now(&mut self, a: R) {
        // SAFETY: desenul citeste restul starii, nu sticla pe care o deseneaza.
        let gl = unsafe { &mut *(&mut self.gl as *mut Glass) };
        let me = &*self;
        let (x, y) = (a.x.max(0.), a.y.max(0.));
        let b = r(x, y, (a.x + a.w).min(gl.w) - x, (a.y + a.h).min(gl.h) - y);
        if b.w > 0. && b.h > 0. { gl.draw(&me.g, |c| me.v_chrome(c)) }
    }
    pub fn chrome_panel(&mut self) { if let Some(p) = self.lay().panel { self.chrome(Some(p)) } }
    fn v_chrome(&self, c: &Ctx) { self.v_side(c); self.v_top(c); self.v_head(c); self.v_foot(c); if let Some(p) = self.lay().panel { self.v_panel(c, p) } }
    fn card(&self, c: &Ctx, a: R) { c.fill(a, 18., w(0.055)); c.line(a.inset(0.5), 17.5, 1., w(0.065)) }
    fn btn(&self, c: &Ctx, a: R, ch: char, size: f32, f: F, on: bool, live: bool) {
        let h = c.hit(a, Act::F(f)) && live;
        if on || h { c.fill(a, 11., w(if on { 0.17 } else { 0.11 })) }
        c.icon(ch, a, size, w(if !live { 0.34 } else if h || on { 1. } else { 0.9 }));
    }
    fn v_side(&self, c: &Ctx) {
        let s = self.lay().side;
        self.card(c, s);
        let f = self.find_box();
        let on = self.focus == Focus::Find;
        let h = c.hit(f, Act::F(F::Find));
        c.fill(f, 12., rgb(0x000000, if on { 0.3 } else { 0.2 }));
        c.line(f.inset(0.5), 11.5, if on { 1.5 } else { 1. }, if on { Col { a: 0.8, ..acc() } } else { w(if h { 0.15 } else { 0.07 }) });
        c.icon('\u{E721}', r(f.x + 8., f.y, 26., f.h), 14., INK);
        let t = r(f.x + 38., f.y, f.w - 70., f.h - 1.);
        let full = self.seek.is_some() || on && !self.ed.s.is_empty();
        if on { self.v_edit(c, t, "Search here") } else if let Some(q) = &self.seek { c.text(q, t, 13.5, 450, INK, Al::L) } else { c.text("Search files", r(t.x, t.y, t.w + 26., t.h), 13.5, 400, FAINT, Al::L) }
        if full { self.btn(c, r(f.x + f.w - 31., f.y + 6., 26., 26.), '\u{E711}', 10., F::Wipe, false, true) }
        let b = self.side_box();
        c.inside(b, || {
            let mut y = b.y + 2. - self.sy;
            let shown = |a: R| -> Option<R> { let (t, e) = (a.y.max(b.y), (a.y + a.h).min(b.y + b.h)); (e > t).then(|| r(a.x, t, a.w, e - t)) };
            for (i, p) in self.places.iter().enumerate() {
                if p.pin && !self.places[i - 1].pin { c.text("Pinned", r(b.x + 21., y + 10., 180., 18.), 12., 400, FAINT, Al::L); y += 34. }
                let a = r(b.x + 10., y, b.w - 20., 38.);
                y += 38.;
                let Some(q) = shown(a) else { continue };
                let h = c.hit(q, Act::F(F::Side(i)));
                let here = self.dir() == p.path && self.seek.is_none();
                self.side_mark(c, a, here, h, &p.path);
                if let Some(Some(x)) = self.icons.get(&(p.path.to_string_lossy().into(), (48. * self.gl.s) as u32)) { c.sprite(x, r(a.x + 11., a.y + 8., 22., 22.), 1., 0.999) }
                c.text(&p.name, r(a.x + 45., a.y, a.w - 54., a.h - 1.), 13.5, if here { 600 } else { 450 }, INK, Al::L);
            }
            c.text("Drives", r(b.x + 21., y + 12., 180., 18.), 12., 400, FAINT, Al::L);
            y += 36.;
            for (i, d) in self.side_disks().iter().enumerate() {
                let a = r(b.x + 10., y, b.w - 20., 46.);
                y += 46.;
                let Some(q) = shown(a) else { continue };
                let h = c.hit(q, Act::F(F::Disk(i)));
                self.side_mark(c, a, self.dir() == d.root && self.seek.is_none(), h, &d.root);
                if let Some(Some(x)) = self.icons.get(&(d.root.to_string_lossy().into(), (48. * self.gl.s) as u32)) { c.sprite(x, r(a.x + 11., a.y + 10., 26., 26.), 1., 0.999) }
                let (x, tw) = (a.x + 46., a.w - 57.);
                let free = format!("{} free", bytes(d.free));
                let fw = self.g.measure(&free, 12., 400);
                let name = d.name.rsplit_once(" (").map_or(d.name.as_str(), |n| n.0);
                c.text(&free, r(x, a.y + 7., tw, 18.), 12., 400, FAINT, Al::R);
                c.text(name, r(x, a.y + 7., tw - fw - 8., 18.), 13., 600, INK, Al::L);
                self.v_bar(c, r(x, a.y + 31., tw, 4.), d.free, d.all);
            }
        });
    }
    fn side_mark(&self, c: &Ctx, a: R, here: bool, hot: bool, p: &Path) {
        if here { c.fill(a, 11., w(0.13)); c.line(a.inset(0.5), 10.5, 1., w(0.07)) } else if hot { c.fill(a, 11., w(0.07)) }
        if self.aim.as_ref().is_some_and(|x| x.0 == p) { c.line(a.inset(1.), 10., 2., acc()) }
    }
    fn v_top(&self, c: &Ctx) {
        let (l, ww) = (self.lay(), self.gl.w);
        let t = &self.tabs[self.tab];
        self.btn(c, r(l.x - 2., 16., 34., 34.), '\u{E72B}', 14., F::Back, false, !t.back.is_empty() || self.seek.is_some());
        self.btn(c, r(l.x + 38., 16., 34., 34.), '\u{E72A}', 14., F::Fwd, false, !t.fwd.is_empty());
        let bx = ww - 10. - 110.;
        let zoomed = unsafe { IsZoomed(self.h).as_bool() };
        for (i, (ch, f)) in [('\u{E921}', F::Min), (if zoomed { '\u{E923}' } else { '\u{E922}' }, F::Max), ('\u{E8BB}', F::Close)].into_iter().enumerate() {
            let a = r(bx + i as f32 * 37., 12., 35., 34.);
            let h = c.hit(a, Act::F(f));
            if h { c.fill(a, 11., if f == F::Close { rgb(0xe5484d, 0.92) } else { w(0.12) }) }
            c.icon(ch, a, 10., WHITE);
        }
        let x0 = l.x + 90.;
        let room = bx - 44. - x0;
        let names: Vec<String> = self.tabs.iter().map(|t| self.name_of(&t.at)).collect();
        let many = self.tabs.len() > 1;
        let want: Vec<f32> = names.iter().map(|n| (self.g.measure(n, 13., 600) + if many { 74. } else { 54. }).clamp(90., 210.)).collect();
        let k = (room / (want.iter().sum::<f32>() + 6. * want.len() as f32)).min(1.);
        let mut x = x0;
        for (i, n) in names.iter().enumerate() {
            let a = r(x, 16., want[i] * k, 34.);
            x += a.w + 6. * k;
            let on = i == self.tab;
            let h = c.hit(a, Act::F(F::Tab(i)));
            let shut = many && a.w > 62.;
            let q = r(a.x + a.w - 29., a.y + 6., 22., 22.);
            let hs = shut && c.hit(q, Act::F(F::Shut(i)));
            if on { c.fill(a, 11., w(0.12)) } else if h || hs { c.fill(a, 11., w(0.07)) }
            let e = Ent { path: self.tabs[i].at.clone(), dir: true, attr: 1, ..Default::default() };
            let big = self.icons.get(&(e.path.to_string_lossy().into(), (48. * self.gl.s) as u32)).or_else(|| self.icons.get(&("folder".into(), (48. * self.gl.s) as u32)));
            let ic = r(a.x + 12., a.y + 8., 18., 18.);
            match big { Some(Some(p)) => c.sprite(p, ic, 1., 0.999), _ => c.icon(if e.path.as_os_str().is_empty() { '\u{E977}' } else { '\u{E8B7}' }, ic, 15., acc()) }
            c.text(n, r(a.x + 38., a.y, a.w - 38. - if shut { 30. } else { 12. }, a.h - 1.), 13., if on { 600 } else { 450 }, if on { WHITE } else { w(0.76) }, Al::L);
            if shut && (on || h || hs) { if hs { c.fill(q, 7., w(0.16)) } c.icon('\u{E8BB}', q, 8.5, w(0.8)) }
            if self.aim.as_ref().is_some_and(|x| x.0 == self.tabs[i].at) && self.hold.is_some() { c.line(a.inset(1.), 10., 2., acc()) }
        }
        self.btn(c, r(x + 2., 16., 34., 34.), '\u{E710}', 12., F::New, false, true);
    }
    fn v_head(&self, c: &Ctx) {
        let l = self.lay();
        let tx = self.tools_x();
        // drumul; daca nu incape, se scurteaza din stanga
        let v = self.crumbs();
        let ws: Vec<f32> = v.iter().map(|x| self.g.measure(&x.0, 13., 400).min(200.)).collect();
        let room = l.w - 20.;
        let mut from = 0;
        while from + 1 < v.len() && ws[from..].iter().map(|w| w + 24.).sum::<f32>() > room { from += 1 }
        let mut x = l.x;
        if from > 0 { c.text("…", r(x, 70., 20., 20.), 13., 400, FAINT, Al::L); x += 18. }
        for i in from..v.len() {
            let a = r(x - 5., 69., ws[i] + 10., 22.);
            let h = c.hit(a, Act::F(F::Crumb(i)));
            if h { c.fill(a, 7., w(0.1)) }
            if self.aim.as_ref().is_some_and(|x| x.0 == v[i].1 && !x.0.as_os_str().is_empty() && x.0 != self.dir()) { c.line(a.inset(0.75), 6.5, 1.5, acc()) }
            c.text(&v[i].0, r(x, 69., ws[i] + 2., 21.), 13., 400, if h { WHITE } else { FAINT }, Al::L);
            x += ws[i] + 7.;
            if i + 1 < v.len() { c.icon('\u{E76C}', r(x, 70., 10., 21.), 8., w(0.5)); }
            x += 17.;
        }
        let b = self.path_box();
        // in Cos, golirea sta la vedere; intr-o fereastra ingusta ramane doar iconita
        let mut ex = tx;
        if self.bin() && self.seek.is_none() && !self.ents.is_empty() && self.focus != Focus::Path {
            let full = self.g.measure("Empty Recycle Bin", 13., 600) + 54.;
            let wide = tx - l.x > full + 330.;
            let a = r(tx - 12. - if wide { full } else { 42. }, 94., if wide { full } else { 42. }, 36.);
            let h = c.hit(a, Act::F(F::Empty));
            c.fill(a, 12., rgb(0xff9a8e, if h { 0.24 } else { 0.13 })); c.line(a.inset(0.5), 11.5, 1., rgb(0xffb0a6, if h { 0.34 } else { 0.18 }));
            c.icon('\u{E74D}', if wide { r(a.x + 13., a.y, 18., a.h) } else { a }, 14., rgb(0xffb0a6, 1.));
            if wide { c.text("Empty Recycle Bin", r(a.x + 39., a.y - 0.5, full - 39., a.h), 13., 600, rgb(0xffd3cc, 1.), Al::L) }
            ex = a.x + 10.;
        }
        if self.focus == Focus::Path {
            c.hit(b, Act::F(F::Path));
            c.fill(b, 12., rgb(0x000000, 0.3)); c.line(b.inset(0.75), 11.5, 1.5, Col { a: 0.8, ..acc() });
            self.v_edit(c, r(b.x + 13., b.y, b.w - 26., b.h - 1.), "Type a path");
        } else {
            let t = match &self.seek { Some(q) => format!("“{q}”"), None => self.name_of(self.dir()) };
            let n = self.ents.len();
            let sub = if self.wait { "loading…".into() } else if self.seeking { format!("searching… {n}") } else if !self.err.is_empty() { String::new() } else if self.pc() { String::new() } else if self.seek.is_some() { match n { 0 => String::new(), 1 => "1 result".into(), 3000.. => "first 3,000".into(), _ => many(n).replace("items", "results") } } else { many(n) };
            let sw = self.g.measure(&sub, 13., 400);
            let tw = self.g.measure(&t, 30., 600).min(ex - l.x - sw - 34.);
            // clic pe titlu: scrii calea de mana
            let a = r(l.x - 8., 92., tw + 16., 40.);
            if c.hit(a, Act::F(F::Path)) { c.fill(a, 11., w(0.06)) }
            c.text(&t, r(l.x - 1., 90., tw + 3., 42.), 30., 600, WHITE, Al::L);
            c.text(&sub, r(l.x + tw + 15., 101., sw + 4., 24.), 13., 400, FAINT, Al::L);
        }
        let pc = self.pc();
        let box_ = |a: R| { c.fill(a, 12., rgb(0x000000, 0.2)); c.line(a.inset(0.5), 11.5, 1., w(0.07)) };
        let y = 94.;
        let (a, s, d) = (r(tx, y, 78., 36.), r(tx + 88., y, 40., 36.), r(tx + 138., y, 40., 36.));
        box_(a); box_(s); box_(d);
        self.seg(c, r(a.x + 3., y + 3., 36., 30.), '\u{F0E2}', F::Grid, !self.look.list || pc);
        self.seg(c, r(a.x + 39., y + 3., 36., 30.), '\u{EA37}', F::List, self.look.list && !pc);
        self.seg(c, r(s.x + 3., y + 3., 34., 30.), '\u{E8CB}', F::Sort, false);
        self.seg(c, r(d.x + 3., y + 3., 34., 30.), '\u{E90D}', F::Panel, l.panel.is_some());
        if self.look.list && !pc && !self.ents.is_empty() {
            for (x, cw, t, by) in self.cols() {
                let a = r(l.x + x - 8., TOP, cw + 16., 28.);
                let on = self.look.by == by;
                if c.hit(a, Act::F(F::Col(by))) { c.fill(a, 8., w(0.08)) }
                let q = r(a.x + 8., a.y, cw, 27.);
                c.text(t, q, 12.5, if on { 600 } else { 500 }, if on { INK } else { FAINT }, if by == 3 { Al::R } else { Al::L });
                if on { let tw = self.g.measure(t, 12.5, 600); c.icon(if self.look.down { '\u{E70D}' } else { '\u{E70E}' }, r(if by == 3 { q.x + cw - tw - 20. } else { q.x + tw + 6. }, a.y + 1., 12., 27.), 8.5, INK) }
            }
            c.fill(r(l.x, TOP + 29., l.w, 1.), 0., w(0.08));
        }
        if self.ents.is_empty() && !self.wait && !self.seeking {
            let (ch, t) = if !self.err.is_empty() { ('\u{E783}', self.err.clone()) } else if self.seek.is_some() { ('\u{E721}', "Nothing found with that name.".to_string()) } else if self.bin() { ('\u{E74D}', "The Recycle Bin is empty.".into()) } else { ('\u{E8B7}', "This folder is empty.".to_string()) };
            let m = l.top + l.h * 0.4;
            c.icon(ch, r(l.x, m - 50., l.w, 44.), 34., w(0.4));
            c.text(&t, r(l.x, m + 4., l.w, 24.), 14., 450, FAINT, Al::C);
        }
    }
    fn seg(&self, c: &Ctx, a: R, ch: char, f: F, on: bool) {
        let h = c.hit(a, Act::F(f));
        if on || h { c.fill(a, 9., w(if on { 0.17 } else { 0.09 })) }
        c.icon(ch, a, 14., w(if on || h { 1. } else { 0.85 }));
    }
    fn v_panel(&self, c: &Ctx, p: R) {
        self.card(c, p);
        let b = r(p.x + 14., p.y + 14., p.w - 28., 172.);
        let n = self.count();
        let one = (n == 1).then(|| &self.ents[self.sel.iter().position(|s| *s).unwrap()]);
        let px = (72. * self.gl.s) as u32;
        let mid = r((b.x + (b.w - 72.) / 2.).round(), b.y + 50., 72., 72.);
        c.fill(b, 14., w(0.045));
        let mut rows: Vec<(&str, String)> = vec![];
        let (name, kind) = match one {
            Some(e) => {
                let i = self.info.as_ref().filter(|i| i.0 == e.path).map(|i| &i.1);
                let pic = i.and_then(|i| i.pic.as_ref()).or_else(|| self.thumbs.get(&e.path).and_then(|t| t.pic.as_ref()));
                match pic {
                    Some(q) => {
                        let o = b.hold(q.w as f32, q.h as f32);
                        let d = if o.w < b.w - 1. || o.h < b.h - 1. { 8. } else { 14. };
                        c.cover(q, o, d, 1.); c.line(o.inset(0.5), d - 0.5, 1., w(0.1));
                        if load::is_video(&load::ext(&e.name)) && !self.bin() {
                            let o = r(b.x + b.w / 2. - 25., b.y + 61., 50., 50.);
                            let h = c.hit(o, Act::F(F::Open));
                            c.fill(o, 25., rgb(0x141622, if h { 0.8 } else { 0.56 })); c.line(o.inset(0.5), 24.5, 1., w(0.3));
                            c.icon('\u{F5B0}', r(o.x + 1.5, o.y, o.w, o.h), 18., WHITE);
                        }
                    }
                    None => if let Some(Some(q)) = self.icons.get(&(load::icon_key(e), px)) { c.image(q, mid, 0.) },
                }
                if let Some(i) = i { rows.extend(i.rows.iter().cloned()) }
                if let Some((f, a)) = e.disk { rows.extend([("Free", bytes(f)), ("Total", bytes(a))]) }
                else if e.dir && !self.bin() { if let Some(n) = self.counts.get(&e.path) { rows.push(("Contains", many(*n as usize))) } if !load::cloud(&e.path) { rows.push(("Size", self.sum_text(0, &[e]))) } } else { rows.push(("Size", bytes(e.size))) }
                if e.time > 0 { rows.push((if self.bin() { "Deleted" } else { "Modified" }, when(e.time))) }
                if self.bin() { rows.push(("Was in", e.sub.clone())) }
                if self.away(e) { rows.push(("Kept", "Only in the cloud".into())) }
                (show(e).to_string(), load::kind(e))
            }
            None if n > 1 => {
                let v: Vec<&Ent> = self.ents.iter().zip(&self.sel).filter(|x| *x.1).map(|x| x.0).collect();
                c.icon('\u{E8B3}', r(b.x, b.y, b.w, b.h), 44., w(0.5));
                let d = v.iter().filter(|e| e.dir).count();
                if d > 0 { rows.push(("Folders", d.to_string())) }
                if n > d { rows.push(("Files", (n - d).to_string())) }
                let files = v.iter().map(|e| e.size).sum();
                let dirs: Vec<&Ent> = v.iter().copied().filter(|e| e.dir && e.disk.is_none()).collect();
                if d > 0 && dirs.len() == d && !self.bin() && !load::cloud(&dirs[0].path) { rows.push(("Total size", self.sum_text(files, &dirs))) } else if n > d { rows.push(("Size of files", bytes(files))) }
                (many(n), "Selected".into())
            }
            None => {
                let d = self.dir();
                if self.seek.is_some() { c.icon('\u{E721}', b, 44., w(0.5)) } else if d.as_os_str().is_empty() { c.icon('\u{E977}', b, 48., acc()) } else if let Some(Some(q)) = self.icons.get(&(d.to_string_lossy().into(), px)) { c.image(q, mid, 0.) }
                if self.err.is_empty() && !self.pc() {
                    let f = self.ents.iter().filter(|e| e.dir).count();
                    rows.extend([("Folders", f.to_string()), ("Files", (self.ents.len() - f).to_string())]);
                    let s: u64 = self.ents.iter().map(|e| e.size).sum();
                    if s > 0 { rows.push(("Size of files", bytes(s))) }
                    if let Some(k) = self.disks.iter().find(|k| d.starts_with(&k.root)) { rows.push(("Free on drive", bytes(k.free))) }
                }
                if let Some(q) = &self.seek { (format!("“{q}”"), format!("Search in {}", self.name_of(d))) } else { (self.name_of(d), if d.as_os_str().is_empty() { "Your drives".into() } else if self.bin() { "Deleted files".into() } else { "Open folder".into() }) }
            }
        };
        let tw = b.w - 4.;
        let m = (self.g.measure(&name, 18., 600) / tw * 1.06).ceil().clamp(1., 3.);
        c.wrap(&name, r(b.x + 2., b.y + b.h + 14., tw, 24. * m + 2.), 18., 600, WHITE, Al::L);
        let mut y = b.y + b.h + 16. + 24. * m;
        c.text(&kind, r(b.x + 2., y, tw, 20.), 13., 400, FAINT, Al::L);
        y += 30.;
        let foot = p.y + p.h - 14. - if n > 0 { 50. } else { 0. };
        for (i, (k, v)) in rows.iter().enumerate() {
            if y + 38. > foot { break }
            if i > 0 { c.fill(r(b.x + 2., y, tw, 1.), 0., w(0.075)) }
            c.text(k, r(b.x + 2., y + 1., 130., 37.), 13., 400, FAINT, Al::L);
            c.text(v, r(b.x + 90., y + 1., tw - 88., 37.), 13., 450, INK, Al::R);
            y += 38.;
        }
        if n > 0 && self.ask.is_none() {
            let y = p.y + p.h - 52.;
            let (a, q) = (r(b.x, y, b.w - 50., 38.), r(b.x + b.w - 42., y, 42., 38.));
            let (t, f) = if self.bin() { ("Restore", F::Restore) } else { ("Open", F::Open) };
            let h = c.hit(a, Act::F(f));
            c.fill(a, 12., if h { lit() } else { acc() });
            c.text(t, r(a.x, a.y - 0.5, a.w, a.h), 13.5, 600, rgb(0x0d1a2b, 1.), Al::C);
            let h = c.hit(q, Act::F(F::More));
            c.fill(q, 12., w(if h { 0.17 } else { 0.1 })); c.line(q.inset(0.5), 11.5, 1., w(0.08));
            c.icon('\u{E712}', q, 14., WHITE);
        }
    }

    /// Cat ocupa, cu tot ce e inauntru; cat inca se aduna, se vede cum creste.
    fn sum_text(&self, files: u64, v: &[&Ent]) -> String {
        let (mut sum, mut all) = (files, true);
        for e in v { match self.sums.get(&e.path) { Some(s) => { sum += s.size; all &= s.done } None => all = false } }
        if all { bytes(sum) } else if sum == 0 { "Counting…".into() } else { format!("{}…", bytes(sum)) }
    }

    // ---------- bara de jos ----------
    pub fn bar_pos(&self) -> (f32, f32) { let l = self.lay(); ((l.x + (l.w - BAR_W) / 2.).round(), self.gl.h - 24. - 48. - 30. - if self.ask.is_some() { picker::FOOT } else { 0. }) }
    pub fn bar_box(&self) -> R { let n = self.bar_len(); r((BAR_W - n) / 2., 30., n, 48.) }
    fn bar_words(&self) -> (String, String) {
        if let Some((s, _)) = &self.say { return (s.clone(), String::new()) }
        if self.batch() {
            let (v, k) = (self.names(), self.group.len());
            if self.ed.s.trim().is_empty() { return (format!("Type a name for {}", many(k)), String::new()) }
            let cut = |s: &str| super::ask::short(&self.g, s, 13., 400, 210.);
            return (many(k), format!("{}{}{}", cut(&v[0].1), if k > 2 { " … " } else { ", " }, cut(&v[k - 1].1)));
        }
        let n = self.count();
        let b: u64 = self.ents.iter().zip(&self.sel).filter(|x| *x.1).map(|x| x.0.size).sum();
        (format!("{} selected", thousands(n)), if b > 0 { bytes(b) } else { String::new() })
    }
    fn bar_keys(&self) -> Vec<(char, F)> {
        if self.say.is_some() || self.batch() { return vec![] }
        if self.bin() { return vec![('\u{E74D}', F::Trash)] }
        let files = self.ents.iter().zip(&self.sel).all(|x| !*x.1 || !x.0.dir);
        let mut v = vec![('\u{E8C8}', F::Copy), ('\u{E8C6}', F::Cut)];
        v.push(('\u{E8AC}', F::Name));
        if files { v.push(('\u{E72D}', F::Share)) }
        v.push(('\u{E74D}', F::Trash));
        v
    }
    /// Butonul cu text din bara: (ce scrie, ce face, cat de lat e).
    fn bar_word(&self) -> Option<(&'static str, F, f32)> {
        let (t, f) = if self.say.is_some() { if !self.say_undo { return None } ("Undo", F::Undo) } else if self.bin() { ("Restore", F::Restore) } else { return None };
        Some((t, f, self.g.measure(t, 13., 600) + 46.))
    }
    fn bar_len(&self) -> f32 {
        let (a, b) = self.bar_words();
        let t = 20. + self.g.measure(&a, 13.5, 600).min(480.) + if b.is_empty() { 0. } else { self.g.measure(&b, 13., 400) + 9. };
        let p = self.bar_word().map_or(0., |p| p.2 + 12.);
        if self.say.is_some() || self.batch() { t + if p > 0. { p + 8. } else { 20. } } else { t + p + 22. + self.bar_keys().len() as f32 * 39. + 6. }
    }
    pub fn bar_place(&self) { let p = self.bar_pos(); if self.act_on { self.act.at(p.0, p.1) } }
    /// Arata, ascunde sau reimprospateaza bara.
    pub fn bar_fit(&mut self) {
        let on = self.say.is_some() || self.batch() || self.ask.is_none() && self.count() > 0 && !self.pc() && self.focus == Focus::List && !matches!(self.press, Some(Press::Band(..)));
        if on { self.bar_draw() }
        if on != self.act_on {
            self.act_on = on;
            let (p, s) = (self.bar_pos(), self.gl.s);
            let _ = rise(&self.g, &self.act.vis.cast().unwrap(), ((p.0 * s).round(), (p.1 * s).round()), on, 16. * s, if on { 240 } else { 140 });
            self.wake();
        }
    }
    /// Doar pentru probe: toata fereastra intr-un fisier, ca s-o pot vedea si fara ecran.
    #[cfg(feature = "probe")]
    pub fn photo(&self, path: &str) {
        let (l, b) = (self.lay(), self.bar_pos());
        self.gl.dump(&self.g, path, |c| {
            self.v_chrome(c);
            let go = |x: f32, y: f32| unsafe { c.dc.SetTransform(&windows_numerics::Matrix3x2::translation(x, y)) };
            c.inside(r(l.x - 20., l.top, l.w + 40., l.h), || {
                go(l.x, l.top - self.y);
                for n in 0..self.lines.len() { let x = &self.lines[n]; if x.y + x.h > self.y && x.y < self.y + l.h { self.v_part(c, n) } }
                self.reel_photo(c, &go);
                go(0., 0.);
            });
            if self.act_on { go(b.0, b.1); self.v_act(c); go(0., 0.) }
        });
    }
    pub fn bar_draw(&mut self) {
        let hits = RefCell::new(vec![]);
        self.act.draw(&self.g, 0., 0., |c| *hits.borrow_mut() = self.v_act(c));
        self.act_hits = hits.into_inner();
    }
    fn v_act(&self, c: &Ctx) -> Vec<(R, F)> {
        let b = self.bar_box();
        let ((t, u), keys) = (self.bar_words(), self.bar_keys());
        let mut hits = vec![];
        {
            c.shadow(b, 17., 26., 9., 0.55);
            c.fill(b, 17., rgb(0x3d3b52, 1.));
            c.grad(b.inset(0.5), 16.5, w(0.3), w(0.09), true);
            let tw = self.g.measure(&t, 13.5, 600).min(480.);
            let mut x = b.x + 20.;
            c.text(&t, r(x, b.y, tw + 2., b.h - 1.), 13.5, 600, WHITE, Al::L);
            x += tw;
            if !u.is_empty() { let w = self.g.measure(&u, 13., 400); c.text(&u, r(x + 9., b.y, w + 2., b.h - 1.), 13., 400, FAINT, Al::L); x += w + 9. }
            if let Some((t, f, pw)) = self.bar_word() {
                let a = r(x + 12., b.y + 8., pw, 32.);
                c.fill(a, 11., w(if self.act_hot == Some(f) { 0.2 } else { 0.11 }));
                c.text(t, r(a.x, a.y - 0.5, a.w, a.h), 13., 600, acc(), Al::C);
                hits.push((a, f));
                x += 12. + pw;
            }
            if keys.is_empty() { return hits }
            c.fill(r(x + 14., b.y + 14., 1., 20.), 0., w(0.16));
            x += 22.;
            for (ch, f) in &keys {
                let a = r(x, b.y + 6., 36., 36.);
                let h = self.act_hot == Some(*f);
                if h { c.fill(a, 11., w(0.13)) }
                c.icon(*ch, a, 15., if *f == F::Trash { rgb(0xffb0a6, 1.) } else { w(if h { 1. } else { 0.92 }) });
                hits.push((a, *f));
                x += 39.;
            }
        }
        hits
    }

    /// Ce tii sub mouse cand tragi: miniaturi ori iconite, cel mult trei, una peste alta.
    pub fn carry(&self) -> Option<Pix> {
        let s = self.gl.s;
        let n = |v: f32| (v * s).round() as i32;
        let mut v: Vec<&Ent> = self.ents.iter().zip(&self.sel).filter(|x| *x.1).map(|x| x.0).collect();
        // cel apucat sta deasupra
        if let Some(c) = self.cur.and_then(|i| self.ents.get(i)) { v.sort_by_key(|e| e.path != c.path) }
        let pics: Vec<(Pix, bool)> = v.iter().take(3).filter_map(|e| {
            if let Some(p) = self.thumbs.get(&e.path).and_then(|t| t.pic.as_ref()) { return Some((load::cut(Pix { w: p.w, h: p.h, data: p.data.clone() }, (n(124.) as u32, n(72.) as u32)), true)) }
            let k = load::icon_key(e);
            let p = self.icons.iter().filter(|x| x.0.0 == k).filter_map(|x| x.1.as_ref()).max_by_key(|p| p.w)?;
            let z = (n(52.) as u32).min(p.w);
            Some((load::cut(Pix { w: p.w, h: p.h, data: p.data.clone() }, (z, z)), false))
        }).collect();
        let step = n(9.);
        let (pw, ph) = (pics.iter().map(|p| p.0.w).max()? as i32, pics.iter().map(|p| p.0.h).max()? as i32);
        let (w, h) = (pw + step * (pics.len() as i32 - 1), ph + step * (pics.len() as i32 - 1));
        let mut out = vec![0u8; (w * h * 4) as usize];
        for (i, (p, photo)) in pics.iter().enumerate().rev() {
            let (x0, y0) = (i as i32 * step + (pw - p.w as i32) / 2, (pics.len() - 1 - i) as i32 * step + (ph - p.h as i32) / 2);
            let (rad, hw, hh) = (if *photo { 11. * s } else { 0. }, p.w as f32 / 2., p.h as f32 / 2.);
            for y in 0..p.h as i32 { for x in 0..p.w as i32 {
                let (qx, qy) = ((x as f32 + 0.5 - hw).abs() - hw + rad, (y as f32 + 0.5 - hh).abs() - hh + rad);
                let far = qx.max(0.).hypot(qy.max(0.)) + qx.max(qy).min(0.) - rad;
                let a = (0.5 - far).clamp(0., 1.) * [0.94, 0.7, 0.5][i];
                let (f, t) = (((y * p.w as i32 + x) * 4) as usize, (((y + y0) * w + x + x0) * 4) as usize);
                let b = 1. - p.data[f + 3] as f32 / 255. * a;
                for z in 0..4 { out[t + z] = (p.data[f + z] as f32 * a + out[t + z] as f32 * b + 0.5) as u8 }
            } }
        }
        Some(Pix { w: w as u32, h: h as u32, data: out })
    }

    // ---------- explicatii ----------
    pub fn tip_text(&self) -> Option<(String, R)> {
        if self.press.is_some() || self.focus != Focus::List { return None }
        if let Some(f) = self.act_hot {
            let t = match f { F::Copy => "Copy", F::Cut => "Cut", F::Name => "Rename", F::Share => "Share", F::Trash => if self.bin() { "Delete forever" } else { "Delete" }, _ => return None };
            let (o, a) = (self.bar_pos(), self.act_hits.iter().find(|x| x.1 == f)?.0);
            return Some((t.into(), r(a.x + o.0, a.y + o.1 - 6., a.w, a.h)));
        }
        if let Some(Act::F(f)) = self.gl.hover {
            let t: String = match f {
                F::Back => "Back".into(), F::Fwd => "Forward".into(), F::New => "New tab".into(), F::Grid => if self.cfg.same { "Icons in every folder" } else { "Icons" }.into(), F::List => if self.cfg.same { "List in every folder" } else { "List" }.into(), F::Sort => "Sort and view".into(), F::More => "More".into(),
                F::Panel => if self.lay().panel.is_some() { "Hide details".into() } else if self.cfg.panel { "Widen the window to see details".into() } else { "Show details".into() },
                F::Empty if self.gl.hits.iter().any(|x| x.1 == Act::F(f) && x.0.w < 50.) => "Empty Recycle Bin".into(),
                F::Tab(i) => { let p = &self.tabs[i].at; if p.as_os_str().is_empty() || bin::is(p) { return None } p.to_string_lossy().into() }
                F::Side(i) if self.places[i].pin => self.places[i].path.to_string_lossy().into(),
                _ => return None,
            };
            return Some((t, self.gl.hits.iter().find(|x| x.1 == Act::F(f))?.0));
        }
        let i = self.hot?;
        let (e, n) = (&self.ents[i], self.line_of(i)?);
        let (c, l) = (self.cell(n, i), self.lay());
        let a = r(c.x + l.x, c.y + l.top - self.y, c.w, c.h);
        let (size, room) = match self.lines[n].kind { Kind::Card => (13.5, c.w - 81.), Kind::Cell => (13., c.w), _ => (13.5, self.name_w()) };
        if self.seek.is_some() || self.bin() { return Some((if self.bin() { &e.was } else { &e.path }.to_string_lossy().into(), a)) }
        (self.g.measure(&e.name, size, 600) > room).then(|| (e.name.clone(), a))
    }
    pub fn tip_show(&mut self) {
        let Some((t, a)) = self.tip_for.clone() else { return };
        let l = self.lay();
        let long = self.g.measure(&t, 12.5, 450) + 22.;
        let tw = long.min(560.);
        let n = (long * 1.04 / tw).ceil().min(3.);
        let (ww, h) = (tw + 24., 10. + 18. * n + 24.);
        let Ok(x) = Tile::new(&self.g, ww, h, self.gl.s) else { return };
        x.draw(&self.g, 0., 0., |c| {
            let b = r(12., 8., tw, h - 24.);
            c.shadow(b, 9., 12., 3., 0.5);
            c.fill(b, 9., rgb(0x2b2c3a, 1.)); c.line(b.inset(0.5), 8.5, 1., w(0.14));
            c.wrap(&t, r(b.x + 10., b.y, b.w - 18., b.h - 1.), 12.5, 450, INK, Al::L);
        });
        // sub ce arata; jos de tot, deasupra
        let y = if a.y + a.h + h > self.gl.h - 4. || a.y > self.gl.h - 130. && a.h < 50. { a.y - h + 8. } else { (a.y + a.h).min(l.top + l.h) - 2. };
        let x0 = (a.x + a.w / 2. - ww / 2.).clamp(2., self.gl.w - ww - 2.);
        let s = self.gl.s;
        if let Ok(k) = self.gl.body.Children() { let _ = k.InsertAtTop(&x.vis); }
        let _ = rise(&self.g, &x.vis.cast().unwrap(), ((x0 * s).round(), (y * s).round()), true, 5. * s, 160);
        self.tip = Some(x);
    }
}
/// Scurtaturile nu isi arata extensia, ca in Explorer.
pub fn show(e: &Ent) -> &str { if e.dir { &e.name } else { e.name.strip_suffix(".lnk").or(e.name.strip_suffix(".url")).unwrap_or(&e.name) } }
