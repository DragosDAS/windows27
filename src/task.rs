//! Fereastra de sarcini: ce programe merg acum, cat procesor si cata memorie iau, si cum le opresti.
//! Are procesul ei, ca fereastra de fisiere: merge si cand dock-ul s-a blocat.
#[cfg(feature = "probe")]
mod demo;
mod pages;
mod parts;
#[cfg(feature = "probe")]
use crate::app::tick;
use crate::app::Act;
use crate::boot::{self, Boot};
use crate::edit::{Field, To};
use crate::gfx::*;
use crate::menu::{self, gap, row};
use crate::stats::Stats;
use crate::sys;
use parts::{Live, Look, Meter};
use std::cell::{Cell, RefCell};
use std::collections::{HashMap, HashSet};
use std::sync::atomic::{AtomicIsize, AtomicU8, Ordering::*};
use std::sync::mpsc::{channel, Sender};
use std::sync::Mutex;
use std::time::{Duration, Instant};
use windows::core::*;
use windows::Win32::Foundation::*;
use windows::Win32::Graphics::Dwm::*;
use windows::Win32::Graphics::Gdi::*;
use windows::Win32::Storage::FileSystem::{GetFileVersionInfoSizeW, GetFileVersionInfoW, VerQueryValueW};
use windows::Win32::System::Com::*;
use windows::Win32::System::LibraryLoader::GetModuleHandleW;
use windows::Win32::System::SystemInformation::*;
use windows::Win32::System::Threading::*;
use windows::Win32::UI::Controls::*;
use windows::Win32::UI::HiDpi::*;
use windows::Win32::UI::Input::KeyboardAndMouse::*;
use windows::Win32::UI::Shell::*;
use windows::Win32::UI::WindowsAndMessaging::*;

#[derive(Clone, Copy, PartialEq, Debug)]
pub enum A { Row(usize), Fold(usize), Sort(u8), Page(u8), Boot(usize), Find, Wipe, End, Old, New, Roll, Min, Max, Close }

const CLASS: PCWSTR = w!("AburSarcini");
pub const AUMID: &str = "Abur.Sarcini";
const A_BOX: u32 = WM_APP + 1;
const A_FIT: u32 = WM_APP + 2;
const A_MENU: u32 = WM_APP + 3;
const RAD: f32 = 26.;
const RH: f32 = 34.;
const T_SAY: usize = 1;
const T_TIDY: usize = 2;
const FAINT: Col = rgb(0xffffff, 0.66);
const RED: Col = rgb(0xff8f8f, 1.);
/// fara ele Windows se opreste sau te scoate din cont
const CORE: [&str; 14] = ["system", "registry", "memory compression", "secure system", "csrss.exe", "wininit.exe", "winlogon.exe", "smss.exe", "lsass.exe", "lsaiso.exe", "services.exe", "svchost.exe", "dwm.exe", "fontdrvhost.exe"];

/// randul cu titlul unei parti din lista; al doilea numar spune care parte
const HEAD: usize = usize::MAX;
const PARTS: [&str; 3] = ["Apps", "Background processes", "Windows processes"];

// ---------- ce merge acum ----------
#[derive(Clone)]
struct Proc { pid: u32, born: i64, busy: i64, mem: u64, /// cu tot cu ce imparte cu altii
    all: u64, moved: i64, cpu: f32, io: f32, /// nimic cand Windows nu ne lasa sa aflam
    gpu: Option<f32>, hung: bool, image: String, path: String }
/// Procesele aceluiasi program, la un loc.
struct Group { key: String, name: String, path: String, cpu: f32, gpu: Option<f32>, io: f32, mem: u64, hung: bool, /// 0 are fereastra, 1 merge in fundal, 2 e al Windows
    part: usize, ps: Vec<Proc> }
#[derive(Default)]
struct Snap { gs: Vec<Group>, n: usize, st: Stats, live: Live }
enum Msg { /// fara lista programelor cat nu se vede
    Now(Snap, bool), More(Live), Boot(Vec<Boot>), Pics(Vec<(String, Option<Pix>)>) }

#[link(name = "ntdll", kind = "raw-dylib")]
extern "system" { fn NtQuerySystemInformation(class: i32, out: *mut core::ffi::c_void, n: u32, need: *mut u32) -> i32; }
/// Toate procesele dintr-o singura intrebare, fara sa le deschidem pe rand.
fn read(buf: &mut Vec<u64>) -> Vec<Proc> {
    let mut out = vec![];
    unsafe {
        loop {
            let mut need = 0;
            let e = NtQuerySystemInformation(5, buf.as_mut_ptr() as _, buf.len() as u32 * 8, &mut need);
            if e == STATUS_INFO_LENGTH_MISMATCH.0 { buf.resize(need as usize / 8 + 8192, 0); continue }
            if e < 0 { return out }
            break;
        }
        let mut p = buf.as_ptr() as *const u8;
        loop {
            // SYSTEM_PROCESS_INFORMATION pe 64 de biti: 8 memoria proprie, 32 pornit la, 40 si 48 timp de lucru, 56 numele, 80 numarul, 232 si 240 citit si scris
            let at = |o: usize| (p.add(o) as *const i64).read_unaligned();
            let (pid, len, name) = (at(80) as u32, (at(56) & 0xFFFF) as usize / 2, at(64) as *const u16);
            if pid != 0 && !name.is_null() {
                out.push(Proc { pid, born: at(32), busy: at(40) + at(48), mem: at(8) as u64, all: at(144) as u64, moved: at(232) + at(240), cpu: 0., io: 0., gpu: None, hung: false, image: String::from_utf16_lossy(std::slice::from_raw_parts(name, len)), path: String::new() })
            }
            let next = (p as *const u32).read_unaligned() as usize;
            if next == 0 { return out }
            p = p.add(next);
        }
    }
}
/// Numele pe care si-l da programul; altfel, numele fisierului.
pub fn title(path: &str) -> Option<String> {
    unsafe {
        let p = sys::wide(path);
        let n = GetFileVersionInfoSizeW(PCWSTR(p.as_ptr()), None);
        if n == 0 { return None }
        let mut b = vec![0u8; n as usize];
        GetFileVersionInfoW(PCWSTR(p.as_ptr()), None, n, b.as_mut_ptr() as _).ok()?;
        let (mut v, mut l) = (std::ptr::null_mut(), 0);
        if !VerQueryValueW(b.as_ptr() as _, w!("\\VarFileInfo\\Translation"), &mut v, &mut l).as_bool() || l < 4 { return None }
        let (lang, page) = (*(v as *const u16), *(v as *const u16).add(1));
        let k = sys::wide(&format!("\\StringFileInfo\\{lang:04x}{page:04x}\\FileDescription"));
        if !VerQueryValueW(b.as_ptr() as _, PCWSTR(k.as_ptr()), &mut v, &mut l).as_bool() || l < 2 { return None }
        let s = String::from_utf16_lossy(std::slice::from_raw_parts(v as *const u16, l as usize));
        let s = s.trim_matches(['\0', ' ']).to_string();
        (!s.is_empty()).then_some(s)
    }
}
#[derive(Default)]
struct Watch { buf: Vec<u64>, last: HashMap<(u32, i64), (i64, i64, Option<Vec<i64>>)>, at: Option<std::time::Instant>, paths: HashMap<(u32, i64), String>, names: HashMap<String, String> }
impl Watch {
    fn look(&mut self, st: &mut Stats) -> (Vec<Group>, usize) {
        let mut ps = read(&mut self.buf);
        let n = ps.len();
        let mut i = SYSTEM_INFO::default();
        unsafe { GetSystemInfo(&mut i) }
        let dt = self.at.replace(std::time::Instant::now()).map_or(0., |t| t.elapsed().as_secs_f32());
        let all = dt * 1e7 * i.dwNumberOfProcessors as f32;
        let (mut hung, mut shown) = (HashSet::new(), HashSet::new());
        for h in sys::order() { unsafe {
            // aplicatiile din Store stau intr-o rama a Windows; programul adevarat e in ea
            let own = FindWindowExW(Some(h), None, w!("Windows.UI.Core.CoreWindow"), None).unwrap_or(h);
            let mut p = 0; GetWindowThreadProcessId(own, Some(&mut p));
            shown.insert(p);
            if IsHungAppWindow(h).as_bool() { hung.insert(p); }
        } }
        let mut by: HashMap<String, Group> = HashMap::new();
        let (mut last, mut paths) = (HashMap::new(), HashMap::new());
        for p in &mut ps {
            let id = (p.pid, p.born);
            let gpu = st.gpu_of(p.pid, self.last.get(&id).and_then(|l| l.2.as_deref()));
            if let Some((b, m, g)) = self.last.get(&id) { if dt > 0. {
                p.cpu = ((p.busy - b) as f32 / all).clamp(0., 1.);
                p.io = (p.moved - m).max(0) as f32 / dt;
                // ca in Task Manager: partea cea mai ocupata a placii
                if let (Some(a), Some(b)) = (&gpu, g) { p.gpu = Some(a.iter().zip(b).zip(st.spans()).map(|((a, b), s)| (a - b) as f32 / s.max(dt) / 1e7).fold(0., f32::max).clamp(0., 1.)) }
            } }
            last.insert(id, (p.busy, p.moved, gpu));
            p.path = self.paths.remove(&id).unwrap_or_else(|| sys::exe_of(p.pid));
            paths.insert(id, p.path.clone());
            p.hung = hung.contains(&p.pid);
        }
        (self.last, self.paths) = (last, paths);
        st.counted();
        for p in ps {
            // ce e al Windows se aduna dupa nume: unora nu avem voie sa le aflam locul
            let low = p.path.to_lowercase();
            let key = if low.is_empty() || low.contains(":\\windows\\") { p.image.to_lowercase() } else { low };
            let g = by.entry(key.clone()).or_insert_with(|| Group { key, name: String::new(), path: String::new(), cpu: 0., gpu: None, io: 0., mem: 0, hung: false, part: 1, ps: vec![] });
            if g.path.is_empty() && !p.path.is_empty() { g.path = p.path.clone() }
            g.cpu += p.cpu; g.io += p.io; if let Some(v) = p.gpu { g.gpu = Some((g.gpu.unwrap_or(0.) + v).min(1.)) } g.mem += p.mem; g.hung |= p.hung;
            g.ps.push(p);
        }
        let mut gs: Vec<Group> = by.into_values().collect();
        for g in &mut gs {
            let image = &g.ps[0].image;
            g.part = if g.ps.iter().any(|p| shown.contains(&p.pid)) { 0 } else if g.key == "explorer.exe" || CORE.contains(&image.to_lowercase().as_str()) { 2 } else { 1 };
            g.name = if g.path.is_empty() { image.strip_suffix(".exe").unwrap_or(image).into() } else { self.names.entry(g.path.clone()).or_insert_with(|| title(&g.path).unwrap_or_else(|| crate::apps::exe_name(&g.path))).clone() };
            g.ps.sort_by_key(|p| std::cmp::Reverse(p.mem));
        }
        (gs, n)
    }
}
static BOX: Mutex<Vec<Msg>> = Mutex::new(vec![]);
static WND: AtomicIsize = AtomicIsize::new(0);
/// pagina deschisa; firul care numara citeste in plus doar ce arata ea
static PAGE: AtomicU8 = AtomicU8::new(0);
fn wnd() -> HWND { HWND(WND.load(SeqCst) as _) }
fn post(m: Msg) { BOX.lock().unwrap().push(m); unsafe { let _ = PostMessageW(Some(wnd()), A_BOX, WPARAM(0), LPARAM(0)); } }
/// Un fir numara o data pe secunda, sau imediat cand e chemat. Cat fereastra e minimizata, sta.
fn watch() -> Sender<()> {
    let (tx, rx) = channel();
    std::thread::spawn(move || {
        let (mut w, mut st, mut m, mut first) = (Watch::default(), Stats::default(), Meter::default(), true);
        let mut rest = 0;
        let look = || match PAGE.load(SeqCst) { _ if unsafe { IsIconic(wnd()).as_bool() } => Look::Else, pages::CPU => Look::Cpu, pages::GPU => Look::Gpu, pages::DISK => Look::Disk, _ => Look::Else };
        loop {
            let at = Instant::now();
            if !unsafe { IsIconic(wnd()).as_bool() } {
                #[cfg(feature = "probe")]
                let t = Instant::now();
                let page = PAGE.load(SeqCst);
                st.whole = page == pages::GPU;
                st.sample(false);
                #[cfg(feature = "probe")]
                let a = t.elapsed();
                m.sample(&st);
                m.more(&st, look());
                #[cfg(feature = "probe")]
                let b = t.elapsed();
                // numaratul programelor costa cel mai mult: pe celelalte pagini il facem rar, iar cand te uiti in alta parte, la doua secunde
                let front = unsafe { let f = GetForegroundWindow(); f.is_invalid() || f == wnd() };
                let gap = if page > 0 { 4 } else if front { 0 } else { 1 };
                let list = rest == 0 || gap == 0;
                rest = if first { 0 } else if list { gap } else { rest.min(gap) - 1 };
                let (gs, n) = if list { w.look(&mut st) } else { Default::default() };
                #[cfg(feature = "probe")]
                crate::log(&format!("citit: placa {:.2} ms, piese {:.2} ms, programe {:.2} ms", a.as_secs_f32() * 1e3, (b - a).as_secs_f32() * 1e3, (t.elapsed() - b).as_secs_f32() * 1e3));
                post(Msg::Now(Snap { gs, n, st: st.copy(), live: m.now.clone() }, list));
            } else { m.more(&st, Look::Else) }
            // procentele au nevoie de doua numaratori; prima pereche vine repede
            let mut next = at + Duration::from_millis(if std::mem::take(&mut first) { 300 } else { 1000 });
            loop {
                match rx.recv_timeout(next.saturating_duration_since(Instant::now())) {
                    Err(std::sync::mpsc::RecvTimeoutError::Disconnected) => return,
                    Err(_) => break,
                    Ok(_) => while rx.try_recv().is_ok() {},
                }
                // chemat prea devreme: pagina noua isi primeste datele pe loc, dar procentele au nevoie de un pic de timp
                let soon = at + Duration::from_millis(400);
                if Instant::now() >= soon { break }
                m.more(&st, look());
                post(Msg::More(m.now.clone()));
                next = soon;
            }
        }
    });
    tx
}
/// Iconitele vin prin procesul ajutator: shell-ul Windows ne-ar umple memoria.
fn painter(px: i32) -> Sender<Vec<String>> {
    let (tx, rx) = channel::<Vec<String>>();
    std::thread::spawn(move || while let Ok(mut v) = rx.recv() { v.extend(rx.try_iter().flatten()); post(Msg::Pics(crate::apps::ask_icons(v, px))) });
    tx
}

// ---------- oprirea ----------
/// Merge programul cu numele asta?
pub fn runs(exe: &str) -> bool { read(&mut vec![]).iter().any(|p| p.image.eq_ignore_ascii_case(exe)) }
/// Opreste toate procesele cu numele asta. Le cheama doar un buton apasat de tine.
pub fn end(exe: &str) { for p in read(&mut vec![]).iter().filter(|p| p.image.eq_ignore_ascii_case(exe)) { stop(p); } }
/// Oprim chiar procesul pe care l-ai vazut, nu altul care i-a luat intre timp numarul.
fn stop(p: &Proc) -> bool {
    unsafe {
        let h = match OpenProcess(PROCESS_TERMINATE | PROCESS_QUERY_LIMITED_INFORMATION, false, p.pid) { Ok(h) => h, Err(e) => return e.code() == ERROR_INVALID_PARAMETER.to_hresult() };
        let (mut a, mut b, mut c, mut d) = Default::default();
        let same = GetProcessTimes(h, &mut a, &mut b, &mut c, &mut d).is_ok() && ((a.dwHighDateTime as i64) << 32 | a.dwLowDateTime as i64) == p.born;
        let mut vital = BOOL(0);
        let _ = IsProcessCritical(h, &mut vital);
        let ok = !same || !vital.as_bool() && TerminateProcess(h, 1).is_ok();
        let _ = CloseHandle(h);
        ok
    }
}
/// Dintre procesele Abur se opresc doar dock-ul si ferestrele de fisiere. Paznicul ramane, ca sa aduca bara Windows inapoi.
fn ours() -> Vec<u32> {
    let mut v = vec![];
    for c in [w!("Abur"), w!("AburFisiere")] {
        let mut h = None;
        while let Ok(x) = unsafe { FindWindowExW(None, h, c, None) } { let mut p = 0; unsafe { GetWindowThreadProcessId(x, Some(&mut p)); } v.push(p); h = Some(x) }
    }
    v
}

// ---------- fereastra ----------
type Pick = (String, Option<(u32, i64)>);
struct Tasks {
    g: Gfx, h: HWND, gl: Glass, shade: Shade, snap: Snap, me: String,
    pics: HashMap<String, Pix>, asked: HashSet<String>, want: Sender<Vec<String>>, again: Sender<()>,
    /// (programul, procesul din el) sau (HEAD, partea)
    lines: Vec<(usize, Option<usize>)>, open: HashSet<String>, sel: Option<Pick>,
    by: u8, down: bool, ed: Field, y: f32, to: f32, live: bool, then: std::time::Instant, grab: Option<f32>, say: String, at: (f32, f32), inside: bool,
    /// ceva s-a schimbat; se deseneaza o singura data, cand nu mai e niciun mesaj de citit
    stale: bool,
    /// 0 programele, 1 ce porneste cu Windows; cat e deschis un meniu, desenam pe loc
    page: u8, /// cat de inalta e pagina, si cat a aparut din ea
    tall: Cell<f32>, /// cat s-au inaltat graficele ca sa umple fereastra
    grown: Cell<f32>, turn: f32, /// ce soseste mai tarziu (viteza procesorului) apare lin
    late: f32, boot: Vec<Boot>, rows: Vec<usize>, modal: bool, hot: Option<usize>,
    #[cfg(feature = "probe")]
    seen: u32,
}
thread_local! { static APP: RefCell<Option<Box<Tasks>>> = const { RefCell::new(None) }; }
fn with<T>(f: impl FnOnce(&mut Tasks) -> T) -> Option<T> { APP.with(|a| a.try_borrow_mut().ok().and_then(|mut a| a.as_mut().map(|a| f(a)))) }

pub fn open() {
    unsafe { let _ = AllowSetForegroundWindow(ASFW_ANY); }
    let _ = sys::me(&["--sarcini".into()]).spawn();
}
pub fn main(a: &[String]) -> bool {
    if a.get(1).is_none_or(|x| x != "--sarcini") { return false }
    crate::opts::load();
    std::panic::set_hook(Box::new(|i| crate::log(&format!("sarcini, panica: {i}"))));
    if let Err(e) = run() { crate::log(&format!("sarcini: {e}")) }
    true
}
fn run() -> Result<()> {
    unsafe {
        // una singura ajunge: o aducem in fata pe cea deschisa
        if let Ok(h) = FindWindowW(CLASS, None) { if IsIconic(h).as_bool() { let _ = ShowWindowAsync(h, SW_RESTORE); } sys::front(h); return Ok(()) }
        let _ = SetProcessDpiAwarenessContext(DPI_AWARENESS_CONTEXT_PER_MONITOR_AWARE_V2);
        let _ = CoInitializeEx(None, COINIT_APARTMENTTHREADED);
        let id = sys::wide(AUMID);
        let _ = SetCurrentProcessExplicitAppUserModelID(PCWSTR(id.as_ptr()));
        let me: HINSTANCE = GetModuleHandleW(None)?.into();
        RegisterClassW(&WNDCLASSW { style: CS_DBLCLKS, lpfnWndProc: Some(proc), hInstance: me, lpszClassName: CLASS, hCursor: LoadCursorW(None, IDC_ARROW)?, ..Default::default() });
        RegisterClassW(&WNDCLASSW { lpfnWndProc: Some(plain), hInstance: me, lpszClassName: w!("AburUmbra"), ..Default::default() });
        let (m, s) = sys::primary();
        let (w, h) = (((860. * s) as i32).min((m.right - m.left) * 9 / 10), ((700. * s) as i32).min((m.bottom - m.top) * 86 / 100));
        let h = CreateWindowExW(WS_EX_NOREDIRECTIONBITMAP, CLASS, w!("Task Manager"), WS_OVERLAPPEDWINDOW, (m.left + m.right - w) / 2, (m.top + m.bottom - h) / 2, w, h, None, None, Some(me), None)?;
        WND.store(h.0 as isize, SeqCst);
        if let Ok(st) = PropertiesSystem::SHGetPropertyStoreForWindow::<PropertiesSystem::IPropertyStore>(h) { let _ = st.SetValue(&windows::Win32::Storage::EnhancedStorage::PKEY_AppUserModel_ID, &AUMID.into()); let _ = st.Commit(); }
        let _ = SetWindowPos(h, None, 0, 0, 0, 0, SWP_FRAMECHANGED | SWP_NOMOVE | SWP_NOSIZE | SWP_NOZORDER | SWP_NOACTIVATE);
        // colturile si umbra le facem noi, ca la fereastra de fisiere
        let (round, none) = (DWMWCP_DONOTROUND, 0xFFFF_FFFEu32);
        let _ = DwmSetWindowAttribute(h, DWMWA_WINDOW_CORNER_PREFERENCE, &round as *const _ as _, 4);
        let _ = DwmSetWindowAttribute(h, DWMWA_BORDER_COLOR, &none as *const _ as _, 4);
        let sh = CreateWindowExW(WS_EX_NOREDIRECTIONBITMAP | WS_EX_LAYERED | WS_EX_TRANSPARENT | WS_EX_NOACTIVATE | WS_EX_TOOLWINDOW, w!("AburUmbra"), w!(""), WS_POPUP, 0, 0, 1, 1, None, None, Some(me), None)?;
        let g = Gfx::new()?;
        let shade = Shade::new(&g, sh, s, RAD, 1.)?;
        let mut gl = Glass::new(&g, h, 860., 700., s, RAD)?;
        gl.veil = 0.58;
        gl.set_blur(sys::transparency());
        APP.set(Some(Box::new(Tasks {
            g, h, gl, shade, snap: Snap::default(), me: std::env::current_exe().unwrap_or_default().to_string_lossy().to_lowercase(),
            pics: HashMap::new(), asked: HashSet::new(), want: painter((20. * s).round() as i32), again: watch(),
            lines: vec![], open: HashSet::new(), sel: None, by: 2, down: true, ed: Field::default(), y: 0., to: 0., live: false, then: std::time::Instant::now(), grab: None, say: String::new(), at: (-1., -1.), inside: false, stale: true, page: 0, tall: Cell::new(0.), grown: Cell::new(0.), turn: 1., late: 0., boot: vec![], rows: vec![], modal: false, hot: None,
            #[cfg(feature = "probe")]
            seen: 0,
        })));
        with(|t| t.fit());
        let _ = ShowWindow(h, SW_SHOW);
        sys::front(h);
        with(|t| t.fit());
        let mut m = MSG::default();
        loop {
            if with(|t| t.live) == Some(true) {
                if !PeekMessageW(&mut m, None, 0, 0, PM_REMOVE).as_bool() { with(|t| t.frame()); let _ = DwmFlush(); continue }
            } else if !PeekMessageW(&mut m, None, 0, 0, PM_REMOVE).as_bool() {
                with(|t| t.flush());
                if !GetMessageW(&mut m, None, 0, 0).as_bool() { break }
            }
            if m.message == WM_QUIT { break }
            let _ = TranslateMessage(&m);
            DispatchMessageW(&m);
        }
        APP.with(|a| { if let Ok(mut a) = a.try_borrow_mut() { a.take(); } });
        Ok(())
    }
}
unsafe extern "system" fn plain(h: HWND, m: u32, w: WPARAM, l: LPARAM) -> LRESULT { DefWindowProcW(h, m, w, l) }
unsafe extern "system" fn proc(h: HWND, m: u32, w: WPARAM, l: LPARAM) -> LRESULT {
    if let Some(r) = crate::grow::on(h, m, w, &|f| { with(|t| f(&t.g, &t.gl)); }) { return r }
    match m {
        // toata fereastra e continut; rama o desenam noi
        WM_NCCALCSIZE if w.0 != 0 => {
            if IsZoomed(h).as_bool() {
                let p = &mut *(l.0 as *mut NCCALCSIZE_PARAMS);
                let mut i = MONITORINFO { cbSize: size_of::<MONITORINFO>() as u32, ..Default::default() };
                let _ = GetMonitorInfoW(MonitorFromRect(&p.rgrc[0], MONITOR_DEFAULTTONEAREST), &mut i);
                p.rgrc[0] = i.rcWork;
            }
            return LRESULT(0);
        }
        WM_GETMINMAXINFO => {
            let s = GetDpiForWindow(h).max(96) as f32 / 96.;
            (*(l.0 as *mut MINMAXINFO)).ptMinTrackSize = POINT { x: (760. * s) as i32, y: (420. * s) as i32 };
            return LRESULT(0);
        }
        WM_NCACTIVATE => return LRESULT(1),
        WM_NCPAINT => return LRESULT(0),
        WM_ERASEBKGND => return LRESULT(1),
        WM_PAINT => { let mut p = PAINTSTRUCT::default(); BeginPaint(h, &mut p); let _ = EndPaint(h, &p); return LRESULT(0) }
        WM_NCHITTEST => return LRESULT(with(|t| t.zone(l.0)).unwrap_or(HTCLIENT) as isize),
        A_MENU => { more(POINT { x: w.0 as i32, y: l.0 as i32 }); return LRESULT(0) }
        WM_DESTROY => { PostQuitMessage(0); return LRESULT(0) }
        _ => {}
    }
    match with(|t| { let r = t.on(m, w, l); if m == WM_SIZE || t.modal { t.flush() } r }) {
        Some(Some(r)) => return r,
        // marimea s-a schimbat chiar din codul nostru: o luam in seama imediat dupa
        None if m == WM_SIZE || m == WM_WINDOWPOSCHANGED => { let _ = PostMessageW(Some(h), A_FIT, WPARAM(0), LPARAM(0)); }
        _ => {}
    }
    DefWindowProcW(h, m, w, l)
}
fn xy(l: isize) -> POINT { POINT { x: (l as i16) as i32, y: ((l >> 16) as i16) as i32 } }
/// Meniul de la clic dreapta. Ruleaza cu starea libera: fereastra numara mai departe sub el.
fn more(at: POINT) {
    let Some((h, page, path, name, can, one)) = with(|t| {
        t.modal = true;
        let (path, name, can, one) = if t.page == 1 { let b = t.hot.and_then(|n| t.rows.get(n)).map(|i| &t.boot[*i])?; (b.path.clone(), b.name.clone(), true, None) } else {
            let (can, (g, p)) = (t.can(), t.picked()?);
            (p.map_or(&g.path, |p| &p.path).clone(), p.map_or(&g.name, |p| &p.image).clone(), can, Some(p.map_or_else(|| g.ps.clone(), |p| vec![p.clone()])))
        };
        Some((t.h, t.page, path, name, can, one))
    }).flatten() else { with(|t| t.modal = false); return };
    let mut m = vec![];
    if let Some(v) = &one {
        let eco = v.iter().all(|p| slow(p.pid, None) == Some(true));
        m.extend([menu::Row { off: !can, ..row(0, with(|t| t.verb()).unwrap_or("End task"), '\u{E711}', "Del") }, menu::Row { off: !can, on: eco, ..row(1, "Efficiency mode", '\u{EC0A}', "") }, gap()]);
    }
    let off = path.is_empty();
    m.extend([menu::Row { off, ..row(2, "Open file location", '\u{E838}', "") }, menu::Row { off, ..row(3, "Copy path", '\u{E71B}', "") }, row(4, "Search online", '\u{E721}', ""), gap(), menu::Row { off, ..row(5, "Properties", '\u{E946}', "") }]);
    let g: menu::G = &|f| { with(|t| f(&t.g)); };
    let n = menu::run(g, menu::Ask { own: h, at, way: menu::Way::Free, late: None, sub: &|_| {} }, m);
    with(|t| { t.modal = false; t.tidy() });
    match n {
        Some(0) if page == 0 => { with(|t| t.act(A::End)); }
        Some(1) => { let v = one.unwrap_or_default(); let to = !v.iter().all(|p| slow(p.pid, None) == Some(true)); let bad = v.iter().filter(|p| slow(p.pid, Some(to)).is_none()).count(); with(|t| t.tell(if bad > 0 { format!("Windows did not let Abur change {name}.") } else if to { format!("{name} now runs in efficiency mode.") } else { format!("{name} runs normally again.") })); }
        Some(2) => { let _ = sys::me(&["--arata".into(), path]).spawn(); }
        Some(3) => { sys::copy(h, &path); }
        Some(4) => crate::opts::look_up(&name),
        Some(5) => { let p = sys::wide(&path); unsafe { let _ = SHObjectProperties(Some(h), SHOP_FILEPATH, PCWSTR(p.as_ptr()), None); } }
        _ => {}
    }
}
/// Modul economic din Windows: prioritate mica si procesor incetinit. Fara valoare, spune doar daca e pornit.
fn slow(pid: u32, to: Option<bool>) -> Option<bool> {
    unsafe {
        let h = OpenProcess(PROCESS_QUERY_LIMITED_INFORMATION | if to.is_some() { PROCESS_SET_INFORMATION } else { Default::default() }, false, pid).ok()?;
        let r = match to {
            None => Some(GetPriorityClass(h) == IDLE_PRIORITY_CLASS.0),
            Some(on) => {
                let s = PROCESS_POWER_THROTTLING_STATE { Version: 1, ControlMask: on as u32, StateMask: on as u32 };
                let ok = SetPriorityClass(h, if on { IDLE_PRIORITY_CLASS } else { NORMAL_PRIORITY_CLASS }).is_ok();
                let _ = SetProcessInformation(h, ProcessPowerThrottling, &s as *const _ as _, size_of_val(&s) as u32);
                ok.then_some(on)
            }
        };
        let _ = CloseHandle(h);
        r
    }
}
fn held(v: VIRTUAL_KEY) -> bool { unsafe { GetKeyState(v.0 as i32) < 0 } }
fn size(b: u64) -> String { let m = b as f32 / 1048576.; if m >= 1000. { format!("{:.1} GB", m / 1024.) } else if m >= 10. { format!("{m:.0} MB") } else { format!("{m:.1} MB") } }
fn rate(b: f32) -> String { let k = b / 1024.; if k >= 1000. { format!("{:.1} MB/s", k / 1024.) } else if k >= 0.5 { format!("{k:.0} KB/s") } else { "0 KB/s".into() } }

impl Tasks {
    fn on(&mut self, m: u32, w: WPARAM, l: LPARAM) -> Option<LRESULT> {
        let ok = Some(LRESULT(0));
        let p = (xy(l.0).x as f32 / self.gl.s, xy(l.0).y as f32 / self.gl.s);
        unsafe {
            match m {
                A_BOX => { let v = std::mem::take(&mut *BOX.lock().unwrap()); for x in v { self.msg(x) } self.draw(); ok }
                A_FIT => { self.fit(); ok }
                _ if m == crate::opts::msg() => { crate::opts::load(); self.gl.set_blur(sys::transparency()); self.draw(); ok }
                WM_SIZE => { if w.0 as u32 == SIZE_MINIMIZED { self.shade.show(&self.g, false); self.g.tidy() } else { self.fit(); let _ = self.again.send(()); } ok }
                WM_WINDOWPOSCHANGED => { let p = &*(l.0 as *const WINDOWPOS); if p.flags.0 & SWP_HIDEWINDOW.0 != 0 { self.shade.show(&self.g, false) } else if !IsIconic(self.h).as_bool() { self.shade.fit(self.h) } None }
                WM_DPICHANGED => { let q = &*(l.0 as *const RECT); self.gl.s = (w.0 & 0xFFFF) as f32 / 96.; (self.gl.w, self.gl.h) = (0., 0.); let _ = SetWindowPos(self.h, None, q.left, q.top, q.right - q.left, q.bottom - q.top, SWP_NOZORDER | SWP_NOACTIVATE); self.fit(); ok }
                WM_SETTINGCHANGE => { let b = sys::transparency(); self.gl.set_blur(b); self.draw(); None }
                WM_TIMER => { let _ = KillTimer(Some(self.h), w.0); if w.0 == T_TIDY { self.g.tidy() } else { self.say.clear(); self.draw() } ok }
                WM_CLOSE => { let _ = ShowWindow(self.shade.hwnd, SW_HIDE); None }
                WM_MOUSEMOVE => {
                    if !std::mem::replace(&mut self.inside, true) { let mut t = TRACKMOUSEEVENT { cbSize: size_of::<TRACKMOUSEEVENT>() as u32, dwFlags: TME_LEAVE, hwndTrack: self.h, dwHoverTime: 0 }; let _ = TrackMouseEvent(&mut t); }
                    self.at = p;
                    if let Some(k) = self.grab { let (a, b) = self.thumb(); self.to = (p.1 - k - self.list().y) / (self.list().h - b.h).max(1.) * a; self.to = self.to.clamp(0., a); self.y = self.to; self.draw() } else { self.hover() }
                    ok
                }
                WM_MOUSELEAVE => { self.inside = false; self.at = (-1., -1.); self.hover(); ok }
                WM_NCMOUSEMOVE => {
                    self.at = if w.0 as u32 == HTMAXBUTTON { let mut t = TRACKMOUSEEVENT { cbSize: size_of::<TRACKMOUSEEVENT>() as u32, dwFlags: TME_LEAVE | TME_NONCLIENT, hwndTrack: self.h, dwHoverTime: 0 }; let _ = TrackMouseEvent(&mut t); self.to_client(xy(l.0)) } else { (-1., -1.) };
                    self.hover(); None
                }
                WM_NCMOUSELEAVE => { self.at = (-1., -1.); self.hover(); None }
                WM_NCLBUTTONDOWN if w.0 as u32 == HTMAXBUTTON => ok,
                WM_NCLBUTTONUP if w.0 as u32 == HTMAXBUTTON => { self.act(A::Max); ok }
                WM_LBUTTONDOWN | WM_LBUTTONDBLCLK => { self.at = p; if let Some((_, Act::T(a))) = self.gl.at(p) { match a { A::Row(i) | A::Fold(i) if m == WM_LBUTTONDBLCLK || a == A::Fold(i) => self.act(A::Fold(i)), A::Find if m == WM_LBUTTONDBLCLK => { self.ed.all(); self.draw() } a => self.act(a) } } ok }
                WM_LBUTTONUP | WM_CAPTURECHANGED => { if self.grab.take().is_some() { let _ = ReleaseCapture(); self.hover() } ok }
                WM_RBUTTONUP => {
                    self.at = p;
                    if let Some((_, Act::T(A::Row(n) | A::Fold(n) | A::Boot(n)))) = self.gl.at(p) {
                        if self.page == 1 { self.hot = Some(n) } else { self.act(A::Row(n)) }
                        let c = sys::cursor();
                        let _ = PostMessageW(Some(self.h), A_MENU, WPARAM(c.x as usize), LPARAM(c.y as isize));
                    }
                    ok
                }
                WM_MOUSEWHEEL => { self.to = (self.to - (w.0 >> 16) as i16 as f32 / 120. * 3. * RH).clamp(0., self.most()); self.wake(); ok }
                WM_KEYDOWN => self.key(VIRTUAL_KEY(w.0 as u16)).then_some(LRESULT(0)),
                WM_CHAR => { if !held(VK_CONTROL) && self.ed.typed(w.0 as u16) { self.sought() } ok }
                _ => None,
            }
        }
    }
    fn to_client(&self, mut p: POINT) -> (f32, f32) { unsafe { let _ = ScreenToClient(self.h, &mut p); } (p.x as f32 / self.gl.s, p.y as f32 / self.gl.s) }
    /// Ce e sub mouse pentru Windows: margine de tras, bara de titlu sau continut.
    fn zone(&self, l: isize) -> u32 {
        let p = self.to_client(xy(l));
        let (w, h) = (self.gl.w, self.gl.h);
        if unsafe { !IsZoomed(self.h).as_bool() } {
            let side = |v: f32, n: f32, d: f32| if v < d { 0 } else if v >= n - d { 2 } else { 1 };
            let (x, y) = (side(p.0, w, 6.), side(p.1, h, 6.));
            if x != 1 || y != 1 { return [[HTTOPLEFT, HTTOP, HTTOPRIGHT], [HTLEFT, HTCLIENT, HTRIGHT], [HTBOTTOMLEFT, HTBOTTOM, HTBOTTOMRIGHT]][if x == 1 { y } else { side(p.1, h, 16.) }][if y == 1 { x } else { side(p.0, w, 16.) }] }
        }
        match self.gl.at(p) { Some((_, Act::T(A::Max))) => HTMAXBUTTON, None if p.1 < 58. => HTCAPTION, _ => HTCLIENT }
    }
    fn fit(&mut self) {
        unsafe {
            let mut c = RECT::default();
            let _ = GetClientRect(self.h, &mut c);
            if c.right < 50 || c.bottom < 50 || IsIconic(self.h).as_bool() { return }
            let (z, s) = (IsZoomed(self.h).as_bool(), self.gl.s);
            self.gl.round(if z { 0. } else { RAD });
            let _ = self.gl.size(c.right as f32 / s, c.bottom as f32 / s);
            self.to = self.to.clamp(0., self.most()); self.y = self.y.clamp(0., self.most());
            self.draw();
            if IsWindowVisible(self.h).as_bool() { self.shade.fit(self.h); self.shade.show(&self.g, !z) }
        }
    }
    fn msg(&mut self, m: Msg) {
        match m {
            Msg::Pics(v) => { for (k, p) in v { if let Some(p) = p { self.pics.insert(k, p); } } self.tidy() }
            #[cfg(feature = "probe")]
            Msg::Now(..) | Msg::More(_) | Msg::Boot(_) if crate::demo() => { if self.snap.n == 0 { self.snap = demo::snap(); self.came(); self.sort() } }
            Msg::More(l) => { self.snap.live = l; self.came() }
            Msg::Boot(v) => { self.boot = v; self.sort() }
            Msg::Now(mut s, list) => {
                if !list { s.gs = std::mem::take(&mut self.snap.gs); s.n = self.snap.n }
                self.snap = s;
                self.came();
                if list { self.sort() }
                #[cfg(feature = "probe")]
                { self.seen += 1; if self.seen == 6 && std::env::var_os("ABUR_POZA").is_some() { self.photo() } }
            }
        }
    }
    /// Randurile de aratat, in ordinea aleasa.
    fn sort(&mut self) {
        let q = self.ed.s.trim().to_lowercase();
        let gs = &self.snap.gs;
        let mut v: Vec<usize> = (0..gs.len()).filter(|i| { let g = &gs[*i]; q.is_empty() || g.name.to_lowercase().contains(&q) || g.ps.iter().any(|p| p.image.to_lowercase().contains(&q) || p.pid.to_string() == q) }).collect();
        v.sort_by(|a, b| {
            let (a, b) = (&gs[*a], &gs[*b]);
            if a.part != b.part { return a.part.cmp(&b.part) }
            let o = match self.by { 0 => a.name.to_lowercase().cmp(&b.name.to_lowercase()), 1 => a.cpu.total_cmp(&b.cpu).then(a.mem.cmp(&b.mem)), 3 => a.gpu.unwrap_or(-1.).total_cmp(&b.gpu.unwrap_or(-1.)).then(a.mem.cmp(&b.mem)), 4 => a.io.total_cmp(&b.io).then(a.mem.cmp(&b.mem)), _ => a.mem.cmp(&b.mem) };
            (if self.down { o.reverse() } else { o }).then_with(|| a.key.cmp(&b.key))
        });
        self.lines.clear();
        let mut part = None;
        for i in v {
            if part.replace(gs[i].part) != Some(gs[i].part) { self.lines.push((HEAD, Some(gs[i].part))) }
            self.lines.push((i, None)); if gs[i].ps.len() > 1 && self.open.contains(&gs[i].key) { self.lines.extend((0..gs[i].ps.len()).map(|j| (i, Some(j)))) }
        }
        self.rows = (0..self.boot.len()).filter(|i| { let b = &self.boot[*i]; q.is_empty() || b.name.to_lowercase().contains(&q) || b.path.to_lowercase().contains(&q) }).collect();
        // ce s-a inchis intre timp nu mai e ales
        if self.picked().is_none() { self.sel = None }
        self.to = self.to.clamp(0., self.most()); self.y = self.y.clamp(0., self.most());
    }
    fn pick_of(&self, n: usize) -> Option<Pick> { let (i, j) = *self.lines.get(n)?; let g = self.snap.gs.get(i)?; Some((g.key.clone(), j.map(|j| (g.ps[j].pid, g.ps[j].born)))) }
    fn picked(&self) -> Option<(&Group, Option<&Proc>)> {
        let (k, one) = self.sel.as_ref()?;
        let g = self.snap.gs.iter().find(|g| g.key == *k)?;
        Some((g, match one { Some(id) => Some(g.ps.iter().find(|p| (p.pid, p.born) == *id)?), None => None }))
    }
    fn line_of(&self) -> Option<usize> { let s = self.sel.as_ref()?; (0..self.lines.len()).find(|n| self.pick_of(*n).as_ref() == Some(s)) }

    // ---------- comenzi ----------
    fn act(&mut self, a: A) {
        unsafe {
            match a {
                A::Row(n) => if let Some(k) = self.pick_of(n) { self.sel = Some(k) },
                A::Fold(n) => if let Some(k) = self.pick_of(n) { self.sel = Some(k.clone()); if k.1.is_none() { if !self.open.remove(&k.0) { self.open.insert(k.0); } self.sort() } },
                A::Sort(b) => { if self.by == b { self.down = !self.down } else { self.by = b; self.down = b != 0 } self.to = 0.; self.y = 0.; self.sort() }
                // a doua apasare pe acelasi cartonas te duce inapoi
                A::Page(p) => if p >= pages::CPU && self.page == p { return self.act(A::Page(0)) } else if self.page != p {
                    (self.page, self.to, self.y, self.turn) = (p, 0., 0., if p >= pages::CPU { 0. } else { 1. });
                    self.tall.set(0.); self.grown.set(0.);
                    PAGE.store(p, SeqCst);
                    let _ = self.again.send(());
                    if p >= pages::CPU { if !self.live { self.live = true; self.then = Instant::now() } }
                    // numele programelor se citesc de pe disc, deci nu aici
                    if p == 1 { std::thread::spawn(|| post(Msg::Boot(boot::list()))); }
                },
                A::Boot(n) => if let Some(b) = self.rows.get(n).map(|i| &mut self.boot[*i]) {
                    if boot::set(b, !b.on) { b.on = !b.on } else { let s = format!("{} starts for everyone, so only an administrator can change it.", b.name); self.tell(s) }
                },
                A::New => sys::open("shell:::{2559a1f3-21d7-11d4-bdaf-00c04f60b9f0}"),
                A::Find => { let i = self.g.index(&self.ed.s, self.at.0 - self.find().x - 34., 13., 500); let i = self.ed.snap(i); self.ed.set(i, held(VK_SHIFT)) }
                A::Wipe => { self.ed.clear(); self.sought() }
                A::Roll => { let b = self.thumb().1; self.grab = Some(if b.has(self.at) { self.at.1 - b.y } else { b.h / 2. }); SetCapture(self.h); }
                A::End => self.end(),
                A::Old => sys::open("taskmgr.exe"),
                A::Min => { let _ = ShowWindowAsync(self.h, SW_MINIMIZE); }
                A::Max => { let _ = ShowWindowAsync(self.h, if IsZoomed(self.h).as_bool() { SW_RESTORE } else { SW_MAXIMIZE }); }
                A::Close => { let _ = PostMessageW(Some(self.h), WM_CLOSE, WPARAM(0), LPARAM(0)); }
            }
        }
        self.draw();
    }
    fn verb(&self) -> &'static str { if self.picked().is_some_and(|(g, one)| one.is_none() && g.key == "explorer.exe") { "Restart" } else { "End task" } }
    fn tell(&mut self, s: String) { self.say = s; unsafe { SetTimer(Some(self.h), T_SAY, 5000, None); } self.draw() }
    fn can(&self) -> bool { self.page == 0 && self.picked().is_some_and(|(g, _)| !CORE.contains(&g.ps[0].image.to_lowercase().as_str())) }
    fn end(&mut self) {
        if !self.can() { return }
        let Some((g, one)) = self.picked() else { return };
        let mut v: Vec<Proc> = one.map_or_else(|| g.ps.clone(), |p| vec![p.clone()]);
        let name = g.name.clone();
        if g.path.to_lowercase() == self.me { let o = ours(); v.retain(|p| o.contains(&p.pid)) }
        let bad = v.iter().filter(|p| !stop(p)).count();
        self.tell(if v.is_empty() { "That one is this window or Abur's guard, so it stays.".into() } else if bad > 0 { format!("Windows did not let Abur end {name}.") } else { format!("Ended {name}.") });
        let _ = self.again.send(());
    }
    fn came(&mut self) { if self.snap.live.speed <= 0. { self.late = 0. } else if self.late < 1. && !self.live { self.live = true; self.then = Instant::now() } }
    fn sought(&mut self) { if self.page >= pages::CPU { self.act(A::Page(0)) } self.to = 0.; self.y = 0.; self.sort(); self.draw() }
    fn key(&mut self, v: VIRTUAL_KEY) -> bool {
        let (c, s, text) = (held(VK_CONTROL), held(VK_SHIFT), !self.ed.s.is_empty());
        let go = |l, w| if c { w } else { l };
        if v == VK_TAB && c { self.act(A::Page((self.page == 0) as u8)); return true }
        if self.page >= pages::CPU && !text {
            let h = self.list().h;
            let d = match v { VK_UP => -60., VK_DOWN => 60., VK_PRIOR => -h, VK_NEXT => h, VK_HOME => -1e6, VK_END => 1e6, VK_ESCAPE => { self.act(A::Page(0)); return true } VK_LEFT | VK_RIGHT | VK_RETURN | VK_DELETE => return true, _ => 0. };
            if d != 0. { self.to = (self.to + d).clamp(0., self.most()); self.wake(); return true }
        }
        if self.page == 1 && !text && matches!(v, VK_HOME | VK_END | VK_LEFT | VK_RIGHT | VK_DELETE) || self.page == 1 && matches!(v, VK_UP | VK_DOWN | VK_PRIOR | VK_NEXT | VK_RETURN) { return true }
        match v {
            VK_UP | VK_DOWN | VK_PRIOR | VK_NEXT => self.step(match v { VK_UP => -1, VK_DOWN => 1, VK_PRIOR => -((self.list().h / RH) as i32), _ => (self.list().h / RH) as i32 }),
            VK_HOME if !text => self.step(i32::MIN / 2), VK_END if !text => self.step(i32::MAX / 2),
            VK_LEFT | VK_RIGHT if !text => if let (Some(n), Some((g, None))) = (self.line_of(), self.picked()) { if self.open.contains(&g.key) == (v == VK_LEFT) { self.act(A::Fold(n)) } },
            VK_RETURN => if let Some(n) = self.line_of() { self.act(A::Fold(n)) },
            VK_DELETE if !text => self.act(A::End),
            VK_ESCAPE => if text { self.act(A::Wipe) } else { self.sel = None; self.draw() },
            VK_F5 => { let _ = self.again.send(()); }
            VK_LEFT => { self.ed.go(go(To::Left, To::WordLeft), s); self.draw() } VK_RIGHT => { self.ed.go(go(To::Right, To::WordRight), s); self.draw() }
            VK_HOME => { self.ed.go(To::Home, s); self.draw() } VK_END => { self.ed.go(To::End, s); self.draw() }
            VK_BACK => if self.ed.del(go(To::Left, To::WordLeft)) { self.sought() }, VK_DELETE => if self.ed.del(go(To::Right, To::WordRight)) { self.sought() },
            VK_A if c => { self.ed.all(); self.draw() }
            VK_V if c => if sys::clipboard().is_some_and(|t| self.ed.paste(&t)) { self.sought() },
            VK_Z if c => if self.ed.back(s) { self.sought() },
            _ => return false,
        }
        true
    }
    fn step(&mut self, d: i32) {
        if self.lines.is_empty() { return }
        let last = self.lines.len() - 1;
        let mut n = self.line_of().map_or(0, |n| (n as i32).saturating_add(d).clamp(0, last as i32)) as usize;
        // titlurile se sar, in directia in care mergeai; primul rand e mereu un titlu
        if self.lines[n].0 == HEAD { n = if d < 0 && n > 0 { n - 1 } else { n + 1 } }
        self.sel = self.pick_of(n);
        let (y, h) = (n as f32 * RH, self.list().h);
        self.to = self.to.clamp((y + RH - h).max(0.), if n == 1 { 0. } else { y }).min(self.most());
        self.wake(); self.draw();
    }

    // ---------- derulare ----------
    fn list(&self) -> R { if self.page >= pages::CPU { return r(14., 160., self.gl.w - 28., self.gl.h - 160. - 56.) } r(14., 194., self.gl.w - 28., self.gl.h - 194. - 60.) }
    fn count(&self) -> usize { if self.page == 1 { self.rows.len() } else { self.lines.len() } }
    fn most(&self) -> f32 { if self.page >= pages::CPU { return (self.tall.get() - self.list().h).max(0.) } (self.count() as f32 * RH - self.list().h).max(0.) }
    /// (cat se poate derula, manerul barei)
    fn thumb(&self) -> (f32, R) {
        let (l, m) = (self.list(), self.most());
        let h = (l.h * l.h / (l.h + m)).max(30.);
        (m, r(l.x + l.w - 6., l.y + if m > 0. { self.y / m * (l.h - h) } else { 0. }, 5., h))
    }
    fn wake(&mut self) { if !self.live && self.to != self.y { self.live = true; self.then = std::time::Instant::now() } }
    fn frame(&mut self) {
        let dt = self.then.elapsed().as_secs_f32().min(0.05);
        self.then = std::time::Instant::now();
        self.turn = (self.turn + dt / 0.2).min(1.);
        if self.snap.live.speed > 0. { self.late = (self.late + dt / 0.25).min(1.) }
        if (self.to - self.y).abs() < 0.4 { self.y = self.to; self.live = self.turn < 1. || self.late < 1. && self.snap.live.speed > 0.; if !self.live { self.tidy() } } else { self.y += (self.to - self.y) * (1. - (-dt / 0.055).exp()) }
        self.draw();
        if !self.live { self.hover() }
        self.flush();
    }
    fn hover(&mut self) {
        let h = self.gl.at(self.at).map(|x| x.1);
        if h != self.gl.hover { self.gl.hover = h; self.draw() }
    }

    // ---------- desen ----------
    fn draw(&mut self) { self.stale = true }
    fn tidy(&self) { unsafe { SetTimer(Some(self.h), T_TIDY, 1500, None); } }
    fn flush(&mut self) {
        if !std::mem::take(&mut self.stale) { return }
        // cerem iconite doar pentru ce se vede, plus cateva randuri mai jos
        let n = (self.y / RH) as usize;
        let k = (self.list().h / RH) as usize + 8;
        let v: Vec<&String> = if self.page >= pages::CPU { vec![] } else if self.page == 1 { self.rows.iter().skip(n).take(k).map(|i| &self.boot[*i].path).collect() } else { self.lines.iter().skip(n).take(k).filter_map(|l| self.snap.gs.get(l.0)).map(|g| &g.path).collect() };
        let v: Vec<String> = v.into_iter().filter(|p| !p.is_empty()).cloned().collect();
        let v: Vec<String> = v.into_iter().filter(|p| self.asked.insert(p.clone())).collect();
        if !v.is_empty() { let _ = self.want.send(v); }
        // SAFETY: desenul citeste restul starii, nu sticla pe care o deseneaza.
        let gl = unsafe { &mut *(&mut self.gl as *mut Glass) };
        let me = &*self;
        #[cfg(feature = "probe")]
        let t = std::time::Instant::now();
        // pagina isi afla inaltimea pe masura ce se deseneaza: o repetam pana nu se mai schimba, ca bucatile sa se potriveasca
        if me.page >= pages::CPU { for _ in 0..3 { let was = (me.tall.get(), me.grown.get()); gl.rehearse(&me.g, |c| me.view(c)); if (me.tall.get(), me.grown.get()) == was { break } } }
        gl.draw(&me.g, |c| me.view(c));
        #[cfg(feature = "probe")]
        crate::log(&format!("{} desen {:?}, {} randuri", tick(), t.elapsed(), me.lines.len()));
    }
    #[cfg(feature = "probe")]
    fn photo(&mut self) {
        // tot ce se poate vedea intr-o poza: un program desfacut si unul ales
        if let Some(n) = (0..self.lines.len()).find(|n| self.snap.gs.get(self.lines[*n].0).is_some_and(|g| g.ps.len() > 2)) { self.act(A::Fold(n)) }
        let me = &*self;
        me.gl.dump(&me.g, &std::env::var("ABUR_POZA").unwrap(), |c| me.view(c));
        unsafe { PostQuitMessage(0) }
    }
    fn find(&self) -> R { r(164., 13., (self.gl.w - 164. - 324.).min(300.), 34.) }
    fn view(&self, c: &Ctx) {
        let w = self.gl.w;
        let act = |a| Act::T(a);
        c.text("Task Manager", r(26., 13., 130., 34.), 15., 650, WHITE, Al::L);
        // cautarea: orice scrii ajunge aici
        let f = self.find();
        let hot = c.hit(f, act(A::Find));
        c.fill(f, 17., rgb(0xffffff, if hot { 0.13 } else { 0.09 }));
        c.icon('\u{E721}', r(f.x + 8., f.y, 20., f.h), 13., FAINT);
        let t = r(f.x + 34., f.y, f.w - 68., f.h);
        c.inside(r(t.x - 1., t.y, t.w + 2., t.h), || {
            let at = |i| t.x + self.g.caret(&self.ed.s, i, 13., 500);
            let (a, b) = self.ed.sel();
            if a != b { c.fill(r(at(a), t.y + 7., at(b) - at(a), 20.), 3., Col { a: 0.42, ..acc() }) }
            if self.ed.s.is_empty() { c.text("Type to search", t, 13., 400, FAINT, Al::L) } else { c.text(&self.ed.s, r(t.x, t.y, 9000., t.h), 13., 500, WHITE, Al::L); c.fill(r(at(self.ed.cur).round(), t.y + 8., 1.5, 18.), 0., acc()) }
        });
        if !self.ed.s.is_empty() { c.ibtn(r(f.x + f.w - 31., f.y + 4., 26., 26.), '\u{E711}', 10., act(A::Wipe), false) }
        for (i, (s, x, n)) in [("Programs", 314., 86.), ("Startup", 222., 76.)].into_iter().enumerate() { c.pill(r(w - x, 14., n, 32.), s, act(A::Page(i as u8)), self.page == i as u8) }
        let zoomed = unsafe { IsZoomed(self.h).as_bool() };
        for (i, (ch, a)) in [('\u{E921}', A::Min), (if zoomed { '\u{E923}' } else { '\u{E922}' }, A::Max), ('\u{E8BB}', A::Close)].into_iter().enumerate() {
            let b = r(w - 124. + i as f32 * 37., 13., 35., 34.);
            if c.hit(b, act(a)) { c.fill(b, 11., if a == A::Close { rgb(0xe5484d, 0.92) } else { rgb(0xffffff, 0.12) }) }
            c.icon(ch, b, 10., WHITE);
        }
        self.v_sums(c);
        if self.page >= pages::CPU { self.v_page(c) } else { self.v_rows(c) }
        self.v_foot(c)
    }
    fn v_rows(&self, c: &Ctx) {
        let act = |a| Act::T(a);
        // capul de tabel
        let l = self.list();
        let xs = |i: usize| l.x + l.w - 112. - 100. * i as f32;
        let end = if self.page == 1 { l.x + l.w } else { xs(3) };
        let heads = [(0u8, "Name", r(l.x, 160., end - l.x - 8., 28.)), (2, "Memory", r(xs(0), 160., 94., 28.)), (4, "I/O", r(xs(1), 160., 94., 28.)), (3, "GPU", r(xs(2), 160., 94., 28.)), (1, "CPU", r(xs(3), 160., 94., 28.))];
        if self.page == 1 { c.text("Starts with Windows", r(l.x + 12., 160., 300., 27.), 12.5, 600, FAINT, Al::L) }
        else { for (b, s, a) in heads {
            let (on, h) = (self.by == b, c.hit(a, act(A::Sort(b))));
            if h { c.fill(a, 9., rgb(0xffffff, 0.08)) }
            let s = if on { format!("{s} {}", if self.down { '↓' } else { '↑' }) } else { s.into() };
            c.text(&s, r(a.x + 12., a.y, a.w - 22., 27.), 12.5, 600, if on || h { WHITE } else { FAINT }, if b == 0 { Al::L } else { Al::R });
        } }
        c.fill(r(l.x + 6., 190., l.w - 12., 1.), 0., rgb(0xffffff, 0.10));
        if self.count() == 0 && self.snap.n > 0 { c.text("Nothing found", l, 14., 500, FAINT, Al::C) }
        c.inside(l, || {
            let sel = self.line_of();
            let n0 = (self.y / RH) as usize;
            for n in n0..self.count().min(n0 + (l.h / RH) as usize + 2) { let a = r(l.x, l.y + n as f32 * RH - self.y, l.w - 12., RH - 2.); if self.page == 1 { self.v_boot(c, n, a) } else { self.v_line(c, n, a, &xs, sel == Some(n)) } }
        });
    }
    fn v_foot(&self, c: &Ctx) {
        let (act, l, w, h) = (|a| Act::T(a), self.list(), self.gl.w, self.gl.h);
        if self.most() > 0. {
            let h = c.hit(r(l.x + l.w - 11., l.y, 14., l.h), act(A::Roll)) || self.grab.is_some();
            c.fill(self.thumb().1, 2.5, rgb(0xffffff, if h { 0.5 } else { 0.25 }));
        }
        // josul ferestrei
        let y = h - 46.;
        let can = self.can();
        let s = self.verb();
        if self.page > 0 {} else if can { c.pill(r(w - 134., y, 116., 32.), s, act(A::End), true) } else { c.fill(r(w - 134., y, 116., 32.), 16., rgb(0xffffff, 0.05)); c.text(s, r(w - 134., y, 116., 31.), 12.5, 600, rgb(0xffffff, 0.38), Al::C) }
        let x = if self.page > 0 { w - 184. } else { w - 308. };
        c.pill(r(x, y, 166., 32.), "Windows Task Manager", act(A::Old), false);
        c.pill(r(x - 124., y, 116., 32.), "Run new task", act(A::New), false);
        let s = if !self.say.is_empty() { self.say.clone() } else if self.page == 1 { format!("{} of {} start with Windows", self.boot.iter().filter(|b| b.on).count(), self.boot.len()) } else if self.page == 0 && self.sel.is_some() && !can { "Windows needs this one, so it stays.".into() } else { format!("{} programs, {} processes", self.snap.gs.len(), self.snap.n) };
        c.text(&s, r(26., y, x - 124. - 36., 31.), 12.5, 500, FAINT, Al::L);
    }
    fn v_sums(&self, c: &Ctx) {
        let (s, f) = (&self.snap.st, &self.snap.live);
        let w = (self.gl.w - 28. - 50.) / 6.;
        // reteaua nu are un "plin": o masuram fata de cel mai mult cat a trecut de curand
        let top = f.hnet.iter().fold(131072f32, |a, b| a.max(*b));
        let net: Vec<f32> = f.hnet.iter().map(|v| v / top).collect();
        let t = [
            ("CPU", format!("{:.0}%", s.cpu * 100.), if s.hot > 0 { format!("{}°C", s.hot) } else { String::new() }, Some(&s.hcpu), s.cpu),
            ("GPU", format!("{:.0}%", s.gpu * 100.), if s.temp > 0 { format!("{}°C", s.temp) } else { String::new() }, Some(&s.hgpu), s.gpu),
            ("RAM", format!("{:.1} GB", s.ram.0), format!("of {:.0}", s.ram.1), None, s.ram.0 / s.ram.1.max(1.)),
            ("VRAM", format!("{:.1} GB", s.vram.0), format!("of {:.0}", s.vram.1), None, s.vram.0 / s.vram.1.max(1.)),
            ("Disk", format!("{:.0}%", f.busy * 100.), rate(f.disk), Some(&f.hdisk), 0.),
            ("Network", rate(f.down + f.up), String::new(), Some(&net), 0.),
        ];
        for (i, (n, v, sub, h, f)) in t.iter().enumerate() {
            let b = r(14. + i as f32 * (w + 10.), 58., w, 92.);
            // fiecare se deschide cu toate amanuntele lui
            let p = [pages::CPU, pages::GPU, pages::RAM, pages::GPU, pages::DISK, pages::NET][i];
            let hot = c.hit(b, Act::T(A::Page(p)));
            c.fill(b, 15., rgb(0xffffff, if self.page == p { 0.17 } else if hot { 0.12 } else { 0.07 }));
            if self.page == p { c.line(b.inset(0.75), 14.25, 1.5, Col { a: 0.75, ..acc() }) }
            c.text(n, r(b.x + 12., b.y + 8., 60., 18.), 12., 600, SOFT, Al::L);
            c.text(sub, r(b.x + w - 82., b.y + 8., 70., 18.), 12., 500, SOFT, Al::R);
            c.text(v, r(b.x + 12., b.y + 27., w - 16., 28.), 18., 600, WHITE, Al::L);
            match h { Some(h) => c.spark(h, r(b.x + 12., b.y + 62., w - 24., 20.), acc()), None => c.bar(r(b.x + 12., b.y + 72., w - 24., 5.), *f, acc()) }
        }
    }
    fn v_boot(&self, c: &Ctx, n: usize, a: R) {
        let (l, b) = (self.list(), &self.boot[self.rows[n]]);
        let y = a.y.max(l.y);
        if c.hit(r(a.x, y, a.w, (a.y + a.h).min(l.y + l.h) - y), Act::T(A::Boot(n))) { c.fill(a, 10., rgb(0xffffff, 0.08)) }
        match self.pics.get(&b.path) { Some(p) => c.sprite(p, r(a.x + 12., a.y + 6., 20., 20.), 1., if b.on { 0.999 } else { 0.5 }), None => c.icon('\u{ECAA}', r(a.x + 12., a.y + 6., 20., 20.), 15., FAINT) }
        let t = r(a.x + a.w - 50., a.y + 6., 36., 20.);
        c.fill(t, 10., if b.on { acc() } else { rgb(0xffffff, 0.18) });
        c.fill(r(if b.on { t.x + 19. } else { t.x + 3. }, t.y + 3., 14., 14.), 7., if b.on { rgb(0x101218, 1.) } else { WHITE });
        let nw = self.g.measure(&b.name, 13., 550).min(a.w - 210.);
        c.text(&b.name, r(a.x + 42., a.y, nw + 2., a.h - 1.), 13., 550, if b.on { WHITE } else { FAINT }, Al::L);
        if b.all { c.text("All users", r(a.x + 42. + nw + 10., a.y, 80., a.h - 1.), 12., 500, FAINT, Al::L) }
    }
    fn v_line(&self, c: &Ctx, n: usize, a: R, xs: &dyn Fn(usize) -> f32, sel: bool) {
        let (l, (i, j)) = (self.list(), self.lines[n]);
        if let (HEAD, Some(p)) = (i, j) {
            let k = self.lines.iter().filter(|x| x.1.is_none() && self.snap.gs[x.0].part == p).count();
            c.text(&format!("{}  {k}", PARTS[p]), r(a.x + 12., a.y + 3., 300., a.h - 3.), 13., 650, SOFT, Al::L);
            return;
        }
        let g = &self.snap.gs[i];
        // randul taiat la margine nu prinde clicuri peste capul de tabel
        let seen = |b: R| { let y = b.y.max(l.y); r(b.x, y, b.w, (b.y + b.h).min(l.y + l.h) - y) };
        let h = c.hit(seen(a), Act::T(A::Row(n)));
        if sel { c.fill(a, 10., rgb(0xffffff, 0.17)) } else if h { c.fill(a, 10., rgb(0xffffff, 0.08)) }
        let (name, cpu, gpu, io, mem, hung) = match j { None => (&g.name, g.cpu, g.gpu, g.io, g.mem, g.hung), Some(j) => { let p = &g.ps[j]; (&p.image, p.cpu, p.gpu, p.io, p.mem, p.hung) } };
        let xc = xs(3);
        // cu cat ia mai mult, cu atat se vede mai tare
        for (i, v, s, dim) in [
            (3, cpu * 1.5, format!("{:.1}%", cpu * 100.), cpu < 0.0005), (2, gpu.unwrap_or(0.) * 1.5, gpu.map_or("–".into(), |g| format!("{:.1}%", g * 100.)), gpu.unwrap_or(0.) < 0.0005),
            (1, io / 1e8, rate(io), io < 512.), (0, mem as f32 / 1073741824. / self.snap.st.ram.1.max(1.) * 2.5, size(mem), false),
        ] {
            if v > 0.01 { c.fill(r(xs(i), a.y + 2., 94., a.h - 4.), 8., Col { a: v.min(0.42), ..acc() }) }
            c.text(&s, r(xs(i), a.y, 84., a.h - 1.), 13., 500, if dim { FAINT } else { WHITE }, Al::R);
        }
        let mut x = a.x + 30.;
        if j.is_none() {
            if g.ps.len() > 1 {
                let b = r(a.x + 4., a.y + 4., 24., 24.);
                if c.hit(seen(b), Act::T(A::Fold(n))) { c.fill(b, 8., rgb(0xffffff, 0.14)) }
                c.icon(if self.open.contains(&g.key) { '\u{E70D}' } else { '\u{E76C}' }, b, 9., SOFT);
            }
            match self.pics.get(&g.path) { Some(p) => c.sprite(p, r(x, a.y + 6., 20., 20.), 1., 0.999), None => c.icon('\u{ECAA}', r(x, a.y + 6., 20., 20.), 15., FAINT) }
            x += 30.;
        } else { x += 30. }
        let more = if hung { "Not responding".into() } else { match j { Some(j) => format!("PID {}", g.ps[j].pid), None if g.ps.len() > 1 => g.ps.len().to_string(), None => String::new() } };
        let mw = if more.is_empty() { 0. } else { self.g.measure(&more, 12., 500) + 12. };
        let nw = self.g.measure(name, 13., 550).min(xc - x - mw - 12.);
        c.text(name, r(x, a.y, nw + 2., a.h - 1.), 13., 550, if j.is_some() { SOFT } else { WHITE }, Al::L);
        c.text(&more, r(x + nw + 10., a.y, mw, a.h - 1.), 12., 500, if hung { RED } else { FAINT }, Al::L);
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::app::tick;
    #[test] fn sees_itself() {
        let v = read(&mut vec![]);
        let me = v.iter().find(|p| p.pid == std::process::id()).unwrap();
        assert!(v.len() > 20 && me.mem > 100_000 && me.born > 0 && me.image.ends_with(".exe"));
    }
    #[test] fn counts_cpu() {
        // celelalte teste merg in acelasi proces, deci comparam cu ce spune Windows ca a mancat tot procesul
        let used = || unsafe {
            let (mut a, mut b, mut k, mut u) = Default::default();
            windows::Win32::System::Threading::GetProcessTimes(windows::Win32::System::Threading::GetCurrentProcess(), &mut a, &mut b, &mut k, &mut u).unwrap();
            [k, u].iter().map(|f| (f.dwHighDateTime as u64) << 32 | f.dwLowDateTime as u64).sum::<u64>() as f32 / 1e7
        };
        let mut w = Watch::default();
        w.look(&mut Stats::default());
        let (was, from) = (used(), std::time::Instant::now());
        let t = tick(); let mut k = 0u64; while tick() - t < 400 { k = std::hint::black_box(k + 1) }
        let (gs, _) = w.look(&mut Stats::default());
        let n = std::thread::available_parallelism().unwrap().get() as f32;
        let c = gs.iter().flat_map(|g| &g.ps).find(|p| p.pid == std::process::id()).unwrap().cpu * n;
        let real = (used() - was) / from.elapsed().as_secs_f32();
        assert!(c > 0.5 && (c / real - 1.).abs() < 0.35, "{c} {real}");
    }
    #[test] fn windows_processes_are_apart() {
        let (gs, _) = Watch::default().look(&mut Stats::default());
        let part = |k: &str| gs.iter().find(|g| g.ps[0].image.eq_ignore_ascii_case(k)).map(|g| g.part);
        assert_eq!((part("svchost.exe"), part("csrss.exe")), (Some(2), Some(2)));
        for g in gs.iter().filter(|g| g.part == 0) { println!("app {}", g.name) }
    }
    #[test] fn measures_gpu_per_program() {
        let (mut st, mut w) = (Stats::default(), Watch::default());
        st.sample(false); w.look(&mut st);
        std::thread::sleep(Duration::from_millis(300));
        st.sample(false);
        let (gs, _) = w.look(&mut st);
        if st.has_gpu() { assert!(gs.iter().flat_map(|g| &g.ps).any(|p| p.pid == std::process::id() && p.gpu.is_some())) }
    }
    #[test] fn efficiency_mode_goes_on_and_off() {
        let mut c = std::process::Command::new("ping").args(["-n", "30", "127.0.0.1"]).stdout(std::process::Stdio::null()).spawn().unwrap();
        let v = [slow(c.id(), None), slow(c.id(), Some(true)), slow(c.id(), None), slow(c.id(), Some(false)), slow(c.id(), None)];
        let _ = c.kill();
        assert_eq!(v, [Some(false), Some(true), Some(true), Some(false), Some(false)]);
    }
    #[test] fn stops_only_the_same_one() {
        let mut c = std::process::Command::new("ping").args(["-n", "30", "127.0.0.1"]).stdout(std::process::Stdio::null()).spawn().unwrap();
        let p = read(&mut vec![]).into_iter().find(|p| p.pid == c.id()).unwrap();
        assert!(stop(&Proc { born: p.born + 1, ..p.clone() })); assert!(c.try_wait().unwrap().is_none());
        assert!(stop(&p)); assert_eq!(c.wait().unwrap().code(), Some(1));
    }
}
