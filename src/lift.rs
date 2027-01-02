//! Deschiderea unei ferestre minimizate. Windows asteapta cam 200 ms prima imagine a aplicatiei si, daca ea
//! intarzie, renunta la animatie si pune fereastra brusc pe ecran. De aceea animatia o facem noi, din imaginea
//! pe care Windows o pastreaza oricum. Porneste odata cu a lui, din acelasi punct, si e mereu putin in fata,
//! deci o acopera: se vede una singura, si cand a lui merge, si cand lipseste.
use super::*;

/// Cat creste imaginea si cat ramane peste fereastra adevarata (care poate aparea abia dupa 230 ms).
const GROW: i64 = 180;
const KEEP: u32 = 340;

pub struct Lift { h: HWND, _pic: Flight }

impl App {
    /// Aduce o fereastra in fata; daca e minimizata, creste din iconita ei.
    pub fn raise(&mut self, h: HWND) {
        #[cfg(feature = "probe")]
        crate::log(&format!("ridic {:?}", h.0));
        self.answer(h);
        unsafe {
            if self.lift.as_ref().is_some_and(|l| l.h == h) { return }
            self.lift_end();
            if !IsIconic(h).as_bool() { return sys::activate(h) }
            let Some((to, full)) = sys::landing(h) else { return sys::activate(h) };
            // fara iconita in dock creste din marginea pe care sta el
            let from = home(h).unwrap_or_else(|| { let ((x, y), (cx, cy)) = (self.side.out(), ((to.left + to.right) as f32 / 2., (to.top + to.bottom) as f32 / 2.)); let p = (cx + x * ((to.right - to.left) as f32 / 2. - 20.), cy + y * ((to.bottom - to.top) as f32 / 2. - 20.)); RECT { left: p.0 as i32 - 20, top: p.1 as i32 - 20, right: p.0 as i32 + 20, bottom: p.1 as i32 + 20 } });
            // Minimizata, fereastra noastra de fisiere are in Windows doar o imagine de 160x28. Creste singura.
            if sys::class_of(h) == "AburFisiere" {
                let mut ok = 0;
                SendMessageTimeoutW(h, crate::files::A_RISE, WPARAM(mid(from).x as i16 as u16 as usize), LPARAM(0), SMTO_ABORTIFHUNG, 250, Some(&mut ok));
                return sys::activate(h);
            }
            let all = RECT { left: to.left.min(from.left), top: to.top.min(from.top), right: to.right.max(from.right), bottom: to.bottom.max(from.bottom) };
            let _ = SetWindowPos(self.air, Some(self.bays[self.bay_at(mid(to))].dock.hwnd), all.left, all.top, all.right - all.left, all.bottom - all.top, SWP_NOACTIVATE | SWP_SHOWWINDOW);
            let px = |a: RECT| r((a.left - all.left) as f32, (a.top - all.top) as f32, (a.right - a.left) as f32, (a.bottom - a.top) as f32);
            match Flight::new(self.air, h, px(from), px(to), full, GROW) {
                Ok(p) => { self.lift = Some(Lift { h, _pic: p }); timer(self.ctl, T::Lift, KEEP) }
                Err(e) => { crate::log(&format!("deschidere: {e}")); let _ = ShowWindow(self.air, SW_HIDE); }
            }
            sys::activate(h)
        }
    }
    pub fn lift_end(&mut self) {
        stop(self.ctl, T::Lift);
        if self.lift.take().is_some() { unsafe { let _ = ShowWindow(self.air, SW_HIDE); } }
    }
}
