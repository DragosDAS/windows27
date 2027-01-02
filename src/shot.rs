//! Captura de ecran: alegi o zona sau o fereastra, desenezi pe ea, o copiezi sau o salvezi. Codurile QR de pe ecran
//! sunt citite si aratate. E un proces al ei: poza intregului ecran ocupa mult si pleaca odata cu el.
//! Poza e facuta inainte sa apara ceva, apoi sta ca o foaie peste ecran; ce se misca pe ea muta DWM, noi nu redesenam.
use crate::app::Act;
use crate::files::pic;
use crate::gfx::*;
use crate::{clip, ocr, opts, qr, sys};
use std::cell::RefCell;
use std::path::PathBuf;
use std::sync::atomic::{AtomicIsize, Ordering::SeqCst};
use std::sync::{Arc, Mutex};
use windows::core::*;
use windows::Win32::Foundation::*;
use windows::Win32::Graphics::Dwm::*;
use windows::Win32::Graphics::Gdi::*;
use windows::Win32::System::Com::*;
use windows::Win32::System::LibraryLoader::GetModuleHandleW;
use windows::Win32::System::SystemInformation::GetLocalTime;
use windows::Win32::System::Threading::CreateMutexW;
use windows::Win32::UI::Controls::WM_MOUSELEAVE;
use windows::Win32::UI::HiDpi::*;
use windows::Win32::UI::Input::KeyboardAndMouse::*;
use windows::Win32::UI::Shell::FOLDERID_Screenshots;
use windows::Win32::UI::WindowsAndMessaging::*;
use windows::UI::Composition::Desktop::DesktopWindowTarget;
use windows::UI::Composition::{ContainerVisual, SpriteVisual};
use windows_numerics::{Matrix3x2, Vector2, Vector3};

#[derive(Clone, Copy, PartialEq, Debug)]
pub enum A { Tool(u8), Col(u8), Undo, Save, Copy, /** textul din poza */ Text, Close, /** ce scrie pe cod: deschide, copiaza, ascunde */ Open, Take, Less, /** arata fisierul salvat */ Show }
type P = (f32, f32);
const PEN: u8 = 0; const MARKER: u8 = 1; const BOX: u8 = 3; const HIDE: u8 = 4;
const TOOLS: [(char, &str); 5] = [('\u{E76D}', "Pen"), ('\u{E7E6}', "Marker"), ('\u{E72A}', "Arrow"), ('\u{E739}', "Box"), ('\u{ED1A}', "Hide what's under")];
const COLS: [u32; 5] = [0xf0454b, 0xffb224, 0x35b36b, 0x3e8bff, 0xffffff];
const CLASS: PCWSTR = w!("AburCaptura");
const NAME: PCWSTR = w!("Screenshot");
/// Semnul ca e deschisa o captura.
static ONE: AtomicIsize = AtomicIsize::new(0);
const A_CODES: u32 = WM_APP + 1;
const BAR: f32 = 50.;
/// Bara creste cu butonul pentru text.
fn bar_w() -> f32 { if opts::on(opts::S::Ocr) { 560. + 94. } else { 560. } }
const CARD: f32 = 320.;
const PASS: &str = "Password: ";
static CODES: Mutex<Vec<qr::Code>> = Mutex::new(vec![]);

/// Un desen: unealta, culoarea, grosimea si punctele. `fog`: ce acopera unealta de ascuns.
struct Mark { tool: u8, col: u32, w: f32, pts: Vec<P>, fog: Option<Pix> }
#[derive(Clone, Copy)]
enum Drag { No, New(P), Move(P, R), Size(i8, i8, R), Draw }

/// `wait`: cat sa stea inainte de poza, ca sa apuce sa plece panoul din care a fost ceruta.
pub fn open(wait: u32) {
    unsafe { let _ = AllowSetForegroundWindow(ASFW_ANY); }
    let _ = sys::me(&["--captura".into(), wait.to_string()]).spawn();
}
pub fn main(a: &[String]) -> bool {
    if a.get(1).is_none_or(|x| x != "--captura") { return false }
    opts::load();
    std::panic::set_hook(Box::new(|i| crate::log(&format!("captura, panica: {i}"))));
    std::thread::sleep(std::time::Duration::from_millis(a.get(2).and_then(|n| n.parse().ok()).unwrap_or(0).min(2000)));
    // daca a noastra nu poate, macar cea din Windows
    if let Err(e) = run() { crate::log(&format!("captura: {e}")); sys::open("ms-screenclip:") }
    true
}

// ---------- ce e pe ecran ----------
/// Toate ecranele, intr-o singura poza.
fn grab(a: RECT) -> Result<Pix> {
    unsafe {
        let (w, h) = (a.right - a.left, a.bottom - a.top);
        let from = GetDC(None);
        let to = CreateCompatibleDC(Some(from));
        let i = BITMAPINFO { bmiHeader: BITMAPINFOHEADER { biSize: size_of::<BITMAPINFOHEADER>() as u32, biWidth: w, biHeight: -h, biPlanes: 1, biBitCount: 32, ..Default::default() }, ..Default::default() };
        let mut bits = std::ptr::null_mut();
        let b = CreateDIBSection(Some(from), &i, DIB_RGB_COLORS, &mut bits, None, 0);
        let r = b.and_then(|b| {
            let old = SelectObject(to, b.into());
            let r = BitBlt(to, 0, 0, w, h, Some(from), a.left, a.top, SRCCOPY | CAPTUREBLT);
            let _ = GdiFlush();
            let mut data = std::slice::from_raw_parts(bits as *const u8, (w * h * 4) as usize).to_vec();
            for c in data.chunks_exact_mut(4) { c[3] = 255 }
            SelectObject(to, old);
            let _ = DeleteObject(b.into());
            r.map(|_| Pix { w: w as u32, h: h as u32, data })
        });
        let _ = DeleteDC(to);
        ReleaseDC(None, from);
        r
    }
}
/// Ferestrele, de la cea de deasupra in jos, ca un clic sa o ia pe cea de sub mouse.
fn windows() -> Vec<RECT> {
    unsafe extern "system" fn each(h: HWND, l: LPARAM) -> BOOL {
        let v = &mut *(l.0 as *mut Vec<RECT>);
        let (mut r, mut gone, mut name) = (RECT::default(), 0u32, [0u16; 32]);
        let _ = DwmGetWindowAttribute(h, DWMWA_CLOAKED, &mut gone as *mut _ as _, 4);
        let n = GetClassNameW(h, &mut name) as usize;
        let desk = matches!(String::from_utf16_lossy(&name[..n]).as_str(), "Progman" | "WorkerW" | "AburUmbra");
        if IsWindowVisible(h).as_bool() && !IsIconic(h).as_bool() && gone == 0 && !desk && GetWindowLongW(h, GWL_EXSTYLE) as u32 & WS_EX_TRANSPARENT.0 == 0
            && DwmGetWindowAttribute(h, DWMWA_EXTENDED_FRAME_BOUNDS, &mut r as *mut _ as _, size_of::<RECT>() as u32).is_ok() && r.right - r.left > 24 && r.bottom - r.top > 24 { v.push(r) }
        TRUE
    }
    let mut v: Vec<RECT> = vec![];
    unsafe { let _ = EnumWindows(Some(each), LPARAM(&mut v as *mut _ as isize)); }
    v
}
fn span(a: P, b: P) -> R { let (x, y) = (a.0.min(b.0).round(), a.1.min(b.1).round()); r(x, y, a.0.max(b.0).round() - x, a.1.max(b.1).round() - y) }
fn both(a: R, b: R) -> R { let (x, y) = (a.x.max(b.x), a.y.max(b.y)); r(x, y, ((a.x + a.w).min(b.x + b.w) - x).max(0.), ((a.y + a.h).min(b.y + b.h) - y).max(0.)) }
fn mid(a: R) -> P { (a.x + a.w / 2., a.y + a.h / 2.) }
fn around(c: &qr::Code) -> R { let f = |g: fn(f32, f32) -> f32, i: f32| c.at.iter().fold((i, i), |m, p| (g(m.0, p.0), g(m.1, p.1))); span(f(f32::min, f32::MAX), f(f32::max, f32::MIN)) }

/// Cat incape din numele unui loc; daca e mai lung, se vede capatul lui, ca acolo scrie al cui e.
const HOST: usize = 32;
/// Numele, asa cum il cauta calculatorul: „apple.com” scris cu un „а” chirilic se vede ca e altceva.
fn plain(host: &str) -> String {
    use windows::Win32::Globalization::{IdnToAscii, IDN_ALLOW_UNASSIGNED};
    if host.is_ascii() { return host.to_ascii_lowercase() }
    let (u, mut o) = (host.encode_utf16().collect::<Vec<_>>(), [0u16; 512]);
    let n = unsafe { IdnToAscii(IDN_ALLOW_UNASSIGNED, &u, Some(&mut o)) };
    if n > 0 { String::from_utf16_lossy(&o[..n as usize]) } else { host.escape_unicode().to_string() }
}
/// Cate randuri ocupa pe cartonas.
fn rows(g: &Gfx, s: &str) -> f32 { s.lines().map(|l| (g.measure(l, 12.5, 450) / (CARD - 44.)).ceil().max(1.)).sum::<f32>().clamp(1., 4.) }
/// Ce arata cartonasul unui cod: titlul, restul, daca se poate deschide si ce se copiaza.
fn sense(s: &str) -> (String, String, bool, String) {
    if clip::link(s) {
        // locul unde duce cu adevarat: ce e inainte de @ e doar de ochii lumii
        let host = s.trim().split_once("://").map_or("", |x| x.1).split(['/', '?', '#', '\\']).next().unwrap_or("");
        let host = plain(host.rsplit('@').next().unwrap_or(host));
        let n = host.chars().count();
        let host = if n > HOST { format!("\u{2026}{}", host.chars().skip(n - HOST + 1).collect::<String>()) } else { host };
        return (host, s.trim().into(), true, s.trim().into());
    }
    if let Some(w) = s.strip_prefix("WIFI:") {
        let (mut v, mut esc) = (vec![String::new()], false);
        for c in w.chars() { if esc { v.last_mut().unwrap().push(c); esc = false } else if c == '\\' { esc = true } else if c == ';' { v.push(String::new()) } else { v.last_mut().unwrap().push(c) } }
        let get = |k: &str| v.iter().find_map(|f| f.strip_prefix(k)).unwrap_or("").to_string();
        let (name, pass) = (get("S:"), get("P:"));
        if !name.is_empty() { return (format!("Wi-Fi: {name}"), if pass.is_empty() { "No password".into() } else { format!("{PASS}{pass}") }, false, if pass.is_empty() { name } else { pass }) }
    }
    ("QR code".into(), s.trim().into(), false, s.into())
}

// ---------- foaia ----------
struct Shot {
    g: Gfx, h: HWND, pic: Arc<Pix>, /** coltul din stanga sus al tuturor ecranelor */ o: (i32, i32), mons: Vec<(R, f32)>, wins: Vec<R>,
    _t: DesktopWindowTarget, root: ContainerVisual, _bg: Tile, ink: Option<Tile>, dims: Vec<SpriteVisual>, edge: Vec<SpriteVisual>, knobs: Vec<SpriteVisual>, size: Tile, tip: Tile, rings: Vec<Tile>,
    bar: Glass, card: Glass, hint: Glass,
    sel: Option<R>, near: Option<R>, at: P, drag: Drag, marks: Vec<Mark>, tool: Option<u8>, col: u8, codes: Vec<qr::Code>, card_of: Option<usize>, began: bool, saved: Option<PathBuf>, over: bool, /** fereastra din care am plecat */ back: HWND,
}
thread_local! { static APP: RefCell<Option<Box<Shot>>> = const { RefCell::new(None) }; }
fn with<T>(f: impl FnOnce(&mut Shot) -> T) -> Option<T> { APP.with(|a| a.try_borrow_mut().ok().and_then(|mut a| a.as_mut().map(|a| f(a)))) }

fn run() -> Result<()> {
    unsafe {
        // una singura deodata, si cand tasta e apasata de doua ori; cea care doar mai spune „Saved” nu se pune
        let one = CreateMutexW(None, false, w!("Local\\AburCaptura"))?;
        if GetLastError() == ERROR_ALREADY_EXISTS { if let Ok(h) = FindWindowW(CLASS, NAME) { sys::front(h) } let _ = CloseHandle(one); return Ok(()) }
        ONE.store(one.0 as isize, SeqCst);
        let _ = SetProcessDpiAwarenessContext(DPI_AWARENESS_CONTEXT_PER_MONITOR_AWARE_V2);
        // intai poza: un meniu deschis dispare cand aparem noi
        let v = [SM_XVIRTUALSCREEN, SM_YVIRTUALSCREEN, SM_CXVIRTUALSCREEN, SM_CYVIRTUALSCREEN].map(|i| GetSystemMetrics(i));
        let pic = grab(RECT { left: v[0], top: v[1], right: v[0] + v[2], bottom: v[1] + v[3] })?;
        let wins = windows();
        let _ = CoInitializeEx(None, COINIT_APARTMENTTHREADED);
        let s = Shot::new(pic, (v[0], v[1]), sys::monitors().iter().map(|m| (m.m, m.s)).collect(), wins)?;
        let h = s.h;
        APP.set(Some(Box::new(s)));
        with(|s| s.start());
        sys::front(h);
        let mut m = MSG::default();
        while GetMessageW(&mut m, None, 0, 0).as_bool() { let _ = TranslateMessage(&m); DispatchMessageW(&m); }
        APP.with(|a| { if let Ok(mut a) = a.try_borrow_mut() { a.take(); } });
        Ok(())
    }
}
unsafe extern "system" fn proc(h: HWND, m: u32, w: WPARAM, l: LPARAM) -> LRESULT {
    let part = GetWindowLongPtrW(h, GWLP_USERDATA);
    match m {
        WM_ERASEBKGND => return LRESULT(1),
        WM_PAINT => { let _ = ValidateRect(Some(h), None); return LRESULT(0) }
        WM_MOUSEACTIVATE if part != 0 => return LRESULT(MA_NOACTIVATE as isize),
        WM_DESTROY if part == 0 => { PostQuitMessage(0); return LRESULT(0) }
        WM_SETCURSOR => { let c = if part != 0 { IDC_ARROW } else { with(|s| s.cursor()).unwrap_or(IDC_CROSS) }; SetCursor(LoadCursorW(None, c).ok()); return LRESULT(1) }
        _ => {}
    }
    match with(|s| s.on(part, m, w, l)) { Some(true) => LRESULT(0), _ => DefWindowProcW(h, m, w, l) }
}

impl Shot {
    fn new(pic: Pix, o: (i32, i32), mons: Vec<(RECT, f32)>, wins: Vec<RECT>) -> Result<Shot> {
        unsafe {
            let me: HINSTANCE = GetModuleHandleW(None)?.into();
            RegisterClassW(&WNDCLASSW { style: CS_DBLCLKS, lpfnWndProc: Some(proc), hInstance: me, lpszClassName: CLASS, ..Default::default() });
            RegisterClassW(&WNDCLASSW { lpfnWndProc: Some(proc), hInstance: me, lpszClassName: w!("AburCapturaSticla"), ..Default::default() });
            let (w, h) = (pic.w as f32, pic.h as f32);
            let ex = WS_EX_NOREDIRECTIONBITMAP | WS_EX_TOPMOST | WS_EX_TOOLWINDOW;
            let hw = CreateWindowExW(ex, CLASS, NAME, WS_POPUP, o.0, o.1, w as i32, h as i32, None, None, Some(me), None)?;
            let g = Gfx::new()?;
            let t = { use windows::Win32::System::WinRT::Composition::ICompositorDesktopInterop; g.comp.cast::<ICompositorDesktopInterop>()?.CreateDesktopWindowTarget(hw, false)? };
            let root = g.comp.CreateContainerVisual()?;
            root.SetRelativeSizeAdjustment(Vector2 { X: 1., Y: 1. })?;
            t.SetRoot(&root)?;
            let bg = Tile::new(&g, w, h, 1.)?;
            bg.draw(&g, 0., 0., |c| c.image(&pic, r(0., 0., w, h), 0.));
            root.Children()?.InsertAtTop(&bg.vis)?;
            let flat = |a: u8, v: u8| -> Result<SpriteVisual> { let s = g.comp.CreateSpriteVisual()?; s.SetBrush(&g.comp.CreateColorBrushWithColor(windows::UI::Color { A: a, R: v, G: v, B: v })?)?; root.Children()?.InsertAtTop(&s)?; Ok(s) };
            let dims = (0..4).map(|_| flat(118, 0)).collect::<Result<Vec<_>>>()?;
            let edge = (0..4).map(|_| flat(255, 255)).collect::<Result<Vec<_>>>()?;
            let knobs = (0..8).map(|_| flat(255, 255)).collect::<Result<Vec<_>>>()?;
            let big = mons.iter().fold(1f32, |a, m| a.max(m.1));
            let (size, tip) = (Tile::new(&g, 120. * big, 26. * big, 1.)?, Tile::new(&g, 150. * big, 26. * big, 1.)?);
            for t in [&size, &tip] { t.vis.SetIsVisible(false)?; root.Children()?.InsertAtTop(&t.vis)?; }
            let glass = |id: isize, w: f32, h: f32, rad: f32| -> Result<Glass> {
                let p = CreateWindowExW(ex | WS_EX_NOACTIVATE, w!("AburCapturaSticla"), w!(""), WS_POPUP, 0, 0, 1, 1, Some(hw), None, Some(me), None)?;
                SetWindowLongPtrW(p, GWLP_USERDATA, id);
                let mut g = Glass::new(&g, p, w, h, 1., rad)?;
                g.veil = 0.66; g.set_blur(sys::transparency());
                Ok(g)
            };
            let (bar, card, hint) = (glass(1, bar_w(), BAR, 25.)?, glass(2, CARD, 120., 18.)?, glass(3, 430., 40., 20.)?);
            let of = |a: &RECT| r((a.left - o.0) as f32, (a.top - o.1) as f32, (a.right - a.left) as f32, (a.bottom - a.top) as f32);
            let all = r(0., 0., w, h);
            Ok(Shot {
                h: hw, pic: Arc::new(pic), o, mons: mons.iter().map(|m| (of(&m.0), m.1)).collect(), wins: wins.iter().map(|a| both(of(a), all)).filter(|a| a.w > 8. && a.h > 8.).collect(),
                _t: t, root, _bg: bg, ink: None, dims, edge, knobs, size, tip, rings: vec![], bar, card, hint, g,
                sel: None, near: None, at: (-1., -1.), drag: Drag::No, marks: vec![], tool: None, col: 0, codes: vec![], card_of: None, began: false, saved: None, over: false, back: GetForegroundWindow(),
            })
        }
    }
    fn start(&mut self) {
        let c = sys::cursor();
        self.at = ((c.x - self.o.0) as f32, (c.y - self.o.1) as f32);
        self.look();
        self.say("Drag over an area, or click a window.  Esc closes.");
        unsafe { let _ = ShowWindow(self.h, SW_SHOW); }
        self.hint.show(true);
        // cititul codurilor dureaza cateva zeci de milisecunde; foaia apare fara sa-l astepte
        let (p, h) = (self.pic.clone(), self.h.0 as isize);
        std::thread::spawn(move || {
            let v = qr::find(p.w as usize, p.h as usize, &gray(&p));
            if v.is_empty() { return }
            *CODES.lock().unwrap() = v;
            unsafe { let _ = PostMessageW(Some(HWND(h as _)), A_CODES, WPARAM(0), LPARAM(0)); }
        });
    }
    /// Ecranul pe care cade punctul si scara lui.
    fn mon(&self, p: P) -> (R, f32) { self.mons.iter().find(|m| m.0.has(p)).or(self.mons.first()).copied().unwrap_or((r(0., 0., self.pic.w as f32, self.pic.h as f32), 1.)) }
    fn all(&self) -> R { r(0., 0., self.pic.w as f32, self.pic.h as f32) }
    /// Fereastra de sub mouse, sau ecranul intreg.
    fn look(&mut self) { self.near = Some(self.wins.iter().find(|a| a.has(self.at)).copied().unwrap_or(self.mon(self.at).0)); self.lay() }
    fn code_at(&self, p: P) -> Option<usize> { self.codes.iter().position(|c| around(c).inset(-6.).has(p)) }
    /// Ce margine sau colt e sub mouse: -1, 0, 1 pe fiecare directie.
    fn grip(&self, p: P) -> Option<(i8, i8)> {
        let (a, d) = (self.sel?, 8. * self.mon(p).1);
        if !a.inset(-d).has(p) { return None }
        let side = |v: f32, x: f32, w: f32| if (v - x).abs() <= d.min(w / 3. + d / 2.) { -1 } else if (v - x - w).abs() <= d { 1 } else { 0 };
        Some((side(p.0, a.x, a.w), side(p.1, a.y, a.h))).filter(|g| *g != (0, 0))
    }
    fn cursor(&self) -> PCWSTR {
        if let Some(g) = self.grip(self.at) { return match g { (_, 0) => IDC_SIZEWE, (0, _) => IDC_SIZENS, (a, b) if a == b => IDC_SIZENWSE, _ => IDC_SIZENESW } }
        if self.tool.is_none() && self.code_at(self.at).is_some() { return IDC_HAND }
        if self.tool.is_none() && self.sel.is_some_and(|a| a.has(self.at)) { IDC_SIZEALL } else { IDC_CROSS }
    }

    // ---------- mesaje ----------
    fn on(&mut self, part: isize, m: u32, w: WPARAM, l: LPARAM) -> bool {
        if part != 0 { return self.on_glass(part, m, l) }
        let p = ((l.0 as i16) as f32, ((l.0 >> 16) as i16) as f32);
        match m {
            A_CODES => { self.codes = std::mem::take(&mut *CODES.lock().unwrap()); self.found() }
            WM_MOUSEMOVE => self.moved(p),
            WM_LBUTTONDOWN => { unsafe { SetCapture(self.h); } self.at = p; self.press(p) }
            WM_LBUTTONUP => { unsafe { let _ = ReleaseCapture(); } self.at = p; self.release(p) }
            WM_LBUTTONDBLCLK if self.sel.is_some_and(|a| a.has(p)) && self.tool.is_none() => self.finish(false),
            WM_LBUTTONDBLCLK => return self.on(0, WM_LBUTTONDOWN, w, l),
            WM_RBUTTONUP => if self.sel.take().is_some() { self.marks.clear(); self.tool = None; self.card_of = None; self.paint(); self.look(); self.panels() } else { self.close() },
            WM_CAPTURECHANGED => self.drag = Drag::No,
            WM_KEYDOWN => return self.key(VIRTUAL_KEY(w.0 as u16)),
            WM_TIMER => { unsafe { let _ = KillTimer(Some(self.h), w.0); } self.close() }
            WM_ACTIVATE => { self.esc(w.0 & 0xFFFF == 0); return false }
            WM_HOTKEY => self.close(),
            WM_CLOSE => self.close(),
            _ => return false,
        }
        true
    }
    fn on_glass(&mut self, part: isize, m: u32, l: LPARAM) -> bool {
        let g = match part { 1 => &mut self.bar, 2 => &mut self.card, _ => &mut self.hint };
        let p = g.pt(l.0);
        match m {
            WM_MOUSEMOVE | WM_MOUSELEAVE => {
                let to = if m == WM_MOUSEMOVE { g.at(p).map(|h| h.1) } else { None };
                unsafe { let _ = TrackMouseEvent(&mut TRACKMOUSEEVENT { cbSize: size_of::<TRACKMOUSEEVENT>() as u32, dwFlags: if m == WM_MOUSEMOVE { TME_LEAVE } else { TME_CANCEL }, hwndTrack: g.hwnd, dwHoverTime: 0 }); }
                if g.hover != to { g.hover = to; self.repaint(part); self.tell() }
            }
            WM_LBUTTONUP => if let Some((_, Act::Q(a))) = g.at(p) { self.act(a) },
            _ => return false,
        }
        true
    }
    fn key(&mut self, k: VIRTUAL_KEY) -> bool {
        let (ctrl, shift) = unsafe { (GetKeyState(VK_CONTROL.0 as i32) < 0, GetKeyState(VK_SHIFT.0 as i32) < 0) };
        let d = if shift { 10. } else { 1. };
        match k {
            VK_ESCAPE => if self.card_of.is_some() && self.sel.is_none() { self.act(A::Less) } else { self.close() },
            VK_RETURN => self.finish(false),
            VK_C if ctrl => self.finish(false),
            VK_S if ctrl => self.finish(true),
            VK_T if ctrl && opts::on(opts::S::Ocr) => self.lift_text(),
            VK_Z if ctrl => self.act(A::Undo),
            VK_A if ctrl => { let a = self.mon(self.at).0; self.choose(a) }
            VK_LEFT => self.nudge(-d, 0.), VK_RIGHT => self.nudge(d, 0.), VK_UP => self.nudge(0., -d), VK_DOWN => self.nudge(0., d),
            _ => return false,
        }
        true
    }
    fn nudge(&mut self, x: f32, y: f32) { if let Some(a) = self.sel { self.sel = Some(self.keep(r(a.x + x, a.y + y, a.w, a.h))); self.paint(); self.lay(); self.panels() } }
    /// Mutata, zona nu iese de pe ecrane.
    fn keep(&self, a: R) -> R { let b = self.all(); r(a.x.clamp(0., (b.w - a.w).max(0.)).round(), a.y.clamp(0., (b.h - a.h).max(0.)).round(), a.w, a.h) }
    fn press(&mut self, p: P) {
        if self.saved.is_some() { return }
        self.began = true; self.hint.show(false);
        self.drag = if let (Some((x, y)), Some(a)) = (self.grip(p), self.sel) { Drag::Size(x, y, a) }
            else if let (Some(t), Some(a)) = (self.tool, self.sel) {
                if !a.has(p) { return }
                let s = self.mon(p).1;
                self.marks.push(Mark { tool: t, col: COLS[self.col as usize], w: s * if t == MARKER { 18. } else { 3.5 }, pts: vec![p, p], fog: None });
                Drag::Draw
            } else if let Some(a) = self.sel.filter(|a| a.has(p) && self.code_at(p).is_none()) { Drag::Move(p, a) }
            else { Drag::New(p) };
    }
    fn moved(&mut self, p: P) {
        if self.saved.is_some() { return }
        self.at = p;
        let b = self.all();
        let held = (p.0.clamp(0., b.w), p.1.clamp(0., b.h));
        match self.drag {
            Drag::No => { if self.sel.is_none() { self.look() } return }
            Drag::New(o) => { if (p.0 - o.0).abs().max((p.1 - o.1).abs()) < 4. { return } self.sel = Some(span(o, held)); self.card_of = None }
            Drag::Move(o, a) => self.sel = Some(self.keep(r(a.x + p.0 - o.0, a.y + p.1 - o.1, a.w, a.h))),
            Drag::Size(x, y, a) => {
                let (mut c, mut d) = ((a.x, a.y), (a.x + a.w, a.y + a.h));
                match x { -1 => c.0 = held.0, 1 => d.0 = held.0, _ => {} }
                match y { -1 => c.1 = held.1, 1 => d.1 = held.1, _ => {} }
                self.sel = Some(span(c, d));
            }
            Drag::Draw => if let Some(m) = self.marks.last_mut() {
                if matches!(m.tool, PEN | MARKER) { if m.pts.last().is_none_or(|q| (q.0 - p.0).hypot(q.1 - p.1) >= 1.5) { m.pts.push(p) } } else { m.pts[1] = p }
                if m.tool == HIDE { m.fog = fog(&self.pic, both(span(m.pts[0], p), b), (14. * self.bar.s) as usize) }
            },
        }
        if !matches!(self.drag, Drag::New(_)) { self.paint() }
        // cat desenezi, bara ramane: urmeaza, poate, alta unealta
        if !matches!(self.drag, Drag::Draw) { self.bar.show(false); self.card.show(false) }
        self.lay();
    }
    fn release(&mut self, p: P) {
        let was = std::mem::replace(&mut self.drag, Drag::No);
        match was {
            Drag::No => return,
            Drag::New(o) if (p.0 - o.0).abs().max((p.1 - o.1).abs()) < 4. => {
                // clic: pe un cod il citeste, in rest ia fereastra de dedesubt
                if let Some(i) = self.code_at(p) { self.card_of = Some(i); return self.panels() }
                self.look();
                if let Some(a) = self.near { return self.choose(a) }
            }
            Drag::Draw => if self.marks.last().is_some_and(|m| m.tool > MARKER && { let a = span(m.pts[0], m.pts[1]); a.w.max(a.h) < 3. }) { self.marks.pop(); self.paint() },
            _ => {}
        }
        match self.sel { Some(a) if a.w < 2. || a.h < 2. => { self.sel = None; self.look() } Some(a) if matches!(was, Drag::New(_)) => return self.choose(a), _ => {} }
        self.lay(); self.panels();
    }
    fn choose(&mut self, a: R) {
        (self.sel, self.near, self.began) = (Some(a), None, true);
        self.hint.show(false);
        self.card_of = self.codes.iter().position(|c| a.has(mid(around(c))));
        self.paint(); self.lay(); self.panels();
    }
    fn act(&mut self, a: A) {
        match a {
            // cartonasul unui cod ar sta peste locul in care desenezi
            A::Tool(t) => { self.tool = (self.tool != Some(t)).then_some(t); self.card_of = None; self.card.show(false); self.lay() }
            // culoarea cere si o unealta
            A::Col(i) => { self.col = i; if self.tool.is_none_or(|t| t == HIDE) { self.act(A::Tool(PEN)) } }
            // desenul de sub mouse pleaca cu totul, nu se lipeste de cel dinaintea lui
            A::Undo => { if matches!(self.drag, Drag::Draw) { self.drag = Drag::No } self.marks.pop(); self.paint() }
            A::Save => return self.finish(true),
            A::Copy => return self.finish(false),
            A::Text => return self.lift_text(),
            A::Close => return self.close(),
            A::Less => { self.card_of = None; self.card.show(false) }
            A::Open | A::Take => {
                let Some(c) = self.card_of.and_then(|i| self.codes.get(i)) else { return };
                let (_, body, link, copy) = sense(&c.text);
                // o parola nu ramane in istoricul clipboardului
                if a == A::Open && link { sys::open(&copy) } else if body.starts_with(PASS) { clip::quiet(self.h, &copy); } else { sys::copy(self.h, &copy); }
                return self.close();
            }
            A::Show => { if let Some(p) = &self.saved { let _ = sys::me(&["--arata".into(), p.to_string_lossy().into_owned()]).spawn(); } return self.close() }
        }
        self.repaint(1);
    }
    fn close(&mut self) { self.hide(); unsafe { PostQuitMessage(0) } }
    fn hide(&mut self) {
        for g in [&self.bar, &self.card, &self.hint] { g.show(false) }
        unsafe {
            // cat suntem in fata putem da randul inapoi; ascunsi, Windows ar alege el pe altcineva
            if GetForegroundWindow() == self.h && IsWindowVisible(self.back).as_bool() { let _ = SetForegroundWindow(self.back); }
            let _ = UnregisterHotKey(Some(self.h), 1);
            let _ = ShowWindow(self.h, SW_HIDE);
            let _ = SetWindowTextW(self.h, w!(""));
            let one = ONE.swap(0, SeqCst);
            if one != 0 { let _ = CloseHandle(HANDLE(one as _)); }
        }
    }
    /// Un program care ne ia tastatura nu trebuie sa te lase cu foaia peste tot ecranul: Esc merge oricum.
    fn esc(&self, on: bool) { unsafe { let _ = if on && self.drawn() { RegisterHotKey(Some(self.h), 1, MOD_NOREPEAT, VK_ESCAPE.0 as u32) } else { UnregisterHotKey(Some(self.h), 1) }; } }
    fn drawn(&self) -> bool { unsafe { IsWindowVisible(self.h).as_bool() } }
    /// Zona aleasa, cu tot ce s-a desenat pe ea.
    fn result(&self, a: R) -> Result<Pix> {
        let mut p = self.g.paint(a.w as u32, a.h as u32, |c| {
            unsafe { c.dc.SetTransform(&Matrix3x2::translation(-a.x, -a.y)) }
            c.image(&self.pic, self.all(), 0.);
            for m in &self.marks { m.draw(c) }
        })?;
        for c in p.data.chunks_exact_mut(4) { c[3] = 255 }
        Ok(p)
    }
    /// Textul din zona aleasa, in clipboard. Citeste pe alt fir: Windows nu vrea sa astepte pe cel cu ferestre.
    fn lift_text(&mut self) {
        let Some(a) = self.sel.or(self.near).filter(|a| a.w >= 1. && a.h >= 1.) else { return };
        self.hide();
        let m = self.mon(mid(a));
        let t = self.result(a).and_then(|p| std::thread::spawn(move || { unsafe { let _ = CoInitializeEx(None, COINIT_MULTITHREADED); } ocr::read(&p) }).join().unwrap_or_else(|_| Err(E_FAIL.into())));
        match t {
            Ok(t) if t.is_empty() => self.over_with("No text in that area.", m),
            Ok(t) => if sys::copy(self.h, &t) { self.over_with(&copied(&t), m) } else { self.over_with("Couldn't copy it: another program is using the clipboard.", m) },
            Err(e) => { crate::log(&format!("text din captura: {e}")); self.over_with("Windows can't read text yet. Add a language in its settings.", m) }
        }
    }
    fn finish(&mut self, save: bool) {
        if self.saved.is_some() { return }
        let Some(a) = self.sel.or(self.near).filter(|a| a.w >= 1. && a.h >= 1.) else { return };
        // ecranul se elibereaza pe loc; impachetatul pozei vine dupa
        self.hide();
        let m = self.mon(mid(a));
        let png = self.result(a).and_then(|p| Ok((pic::png(&p)?, p)));
        let (png, p) = match png { Ok(v) => v, Err(e) => { crate::log(&format!("captura: {e}")); return self.over_with("Couldn't make the picture.", m) } };
        if !save {
            if clip::shot(self.h, &png, &p) { return self.close() }
            return self.over_with("Couldn't copy it: another program is using the clipboard.", m);
        }
        let t = unsafe { GetLocalTime() };
        // folderul nu exista pana la prima captura
        let dir = sys::folder_made(&FOLDERID_Screenshots);
        if dir.as_os_str().is_empty() { return self.over_with("Couldn't find the Screenshots folder.", m) }
        let _ = std::fs::create_dir_all(&dir);
        match pic::keep(&dir, &format!("Screenshot {}-{:02}-{:02} {:02}.{:02}.{:02}", t.wYear, t.wMonth, t.wDay, t.wHour, t.wMinute, t.wSecond), &png) {
            Ok(p) => { self.saved = Some(p); self.over_with("Saved in Screenshots", m) }
            Err(e) => { crate::log(&format!("captura: {e}")); self.over_with("Couldn't save the picture.", m) }
        }
    }
    /// Foaia a plecat; o vorba jos, apoi iesim.
    fn over_with(&mut self, s: &str, m: (R, f32)) {
        self.over = true;
        self.at = (m.0.x + 1., m.0.y + 1.);
        self.say(s);
        self.hint.show(true);
        unsafe { SetTimer(Some(self.h), 1, 4000, None); }
    }
    fn found(&mut self) {
        for c in &self.codes {
            let a = around(c);
            let s = self.mon(mid(a)).1;
            let a = a.inset(-5. * s);
            let Ok(t) = Tile::new(&self.g, a.w, a.h, 1.) else { continue };
            t.draw(&self.g, 0., 0., |k| {
                let b = r(0., 0., a.w, a.h);
                k.line(b.inset(2.5 * s), 8. * s, 5. * s, rgb(0x000000, 0.35));
                k.line(b.inset(2.5 * s), 8. * s, 3. * s, acc());
            });
            t.at(a.x, a.y);
            if let Ok(v) = self.root.Children() { let _ = v.InsertAbove(&t.vis, &self.dims[3]); }
            self.rings.push(t);
        }
        if !self.began { self.say(if self.codes.len() > 1 { "QR codes found: click one to read it" } else { "QR code found: click it to read it" }) }
        else if self.card_of.is_none() && matches!(self.drag, Drag::No) { if let Some(a) = self.sel { self.choose(a) } }
    }

    // ---------- desenat ----------
    /// Ce am desenat pana acum, doar in zona aleasa.
    fn paint(&mut self) {
        if self.ink.is_none() {
            if self.marks.is_empty() { return }
            let b = self.all();
            let Ok(t) = Tile::new(&self.g, b.w, b.h, 1.) else { return };
            if let Ok(v) = self.root.Children() { let _ = v.InsertAbove(&t.vis, &self._bg.vis); }
            self.ink = Some(t);
        }
        let (Some(t), a) = (&self.ink, self.sel.unwrap_or_default()) else { return };
        t.draw(&self.g, 0., 0., |c| c.inside(a, || for m in &self.marks { m.draw(c) }));
    }
    /// Asaza intunericul, marginile si manerele in jurul zonei.
    fn lay(&self) {
        let b = self.all();
        let a = self.sel.or(self.near).unwrap_or_default();
        let s = self.mon(mid(a)).1;
        let put = |v: &SpriteVisual, x: f32, y: f32, w: f32, h: f32| { let _ = v.SetOffset(Vector3 { X: x, Y: y, Z: 0. }); let _ = v.SetSize(Vector2 { X: w.max(0.), Y: h.max(0.) }); };
        for (v, (x, y, w, h)) in self.dims.iter().zip([(0., 0., b.w, a.y), (0., a.y + a.h, b.w, b.h - a.y - a.h), (0., a.y, a.x, a.h), (a.x + a.w, a.y, b.w - a.x - a.w, a.h)]) { put(v, x, y, w, h) }
        // muchia e pe dinafara, ca sa se vada zona intreaga; la marginea ecranului ramane inauntru
        let t = (if self.sel.is_some() { 1.5 } else { 2.5 } * s).round().max(1.);
        let e = both(a.inset(-t), b);
        for (v, (x, y, w, h)) in self.edge.iter().zip([(e.x, e.y, e.w, t), (e.x, e.y + e.h - t, e.w, t), (e.x, e.y, t, e.h), (e.x + e.w - t, e.y, t, e.h)]) { put(v, x, y, w, h) }
        let on = self.sel.is_some() && !matches!(self.drag, Drag::New(_) | Drag::Draw);
        let k = (7. * s).round();
        let spots = [(0., 0.), (0.5, 0.), (1., 0.), (0., 0.5), (1., 0.5), (0., 1.), (0.5, 1.), (1., 1.)];
        for (v, (x, y)) in self.knobs.iter().zip(spots) { let _ = v.SetIsVisible(on); put(v, (a.x + a.w * x - k / 2.).round().clamp(0., b.w - k), (a.y + a.h * y - k / 2.).round().clamp(0., b.h - k), k, k) }
        let _ = self.size.vis.SetIsVisible(self.sel.is_some());
        if self.sel.is_some() {
            let txt = format!("{} × {}", a.w, a.h);
            let w = (self.g.measure(&txt, 12.5 * s, 600) + 20. * s).ceil();
            self.size.draw(&self.g, 0., 0., |c| { c.fill(r(0., 0., w, 24. * s), 12. * s, rgb(0x10131a, 0.82)); c.text(&txt, r(0., 0., w, 23. * s), 12.5 * s, 600, WHITE, Al::C) });
            let y = a.y - 30. * s;
            self.size.at((a.x).min(b.w - w), if y < self.mon(mid(a)).0.y { a.y + 6. * s } else { y });
        }
    }
    /// Bara de unelte si cartonasul codului, la locul lor.
    fn panels(&mut self) {
        let Some(a) = self.sel.or(self.card_of.and_then(|i| self.codes.get(i)).map(around)) else { self.bar.show(false); self.card.show(false); return self.tell() };
        let (m, s) = self.mon(mid(a));
        let (w, h, d) = ((bar_w() * s).ceil(), (BAR * s).ceil(), (12. * s).round());
        // sub zona; daca nu incape, deasupra; daca nici acolo, inauntru, jos
        let y = if a.y + a.h + d + h < m.y + m.h { a.y + a.h + d } else if a.y - d - h - 30. * s > m.y { a.y - d - h - 30. * s } else { m.y + m.h - h - d * 2. };
        let b = r((a.x + a.w - w).clamp(m.x + d, (m.x + m.w - w - d).max(m.x + d)).round(), y.round(), w, h);
        if self.sel.is_some() {
            self.bar.scale(s); self.repaint(1);
            self.bar.place(self.o.0 + b.x as i32, self.o.1 + b.y as i32, HWND_TOPMOST);
        }
        self.bar.show(self.sel.is_some());
        let code = self.card_of.and_then(|i| self.codes.get(i)).map(|c| (around(c), sense(&c.text).1));
        if let Some((q, body)) = &code {
            self.card.scale(s);
            let _ = self.card.size(CARD, 100. + rows(&self.g, body) * 17.);
            let (cw, ch) = ((CARD * s).ceil(), (self.card.h * s).ceil());
            let free = |p: &R| p.x >= m.x + 4. && p.y >= m.y + 4. && p.x + p.w <= m.x + m.w - 4. && p.y + p.h <= m.y + m.h - 4. && (self.sel.is_none() || both(*p, b).w <= 0. || both(*p, b).h <= 0.);
            let up = (q.y + q.h / 2. - ch / 2.).clamp(m.y + d, (m.y + m.h - ch - d).max(m.y + d));
            let side = (q.x + q.w / 2. - cw / 2.).clamp(m.x + d, (m.x + m.w - cw - d).max(m.x + d));
            let spots = [r(q.x + q.w + d, up, cw, ch), r(q.x - d - cw, up, cw, ch), r(side, q.y + q.h + d, cw, ch), r(side, q.y - d - ch, cw, ch)];
            let p = spots.iter().find(|p| free(p)).copied().unwrap_or(r(m.x + d, m.y + d, cw, ch));
            self.repaint(2);
            self.card.place(self.o.0 + p.x as i32, self.o.1 + p.y as i32, HWND_TOPMOST);
        }
        self.card.show(code.is_some());
        self.tell();
    }
    fn say(&mut self, s: &str) {
        let (m, k) = self.mon(self.at);
        self.hint.scale(k);
        let more = if self.saved.is_some() { 76. } else { 0. };
        let w = self.g.measure(s, 13.5, 550) + 44. + more;
        let _ = self.hint.size(w, 42.);
        let (text, show) = (s.to_string(), self.saved.is_some());
        self.hint.draw(&self.g, |c| v_hint(c, &text, show));
        HINT.set(s.to_string());
        let y = if self.over { m.y + m.h - 130. * k } else { m.y + 40. * k };
        self.hint.place(self.o.0 + (m.x + (m.w - w * k) / 2.) as i32, self.o.1 + y as i32, HWND_TOPMOST);
    }
    fn repaint(&mut self, part: isize) {
        match part {
            1 => { let v = (self.tool, self.col, !self.marks.is_empty()); self.bar.draw(&self.g, |c| v_bar(c, v.0, v.1, v.2)) }
            2 => if let Some(t) = self.card_of.and_then(|i| self.codes.get(i)).map(|c| sense(&c.text)) { self.card.draw(&self.g, |c| v_card(c, &t)) },
            _ => { let (s, show) = (HINT.with_borrow(|h| h.clone()), self.saved.is_some()); self.hint.draw(&self.g, |c| v_hint(c, &s, show)) }
        }
    }
    /// Numele uneltei de sub mouse.
    fn tell(&self) {
        let name = match self.bar.hover { Some(Act::Q(A::Tool(t))) => Some(TOOLS[t as usize].1), Some(Act::Q(A::Undo)) => Some("Undo"), _ => None }.filter(|_| self.bar.shown.get());
        let _ = self.tip.vis.SetIsVisible(name.is_some());
        let (Some(n), Some((a, _))) = (name, self.bar.hits.iter().rev().find(|h| Some(h.1) == self.bar.hover)) else { return };
        let s = self.bar.s;
        let w = (self.g.measure(n, 12.5 * s, 550) + 20. * s).ceil();
        self.tip.draw(&self.g, 0., 0., |c| { c.fill(r(0., 0., w, 24. * s), 12. * s, rgb(0x10131a, 0.9)); c.text(n, r(0., 0., w, 23. * s), 12.5 * s, 550, WHITE, Al::C) });
        let b = self.bar.rect();
        let (x, y) = ((b.left - self.o.0) as f32 + (a.x + a.w / 2.) * s - w / 2., (b.bottom - self.o.1) as f32 + 6. * s);
        self.tip.at(x.max(0.), if y + 26. * s > self.all().h { (b.top - self.o.1) as f32 - 30. * s } else { y });
    }
}
thread_local! { static HINT: RefCell<String> = const { RefCell::new(String::new()) }; }

impl Mark {
    fn draw(&self, c: &Ctx) {
        let (k, n) = (rgb(self.col, 1.), self.pts.len());
        let (a, b) = (self.pts[0], self.pts[n - 1]);
        match self.tool {
            PEN => c.stroke(&self.pts, self.w, k),
            MARKER => c.stroke(&self.pts, self.w, rgb(self.col, 0.38)),
            BOX => c.line(span(a, b), 3. * self.w / 3.5, self.w, k),
            HIDE => if let Some(f) = &self.fog { c.image(f, span(a, b), 0.) },
            // sageata
            _ => {
                let (d, l) = ((b.0 - a.0, b.1 - a.1), (b.0 - a.0).hypot(b.1 - a.1).max(1.));
                let (u, t) = ((d.0 / l, d.1 / l), (self.w * 5.).min(l * 0.6));
                let wing = |q: f32| (b.0 - u.0 * t + u.1 * t * q, b.1 - u.1 * t - u.0 * t * q);
                for v in [[a, b], [wing(0.62), b], [wing(-0.62), b]] { c.stroke(&v, self.w, k) }
            }
        }
    }
}
/// Ceata peste ce nu trebuie vazut. Din zona ia o singura culoare, rotunjita, si numai de pe marginea ei; petele sunt
/// aceleasi pentru orice poza. Patratele facute din ce e dedesubt, chiar si amestecate, s-ar putea aseza la loc.
fn fog(p: &Pix, a: R, k: usize) -> Option<Pix> {
    let (x0, y0, w, h) = (a.x as usize, a.y as usize, a.w as usize, a.h as usize);
    if w < 2 || h < 2 { return None }
    let (nx, ny) = (w.div_ceil(k.max(4)), h.div_ceil(k.max(4)));
    let (mut s, mut n) = ([0u32; 3], 0);
    let mut add = |x: usize, y: usize| { let o = ((y0 + y) * p.w as usize + x0 + x) * 4; for (s, c) in s.iter_mut().zip(&p.data[o..o + 3]) { *s += *c as u32 } n += 1 };
    for x in 0..w { add(x, 0); add(x, h - 1) }
    for y in 1..h - 1 { add(0, y); add(w - 1, y) }
    // aproape de alb si de negru petele n-ar mai avea loc
    let c = s.map(|s| ((s / n) as i32 / 16 * 16 + 8).clamp(40, 216));
    let mut z = 0x9E37_79B9u32;
    let data = (0..nx * ny).flat_map(|_| { z ^= z << 13; z ^= z >> 17; z ^= z << 5; let d = (z >> 8) as i32 % 57 - 28; [(c[0] + d) as u8, (c[1] + d) as u8, (c[2] + d) as u8, 255] }).collect();
    Some(Pix { w: nx as u32, h: ny as u32, data })
}
fn gray(p: &Pix) -> Vec<u8> { p.data.chunks_exact(4).map(|c| ((c[0] as u32 * 29 + c[1] as u32 * 150 + c[2] as u32 * 77) >> 8) as u8).collect() }

fn v_bar(c: &Ctx, tool: Option<u8>, col: u8, undo: bool) {
    let q = Act::Q;
    let rule = |x: f32| c.fill(r(x, 13., 1., 24.), 0., rgb(0xffffff, 0.16));
    for (i, t) in TOOLS.iter().enumerate() { c.ibtn(r(9. + i as f32 * 36., 8., 34., 34.), t.0, 15., q(A::Tool(i as u8)), tool == Some(i as u8)) }
    rule(195.);
    for (i, v) in COLS.iter().enumerate() {
        let a = r(203. + i as f32 * 26., 12., 26., 26.);
        let (h, on) = (c.hit(a, q(A::Col(i as u8))), i as u8 == col && tool.is_some_and(|t| t != HIDE));
        let d = if on { 7. } else if h { 5. } else { 6. };
        c.fill(a.inset(d), 13. - d, rgb(*v, 1.));
        if on { c.line(a.inset(3.), 10., 1.5, WHITE) }
    }
    rule(341.);
    if undo { c.ibtn(r(348., 8., 34., 34.), '\u{E7A7}', 14., q(A::Undo), false) } else { c.icon('\u{E7A7}', r(348., 8., 34., 34.), 14., rgb(0xffffff, 0.3)) }
    let text = opts::on(opts::S::Ocr);
    let x = if text { 94. } else { 0. };
    if text { c.pill(r(388., 9., 88., 32.), "Copy text", q(A::Text), false) }
    c.pill(r(388. + x, 9., 58., 32.), "Save", q(A::Save), false);
    c.pill(r(452. + x, 9., 62., 32.), "Copy", q(A::Copy), true);
    c.ibtn(r(518. + x, 8., 34., 34.), '\u{E711}', 12., q(A::Close), false);
}
/// Ce s-a copiat, pe scurt: inceputul textului si cate randuri are.
fn copied(t: &str) -> String {
    let n = t.lines().count();
    let first = t.lines().next().unwrap_or("");
    let cut: String = first.chars().take(36).collect();
    let more = if cut.len() < first.len() || n > 1 { "\u{2026}" } else { "" };
    format!("Copied \u{201C}{}{more}\u{201D}{}", cut.trim_end(), if n > 1 { format!(", {n} lines") } else { String::new() })
}
fn v_card(c: &Ctx, t: &(String, String, bool, String)) {
    let (w, h) = (CARD, rows(c.g, &t.1) * 17.);
    c.text(&t.0, r(20., 14., w - 66., 22.), 14.5, 650, WHITE, Al::L);
    c.ibtn(r(w - 42., 10., 30., 30.), '\u{E711}', 10., Act::Q(A::Less), false);
    c.wrap(&t.1, r(20., 39., w - 40., h + 2.), 12.5, 450, SOFT, Al::L);
    let y = 39. + h + 14.;
    if t.2 { c.pill(r(20., y, 92., 32.), "Open link", Act::Q(A::Open), true) }
    let name = if t.1.starts_with(PASS) { "Copy password" } else { "Copy" };
    c.pill(r(if t.2 { 120. } else { 20. }, y, if name.len() > 4 { 120. } else { 70. }, 32.), name, Act::Q(A::Take), !t.2);
}
fn v_hint(c: &Ctx, s: &str, show: bool) {
    c.text(s, r(22., 0., 900., 41.), 13.5, 550, WHITE, Al::L);
    if show { let w = c.g.measure(s, 13.5, 550); c.pill(r(w + 36., 6., 64., 30.), "Show", Act::Q(A::Show), true) }
}

#[cfg(test)]
mod tests {
    use super::*;
    #[test] fn copied_text_is_told_briefly() {
        assert_eq!(copied("Invoice 2048"), "Copied \u{201C}Invoice 2048\u{201D}");
        assert_eq!(copied("One\r\nTwo"), "Copied \u{201C}One\u{2026}\u{201D}, 2 lines");
        assert_eq!(copied("A rather long line of text that goes on and on"), "Copied \u{201C}A rather long line of text that goes\u{2026}\u{201D}");
    }
    #[test] fn a_code_says_what_it_is() {
        let v = |s: &str| { let t = sense(s); (t.0, t.2, t.3) };
        assert_eq!(v("https://example.com/a?b=c"), ("example.com".into(), true, "https://example.com/a?b=c".into()));
        // un link care se da drept altul
        assert_eq!(v("https://bank.com@evil.example/login").0, "evil.example");
        assert_eq!(v(r"WIFI:T:WPA;S:Casa\;mea;P:pa\:rola\\1;;"), ("Wi-Fi: Casa;mea".into(), false, r"pa:rola\1".into()));
        assert_eq!(v("WIFI:S:Liber;;"), ("Wi-Fi: Liber".into(), false, "Liber".into()));
        for s in ["javascript:alert(1)", "file:///C:/a.exe", "ms-settings:", "https://a b", "C:\\a.exe"] { assert!(!v(s).1, "{s}") }
    }
    /// Drumul intreg, pe un desktop separat: nimic nu apare pe ecranul celui care ruleaza testele.
    #[test] fn picks_draws_and_cuts() {
        use windows::Win32::System::StationsAndDesktops::*;
        std::thread::spawn(|| unsafe {
            let _ = SetProcessDpiAwarenessContext(DPI_AWARENESS_CONTEXT_PER_MONITOR_AWARE_V2);
            let d = CreateDesktopW(w!("AburProbaCaptura"), None, None, DESKTOP_CONTROL_FLAGS(0), 0x1000_0000, None).unwrap();
            SetThreadDesktop(d).unwrap();
            let _ = CoInitializeEx(None, COINIT_APARTMENTTHREADED);
            let (w, h) = (1600u32, 900u32);
            let pic = Pix { w, h, data: (0..w * h).flat_map(|i| [(i % w / 8) as u8, (i / w / 4) as u8, 40, 255]).collect() };
            let all = RECT { left: 0, top: 0, right: 1600, bottom: 900 };
            let win = RECT { left: 100, top: 100, right: 700, bottom: 500 };
            let mut s = Shot::new(pic, (0, 0), vec![(all, 1.25)], vec![win]).unwrap();
            let go = |s: &mut Shot, v: &[P]| { s.moved(v[0]); s.at = v[0]; s.press(v[0]); for p in &v[1..] { s.moved(*p) } let p = v[v.len() - 1]; s.at = p; s.release(p) };
            // un clic ia fereastra de dedesubt, pe gol ia ecranul
            go(&mut s, &[(300., 300.)]);
            assert_eq!(s.sel, Some(r(100., 100., 600., 400.)));
            assert!(s.on(0, WM_RBUTTONUP, WPARAM(0), LPARAM(0)) && s.sel.is_none());
            go(&mut s, &[(1500., 850.)]);
            assert_eq!(s.sel, Some(r(0., 0., 1600., 900.)));
            s.on(0, WM_RBUTTONUP, WPARAM(0), LPARAM(0));
            // tras de la un colt la altul, apoi mutat si intins
            go(&mut s, &[(600., 400.), (500., 300.), (200., 150.)]);
            assert_eq!(s.sel, Some(r(200., 150., 400., 250.)));
            go(&mut s, &[(400., 250.), (450., 260.)]);
            assert_eq!(s.sel, Some(r(250., 160., 400., 250.)));
            go(&mut s, &[(650., 300.), (750., 300.)]);
            assert_eq!(s.sel, Some(r(250., 160., 500., 250.)));
            go(&mut s, &[(500., 280.), (-900., -900.)]);
            assert_eq!(s.sel, Some(r(0., 0., 500., 250.)));
            let clean = s.result(s.sel.unwrap()).unwrap();
            assert_eq!((clean.w, clean.h), (500, 250));
            // fara desene, poza e chiar ecranul, pixel cu pixel
            assert!((0..250).all(|y| clean.data[y * 2000..][..2000] == s.pic.data[y * 6400..][..2000]));
            s.act(A::Tool(BOX));
            go(&mut s, &[(50., 50.), (200., 120.)]);
            s.act(A::Tool(HIDE));
            go(&mut s, &[(300., 50.), (460., 200.)]);
            let p = s.result(s.sel.unwrap()).unwrap();
            let at = |p: &Pix, x: usize, y: usize| p.data[(y * 500 + x) * 4..][..3].to_vec();
            assert!(at(&p, 120, 50) == [0x4b, 0x45, 0xf0] && at(&p, 120, 80) == at(&clean, 120, 80) && at(&p, 380, 120) != at(&clean, 380, 120));
            s.act(A::Undo); s.act(A::Undo); s.act(A::Undo);
            assert!(s.marks.is_empty() && s.result(s.sel.unwrap()).unwrap().data == clean.data);
        }).join().unwrap();
    }
    #[test] fn what_is_hidden_stays_hidden() {
        // orice ar fi scris inauntru, pe acelasi fundal ceata e aceeasi, pana la ultimul pixel
        let p = |f: fn(usize, usize) -> bool| Pix { w: 120, h: 60, data: (0..120 * 60).flat_map(|i| [if f(i % 120, i / 120) { 255 } else { 90 }; 4]).collect() };
        let all = |p: &Pix| fog(p, r(0., 0., 120., 60.), 12).unwrap();
        let a = all(&p(|_, _| false));
        assert_eq!((a.w, a.h), (10, 5));
        for f in [|x: usize, y: usize| (20..60).contains(&x) && (10..50).contains(&y), |x, y| x > 0 && x < 119 && y > 0 && y < 59 && (x / 7 + y / 5) % 2 == 0] { assert!(all(&p(f)).data == a.data) }
        // si se vede ca acolo e ceva acoperit
        let v: Vec<u8> = a.data.chunks(4).map(|c| c[0]).collect();
        assert!(v.iter().max().unwrap() - v.iter().min().unwrap() > 30);
        assert!([0., 1.].iter().all(|w| fog(&p(|_, _| true), r(3., 3., *w, 9.), 12).is_none()));
    }
    #[test] fn a_long_or_strange_host_shows_where_it_goes() {
        let v = |s: &str| { let t = sense(s); (t.0, t.2) };
        assert_eq!(v("HTTPS://EXAMPLE.COM/A"), ("example.com".into(), true));
        // capatul din dreapta spune al cui e locul
        let t = v("https://my-bank.com.login.secure.verify.account.evil.example/x").0;
        assert!(t.starts_with('\u{2026}') && t.ends_with(".evil.example") && t.chars().count() <= HOST, "{t}");
        // litere care doar seamana cu cele stiute
        assert_eq!(v("https://\u{430}pple.com/"), ("xn--pple-43d.com".into(), true));
        for s in ["https://a\u{202e}moc.elpmaxe/", "https://a.com/\u{200b}x", "https://a.com/\u{7}"] { assert!(!v(s).1, "{s:?}") }
    }
    #[test] fn a_card_has_room_for_its_lines() { let g = Gfx::new().unwrap(); assert_eq!([rows(&g, "a"), rows(&g, "a\nb\n\nc"), rows(&g, &"word ".repeat(200))], [1., 4., 4.]) }
}
