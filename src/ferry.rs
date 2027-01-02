//! Fisiere trase peste dock: dockul iese la iveala, stand pe o iconita vine in fata fereastra ei, iar lasate pe
//! iconita se deschid cu aplicatia aceea. Scurtaturile si programele raman fixate in dock, unde le lasi.
use super::*;
use std::cell::Cell;
use windows::Win32::System::Com::*;
use windows::Win32::System::Ole::*;
use windows::Win32::System::SystemServices::MODIFIERKEYS_FLAGS;

/// Ce e tras acum peste noi. `files`: fisiere adevarate, nu text sau linkuri; `pins`: doar din cele care raman in dock;
/// `gone`: a plecat de pe dock, dar butonul e inca apasat.
#[derive(Default)]
pub struct Load { files: bool, pins: bool, at: Option<(K, Act)>, pub gone: bool }
/// Windows vrea raspunsul pe loc, deci aplicatia il lasa aici de la miscarea de dinainte.
static TAKES: std::sync::atomic::AtomicU8 = std::sync::atomic::AtomicU8::new(NO);
const NO: u8 = 0;
const OPEN: u8 = 1;
const PIN: u8 = 2;
static DROP: Mutex<Vec<PathBuf>> = Mutex::new(vec![]);
/// Cat stai pe o iconita pana vine fereastra ei in fata.
const LINGER: u32 = 550;

#[implement(IDropTarget)]
struct Quay { h: HWND, k: K, help: Option<IDropTargetHelper>, last: Cell<(i32, i32)> }
/// Fereastra `h` primeste ce tragi peste ea.
pub fn open(h: HWND, k: K) {
    unsafe {
        let help = CoCreateInstance(&CLSID_DragDropHelper, None, CLSCTX_ALL).ok();
        let t: IDropTarget = Quay { h, k, help, last: Cell::new((i32::MIN, 0)) }.into();
        if let Err(e) = RegisterDragDrop(h, &t) { crate::log(&format!("tras pe dock: {e}")) }
    }
}
pub fn close(h: HWND) { unsafe { let _ = RevokeDragDrop(h); } }
impl Quay_Impl {
    /// Niciodata „mutare”: atunci cel de la care vin le-ar sterge dupa.
    unsafe fn answer(&self, e: *mut DROPEFFECT) {
        let (how, link) = (TAKES.load(SeqCst), *e & DROPEFFECT_LINK);
        *e = if how == NO { DROPEFFECT_NONE } else if how == PIN && link != DROPEFFECT_NONE { link } else if (*e).0 & DROPEFFECT_COPY.0 != 0 { DROPEFFECT_COPY } else { link };
    }
    fn tell(&self, what: usize, p: &POINTL) { push(self.k, self.h, A_LOAD, what, (p.x as u16 as isize) | (p.y as i16 as isize) << 16) }
}
impl IDropTarget_Impl for Quay_Impl {
    fn DragEnter(&self, d: Ref<IDataObject>, _: MODIFIERKEYS_FLAGS, p: &POINTL, e: *mut DROPEFFECT) -> Result<()> {
        unsafe {
            TAKES.store(NO, SeqCst);
            self.last.set((p.x, p.y));
            self.tell(1 | kind(&d.as_ref().map(crate::files::ops::files_in).unwrap_or_default()), p);
            self.answer(e);
            if let (Some(h), Some(d)) = (&self.help, d.as_ref()) { let _ = h.DragEnter(self.h, d, &POINT { x: p.x, y: p.y }, *e); }
        }
        Ok(())
    }
    fn DragOver(&self, _: MODIFIERKEYS_FLAGS, p: &POINTL, e: *mut DROPEFFECT) -> Result<()> {
        unsafe {
            if self.last.replace((p.x, p.y)) != (p.x, p.y) { self.tell(2, p) }
            self.answer(e);
            if let Some(h) = &self.help { let _ = h.DragOver(&POINT { x: p.x, y: p.y }, *e); }
        }
        Ok(())
    }
    fn DragLeave(&self) -> Result<()> {
        self.tell(0, &POINTL::default());
        if let Some(h) = &self.help { unsafe { let _ = h.DragLeave(); } }
        Ok(())
    }
    fn Drop(&self, d: Ref<IDataObject>, _: MODIFIERKEYS_FLAGS, p: &POINTL, e: *mut DROPEFFECT) -> Result<()> {
        unsafe {
            self.answer(e);
            if let (Some(h), Some(d)) = (&self.help, d.as_ref()) { let _ = h.Drop(d, &POINT { x: p.x, y: p.y }, *e); }
            if *e != DROPEFFECT_NONE { if let Some(d) = d.as_ref() { *DROP.lock().unwrap() = crate::files::ops::files_in(d) } }
            self.tell(3, p);
        }
        Ok(())
    }
}

/// Ce fel de lucruri sunt, langa numarul miscarii.
fn kind(v: &[PathBuf]) -> usize { if v.is_empty() { 0 } else if v.iter().all(|p| crate::apps::keeps(p)) { 0x300 } else { 0x100 } }
/// Poate deschide fisiere? Cosul, calculatorul si fereastra de sarcini nu.
fn opens(it: &Item) -> bool { !it.key.starts_with("shell:") && !crate::apps::is_calc(&it.key) && !it.key.to_lowercase().ends_with("taskmgr.exe") && it.name != "Task Manager" }

impl App {
    /// `w`: 1 a intrat, 2 s-a miscat, 0 a plecat, 3 a dat drumul; `l`: punctul de pe ecran.
    pub fn loaded(&mut self, k: K, h: HWND, w: usize, l: isize) {
        let what = w & 0xff;
        if what == 1 { self.load = Some(Load { files: w & 0x100 != 0, pins: w & 0x200 != 0, ..Default::default() }) }
        let Some((files, pins)) = self.load.as_ref().map(|x| (x.files, x.pins)) else { return };
        if !pins && !opts::on(S::Drop) { TAKES.store(NO, SeqCst); self.load = None; return }
        if what == 0 { return self.unload(true) }
        if k == K::Foot {
            // pe fasia de jos nu ai unde sa le lasi; doar cheama dockul
            if what == 3 { return self.unload(false) }
            return if let Some(b) = self.bays.iter().find(|b| b.foot == h && !b.peek) { if what == 1 { timer(self.ctl, T::Foot, (opts::n(S::Wait) as u32).max(if b.cov == Cover::Fullscreen { 320 } else { 120 })) } };
        }
        let mut p = POINT { x: l as i16 as i32, y: (l >> 16) as i16 as i32 };
        unsafe { let _ = ScreenToClient(h, &mut p); }
        if pins && k == K::Dock { return self.berth(what, POINT { x: l as i16 as i32, y: (l >> 16) as i16 as i32 }) }
        let Some(g) = self.glass(k) else { return };
        let act = g.at(g.pt((p.x as u16 as isize) | (p.y as i16 as isize) << 16)).map(|x| x.1);
        let act = act.map(|a| if let Act::End(i) = a { Act::Pick(i) } else { a });
        g.hover = act;
        let at = act.map(|a| (k, a));
        let takes = files && matches!(act, Some(Act::Item(i)) if opens(&self.items[i]));
        TAKES.store(if takes { OPEN } else { NO }, SeqCst);
        if what == 3 {
            let v = std::mem::take(&mut *DROP.lock().unwrap());
            self.unload(false);
            if let (Some(Act::Item(i)), false) = (act, v.is_empty()) { self.open_with(i, v) }
            return;
        }
        let Some(x) = self.load.as_mut() else { return };
        if x.at == at && what != 1 { return }
        x.at = at;
        match act {
            Some(Act::Item(_) | Act::Pick(_)) => timer(self.ctl, T::Load, LINGER),
            _ => stop(self.ctl, T::Load),
        }
        if k == K::Hover { return self.draw(k) }
        self.dirty = true;
        self.go();
        match act {
            Some(a @ Act::Item(i)) => {
                if self.hov.on && self.hover_next(Some(i)) { return }
                let t = if takes { format!("Open with {}", self.items[i].name) } else { self.items[i].name.clone() };
                self.tip_at(K::Dock, a, &t)
            }
            _ => self.tip.show(false),
        }
    }
    #[cfg(feature = "probe")]
    pub fn ferry_test(&mut self, what: usize) {
        let (c, h) = (sys::cursor(), self.dock().hwnd);
        if what == 3 { *DROP.lock().unwrap() = std::fs::read_to_string(std::env::var("ABUR_PROBA").unwrap_or_default()).unwrap_or_default().trim_start_matches('\u{feff}').lines().map(PathBuf::from).collect() }
        let v: Vec<PathBuf> = if what == 1 { std::fs::read_to_string(std::env::var("ABUR_PROBA").unwrap_or_default()).unwrap_or_default().trim_start_matches('\u{feff}').lines().map(PathBuf::from).collect() } else { vec![] };
        self.loaded(K::Dock, h, what | if what == 1 { kind(&v).max(0x100) } else { 0 }, (c.x as u16 as isize) | (c.y as i16 as isize) << 16)
    }
    fn unload(&mut self, gone: bool) {
        stop(self.ctl, T::Load); stop(self.ctl, T::Foot);
        TAKES.store(NO, SeqCst);
        // lasata aici, locul ramane deschis pana vine iconita
        if gone && self.slot.take().is_some() { self.widen() }
        self.load = gone.then(|| Load { gone: true, ..Default::default() });
        self.bays[self.cur].dock.hover = None;
        if self.hov.on { self.hover_w.hover = None; self.draw(K::Hover) }
        self.tip.show(false);
        self.dirty = true;
        self.go();
        timer(self.ctl, T::Peek, 380);
    }
    /// Ai stat destul pe acelasi loc: aducem fereastra in fata, ca sa le poti lasa in ea.
    pub fn load_tick(&mut self) {
        let Some((_, a)) = self.load.as_ref().and_then(|l| l.at) else { return };
        match a {
            Act::Item(i) => match self.items.get(i).map(|x| x.wins.clone()).as_deref() {
                Some([h]) => { let h = *h; if unsafe { GetForegroundWindow() } != h { self.tip.show(false); self.raise(h) } }
                Some([_, _, ..]) => self.hover_open(i),
                _ => {}
            },
            Act::Pick(i) => if let Some(h) = self.hov.cards.get(i).map(|c| c.h) { self.raise(h) },
            _ => {}
        }
    }
    /// O scurtatura peste dock: iconitele ii fac loc sub mouse; lasata, ramane acolo.
    fn berth(&mut self, what: usize, p: POINT) {
        TAKES.store(PIN, SeqCst);
        if what == 1 { self.hover_close() }
        // socotit dupa dockul deja largit: altfel locul ar sari cat timp se intinde
        let first = self.slot.is_none();
        if first { self.slot = Some(0) }
        let b = &self.bays[self.cur];
        let a = self.icon_at(b, 0, true);
        let x = if b.side.up() { p.y - a.top } else { p.x - a.left } as f32 / (cell() * b.dock.s);
        let to = (x.floor().max(0.) as usize).min(self.items.len());
        if first || self.slot != Some(to) {
            self.slot = Some(to);
            self.widen();
            let b = &self.bays[self.cur];
            self.tip_by(b.along(self.icon_at(b, to, true)), "Keep in dock");
        }
        if what != 3 { return }
        let v = std::mem::take(&mut *DROP.lock().unwrap());
        self.unload(false);
        let (apps, dir) = (self.apps.clone(), Cfg::links());
        // o scurtatura spre alt calculator poate raspunde greu
        std::thread::spawn(move || {
            unsafe { let _ = CoInitializeEx(None, COINIT_APARTMENTTHREADED); }
            post(Ui::Keep(to, v.iter().filter_map(|p| crate::apps::keep(&apps, p, &dir)).collect()))
        });
    }
    /// Le fixeaza una dupa alta de la locul `at`. Ce era deja in dock doar se muta acolo.
    pub fn kept(&mut self, mut at: usize, v: Vec<(String, String)>) {
        self.slot = None;
        let mut o: Vec<String> = self.items.iter().map(|i| i.key.clone()).collect();
        at = at.min(o.len());
        let mut old = vec![];
        for (name, mut id) in v {
            if let Some(i) = o.iter().position(|k| sys::same(k, &id)) { id = o.remove(i); old.push(id.clone()); if i < at { at -= 1 } }
            o.insert(at, id.clone());
            at += 1;
            let p = self.cfg.pins.get_or_insert_default();
            if !p.iter().any(|p| sys::same(&p.id, &id)) { p.push(Pin { name, id }) }
        }
        o.extend(self.cfg.order.iter().filter(|k| !o.contains(k)).cloned().collect::<Vec<_>>());
        self.cfg.order = o;
        self.cfg.save();
        self.refresh();
        for i in 0..self.items.len() { if old.contains(&self.items[i].key) { self.mv[i].hv = -190. } }
        self.widen();
    }
    /// Scoasa de peste tot: copia facuta de noi nu mai are rost.
    pub fn unkept(&self, id: &str) {
        if std::path::Path::new(id).parent() == Some(Cfg::links().as_path()) && ![&self.cfg.pins, &self.cfg.start].iter().any(|v| v.iter().flatten().any(|p| p.id == id)) { let _ = std::fs::remove_file(id); }
    }
    fn open_with(&mut self, i: usize, v: Vec<PathBuf>) {
        let it = self.items[i].clone();
        // in fereastra noastra: folderul se deschide, fisierul se arata la locul lui
        if it.key == "Microsoft.Windows.Explorer" {
            for p in v.iter().take(8) { let s = p.to_string_lossy(); if p.is_dir() { sys::open(&s) } else { sys::reveal(&s) } }
            return;
        }
        // programul care ruleaza deja stie mai bine decat scurtatura lui, care poate fi a unui instalator
        let exe = it.wins.first().map(|h| sys::exe_at(*h)).filter(|e| !e.is_empty() && !e.to_lowercase().ends_with("\\applicationframehost.exe"))
            .or_else(|| self.apps.iter().find(|a| a.id == it.key).map(|a| a.target.clone())).unwrap_or_default();
        #[cfg(feature = "probe")]
        crate::log(&format!("lasate pe {}: {} fisiere, program {exe}", it.name, v.len()));
        self.mv[i].hv = -190.;
        self.go();
        sys::open_with(&it.key, &exe, &v);
    }
}
