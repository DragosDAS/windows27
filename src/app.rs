//! Starea aplicatiei si toate ecranele. Nimic nu se deseneaza fara un motiv.
use crate::edit::{Field, To};
use crate::gfx::*;
use crate::menu::{self, gap, Row};
use crate::{apps, badge, clip, cmd, desks, gear, media, net, opts, opts::S, pages, sound, stats::Stats, sys, sys::Cover, tools, tray, update};
use serde::{Deserialize, Serialize};
use std::cell::RefCell;
use std::collections::{HashMap, HashSet, VecDeque};
use std::path::PathBuf;
use std::rc::Rc;
use std::sync::atomic::{AtomicIsize, AtomicU32, Ordering::*};
use std::sync::{mpsc::Sender, Mutex};
use windows::core::*;
use windows::Win32::Foundation::*;
use windows::Win32::Graphics::Dwm::DwmFlush;
use windows::Win32::Graphics::Gdi::*;
use windows::Win32::System::LibraryLoader::GetModuleHandleW;
use windows::Win32::System::SystemInformation::{GetLocalTime, GetTickCount64};
use windows::Win32::UI::Accessibility::*;
use windows::Win32::UI::Controls::WM_MOUSELEAVE;
use windows::Win32::UI::Input::KeyboardAndMouse::*;
use windows::Win32::UI::Shell::*;
use windows::Win32::UI::WindowsAndMessaging::*;

#[path = "start.rs"]
mod start;
#[path = "clips.rs"]
mod clips;
#[path = "switch.rs"]
mod switch;
#[path = "lift.rs"]
mod lift;
#[path = "hover.rs"]
mod hover;
#[path = "ferry.rs"]
mod ferry;
#[path = "wx.rs"]
mod wx;
#[path = "edge.rs"]
mod edge;
#[path = "tune.rs"]
mod tune;
#[path = "nook.rs"]
mod nook;
#[path = "beam/card.rs"]
mod card;
use edge::*;
pub use tune::hot_now;
use tune::{at_of, bring, of};

#[derive(Clone, Copy, PartialEq, Debug)]
pub enum Act {
    /// fereastra de sarcini
    T(crate::task::A),
    /// captura de ecran
    Q(crate::shot::A),
    Start, Find, Item(usize), Tray, Quick, Clock, Play, Prev, Next, Seek, Tab(u8), Turbo, Clean, Folder, Shot, Res(usize), City, Wx,
    /// pictograma tinuta langa ceas, desktopul virtual, limba tastaturii, bateria, luminozitatea
    Near(usize), Desk(usize), Lang, Batt, Glow,
    Ico(usize), Vol, Mute, Dev(usize), Mic, Bt, Wifi, Mixer, Sets, Month(i8), /** nu deranja, primirea de fisiere, pagina retelei */ Quiet, Recv, Net,
    Pin(usize), Row(usize), Dir(u8), Power(u8), Me, Roll, Win(usize), Shut(usize),
    /// fereastra aleasa sau inchisa din imaginile de deasupra dockului
    Pick(usize), End(usize),
    /// istoricul clipboardului: lipeste, fixeaza, sterge, goleste
    Clip(usize), Keep(usize), Drop(usize), Wipe,
    /// fereastra de fisiere
    F(crate::files::F),
    /// fereastra de setari, si ce apesi in ea
    Setup, S(crate::setup::A),
    /// calculatorul
    C(crate::calc::win::A),
    /// versiunea noua: 0 cauta, 1 instaleaza, 2 ce e nou, 3 mai tarziu, 4 pagina cu toate, 5 inchide cartonasul
    News(u8),
    /// tabul Create
    Vid(crate::grab::A),
    /// cartonasul cu fisiere trimise si primite
    Beam(card::B),
}
pub enum Ui {
    Media(Option<media::Now>), Art(Option<Pix>), Lyrics(String, net::Lyrics), Weather(net::Weather), Place(Option<(String, f64, f64)>),
    Beam(crate::beam::News), Found(std::result::Result<Option<update::New>, ()>), Step(update::Step), New(std::result::Result<(), &'static str>),
    Apps(Vec<apps::App>, Vec<String>), Icons(Vec<(String, Option<Pix>)>), /** al catelea rand de cautari, ce s-a gasit si daca se mai cauta */ Files(u32, Vec<PathBuf>, bool), /** la fel, paginile din browser */ Pages(u32, Vec<crate::pages::Page>), Vid(crate::grab::News), Temp(u64, bool), Tray, Sound(Vec<sound::Dev>), Radio(sound::Radios),
    /** de fixat in dock, de la locul asta: numele si id-ul */ Keep(usize, Vec<(String, String)>), /** s-a schimbat un semn din bara */ Tags, /** cat e gata din ceva */ Runs, /** desktopurile virtuale */ Desks(desks::Desks), /** cat de luminos e monitorul */ Glow(isize, Option<f32>), /** un cuvant despre ce tocmai s-a facut */ Say(char, String), /** s-a copiat ceva */ Clips, /** poza din istoric, micsorata */ Shot(u32, Pix), /** a venit cursul valutelor */ Rates, /** poza contului, din fisierul acela, la marimea aceea */ Face(PathBuf, u32, Option<Pix>),
}
static BOX: Mutex<Vec<Ui>> = Mutex::new(vec![]);
static CTL: AtomicIsize = AtomicIsize::new(0);
pub fn post(u: Ui) {
    BOX.lock().unwrap().push(u);
    unsafe { let _ = PostMessageW(Some(HWND(CTL.load(SeqCst) as _)), A_BOX, WPARAM(0), LPARAM(0)); }
}
pub fn ctl() -> HWND { HWND(CTL.load(SeqCst) as _) }
pub fn tick() -> u64 { unsafe { GetTickCount64() } }

const A_BOX: u32 = WM_APP + 1;
const A_BAR: u32 = WM_APP + 2;
const A_FG: u32 = WM_APP + 4;
const A_MOVE: u32 = WM_APP + 5;
const A_MIN: u32 = WM_APP + 6;
pub const A_KEY: u32 = WM_APP + 7;
const A_LOAD: u32 = WM_APP + 10;
/// click dreapta pe desktop; `l` e locul
pub const A_DESK: u32 = WM_APP + 11;
#[cfg(feature = "probe")]
const A_TEST: u32 = WM_APP + 9;
const DOCK_H: f32 = 52.;
const PW: f32 = 640.;
const PH: f32 = 236.;
const SW_: f32 = 620.;
const SND: f32 = 320.;
const NW: f32 = 392.;
const NH: f32 = 114.;
/// Ce arata cartonasul despre versiunea noua.
#[derive(Clone)]
enum News { None, Ask, Busy(usize), Start, Fail(&'static str), Done }
const ICO: f32 = 40.;
/// culoarea aplicatiei care te cheama
const CALL: Col = rgb(0xffb45c, 1.);
/// dupa cat timp fara muzica pleaca widgetul ei de pe desktop; 0 inseamna ca ramane
fn rest() -> u64 { opts::n(S::Rest) as u64 * 60_000 }

#[derive(Clone, Copy, PartialEq, Debug)]
#[repr(isize)]
enum K { Ctl = 1, Trig, Foot, Dock, Tip, Panel, Search, Clock, Stats, Music, Icons, Sound, Vol, Start, Switch, Pics, Sky, Cal, News, Hover, Wx, Clips, Beam }
const KS: [K; 23] = [K::Ctl, K::Trig, K::Foot, K::Dock, K::Tip, K::Panel, K::Search, K::Clock, K::Stats, K::Music, K::Icons, K::Sound, K::Vol, K::Start, K::Switch, K::Pics, K::Sky, K::Cal, K::News, K::Hover, K::Wx, K::Clips, K::Beam];
#[derive(Clone, Copy)]
#[repr(usize)]
enum T { Minute = 1, Stats, Dwell, Leave, Hide, Media, Check, Trim, Trig, Arm, Foot, Peek, DockHide, Fly, Osd, Blink, Switch, Hold, Gone, Lift, Screen, Out, News, Show, HoverGone, Load, Move, Sharp, Room, Near, Lang, Again, Beam, Rest }

struct Ev { k: K, h: HWND, m: u32, w: usize, l: isize }
thread_local! { static Q: RefCell<VecDeque<Ev>> = const { RefCell::new(VecDeque::new()) } }
fn push(k: K, h: HWND, m: u32, w: usize, l: isize) {
    let first = Q.with_borrow_mut(|q| { q.push_back(Ev { k, h, m, w, l }); q.len() == 1 });
    if first { unsafe { let _ = PostMessageW(Some(HWND(CTL.load(SeqCst) as _)), WM_NULL, WPARAM(0), LPARAM(0)); } }
}

/// Unde e iconita fiecarei ferestre: (fereastra, monitorul, locul pe ecran).
static HOME: Mutex<Vec<(isize, isize, RECT)>> = Mutex::new(vec![]);
/// Iconita ei de pe monitorul pe care sta.
fn home(h: HWND) -> Option<RECT> {
    let m = unsafe { MonitorFromWindow(h, MONITOR_DEFAULTTONEAREST) }.0 as isize;
    let v = HOME.lock().unwrap();
    v.iter().find(|x| x.0 == h.0 as isize && x.1 == m).or_else(|| v.iter().find(|x| x.0 == h.0 as isize)).map(|x| x.2)
}
fn mid(r: RECT) -> POINT { POINT { x: (r.left + r.right) / 2, y: (r.top + r.bottom) / 2 } }
fn under(h: HWND) -> bool { let mut w = RECT::default(); unsafe { GetWindowRect(h, &mut w).is_ok() && PtInRect(&w, sys::cursor()).as_bool() } }
static SHELL: AtomicU32 = AtomicU32::new(0);
static ASK: AtomicIsize = AtomicIsize::new(0);
/// Windows intreaba "unde se duce fereastra asta cand o minimizez?". Raspundem cu iconita ei din dock.
unsafe fn homing(l: LPARAM) -> bool {
    let i = &mut *(l.0 as *mut SHELLHOOKINFO);
    let Some(rc) = home(i.hwnd) else { return false };
    // in ciuda documentatiei, dreptunghiul e pe numere de 16 biti: stanga, sus, dreapta, jos
    *(&mut i.rc as *mut RECT as *mut [i16; 4]) = [rc.left as i16, rc.top as i16, rc.right as i16, rc.bottom as i16];
    #[cfg(feature = "probe")]
    crate::log(&format!("minimizare {:?} -> {},{}", i.hwnd.0, rc.left, rc.top));
    true
}
/// Orice minimizare sau redeschidere asteapta raspunsul de mai sus. Are firul lui, ca o fereastra sa nu stea
/// niciodata dupa desenele noastre; restul vestilor despre ferestre merg la firul principal.
fn shell() {
    let _ = std::thread::Builder::new().stack_size(128 * 1024).spawn(|| unsafe {
        let Ok(me) = GetModuleHandleW(None) else { return };
        RegisterClassW(&WNDCLASSW { lpfnWndProc: Some(answer), hInstance: me.into(), lpszClassName: w!("AburShell"), ..Default::default() });
        last_word();
        let mut m = MSG::default();
        while GetMessageW(&mut m, None, 0, 0).as_bool() { if m.message == WM_APP { last_word() } DispatchMessageW(&m); }
    });
}
/// Windows intreaba pe rand toate ferestrele inscrise si tine ultimul raspuns. Ocupam locurile libere
/// pana ajungem la coada, dupa Explorer, si pastram doar ultima fereastra.
unsafe fn last_word() {
    let out = |h: HWND| { let _ = DeregisterShellHookWindow(h); let _ = DestroyWindow(h); };
    let old = ASK.swap(0, SeqCst);
    let mut v: Vec<HWND> = (0..24).filter_map(|_| CreateWindowExW(WS_EX_TOOLWINDOW, w!("AburShell"), None, WS_POPUP, 0, 0, 0, 0, None, None, None, None).ok()).collect();
    for h in &v { let _ = RegisterShellHookWindow(*h); }
    if let Some(h) = v.pop() { ASK.store(h.0 as isize, SeqCst) }
    for h in v { out(h) }
    if old != 0 { out(HWND(old as _)) }
}
unsafe extern "system" fn answer(h: HWND, m: u32, w: WPARAM, l: LPARAM) -> LRESULT {
    if m >= 0xC000 && m == SHELL.load(Relaxed) {
        if w.0 == HSHELL_GETMINRECT as usize { return LRESULT((l.0 != 0 && homing(l)) as isize) }
        if h.0 as isize == ASK.load(Relaxed) { let _ = PostMessageW(Some(HWND(CTL.load(SeqCst) as _)), m, w, l); }
    }
    DefWindowProcW(h, m, w, l)
}
unsafe extern "system" fn proc(h: HWND, m: u32, w: WPARAM, l: LPARAM) -> LRESULT {
    let id = GetWindowLongPtrW(h, GWLP_USERDATA);
    let Some(&k) = KS.iter().find(|k| **k as isize == id) else { return DefWindowProcW(h, m, w, l) };
    match m {
        WM_ERASEBKGND => return LRESULT(1),
        // BeginPaint, nu ValidateRect: altfel Windows cere desenul la nesfarsit pentru marginile invizibile
        WM_PAINT => { let mut p = PAINTSTRUCT::default(); BeginPaint(h, &mut p); let _ = EndPaint(h, &p); return LRESULT(0) }
        WM_MOUSEACTIVATE if !matches!(k, K::Search | K::Start | K::Clips) => return LRESULT(MA_NOACTIVATE as isize),
        WM_SETCURSOR if matches!(k, K::Search | K::Start | K::Clips) && over_field(h) => { SetCursor(LoadCursorW(None, IDC_IBEAM).ok()); return LRESULT(1) }
        WM_SETCURSOR => { SetCursor(LoadCursorW(None, IDC_ARROW).ok()); return LRESULT(1) }
        WM_CLOSE if k != K::Ctl => { if matches!(k, K::Search | K::Start | K::Clips) { push(k, h, m, 0, 0) } return LRESULT(0) }
        WM_SETTINGCHANGE => { if k == K::Ctl { push(k, h, m, w.0, 0) } return LRESULT(0) }
        WM_ENDSESSION => if w.0 != 0 { sys::restore() },
        WM_MOUSEMOVE => {
            let mut t = TRACKMOUSEEVENT { cbSize: size_of::<TRACKMOUSEEVENT>() as u32, dwFlags: TME_LEAVE, hwndTrack: h, dwHoverTime: 0 };
            let _ = TrackMouseEvent(&mut t);
            push(k, h, m, w.0, l.0);
        }
        // mesajul lor e bun doar acum, iar inainte de somn trebuie sa si terminam
        WM_POWERBROADCAST if k == K::Ctl && crate::rest::power(w.0 as u32, l.0) => return LRESULT(1),
        WM_INPUT if k == K::Ctl => crate::rest::stirred(),
        WM_COPYDATA if k == K::Ctl && crate::beam::offered(l.0) => return LRESULT(1),
        WM_TIMER => { let _ = KillTimer(Some(h), w.0); push(k, h, m, w.0, l.0); return LRESULT(0) }
        // starea tastelor de langa se citeste acum, nu cand ajungem la mesaj
        WM_CHAR | WM_KEYDOWN => {
            let d = |v: VIRTUAL_KEY| (GetKeyState(v.0 as i32) < 0) as isize;
            // al treilea semn: tasta e tinuta apasata
            push(k, h, m, w.0, (d(VK_CONTROL) & !d(VK_MENU)) | d(VK_SHIFT) << 1 | (l.0 >> 30 & 1) << 2);
        }
        WM_MOUSELEAVE | WM_LBUTTONDOWN | WM_LBUTTONUP | WM_RBUTTONUP | WM_MBUTTONUP | WM_MOUSEWHEEL | WM_HOTKEY | WM_ACTIVATE
        | WM_CAPTURECHANGED | WM_EXITSIZEMOVE | WM_DISPLAYCHANGE | WM_DPICHANGED | WM_TIMECHANGE | WM_POWERBROADCAST | WM_CLOSE | A_BOX | A_BAR | A_FG | A_MOVE | A_MIN | A_KEY | A_DESK => {
            push(k, h, m, w.0, l.0);
            if m == WM_CLOSE { return LRESULT(0) }
        }
        #[cfg(feature = "probe")]
        A_TEST => push(k, h, m, w.0, l.0),
        _ if m >= 0xC000 => push(k, h, m, w.0, l.0),
        _ => {}
    }
    DefWindowProcW(h, m, w, l)
}
/// E mouse-ul peste randul in care se scrie?
unsafe fn over_field(h: HWND) -> bool {
    let (mut w, p, s) = (RECT::default(), sys::cursor(), windows::Win32::UI::HiDpi::GetDpiForWindow(h) as f32 / 96.);
    let _ = GetWindowRect(h, &mut w);
    p.x >= w.left + (FX * s) as i32 - 8 && p.y < w.top + (60. * s) as i32
}
unsafe extern "system" fn hook(_: HWINEVENTHOOK, ev: u32, h: HWND, obj: i32, _: i32, _: u32, _: u32) {
    if obj != 0 { return }
    match ev {
        EVENT_SYSTEM_FOREGROUND => push(K::Ctl, h, A_FG, 0, 0),
        EVENT_SYSTEM_MINIMIZESTART | EVENT_SYSTEM_MINIMIZEEND => push(K::Ctl, h, A_MIN, (ev == EVENT_SYSTEM_MINIMIZESTART) as usize, 0),
        EVENT_SYSTEM_MOVESIZEEND => push(K::Ctl, h, A_MOVE, 0, 0),
        // fereastra activa s-a mutat: ne trezim doar cand trece in sau din maximizat ori pe tot ecranul
        _ => {
            let top = GetForegroundWindow();
            // pe desktopul ascuns al probelor nimic nu e in fata
            if h != top && !(cfg!(feature = "probe") && top.is_invalid()) { return }
            let now = 1 + sys::reach(h) as isize;
            if ZOOM.swap(now, SeqCst) != now { push(K::Ctl, h, A_MOVE, 0, 0) }
        }
    }
}
static ZOOM: AtomicIsize = AtomicIsize::new(0);
fn window(k: K, ex: WINDOW_EX_STYLE) -> Result<HWND> {
    unsafe {
        let h = CreateWindowExW(ex | WS_EX_TOOLWINDOW, w!("Abur"), w!("Abur"), WS_POPUP, 0, 0, 1, 1, None, None, Some(GetModuleHandleW(None)?.into()), None)?;
        SetWindowLongPtrW(h, GWLP_USERDATA, k as isize);
        Ok(h)
    }
}

/// `z`: la ce marime a widgetului, in procente, a fost asezat acolo.
#[derive(Serialize, Deserialize, Clone, Default)]
struct Spot { x: i32, y: i32, on: bool, #[serde(default)] z: i32 }
#[derive(Serialize, Deserialize, Clone, Default)]
struct Pin { name: String, id: String }
#[derive(Serialize, Deserialize, Clone, Default)]
#[serde(default)]
struct Cfg { pins: Option<Vec<Pin>>, start: Option<Vec<Pin>>, order: Vec<String>, city: String, lat: f64, lon: f64, spots: HashMap<String, Spot>, turbo: Option<String>, keep: bool, stay: bool, glass: u8, /** folderele deschise de alte programe raman in Explorer */ explorer: bool, /** nu intreba singur de versiuni noi */ alone: bool, /** versiunea amanata si pana cand */ later: Option<(String, u64)>, /** cea pe care tocmai am pus-o */ tried: Option<String>, /** pictogramele trase langa ceas */ tray: Vec<String> }
impl Cfg {
    fn file() -> PathBuf {
        #[cfg(feature = "probe")]
        if let Some(p) = std::env::var_os("ABUR_CFG") { return p.into() }
        sys::here().join("abur.json")
    }
    /// Scurtaturile trase pe dock care nu duc la o aplicatie stiuta de Windows.
    fn links() -> PathBuf { Self::file().with_file_name("shortcuts") }
    fn load() -> Cfg { std::fs::read(Self::file()).ok().and_then(|b| serde_json::from_slice(&b).ok()).unwrap_or_default() }
    fn save(&self) { if let Ok(s) = serde_json::to_vec_pretty(self) { let _ = std::fs::write(Self::file(), s); } }
}
/// Orasul ales pentru vreme, pentru fereastra de setari.
pub fn city() -> String { Cfg::load().city }
#[derive(Clone, PartialEq)]
struct Item { name: String, key: String, wins: Vec<HWND>, pinned: bool }
/// Iconita pe care o tragi, pe lungul dockului: `grab` e distanta de la marginea ei la mouse.
struct Drag { i: usize, x0: f32, grab: f32, x: f32, on: bool }
/// Miscarea unei iconite: loc, aparitie, apasare, saltul la pornire, liniuta de jos, lumina de sub mouse.
#[derive(Clone, Default)]
struct Mv { x: f32, s: f32, p: f32, pv: f32, hop: f32, hv: f32, bar: f32, lit: f32, /** cat se vede ca te cheama */ call: f32, /** semnul de pe colt, cat e de mare si cat de repede creste */ tag: Option<Rc<Pix>>, ts: f32, tv: f32, /** cat e gata, cat se vede bara si cum merge */ run: f32, rk: f32, how: badge::How }
/// Se apropie lin de tinta; spune daca mai are drum.
fn ease(v: &mut f32, to: f32, k: f32, eps: f32) -> bool { if (*v - to).abs() < eps { *v = to; false } else { *v += (to - *v) * k; true } }
/// Arc amortizat, cu pasi mici ca sa fie la fel la orice frecventa a ecranului.
fn spring(v: &mut f32, vel: &mut f32, to: f32, k: f32, c: f32, dt: f32, eps: f32) -> bool {
    if (*v - to).abs() < eps && vel.abs() < eps * 20. { *v = to; *vel = 0.; return false }
    for _ in 0..4 { let d = dt / 4.; *vel += (-k * (*v - to) - c * *vel) * d; *v += *vel * d }
    true
}
enum Res { /** cum se vede, cum se copiaza */ Calc(String, String), App(usize), File(PathBuf), /** o comanda din `cmd` */ Cmd(usize), /** setarile noastre */ Set, /** o pagina din `pages` */ Page(usize), Web }
/// Sub ce nume tinem o iconita ceruta la alta marime decat cea din dock.
fn sized(key: &str, dip: u8) -> String { if dip == 32 { key.into() } else { format!("{dip}\u{1}{key}") } }
/// Inapoi din `sized`: marimea si cheia. Cele mari din dock au marimea lor, aici 0.
fn plain(k: &str) -> (u8, &str) { if k.starts_with(tune::BIG) { return (0, k) } k.split_once('\u{1}').and_then(|(d, k)| Some((d.parse().ok()?, k))).unwrap_or((32, k)) }

const DESK: [K; 3] = [K::Clock, K::Stats, K::Music];

/// `cur`: monitorul al carui dock e sub mouse; `pop`: cel pe care se deschid meniul Start, cautarea si panourile de
/// deasupra dockului; `top`: cel cu panoul de sus.
struct App {
    g: Gfx, cfg: Cfg, ctl: HWND, bays: Vec<Bay>, cur: usize, pop: usize, top: usize, dw: f32, loc: HWINEVENTHOOK,
    tip: Glass, panel: Glass, search: Glass, clock: Glass, stats: Glass, music: Glass, icons_w: Glass, sound_w: Glass, vol_w: Glass, start: Glass, switch_w: Glass, hover_w: Glass, cal: Glass, wx: Glass, clips_w: Glass, month: i32, out: [bool; 3], pics: HWND, sheet: HWND, air: HWND, lift: Option<lift::Lift>,
    menu: start::Menu, sw: switch::Switch, hov: hover::Hover, clips: clips::Clips, load: Option<ferry::Load>, /** locul pe care i-l facem scurtaturii trase peste dock */ slot: Option<usize>, host: K, listed: u64,
    /// ferestrele care te cheama si pe care nu le-ai deschis inca
    calls: HashSet<isize>,
    /// semnele puse de aplicatii (mesaje necitite), dupa cheia iconitei; cel mai nou la coada
    tags: Vec<(String, Rc<Pix>)>,
    /// cat e gata din ce fac aplicatiile, dupa cheia iconitei; si cheia fiecarei ferestre care a spus ceva
    runs: Vec<(String, f32, badge::How)>, run_of: HashMap<isize, String>,
    /// pictogramele tinute langa ceas, cat loc ocupa acum, cea trasa si locul in care ar cadea
    near: Vec<(String, tray::Shown)>, near_w: f32, near_wait: bool, near_more: bool, haul: Option<nook::Haul>, gap: Option<usize>, stay: Option<nook::Stay>,
    batt: Option<gear::Batt>, langs: Vec<gear::Lang>, lang: isize, desks: desks::Desks, /** luminozitatea fiecarui monitor care o stie */ glow: HashMap<isize, f32>,
    /// comanda care mai asteapta un Enter si de cand; se mai cauta pe discuri; ce scrie in indicator in loc de volum
    armed: Option<(usize, u64)>, far: bool, say: Option<(char, String)>,
    fly: Option<K>, away: u8, ico: Vec<tray::Shown>, last: (usize, u64), end: Option<sound::End>, mic: Option<sound::End>, devs: Vec<sound::Dev>, radio: sound::Radios, lvl: (f32, bool, bool),
    apps: Vec<apps::App>, items: Vec<Item>, mv: Vec<Mv>, gone: Vec<(Item, Mv)>, tw: f32, moving: bool, dirty: bool, then: std::time::Instant, press: Option<usize>, drag: Option<Drag>, icons: HashMap<String, Option<Pix>>, asked: HashSet<String>, /** fara raspuns, de cate ori */ lost: HashMap<String, u8>,
    now: Option<media::Now>, art: Option<Pix>, lyr: net::Lyrics, lyr_for: String, tx: Sender<media::Cmd>,
    st: Stats, sky: Option<net::Weather>, mins: u32,
    tab: u8, open: bool, active: HWND, down: Option<(K, Act)>,
    q: Field, off: f32, lit: bool, idle: u8, pull: bool, clicks: (u64, f32, u8), sel: usize, res: Vec<Res>, files: Vec<PathBuf>, pages: Vec<pages::Page>, /** fisierele ale caror iconite le tinem acum */ faces: Vec<String>, city: bool, city_msg: &'static str,
    vid: crate::grab::Grab, temp: Option<u64>, sure: bool, temp_msg: String,
    m_shell: u32, m_tb: u32, quit: bool, /** pleaca in locul altei versiuni */ swap: bool,
    beam: card::Beam, news: News, news_w: Option<Glass>, found: Option<update::New>, asking: bool, asked_ok: Option<bool>, looked: u64, hot: &'static str,
    /// cand s-a auzit ultima data ceva
    quiet: u64,
    /// latura pe care e asezat acum, cat se vede din fiecare buton al lui, cate puncte au iconitele
    side: Side, bits: Bits, dpx: i32,
    /// panoul ascuns vine de jos; dockul pleaca de pe latura lui, spre asta
    low: bool, away_to: Option<Side>,
    /// ai cerut versiunea noua din setari: cum aflam de ea, o si instalam
    eager: bool, /** widgeturi in drum spre alt loc: de unde, pana unde si de cand */ glide: Vec<(K, [i32; 4], std::time::Instant)>, /** widgetul cu cifre, in drum spre alta inaltime */ tall: Option<(f32, f32)>,
}

pub fn run() -> Result<()> {
    unsafe {
        sys::dark_menus();
        // pornit odata cu Windows, ecranul poate veni putin mai tarziu
        while sys::monitors().is_empty() { std::thread::sleep(std::time::Duration::from_millis(500)) }
        opts::load();
        let cfg = Cfg::load();
        bring(&cfg);
        let g = Gfx::new()?;
        crate::mem("gfx");
        let wc = WNDCLASSW { lpfnWndProc: Some(proc), hInstance: GetModuleHandleW(None)?.into(), lpszClassName: w!("Abur"), ..Default::default() };
        RegisterClassW(&wc);
        let ctl = window(K::Ctl, WINDOW_EX_STYLE(0))?;
        CTL.store(ctl.0 as isize, SeqCst);
        let (_, s) = sys::primary();
        let na = WS_EX_NOACTIVATE | WS_EX_NOREDIRECTIONBITMAP;
        let mk = |k, ex, w, h, rad| window(k, ex).and_then(|x| Glass::new(&g, x, w, h, s, rad));
        let tip = mk(K::Tip, na | WS_EX_TOPMOST | WS_EX_TRANSPARENT | WS_EX_LAYERED, 80., 28., 9.)?;
        let mut panel = mk(K::Panel, na | WS_EX_TOPMOST, PW, PH, 24.)?;
        panel.pad = 10.;
        let search = mk(K::Search, WS_EX_NOREDIRECTIONBITMAP | WS_EX_TOPMOST, SW_, 60., 20.)?;
        let mut clock = mk(K::Clock, na, 290., 124., 24.)?;
        let mut stats = mk(K::Stats, na, 290., 172., 24.)?;
        let mut music = mk(K::Music, na, 290., 148., 24.)?;
        for g in [&mut clock, &mut stats, &mut music] { g.veil = 0.42 }
        let icons_w = mk(K::Icons, na | WS_EX_TOPMOST, 220., 60., 18.)?;
        let sound_w = mk(K::Sound, na | WS_EX_TOPMOST, SND, 200., 20.)?;
        let vol_w = mk(K::Vol, na | WS_EX_TOPMOST | WS_EX_TRANSPARENT | WS_EX_LAYERED, 236., 46., 16.)?;
        let cal = mk(K::Cal, na | WS_EX_TOPMOST, 280., 278., 20.)?;
        let wx = mk(K::Wx, na | WS_EX_TOPMOST, 8., 8., 22.)?;
        let start = mk(K::Start, WS_EX_NOREDIRECTIONBITMAP | WS_EX_TOPMOST, 8., 8., 22.)?;
        let clips_w = mk(K::Clips, WS_EX_NOREDIRECTIONBITMAP | WS_EX_TOPMOST, 8., 8., 20.)?;
        let mut switch_w = mk(K::Switch, na | WS_EX_TOPMOST, 8., 8., 24.)?;
        switch_w.veil = 0.62;
        let mut hover_w = mk(K::Hover, na | WS_EX_TOPMOST, 8., 8., 18.)?;
        hover_w.veil = 0.62;
        // fara asta Windows nu lasa fisierele sa fie trase peste ferestrele noastre
        windows::Win32::System::Ole::OleInitialize(None)?;
        ferry::open(hover_w.hwnd, K::Hover);
        crate::mem("ferestre");
        let mut a = App {
            g, cfg, ctl, bays: vec![], cur: 0, pop: 0, top: 0, dw: 400., loc: HWINEVENTHOOK::default(), tip, panel, search, clock, stats, music, icons_w, sound_w, vol_w, start, switch_w, hover_w, cal, wx, clips_w, month: 0, out: [false; 3], pics: window(K::Pics, na | WS_EX_TOPMOST | WS_EX_TRANSPARENT | WS_EX_LAYERED)?, sheet: window(K::Pics, na | WS_EX_TOPMOST | WS_EX_TRANSPARENT | WS_EX_LAYERED)?, air: window(K::Sky, na | WS_EX_TOPMOST | WS_EX_TRANSPARENT | WS_EX_LAYERED)?, lift: None,
            menu: Default::default(), sw: Default::default(), hov: Default::default(), clips: Default::default(), load: None, slot: None, host: K::Search, listed: 0, calls: HashSet::new(), tags: vec![],
            runs: vec![], run_of: HashMap::new(), near: vec![], near_w: 0., near_wait: false, near_more: false, haul: None, gap: None, stay: None, batt: None, langs: vec![], lang: 0, desks: Default::default(), glow: HashMap::new(), armed: None, far: false, say: None,
            fly: None, away: 0, ico: vec![], last: (0, 0), end: None, mic: None, devs: vec![], radio: Default::default(), lvl: (0., false, false),
            apps: vec![], items: vec![], mv: vec![], gone: vec![], tw: 400., moving: false, dirty: false, then: std::time::Instant::now(), press: None, drag: None, icons: HashMap::new(), asked: HashSet::new(), lost: HashMap::new(),
            now: None, art: None, lyr: vec![], lyr_for: String::new(), tx: media::start(),
            st: Stats::default(), sky: None, mins: 0,
            tab: 0, open: false, active: HWND::default(), down: None,
            q: Field::default(), off: 0., lit: true, idle: 0, pull: false, clicks: (0, 0., 0), sel: 0, res: vec![], files: vec![], pages: vec![], faces: vec![], city: false, city_msg: "",
            vid: Default::default(), temp: None, sure: false, temp_msg: String::new(),
            m_shell: RegisterWindowMessageW(w!("SHELLHOOK")), m_tb: RegisterWindowMessageW(w!("TaskbarCreated")), quit: false, swap: false, hot: "", quiet: tick(),
            beam: card::Beam::default(), news: News::None, news_w: None, found: None, asking: false, asked_ok: None, looked: 0,
            side: Side::now(), bits: [0.; 8], dpx: 0, low: false, away_to: None, eager: false, glide: vec![], tall: None,
        };
        if let Some(t) = a.cfg.turbo.take() { if let Ok(g) = GUID::try_from(t.as_str()) { sys::power_set(&g) } a.cfg.save() }
        SHELL.store(a.m_shell, SeqCst);
        a.begin();
        let mut m = MSG::default();
        while !a.quit {
            // cat se misca ceva desenam in ritmul ecranului; in rest dormim pana vine un mesaj
            if a.moving || a.menu.live || a.hov.live || a.clips.live || !a.glide.is_empty() {
                if !PeekMessageW(&mut m, None, 0, 0, PM_REMOVE).as_bool() { a.frame(); let _ = DwmFlush(); continue }
            } else if !GetMessageW(&mut m, None, 0, 0).as_bool() { break }
            if m.message == WM_QUIT { break }
            let _ = TranslateMessage(&m);
            #[cfg(feature = "probe")]
            {
                thread_local! { static C: RefCell<HashMap<(isize, u32, usize), u32>> = RefCell::new(HashMap::new()) }
                C.with_borrow_mut(|c| { *c.entry((GetWindowLongPtrW(m.hwnd, GWLP_USERDATA), m.message, m.wParam.0)).or_default() += 1; if c.values().sum::<u32>() % 3000 == 0 { let mut v: Vec<_> = c.iter().map(|x| (*x.1, *x.0)).collect(); v.sort(); v.reverse(); crate::log(&format!("MSG {:?}", &v[..v.len().min(6)])); } });
            }
            DispatchMessageW(&m);
            while let Some(e) = Q.with_borrow_mut(|q| q.pop_front()) { a.on(e) }
        }
        a.end();
        Ok(())
    }
}

fn timer(h: HWND, t: T, ms: u32) { unsafe { SetTimer(Some(h), t as usize, ms.max(10), None); } }
fn stop(h: HWND, t: T) { unsafe { let _ = KillTimer(Some(h), t as usize); } }
fn hm() -> String { let t = unsafe { GetLocalTime() }; let (a, b) = opts::clock(t.wHour, t.wMinute); if b.is_empty() { a } else { format!("{a} {b}") } }
const DAYS: [&str; 7] = ["Sunday", "Monday", "Tuesday", "Wednesday", "Thursday", "Friday", "Saturday"];
const MON: [&str; 12] = ["January", "February", "March", "April", "May", "June", "July", "August", "September", "October", "November", "December"];
/// unde incepe textul in cautare
const FX: f32 = 60.;
const VX: f32 = 62.;
const VW: f32 = 188.;
fn vol_at(x: f32) -> f32 { ((x - VX) / VW).clamp(0., 1.) }
#[cfg(feature = "probe")]
static MUTE: std::sync::atomic::AtomicBool = std::sync::atomic::AtomicBool::new(false);
/// Se vede desktopul, deci si widgeturile?
fn desk(c: Cover) -> bool { matches!(c, Cover::None | Cover::Touch) }
/// Luna de peste `by` luni: (an, luna, in ce zi a saptamanii incepe, cate zile are). Luni e 0.
fn month(y: i32, m: i32, by: i32) -> (i32, i32, i32, i32) {
    let n = y * 12 + m - 1 + by;
    let (y, m) = (n.div_euclid(12), n.rem_euclid(12) + 1);
    let leap = y % 4 == 0 && (y % 100 != 0 || y % 400 == 0);
    let z = if m < 3 { y - 1 } else { y };
    let first = (z + z / 4 - z / 100 + z / 400 + [0, 3, 2, 5, 0, 3, 5, 1, 4, 6, 2, 4][m as usize - 1]) % 7;
    (y, m, first, match m { 2 => 28 + leap as i32, 4 | 6 | 9 | 11 => 30, _ => 31 })
}
fn mmss(ms: i64) -> String { format!("{}:{:02}", ms / 60000, ms / 1000 % 60) }

impl App {
    unsafe fn begin(&mut self) {
        let _ = sys::me(&["--guard".into(), std::process::id().to_string()]).spawn();
        sys::bin_ours(opts::on(S::Bin));
        shell();
        sys::taskbar_keep();
        SetWinEventHook(EVENT_SYSTEM_FOREGROUND, EVENT_SYSTEM_FOREGROUND, None, Some(hook), 0, 0, WINEVENT_OUTOFCONTEXT | WINEVENT_SKIPOWNPROCESS);
        self.hot_keys();
        crate::mem(self.hot);
        std::thread::spawn(|| post(Ui::Apps(apps::ask_list(), apps::pinned())));
        SetWinEventHook(EVENT_SYSTEM_MOVESIZEEND, EVENT_SYSTEM_MOVESIZEEND, None, Some(hook), 0, 0, WINEVENT_OUTOFCONTEXT | WINEVENT_SKIPOWNPROCESS);
        SetWinEventHook(EVENT_SYSTEM_MINIMIZESTART, EVENT_SYSTEM_MINIMIZEEND, None, Some(hook), 0, 0, WINEVENT_OUTOFCONTEXT | WINEVENT_SKIPOWNPROCESS);
        sys::appbar(self.ctl, A_BAR, true);
        tray::keep(&self.cfg.tray);
        std::thread::spawn(crate::text::follow);
        self.layout();
        self.gear_up();
        self.desks_on();
        self.blur();
        self.follow(GetForegroundWindow());
        crate::mem("desen widgeturi");
        self.minute();
        self.refresh();
        crate::mem("dock");
        self.recheck();
        self.stat_tick(); self.media_tick();
        crate::mem("gata");
        tray::start();
        crate::keys::start();
        clip::sync();
        if opts::on(S::Beam) { crate::beam::set(true) }
        crate::rest::start(self.ctl, T::Rest as usize);
        timer(self.ctl, T::Trim, 5_000);
    }
    fn end(&mut self) {
        crate::rest::end();
        tray::close();
        self.turbo(false);
        for i in 1..5 { unsafe { let _ = UnregisterHotKey(Some(self.ctl), i); } }
        let swap = self.swap;
        // daca Explorer e blocat nu inghetam odata cu el: iesim, iar paznicul pune bara la loc cand isi revine
        let (h, kept, (tx, rx)) = (self.ctl.0 as isize, self.bays.iter().filter_map(|b| b.kept()).collect::<Vec<_>>(), std::sync::mpsc::channel());
        std::thread::spawn(move || { for b in kept { sys::claim(HWND(b as _), 0, true, None) } sys::appbar(HWND(h as _), A_BAR, false); if !swap { sys::restore() } let _ = tx.send(()); });
        // intre timp raspundem la ce ne intreaba el, altfel ne-am astepta unul pe altul
        for _ in 0..100 { if rx.recv_timeout(std::time::Duration::from_millis(20)).is_ok() { break } unsafe { let _ = PeekMessageW(&mut MSG::default(), None, 0, 0, PM_NOREMOVE); } }
    }

    // ---------- monitoarele ----------
    fn dock(&self) -> &Glass { &self.bays[self.cur].dock }
    fn bay_at(&self, p: POINT) -> usize { let m = unsafe { MonitorFromPoint(p, MONITOR_DEFAULTTONEAREST) }; self.bays.iter().position(|b| b.mon.id == m).unwrap_or(0) }
    /// Monitorul pe care e mouse-ul.
    fn here(&self) -> usize { self.bay_at(sys::cursor()) }
    /// Unde se deschid acum panourile: dreptunghiul monitorului si scara lui.
    fn spot(&self) -> (RECT, f32) { let m = &self.bays[self.pop].mon; (m.m, m.s) }
    fn big(&self) -> f32 { self.bays.iter().map(|b| b.mon.s).fold(1., f32::max) }
    /// Se vede desktopul, deci si widgetul, pe monitorul pe care l-ai pus?
    fn seen(&self, k: K) -> bool {
        let g = match k { K::Clock => &self.clock, K::Stats => &self.stats, _ => &self.music };
        desk(self.bays[self.bay_at(mid(g.rect()))].cov)
    }
    /// Cate un dock pentru fiecare monitor; cele ramase conectate isi pastreaza ferestrele.
    fn screens(&mut self) {
        let was = self.big();
        let mut old = std::mem::take(&mut self.bays);
        for m in sys::monitors() {
            match old.iter().position(|b| b.mon.name == m.name) {
                Some(i) => { let mut b = old.remove(i); b.mon = m; self.bays.push(b) }
                None => match Bay::new(&self.g, m) { Ok(b) => self.bays.push(b), Err(e) => crate::log(&format!("monitor: {e}")) }
            }
        }
        // cat se schimba cablurile, Windows poate raspunde o clipa ca nu e niciunul
        if self.bays.is_empty() { self.bays = old } else { for b in old { b.close() } }
        (self.cur, self.pop, self.top) = (0, 0, 0);
        self.glow.clear();
        if opts::on(S::Glow) { for b in &self.bays { gear::glow_ask(b.mon.id.0 as isize) } }
        if self.big() != was { /* cele vechi raman pana vin altele, la marimea noua */ self.asked.clear(); self.lost.clear(); self.dpx = 0 }
        #[cfg(feature = "probe")]
        for b in &self.bays { crate::log(&format!("monitor {},{} {}x{} scara {} dock {:x} jos {:x} sus {:x}", b.mon.m.left, b.mon.m.top, b.mon.m.right - b.mon.m.left, b.mon.m.bottom - b.mon.m.top, b.mon.s, b.dock.hwnd.0 as isize, b.foot.0 as isize, b.trig.0 as isize)) }
    }
    /// S-a conectat, s-a scos sau s-a mutat un monitor.
    fn rescreen(&mut self) {
        // numele monitoarelor se pot schimba intre ele fara sa se miste nimic pe ecran
        std::thread::spawn(crate::text::follow);
        sys::taskbar_show(false);
        sys::taskbar_auto(true);
        let now = sys::monitors();
        if now.is_empty() || now.len() == self.bays.len() && now.iter().zip(&self.bays).all(|(a, b)| *a == b.mon) { return self.recheck() }
        if self.drag.is_some() { self.drag_end() }
        self.haul_end(false);
        self.switch_end(); self.start_close(false); self.search_close(); self.clips_close(false); self.panel_close(); self.fly_close(); self.hover_close(); self.tip.show(false); self.vol_w.show(false);
        self.layout();
        self.want_icons(self.items.iter().map(|i| i.key.clone()).collect(), 32);
        self.homes();
        self.dirty = true;
        self.go();
        self.recheck();
        if !matches!(self.news, News::None) { self.news_show(self.news.clone()) }
        self.beam_fit();
    }
    /// Pozitiile tuturor ferestrelor, pe toate monitoarele.
    fn layout(&mut self) {
        self.screens();
        sys::taskbar_show(false);
        sys::taskbar_auto(true);
        self.dock_fit();
        self.learn_all();
        self.place_widgets();
        for k in DESK { self.draw(k) }
        self.widgets();
    }
    fn glass(&mut self, k: K) -> Option<&mut Glass> {
        Some(match k { K::Dock => &mut self.bays[self.cur].dock, K::Tip => &mut self.tip, K::Panel => &mut self.panel, K::Search => &mut self.search, K::Clock => &mut self.clock, K::Stats => &mut self.stats, K::Music => &mut self.music, K::Icons => &mut self.icons_w, K::Sound => &mut self.sound_w, K::Vol => &mut self.vol_w, K::Start => &mut self.start, K::Switch => &mut self.switch_w, K::Hover => &mut self.hover_w, K::Cal => &mut self.cal, K::Wx => &mut self.wx, K::Clips => &mut self.clips_w, K::News => return self.news_w.as_mut(), K::Beam => return self.beam.w.as_mut(), _ => return None })
    }
    fn on_widget(&self, k: K) -> bool { opts::on(of(k)) }

    // ---------- evenimente ----------
    fn on(&mut self, e: Ev) {
        if e.k == K::Dock {
            let Some(i) = self.bays.iter().position(|b| b.dock.hwnd == e.h) else { return };
            let mouse = (WM_MOUSEFIRST..=WM_MOUSELAST).contains(&e.m) || e.m == WM_MOUSELEAVE;
            // mouse-ul a trecut pe dockul altui monitor: lumina si apasarea nu se muta dupa el
            if mouse && self.cur != i { self.cur = i; for m in &mut self.mv { m.lit = 0.; m.p = 1.; m.pv = 0. } self.dirty = true; self.go() }
        }
        match (e.k, e.m) {
            (K::Ctl, WM_DISPLAYCHANGE) | (K::Dock, WM_DPICHANGED) => timer(self.ctl, T::Screen, 300),
            (_, WM_DISPLAYCHANGE | WM_DPICHANGED) => {}
            // panoul Start se stinge; ce mai ajunge la el nu conteaza
            (K::Start, _) if !self.menu.on => {}
            (K::Pics | K::Sky, _) => {}
            (K::Ctl, A_KEY) => if let Some(k) = crate::keys::ALL.into_iter().find(|k| *k as usize == e.w) { self.key(k, e.l as usize) },
            (K::Ctl, A_DESK) => {
                let p = crate::mouse::open(e.l as i64);
                unsafe { let _ = AllowSetForegroundWindow(ASFW_ANY); }
                let _ = sys::me(&["--birou".into(), p.x.to_string(), p.y.to_string()]).spawn();
            }
            (k, A_LOAD) => self.loaded(k, e.h, e.w, e.l),
            (K::Ctl, A_BOX) => { let v = std::mem::take(&mut *BOX.lock().unwrap()); for u in v { self.ui(u) } }
            (K::Ctl, A_BAR) => if e.w == ABN_FULLSCREENAPP as usize { self.recheck() },
            (K::Ctl, A_FG) => self.foreground(e.h),
            (K::Ctl, WM_HOTKEY) if e.w > 1 => self.nudge([1., -1., 0.][e.w - 2]),
            (K::Ctl, WM_HOTKEY) => if self.search.shown.get() { self.search_close() } else { self.search_open(false) },
            (K::Ctl, WM_TIMECHANGE | WM_POWERBROADCAST) => self.minute(),
            #[cfg(feature = "probe")]
            (K::Ctl, A_TEST) if e.w == 20 => self.dump_all(),
            #[cfg(feature = "probe")]
            (K::Ctl, A_TEST) if e.w == 30 => self.raise(HWND(e.l as _)),
            // mouse-ul e la punctul `l`
            #[cfg(feature = "probe")]
            (K::Ctl, A_TEST) if e.w == 43 => sys::MOUSE.store(e.l as i64, SeqCst),
            // ca si cum ai trage peste dock fisierele scrise in ABUR_PROBA: 1 intra, 2 se misca, 3 le lasi, 0 pleaca
            #[cfg(feature = "probe")]
            (K::Ctl, A_TEST) if e.w == 44 => self.ferry_test(e.l as usize),
            // doar citeste: unde e fiecare fereastra si fiecare buton, in pixeli de ecran
            #[cfg(feature = "probe")]
            (K::Ctl, A_TEST) if e.w == 40 => {
                let mut s = format!("HARTA canta={} cur={} pop={} top={} deschis={} fly={:?} gazda={:?}\n", self.on_air(), self.cur, self.pop, self.top, self.open, self.fly, self.host);
                let mut glass = String::new();
                let mut put = |n: String, g: &Glass| {
                    let w = g.rect();
                    s += &format!("{n} vizibil={} {},{} {}x{}\n", unsafe { IsWindowVisible(g.hwnd).as_bool() }, w.left, w.top, w.right - w.left, w.bottom - w.top);
                    if unsafe { IsWindowVisible(g.hwnd).as_bool() } { for (r, a) in &g.hits { s += &format!("  {a:?} {},{}\n", w.left + ((r.x + r.w / 2. + g.lead) * g.s) as i32, w.top + ((r.y + r.h / 2. + g.pad) * g.s) as i32) } }
                    if unsafe { IsWindowVisible(g.hwnd).as_bool() } { glass += &format!("STICLA {:x} {} {} {} {} {}\n", g.hwnd.0 as usize, w.left + (g.lead * g.s) as i32, w.top + (g.pad * g.s) as i32, (g.w * g.s) as i32, (g.h * g.s) as i32, n.split(' ').next().unwrap()) }
                };
                for (i, b) in self.bays.iter().enumerate() { put(format!("dock{i} on={} peek={} acoperit={:?}", b.on, b.peek, b.cov), &b.dock) }
                for (n, g) in [("panou", &self.panel), ("cautare", &self.search), ("start", &self.start), ("icoane", &self.icons_w), ("sunet", &self.sound_w), ("volum", &self.vol_w), ("alttab", &self.switch_w), ("ferestre", &self.hover_w), ("eticheta", &self.tip), ("ceas", &self.clock), ("stare", &self.stats), ("muzica", &self.music), ("calendar", &self.cal), ("vreme", &self.wx), ("copiate", &self.clips_w)] { put(n.into(), g) }
                if let Some(g) = &self.news_w { put("nou".into(), g) }
                if let Some(g) = &self.beam.w { put("aproape".into(), g) }
                for (i, x) in self.items.iter().enumerate() { s += &format!("ITEM {i} {} ferestre={} cheama={} semn={:?}\n", x.name, x.wins.len(), x.wins.iter().any(|h| self.calls.contains(&(h.0 as isize))), self.mv[i].tag.as_ref().map(|t| (t.w, self.mv[i].ts))) }
                for (i, x) in self.near.iter().enumerate() { s += &format!("APROAPE {i} {} [{}]\n", x.0, x.1.tip) }
                for (i, x) in self.ico.iter().enumerate() { s += &format!("TRAY {i} {} [{}]\n", x.key, x.tip) }
                for (i, m) in self.mv.iter().enumerate() { if m.rk > 0. { s += &format!("PROGRES {} {:.2} {:?} vizibil={:.2}\n", self.items[i].name, m.run, m.how, m.rk) } }
                s += &format!("COLT tine={} tras={} gol={:?} baterie={:?} limba={:?} desktop={}/{:?} lumina={:?} media={} caut={} asteapta={:?} spune={:?}\n", self.stay.is_some(), self.haul.as_ref().is_some_and(|h| h.on), self.gap, self.batt.map(|b| b.words()), self.lang_now().map(|l| l.short.clone()), self.desks.now, self.desks.names, self.glow.values().collect::<Vec<_>>(), self.hov.play, self.far, self.armed.map(|a| cmd::ALL[a.0].name), self.say);
                for (i, x) in self.res.iter().enumerate() { s += &match x { Res::Cmd(n) => format!("REZ {i} comanda {}\n", cmd::ALL[*n].name), Res::Set => format!("REZ {i} setari\n"), Res::Page(n) => self.pages.get(*n).map_or(String::new(), |p| format!("REZ {i} pagina {} | {} | {}{}\n", p.title, p.host, if p.star { "stea" } else { "" }, if p.pic.is_some() { " poza" } else { "" })), Res::Calc(a, b) => format!("REZ {i} calcul {a} | {b}\n"), Res::App(a) => format!("REZ {i} app {}\n", self.apps[*a].name), Res::File(p) => format!("REZ {i} fisier {} iconita={:?}\n", p.display(), self.icons.get(&*p.to_string_lossy()).map(|x| x.is_some())), Res::Web => format!("REZ {i} web\n") } }
                s += &format!("ICONITE {} cerute={} pierdute={} goale={} fete={} ore={:?}\n", self.icons.len(), self.asked.len(), self.lost.len(), self.icons.values().filter(|p| p.is_none()).count(), self.faces.len(), self.sky.as_ref().map(|k| (k.hours.len(), k.days.len(), k.off)));
                s += &self.vid.state();
                crate::log(&(s + &glass + "GATA"));
            }
            // ca si cum ar fi trecut deja minutele de dupa pornire
            #[cfg(feature = "probe")]
            (K::Ctl, A_TEST) if e.w == 50 => { self.mins = self.mins.max(4); self.looked = 0; self.news_minute() }
            #[cfg(feature = "probe")]
            (K::Ctl, A_TEST) if e.w == 51 => self.news_minute(),
            #[cfg(feature = "probe")]
            (K::Ctl, A_TEST) if e.w == 61 => if let Ok(p) = std::env::var("ABUR_POZA") { self.cal.dump(&self.g, &format!("{p}{}", e.l), |c| self.v_cal(c)); crate::log("POZA") },
            // ca si cum n-ar mai fi cantat nimic de atatea secunde
            #[cfg(feature = "probe")]
            (K::Ctl, A_TEST) if e.w == 60 => if let (Some(g), Ok(p)) = (&self.beam.w, std::env::var("ABUR_POZA")) { g.dump(&self.g, &format!("{p}{}", e.l), |c| self.beam.view(c)); crate::log("POZA") },
            #[cfg(feature = "probe")]
            (K::Ctl, A_TEST) if e.w == 42 => { MUTE.store(e.l != 0, SeqCst); self.quiet = tick().saturating_sub(e.l as u64 * 1000); self.media_tick() }
            // ca si cum ai scoate (1) sau ai mari la 125% (2) al doilea monitor; 0 il pune la loc
            #[cfg(feature = "probe")]
            (K::Ctl, A_TEST) if e.w == 41 => { sys::FAKE.store(e.l as usize, SeqCst); self.rescreen() }
            #[cfg(feature = "probe")]
            (K::Ctl, A_TEST) => match e.w { n @ 0..=2 => { self.panel_close(); self.panel_open(); self.act(Act::Tab(n as u8), 0.); stop(self.ctl, T::Leave) } 3 => { self.panel_close(); self.search_open(false); self.q.paste("disc"); tools::find("disc".into()); self.results() } _ => { self.panel_close(); self.search_close() } },
            (K::Ctl, WM_CLOSE) => self.quit = true,
            (K::Ctl, WM_TIMER) => self.timer(e.w),
            (K::Ctl, m) if m == self.m_shell => match e.w as u32 & 0x7fff {
                n @ (1 | 2) => {
                    timer(self.ctl, T::Check, 40);
                    // un folder deschis de alt program; de obicei l-am prins deja, de la crearea ferestrei
                    if n == 1 { crate::files::take::born(HWND(e.l as _)) }
                }
                4 | 5 => timer(self.ctl, T::Check, 320),
                6 => self.call(HWND(e.l as _), e.w as u32 & 0x8000 != 0),
                // alta limba de scris
                8 => self.lang_up(),
                _ => {}
            },
            (K::Ctl, m) if m == self.m_tb => { sys::taskbar_keep(); for b in &mut self.bays { b.lost() } timer(self.ctl, T::Room, 250); self.rescreen(); let h = ASK.load(SeqCst); if h != 0 { unsafe { let _ = PostMessageW(Some(HWND(h as _)), WM_APP, WPARAM(0), LPARAM(0)); } } }
            (K::Ctl, m) if m == opts::msg() => self.told(e.w, e.l),
            (K::Trig, WM_MOUSEMOVE) => if !self.open || self.bays[self.top].trig != e.h { timer(self.ctl, T::Dwell, opts::n(S::PanelWait) as u32) },
            // mouse-ul pus de probe chiar e peste fereastra, oricat ar spune Windows ca nu
            #[cfg(feature = "probe")]
            (_, WM_MOUSELEAVE) if sys::MOUSE.load(SeqCst) != i64::MIN && under(e.h) => {}
            (K::Trig, WM_MOUSELEAVE) => stop(self.ctl, T::Dwell),
            (K::Trig, WM_LBUTTONDOWN) => unsafe {
                // clicul era pentru fereastra de dedesubt, i-l dam ei
                stop(self.ctl, T::Dwell);
                let _ = ShowWindow(e.h, SW_HIDE);
                sys::mouse_down_again();
                timer(self.ctl, T::Trig, 900);
            },
            (K::Ctl, A_MIN) => { if e.w == 1 { self.put_away(e.h) } if e.w == 1 && e.h == self.active { self.active = HWND::default(); self.go() } timer(self.ctl, T::Check, 60) }
            (K::Ctl, A_MOVE) => timer(self.ctl, T::Check, 60),
            (K::Ctl, WM_SETTINGCHANGE) => { if e.w == 0 { self.blur() } }
            (K::Foot, WM_MOUSEMOVE) => if let Some(b) = self.bays.iter().find(|b| b.foot == e.h && !b.peek) { let w = opts::n(S::Wait) as u32; timer(self.ctl, T::Foot, if b.cov == Cover::Fullscreen { w.max(320) } else { w }) },
            (K::Foot, WM_MOUSELEAVE) => stop(self.ctl, T::Foot),
            (K::Foot, WM_LBUTTONDOWN) => if let Some(i) = self.bays.iter().position(|b| b.foot == e.h && (b.cov != Cover::Fullscreen || opts::on(S::Over))) { self.peek_open(i) },
            (K::Trig | K::Foot, _) => {}
            (_, WM_MOUSEMOVE) if self.haul.is_some() => self.haul_move(e.w & 1 != 0),
            (_, WM_LBUTTONUP) if self.haul.as_ref().is_some_and(|h| h.on) => self.haul_end(true),
            (_, WM_CAPTURECHANGED) => if self.haul.as_ref().is_some_and(|h| h.on) { self.haul_end(false) },
            (_, WM_MOUSELEAVE) if self.haul.as_ref().is_some_and(|h| h.on) => {}
            (K::Dock, WM_MOUSEMOVE) if self.drag.is_some() => self.drag_move(self.on_line(self.dock().pt(e.l)), e.w & 1 != 0),
            // tragem de volum
            (K::Sound, WM_MOUSEMOVE) if self.down == Some((K::Sound, Act::Vol)) && e.w & 1 != 0 => self.volume(vol_at(self.sound_w.pt(e.l).0)),
            (K::Sound, WM_MOUSEMOVE) if self.down == Some((K::Sound, Act::Glow)) && e.w & 1 != 0 => self.glow_to(vol_at(self.sound_w.pt(e.l).0)),
            (K::Search | K::Start | K::Clips, WM_MOUSEMOVE) if self.pull => if e.w & 1 != 0 { let i = self.under(e.l); self.q.set(i, true); self.edited(false) } else { self.let_go() },
            (K::Search | K::Start | K::Clips, WM_LBUTTONUP) if self.pull => self.let_go(),
            (K::Search | K::Start | K::Clips, WM_LBUTTONDOWN) if self.field().pt(e.l).1 < 60. => {
                let (i, x, now) = (self.under(e.l), self.field().pt(e.l).0, tick());
                let again = now - self.clicks.0 <= unsafe { GetDoubleClickTime() } as u64 && (x - self.clicks.1).abs() < 5.;
                self.clicks = (now, x, if again { self.clicks.2 % 3 + 1 } else { 1 });
                match self.clicks.2 {
                    2 => self.q.word(i),
                    3 => self.q.all(),
                    _ => { self.q.set(i, e.w & 4 != 0); self.pull = true; unsafe { SetCapture(e.h); } }
                }
                self.edited(false);
            }
            (K::Search | K::Start | K::Clips, WM_RBUTTONUP) if self.field().pt(e.l).1 < 60. => self.field_menu(),
            (K::Clips, WM_RBUTTONUP) => self.clips_menu(),
            (K::Clips, WM_MOUSEWHEEL) => self.clips_wheel((e.w >> 16) as i16),
            (K::Clips, WM_CLOSE) => self.clips_close(true),
            (K::Search, WM_RBUTTONUP) => if let Some(Act::Res(i)) = self.search.hover { self.res_menu(i) },
            (K::Search, WM_CLOSE) => self.search_close(),
            (K::Start, WM_CLOSE) => self.start_close(true),
            (K::Start, WM_RBUTTONUP) => self.start_menu(),
            (K::Start, WM_MOUSEWHEEL) => self.start_wheel((e.w >> 16) as i16),
            (K::Start, WM_MOUSEMOVE) if self.start_dragging() && e.w & 1 != 0 => { let p = self.start.pt(e.l); self.start_drag(p) }
            (K::Switch, WM_MOUSEMOVE) => self.switch_hover(e.l),
            (K::Switch, WM_MBUTTONUP) => if let Some(Act::Win(i) | Act::Shut(i)) = self.switch_w.hover { self.switch_shut(i) },
            // butoanele din dock nu au miscare proprie ca iconitele, deci cerem noi desenul
            (k, WM_MOUSEMOVE) => {
                let g = self.glass(k).unwrap();
                let p = g.pt(e.l);
                let h = g.at(p).map(|x| x.1);
                if g.hover != h { g.hover = h; if k == K::Dock { self.dirty = true; self.go() } else { self.draw(k) } if matches!(k, K::Dock | K::Icons | K::Cal) { self.tooltip(k) } }
            }
            (k, WM_MOUSELEAVE) => {
                if let Some(g) = self.glass(k) { if g.hover.take().is_some() { if k == K::Dock { self.dirty = true; self.go() } else { self.draw(k) } } }
                if matches!(k, K::Icons | K::Cal) { self.tip.show(false) }
                if k == K::Dock { self.tip.show(false); if !self.hov.on { stop(self.ctl, T::Show) } if self.bays[self.cur].peek { timer(self.ctl, T::Peek, 380) } }
                if k == K::Panel { timer(self.ctl, T::Leave, 260) }
            }
            (k, WM_LBUTTONDOWN) => {
                let g = self.glass(k).unwrap();
                let p = g.pt(e.l);
                self.down = g.at(p).map(|x| (k, x.1));
                if k == K::Dock { self.hover_close(); self.tip.show(false) }
                if k == K::Start {
                    let used = self.start_down(p, self.down.map(|d| d.1));
                    if self.start_dragging() { unsafe { SetCapture(e.h); } }
                    if used { self.down = None; return }
                }
                if let Some((K::Dock, Act::Item(i))) = self.down {
                    let x = self.on_line(p);
                    self.drag = Some(Drag { i, x0: x, grab: x - self.lead() - i as f32 * cell(), x, on: false });
                    self.press = Some(i);
                    self.go();
                    unsafe { SetCapture(e.h); }
                }
                if let Some((k, a @ (Act::Ico(_) | Act::Near(_)))) = self.down { self.haul_start(k, a, e.h) }
                if self.down == Some((K::Sound, Act::Vol)) { unsafe { SetCapture(e.h); } self.volume(vol_at(p.0)) }
                if self.down == Some((K::Sound, Act::Glow)) { unsafe { SetCapture(e.h); } self.glow_to(vol_at(p.0)) }
                if self.down.is_none() && matches!(k, K::Clock | K::Stats | K::Music) && !opts::on(S::Lock) {
                    unsafe { let _ = ReleaseCapture(); SendMessageW(e.h, WM_NCLBUTTONDOWN, Some(WPARAM(HTCAPTION as usize)), Some(LPARAM(0))); }
                }
            }
            (K::Dock, WM_LBUTTONUP) if self.drag.as_ref().is_some_and(|d| d.on) => self.drag_end(),
            (K::Sound, WM_LBUTTONUP) if matches!(self.down, Some((K::Sound, Act::Vol | Act::Glow))) => { self.down = None; unsafe { let _ = ReleaseCapture(); } }
            (k, WM_LBUTTONUP) => {
                if k == K::Start && self.start_dragging() {
                    unsafe { let _ = ReleaseCapture(); }
                    if self.start_drop() { self.down = None; return self.draw(K::Start) }
                }
                if self.drag.take().is_some() { self.press = None; self.go(); unsafe { let _ = ReleaseCapture(); } }
                if self.haul.take().is_some() { unsafe { let _ = ReleaseCapture(); } }
                let g = self.glass(k).unwrap();
                let p = g.pt(e.l);
                let hit = g.at(p);
                let d = self.down.take();
                if let Some((a, act)) = hit { if d == Some((k, act)) { self.act(act, ((p.0 - a.x) / a.w).clamp(0., 1.)) } }
            }
            (k, WM_EXITSIZEMOVE) => unsafe {
                let mut w = RECT::default();
                let _ = GetWindowRect(e.h, &mut w);
                self.glide.retain(|g| g.0 != k);
                if k == K::Stats && self.tall.take().is_some() { let h = self.stat_h(); let _ = self.stats.size(290., h); self.draw(k) }
                if let Some(sp) = self.cfg.spots.get_mut(&format!("{k:?}")) { sp.x = w.left; sp.y = w.top; sp.z = opts::n(S::WSize); self.cfg.save() }
                self.learn(k, w);
                // pe un monitor cu alta scara ia marimea potrivita acolo
                let s = self.bays[self.bay_at(mid(w))].mon.s * opts::n(S::WSize) as f32 / 100.;
                if let Some(g) = self.glass(k) { let new = g.s != s; g.scale(s); g.place(w.left, w.top, HWND_BOTTOM); if new { self.draw(k) } }
                self.stat_arm(); self.media_tick();
            },
            (K::Hover, WM_MBUTTONUP) => if let Some(Act::Pick(i) | Act::End(i)) = self.hover_w.hover { self.hover_shut(i) },
            (K::Dock, WM_RBUTTONUP) => match self.dock().hover { Some(Act::Item(i)) => self.item_menu(i), Some(Act::Near(i)) => self.tray_menu(self.near.get(i).map(|n| n.1.clone())), Some(Act::Desk(_)) => self.desk_menu(), Some(Act::Lang) => self.lang_menu(), _ => self.main_menu() },
            (K::Dock, WM_MBUTTONUP) => if let Some(Act::Item(i)) = self.dock().hover { match opts::n(S::Middle) { 0 => self.launch(i), 1 => { self.hover_close(); for h in self.items[i].wins.iter().take(1) { unsafe { let _ = PostMessageW(Some(*h), WM_CLOSE, WPARAM(0), LPARAM(0)); } } timer(self.ctl, T::Check, 250) } _ => {} } },
            (K::Icons, WM_RBUTTONUP) => if let Some(Act::Ico(i)) = self.icons_w.hover { self.tray_menu(self.ico.get(i).cloned()) },
            (K::Dock, WM_MOUSEWHEEL) if matches!(self.dock().hover, Some(Act::Desk(_))) => if ((e.w >> 16) as i16) < 0 { self.desk_go(self.desks.now + 1) } else if self.desks.now > 0 { self.desk_go(self.desks.now - 1) },
            (K::Sound, WM_MOUSEWHEEL) if self.sound_w.hover == Some(Act::Glow) => if let Some(v) = self.glow_now() { self.glow_to(v + if ((e.w >> 16) as i16) > 0 { 0.05 } else { -0.05 }) },
            // rotita schimba volumul direct, fara indicatorul Windows
            (K::Dock, WM_MOUSEWHEEL) if !opts::on(S::Wheel) => {}
            (K::Dock | K::Panel | K::Music | K::Sound, WM_MOUSEWHEEL) => self.nudge(if ((e.w >> 16) as i16) > 0 { 1. } else { -1. }),
            // clic dreapta duce la pagina lui din setari
            (K::Cal, WM_RBUTTONUP) => {
                let p = match self.cal.hover { Some(Act::Wifi) => "ms-settings:network-wifi", Some(Act::Bt) => "ms-settings:bluetooth", Some(Act::Mic) => "ms-settings:sound", Some(Act::Quiet) => "ms-settings:notifications", Some(Act::Recv) => "", _ => return };
                self.fly_close();
                if p.is_empty() { crate::setup::open("files") } else { sys::open(p) }
            }
            (K::Cal, WM_MOUSEWHEEL) => self.act(Act::Month(if ((e.w >> 16) as i16) > 0 { -1 } else { 1 }), 0.),
            (K::Clock | K::Stats | K::Music, WM_RBUTTONUP) => self.widget_menu(e.k),
            (K::Search, WM_ACTIVATE) => if e.w & 0xffff == 0 { self.search_close() },
            (K::Start, WM_ACTIVATE) => if e.w & 0xffff == 0 { self.start_close(false) },
            (K::Clips, WM_ACTIVATE) => if e.w & 0xffff == 0 { self.clips_close(false) },
            (K::Search | K::Start | K::Clips, WM_CHAR) => self.typed(e.w as u16, e.l & 2 != 0),
            (K::Search | K::Start | K::Clips, WM_KEYDOWN) => {
              if e.k == K::Clips && self.clips_press(VIRTUAL_KEY(e.w as u16), e.l & 2 != 0) { return }
              if e.k == K::Start && self.start_key(VIRTUAL_KEY(e.w as u16)) { return }
              let (ctrl, keep) = (e.l & 1 != 0, e.l & 2 != 0);
              let word = |a, b| if ctrl { b } else { a };
              let n = self.res.len();
              match VIRTUAL_KEY(e.w as u16) {
                VK_ESCAPE if e.k != K::Search && !self.q.s.is_empty() => { self.q.all(); let c = self.q.del(To::Left); self.edited(c) }
                VK_ESCAPE => self.leave(true),
                VK_TAB if keep && n > 0 => { self.sel = (self.sel + n - 1) % n; self.draw(e.k) }
                VK_DOWN | VK_TAB => if n > 0 { self.sel = (self.sel + 1) % n; self.draw(e.k) },
                VK_UP => if n > 0 { self.sel = (self.sel + n - 1) % n; self.draw(e.k) },
                VK_LEFT => { self.q.go(word(To::Left, To::WordLeft), keep); self.edited(false) }
                VK_RIGHT => { self.q.go(word(To::Right, To::WordRight), keep); self.edited(false) }
                VK_HOME => { self.q.go(To::Home, keep); self.edited(false) }
                VK_END => { self.q.go(To::End, keep); self.edited(false) }
                VK_DELETE if keep => self.typed(24, false),
                VK_DELETE => { let c = self.q.del(word(To::Right, To::WordRight)); self.edited(c) }
                VK_INSERT if ctrl => self.typed(3, false),
                VK_INSERT if keep => self.typed(22, false),
                // tinut apasat, Enter nu confirma singur ce a cerut
                VK_RETURN if e.l & 4 != 0 => {}
                VK_RETURN => self.choose(self.sel),
                _ => {}
              }
            }
            _ => {}
        }
    }
    fn timer(&mut self, t: usize) {
        match t {
            x if x == T::Minute as usize => { self.minute(); crate::rest::minute() }
            x if x == T::Rest as usize => crate::rest::look(),
            x if x == T::Stats as usize => self.stat_tick(),
            x if x == T::Move as usize => self.moved(),
            x if x == T::Sharp as usize => self.sharpen(),
            x if x == T::Room as usize => self.room(),
            x if x == T::Dwell as usize => if opts::on(S::Panel) && !sys::button_down() && self.bays.iter().any(|b| b.cov != Cover::Fullscreen && under(b.trig)) { self.panel_open() },
            x if x == T::Blink as usize => if self.field().shown.get() {
                self.lit = !self.lit;
                self.idle += 1;
                // ca in Windows: dupa cateva secunde fara taste cursorul ramane aprins si nu mai consuma nimic
                if self.idle >= 10 { self.lit = true } else { self.blink() }
                self.draw(self.host);
            },
            x if x == T::Leave as usize => unsafe {
                let mut w = RECT::default();
                let _ = GetWindowRect(self.panel.hwnd, &mut w);
                if PtInRect(&w, sys::cursor()).as_bool() || sys::button_down() { timer(self.ctl, T::Leave, 300) } else { self.panel_close() }
            },
            x if x == T::Hide as usize => if !self.open { self.panel.show(false); timer(self.ctl, T::Trim, 5_000) },
            x if x == T::Media as usize => self.media_tick(),
            x if x == T::Check as usize => {
                // daca n-a ramas nimic in fata, Windows nu mai anunta nimic
                let f = unsafe { GetForegroundWindow() };
                if f != self.active { self.active = f; self.go() }
                self.refresh(); self.recheck(); self.switch_again()
            }
            x if x == T::Switch as usize => self.switch_show(),
            x if x == T::Hold as usize => self.switch_hold(),
            x if x == T::Gone as usize => self.start_gone(),
            x if x == T::Out as usize => for (i, g) in [&self.clock, &self.stats, &self.music].into_iter().enumerate() { if std::mem::take(&mut self.out[i]) { g.show(false) } },
            x if x == T::Lift as usize => self.lift_end(),
            x if x == T::Trig as usize => self.recheck(),
            x if x == T::Screen as usize => self.rescreen(),
            x if x == T::Foot as usize => if let Some(i) = self.bays.iter().position(|b| under(b.foot)) {
                if (!sys::button_down() || self.load.as_ref().is_some_and(|l| !l.gone)) && !(self.bays[i].cov == Cover::Fullscreen && (sys::playing() || !opts::on(S::Over))) { self.peek_open(i) }
            },
            x if x == T::Peek as usize => {
                // un fisier tras mai departe, in fereastra adusa in fata, nu mai tine dockul pe ecran
                let off = self.load.as_ref().is_some_and(|l| l.gone);
                if off && !sys::button_down() { self.load = None }
                // nici meniul unei pictograme de langa ceas nu ramane fara dockul lui
                let stay = self.fly.is_none() && self.stay_tick();
                let (c, held, busy) = (sys::cursor(), sys::button_down() && !off, (stay || self.fly.is_some() || self.menu.on || self.hov.on).then_some(self.pop));
                let (mut wait, mut gone) = (false, false);
                for (i, b) in self.bays.iter_mut().enumerate().filter(|b| b.1.peek) {
                    let w = b.reach(b.dock.rect(), 14);
                    if held || busy == Some(i) || unsafe { PtInRect(&w, c) }.as_bool() { wait = true } else { b.peek = false; gone = true }
                }
                if wait { timer(self.ctl, T::Peek, 300) }
                if gone { self.recheck() }
            }
            x if x == T::Osd as usize => { self.vol_w.show(false); if self.fly != Some(K::Sound) { self.end = None } }
            x if x == T::Near as usize => self.near_timer(),
            x if x == T::Lang as usize => self.lang_up(),
            x if x == T::Fly as usize && self.stay.is_some() && self.fly.is_some() && self.stay_tick() => { self.away = 0; timer(self.ctl, T::Fly, 120) }
            x if x == T::Fly as usize => if let Some(k) = self.fly {
                // cardul cu vremea sta langa ceas, nu langa dock
                let d = if k == K::Wx { &self.clock } else { &self.bays[self.pop].dock };
                let (m, d) = ((16. * d.s) as i32, d.rect());
                let c = sys::cursor();
                let near = [self.glass(k).unwrap().rect(), d].into_iter().any(|mut w| unsafe { let _ = InflateRect(&mut w, m, m); PtInRect(&w, c).as_bool() });
                self.away = if near || (self.down.is_some() && sys::button_down()) { 0 } else { self.away + 1 };
                // iese singur cand pleci cu mouse-ul, sau imediat ce dai clic in alta parte
                if self.away >= 4 || (self.away > 0 && sys::button_down()) { self.fly_close() } else { if k == K::Sound { self.level() } timer(self.ctl, T::Fly, 200) }
            },
            x if x == T::DockHide as usize => for b in self.bays.iter().filter(|b| !b.on) { b.dock.show(false) },
            x if x == T::Arm as usize => { self.sure = false; self.draw(K::Panel) }
            x if x == T::Trim as usize => { update::settled(); self.news_first(); self.g.tidy(); crate::mem("curatat"); sys::trim() }
            x if x == T::News as usize => self.news_timer(),
            x if x == T::Beam as usize => self.beam_timer(),
            x if x == T::Show as usize => self.hover_tick(),
            x if x == T::HoverGone as usize => self.hover_gone(),
            x if x == T::Load as usize => self.load_tick(),
            x if x == T::Again as usize => self.icons_again(),
            _ => {}
        }
    }
    fn ui(&mut self, u: Ui) {
        match u {
            Ui::Media(n) => {
                let id = |n: &Option<media::Now>| n.as_ref().map(|n| (n.title.clone(), n.artist.clone()));
                if id(&n) != id(&self.now) {
                    self.lyr.clear(); self.lyr_for.clear();
                    if n.is_none() { self.art = None; self.music.tint = None; self.panel.tint = None }
                }
                if self.on_air() || n.as_ref().is_some_and(|n| n.playing) { self.quiet = tick() }
                self.now = n;
                crate::mem("media");
                self.media_tick();
                self.hover_media();
            }
            Ui::Art(a) => {
                self.music.tint = a.as_ref().map(media::mood);
                self.panel.tint = self.music.tint;
                self.art = a;
                timer(self.ctl, T::Trim, 5_000);
                self.draw(K::Music);
                if self.open { self.draw(K::Panel) }
            }
            Ui::Lyrics(k, l) => if k == self.lyr_for && opts::on(S::Lyrics) { self.lyr = l; self.media_tick() },
            Ui::Weather(w) => { self.sky = Some(w); self.draw(K::Clock); if self.fly == Some(K::Wx) { self.draw(K::Wx) } }
            Ui::Rates => if crate::calc::units::about_money(&self.q.s) { self.results() },
            Ui::Place(p) => match p {
                Some((c, la, lo)) => { self.cfg.city = c; self.cfg.lat = la; self.cfg.lon = lo; self.cfg.save(); self.sky = None; self.draw(K::Clock); self.search_close(); self.weather() }
                None => { self.city_msg = "Can't find that city. Try another name."; self.draw(K::Search) }
            },
            Ui::Apps(a, _) if a.is_empty() && !self.apps.is_empty() => {}
            Ui::Apps(a, pins) => {
                self.apps = a;
                crate::mem("lista primita");
                if self.cfg.pins.is_none() {
                    self.cfg.pins = Some(pins.iter().filter_map(|n| self.apps.iter().find(|a| sys::same(&a.name, n) || (n == "File Explorer" && a.id == "Microsoft.Windows.Explorer")).map(|a| Pin { name: a.name.clone(), id: a.id.clone() })).collect());
                    self.cfg.save();
                }
                // abia acum se stie a cui e fiecare fereastra
                self.tags_up();
                self.run_of.clear(); self.runs_up();
                self.refresh();
                if self.menu.on { self.start_again() }
                if self.field().shown.get() && !self.q.s.is_empty() { self.results() }
            }
            Ui::Icons(v) => { self.icons_came(v); crate::mem("iconite"); self.dirty = true; self.go(); if self.search.shown.get() { self.draw(K::Search) } if self.menu.on { self.draw(K::Start) } if self.switch_w.shown.get() { self.draw(K::Switch) } if self.hov.on { self.draw(K::Hover) } if self.clips.on { self.draw(K::Clips) } }
            Ui::Keep(at, v) => self.kept(at, v),
            Ui::Tags => self.tags_up(),
            Ui::Runs => self.runs_up(),
            Ui::Desks(d) => self.desks_up(d),
            Ui::Glow(m, v) => self.glow_came(m, v),
            Ui::Say(c, s) => { self.say = Some((c, s)); self.osd() }
            Ui::Clips => { self.clips_fill(); if self.open && self.tab == 2 { self.vid.peek(); self.draw(K::Panel) } }
            Ui::Shot(id, p) => self.clips_face(id, p),
            Ui::Face(f, n, p) => self.face_came(f, n, p),
            Ui::Pages(g, v) => if g == pages::GEN.load(SeqCst) && self.field().shown.get() {
                let web = self.sel > 0 && matches!(self.res.get(self.sel), Some(Res::Web));
                self.pages = v;
                self.results();
                if web { self.sel = self.res.len().saturating_sub(1); self.draw(self.host) }
            },
            Ui::Files(g, f, more) => if g == tools::GEN.load(SeqCst) && self.field().shown.get() {
                // ales era randul cu internetul: ramane el, chiar daca intra fisiere deasupra lui
                let web = self.sel > 0 && matches!(self.res.get(self.sel), Some(Res::Web));
                self.files = f;
                self.far = more;
                self.results();
                if web { self.sel = self.res.len().saturating_sub(1); self.draw(self.host) }
            },
            Ui::Tray => { tray::heard(); self.near_soon(); if self.fly == Some(K::Icons) { self.icons_fill() } }
            Ui::Beam(n) => self.beam_heard(n),
            Ui::Found(r) => self.news_found(r),
            Ui::Step(s) => { if let News::Busy(got) = &mut self.news { match s { update::Step::Got(n) => *got = n, update::Step::Start => self.news = News::Start } self.draw(K::News) } }
            Ui::New(r) => match r { Ok(()) => { self.swap = true; self.quit = true } Err(e) => { self.cfg.tried = None; self.cfg.save(); self.news_show(News::Fail(e)) } },
            Ui::Sound(d) => { self.devs = d; if self.fly == Some(K::Sound) { self.sound_fit() } }
            Ui::Radio(r) => { self.radio = r; if self.fly == Some(K::Sound) { self.sound_fit() } else { self.quick_draw() } }
            Ui::Vid(n) => {
                let end = self.vid.heard(n);
                let seen = self.open && self.tab == 2;
                if seen { self.draw(K::Panel) }
                // cu panoul deschis se vede acolo
                if let Some(s) = end.filter(|_| !seen) { self.say = Some(s); self.osd() }
            }
            Ui::Temp(b, done) => {
                if done { self.temp_msg = format!("Freed {}", size(b)); tools::clean(false) } else { self.temp = Some(b) }
                if self.open && self.tab == 1 { self.draw(K::Panel) }
            }
        }
    }
    fn act(&mut self, a: Act, at: f32) {
        use media::Cmd::*;
        match a {
            Act::Start => if self.menu.on { self.start_close(true) } else { self.start_open() },
            Act::Pin(_) | Act::Row(_) | Act::Dir(_) | Act::Power(_) | Act::Me | Act::Roll => self.start_act(a),
            Act::Clip(_) | Act::Keep(_) | Act::Drop(_) | Act::Wipe => self.clips_act(a),
            Act::Win(i) => self.switch_pick(i),
            Act::F(_) | Act::T(_) | Act::S(_) | Act::Q(_) | Act::C(_) => {}
            Act::News(n) => self.news_act(n),
            Act::Beam(b) => self.beam_act(b),
            Act::Shut(i) => self.switch_shut(i),
            Act::Pick(i) => self.hover_pick(i),
            Act::End(i) => self.hover_shut(i),
            // a doua apasare o inchide, ca la panourile din dock; cea pentru oras se schimba in cautare
            Act::Find => if self.search.shown.get() && !self.city && self.pop == self.here() { self.search_close() } else { self.search_open(false) },
            Act::City => self.search_open(true),
            Act::Wx => self.sky_open(),
            Act::Clock => self.fly_open(K::Cal),
            // 0 = inapoi la luna de azi
            Act::Month(n) => { self.month = if n == 0 { 0 } else { self.month + n as i32 }; self.draw(K::Cal) }
            Act::Item(i) => self.click(i),
            Act::Quick => self.fly_open(K::Sound),
            Act::Tray => self.fly_open(K::Icons),
            Act::Ico(i) => self.tray_click(i, self.ico.get(i).cloned()),
            Act::Near(i) => self.tray_click(1000 + i, self.near.get(i).map(|n| n.1.clone())),
            Act::Desk(i) => self.desk_go(i),
            Act::Lang => self.lang_next(),
            Act::Batt => sys::open("ms-settings:powersleep"),
            Act::Vol => self.volume(at),
            Act::Glow => self.glow_to(at),
            Act::Mute => { if let Some(e) = &self.end { e.set_mute(!e.mute()) } self.level() }
            Act::Mic => { if let Some(e) = &self.mic { e.set_mute(!e.mute()) } self.level() }
            Act::Dev(i) => if let Some(d) = self.devs.get(i) {
                if let Err(e) = sound::choose(&d.id) { crate::log(&format!("iesire audio: {e}")) }
                self.end = sound::out();
                self.devs = sound::devs();
                self.level();
                self.draw(K::Sound);
            },
            Act::Bt | Act::Wifi => {
                let wifi = a == Act::Wifi;
                let r = if wifi { &mut self.radio.wifi } else { &mut self.radio.bt };
                if let Some(on) = r { *on = !*on; let v = *on; std::thread::spawn(move || { sound::radio_set(wifi, v); post(Ui::Radio(sound::radio())) }); }
                if self.fly == Some(K::Sound) { self.draw(K::Sound) } else { self.quick_draw() }
            }
            Act::Quiet => if let Some(on) = &mut self.radio.quiet {
                *on = !*on;
                let v = *on;
                std::thread::spawn(move || { sound::quiet_set(v); post(Ui::Radio(sound::radio())) });
                self.quick_draw();
            },
            Act::Recv => { self.tune(S::Beam, !opts::on(S::Beam) as i32); self.quick_draw() }
            Act::Net => { self.fly_close(); sys::open("ms-settings:network-status") }
            Act::Mixer => { self.fly_close(); crate::setup::open("sound") }
            Act::Sets => { self.fly_close(); sys::open("ms-settings:"); self.start_close(false) }
            Act::Play => { let _ = self.tx.send(Toggle); }
            Act::Prev => { let _ = self.tx.send(Prev); }
            Act::Next => { let _ = self.tx.send(Next); }
            Act::Seek => if let Some(n) = &mut self.now {
                n.pos = (n.len as f32 * at) as i64; n.at = tick();
                let _ = self.tx.send(Seek(n.pos));
                self.media_tick();
            },
            Act::Tab(t) => {
                self.tab = t;
                if t == 1 { self.temp_msg.clear(); self.stat_tick(); tools::clean(false) }
                if t == 0 { self.media_tick() }
                if t == 2 { self.vid.peek() }
                self.draw(K::Panel);
            }
            Act::Turbo => { let on = self.cfg.turbo.is_none(); self.turbo(on); self.draw(K::Panel) }
            Act::Clean => {
                if self.sure { self.sure = false; self.temp = None; tools::clean(true) } else if self.temp.is_some_and(|t| t > 0) { self.sure = true; timer(self.ctl, T::Arm, 4000) }
                self.draw(K::Panel);
            }
            Act::Vid(a) => if self.vid.act(a) { self.panel_close() } else { self.draw(K::Panel) },
            Act::Setup => { self.panel_close(); self.fly_close(); self.start_close(false); crate::setup::open("") }
            Act::Folder => { let d = crate::grab::dir(); let _ = std::fs::create_dir_all(&d); sys::open(&d.to_string_lossy()); self.panel_close() }
            Act::Shot => { self.panel_close(); if opts::on(S::Snip) { crate::shot::open(opts::ms(250) as u32) } else { sys::open("ms-screenclip:") } }
            Act::Res(i) => self.choose(i),
        }
    }
    fn turbo(&mut self, on: bool) {
        if on {
            if let Some(g) = sys::power_get() { if sys::power_high() { self.cfg.turbo = Some(format!("{g:?}")) } }
        } else if let Some(t) = self.cfg.turbo.take() { if let Ok(g) = GUID::try_from(t.as_str()) { sys::power_set(&g) } } else { return }
        self.cfg.save();
    }

    // ---------- ce e pe ecran ----------
    fn peek_open(&mut self, i: usize) {
        stop(self.ctl, T::Foot);
        self.bays[i].peek = true;
        self.recheck();
        timer(self.ctl, T::Peek, 900);
    }
    fn blur(&mut self) {
        let on = sys::transparency();
        for b in &mut self.bays { b.dock.set_blur(on) }
        for k in KS { if let Some(g) = self.glass(k) { g.set_blur(on) } if !matches!(k, K::Tip | K::Search | K::Icons | K::Sound | K::Vol | K::Start | K::Switch | K::Cal | K::News | K::Hover | K::Wx | K::Clips | K::Beam) { self.draw(k) } }
    }
    /// Ascultam miscarile doar pentru fereastra activa.
    fn follow(&mut self, h: HWND) {
        unsafe {
            if !self.loc.is_invalid() { let _ = UnhookWinEvent(self.loc); }
            let mut pid = 0;
            let tid = GetWindowThreadProcessId(h, Some(&mut pid));
            self.loc = if tid == 0 { HWINEVENTHOOK::default() } else { SetWinEventHook(EVENT_OBJECT_LOCATIONCHANGE, EVENT_OBJECT_LOCATIONCHANGE, None, Some(hook), pid, tid, WINEVENT_OUTOFCONTEXT | WINEVENT_SKIPOWNPROCESS) };
        }
    }
    fn dock_show(&mut self, i: usize, on: bool) {
        let (tw, still) = (self.tw, !self.moving);
        let b = &mut self.bays[i];
        let veil = if b.cov == Cover::None { 0.38 } else { 0.60 };
        let same = b.dock.veil == veil;
        b.dock.veil = veil;
        if b.on == on { if on && !same { self.dock_draw(i) } return }
        b.on = on;
        if still { b.trim(tw) }
        if on {
            self.dock_draw(i);
            let d = &self.bays[i].dock;
            self.bays[i].slide(&self.g, true);
            d.show(true);
            self.strip(d.hwnd, true, true);
        } else {
            if i == self.cur { self.tip.show(false); self.hover_close() }
            self.bays[i].slide(&self.g, false);
            timer(self.ctl, T::DockHide, 260);
        }
    }
    fn foreground(&mut self, h: HWND) {
        if self.active != h { self.active = h; self.go() }
        tray::front();
        crate::rest::look();
        self.used(h);
        self.answer(h);
        if !self.stays(h) { self.fly_close() }
        self.follow(h);
        self.lang_up();
        // o aplicatie cere un fisier: alegem in fereastra noastra
        if opts::on(S::Picker) { use crate::files::picker; if picker::wanted(h) { picker::start(h) } else if let Some(p) = picker::above(h) { sys::activate(p) } }
        unsafe {
            if sys::is_desktop(h) {
                // dupa Win+D desktopul vine in fata: punem widgeturile inapoi peste el
                for k in DESK {
                    let w = self.glass(k).unwrap().hwnd;
                    let (mut c, mut above) = (GetTopWindow(None).unwrap_or_default(), false);
                    while !c.is_invalid() && c != w { if c == h { above = true; break } c = GetWindow(c, GW_HWNDNEXT).unwrap_or_default() }
                    if above { let _ = SetWindowPos(w, Some(HWND_TOP), 0, 0, 0, 0, SWP_NOMOVE | SWP_NOSIZE | SWP_NOACTIVATE); }
                }
            } else {
                for k in DESK { let w = self.glass(k).unwrap().hwnd; let _ = SetWindowPos(w, Some(HWND_BOTTOM), 0, 0, 0, 0, SWP_NOMOVE | SWP_NOSIZE | SWP_NOACTIVATE); }
            }
        }
        timer(self.ctl, T::Check, 60);
    }
    /// Fasiile de la marginea ecranului. Windows le coboara uneori sub ferestrele obisnuite desi raman insemnate
    /// „deasupra tuturor”, si atunci mouse-ul nu le mai gaseste; de aceea le ridicam de fiecare data.
    fn strip(&self, h: HWND, on: bool, up: bool) {
        unsafe {
            if !on { let _ = ShowWindow(h, SW_HIDE); return }
            if up { let _ = SetWindowPos(h, Some(HWND_TOPMOST), 0, 0, 0, 0, SWP_NOMOVE | SWP_NOSIZE | SWP_NOACTIVATE | SWP_SHOWWINDOW); } else { let _ = ShowWindow(h, SW_SHOWNOACTIVATE); }
        }
    }
    fn recheck(&mut self) {
        let z: Vec<_> = self.bays.iter().map(|b| (b.mon.id, b.mon.m, b.zone(self.tw))).collect();
        let was = DESK.map(|k| self.seen(k));
        for (b, c) in self.bays.iter_mut().zip(sys::covers(&z)) { b.cov = c }
        // cat te joci, mouse-ul nu trece prin noi, nici cu desktopul la vedere pe alt monitor
        let at = unsafe { MonitorFromWindow(self.active, MONITOR_DEFAULTTONEAREST) };
        let game = !sys::is_desktop(self.active) && self.bays.iter().any(|b| b.mon.id == at && b.cov == Cover::Fullscreen);
        crate::mouse::watch(opts::on(S::Desk) && !game && self.bays.iter().any(|b| desk(b.cov)));
        if self.bays[self.top].cov == Cover::Fullscreen { self.panel_close() }
        for i in 0..self.bays.len() {
            let (c, peek) = (self.bays[i].cov, self.bays[i].peek);
            let has = self.bays[i].has && self.away_to.is_none();
            let up = has && (peek || match hide() { 0 => c == Cover::None, 1 => c != Cover::Fullscreen, _ => false });
            self.dock_show(i, up);
            self.strip(self.bays[i].foot, has && !up, true);
            // sub panoul deschis ramane unde e, ca sa nu ii acopere marginea
            self.strip(self.bays[i].trig, c != Cover::Fullscreen && opts::on(S::Panel), !(self.open && self.top == i));
        }
        let now = DESK.map(|k| self.seen(k));
        if was == now { return }
        self.stat_arm();
        if now[0] && !was[0] { self.draw(K::Clock) }
        if now[1] && !was[1] { self.stat_tick() }
        self.media_tick();
    }
    fn stat_wanted(&self) -> bool { (self.seen(K::Stats) && self.on_widget(K::Stats)) || (self.open && self.tab == 1) }
    fn stat_arm(&self) { if self.stat_wanted() { timer(self.ctl, T::Stats, opts::n(S::Every) as u32 * 1000) } else { stop(self.ctl, T::Stats) } }
    fn stat_tick(&mut self) {
        if !self.stat_wanted() { return }
        let (p, see) = (self.open && self.tab == 1, opts::n(S::See));
        self.st.blind = !p && see & 2 == 0;
        self.st.drives(see);
        self.st.sample(p);
        // un disc scos sau pus intre timp
        if self.tall.is_none() && self.stat_h() != self.stats.h { self.stats_fit() }
        crate::mem("stats");
        if self.seen(K::Stats) { self.draw(K::Stats) }
        if p { self.draw(K::Panel) }
        self.stat_arm();
    }
    fn minute(&mut self) {
        // un program oprit cu forta nu mai apuca sa-si ia semnul
        if !(self.tags.is_empty() && self.runs.is_empty()) && badge::tidy() { self.tags_up(); self.runs_up() }
        self.gear_up();
        if !self.cfg.tray.is_empty() { self.near_up() }
        let t = unsafe { GetLocalTime() };
        timer(self.ctl, T::Minute, (60 - t.wSecond as u32) * 1000 - t.wMilliseconds as u32 + 30);
        let free = self.bays.iter().any(|b| b.cov != Cover::Fullscreen);
        if self.mins % 30 == 0 && free { self.weather() }
        self.mins += 1;
        self.news_minute();
        if free { self.draw(K::Dock); self.draw(K::Clock); self.recheck() }
    }
    // ---------- versiunile noi ----------
    fn news_ask(&mut self) {
        if self.asking { return }
        self.asking = true;
        self.looked = tick();
        std::thread::spawn(|| post(Ui::Found(update::check())));
    }
    /// La doua minute dupa pornire, apoi de doua ori pe zi. Cartonasul asteapta pana nu mai e nimic pe tot ecranul.
    fn news_minute(&mut self) {
        // primul minut se poate incheia imediat: abia la al treilea a trecut sigur unul intreg, deci cea veche nu mai trebuie
        if self.mins == 3 { std::thread::spawn(update::tidy); }
        if !opts::on(S::Check) || self.mins < 3 { return }
        if self.looked == 0 || tick() - self.looked > 12 * 3_600_000 { self.news_ask() }
        let wait = |v: &str| self.cfg.later.as_ref().is_some_and(|l| l.0 == v && sys::now() < l.1);
        if matches!(self.news, News::None) && self.bays.iter().all(|b| b.cov != Cover::Fullscreen) && self.found.as_ref().is_some_and(|n| !wait(&n.ver)) { self.news_show(News::Ask) }
    }
    /// Prima data dupa o schimbare de versiune: a mers sau s-a intors cea veche?
    fn news_first(&mut self) {
        if !matches!(self.news, News::None) { return }
        let Some(v) = self.cfg.tried.take() else { return };
        let ok = v == update::ver();
        if !ok { self.cfg.later = Some((v, sys::now() + 30 * 86400)) }
        self.cfg.save();
        self.news_show(if ok { News::Done } else { News::Fail("The new one didn't start, so the old one is back.") });
    }
    fn news_found(&mut self, r: std::result::Result<Option<update::New>, ()>) {
        self.asking = false;
        self.asked_ok = Some(r.is_ok());
        // fara internet: mai intrebam peste o jumatate de ora
        match r { Ok(n) => self.found = n, Err(()) => self.looked = tick().saturating_sub(23 * 1_800_000).max(1) }
        if std::mem::take(&mut self.eager) { if self.found.is_some() { self.news_act(1) } else if self.asked_ok == Some(false) { self.news_show(News::Fail("GitHub didn't answer. Try again in a moment.")) } }
    }
    fn news_act(&mut self, n: u8) {
        let ver = self.found.as_ref().map_or_else(update::ver, |n| n.ver.clone());
        match n {
            0 => self.news_ask(),
            1 => {
                let Some(n) = self.found.clone() else { return };
                if matches!(self.news, News::Busy(_) | News::Start) { return }
                self.cfg.tried = Some(n.ver.clone());
                self.cfg.later = None;
                self.cfg.save();
                self.news_show(News::Busy(0));
                std::thread::spawn(move || {
                    let last = std::cell::Cell::new(0);
                    let r = update::install(&n, |s| match s { update::Step::Got(k) => if tick() - last.get() > 40 { last.set(tick()); post(Ui::Step(update::Step::Got(k))) }, s => post(Ui::Step(s)) });
                    post(Ui::New(r))
                });
            }
            2 => { sys::open(&update::page(&ver)); if matches!(self.news, News::Done) { self.news_close() } }
            3 => { self.cfg.later = Some((ver, sys::now() + 3 * 86400)); self.cfg.save(); self.news_close() }
            4 => { sys::open(&format!("{}releases", update::HOME)); self.news_close() }
            _ => self.news_close(),
        }
    }
    /// Cartonasul sta in coltul din dreapta jos al monitorului principal, deasupra dock-ului daca acesta ajunge pana acolo.
    fn news_show(&mut self, n: News) {
        let new = matches!(self.news, News::None);
        self.news = n;
        let (m, s) = { let b = &self.bays[0].mon; (b.m, b.s) };
        let z = self.bays[0].zone(self.tw);
        if self.news_w.is_none() { self.news_w = window(K::News, WS_EX_NOACTIVATE | WS_EX_NOREDIRECTIONBITMAP | WS_EX_TOPMOST).and_then(|x| Glass::new(&self.g, x, NW, NH, s, 20.)).ok(); }
        let Some(g) = &mut self.news_w else { return };
        g.scale(s);
        let ((w, h), gap) = (g.px(), (12. * s) as i32);
        let (mut x, mut y) = (m.right - w - gap, m.bottom - h - gap);
        if z.right > x - gap && z.bottom > y - gap { if self.side == Side::Right { x = z.left - w - gap } else if self.side == Side::Bottom { y = z.top - h - gap } }
        g.place(x, y, HWND_TOPMOST);
        self.draw(K::News);
        let g = self.news_w.as_ref().unwrap();
        if new { let _ = g.pop(&self.g, true, 260, (1., 1.)); }
        g.show(true);
        stop(self.ctl, T::News);
        if matches!(self.news, News::Done) { timer(self.ctl, T::News, 12_000) }
    }
    fn news_close(&mut self) {
        self.news = News::None;
        if let Some(g) = &self.news_w { let _ = g.pop(&self.g, false, 150, (1., 1.)); }
        timer(self.ctl, T::News, 150);
    }
    fn news_timer(&mut self) {
        match self.news {
            News::None => if let Some(g) = self.news_w.take() { g.show(false); let h = g.hwnd; drop(g); unsafe { let _ = DestroyWindow(h); } },
            // nu dispare de sub mouse
            News::Done => if self.news_w.as_ref().is_some_and(|g| g.hover.is_some()) { timer(self.ctl, T::News, 3_000) } else { self.news_close() },
            _ => {}
        }
    }
    fn weather(&self) {
        if self.cfg.city.is_empty() || !opts::on(S::Sky) || !opts::on(S::Clock) { return }
        let (a, b) = (self.cfg.lat, self.cfg.lon);
        std::thread::spawn(move || if let Some(w) = net::weather(a, b) { post(Ui::Weather(w)) });
    }
    fn pos(&self) -> i64 { self.now.as_ref().map_or(0, |n| { let p = n.pos + if n.playing { (tick() - n.at) as i64 } else { 0 }; if n.len > 0 { p.min(n.len) } else { p } }) }
    fn line(&self) -> Option<usize> { let p = self.pos() + 150; self.lyr.iter().rposition(|l| l.0 <= p) }
    fn on_air(&self) -> bool {
        #[cfg(feature = "probe")]
        if MUTE.load(SeqCst) { return false }
        self.now.as_ref().is_some_and(|n| n.playing)
    }
    /// Nu s-a mai auzit nimic de mult: Windows tine minte si un video oprit de ore intregi.
    fn resting(&self) -> bool { rest() > 0 && !self.on_air() && tick() - self.quiet >= rest() }
    /// Widgeturile care trebuie sa fie pe desktop; cele care vin sau pleaca o fac lin.
    fn widgets(&mut self) {
        for (i, k) in DESK.into_iter().enumerate() {
            let want = self.on_widget(k) && !(k == K::Music && self.resting());
            let g = [&self.clock, &self.stats, &self.music][i];
            if want == (g.shown.get() && !self.out[i]) { continue }
            let _ = g.zoom(&self.g, want, if want { 260 } else { 180 }, (0.5, 0.5), 0.95, 0.7);
            self.out[i] = !want;
            if want { g.show(true) } else { timer(self.ctl, T::Out, 200) }
        }
    }
    fn media_tick(&mut self) {
        let panel = self.open && self.tab == 0;
        let widget = self.seen(K::Music) && self.on_widget(K::Music);
        stop(self.ctl, T::Media);
        self.widgets();
        if !panel && !widget { return }
        if !self.on_air() && !self.resting() && rest() > 0 { timer(self.ctl, T::Media, (self.quiet + rest()).saturating_sub(tick()) as u32 + 50) }
        if panel { self.draw(K::Panel) }
        if widget { self.draw(K::Music) }
        let Some(n) = &self.now else { return };
        let key = format!("{}\u{1}{}", n.title, n.artist);
        if opts::on(S::Lyrics) && self.lyr_for != key && !n.title.is_empty() && !n.artist.is_empty() {
            self.lyr_for = key.clone();
            let (t, a, l) = (n.title.clone(), n.artist.clone(), n.len / 1000);
            std::thread::spawn(move || post(Ui::Lyrics(key, net::lyrics(&t, &a, l))));
        }
        if n.playing {
            let p = self.pos();
            let next = self.lyr.iter().find(|l| l.0 > p + 150).map_or(1000, |l| l.0 - p - 140);
            timer(self.ctl, T::Media, next.clamp(40, 1000) as u32);
        }
    }

    // ---------- dock ----------
    /// Numele si cheia iconitei sub care sta o fereastra.
    fn named(&self, w: &sys::Win) -> Option<(String, String)> {
        if w.aumid == crate::setup::AUMID { return Some(("Abur settings".into(), w.exe.clone())) }
        match apps::of(&self.apps, w) { Some(a) => Some((a.name.clone(), a.id.clone())), None if w.exe.is_empty() => None, None => Some((apps::exe_name(&w.exe), w.exe.clone())) }
    }
    /// Semnele aplicatiilor, chiar si ale celor cu fereastra ascunsa: iconita fixata le arata la fel.
    fn tags_up(&mut self) {
        let old = std::mem::take(&mut self.tags);
        if opts::n(S::Badge) != 2 {
            for t in badge::all() {
                let Some((_, key)) = self.named(&sys::who(HWND(t.h as _))) else { continue };
                // acelasi semn trimis din nou nu mai tresare
                let pix = old.iter().find(|o| o.0 == key && o.1.data == t.pix.data).map_or_else(|| Rc::new(t.pix), |o| o.1.clone());
                self.tags.push((key, pix));
            }
        }
        self.dirty = true;
        self.go();
    }
    fn refresh(&mut self) {
        if badge::tidy() { self.tags_up(); self.runs_up() }
        if self.drag.is_some() { return timer(self.ctl, T::Check, 400) }
        let mut v: Vec<Item> = self.cfg.pins.iter().flatten().map(|p| Item { name: p.name.clone(), key: p.id.clone(), wins: vec![], pinned: true }).collect();
        for w in sys::windows() {
            let Some((name, key)) = self.named(&w) else { continue };
            match v.iter_mut().find(|i| sys::same(&i.key, &key)) { Some(i) => i.wins.push(w.h), None if !opts::on(S::Running) => {} None => v.push(Item { name, key, wins: vec![w.h], pinned: false }) }
        }
        // ordinea aleasa de tine; ce e nou vine la coada, in ordinea in care a aparut
        let old: HashMap<String, usize> = self.items.iter().enumerate().map(|(n, i)| (i.key.clone(), n)).collect();
        let set: HashMap<&String, usize> = self.cfg.order.iter().enumerate().map(|(n, k)| (k, n)).collect();
        v.sort_by_key(|i| set.get(&i.key).copied().unwrap_or(if i.pinned { 5000 } else { 6000 + old.get(&i.key).copied().unwrap_or(999) }));
        for i in &mut v { i.wins.sort_by_key(|h| h.0 as usize) }
        if v == self.items { return }
        self.calls.retain(|h| v.iter().any(|i| i.wins.iter().any(|w| w.0 as isize == *h)));
        let mut old: HashMap<String, (Item, Mv)> = std::mem::take(&mut self.items).into_iter().zip(std::mem::take(&mut self.mv)).map(|x| (x.0.key.clone(), x)).collect();
        // ce exista isi pastreaza locul si aluneca; ce e nou creste din nimic; ce a disparut se stinge
        self.mv = v.iter().enumerate().map(|(i, x)| old.remove(&x.key).map_or(Mv { x: i as f32 * cell(), p: 1., ..Default::default() }, |o| o.1)).collect();
        self.gone.extend(old.into_values());
        self.items = v;
        self.press = None;
        self.want_icons(self.items.iter().map(|i| i.key.clone()).collect(), 32);
        self.dock_fit();
        self.sharpen();
        self.homes();
        self.dirty = true;
        self.go();
        self.hover_again();
    }
    /// O fereastra te cheama (`on`) sau si-a schimbat doar titlul. Semnul ramane pana o deschizi.
    fn call(&mut self, h: HWND, on: bool) {
        #[cfg(feature = "probe")]
        crate::log(&format!("cheama {:?} {on}", h.0));
        let h = unsafe { GetAncestor(h, GA_ROOTOWNER) };
        if !on || !opts::on(S::Call) || h == unsafe { GetAncestor(GetForegroundWindow(), GA_ROOTOWNER) } { return }
        let Some(i) = self.items.iter().position(|i| i.wins.contains(&h)) else { return };
        // un singur salt, apoi lumina sta aprinsa fara sa mai miste ceva
        if self.calls.insert(h.0 as isize) { self.mv[i].hv = -170.; self.go(); if self.hov.on { self.draw(K::Hover) } }
    }
    /// Ai deschis-o.
    fn answer(&mut self, h: HWND) {
        let h = unsafe { GetAncestor(h, GA_ROOTOWNER) };
        if self.calls.remove(&(h.0 as isize)) { self.go(); if self.hov.on { self.draw(K::Hover) } }
    }
    /// Latimea tinta a dock-ului; fereastra lui e mai lata si nu se misca niciodata.
    fn dock_fit(&mut self) {
        self.tw = self.dock_len();
        let low = panel_low();
        for (i, b) in self.bays.iter_mut().enumerate() {
            b.has = i == 0 || opts::n(S::Mons) == 0;
            b.settle(&self.g, self.side, self.dw, self.tw, !self.moving);
            b.strips(low);
        }
        timer(self.ctl, T::Room, 250);
    }
    /// Dockul intreg care nu se ascunde isi cere locul. Abia dupa ce s-a linistit: fiecare schimbare misca toate
    /// ferestrele maximizate.
    fn room(&mut self) {
        stop(self.ctl, T::Room);
        let (tw, on) = (self.tw, full() && hide() == 1);
        for b in &mut self.bays { let a = (on && b.has).then(|| b.zone(tw)); b.keep(a) }
    }
    fn homes(&self) {
        let mut h = HOME.lock().unwrap();
        h.clear();
        for b in self.bays.iter().filter(|b| b.has) { for (i, it) in self.items.iter().enumerate() {
            let rc = self.icon_at(b, i, false);
            h.extend(it.wins.iter().map(|w| (w.0 as isize, b.mon.id.0 as isize, rc)));
        } }
    }
    /// S-a schimbat ceva in dock: porneste miscarea. Cat e ascuns, totul sare direct la loc.
    fn go(&mut self) {
        if !self.moving { self.moving = true; self.then = std::time::Instant::now() }
        if !self.bays.iter().any(|b| b.on) { self.step(10.); self.moving = false; self.rest() }
    }
    fn frame(&mut self) {
        let dt = self.then.elapsed().as_secs_f32();
        if dt < 0.0055 { return }
        // cand totul merge mai repede, timpul curge mai repede; fara animatii ajunge totul la loc dintr-odata
        let run = |dt: f32| if opts::pace() > 0. { dt.min(0.032) / opts::pace() } else { 10. };
        #[cfg(feature = "probe")]
        if dt > 0.014 && dt < 1. { crate::log(&format!("cadru {}: {:.0} ms", tick(), dt * 1000.)) }
        self.then = std::time::Instant::now();
        if self.menu.live { self.start_step(run(dt)) }
        if self.hov.live { self.hover_step(run(dt)) }
        if self.clips.live { self.clips_step(run(dt)) }
        if !self.glide.is_empty() { self.glided() }
        if !self.moving { return }
        let w = self.dw;
        let busy = self.step(run(dt)) && opts::pace() > 0.;
        if self.dw != w { for b in &mut self.bays { b.sit(false) } }
        if !busy { self.moving = false; self.rest() }
        if busy || self.dirty { self.dirty = false; self.draw(K::Dock) }
    }
    fn rest(&mut self) { for b in &mut self.bays { b.sit(true); b.trim(self.tw) } }
    /// Muta totul cu `dt` secunde; spune daca mai e ceva de miscat.
    fn step(&mut self, dt: f32) -> bool {
        let k = |t: f32| 1. - (-dt / t).exp();
        let held = self.drag.as_ref().filter(|d| d.on).map(|d| d.i);
        let snap = dt > 1.;
        let hover = self.dock().hover;
        let mut busy = false;
        for i in 0..self.mv.len() {
            let it = &self.items[i];
            let ready = self.face(&it.key).is_some();
            let (now, mark) = (it.wins.contains(&self.active), opts::n(S::Mark));
            let bar = if it.wins.is_empty() || mark == 2 { 0. } else if now && mark == 0 { 16. } else if mark == 0 { 5. } else { 4. };
            let lit = (held.is_none() && hover == Some(Act::Item(i))) as i32 as f32;
            let p = if self.press == Some(i) && held.is_none() { 0.84 } else { 1. };
            let call = it.wins.iter().any(|w| self.calls.contains(&(w.0 as isize))) as i32 as f32;
            let bar = if call > 0. && mark == 0 { 16. } else { bar };
            let tag = self.tags.iter().rev().find(|t| sys::same(&t.0, &it.key)).map(|t| t.1.clone());
            let run = self.runs.iter().rev().find(|r| sys::same(&r.0, &it.key)).map(|r| (r.1, r.2));
            let room = self.slot.is_some_and(|s| i >= s) as usize;
            let m = &mut self.mv[i];
            // pasii mici se vad dintr-odata: o copiere lunga nu tine dockul treaz pana la capat
            match run {
                Some((part, how)) => { m.how = how; if snap || m.rk < 0.02 || (part - m.run).abs() < 0.04 { m.run = part } else { busy |= ease(&mut m.run, part, k(0.11), 0.005) } busy |= ease(&mut m.rk, 1., k(0.08), 0.01) }
                None => busy |= ease(&mut m.rk, 0., k(0.12), 0.01),
            }
            if Some(i) != held { busy |= ease(&mut m.x, (i + room) as f32 * cell(), k(0.055), 0.3) }
            if ready { busy |= ease(&mut m.s, 1., k(0.075), 0.01) }
            busy |= ease(&mut m.bar, bar, k(0.055), 0.2);
            busy |= ease(&mut m.lit, lit, k(0.045), 0.02);
            busy |= ease(&mut m.call, call, k(0.12), 0.01);
            // unul nou creste din nimic, unul schimbat tresare, unul citit se strange
            match tag {
                Some(t) => {
                    if !m.tag.as_ref().is_some_and(|o| Rc::ptr_eq(o, &t)) { m.ts = if m.tag.is_some() { m.ts.min(0.6) } else { 0. }; m.tv = 0.; m.tag = Some(t) }
                    if snap { m.ts = 1.; m.tv = 0. } else { busy |= spring(&mut m.ts, &mut m.tv, 1., 420., 24., dt, 0.004) }
                }
                None if m.tag.is_some() => { m.tv = 0.; busy |= ease(&mut m.ts, 0., k(0.05), 0.03); if m.ts == 0. { m.tag = None } }
                None => {}
            }
            if snap { m.p = p; m.pv = 0.; m.hop = 0.; m.hv = 0. } else {
                busy |= spring(&mut m.p, &mut m.pv, p, 620., 27., dt, 0.003);
                busy |= spring(&mut m.hop, &mut m.hv, 0., 300., 17., dt, 0.1);
            }
        }
        self.gone.retain_mut(|g| { ease(&mut g.1.s, 0., k(0.05), 0.03); g.1.s > 0. });
        busy |= !self.gone.is_empty();
        busy |= self.near_step(k(0.07));
        if self.dw != self.tw { busy |= ease(&mut self.dw, self.tw, k(0.07), 0.3); for b in &mut self.bays { b.grow(self.dw) } self.dirty = true }
        if busy { self.dirty = true }
        busy
    }
    fn drag_move(&mut self, x: f32, held: bool) {
        if !held { return self.drag_end() }
        let n = self.items.len();
        let (lead, size) = (self.lead(), cell());
        let Some(d) = &mut self.drag else { return };
        d.x = x;
        if !d.on {
            if (x - d.x0).abs() < 6. { return }
            d.on = true;
            self.bays[self.cur].dock.hover = None;
            self.tip.show(false);
            stop(self.ctl, T::Show);
        }
        let to = ((x - d.grab - lead) / size).round().clamp(0., n as f32 - 1.) as usize;
        if to != d.i {
            let it = self.items.remove(d.i); self.items.insert(to, it);
            let a = self.mv.remove(d.i); self.mv.insert(to, a);
            d.i = to;
        }
        self.mv[d.i].x = (x - d.grab - lead).clamp(-6., (n as f32 - 1.) * size + 6.);
        self.press = None;
        self.dirty = true;
        self.go();
    }
    fn drag_end(&mut self) {
        unsafe { let _ = ReleaseCapture(); }
        let moved = self.drag.take().is_some_and(|d| d.on);
        self.down = None;
        if moved {
            let mut o: Vec<String> = self.items.iter().map(|i| i.key.clone()).collect();
            o.extend(self.cfg.order.iter().filter(|k| !self.items.iter().any(|i| &i.key == *k)).cloned().collect::<Vec<_>>());
            self.cfg.order = o;
            self.cfg.save();
        }
        self.press = None;
        self.homes();
        self.dirty = true;
        self.go();
    }
    /// Una venita odata nu se mai pierde. Cele care n-au venit se cer iar, tot mai rar, apoi cand mai deschizi Start.
    fn icons_came(&mut self, v: Vec<(String, Option<Pix>)>) {
        for (k, p) in v {
            if p.is_some() { self.lost.remove(&k); self.icons.insert(k, p); continue }
            self.icons.entry(k.clone()).or_insert(None);
            let n = self.lost.entry(k).or_insert(0); *n = n.saturating_add(1);
        }
        if let Some(ms) = self.lost.values().min().and_then(|n| [2_000, 10_000, 60_000, 300_000].get(*n as usize - 1)) { timer(self.ctl, T::Again, *ms) }
    }
    pub fn icons_again(&mut self) {
        stop(self.ctl, T::Again);
        let mut by: HashMap<u8, Vec<String>> = HashMap::new();
        for k in self.lost.keys() { if self.asked.remove(k) { let (d, k) = plain(k); by.entry(d).or_default().push(k.into()) } }
        for (d, k) in by { if d > 0 { self.want_icons(k, d) } else { self.sharpen() } }
    }
    fn want_icons(&mut self, keys: Vec<String>, dip: u8) {
        let k: Vec<String> = keys.into_iter().filter(|k| self.asked.insert(sized(k, dip))).collect();
        if k.is_empty() { return }
        let px = (dip as f32 * self.big()) as i32;
        let mut up = true;
        std::thread::spawn(move || for k in k.chunks(40) {
            // ajutorul nu porneste deloc: restul nu mai asteapta si ei degeaba
            let mut v = if up { apps::ask_icons(k.to_vec(), px) } else { vec![] };
            up &= !v.is_empty();
            // fara raspuns aratam litera, nu un loc gol
            for k in k { if !v.iter().any(|x| x.0 == *k) { v.push((k.clone(), None)) } }
            post(Ui::Icons(v.into_iter().map(|x| (sized(&x.0, dip), x.1)).collect()))
        });
    }
    fn tooltip(&mut self, k: K) {
        let Some(a) = self.glass(k).and_then(|g| g.hover) else { return self.tip.show(false) };
        let t = match a {
            Act::Start => "Start".into(), Act::Find => format!("Search   {}", self.hot).trim().to_string(),
            Act::Tray => "System tray".into(), Act::Quick => "Volume and connections".into(), Act::Clock => "Calendar".into(),
            Act::Item(i) => self.items[i].name.clone(),
            Act::Ico(i) => self.ico.get(i).map(|x| x.tip.clone()).unwrap_or_default(),
            Act::Near(i) => self.near.get(i).map(|x| x.1.tip.clone()).unwrap_or_default(),
            Act::Desk(i) => self.desks.names.get(i).cloned().unwrap_or_default(),
            Act::Lang => self.lang_now().map(|l| l.name.clone()).unwrap_or_default(),
            Act::Batt => self.batt.map(|b| b.words()).unwrap_or_default(),
            _ if k == K::Cal => self.quick().into_iter().find(|b| b.2 == a).map(|b| match b.3 { Some(on) => format!("{} {}", b.1, if on { "on" } else { "off" }), None => b.1.into() }).unwrap_or_default(),
            _ => String::new(),
        };
        let own = matches!(a, Act::Item(_)) && k == K::Dock;
        // in locul numelui, ferestrele aplicatiei
        if k == K::Dock && self.hover_next(if let Act::Item(i) = a { Some(i) } else { None }) { return self.tip.show(false) }
        // sub panoul deschis nu mai punem eticheta butonului care l-a deschis
        if t.is_empty() || (own && !opts::on(S::Names)) || (k == K::Dock && self.fly.is_some()) { return self.tip.show(false) }
        self.tip_at(k, a, &t);
    }
    /// Scrie eticheta; spune cat e de lata.
    fn tip_say(&mut self, s: f32, t: &str) -> f32 {
        let w = (self.g.measure(t, 12.5, 500) + 24.).ceil().min(420.);
        self.tip.scale(s);
        let _ = self.tip.size(w, 28.);
        self.tip.draw(&self.g, |c| c.text(t, r(8., 0., w - 16., 27.), 12.5, 500, WHITE, Al::C));
        w
    }
    /// Langa dock, in dreptul punctului `c` de pe lungul lui.
    fn tip_by(&mut self, c: i32, t: &str) {
        let s = self.dock().s;
        let w = self.tip_say(s, t);
        let (x, y) = self.bays[self.cur].perch(self.tw, c, (w * s) as i32, (28. * s) as i32, (8. * s) as i32);
        self.tip.place(x, y, HWND_TOPMOST);
        self.tip.show(true)
    }
    fn tip_at(&mut self, k: K, a: Act, t: &str) {
        let g = self.glass(k).unwrap();
        let s = g.s;
        let (b, rc) = (g.rect(), g.hits.iter().find(|h| h.1 == a).map(|h| h.0));
        let Some(rc) = rc else { return };
        if k == K::Dock { return self.tip_by(if self.bays[self.cur].side.up() { b.top + ((rc.y + rc.h / 2.) * s) as i32 } else { b.left + ((rc.x + rc.w / 2.) * s) as i32 }, t) }
        let w = self.tip_say(s, t);
        let m = self.bays[self.bay_at(mid(b))].mon.m;
        let x = (b.left + ((rc.x + rc.w / 2. - w / 2.) * s) as i32).clamp(m.left + 4, m.right - (w * s) as i32 - 4);
        self.tip.place(x, b.top + ((rc.y.max(0.) - 30.) * s) as i32, HWND_TOPMOST);
        self.tip.show(true);
    }

    // ---------- panourile de deasupra dock-ului ----------
    fn fly_open(&mut self, k: K) {
        let (was, i) = (self.fly, self.here());
        self.fly_close(); self.hover_close();
        self.start_close(true);
        if was == Some(k) && self.pop == i { return }
        self.pop = i;
        self.tip.show(false);
        self.fly = Some(k);
        self.away = 0;
        self.stay = None;
        if k == K::Icons { tray::OPEN.store(true, SeqCst); self.icons_fill() } else if k == K::Cal {
            self.month = 0;
            let more = opts::on(S::CalBtn);
            let _ = self.cal.size(280., if more { 288. } else { 246. });
            if more {
                self.end = sound::out();
                self.mic = sound::mic();
                self.level();
                std::thread::spawn(|| post(Ui::Radio(sound::radio())));
            }
            self.fly_place(k, Act::Clock)
        } else if k == K::Wx { self.sky_place() } else {
            self.end = sound::out();
            self.mic = sound::mic();
            self.level();
            self.sound_fit();
            self.glow_ask();
            std::thread::spawn(|| unsafe {
                let _ = windows::Win32::System::Com::CoInitializeEx(None, windows::Win32::System::Com::COINIT_MULTITHREADED);
                post(Ui::Sound(sound::devs()));
                post(Ui::Radio(sound::radio()));
            });
        }
        let g = match k { K::Icons => &self.icons_w, K::Cal => &self.cal, K::Wx => &self.wx, _ => &self.sound_w };
        let _ = g.fade(&self.g, 140);
        g.show(true);
        timer(self.ctl, T::Fly, 200);
    }
    fn fly_close(&mut self) {
        let Some(k) = self.fly.take() else { return };
        tray::OPEN.store(false, SeqCst);
        stop(self.ctl, T::Fly);
        self.stay = None;
        self.haul_off(k);
        self.tip.show(false);
        let g = self.glass(k).unwrap();
        g.hover = None;
        g.show(false);
        // cardul e mare si se deschide rar
        if k == K::Wx { g.free() }
        self.ico.clear();
        self.end = None; self.mic = None; self.down = None;
        timer(self.ctl, T::Trim, 5_000);
    }
    /// Panoul sta centrat pe butonul lui, cu marginea de jos lipita de dock.
    fn fly_place(&mut self, k: K, a: Act) {
        let y = &self.bays[self.pop];
        let (z, d, up) = (y.zone(self.tw), &y.dock, y.side.up());
        let c = d.hits.iter().find(|h| h.1 == a).map_or(0., |h| if up { h.0.y + h.0.h / 2. } else { h.0.x + h.0.w / 2. });
        let c = if up { z.top } else { z.left } + (c * d.s) as i32;
        let big = self.spot().1;
        let g = self.glass(k).unwrap();
        g.scale(big);
        let (w, h) = g.px();
        let (x, y) = self.bays[self.pop].perch(self.tw, c, w, h, (8. * big) as i32);
        self.glass(k).unwrap().place(x, y, HWND_TOPMOST);
        self.draw(k);
    }
    fn icons_fill(&mut self) {
        // cele trase langa ceas nu mai stau si aici
        self.ico = tray::list().into_iter().filter(|x| !self.near.iter().any(|n| n.1.is(x))).collect();
        let n = self.ico.len().max(1);
        let (cols, rows) = (n.min(6) as f32, n.div_ceil(6) as f32);
        let _ = self.icons_w.size(if self.ico.is_empty() { 180. } else { cols * ICO + 16. }, rows * ICO + 16.);
        self.fly_place(K::Icons, Act::Tray);
    }
    fn sound_fit(&mut self) {
        let _ = self.sound_w.size(SND, 66. + if self.glow_now().is_some() { 40. } else { 0. } + self.devs.len() as f32 * 36. + if self.devs.is_empty() { 0. } else { 12. } + self.tiles().len().div_ceil(2) as f32 * 46. + 8.);
        self.fly_place(K::Sound, Act::Quick);
    }
    /// Taste sau rotita: schimba volumul si arata indicatorul nostru. 0 = pornit/oprit.
    fn nudge(&mut self, d: f32) {
        if self.end.is_none() { self.end = sound::out() }
        let Some(x) = &self.end else { return };
        let n = opts::n(S::VolStep) as f32;
        if d == 0. { x.set_mute(!x.mute()) } else { x.set((((x.vol() * 100. / n).round() + d) * n / 100.).clamp(0., 1.)) }
        self.level();
        if self.fly == Some(K::Sound) { return }
        self.say = None;
        self.osd();
    }
    /// Indicatorul de jos: volumul, sau ce tocmai s-a facut.
    fn osd(&mut self) {
        let b = &self.bays[self.here()];
        let (m, s, z) = (b.mon.m, b.mon.s, b.zone(self.tw));
        let low = if b.on && b.side == Side::Bottom { m.bottom - z.top + (8. * s) as i32 } else { (28. * s) as i32 };
        self.vol_w.scale(s);
        let (w, h) = self.vol_w.px();
        self.vol_w.place((m.left + m.right - w) / 2, m.bottom - h - low, HWND_TOPMOST);
        self.draw(K::Vol);
        self.vol_w.show(true);
        timer(self.ctl, T::Osd, 1300);
    }
    fn volume(&mut self, v: f32) { if let Some(e) = &self.end { e.set(v) } self.level() }
    /// Citeste volumul real; il pot schimba si tastele sau alte programe.
    fn level(&mut self) {
        let n = (self.end.as_ref().map_or(0., |e| e.vol()), self.end.as_ref().is_some_and(|e| e.mute()), self.mic.as_ref().is_some_and(|e| e.mute()));
        if n != self.lvl { self.lvl = n; if self.fly == Some(K::Sound) { self.draw(K::Sound) } else { self.quick_draw() } }
    }
    /// Butoanele de sub calendar: semnul, numele, ce face si daca e pornit. Cele pe care PC-ul nu le are lipsesc.
    fn quick(&self) -> Vec<(char, &'static str, Act, Option<bool>)> {
        let r = &self.radio;
        let mut v = vec![];
        if r.wifi.is_some() || !r.told { v.push(('\u{E701}', "Wi-Fi", Act::Wifi, r.wifi)) } else { v.push(('\u{E839}', "Network", Act::Net, None)) }
        if r.bt.is_some() || !r.told { v.push(('\u{E702}', "Bluetooth", Act::Bt, r.bt)) }
        if self.mic.is_some() { v.push((if self.lvl.2 { '\u{EC54}' } else { '\u{E720}' }, "Microphone", Act::Mic, Some(!self.lvl.2))) }
        if r.quiet.is_some() || !r.told { v.push(('\u{E708}', "Do not disturb", Act::Quiet, r.quiet)) }
        v.push(('\u{F3E2}', "Receiving files", Act::Recv, Some(opts::on(S::Beam))));
        v.push(('\u{E713}', "Windows settings", Act::Sets, None));
        v
    }
    fn quick_draw(&mut self) { if self.fly == Some(K::Cal) { self.draw(K::Cal); self.tooltip(K::Cal) } }
    fn tiles(&self) -> Vec<(char, &'static str, Act, bool)> {
        let mut v = vec![];
        if self.mic.is_some() { v.push(if self.lvl.2 { ('\u{EC54}', "Mic off", Act::Mic, false) } else { ('\u{E720}', "Mic", Act::Mic, true) }) }
        if let Some(on) = self.radio.bt { v.push(('\u{E702}', "Bluetooth", Act::Bt, on)) }
        if let Some(on) = self.radio.wifi { v.push(('\u{E701}', "Wi-Fi", Act::Wifi, on)) }
        v.push(('\u{E9E9}', "Per app", Act::Mixer, false));
        v.push(('\u{E713}', "Settings", Act::Sets, false));
        v
    }
    fn launch(&mut self, i: usize) { if opts::on(S::Bounce) { self.mv[i].hv = -190.; self.go() } sys::open(&apps::path(&self.items[i].key)) }
    fn click(&mut self, i: usize) {
        self.hover_close();
        let w = self.items[i].wins.clone();
        let fg = unsafe { GetForegroundWindow() };
        match w.iter().position(|h| *h == fg) {
            _ if w.is_empty() => self.launch(i),
            Some(_) if w.len() == 1 && !opts::on(S::Again) => {}
            Some(_) if w.len() == 1 => unsafe { let _ = ShowWindowAsync(w[0], SW_MINIMIZE); },
            Some(p) => self.raise(w[(p + 1) % w.len()]),
            None => self.raise(w[0]),
        }
    }
    fn item_menu(&mut self, i: usize) {
        self.tip.show(false); self.hover_close();
        let it = self.items[i].clone();
        let face = self.face(&it.key).flatten().cloned();
        let mut m: Vec<Row> = it.wins.iter().map(|h| Row { on: *h == self.active, pic: face.clone(), ..menu::it(&sys::title_of(*h).chars().take(160).collect::<String>(), '\u{ECAA}') }).collect();
        let n = m.len();
        if n > 0 { m.push(gap()) }
        let b = m.len();
        m.push(menu::it("Open new window", '\u{E78B}'));
        m.push(if it.pinned { menu::it("Unpin from dock", '\u{E77A}') } else { menu::it("Keep in dock", '\u{E718}') });
        if n > 0 { m.push(menu::it(if n > 1 { "Close all windows" } else { "Close" }, '\u{E711}')) }
        match self.dock_pick(m) {
            Some(x) if x < n => self.raise(it.wins[x]),
            Some(x) if x == b => self.launch(i),
            Some(x) if x == b + 1 => {
                let p = self.cfg.pins.get_or_insert_default();
                if it.pinned { p.retain(|p| p.id != it.key) } else { p.push(Pin { name: it.name, id: it.key.clone() }) }
                self.cfg.save();
                self.unkept(&it.key);
                self.refresh();
            }
            Some(_) => for h in it.wins { unsafe { let _ = PostMessageW(Some(h), WM_CLOSE, WPARAM(0), LPARAM(0)); } },
            None => {}
        }
    }
    fn main_menu(&mut self) {
        let w = |k, s, c| Row { on: self.on_widget(k), ..menu::it(s, c) };
        let m = vec![menu::it("Abur settings", '\u{E713}'), menu::it("Task Manager", '\u{E9D9}'), gap(), w(K::Clock, "Clock and weather", '\u{E823}'), w(K::Stats, "PC stats", '\u{E950}'), w(K::Music, "Music", '\u{E8D6}'), gap(), menu::it("Quit Abur", '\u{E7E8}')];
        match self.dock_pick(m) {
            Some(0) => crate::setup::open(""),
            Some(1) => crate::task::open(),
            Some(n @ 3..=5) => self.toggle([K::Clock, K::Stats, K::Music][n - 3]),
            Some(7) => self.quit = true,
            _ => {}
        }
    }
    fn widget_menu(&mut self, k: K) {
        let right = opts::n(at_of(k)) != 0;
        let mut m = vec![menu::it("Hide", '\u{ED1A}'), if right { menu::it("Move to the left", '\u{E72B}') } else { menu::it("Move to the right", '\u{E72A}') }];
        if k == K::Clock { m.push(menu::it("Change city", '\u{E707}')) }
        let all = if k == K::Stats { crate::stats::sights() } else { vec![] };
        let see = opts::n(S::See);
        if !all.is_empty() { m.push(gap()); m.extend(all.iter().map(|a| Row { on: see & a.0 != 0, ..menu::it(&a.1, match a.0 { 1 => '\u{E950}', 2 => '\u{E7F4}', 4 => '\u{E964}', _ => '\u{EDA2}' }) })) }
        m.extend([gap(), menu::it("Abur settings", '\u{E713}')]);
        let n = m.len() - 1;
        match menu::pick(&self.g, self.ctl, m, false) { Some(0) => self.toggle(k), Some(1) => self.tune(at_of(k), !right as i32), Some(x) if x == n => crate::setup::open("widgets"), Some(x) if k == K::Stats => self.tune(S::See, crate::stats::flip(see, all[x - 3].0, &all)), Some(2) => self.search_open(true), _ => {} }
    }
    fn toggle(&mut self, k: K) {
        if k == K::Music { self.quiet = tick() }
        self.tune(of(k), !self.on_widget(k) as i32);
    }

    // ---------- panoul de sus ----------
    fn panel_open(&mut self) {
        let i = self.here();
        if self.open && self.top == i { return }
        (self.open, self.top) = (true, i);
        let (m, s) = (self.bays[i].mon.m, self.bays[i].mon.s);
        self.panel.scale(s);
        if self.tab == 1 { self.st.sample(true); tools::clean(false) }
        if let n @ 1.. = opts::n(S::PanelTab) { self.tab = n as u8 - 1 }
        self.tab = self.tab.min(2);
        if self.tab == 2 { self.vid.peek() }
        self.low = panel_low();
        (self.panel.pad, self.panel.foot) = if self.low { (0., 10.) } else { (10., 0.) };
        self.draw(K::Panel);
        self.panel.place((m.left + m.right) / 2 - (PW * s / 2.) as i32, if self.low { m.bottom - ((PH + 10.) * s) as i32 } else { m.top }, HWND_TOPMOST);
        let _ = if self.low { self.panel.slide(&self.g, PH + 10., 0., 420) } else { self.panel.slide(&self.g, -PH, 10., 420) };
        self.panel.show(true);
        self.stat_arm(); self.media_tick();
        timer(self.ctl, T::Leave, 700);
    }
    fn panel_close(&mut self) {
        if !self.open { return }
        self.open = false; self.sure = false; self.panel.hover = None;
        let _ = if self.low { self.panel.slide(&self.g, 0., PH + 22., 300) } else { self.panel.slide(&self.g, 10., -PH - 12., 300) };
        timer(self.ctl, T::Hide, 320);
        self.stat_arm(); self.media_tick();
    }

    // ---------- cautare ----------
    /// Panoul in care se scrie acum: cautarea, meniul Start sau istoricul clipboardului.
    fn field(&self) -> &Glass { match self.host { K::Start => &self.start, K::Clips => &self.clips_w, _ => &self.search } }
    fn leave(&mut self, back: bool) { match self.host { K::Start => self.start_close(back), K::Clips => self.clips_close(back), _ => self.search_close() } }
    fn search_open(&mut self, city: bool) {
        self.start_close(false); self.clips_close(false); self.fly_close();
        self.pop = self.here();
        self.host = K::Search;
        self.city = city; self.city_msg = ""; self.q.clear(); self.files.clear(); self.pages = vec![]; self.res.clear(); self.sel = 0;
        self.panel_close();
        self.search.scale(self.spot().1);
        let _ = self.search.size(SW_, 60.);
        self.draw(K::Search);
        self.search_place();
        let _ = self.search.fade(&self.g, 140);
        self.search.show(true);
        self.off = 0.; self.lit = true; self.idle = 0; self.blink();
        sys::front(self.search.hwnd);
    }
    fn search_place(&self) {
        let (m, s) = self.spot();
        self.search.place((m.left + m.right) / 2 - (SW_ * s / 2.) as i32, m.top + (m.bottom - m.top) / 4, HWND_TOPMOST);
    }
    fn search_close(&mut self) { stop(self.ctl, T::Blink); if self.pull { self.let_go() } tools::GEN.fetch_add(1, SeqCst); self.search.show(false); self.armed = None; self.far = false; self.files.clear(); self.res.clear(); self.pages_off(); self.faces_off() }
    fn pages_off(&mut self) { pages::stop(); self.pages = vec![] }
    fn typed(&mut self, c: u16, shift: bool) {
        let new = match c {
            1 => { self.q.all(); false }
            3 | 24 => {
                let t = self.q.picked();
                if t.is_empty() || !sys::copy(self.field().hwnd, t) { return }
                c == 24 && self.q.del(To::Left)
            }
            22 => sys::clipboard().is_some_and(|t| self.q.paste(&t)),
            25 => self.q.back(true),
            26 => self.q.back(shift),
            8 => self.q.del(To::Left),
            127 => self.q.del(To::WordLeft),
            0..=31 => return,
            _ => self.q.typed(c),
        };
        self.edited(new);
    }
    fn blink(&self) { let t = unsafe { GetCaretBlinkTime() }; if t != u32::MAX && t > 0 { timer(self.ctl, T::Blink, t) } }
    fn field_w(&self) -> f32 { if self.host == K::Start { start::wide() - FX - 24. } else if self.host == K::Clips { clips::LW - FX - 24. } else if self.city_msg.is_empty() { SW_ - FX - 24. } else { 230. } }
    /// Pozitia din text de sub mouse.
    fn under(&self, l: isize) -> usize { self.q.snap(self.g.index(&self.q.s, self.field().pt(l).0 - FX + self.off, 19., 500)) }
    fn let_go(&mut self) { self.pull = false; unsafe { let _ = ReleaseCapture(); } }
    /// Dupa orice miscare: cursorul ramane aprins si la vedere; daca s-a schimbat textul, cautam iar.
    fn edited(&mut self, new: bool) {
        #[cfg(feature = "probe")]
        crate::log(&format!("camp [{}] {:?}", self.q.s, self.q.sel()));
        if new { self.sel = 0; self.files.clear(); pages::still(&mut self.pages, &self.q.s); self.far = false; self.armed = None; self.city_msg = ""; }
        self.lit = true; self.idle = 0; self.blink();
        let (x, all, w) = (self.g.caret(&self.q.s, self.q.cur, 19., 500), self.g.measure(&self.q.s, 19., 500), self.field_w());
        if x - self.off > w - 2. { self.off = x - w + 2. }
        if x < self.off { self.off = x - 60. }
        self.off = self.off.min(all - w + 2.).max(0.);
        if !new { self.draw(self.host); return }
        if self.host == K::Clips { return self.clips_fill() }
        if !self.city && opts::on(S::InFiles) && self.q.s.trim().chars().count() >= 2 { tools::find(self.q.s.trim().to_string()) } else { tools::GEN.fetch_add(1, SeqCst); }
        if !self.city && opts::n(S::InPages) < 2 && self.q.s.trim().chars().count() >= 2 { pages::find(self.q.s.trim().to_string(), (24. * self.field().s).round() as u32) } else { self.pages_off() }
        self.results();
    }
    fn field_menu(&mut self) {
        let (some, full) = (!self.q.picked().is_empty(), !self.q.s.is_empty());
        let mut m: Vec<(&str, u16, char)> = vec![];
        if self.q.can() { m.push(("Undo", 26, '\u{E7A7}')) }
        if some { m.extend([("Cut", 24, '\u{E8C6}'), ("Copy", 3, '\u{E8C8}')]) }
        m.push(("Paste", 22, '\u{E77F}'));
        if some { m.push(("Delete", 8, '\u{E74D}')) }
        if full { m.push(("Select all", 1, '\u{E8B3}')) }
        if let Some(i) = menu::pick(&self.g, self.field().hwnd, menu::list(&m), false) { self.typed(m[i].1, false) }
    }
    /// Iconitele fisierelor gasite nu mai trebuie dupa ce se inchide cautarea.
    fn faces_off(&mut self) {
        for k in std::mem::take(&mut self.faces) { if !self.items.iter().any(|i| i.key == k) && !self.apps.iter().any(|a| a.id == k) { self.icons.remove(&k); self.asked.remove(&k); self.lost.remove(&k); } }
    }
    fn res_menu(&mut self, i: usize) {
        let (own, items): (HWND, &[(&str, u8, char)]) = (self.field().hwnd, match self.res.get(i) {
            Some(Res::App(a)) => { let a = &self.apps[*a]; let (n, k) = (a.name.clone(), a.id.clone()); let h = self.field().hwnd; return self.app_menu(h, n, k) }
            Some(Res::File(_)) => &[("Open", 0, '\u{E8E5}'), ("Show in folder", 1, '\u{E8DA}'), ("", 9, ' '), ("Copy path", 2, '\u{E71B}')],
            Some(Res::Calc(..)) => &[("Copy", 0, '\u{E8C8}')],
            Some(Res::Page(_)) => &[("Open", 0, '\u{E774}'), ("Copy link", 2, '\u{E71B}')],
            _ => return,
        });
        let Some(n) = menu::pick(&self.g, own, menu::list(items), false) else { return };
        // cat a stat meniul deschis puteau sosi alte rezultate
        match (items[n].1, self.res.get(i)) {
            (1, Some(Res::File(p))) => { sys::reveal(&p.to_string_lossy()); self.leave(false) }
            (2, Some(Res::File(p))) => { sys::copy(own, &p.to_string_lossy()); self.leave(false) }
            (2, Some(&Res::Page(n))) => if let Some(p) = self.pages.get(n) { let u = &p.url; sys::copy(own, &if opts::on(S::Links) { crate::links::clean(u) } else { None }.unwrap_or_else(|| u.clone())); self.leave(false) },
            (0, Some(_)) => self.choose(i),
            _ => {}
        }
    }
    fn results(&mut self) {
        if self.host == K::Clips { return }
        let q = self.q.s.trim().to_lowercase();
        self.res.clear();
        if !self.city && !q.is_empty() {
            let comma = sys::comma();
            if let Some(v) = crate::calc::calc(&q, comma).filter(|_| opts::on(S::InCalc)) { let (a, b) = crate::calc::words(v, comma); self.res.push(Res::Calc(a, b)) }
            else if opts::on(S::InCalc) {
                // „100 eur to ron”: cursul se cere abia acum, si cel mult o data la cateva ore
                if opts::on(S::Rates) && crate::calc::units::about_money(&self.q.s) && crate::calc::units::stale() { std::thread::spawn(|| if crate::calc::units::fetch() { post(Ui::Rates) }); }
                if let Some((_, _, u, v)) = crate::calc::units::ask(&self.q.s, comma) { let (a, b) = crate::calc::words(v, comma); self.res.push(Res::Calc(format!("{a} {}", u.sym), b)) }
            }
            let mut v: Vec<(i32, usize)> = self.apps.iter().enumerate().filter_map(|(i, a)| {
                let n = a.name.to_lowercase();
                let s = if n == q { 0 } else if n.starts_with(&q) { 1 } else if n.split([' ', '-', '.']).any(|w| w.starts_with(&q)) { 2 } else if n.contains(&q) { 3 } else { return None };
                Some((s * 1000 + n.len() as i32, i))
            }).collect();
            v.sort();
            v.truncate(5);
            let mut v: Vec<(i32, Res)> = v.into_iter().map(|x| (x.0, Res::App(x.1))).collect();
            if opts::on(S::InCmds) {
                // la fel de potrivite, aplicatiile vin primele; ce exista si ca aplicatie nu apare de doua ori
                let twin = |n: &str| v.iter().any(|x| matches!(&x.1, Res::App(a) if sys::same(&self.apps[*a].name, n)));
                let c: Vec<_> = cmd::find(&q).into_iter().filter(|x| !twin(cmd::ALL[x.1].name) && match cmd::ALL[x.1].run { cmd::Do::Clips => opts::on(S::WinV), cmd::Do::Beam => opts::on(S::Beam), _ => true }).take(if v.len() > 3 { 2 } else { 3 }).collect();
                v.extend(c.into_iter().map(|x| (x.0 + 500, Res::Cmd(x.1))));
                v.sort_by_key(|x| x.0);
            }
            self.res.extend(v.into_iter().map(|x| x.1));
            if q.chars().count() > 2 && ["abur settings", "settings", "options", "preferences"].iter().any(|s| s.starts_with(&q)) { self.res.push(Res::Set) }
            if opts::n(S::InPages) < 2 { let n = 9usize.saturating_sub(self.res.len()).min(self.pages.len()); self.res.extend((0..n).map(Res::Page)) }
            // cate randuri incap in meniul Start, cu cel de internet cu tot
            if opts::on(S::InFiles) { let n = (10 - self.res.len().min(8)).min(6); self.res.extend(self.files.iter().take(n).cloned().map(Res::File)) }
            if opts::on(S::InWeb) { self.res.push(Res::Web) }
        }
        let k: Vec<String> = self.res.iter().filter_map(|x| match x { Res::App(i) => Some(self.apps[*i].id.clone()), _ => None }).collect();
        self.want_icons(k, 32);
        let f: Vec<String> = self.res.iter().filter_map(|x| match x { Res::File(p) => Some(p.to_string_lossy().into_owned()), _ => None }).collect();
        for k in &f { if !self.faces.contains(k) { self.faces.push(k.clone()) } }
        self.want_icons(f, 32);
        self.sel = self.sel.min(self.res.len().saturating_sub(1));
        if self.host == K::Start { return self.draw(K::Start) }
        let n = self.res.len() as f32;
        let _ = self.search.size(SW_, if n > 0. { 60. + n * 46. + 10. } else { 60. });
        self.search_place();
        self.draw(K::Search);
    }
    fn choose(&mut self, i: usize) {
        if self.city {
            let c = self.q.s.trim().to_string();
            if c.is_empty() { return }
            self.city_msg = "Searching…";
            self.draw(K::Search);
            std::thread::spawn(move || post(Ui::Place(net::place(&c))));
            return;
        }
        let Some(x) = self.res.get(i) else { return };
        if let &Res::Cmd(n) = x {
            let run = cmd::ALL[n].run;
            // ce nu se poate intoarce mai vrea un Enter; un dublu clic nu il tine loc
            let old = self.armed.filter(|a| a.0 == n);
            if cmd::ask(run).is_some() && !old.is_some_and(|a| tick() - a.1 > unsafe { GetDoubleClickTime() } as u64) {
                if old.is_none() { self.armed = Some((n, tick())) }
                self.sel = i;
                return self.draw(self.host);
            }
            self.leave(false);
            return self.command(run);
        }
        match x {
            Res::Cmd(_) => {}
            Res::Calc(_, v) => { sys::copy(self.field().hwnd, v); }
            Res::App(i) => sys::open(&apps::path(&self.apps[*i].id)),
            Res::File(p) => sys::open(&p.to_string_lossy()),
            Res::Set => crate::setup::open(""),
            Res::Page(n) => if let Some(p) = self.pages.get(*n) { sys::open(&p.url) },
            Res::Web => opts::look_up(self.q.s.trim()),
        }
        self.leave(false);
    }

    /// O comanda aleasa din cautare.
    fn command(&mut self, d: cmd::Do) {
        #[cfg(feature = "probe")]
        if crate::demo() { return cmd::run(d) }
        use cmd::Do::*;
        match d {
            Shot => self.act(Act::Shot, 0.),
            Tasks => crate::task::open(),
            Clips => self.clips_key(),
            Beam => self.beam_copied(),
            Mute => self.nudge(0.),
            Desktop => crate::keys::combo(&[VK_LWIN, VK_D]),
            Bin => if opts::on(S::Bin) { let _ = sys::me(&["--cos".into()]).spawn(); } else { sys::open("shell:RecycleBinFolder") },
            EmptyBin => { std::thread::spawn(|| { let ok = unsafe { SHEmptyRecycleBinW(None, None, SHERB_NOCONFIRMATION | SHERB_NOPROGRESSUI | SHERB_NOSOUND) }.is_ok(); post(Ui::Say('\u{E74D}', if ok { "Recycle Bin emptied" } else { "Nothing to empty" }.into())) }); }
            Wifi | Bluetooth => { std::thread::spawn(move || {
                let (r, wifi) = (sound::radio(), d == Wifi);
                let (name, ic) = if wifi { ("Wi-Fi", '\u{E701}') } else { ("Bluetooth", '\u{E702}') };
                let Some(on) = (if wifi { r.wifi } else { r.bt }) else { return post(Ui::Say(ic, format!("No {name} here"))) };
                sound::radio_set(wifi, !on);
                post(Ui::Radio(sound::radio()));
                post(Ui::Say(ic, format!("{name} {}", if on { "off" } else { "on" })));
            }); }
            _ => cmd::run(d),
        }
    }

    // ---------- desen ----------
    fn draw(&mut self, k: K) {
        if k == K::Dock { for i in 0..self.bays.len() { if self.bays[i].on { self.dock_draw(i) } } return }
        let Some(mut gl) = self.glass(k).map(|g| g as *mut Glass) else { return };
        // SAFETY: `views` citeste restul starii, niciodata fereastra pe care o desenam.
        let gl = unsafe { &mut *std::mem::replace(&mut gl, std::ptr::null_mut()) };
        let me = &*self;
        gl.draw(&me.g, |c| match k {
            K::Panel => me.v_panel(c), K::Search => me.v_search(c),
            K::Clock => me.v_clock(c), K::Stats => me.v_stats(c), K::Music => me.v_music(c), K::Icons => me.v_icons(c), K::Sound => me.v_sound(c), K::Vol => me.v_vol(c), K::Start => me.v_start(c), K::Switch => me.v_switch(c), K::Cal => me.v_cal(c), K::Wx => me.v_wx(c), K::News => me.v_news(c), K::Beam => me.beam.view(c), K::Clips => me.v_clips(c), K::Hover => me.v_hover(c), _ => {}
        });
    }
    fn dock_draw(&mut self, i: usize) {
        // SAFETY: la fel ca mai sus, `v_dock` nu se uita la sticla pe care o desenam.
        let gl = unsafe { &mut *(&mut self.bays[i].dock as *mut Glass) };
        let me = &*self;
        gl.draw(&me.g, |c| me.v_dock(c, &me.bays[i], i == me.cur));
    }
    #[cfg(feature = "probe")]
    fn dump_all(&mut self) {
        let d = std::env::temp_dir().join("abur_").to_string_lossy().to_string();
        // coperta inventata: un apus in doua culori
        self.art = Some(Pix { w: 256, h: 256, data: (0..256u32 * 256).flat_map(|i| {
            let (x, y) = ((i % 256) as f32 - 128., (i / 256) as f32);
            let (k, sun) = (y / 256., (44.5 - x.hypot(y - 120.)).clamp(0., 1.));
            let mix = |sky: f32, s: f32| (sky + (s - sky) * sun) as u8;
            [mix(110. - 20. * k, 200.), mix(60. + 70. * k, 226.), mix(60. + 180. * k, 255.), 255]
        }).collect() });
        self.now = Some(media::Now { title: "Night Drive".into(), artist: "Sample Artist".into(), playing: true, pos: 61_000, len: 200_000, at: tick(), src: String::new() });
        self.lyr = (0..9).map(|i| (i * 15_000, ["City lights are fading slow", "Radio is playing low", "Every mile a softer glow", "We don't need a place to go", "Just the road and you and me", "Running out to meet the sea", "Morning waits behind the hill", "And the engine humming still", "Night drive, night drive"][i as usize].to_string())).collect();
        self.sky = Some(wx::sample());
        self.cfg.city = "City".into();
        self.st.sample(true); std::thread::sleep(std::time::Duration::from_millis(300)); self.st.sample(true);
        self.temp = Some(1_300_000_000); if let Some(p) = &self.art { self.vid = crate::grab::Grab::sample(p.clone()) }
        // cifre inventate, ca in poze sa nu apara calculatorul de pe care au fost facute
        (self.st.cpu, self.st.gpu, self.st.temp, self.st.vram, self.st.ram) = (0.23, 0.38, 54, (3.1, 8.), (12.4, 32.));
        self.st.hcpu = (0..45).map(|i| 0.22 + 0.12 * (i as f32 * 0.35).sin() + 0.06 * (i as f32 * 0.9).cos()).collect();
        self.st.hgpu = (0..45).map(|i| 0.36 + 0.16 * (i as f32 * 0.22).cos() + 0.05 * (i as f32 * 1.1).sin()).collect();
        self.st.top = [("Browser", 2.4), ("Video editor", 1.9), ("Chat", 0.6), ("Music", 0.3)].iter().map(|x| (x.0.to_string(), x.1)).collect();
        // in dock raman doar cateva programe pe care le are oricine
        let n = self.items.len();
        let keep: Vec<usize> = (0..n).filter(|i| ["File Explorer", "Google Chrome", "Discord"].contains(&self.items[*i].name.as_str())).collect();
        self.items = keep.iter().map(|i| self.items[*i].clone()).collect();
        self.mv = keep.iter().enumerate().map(|(j, i)| Mv { x: j as f32 * cell(), ..self.mv[*i].clone() }).collect();
        self.dw -= (n - keep.len()) as f32 * cell();
        for (i, m) in self.items.iter().zip(&mut self.mv) { m.bar = 5.; if i.name == "Google Chrome" { (m.run, m.rk) = (0.62, 1.) } }
        let w = self.dw; self.bays[0].grow(w);
        self.found = Some(update::sample());
        self.news_show(News::Ask);
        let me = &*self;
        if let Some(w) = &me.news_w { w.dump(&me.g, &(d.clone() + "news"), |c| me.v_news(c)); }
        me.bays[0].dock.dump(&me.g, &(d.clone() + "dock"), |c| me.v_dock(c, &me.bays[0], true));
        me.clock.dump(&me.g, &(d.clone() + "clock"), |c| me.v_clock(c));
        if me.host == K::Search { me.field().dump(&me.g, &(d.clone() + "find"), |c| me.v_search(c)); }
        me.stats.dump(&me.g, &(d.clone() + "stats"), |c| me.v_stats(c));
        me.music.dump(&me.g, &(d.clone() + "music"), |c| me.v_music(c));
        me.panel.dump(&me.g, &(d.clone() + "p0"), |c| me.p_dump(c, 0));
        me.panel.dump(&me.g, &(d.clone() + "p1"), |c| me.p_dump(c, 1));
        me.panel.dump(&me.g, &(d.clone() + "p2"), |c| me.p_dump(c, 2));
        let _ = self.wx.size(wx::WW, wx::WH);
        let me = &*self;
        me.wx.dump(&me.g, &(d.clone() + "wx"), |c| me.v_wx(c));
        me.cal.dump(&me.g, &(d + "cal"), |c| me.v_cal(c));
    }
    #[cfg(feature = "probe")]
    fn p_dump(&self, c: &Ctx, t: u8) { self.tabs(c, t) }
    fn v_icons(&self, c: &Ctx) {
        if self.ico.is_empty() { return c.text("No icons", r(0., 0., 180., 56.), 13., 500, SOFT, Al::C) }
        for (i, x) in self.ico.iter().enumerate() {
            let b = r(8. + (i % 6) as f32 * ICO, 8. + (i / 6) as f32 * ICO, ICO, ICO);
            if c.hit(b, Act::Ico(i)) { c.fill(b.inset(1.), 10., rgb(0xffffff, 0.15)) }
            // cea trasa e la mouse; aici ramane doar locul ei
            if self.hauled(x) { c.fill(b.inset(5.), 8., rgb(0xffffff, 0.10)); continue }
            let Some(p) = &x.pix else { continue };
            // la marimea lor, ca sa nu se incetoseze
            let d = (p.w as f32 / self.icons_w.s).clamp(16., 20.);
            c.image(p, r((b.x + (ICO - d) / 2.).round(), (b.y + (ICO - d) / 2.).round(), d, d), 0.);
        }
    }
    fn v_vol(&self, c: &Ctx) {
        if let Some((ic, t)) = &self.say { c.icon(*ic, r(10., 0., 32., 46.), 17., WHITE); return c.text(t, r(50., 0., 176., 45.), 13.5, 600, WHITE, Al::L) }
        let (v, mute, _) = self.lvl;
        c.icon(self.speaker(), r(10., 0., 32., 46.), 17., WHITE);
        c.bar(r(50., 20., 126., 6.), v, if mute { DIM } else { acc() });
        if mute { c.text("Muted", r(180., 0., 44., 45.), 13., 600, SOFT, Al::R) } else { c.text(&format!("{:.0}%", v * 100.), r(180., 0., 44., 45.), 13.5, 600, WHITE, Al::R) }
    }
    fn speaker(&self) -> char {
        let (v, mute, _) = self.lvl;
        if mute { '\u{E74F}' } else if v < 0.01 { '\u{E992}' } else if v < 0.34 { '\u{E993}' } else if v < 0.67 { '\u{E994}' } else { '\u{E995}' }
    }
    fn v_sound(&self, c: &Ctx) {
        let (v, mute, _) = self.lvl;
        let ic = self.speaker();
        c.ibtn(r(12., 14., 38., 38.), ic, 17., Act::Mute, mute);
        let h = c.hit(r(VX - 8., 14., VW + 16., 38.), Act::Vol);
        c.bar(r(VX, 30., VW, 6.), v, if mute { DIM } else { acc() });
        let d = if h { 18. } else { 16. };
        c.fill(r(VX + VW * v - d / 2., 33. - d / 2., d, d), d / 2., WHITE);
        c.text(&format!("{:.0}%", v * 100.), r(258., 23., 46., 20.), 13.5, 600, WHITE, Al::R);
        let mut y = 62.;
        if let Some(v) = self.glow_now() {
            c.icon('\u{E706}', r(12., 54., 38., 38.), 17., WHITE);
            let h = c.hit(r(VX - 8., 54., VW + 16., 38.), Act::Glow);
            c.bar(r(VX, 70., VW, 6.), v, acc());
            let d = if h { 18. } else { 16. };
            c.fill(r(VX + VW * v - d / 2., 73. - d / 2., d, d), d / 2., WHITE);
            c.text(&format!("{:.0}%", v * 100.), r(258., 63., 46., 20.), 13.5, 600, WHITE, Al::R);
            y += 40.;
        }
        for (i, x) in self.devs.iter().enumerate() {
            let b = r(10., y, SND - 20., 36.);
            if c.hit(b, Act::Dev(i)) || x.on { c.fill(b.inset(1.), 10., rgb(0xffffff, if x.on { 0.15 } else { 0.10 })) }
            c.icon('\u{E7F5}', r(b.x + 6., y, 28., 36.), 14., if x.on { acc() } else { SOFT });
            c.text(&x.name, r(b.x + 40., y, b.w - 76., 35.), 13., if x.on { 600 } else { 400 }, if x.on { WHITE } else { SOFT }, Al::L);
            if x.on { c.icon('\u{E73E}', r(b.x + b.w - 32., y, 24., 36.), 12., acc()) }
            y += 36.;
        }
        if !self.devs.is_empty() { y += 12. }
        for (i, (ch, t, a, on)) in self.tiles().into_iter().enumerate() {
            let b = r(12. + (i % 2) as f32 * 150., y + (i / 2) as f32 * 46., 146., 40.);
            let h = c.hit(b, a);
            c.fill(b, 12., if on { Col { a: if h { 0.42 } else { 0.32 }, ..acc() } } else { rgb(0xffffff, if h { 0.18 } else { 0.10 }) });
            c.icon(ch, r(b.x + 8., b.y, 28., 40.), 15., WHITE);
            c.text(t, r(b.x + 42., b.y, b.w - 48., 39.), 13., 500, WHITE, Al::L);
        }
    }
    fn v_cal(&self, c: &Ctx) {
        let t = unsafe { GetLocalTime() };
        let (y, m, first, n) = month(t.wYear as i32, t.wMonth as i32, self.month);
        let b = r(8., 10., 180., 30.);
        if c.hit(b, Act::Month(0)) && self.month != 0 { c.fill(b, 15., rgb(0xffffff, 0.11)) }
        c.text(&format!("{} {y}", MON[m as usize - 1]), r(20., 10., 166., 29.), 15., 650, WHITE, Al::L);
        c.ibtn(r(202., 10., 30., 30.), '\u{E76B}', 11., Act::Month(-1), false);
        c.ibtn(r(236., 10., 30., 30.), '\u{E76C}', 11., Act::Month(1), false);
        let sun = opts::on(S::Week);
        let first = if sun { (first + 1) % 7 } else { first };
        for (i, d) in (if sun { ["Su", "Mo", "Tu", "We", "Th", "Fr", "Sa"] } else { ["Mo", "Tu", "We", "Th", "Fr", "Sa", "Su"] }).iter().enumerate() { c.text(d, r(14. + i as f32 * 36., 48., 36., 22.), 12., 600, DIM, Al::C) }
        // luna umple mereu acelasi loc, fie ca are patru randuri sau sase: butoanele de sub ea nu se misca
        let tall = 160. / ((first + n + 6) / 7) as f32;
        let dot = (tall - 1.).min(30.);
        for d in 1..=n {
            let i = first + d - 1;
            let b = r(14. + (i % 7) as f32 * 36., 74. + (i / 7) as f32 * tall, 36., tall);
            let now = self.month == 0 && d == t.wDay as i32;
            if now { c.fill(r(b.x + (36. - dot) / 2., b.y + (tall - dot) / 2., dot, dot), dot / 2., Col { a: 0.5, ..acc() }) }
            c.text(&d.to_string(), r(b.x, b.y, b.w, tall - 1.), 13., if now { 700 } else { 450 }, if now || if sun { (1..6).contains(&(i % 7)) } else { i % 7 < 5 } { WHITE } else { SOFT }, Al::C);
        }
        if !opts::on(S::CalBtn) { return }
        let v = self.quick();
        let w = (252. - 6. * (v.len() as f32 - 1.)) / v.len() as f32;
        for (i, (ch, _, a, on)) in v.into_iter().enumerate() {
            let b = r(14. + i as f32 * (w + 6.), 242., w, 34.);
            // inca nu stim cum e: se vede, dar nu se apasa
            let wait = on.is_none() && matches!(a, Act::Wifi | Act::Bt | Act::Quiet);
            let h = !wait && c.hit(b, a);
            c.fill(b, 12., if on == Some(true) { Col { a: if h { 0.42 } else { 0.32 }, ..acc() } } else { rgb(0xffffff, if h { 0.18 } else { 0.10 }) });
            c.icon(ch, b, 15., if wait { DIM } else { WHITE });
        }
    }
    fn v_news(&self, c: &Ctx) {
        let n = self.found.as_ref();
        let ver = n.map_or(String::new(), |n| n.ver.clone());
        let mb = |b: usize| format!("{:.1}", b as f32 / 1e6);
        let (ic, col, head, sub): (char, Col, String, String) = match &self.news {
            News::Busy(got) => ('\u{E896}', acc(), format!("Downloading Abur {ver}"), format!("{} of {} MB", mb(*got), mb(n.map_or(0, |n| n.size)))),
            News::Start => ('\u{E896}', acc(), format!("Starting Abur {ver}"), "Your dock will be back in a moment.".into()),
            News::Fail(e) => ('\u{E7BA}', rgb(0xffc37a, 1.), "Abur couldn't update".into(), e.to_string()),
            News::Done => ('\u{E73E}', rgb(0x8fe3a6, 1.), "Abur is up to date".into(), format!("You now have version {}.", update::ver())),
            _ => ('\u{E896}', acc(), format!("Abur {ver} is here"), format!("You have {}. Updating takes a few seconds.", update::ver())),
        };
        c.fill(r(16., 16., 42., 42.), 21., Col { a: 0.18, ..col });
        c.icon(ic, r(16., 16., 42., 42.), 17., col);
        c.text(&head, r(72., 14., NW - 88., 24.), 15., 650, WHITE, Al::L);
        c.text(&sub, r(72., 37., NW - 88., 20.), 12.5, 450, SOFT, Al::L);
        let v: &[(&str, Act, bool)] = match &self.news {
            News::Busy(got) => { c.bar(r(72., 82., NW - 92., 5.), *got as f32 / n.map_or(1, |n| n.size).max(1) as f32, acc()); return }
            News::Start => { c.bar(r(72., 82., NW - 92., 5.), 1., acc()); return }
            News::Fail(_) if n.is_some() => &[("Try again", Act::News(1), true), ("Open GitHub", Act::News(4), false), ("Close", Act::News(5), false)],
            News::Fail(_) => &[("Open GitHub", Act::News(4), true), ("Close", Act::News(5), false)],
            News::Done => &[("What's new", Act::News(2), false), ("Close", Act::News(5), false)],
            _ => &[("Update", Act::News(1), true), ("What's new", Act::News(2), false), ("Later", Act::News(3), false)],
        };
        let mut x = 72.;
        for (t, a, on) in v { let w = (self.g.measure(t, 12.5, 600) + 32.).max(74.); c.pill(r(x, 70., w, 30.), t, *a, *on); x += w + 8. }
    }
    fn v_clock(&self, c: &Ctx) {
        let t = unsafe { GetLocalTime() };
        let (h, half) = opts::clock(t.wHour, t.wMinute);
        c.text(&h, r(20., 12., 180., 62.), if half.is_empty() { 54. } else { 48. }, 350, WHITE, Al::L);
        if !half.is_empty() { c.text(half, r(24. + self.g.measure(&h, 48., 350), 40., 40., 24.), 14., 600, SOFT, Al::L) }
        c.text(&format!("{}, {} {}", DAYS[t.wDayOfWeek as usize], t.wDay, MON[t.wMonth as usize - 1]), r(22., 80., 180., 24.), 13.5, 500, SOFT, Al::L);
        if !opts::on(S::Sky) { return }
        let b = r(186., 14., 92., 96.);
        let h = c.hit(b, Act::Wx);
        if h { c.fill(b, 16., rgb(0xffffff, 0.08)) }
        match &self.sky {
            Some(w) => {
                let (ic, name) = net::sky(w.code, w.day);
                c.icon(ic, r(190., 18., 34., 34.), 19., acc());
                c.text(&format!("{:.0}°", opts::deg(w.now)), r(218., 18., 54., 34.), 24., 500, WHITE, Al::R);
                c.text(name, r(190., 52., 82., 18.), 12.5, 500, WHITE, Al::R);
                c.text(&format!("{:.0}° / {:.0}°", opts::deg(w.hi), opts::deg(w.lo)), r(190., 68., 82., 18.), 12.5, 400, SOFT, Al::R);
                c.text(&self.cfg.city, r(190., 84., 82., 18.), 12.5, 400, DIM, Al::R);
            }
            None => c.wrap(if self.cfg.city.is_empty() { "Choose a city for weather" } else { "Loading weather…" }, r(192., 20., 80., 84.), 12., 500, SOFT, Al::C),
        }
    }
    fn stat_h(&self) -> f32 { 24. + 37. * self.stat_rows().len() as f32 }
    /// Randurile alese: numele, cat e plin si ce scrie la capat.
    fn stat_rows(&self) -> Vec<(String, f32, String)> {
        let (s, see) = (&self.st, opts::n(S::See));
        let hot = |v: f32, t: u32| if t > 0 { format!("{:.0}%   {t}°C", v * 100.) } else { format!("{:.0}%", v * 100.) };
        let gpu = if s.has_gpu() { hot(s.gpu, s.temp) } else { "—".into() };
        // cand singurul disc ales nu mai e in calculator, arata procesorul
        let cpu = see & 1 != 0 || see & 6 == 0 && s.disks.is_empty();
        let mut v = vec![];
        if cpu { v.push(("CPU".into(), s.cpu, hot(s.cpu, s.hot))) }
        if see & 2 != 0 { v.push(("GPU".into(), s.gpu, gpu)) }
        if see & 4 != 0 { v.push(("RAM".into(), s.ram.0 / s.ram.1.max(1.), format!("{:.1} / {:.0} GB", s.ram.0, s.ram.1))) }
        v.extend(s.disks.iter().map(|d| (format!("Drive {}", d.0), d.1 / d.2.max(1.), format!("{:.0} GB free", d.2 - d.1))));
        v
    }
    fn v_stats(&self, c: &Ctx) {
        for (i, (n, v, t)) in self.stat_rows().iter().enumerate() {
            let y = 14. + i as f32 * 37.;
            c.text(n, r(20., y, 80., 20.), 13., 600, WHITE, Al::L);
            c.text(t, r(100., y, 170., 20.), 13., 500, SOFT, Al::R);
            c.bar(r(20., y + 23., 250., 5.), *v, if *v > 0.9 { rgb(0xff8f7a, 1.) } else { acc() });
        }
    }
    fn cover_art(&self, c: &Ctx, a: R, rad: f32) {
        match &self.art { Some(p) => c.image(p, a, rad), None => { c.fill(a, rad, rgb(0xffffff, 0.10)); c.icon('\u{EC4F}', a, a.w * 0.34, SOFT) } }
    }
    fn controls(&self, c: &Ctx, x: f32, y: f32, d: f32) {
        let on = self.now.as_ref().is_some_and(|n| n.playing);
        c.ibtn(r(x, y, d, d), '\u{E892}', d * 0.42, Act::Prev, false);
        c.ibtn(r(x + d + 6., y, d, d), if on { '\u{E769}' } else { '\u{E768}' }, d * 0.48, Act::Play, true);
        c.ibtn(r(x + 2. * d + 12., y, d, d), '\u{E893}', d * 0.42, Act::Next, false);
    }
    fn progress(&self, c: &Ctx, a: R) {
        let Some(n) = self.now.as_ref().filter(|n| n.len > 0) else { return };
        let h = c.hit(r(a.x, a.y - 7., a.w, a.h + 14.), Act::Seek);
        let a = if h { r(a.x, a.y - 1., a.w, a.h + 2.) } else { a };
        c.bar(a, self.pos() as f32 / n.len as f32, WHITE);
    }
    fn v_music(&self, c: &Ctx) {
        let Some(n) = &self.now else {
            self.cover_art(c, r(16., 16., 56., 56.), 12.);
            c.text("Nothing playing", r(86., 22., 190., 22.), 14.5, 600, WHITE, Al::L);
            c.text("Play a song in any app", r(86., 44., 190., 20.), 12., 400, SOFT, Al::L);
            return;
        };
        self.cover_art(c, r(16., 16., 56., 56.), 12.);
        c.text(&n.title, r(84., 20., 190., 24.), 15., 650, WHITE, Al::L);
        c.text(&n.artist, r(84., 43., 190., 20.), 12.5, 400, SOFT, Al::L);
        let l = self.line().map(|i| self.lyr[i].1.as_str()).filter(|s| !s.is_empty());
        self.controls(c, 16., 88., 32.);
        c.wrap(l.unwrap_or(if self.lyr.is_empty() { "" } else { "♪" }), r(138., 84., 138., 36.), 12.5, 550, WHITE, Al::L);
        self.progress(c, r(20., 133., 250., 3.));
    }
    fn v_panel(&self, c: &Ctx) { self.tabs(c, self.tab) }
    fn tabs(&self, c: &Ctx, tab: u8) {
        for (i, (ic, n)) in [('\u{EC4F}', "Music"), ('\u{E950}', "PC"), ('\u{E714}', "Create")].iter().enumerate() {
            let w = 40. + self.g.measure(n, 12.5, 600);
            let x = 14. + [0., 92., 160.][i];
            let b = r(x, 11., w + 4., 30.);
            let (on, h) = (tab == i as u8, c.hit(b, Act::Tab(i as u8)));
            if on || h { c.fill(b, 15., rgb(0xffffff, if on { 0.18 } else { 0.09 })) }
            let col = if on { WHITE } else { SOFT };
            c.icon(*ic, r(b.x + 9., b.y, 18., 30.), 14., col);
            c.text(n, r(b.x + 32., b.y, w, 29.), 12.5, 600, col, Al::L);
        }
        c.text(&hm(), r(PW - 136., 11., 78., 30.), 13.5, 600, SOFT, Al::R);
        c.ibtn(r(PW - 46., 11., 30., 30.), '\u{E713}', 14., Act::Setup, false);
        match tab { 0 => self.p_music(c), 1 => self.p_pc(c), _ => self.p_make(c) }
    }
    fn p_music(&self, c: &Ctx) {
        self.cover_art(c, r(18., 56., 92., 92.), 16.);
        let Some(n) = &self.now else {
            c.text("Nothing playing", r(126., 72., 400., 28.), 18., 600, WHITE, Al::L);
            c.text("Play a song in any app and it shows up here.", r(126., 100., 420., 22.), 13., 400, SOFT, Al::L);
            return;
        };
        c.text(&n.title, r(124., 62., 190., 28.), 17.5, 650, WHITE, Al::L);
        c.text(&n.artist, r(124., 88., 190., 22.), 13., 400, SOFT, Al::L);
        self.controls(c, 92., 160., 38.);
        self.progress(c, r(18., 211., 296., 4.));
        if n.len > 0 {
            c.text(&mmss(self.pos()), r(18., 186., 60., 20.), 12., 500, DIM, Al::L);
            c.text(&mmss(n.len), r(254., 186., 60., 20.), 12., 500, DIM, Al::R);
        }
        c.fill(r(334., 60., 1., 156.), 0., rgb(0xffffff, 0.12));
        let b = r(352., 52., PW - 352. - 20., 172.);
        if self.lyr.is_empty() { c.text("No lyrics for this song", b, 13., 500, DIM, Al::C); return }
        let cur = self.line().map_or(-1, |i| i as i32);
        for k in -2..=2i32 {
            let Some((_, t)) = usize::try_from(cur + k).ok().and_then(|i| self.lyr.get(i)) else { continue };
            let t = if t.is_empty() { "♪" } else { t };
            let y = b.y + 69. + k as f32 * 34.;
            if k == 0 { c.wrap(t, r(b.x, y - 3., b.w, 41.), 14.5, 680, WHITE, Al::L) } else { c.text(t, r(b.x, y, b.w, 34.), 14., 500, rgb(0xffffff, if k.abs() == 1 { 0.5 } else { 0.25 }), Al::L) }
        }
    }
    fn p_pc(&self, c: &Ctx) {
        let s = &self.st;
        let w = (PW - 36. - 30.) / 4.;
        let t = [
            ("CPU", format!("{:.0}%", s.cpu * 100.), if s.hot > 0 { format!("{}°C", s.hot) } else { String::new() }, Some(&s.hcpu), s.cpu),
            ("GPU", format!("{:.0}%", s.gpu * 100.), if s.has_gpu() { format!("{}°C", s.temp) } else { "—".into() }, Some(&s.hgpu), s.gpu),
            ("RAM", format!("{:.1} GB", s.ram.0), format!("of {:.0}", s.ram.1), None, s.ram.0 / s.ram.1.max(1.)),
            ("VRAM", format!("{:.1} GB", s.vram.0), format!("of {:.0}", s.vram.1), None, s.vram.0 / s.vram.1.max(1.)),
        ];
        for (i, (n, v, sub, h, f)) in t.iter().enumerate() {
            let b = r(18. + i as f32 * (w + 10.), 54., w, 92.);
            c.fill(b, 15., rgb(0xffffff, 0.07));
            c.text(n, r(b.x + 12., b.y + 8., 60., 18.), 12., 600, SOFT, Al::L);
            c.text(sub, r(b.x + w - 82., b.y + 8., 70., 18.), 12., 500, SOFT, Al::R);
            c.text(v, r(b.x + 12., b.y + 26., w - 20., 30.), 21., 600, WHITE, Al::L);
            match h { Some(h) => c.spark(h, r(b.x + 12., b.y + 62., w - 24., 20.), acc()), None => c.bar(r(b.x + 12., b.y + 72., w - 24., 5.), *f, acc()) }
        }
        c.pill(r(18., 160., 150., 30.), if self.cfg.turbo.is_some() { "Turbo on" } else { "Turbo mode" }, Act::Turbo, self.cfg.turbo.is_some());
        let l = match self.temp { _ if self.sure => "Delete them?".into(), None => "Calculating…".into(), Some(0) => "Temp files: clean".into(), Some(b) => format!("Clean up {}", size(b)) };
        c.pill(r(176., 160., 150., 30.), &l, Act::Clean, self.sure);
        let msg = if self.temp_msg.is_empty() { "Turbo = high performance power plan" } else { &self.temp_msg };
        c.text(msg, r(20., 195., 306., 22.), 12.5, 400, DIM, Al::L);
        c.text("Most RAM used", r(346., 154., 274., 18.), 12.5, 600, DIM, Al::L);
        for (i, (n, v)) in s.top.iter().enumerate() {
            let b = r(346. + (i % 2) as f32 * 140., 174. + (i / 2) as f32 * 22., 134., 20.);
            c.text(n, r(b.x, b.y, 78., 20.), 12.5, 500, WHITE, Al::L);
            c.text(&format!("{v:.1} GB"), r(b.x + 70., b.y, 62., 20.), 12.5, 400, SOFT, Al::R);
        }
    }
    fn p_make(&self, c: &Ctx) { self.vid.draw(c, PW, &|s, z, w| self.g.measure(s, z, w)) }
    fn v_search(&self, c: &Ctx) {
        self.v_field(c, if self.city { "Type your city and press Enter" } else { "Search apps and files" });
        if !self.city_msg.is_empty() { c.text(self.city_msg, r(300., 0., SW_ - 320., 58.), 12.5, 500, SOFT, Al::R) }
        self.v_results(c, SW_, 60.);
    }
    /// Randul in care se scrie, cu textul ales si cursorul.
    fn v_field(&self, c: &Ctx, hint: &str) {
        c.icon(if self.city { '\u{E707}' } else { '\u{E721}' }, r(18., 0., 30., 60.), 19., SOFT);
        let t = &self.q.s;
        let at = |i| FX - self.off + self.g.caret(t, i, 19., 500);
        c.inside(r(FX - 1., 0., self.field_w() + 2., 60.), || {
            let (a, b) = self.q.sel();
            if a != b { let x = at(a); c.fill(r(x, 17., at(b) - x, 26.), 4., Col { a: 0.36, ..acc() }) }
            if t.is_empty() { c.text(hint, r(FX + 2., 0., 500., 58.), 19., 400, DIM, Al::L) } else { c.text(t, r(FX - self.off, 0., 9000., 58.), 19., 500, WHITE, Al::L) }
            if self.lit { c.fill(r(at(self.q.cur), 19., 1.5, 22.), 0., acc()) }
        });
        // se mai cauta pe discuri; cand ai scris mult, locul e al tau
        if self.far && self.field_w() - self.g.measure(t, 19., 500) > 170. { c.text("Looking on all drives\u{2026}", r(FX + self.field_w() - 150., 0., 150., 58.), 12., 450, DIM, Al::R) }
    }
    fn v_results(&self, c: &Ctx, w: f32, y: f32) {
        for (i, x) in self.res.iter().enumerate() {
            let b = r(8., y + i as f32 * 46., w - 16., 44.);
            let h = c.hit(b, Act::Res(i));
            if i == self.sel { c.fill(b, 13., rgb(0xffffff, 0.16)) } else if h { c.fill(b, 13., rgb(0xffffff, 0.08)) }
            let ic = r(b.x + 10., b.y + 6., 32., 32.);
            let (n, d): (String, String) = match x {
                Res::Calc(v, _) => {
                    c.icon('\u{E8EF}', ic, 19., acc());
                    c.text(&format!("= {v}"), r(b.x + 54., b.y, b.w - 204., 43.), 17., 650, WHITE, Al::L);
                    c.text("Enter to copy", r(b.x + b.w - 144., b.y, 128., 43.), 12., 400, DIM, Al::R);
                    continue;
                }
                Res::App(i) => {
                    let a = &self.apps[*i];
                    if let Some(Some(p)) = self.icons.get(&a.id) { c.image(p, ic, 0.) }
                    (a.name.clone(), "App".into())
                }
                Res::File(p) => {
                    // pana vine iconita locul sta gol, ca sa nu se schimbe o poza cu alta sub ochii tai
                    match self.icons.get(&*p.to_string_lossy()) { Some(Some(i)) => c.image(i, ic, 0.), Some(None) => c.icon(if p.extension().is_none() { '\u{E8B7}' } else { '\u{E8A5}' }, ic, 19., acc()), None => {} }
                    ({ let n = p.file_name().unwrap_or_default().to_string_lossy(); n.strip_suffix(".lnk").or(n.strip_suffix(".url")).unwrap_or(&n).into() }, p.parent().and_then(|p| p.file_name()).unwrap_or_default().to_string_lossy().into())
                }
                Res::Cmd(n) => {
                    let x = &cmd::ALL[*n];
                    c.icon(x.ic, ic, 19., acc());
                    if let Some(t) = cmd::ask(x.run).filter(|_| self.armed.is_some_and(|a| a.0 == *n)) {
                        c.text(x.name, r(b.x + 54., b.y, b.w - 290., 43.), 14.5, 550, WHITE, Al::L);
                        c.text(t, r(b.x + b.w - 246., b.y, 230., 43.), 12.5, 600, rgb(0xffc07a, 1.), Al::R);
                        continue;
                    }
                    (x.name.into(), match x.run { cmd::Do::Page(_) => "Settings", cmd::Do::Tool(..) => "Windows", _ => "Command" }.into())
                }
                Res::Page(n) => {
                    let Some(p) = self.pages.get(*n) else { continue };
                    match &p.pic { Some(i) => c.image(i, r(ic.x + 4., ic.y + 4., 24., 24.), 4.), None => c.icon('\u{E774}', ic, 19., acc()) }
                    if p.star { let w = self.g.measure(&p.host, 12., 400).min(128.); c.icon('\u{E735}', r(b.x + b.w - 16. - w - 19., b.y, 14., 43.), 10.5, rgb(0xffc07a, 1.)) }
                    (p.title.clone(), p.host.clone())
                }
                Res::Set => { c.icon('\u{E713}', ic, 19., acc()); ("Abur settings".into(), "Abur".into()) }
                Res::Web => { c.icon('\u{E774}', ic, 19., acc()); (format!("Search {} for “{}”", opts::engine().0, self.q.s.trim()), String::new()) }
            };
            c.text(&n, r(b.x + 54., b.y, b.w - 204., 43.), 14.5, 550, WHITE, Al::L);
            c.text(&d, r(b.x + b.w - 144., b.y, 128., 43.), 12., 400, DIM, Al::R);
        }
    }
}
fn size(b: u64) -> String { let m = b as f64 / 1048576.; if m >= 1024. { format!("{:.1} GB", m / 1024.) } else { format!("{m:.0} MB") } }
