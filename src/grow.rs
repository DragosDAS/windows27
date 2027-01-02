//! Ferestrele noastre, redeschise dupa ce au fost minimizate. Cat sunt minimizate, Windows tine din ele doar un
//! coltisor de 160x28 si l-ar intinde cat toata fereastra. De aceea ii oprim animatia si cresc singure, oricine le-ar
//! redeschide: dockul, Alt+Tab, alt program.
use crate::gfx::{Gfx, Glass};
use crate::sys;
use std::sync::atomic::{AtomicBool, AtomicI32, Ordering::SeqCst};
use windows::core::{h, BOOL};
use windows::Win32::Foundation::*;
use windows::Win32::Graphics::Dwm::{DwmSetWindowAttribute, DWMWA_TRANSITIONS_FORCEDISABLED};
use windows::Win32::UI::WindowsAndMessaging::*;

const A_RISE: u32 = WM_APP + 20;
const T_RISE: usize = 90;
/// De unde creste, pe orizontala ecranului; nimic inseamna de la mijlocul ei.
static FROM: AtomicI32 = AtomicI32::new(i32::MIN);
static UP: AtomicBool = AtomicBool::new(false);

pub fn ours(h: HWND) -> bool { matches!(sys::class_of(h).as_str(), "AburFisiere" | "AburSetari" | "AburSarcini" | "AburCalculator") }
/// O redeschide, crescand din punctul `x` al ecranului. Intoarce dupa ce e pe ecran.
pub fn open(h: HWND, x: i32) { unsafe { SendMessageTimeoutW(h, A_RISE, WPARAM(x as i16 as u16 as usize), LPARAM(0), SMTO_ABORTIFHUNG, 500, None); } }
/// Fara animatiile Windows, cat o facem noi.
unsafe fn still(h: HWND, on: bool) { let v = BOOL::from(on); let _ = DwmSetWindowAttribute(h, DWMWA_TRANSITIONS_FORCEDISABLED, &v as *const _ as _, 4); }

/// Se cheama la inceputul fiecarui mesaj. `gl` imprumuta sticla ferestrei.
pub unsafe fn on(h: HWND, m: u32, w: WPARAM, gl: &dyn Fn(&dyn Fn(&Gfx, &Glass))) -> Option<LRESULT> {
    match m {
        A_RISE => {
            FROM.store(w.0 as u16 as i16 as i32, SeqCst);
            if IsIconic(h).as_bool() { let _ = ShowWindow(h, SW_RESTORE); }
            FROM.store(i32::MIN, SeqCst);
            return Some(LRESULT(1));
        }
        // vine inainte sa apara: pana creste nu se vede nimic din ea
        WM_QUERYOPEN => {
            still(h, true);
            UP.store(true, SeqCst);
            gl(&|_, g| { let _ = g.body.StopAnimation(h!("Opacity")); let _ = g.body.SetOpacity(0.); });
            #[cfg(feature = "probe")]
            crate::log(&format!("CRESTE ascuns {}", sys::class_of(h)));
        }
        WM_SIZE if w.0 as u32 != SIZE_MINIMIZED && UP.swap(false, SeqCst) => {
            let x = FROM.load(SeqCst);
            gl(&|c, g| { let b = g.rect(); let _ = g.zoom(c, true, 230, (if x == i32::MIN { 0.5 } else { (x - b.left) as f32 / (b.right - b.left).max(1) as f32 }, 1.), 0.5, 0.25); });
            SetTimer(Some(h), T_RISE, 320, None);
            #[cfg(feature = "probe")]
            gl(&|_, g| crate::log(&format!("CRESTE {} de la {} marit={}", sys::class_of(h), if x == i32::MIN { "mijloc".into() } else { x.to_string() }, IsZoomed(h).as_bool() as u8 + g.body.Opacity().is_err() as u8 * 2)));
        }
        WM_TIMER if w.0 == T_RISE => {
            let _ = KillTimer(Some(h), T_RISE);
            still(h, false);
            #[cfg(feature = "probe")]
            gl(&|_, g| crate::log(&format!("CRESTE gata {} {:?}", sys::class_of(h), g.body.Opacity())));
            return Some(LRESULT(0));
        }
        _ => {}
    }
    None
}
