//! Click dreapta pe desktop, prins inainte sa ajunga la Windows, ca sa apara meniul nostru.
//! Firul asta traieste doar cat se vede o bucata de desktop: in jocuri si sub ferestre maximizate nu exista.
//! Carligul ne-ar trezi la fiecare miscare, de sute de ori pe secunda, oriunde ai fi. De aceea sta pus doar cat mouse-ul
//! e pe loc, deci nu costa nimic, si cat e pe desktop. Prima miscare ne trezeste, apoi il luam si ne uitam din cand in
//! cand unde a ajuns.
//! Daca restul aplicatiei nu mai raspunde, clicul trece mai departe si vine meniul Windows.
use crate::{app, keys, sys};
use std::sync::atomic::{AtomicBool, AtomicI64, AtomicU32, Ordering::*};
use windows::Win32::Foundation::*;
use windows::Win32::System::LibraryLoader::GetModuleHandleW;
use windows::Win32::System::Threading::*;
use windows::Win32::UI::Input::KeyboardAndMouse::*;
use windows::Win32::UI::WindowsAndMessaging::*;

static TID: AtomicU32 = AtomicU32::new(0);
/// Unde ai apasat, cat tii butonul; `NONE` cand nu tii nimic.
static AT: AtomicI64 = AtomicI64::new(NONE);
/// Cand ai apasat. Daca intre timp s-a blocat ecranul, ridicarea butonului nu mai ajunge la noi.
static WHEN: AtomicU32 = AtomicU32::new(0);
const NONE: i64 = i64::MIN;
/// Semnul pe apasarile trimise de noi, ca sa nu le prindem tot noi.
const MARK: usize = 0x4162_7573;
/// La cate milisecunde ne uitam dupa mouse cat se misca, si cat de rar verificam pe loc ca Windows nu ne-a scos carligul.
const LOOK: u32 = 15;
const ALIVE: u32 = 5000;
/// Mouse-ul sta pe loc: urmatoarea miscare trebuie anuntata.
static IDLE: AtomicBool = AtomicBool::new(false);
const STIR: u32 = WM_APP + 1;

/// O plimbare a mouse-ului, numarata in priviri.
#[derive(Default)]
struct Walk { age: u32, still: u32, went: bool }
impl Walk {
    /// La inceput carligul ramane pus: cine arunca mouse-ul si da clic pe loc termina inainte sa apucam sa ne uitam.
    const START: u32 = 6;
    /// O pauza mai scurta nu e o oprire.
    const STOP: u32 = 8;
    /// Spune daca s-a oprit. Intr-un joc mouse-ul trimite miscari desi sageata sta; atunci nu ne grabim inapoi.
    fn look(&mut self, moved: bool) -> bool {
        self.age += 1;
        if moved { (self.still, self.went) = (0, true) } else { self.still += 1 }
        self.still >= if self.went { Self::STOP } else { 200 }
    }
    fn fresh(&self) -> bool { self.age <= Self::START }
}

pub fn pack(p: POINT) -> i64 { (p.y as i64) << 32 | p.x as u32 as i64 }
pub fn open(l: i64) -> POINT { POINT { x: l as i32, y: (l >> 32) as i32 } }

pub fn watch(on: bool) {
    let t = TID.load(SeqCst);
    if on == (t != 0) { return }
    if !on { TID.store(0, SeqCst); AT.store(NONE, SeqCst); unsafe { let _ = PostThreadMessageW(t, WM_QUIT, WPARAM(0), LPARAM(0)); } return }
    let (tx, rx) = std::sync::mpsc::channel();
    let _ = std::thread::Builder::new().stack_size(128 * 1024).spawn(move || unsafe {
        let _ = SetThreadPriority(GetCurrentThread(), THREAD_PRIORITY_HIGHEST);
        let mut m = MSG::default();
        // un fir primeste mesaje abia dupa ce le cere prima data
        let _ = PeekMessageW(&mut m, None, 0, 0, PM_NOREMOVE);
        let _ = tx.send(GetCurrentThreadId());
        let put = || GetModuleHandleW(None).and_then(|me| SetWindowsHookExW(WH_MOUSE_LL, Some(hook), Some(me.into()), 0));
        let every = |id: usize, ms: u32, slack: u32| { if id != 0 { let _ = KillTimer(None, id); } SetCoalescableTimer(None, 0, ms, None, slack) };
        let (mut h, mut was) = (put().ok(), sys::cursor());
        let (mut walk, mut id) = (None::<Walk>, every(0, ALIVE, 1000));
        IDLE.store(true, SeqCst);
        // cu carligul pus, asteptarea asta e si locul in care raspunde
        while GetMessageW(&mut m, None, 0, 0).as_bool() {
            if m.message != STIR && m.message != WM_TIMER { continue }
            let p = sys::cursor();
            let d = (p.x - was.x, p.y - was.y);
            was = p;
            let Some(w) = &mut walk else {
                if m.message == WM_TIMER {
                    if d == (0, 0) { continue }
                    // s-a miscat si n-am fost anuntati: carligul nu mai e
                    if let Some(h) = h.take() { let _ = UnhookWindowsHookEx(h); }
                    h = put().map_err(|e| crate::log(&format!("mouse: {e}"))).ok();
                }
                IDLE.store(false, SeqCst);
                walk = Some(Walk::default());
                id = every(id, LOOK, 5);
                continue
            };
            if m.message == STIR { continue }
            let rest = w.look(d != (0, 0));
            // ne uitam si unde va fi pana data viitoare: cine vine repede si da clic pe loc ne gaseste deja acolo
            let want = rest || w.fresh() || AT.load(SeqCst) != NONE || desktop(p) || d != (0, 0) && (desktop(ahead(p, d, 2)) || desktop(ahead(p, d, 5)));
            if want && h.is_none() { h = put().map_err(|e| crate::log(&format!("mouse: {e}"))).ok() }
            if !want { if let Some(h) = h.take() { let _ = UnhookWindowsHookEx(h); } }
            if rest { walk = None; id = every(id, ALIVE, 1000); IDLE.store(true, SeqCst) }
        }
        IDLE.store(false, SeqCst);
        if let Some(h) = h { let _ = UnhookWindowsHookEx(h); }
        let _ = KillTimer(None, id);
    });
    TID.store(rx.recv().unwrap_or(0), SeqCst);
}

/// Unde ajunge mouse-ul peste `n` jumatati de privire, daca isi pastreaza viteza.
fn ahead(p: POINT, d: (i32, i32), n: i32) -> POINT { POINT { x: p.x + d.0 * n / 2, y: p.y + d.1 * n / 2 } }
unsafe extern "system" fn hook(n: i32, w: WPARAM, l: LPARAM) -> LRESULT {
    let m = &*(l.0 as *const MSLLHOOKSTRUCT);
    if n == 0 && m.dwExtraInfo != MARK && take(w.0 as u32, m.pt, m.time) { LRESULT(1) } else { CallNextHookEx(None, n, w, l) }
}
/// Spune daca miscarea ramane la noi.
unsafe fn take(m: u32, p: POINT, t: u32) -> bool {
    match m {
        WM_MOUSEMOVE => {
            if IDLE.load(Relaxed) && IDLE.swap(false, SeqCst) { let _ = PostThreadMessageW(GetCurrentThreadId(), STIR, WPARAM(0), LPARAM(0)); }
            let a = AT.load(SeqCst);
            if a == NONE { return false }
            if t.wrapping_sub(WHEN.load(SeqCst)) > 5000 { AT.store(NONE, SeqCst); return false }
            let a = open(a);
            // incepi sa tragi: apasarea i se da inapoi Windows-ului, care stie ce sa faca cu ea
            if (p.x - a.x).abs() > GetSystemMetrics(SM_CXDRAG) || (p.y - a.y).abs() > GetSystemMetrics(SM_CYDRAG) {
                AT.store(NONE, SeqCst);
                let b = if GetSystemMetrics(SM_SWAPBUTTON) != 0 { MOUSEEVENTF_LEFTDOWN } else { MOUSEEVENTF_RIGHTDOWN };
                SendInput(&[INPUT { r#type: INPUT_MOUSE, Anonymous: INPUT_0 { mi: MOUSEINPUT { dwFlags: b, dwExtraInfo: MARK, ..Default::default() } } }], size_of::<INPUT>() as i32);
            }
            false
        }
        // cu Shift vine meniul Windows
        WM_RBUTTONDOWN if !keys::down(VK_SHIFT) && desktop(p) && !IsHungAppWindow(app::ctl()).as_bool() => { WHEN.store(t, SeqCst); AT.store(pack(p), SeqCst); true }
        WM_RBUTTONUP => {
            if AT.swap(NONE, SeqCst) == NONE { return false }
            let _ = PostMessageW(Some(app::ctl()), app::A_DESK, WPARAM(0), LPARAM(pack(p) as isize));
            true
        }
        _ => false,
    }
}
/// Cat scrii numele unei iconite, caseta lui e alta fereastra si clicul nu e al nostru.
unsafe fn desktop(p: POINT) -> bool {
    let h = WindowFromPoint(p);
    matches!(sys::class_of(h).as_str(), "SysListView32" | "SHELLDLL_DefView" | "Progman" | "WorkerW") && sys::is_desktop(GetAncestor(h, GA_ROOT))
}

#[cfg(test)]
mod tests {
    use super::*;
    #[test] fn a_walk_ends_when_the_mouse_stands() {
        let mut w = Walk::default();
        // primele priviri tin carligul, apoi nu mai e nevoie de el
        assert!((0..6).all(|_| !w.look(true) && w.fresh()) && !w.look(true) && !w.fresh());
        // o pauza scurta nu e o oprire
        assert!((0..7).all(|_| !w.look(false)) && !w.look(true) && (0..7).all(|_| !w.look(false)) && w.look(false));
        // miscari fara ca sageata sa plece din loc
        let mut w = Walk::default();
        assert!((0..199).all(|_| !w.look(false)) && w.look(false));
    }
    #[test] fn looks_ahead() { let p = ahead(POINT { x: 100, y: -40 }, (30, -10), 5); assert_eq!((p.x, p.y), (175, -65)) }
    #[test] fn points_come_back() { for (x, y) in [(0, 0), (1919, 1079), (-1920, 5), (7, -300), (-1, -1)] { let p = open(pack(POINT { x, y })); assert_eq!((p.x, p.y), (x, y)) } }
}
