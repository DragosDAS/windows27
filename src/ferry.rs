//! Fisiere trase peste dock: dockul iese la iveala, stand pe o iconita vine in fata fereastra ei, iar lasate pe
//! iconita se deschid cu aplicatia aceea.
use super::*;
use std::cell::Cell;
use windows::Win32::System::Com::*;
use windows::Win32::System::Ole::*;
use windows::Win32::System::SystemServices::MODIFIERKEYS_FLAGS;

/// Ce e tras acum peste noi. `files`: fisiere adevarate, nu text sau linkuri; `gone`: a plecat de pe dock, dar
/// butonul e inca apasat.
#[derive(Default)]
pub struct Load { files: bool, at: Option<(K, Act)>, pub gone: bool }
/// Windows vrea raspunsul pe loc, deci aplicatia il lasa aici de la miscarea de dinainte.
static TAKES: std::sync::atomic::AtomicBool = std::sync::atomic::AtomicBool::new(false);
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
        *e = if !TAKES.load(SeqCst) { DROPEFFECT_NONE } else if (*e).0 & DROPEFFECT_COPY.0 != 0 { DROPEFFECT_COPY } else { *e & DROPEFFECT_LINK };
    }
    fn tell(&self, what: usize, files: bool, p: &POINTL) { push(self.k, self.h, A_LOAD, what | (files as usize) << 8, (p.x as u16 as isize) | (p.y as i16 as isize) << 16) }
}
impl IDropTarget_Impl for Quay_Impl {
    fn DragEnter(&self, d: Ref<IDataObject>, _: MODIFIERKEYS_FLAGS, p: &POINTL, e: *mut DROPEFFECT) -> Result<()> {
        unsafe {
            TAKES.store(false, SeqCst);
            self.last.set((p.x, p.y));
            self.tell(1, d.as_ref().is_some_and(|d| !crate::files::ops::files_in(d).is_empty()), p);
            self.answer(e);
            if let (Some(h), Some(d)) = (&self.help, d.as_ref()) { let _ = h.DragEnter(self.h, d, &POINT { x: p.x, y: p.y }, *e); }
        }
        Ok(())
    }
    fn DragOver(&self, _: MODIFIERKEYS_FLAGS, p: &POINTL, e: *mut DROPEFFECT) -> Result<()> {
        unsafe {
            if self.last.replace((p.x, p.y)) != (p.x, p.y) { self.tell(2, false, p) }
            self.answer(e);
            if let Some(h) = &self.help { let _ = h.DragOver(&POINT { x: p.x, y: p.y }, *e); }
        }
        Ok(())
    }
    fn DragLeave(&self) -> Result<()> {
        self.tell(0, false, &POINTL::default());
        if let Some(h) = &self.help { unsafe { let _ = h.DragLeave(); } }
        Ok(())
    }
    fn Drop(&self, d: Ref<IDataObject>, _: MODIFIERKEYS_FLAGS, p: &POINTL, e: *mut DROPEFFECT) -> Result<()> {
        unsafe {
            self.answer(e);
            if let (Some(h), Some(d)) = (&self.help, d.as_ref()) { let _ = h.Drop(d, &POINT { x: p.x, y: p.y }, *e); }
            if *e != DROPEFFECT_NONE { if let Some(d) = d.as_ref() { *DROP.lock().unwrap() = crate::files::ops::files_in(d) } }
            self.tell(3, false, p);
        }
        Ok(())
    }
}

/// Poate deschide fisiere? Cosul, calculatorul si fereastra de sarcini nu.
fn opens(it: &Item) -> bool { !it.key.starts_with("shell:") && !crate::apps::is_calc(&it.key) && !it.key.to_lowercase().ends_with("taskmgr.exe") && it.name != "Task Manager" }

impl App {
    /// `w`: 1 a intrat, 2 s-a miscat, 0 a plecat, 3 a dat drumul; `l`: punctul de pe ecran.
    pub fn loaded(&mut self, k: K, h: HWND, w: usize, l: isize) {
        let what = w & 0xff;
        if !opts::on(S::Drop) { TAKES.store(false, SeqCst); self.load = None; return }
        if what == 1 { self.load = Some(Load { files: w >> 8 != 0, ..Default::default() }) }
        let Some(files) = self.load.as_ref().map(|x| x.files) else { return };
        if what == 0 { return self.unload(true) }
        if k == K::Foot {
            // pe fasia de jos nu ai unde sa le lasi; doar cheama dockul
            if what == 3 { return self.unload(false) }
            return if let Some(b) = self.bays.iter().find(|b| b.foot == h && !b.peek) { if what == 1 { timer(self.ctl, T::Foot, (opts::n(S::Wait) as u32).max(if b.cov == Cover::Fullscreen { 320 } else { 120 })) } };
        }
        let mut p = POINT { x: l as i16 as i32, y: (l >> 16) as i16 as i32 };
        unsafe { let _ = ScreenToClient(h, &mut p); }
        let Some(g) = self.glass(k) else { return };
        let act = g.at(g.pt((p.x as u16 as isize) | (p.y as i16 as isize) << 16)).map(|x| x.1);
        let act = act.map(|a| if let Act::End(i) = a { Act::Pick(i) } else { a });
        g.hover = act;
        let at = act.map(|a| (k, a));
        let takes = files && matches!(act, Some(Act::Item(i)) if opens(&self.items[i]));
        TAKES.store(takes, SeqCst);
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
        self.loaded(K::Dock, h, what | 256, (c.x as u16 as isize) | (c.y as i16 as isize) << 16)
    }
    fn unload(&mut self, gone: bool) {
        stop(self.ctl, T::Load); stop(self.ctl, T::Foot);
        TAKES.store(false, SeqCst);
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
