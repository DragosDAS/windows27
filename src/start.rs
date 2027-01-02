//! Meniul Start: cautare, toate aplicatiile, cele fixate, foldere si oprirea PC-ului, intr-o singura vedere.
use super::*;

pub enum Row { Head(char), App(usize) }
/// Iconita fixata pe care o tragi.
pub struct Hold { i: usize, from: (f32, f32), grab: (f32, f32), on: bool }
#[derive(Default)]
pub struct Menu {
    pub on: bool, rows: Vec<Row>, y: f32, to: f32, pub live: bool, mv: Vec<(f32, f32)>, pub hold: Option<Hold>,
    /// butoanele de oprire sunt la vedere
    pow: bool, /// ales din sageti: (fixate sau lista, al catelea)
    cur: Option<(bool, usize)>, bar: Option<f32>, back: HWND, me: Me,
}
/// Contul din coltul de jos: numele, poza, si fisierul din care vine poza, la cati pixeli.
#[derive(Default)]
struct Me { name: String, from: Option<(PathBuf, u32)>, pic: Face }
/// Cat poza e pe drum nu punem litera, ca sa nu se schimbe sub ochii tai.
#[derive(Default)]
enum Face { #[default] None, Soon, Here(Pix) }

const MH: f32 = 584.;
/// Ce se vede, dupa cum ai ales: lista cu toate aplicatiile, cele fixate. Cu una singura, fereastra e mai ingusta.
fn lists() -> bool { opts::n(S::Menu) != 1 }
fn pinned() -> bool { opts::n(S::Menu) != 2 }
pub fn wide() -> f32 { if lists() && pinned() { 720. } else { 456. } }
const TOP: f32 = 100.;
/// lista din stanga; singura, lasa loc dedesubt pentru foldere
fn list() -> R { if pinned() { r(10., TOP, 256., 418.) } else { r(10., TOP, wide() - 20., if opts::on(S::Dirs) { 350. } else { 418. }) } }
const ROW: f32 = 38.;
const HEAD: f32 = 28.;
/// grila din dreapta
fn gx() -> f32 { wide() - 436. }
const CW: f32 = 105.;
const CH: f32 = 85.;
const MAX: usize = 16;
/// poza contului
const FACE: f32 = 34.;
const DIRS: [(char, &str); 5] = [('\u{E896}', "Downloads"), ('\u{E8A5}', "Documents"), ('\u{E8B9}', "Pictures"), ('\u{E714}', "Videos"), ('\u{E977}', "This PC")];
const POWER: [(&str, f32); 4] = [("Lock", 74.), ("Sleep", 78.), ("Restart", 86.), ("Shut down", 104.)];

fn slot(i: usize) -> (f32, f32) { (gx() + (i % 4) as f32 * CW, TOP + (i / 4) as f32 * CH) }
fn letter(s: &str) -> char {
    let c = s.chars().next().unwrap_or('#').to_uppercase().next().unwrap_or('#');
    match c { 'Ă' | 'Â' => 'A', 'Î' => 'I', 'Ș' | 'Ş' => 'S', 'Ț' | 'Ţ' => 'T', c if c.is_alphabetic() => c, _ => '#' }
}

impl App {
    pub fn start_open(&mut self) {
        if self.menu.on { return }
        #[cfg(feature = "probe")]
        let t = std::time::Instant::now();
        if self.search.shown.get() { self.search_close() }
        self.clips_close(false);
        self.fly_close(); self.panel_close(); self.hover_close(); self.tip.show(false);
        self.host = K::Start;
        self.city = false; self.city_msg = ""; self.q.clear(); self.files.clear(); self.pages = vec![]; self.res.clear(); self.sel = 0;
        self.off = 0.; self.lit = true; self.idle = 0; self.blink();
        let mut me = std::mem::take(&mut self.menu.me);
        if me.name.is_empty() { me.name = sys::user() }
        self.menu = Menu { on: true, back: unsafe { GetForegroundWindow() }, me, ..Default::default() };
        self.start_fill();
        // ce s-a instalat intre timp apare singur, fara sa asteptam dupa lista
        if tick() - self.listed > 60_000 { self.listed = tick(); self.icons_again(); std::thread::spawn(|| post(Ui::Apps(apps::ask_list(), vec![]))); }
        // dock-ul vine si el, chiar daca o aplicatie e pe tot ecranul
        self.pop = self.here();
        self.bays[self.pop].peek = true;
        self.recheck();
        timer(self.ctl, T::Peek, 900);
        let (m, s) = self.spot();
        self.start.scale(s);
        self.face_ask((FACE * s).round() as u32);
        let _ = self.start.size(wide(), MH);
        let (w, h) = self.start.px();
        self.start.hover = None;
        self.draw(K::Start);
        let b = &self.bays[self.pop];
        let at = if b.has { b.perch(self.tw, b.middle(self.tw), w, h, (8. * s) as i32) } else { ((m.left + m.right - w) / 2, (m.top + m.bottom - h) / 2) };
        let root = if b.has { b.side.root() } else { (0.5, 0.5) };
        self.start.place(at.0, at.1, HWND_TOPMOST);
        let _ = self.start.pop(&self.g, true, 220, root);
        self.start.show(true);
        stop(self.ctl, T::Gone);
        sys::front(self.start.hwnd);
        #[cfg(feature = "probe")]
        crate::log(&format!("start: deschis in {:?}, {} aplicatii", t.elapsed(), self.apps.len()));
    }
    /// Poza se citeste o singura data; apoi doar daca ti-ai schimbat-o sau Start s-a mutat pe un monitor cu alta marire.
    fn face_ask(&mut self, px: u32) {
        let from = if opts::n(S::Face) == 1 { sys::face(px).map(|p| (p, px)) } else { None };
        if from == self.menu.me.from { return }
        self.menu.me.pic = if from.is_some() { Face::Soon } else { Face::None };
        if let Some((p, n)) = from.clone() {
            std::thread::spawn(move || {
                unsafe { let _ = windows::Win32::System::Com::CoInitializeEx(None, windows::Win32::System::Com::COINIT_MULTITHREADED); }
                let x = crate::files::pic::open(&p, (n, n)).ok().map(|x| x.0);
                post(Ui::Face(p, n, x));
            });
        }
        self.menu.me.from = from;
    }
    pub fn face_came(&mut self, p: PathBuf, n: u32, x: Option<Pix>) {
        if self.menu.me.from.as_ref().is_none_or(|f| f.0 != p || f.1 != n) { return }
        self.menu.me.pic = x.map_or(Face::None, Face::Here);
        if self.menu.on { self.draw(K::Start) }
    }
    /// `back`: fereastra de dinainte redevine activa.
    pub fn start_close(&mut self, back: bool) {
        if !self.menu.on { return }
        self.menu.on = false;
        self.menu.live = false;
        self.menu.hold = None;
        stop(self.ctl, T::Blink);
        if self.pull { self.let_go() }
        tools::GEN.fetch_add(1, SeqCst);
        crate::pages::stop();
        self.tip.show(false);
        let root = { let b = &self.bays[self.pop]; if b.has { b.side.root() } else { (0.5, 0.5) } };
        let _ = self.start.pop(&self.g, false, 120, root);
        if back && !self.menu.back.is_invalid() { unsafe { let _ = SetForegroundWindow(self.menu.back); } }
        timer(self.ctl, T::Gone, 130);
        timer(self.ctl, T::Peek, 300);
    }
    pub fn start_gone(&mut self) {
        if self.menu.on { return }
        self.start.show(false);
        self.start.free();
        self.files.clear(); self.res.clear(); self.pages_off(); self.faces_off(); self.menu.rows.clear(); self.menu.mv.clear();
        timer(self.ctl, T::Trim, 5_000);
    }
    /// A venit o lista noua de aplicatii cat meniul e deschis.
    pub fn start_again(&mut self) { let y = self.menu.y; self.menu.hold = None; self.menu.cur = None; self.start.hover = None; self.start_fill(); self.menu.y = y.min(self.most()); self.menu.to = self.menu.y; self.draw(K::Start) }
    pub fn start_fill(&mut self) {
        if self.cfg.start.is_none() && !self.apps.is_empty() {
            // prima data: ce ai in dock, apoi ce deschizi cel mai des
            let mut v: Vec<Pin> = self.cfg.pins.iter().flatten().cloned().collect();
            for (id, n) in sys::used() {
                if v.len() >= 12 || n < 3 { break }
                if let Some(a) = self.apps.iter().find(|a| sys::same(&a.id, &id) || sys::same(&a.target, &id)) { if !v.iter().any(|p| sys::same(&p.id, &a.id)) { v.push(Pin { name: a.name.clone(), id: a.id.clone() }) } }
            }
            v.truncate(MAX);
            self.cfg.start = Some(v);
            self.cfg.save();
        }
        let mut last = '\0';
        self.menu.rows.clear();
        let mut all: Vec<(char, usize)> = self.apps.iter().enumerate().filter(|_| lists()).map(|(i, a)| (letter(&a.name), i)).collect();
        all.sort_by_key(|x| (x.0 != '#', x.0));
        for (c, i) in all { if c != last { self.menu.rows.push(Row::Head(c)); last = c } self.menu.rows.push(Row::App(i)) }
        let pins: Vec<String> = self.start_pins().iter().filter(|_| pinned()).map(|p| p.id.clone()).collect();
        self.menu.mv = (0..pins.len()).map(slot).collect();
        self.want_icons(pins, 40);
        if lists() { self.want_icons(self.apps.iter().map(|a| a.id.clone()).collect(), 24) }
    }
    fn start_pins(&self) -> &[Pin] { let v = self.cfg.start.as_deref().unwrap_or(&[]); &v[..v.len().min(MAX)] }
    fn tall(&self) -> f32 { self.menu.rows.iter().map(|r| if matches!(r, Row::Head(_)) { HEAD } else { ROW }).sum() }
    fn most(&self) -> f32 { (self.tall() - list().h).max(0.) }
    /// Bara de derulare: (unde incepe, cat e de lunga).
    fn thumb(&self) -> (f32, f32) { let h = list().h; let n = (h * h / self.tall().max(1.)).max(36.); (TOP + (h - n) * self.menu.y / self.most().max(1.), n) }
    fn wake(&mut self) { if !self.menu.live && !self.moving { self.then = std::time::Instant::now() } self.menu.live = true }
    pub fn start_wheel(&mut self, d: i16) {
        if !self.q.s.is_empty() { return }
        self.menu.to = (self.menu.to - d as f32 / 120. * 3. * ROW).clamp(0., self.most());
        self.wake();
    }
    /// Un cadru de miscare: lista care curge si iconitele care isi fac loc.
    pub fn start_step(&mut self, dt: f32) {
        let k = |t: f32| 1. - (-dt / t).exp();
        let (y, to) = (self.menu.y, self.menu.to);
        let mut busy = ease(&mut self.menu.y, to, k(0.06), 0.4);
        let roll = y != self.menu.y;
        let held = self.menu.hold.as_ref().filter(|h| h.on).map(|h| h.i);
        let mut grid = held.is_some();
        for (i, m) in self.menu.mv.iter_mut().enumerate() {
            if Some(i) == held { continue }
            let s = slot(i);
            let a = ease(&mut m.0, s.0, k(0.06), 0.3) | ease(&mut m.1, s.1, k(0.06), 0.3);
            busy |= a; grid |= a;
        }
        self.menu.live = busy;
        if !self.q.s.is_empty() { return }
        if roll {
            // ce e sub mouse se schimba si cand sta mouse-ul pe loc
            let (c, w) = (sys::cursor(), self.start.rect());
            let p = ((c.x - w.left) as f32 / self.start.s, (c.y - w.top) as f32 / self.start.s);
            if lists() && list().has(p) { self.start.hover = self.row_at(p.1).map(Act::Row) }
            self.start_draw();
        }
        if grid || !busy { self.start_draw() }
    }
    fn start_draw(&mut self) {
        // SAFETY: la fel ca in `draw`: desenul citeste restul starii, nu fereastra pe care o deseneaza.
        let gl = unsafe { &mut *(&mut self.start as *mut Glass) };
        let me = &*self;
        gl.draw(&me.g, |c| me.v_start(c));
    }
    fn row_at(&self, y: f32) -> Option<usize> {
        let mut t = TOP - self.menu.y;
        for x in &self.menu.rows { let h = if matches!(x, Row::Head(_)) { HEAD } else { ROW }; if y >= t && y < t + h { return match x { Row::App(i) => Some(*i), _ => None } } t += h }
        None
    }

    // ---------- mouse ----------
    /// Spune daca apasarea a fost folosita aici.
    pub fn start_down(&mut self, p: (f32, f32), act: Option<Act>) -> bool {
        match act {
            Some(Act::Pin(i)) => { let m = self.menu.mv[i]; self.menu.hold = Some(Hold { i, from: p, grab: (p.0 - m.0, p.1 - m.1), on: false }); false }
            Some(Act::Roll) => { let (t, n) = self.thumb(); self.menu.bar = Some(if p.1 >= t && p.1 < t + n { p.1 - t } else { n / 2. }); self.start_drag(p); true }
            _ => { if self.menu.pow && !matches!(act, Some(Act::Power(_))) { self.menu.pow = false; self.draw(K::Start) } false }
        }
    }
    pub fn start_dragging(&self) -> bool { self.menu.bar.is_some() || self.menu.hold.is_some() }
    pub fn start_drag(&mut self, p: (f32, f32)) {
        if let Some(g) = self.menu.bar {
            let n = self.thumb().1;
            self.menu.to = ((p.1 - g - TOP) / (list().h - n) * self.most()).clamp(0., self.most());
            self.menu.y = self.menu.to;
            return self.start_draw();
        }
        let n = self.menu.mv.len();
        let Some(h) = &mut self.menu.hold else { return };
        if !h.on {
            if (p.0 - h.from.0).abs() + (p.1 - h.from.1).abs() < 7. { return }
            h.on = true;
            self.start.hover = None;
        }
        let at = (p.0 - h.grab.0, p.1 - h.grab.1);
        let (cx, cy) = (((at.0 - gx()) / CW).round().clamp(0., 3.) as usize, ((at.1 - TOP) / CH).round().clamp(0., 3.) as usize);
        let to = (cy * 4 + cx).min(n - 1);
        if to != h.i {
            let v = self.cfg.start.as_mut().unwrap();
            let x = v.remove(h.i); v.insert(to, x);
            let m = self.menu.mv.remove(h.i); self.menu.mv.insert(to, m);
            h.i = to;
        }
        self.menu.mv[to] = at;
        self.wake();
    }
    /// S-a ridicat butonul; spune daca a fost o tragere, nu un clic.
    pub fn start_drop(&mut self) -> bool {
        if self.menu.bar.take().is_some() { return true }
        let Some(h) = self.menu.hold.take() else { return false };
        if h.on { self.down = None; self.cfg.save(); self.wake() }
        h.on
    }

    // ---------- tastatura ----------
    /// Sageti si Enter cat timp nu s-a scris nimic.
    pub fn start_key(&mut self, v: VIRTUAL_KEY) -> bool {
        if !self.q.s.is_empty() { return false }
        let (pins, n) = (self.menu.mv.len(), self.menu.rows.len());
        let app = |rows: &[Row], i: usize, by: i32| { let mut i = i as i32 + by; while i >= 0 && i < n as i32 { if matches!(rows[i as usize], Row::App(_)) { return Some(i as usize) } i += by.signum() } None };
        let rows = &self.menu.rows;
        // primul rand vizibil din lista
        let top = { let (mut t, mut f) = (0., 0); for (i, x) in rows.iter().enumerate() { if t >= self.menu.to && matches!(x, Row::App(_)) { f = i; break } t += if matches!(x, Row::Head(_)) { HEAD } else { ROW } } f };
        // fara lista, in stanga nu mai e nimic
        let side = if n > 0 { Some((true, top)) } else { self.menu.cur };
        let next = match (self.menu.cur, v) {
            (None, VK_LEFT) => side,
            (None, VK_DOWN | VK_RIGHT | VK_UP | VK_TAB) => if pins > 0 { Some((false, 0)) } else { side },
            (Some((false, i)), VK_LEFT) => if i % 4 == 0 { side } else { Some((false, i - 1)) },
            (Some((false, i)), VK_RIGHT) => Some((false, (i + 1).min(pins - 1))),
            (Some((false, i)), VK_DOWN) => Some((false, if i + 4 < pins { i + 4 } else { i })),
            (Some((false, i)), VK_UP) => Some((false, if i >= 4 { i - 4 } else { i })),
            (Some((false, _)), VK_TAB) => side,
            (Some((true, i)), VK_DOWN) => app(rows, i, 1).map(|i| (true, i)).or(self.menu.cur),
            (Some((true, i)), VK_UP) => app(rows, i, -1).map(|i| (true, i)).or(self.menu.cur),
            (Some((true, i)), VK_NEXT) => app(rows, (i + 10).min(n.saturating_sub(2)), 1).map(|i| (true, i)).or(self.menu.cur),
            (Some((true, i)), VK_PRIOR) => app(rows, i.saturating_sub(10).max(1), -1).or(app(rows, 0, 1)).map(|i| (true, i)),
            (Some((true, i)), VK_RIGHT | VK_TAB) => if pins > 0 { Some((false, 0)) } else { Some((true, i)) },
            (Some((z, i)), VK_RETURN) => {
                let id = if z { match rows[i] { Row::App(a) => self.apps[a].id.clone(), _ => return true } } else { self.start_pins()[i].id.clone() };
                self.start_run(&id);
                return true;
            }
            _ => return false,
        };
        self.menu.cur = next;
        if let Some((true, i)) = next {
            let t: f32 = self.menu.rows[..i].iter().map(|r| if matches!(r, Row::Head(_)) { HEAD } else { ROW }).sum();
            if t - HEAD < self.menu.to { self.menu.to = (t - HEAD).max(0.) } else if t + ROW > self.menu.to + list().h { self.menu.to = t + ROW - list().h }
            if self.menu.to != self.menu.y { self.wake() }
        }
        self.draw(K::Start);
        true
    }
    fn start_run(&mut self, id: &str) { sys::open(&apps::path(id)); self.start_close(false) }
    pub fn start_act(&mut self, a: Act) {
        match a {
            Act::Pin(i) => { let id = self.start_pins()[i].id.clone(); self.start_run(&id) }
            Act::Row(i) => { let id = self.apps[i].id.clone(); self.start_run(&id) }
            Act::Dir(i) => {
                let f = [&FOLDERID_Downloads, &FOLDERID_Documents, &FOLDERID_Pictures, &FOLDERID_Videos];
                match f.get(i as usize) { Some(f) => sys::open(&sys::folder(f).to_string_lossy()), None => sys::open("shell:MyComputerFolder") }
                self.start_close(false);
            }
            Act::Power(9) => { self.menu.pow = !self.menu.pow; self.draw(K::Start) }
            Act::Power(n) => { self.start_close(false); sys::power(n) }
            Act::Me => {
                let m = vec![crate::menu::it("Account settings", '\u{E77B}'), crate::menu::it("Sign out", '\u{F3B1}')];
                match crate::menu::pick(&self.g, self.start.hwnd, m, true) { Some(0) => { sys::open("ms-settings:yourinfo"); self.start_close(false) } Some(_) => self.start_act(Act::Power(4)), None => {} }
            }
            _ => {}
        }
    }
    pub fn start_menu(&mut self) {
        let (name, id) = match self.start.hover {
            Some(Act::Pin(i)) => { let p = &self.start_pins()[i]; (p.name.clone(), p.id.clone()) }
            Some(Act::Row(i)) => (self.apps[i].name.clone(), self.apps[i].id.clone()),
            Some(Act::Me) => return self.start_act(Act::Me),
            Some(Act::Res(i)) => return self.res_menu(i),
            _ => return,
        };
        self.app_menu(self.start.hwnd, name, id)
    }
    /// Click dreapta pe o aplicatie, in Start sau in cautare.
    pub fn app_menu(&mut self, own: HWND, name: String, id: String) {
        let has = |v: &Option<Vec<Pin>>| v.iter().flatten().any(|p| p.id == id);
        let (here, dock) = (has(&self.cfg.start), has(&self.cfg.pins));
        let file = self.apps.iter().find(|a| a.id == id).map(|a| a.target.clone()).filter(|t| t.contains(":\\"));
        let mut m: Vec<(&str, u8, char)> = vec![("Run as administrator", 0, '\u{E7EF}'), ("", 9, ' ')];
        if !pinned() {} else if here { m.push(("Unpin from Start", 1, '\u{E77A}')) } else if self.start_pins().len() < MAX { m.push(("Pin to Start", 1, '\u{E718}')) }
        m.push(if dock { ("Unpin from dock", 2, '\u{E77A}') } else { ("Keep in dock", 2, '\u{E718}') });
        m.push(("", 9, ' '));
        if file.is_some() { m.push(("Show in folder", 3, '\u{E8DA}')) }
        m.push(("Uninstall…", 4, '\u{E74D}'));
        let Some(n) = crate::menu::pick(&self.g, own, crate::menu::list(&m), false) else { return };
        let flip = |v: &mut Option<Vec<Pin>>, on: bool| { let v = v.get_or_insert_default(); if on { v.retain(|p| p.id != id) } else { v.push(Pin { name: name.clone(), id: id.clone() }) } };
        match m[n].1 {
            0 => { sys::open_admin(&apps::path(&id)); self.leave(false) }
            1 => { flip(&mut self.cfg.start, here); self.cfg.save(); self.unkept(&id); if self.menu.on { self.start_again() } }
            2 => { flip(&mut self.cfg.pins, dock); self.cfg.save(); self.unkept(&id); self.refresh() }
            3 => { if let Some(f) = file { sys::reveal(&f) } self.leave(false) }
            _ => { crate::setup::uninstall(&name); self.leave(false) }
        }
    }

    // ---------- desen ----------
    pub fn v_start(&self, c: &Ctx) {
        self.v_field(c, "Type to search apps and files");
        c.fill(r(16., 60., wide() - 32., 1.), 0., rgb(0xffffff, 0.12));
        if !self.q.s.is_empty() { self.v_results(c, wide(), 66.) } else {
            if lists() { self.v_apps(c) }
            if pinned() { self.v_pins(c) }
            if opts::on(S::Dirs) { self.v_dirs(c) }
        }
        self.v_foot(c);
    }
    fn mark(&self, c: &Ctx, b: R, rad: f32, over: bool, cur: bool) {
        if cur { c.fill(b, rad, rgb(0xffffff, 0.18)) } else if over { c.fill(b, rad, rgb(0xffffff, 0.11)) }
    }
    fn v_apps(&self, c: &Ctx) {
        let all = list();
        c.text("All apps", r(all.x + 12., 70., 200., 26.), 12.5, 600, SOFT, Al::L);
        if self.menu.rows.is_empty() { return c.text("Loading…", r(all.x + 12., all.y, 200., 30.), 13., 400, DIM, Al::L) }
        c.inside(all, || {
            let mut y = all.y - self.menu.y;
            for (n, x) in self.menu.rows.iter().enumerate() {
                let h = if matches!(x, Row::Head(_)) { HEAD } else { ROW };
                let t = y;
                y += h;
                if t + h <= all.y { continue }
                if t >= all.y + all.h { break }
                match x {
                    Row::Head(l) => c.text(&l.to_string(), r(all.x + 13., t + 6., 40., 20.), 12., 650, acc(), Al::L),
                    Row::App(i) => {
                        let b = r(all.x, t, all.w - 12., ROW);
                        let (a, z) = (t.max(all.y), (t + ROW).min(all.y + all.h));
                        let over = c.hit(r(b.x, a, b.w, z - a), Act::Row(*i));
                        self.mark(c, r(b.x, b.y + 1., b.w, ROW - 2.), 10., over, self.menu.cur == Some((true, n)));
                        let app = &self.apps[*i];
                        if let Some(Some(p)) = self.icons.get(&sized(&app.id, 24)) { c.image(p, r(b.x + 11., (b.y + 7.).round(), 24., 24.), 0.) }
                        c.text(&app.name, r(b.x + 46., b.y, b.w - 54., ROW - 1.), 13.5, 450, WHITE, Al::L);
                    }
                }
            }
        });
        if self.most() > 0. {
            let (t, n) = self.thumb();
            let over = c.hit(r(all.x + all.w - 10., all.y, 14., all.h), Act::Roll) || self.menu.bar.is_some();
            let w = if over { 6. } else { 3. };
            c.fill(r(all.x + all.w - 1. - w / 2. - 2., t, w, n), w / 2., rgb(0xffffff, if over { 0.5 } else { 0.26 }));
        }
    }
    fn v_pins(&self, c: &Ctx) {
        let x = gx() + 12.;
        c.text("Pinned", r(x, 70., 200., 26.), 12.5, 600, SOFT, Al::L);
        let pins = self.start_pins();
        if pins.is_empty() { c.wrap(if lists() { "Right-click an app in the list and choose “Pin to Start”." } else { "Type to find an app, then right-click it and choose “Pin to Start”." }, r(x, TOP + 4., 380., 50.), 13., 400, DIM, Al::L) }
        let held = self.menu.hold.as_ref().filter(|h| h.on).map(|h| h.i);
        for i in (0..pins.len()).filter(|i| Some(*i) != held).chain(held) {
            let (Some(p), Some(m)) = (pins.get(i), self.menu.mv.get(i)) else { continue };
            let b = r(m.0, m.1, CW, CH).inset(2.);
            let over = c.hit(b, Act::Pin(i)) && held.is_none();
            if Some(i) == held { c.fill(b, 14., rgb(0xffffff, 0.24)) } else { self.mark(c, b, 14., over, self.menu.cur == Some((false, i))) }
            let ic = r((b.x + (b.w - 40.) / 2.).round(), (b.y + 10.).round(), 40., 40.);
            match self.icons.get(&sized(&p.id, 40)) {
                Some(Some(x)) => c.image(x, ic, 0.),
                Some(None) => { c.fill(ic.inset(2.), 10., rgb(0xffffff, 0.18)); c.text(&p.name.chars().take(1).collect::<String>().to_uppercase(), ic, 17., 600, WHITE, Al::C) }
                None => {}
            }
            c.text(&p.name, r(b.x + 5., b.y + 54., b.w - 10., 20.), 12., 500, WHITE, Al::C);
        }
    }
    fn v_dirs(&self, c: &Ctx) {
        for (i, (ch, t)) in DIRS.iter().enumerate() {
            let b = r(gx() + i as f32 * 84., 460., 80., 54.);
            let over = c.hit(b, Act::Dir(i as u8));
            c.fill(b, 13., rgb(0xffffff, if over { 0.17 } else { 0.08 }));
            c.icon(*ch, r(b.x, b.y + 7., b.w, 22.), 16., acc());
            c.text(t, r(b.x + 2., b.y + 30., b.w - 4., 18.), 11.5, 500, WHITE, Al::C);
        }
    }
    fn v_foot(&self, c: &Ctx) {
        let (y, all, gear) = (MH - 58., wide(), opts::on(S::Gear));
        c.fill(r(16., y, all - 32., 1.), 0., rgb(0xffffff, 0.12));
        // in fereastra ingusta, butoanele de oprire au nevoie de tot randul
        if opts::n(S::Face) != 2 && (all > 600. || !self.menu.pow) { self.v_me(c, y, if all < 600. && gear { 210. } else { 256. }) }
        let x = all - 20. - 36.;
        c.ibtn(r(x, y + 11., 36., 36.), if self.menu.pow { '\u{E711}' } else { '\u{E7E8}' }, if self.menu.pow { 12. } else { 16. }, Act::Power(9), self.menu.pow);
        if self.menu.pow {
            let mut x = x - 8.;
            for (i, (t, w)) in POWER.iter().enumerate().rev() { x -= w; c.pill(r(x, y + 13., *w, 32.), t, Act::Power(i as u8), false); x -= 8. }
        } else if gear { c.ibtn(r(x - 42., y + 11., 36., 36.), '\u{E713}', 16., Act::Sets, false); c.pill(r(x - 42. - 126., y + 13., 118., 32.), "Abur settings", Act::Setup, false) }
    }
    /// Contul tau, pana la latimea `most`.
    fn v_me(&self, c: &Ctx, y: f32, most: f32) {
        let me = &self.menu.me;
        let w = (self.g.measure(&me.name, 13.5, 550) + 65.).ceil().min(most);
        let b = r(14., y + 7., w, 44.);
        let over = c.hit(b, Act::Me);
        self.mark(c, b, 14., over, false);
        let b = r(20., y + 12., FACE, FACE);
        if let Face::Here(p) = &me.pic { c.cover(p, b, b.w / 2., 1.); c.line(b.inset(0.5), b.w / 2. - 0.5, 1., rgb(0xffffff, 0.16)) }
        else { c.fill(b, b.w / 2., Col { a: 0.34, ..acc() }) }
        if let Face::None = me.pic { c.text(&me.name.chars().take(1).collect::<String>().to_uppercase(), r(b.x, b.y - 1., b.w, b.h), 15., 650, WHITE, Al::C) }
        c.text(&me.name, r(64., y + 12., w - 58., 33.), 13.5, 550, WHITE, Al::L);
    }
}
