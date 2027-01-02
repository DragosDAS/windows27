//! Fereastra de fisiere. Are procesul ei: cat e inchisa nu ocupa nimic, iar ce incarca Windows pentru
//! miniaturi si meniuri (extensii ale altor programe) nu ajunge niciodata in dock.
mod ask;
mod bin;
pub mod desk;
mod load;
pub mod pic;
mod peek;
pub mod ops;
mod places;
mod view;
mod work;
pub mod take;
pub mod picker;
use crate::app::{tick, Act};
use crate::edit::{Field, To};
use crate::gfx::*;
use crate::sys;
use load::{Disk, Ent, Info, Job, Msg};
use crate::menu::{self, gap, row, Row};
use work::{Back, Do};
use serde::{Deserialize, Serialize};
use std::cell::RefCell;
use std::collections::{HashMap, HashSet, VecDeque};
use std::path::{Path, PathBuf};
use std::sync::atomic::{AtomicIsize, Ordering::*};
use std::sync::Mutex;
use windows::core::*;
use windows::UI::Composition::*;
use windows::Win32::Foundation::*;
use windows::Win32::Graphics::Dwm::*;
use windows::Win32::Graphics::Gdi::*;
use windows::Win32::System::DataExchange::*;
use windows::Win32::System::LibraryLoader::GetModuleHandleW;
use windows::Win32::UI::Controls::*;
use windows::Win32::UI::Input::KeyboardAndMouse::*;
use windows::Win32::UI::Shell::*;
use windows::Win32::UI::WindowsAndMessaging::*;
use windows_numerics::{Vector2, Vector3};

#[derive(Clone, Copy, PartialEq, Debug)]
pub enum F { Back, Fwd, Tab(usize), Shut(usize), New, Min, Max, Close, Find, Wipe, Side(usize), Disk(usize), Crumb(usize), Path, Grid, List, Sort, Panel, Open, More, Copy, Cut, Name, Share, Trash, Col(u8), Undo, Restore, Empty, /** cand alegem pentru o aplicatie */ Yes, Kinds, Called, Plus }

const CLASS: PCWSTR = w!("AburFisiere");
pub const AUMID: &str = "Abur.Fisiere";
const A_BOX: u32 = WM_APP + 1;
const A_FIT: u32 = WM_APP + 2;
/// din dock: redeschide-te; `w` e mijlocul iconitei, pe orizontala
pub const A_RISE: u32 = WM_APP + 6;
#[cfg(feature = "probe")]
const A_TEST: u32 = WM_APP + 9;
const RAD: f32 = 26.;
const SIDE: f32 = 238.;
const PANEL: f32 = 286.;
const TOP: f32 = 148.;
/// cat iese conturul alegerii in afara randului
const OUT: f32 = 8.;
const T_BLINK: usize = 1;
const T_SAY: usize = 2;
const T_TIP: usize = 3;
const T_HOLD: usize = 4;
const T_LATE: usize = 5;
const T_TIDY: usize = 6;
const T_WORK: usize = 7;
const T_BYE: usize = 8;
const T_RISE: usize = 9;
const T_ASK: usize = 10;
const T_SUM: usize = 11;
const T_PEEK: usize = 12;

static BOX: Mutex<Vec<Msg>> = Mutex::new(vec![]);
static WND: AtomicIsize = AtomicIsize::new(0);
fn post(m: Msg) {
    BOX.lock().unwrap().push(m);
    unsafe { let _ = PostMessageW(Some(HWND(WND.load(SeqCst) as _)), A_BOX, WPARAM(0), LPARAM(0)); }
}
thread_local! {
    static APP: RefCell<Option<Box<Files>>> = const { RefCell::new(None) };
    static LATER: RefCell<VecDeque<Later>> = const { RefCell::new(VecDeque::new()) };
}
/// None cand suntem deja inauntru (un mesaj trimis de Windows in timpul altuia).
fn with<T>(f: impl FnOnce(&mut Files) -> T) -> Option<T> { APP.with(|a| a.try_borrow_mut().ok().and_then(|mut a| a.as_mut().map(|a| f(a)))) }
/// Meniurile si trasul tin firul ocupat pana se termina; le pornim abia dupa ce starea e libera.
enum Later { Files(bool, Option<POINT>), Blank(bool, Option<POINT>), Side(usize), Sort, Kinds, Drag }
#[cfg(feature = "probe")]
thread_local! { static LAG: RefCell<Vec<(f32, f32)>> = const { RefCell::new(vec![]) } }
/// Cat e deschis un meniu, bucla de mesaje e a lui; desenam direct.
static MODAL: std::sync::atomic::AtomicBool = std::sync::atomic::AtomicBool::new(false);
fn later(l: Later) { LATER.with_borrow_mut(|q| q.push_back(l)) }

#[derive(Serialize, Deserialize, Clone, Copy, PartialEq, Debug)]
pub struct Look { list: bool, /** 0 nume, 1 data, 2 tip, 3 marime */ by: u8, down: bool }
#[derive(Serialize, Deserialize, Clone)]
#[serde(default)]
struct Cfg { pos: Option<[i32; 4]>, max: bool, panel: bool, /** aceeasi vedere in toate folderele */ same: bool, list: Option<bool>, looks: HashMap<String, Look>, pins: Vec<PathBuf>, /** filele de la ultima inchidere si care era in fata */ tabs: Vec<PathBuf>, tab: usize }
impl Default for Cfg { fn default() -> Self { Cfg { pos: None, max: false, panel: true, same: true, list: None, looks: HashMap::new(), pins: vec![], tabs: vec![], tab: 0 } } }
/// Pentru fereastra de setari: 0 aceeasi vedere peste tot, 1 lista in loc de iconite, 2 panoul cu detalii.
pub fn pref(i: u8) -> bool { let c = Cfg::load(); match i { 0 => c.same, 1 => c.list(), _ => c.panel } }
pub fn pref_set(i: u8, on: bool) { let mut c = Cfg::load(); match i { 0 => c.same = on, 1 => c.list = Some(on), _ => c.panel = on } c.save() }
/// Poza mica a unui fisier, taiata la marimea ceruta.
pub fn face(p: &Path, z: (u32, u32)) -> Option<crate::gfx::Pix> { load::thumb(p, z.0.max(z.1) * 2, z, false) }
pub fn hidden() -> bool { load::hidden_shown().0 }
pub use load::hidden_set;
pub use view::{bytes, MON};
impl Cfg {
    fn file() -> PathBuf {
        // probele nu umbla la setarile omului
        #[cfg(feature = "probe")]
        if let Some(p) = std::env::var_os("ABUR_SETARI") { return p.into() }
        sys::here().join("fisiere.json")
    }
    fn load() -> Cfg { std::fs::read(Self::file()).ok().and_then(|b| serde_json::from_slice(&b).ok()).unwrap_or_default() }
    /// Lista sau iconite. Cat nu s-a ales pentru toate, hotaraste ce s-a ales in cele mai multe foldere.
    fn list(&self) -> bool { self.list.unwrap_or_else(|| self.looks.values().filter(|l| l.list).count() * 2 > self.looks.len()) }
    /// Filele de data trecuta care mai exista. Un disc adormit sau o retea moarta nu tin fereastra pe loc: ce nu
    /// raspunde repede ramane, si se vede la deschidere.
    fn kept(&self) -> Option<(Vec<PathBuf>, usize)> {
        let (tx, rx) = std::sync::mpsc::channel();
        for (i, p) in self.tabs.iter().cloned().enumerate() { let tx = tx.clone(); load::bg(move || { let _ = tx.send((i, p.as_os_str().is_empty() || bin::is(&p) || places::server(&p).is_some() || p.is_dir())); }) }
        drop(tx);
        let (mut gone, end) = (HashSet::new(), std::time::Instant::now() + std::time::Duration::from_millis(120));
        while let Ok((i, ok)) = rx.recv_timeout(end.saturating_duration_since(std::time::Instant::now())) { if !ok { gone.insert(i); } }
        let v: Vec<PathBuf> = self.tabs.iter().enumerate().filter(|x| !gone.contains(&x.0)).map(|x| x.1.clone()).collect();
        let at = (0..self.tab).filter(|i| !gone.contains(i)).count().min(v.len().saturating_sub(1));
        (!v.is_empty()).then_some((v, at))
    }
    fn save(&self) { if let Ok(s) = serde_json::to_vec_pretty(self) { let _ = std::fs::write(Self::file(), s); } }
}

#[derive(Default, Clone)]
struct Tab { at: PathBuf, back: Vec<(PathBuf, f32)>, fwd: Vec<(PathBuf, f32)>, y: f32 }
/// Cat ocupa un folder, adunat la ora `at`; `time` e ora folderului de atunci.
struct Sum { size: u64, time: u64, done: bool, at: std::time::Instant }
struct Place { name: String, path: PathBuf, pin: bool }
#[derive(Clone, Copy, PartialEq)]
enum Kind { Head, Card, Cell, Row }
struct Line { y: f32, h: f32, kind: Kind, a: usize, b: usize, text: String, more: bool }
#[derive(Clone, Copy)]
struct Lay { side: R, panel: Option<R>, x: f32, w: f32, top: f32, h: f32 }
/// `on`: e deja desenata in randul ei; pana atunci apare lin, pe o bucata separata, deasupra.
struct Thumb { time: u64, pic: Option<Pix>, len: u64, on: bool }
#[derive(Clone, PartialEq)]
enum Focus { List, Find, Path, Name(PathBuf), Called }
enum Press { Act(F), Ent(usize, (f32, f32), bool), Band((f32, f32), Vec<bool>), Roll(f32), Text }

pub struct Files {
    g: Gfx, h: HWND, gl: Glass, shade: Shade, cfg: Cfg,
    stage: ContainerVisual, flow: ContainerVisual, over: ContainerVisual, view: ContainerVisual,
    tiles: HashMap<usize, Tile>, roll: Option<Tile>, roll_hot: bool, act: Tile, act_on: bool, melt_k: f32, act_hits: Vec<(R, F)>, act_hot: Option<F>, tip: Option<Tile>, pen: Option<Tile>, band: SpriteVisual,
    /// ce s-a schimbat si se redeseneaza o singura data, inainte de urmatorul cadru
    stale: HashSet<usize>, rects: Vec<R>,
    tabs: Vec<Tab>, tab: usize, /** filele inchise, de redeschis, si locul lor */ shut: Vec<(usize, Tab)>, /** deschisa fara un folder anume: filele ei raman pentru data viitoare */ own: bool, gen: u32, wait: bool, err: String, watch: Option<load::Watch>,
    /// fisierele ascunse si cele de sistem se vad?
    see: (bool, bool), places: Vec<Place>, disks: Vec<Disk>, clouds: Vec<(PathBuf, String)>, /** doar in cloud, dupa Google Drive */ online: HashSet<PathBuf>, sy: f32, known: Vec<(PathBuf, &'static str)>,
    ents: Vec<Ent>, sel: Vec<bool>, cur: Option<usize>, anc: usize, hot: Option<usize>, aim: Option<(PathBuf, Option<usize>)>, lines: Vec<Line>, tall: f32, wide: bool, lw: f32,
    y: f32, to: f32, live: bool, then: std::time::Instant, want: Vec<PathBuf>, show_want: bool,
    look: Look, seek: Option<String>, seek_id: u32, seeking: bool,
    thumbs: HashMap<PathBuf, Thumb>, icons: HashMap<(String, u32), Option<Pix>>, asked: HashSet<(String, u32)>, counts: HashMap<PathBuf, u32>, info: Option<(PathBuf, Info)>, info_ask: PathBuf, fresh: Vec<(u64, PathBuf, f32, Tile)>,
    /// marimea folderelor: ce s-a aflat, pentru care se cere acum si numarul cererii
    sums: HashMap<PathBuf, Sum>, sum_of: Vec<(PathBuf, u64)>, sum_id: u32,
    /// redenumirea mai multora: cele alese (si care sunt foldere) si numele luate de celelalte
    group: Vec<(PathBuf, bool)>, taken: HashSet<String>,
    /// previzualizarea cu Space; `held`: tasta e tinuta apasata, nu apasata din nou
    peek: Option<peek::Peek>, held: bool,
    focus: Focus, ed: Field, off: f32, lit: bool, idle: u32, clicks: (u64, f32, u8), typed: (String, u64),
    press: Option<Press>, at: (f32, f32), inside: bool, tip_for: Option<(String, R)>, hold: Option<usize>,
    cut: HashSet<PathBuf>, cut_id: u32, undo: Vec<Vec<Back>>, busy: u32, say: Option<(String, bool)>, /** langa text sta Undo */ say_undo: bool,
    /// paznicul Cosului si daca are ceva in el; iconita din stanga se schimba singura
    guard: Option<load::Watch>, full: Option<bool>,
    /// operatiile in curs, intrebarea de pe ecran si cele care asteapta; `quit`: inchisa, dar mai are de lucru
    tasks: Vec<ask::Task>, card: Option<ask::Card>, dlg: Option<ask::Dlg>, line: VecDeque<(ask::Quiz, std::sync::mpsc::Sender<ask::Reply>)>, quit: bool,
    /// aplicatia pentru care alegem un fisier
    ask: Option<picker::Asked>, asking: bool,
}

/// „Acest PC”, ca argument: calea lui e goala.
const PC: &str = "::";
pub fn arg(p: &Path) -> String { if p.as_os_str().is_empty() { PC.into() } else { p.to_string_lossy().into() } }
/// Cosul, asa cum il cere Start.
pub const TRASH: &str = "shell:RecycleBinFolder";
/// Ce ar deschide Explorer deschidem noi: folderele si iconita File Explorer.
pub fn route(mut a: Vec<String>) -> Vec<String> {
    if a.len() == 3 && a[1] == "--open" {
        let t = a[2].clone();
        if crate::apps::is_calc(&t) { crate::opts::load(); if crate::opts::on(crate::opts::S::Calc) { return vec![a[0].clone(), "--calculator".into()] } }
        if t == TRASH { return vec![a[0].clone(), "--cos".into()] }
        let to = if t.ends_with("\\Microsoft.Windows.Explorer") { Some(String::new()) } else if t == "shell:MyComputerFolder" { Some(PC.into()) } else if (t.contains(":\\") || t.starts_with("\\\\")) && Path::new(&t).is_dir() { Some(t) } else { None };
        if let Some(t) = to { a[1] = "--fisiere".into(); a[2] = t }
    }
    a
}
pub fn main(a: &[String]) -> bool {
    let mut ask = None;
    let (path, pick) = match a.get(1).map(String::as_str) {
        Some("--fisiere") => (a.get(2).map(PathBuf::from), None),
        // de pe desktop si din Start; daca e deja deschis, vine el in fata
        Some("--cos") => if bin_front() { return true } else { (Some(bin::BIN.into()), None) },
        Some("--arata") => { let p = PathBuf::from(a.get(2).cloned().unwrap_or_default()); (p.parent().map(|p| p.into()), Some(p)) }
        Some("--iau") => {
            unsafe { let _ = windows::Win32::System::Com::CoInitializeEx(None, windows::Win32::System::Com::COINIT_APARTMENTTHREADED); }
            let Some((d, f)) = take::take(HWND(a.get(2).and_then(|h| h.parse::<isize>().ok()).unwrap_or(0) as _)) else { return true };
            if bin::is(&d) && bin_front() { return true }
            (Some(d), f)
        }
        Some("--alege") => {
            unsafe { let _ = windows::Win32::UI::HiDpi::SetProcessDpiAwarenessContext(windows::Win32::UI::HiDpi::DPI_AWARENESS_CONTEXT_PER_MONITOR_AWARE_V2); let _ = windows::Win32::System::Com::CoInitializeEx(None, windows::Win32::System::Com::COINIT_APARTMENTTHREADED); }
            ask = picker::read(HWND(a.get(2).and_then(|h| h.parse::<isize>().ok()).unwrap_or(0) as _));
            let Some(k) = &ask else { return true };
            (k.dir.clone(), None)
        }
        _ => return false,
    };
    std::panic::set_hook(Box::new(|i| crate::log(&format!("fisiere, panica: {i}"))));
    if let Err(e) = run(path, pick, ask) { crate::log(&format!("fisiere: {e}")) }
    true
}
fn bin_front() -> bool {
    unsafe {
        let Ok(h) = FindWindowExW(None, None, CLASS, w!("Recycle Bin")) else { return false };
        if IsIconic(h).as_bool() {
            let mut p = WINDOWPLACEMENT { length: size_of::<WINDOWPLACEMENT>() as u32, ..Default::default() };
            let _ = GetWindowPlacement(h, &mut p);
            let mid = (p.rcNormalPosition.left + p.rcNormalPosition.right) / 2;
            SendMessageTimeoutW(h, A_RISE, WPARAM(mid as u16 as usize), LPARAM(0), SMTO_ABORTIFHUNG, 1000, None);
        }
        sys::front(h);
        true
    }
}
/// Nu mai e deschisa alta fereastra de fisiere.
fn alone() -> bool {
    unsafe {
        let mut h = None;
        while let Ok(n) = FindWindowExW(None, h, CLASS, None) { if IsWindowVisible(n).as_bool() { return false } h = Some(n) }
        true
    }
}
fn run(path: Option<PathBuf>, pick: Option<PathBuf>, ask: Option<picker::Asked>) -> Result<()> {
    unsafe {
        #[cfg(feature = "probe")]
        let t0 = std::time::Instant::now();
        let _ = windows::Win32::UI::HiDpi::SetProcessDpiAwarenessContext(windows::Win32::UI::HiDpi::DPI_AWARENESS_CONTEXT_PER_MONITOR_AWARE_V2);
        windows::Win32::System::Ole::OleInitialize(None)?;
        let id = sys::wide(AUMID);
        let _ = SetCurrentProcessExplicitAppUserModelID(PCWSTR(id.as_ptr()));
        sys::dark_menus();
        let me: HINSTANCE = GetModuleHandleW(None)?.into();
        let wc = WNDCLASSW { style: CS_DBLCLKS, lpfnWndProc: Some(proc), hInstance: me, lpszClassName: CLASS, hCursor: LoadCursorW(None, IDC_ARROW)?, ..Default::default() };
        RegisterClassW(&wc);
        RegisterClassW(&WNDCLASSW { lpfnWndProc: Some(plain), hInstance: me, lpszClassName: w!("AburUmbra"), ..Default::default() });
        let mut cfg = Cfg::load();
        if let Some(p) = ask.as_ref().and_then(|a| a.spot()) { cfg.pos = Some(p); cfg.max = false }
        let own = ask.is_none() && pick.is_none() && path.as_ref().is_none_or(|p| p.as_os_str().is_empty());
        let kept = if own && crate::opts::on(crate::opts::S::Tabs) && alone() { cfg.kept() } else { None };
        let (pos, s) = place(&cfg);
        let h = CreateWindowExW(WS_EX_NOREDIRECTIONBITMAP, CLASS, w!("Files"), WS_OVERLAPPEDWINDOW, pos[0], pos[1], pos[2], pos[3], None, None, Some(me), None)?;
        WND.store(h.0 as isize, SeqCst);
        // numele de program se citeste de pe fereastra, nu de pe proces
        if let Ok(st) = PropertiesSystem::SHGetPropertyStoreForWindow::<PropertiesSystem::IPropertyStore>(h) { let _ = st.SetValue(&windows::Win32::Storage::EnhancedStorage::PKEY_AppUserModel_ID, &AUMID.into()); let _ = st.Commit(); }
        // la creare Windows ii pune o rama; asta il face sa ne intrebe din nou
        let _ = SetWindowPos(h, None, 0, 0, 0, 0, SWP_FRAMECHANGED | SWP_NOMOVE | SWP_NOSIZE | SWP_NOZORDER | SWP_NOACTIVATE);
        // colturile si umbra le facem noi, mai mari decat cele din Windows
        let (round, none) = (DWMWCP_DONOTROUND, 0xFFFF_FFFEu32);
        let _ = DwmSetWindowAttribute(h, DWMWA_WINDOW_CORNER_PREFERENCE, &round as *const _ as _, 4);
        let _ = DwmSetWindowAttribute(h, DWMWA_BORDER_COLOR, &none as *const _ as _, 4);
        let sh = CreateWindowExW(WS_EX_NOREDIRECTIONBITMAP | WS_EX_LAYERED | WS_EX_TRANSPARENT | WS_EX_NOACTIVATE | WS_EX_TOOLWINDOW, w!("AburUmbra"), w!(""), WS_POPUP, 0, 0, 1, 1, None, None, Some(me), None)?;
        let g = Gfx::new()?;
        let shade = Shade::new(&g, sh, s, RAD, 1.)?;
        let mut gl = Glass::new(&g, h, pos[2] as f32 / s, pos[3] as f32 / s, s, RAD)?;
        gl.veil = 0.52;
        gl.set_blur(sys::transparency());
        let c = &g.comp;
        let (view, stage, flow, over) = (c.CreateContainerVisual()?, c.CreateContainerVisual()?, c.CreateContainerVisual()?, c.CreateContainerVisual()?);
        view.SetClip(&c.CreateInsetClip()?)?;
        view.Children()?.InsertAtTop(&stage)?; stage.Children()?.InsertAtTop(&flow)?; flow.Children()?.InsertAtTop(&over)?;
        gl.body.Children()?.InsertAtTop(&view)?;
        let act = Tile::new(&g, view::BAR_W, view::BAR_H, s)?;
        act.vis.SetOpacity(0.)?;
        gl.body.Children()?.InsertAtTop(&act.vis)?;
        let band = c.CreateSpriteVisual()?;
        band.SetBrush(&c.CreateColorBrushWithColor(tone(58))?)?;
        band.SetIsVisible(false)?;
        over.Children()?.InsertAtTop(&band)?;
        let known: Vec<(PathBuf, &str)> = [(&FOLDERID_Desktop, "Desktop"), (&FOLDERID_Downloads, "Downloads"), (&FOLDERID_Documents, "Documents"), (&FOLDERID_Pictures, "Pictures"), (&FOLDERID_Videos, "Videos"), (&FOLDERID_Music, "Music")].iter().map(|k| (sys::folder(k.0), k.1)).collect();
        let _ = bin::KNOWN.set(known.clone());
        load::start();
        let first = match path { Some(p) if p.as_os_str() == PC => PathBuf::new(), Some(p) if !p.as_os_str().is_empty() => p, _ => kept.as_ref().map_or_else(|| known[1].0.clone(), |k| k.0[k.1].clone()) };
        let (tabs, tab) = kept.map_or_else(|| (vec![Tab::default()], 0), |k| (k.0.into_iter().map(|at| Tab { at, ..Default::default() }).collect(), k.1));
        let max = cfg.max;
        let mut f = Box::new(Files {
            g, h, gl, shade, cfg, stage, flow, over, view, tiles: HashMap::new(), roll: None, roll_hot: false, act, act_on: false, melt_k: 0., act_hits: vec![], act_hot: None, tip: None, pen: None, band,
            stale: HashSet::new(), rects: vec![],
            tabs, tab, shut: vec![], own, gen: 0, wait: false, err: String::new(), watch: None, places: vec![], disks: vec![], clouds: vec![], online: HashSet::new(), sy: 0., known,
            ents: vec![], sel: vec![], cur: None, anc: 0, hot: None, aim: None, lines: vec![], tall: 0., wide: false, lw: 0., y: 0., to: 0., live: false, then: std::time::Instant::now(), want: vec![], show_want: false,
            see: load::hidden_shown(), look: Look { list: false, by: 0, down: false }, seek: None, seek_id: 0, seeking: false,
            thumbs: HashMap::new(), icons: HashMap::new(), asked: HashSet::new(), counts: HashMap::new(), info: None, info_ask: PathBuf::new(), fresh: vec![],
            sums: HashMap::new(), sum_of: vec![], sum_id: 0, group: vec![], taken: HashSet::new(), peek: None, held: false,
            focus: Focus::List, ed: Field::default(), off: 0., lit: false, idle: 0, clicks: (0, 0., 0), typed: (String::new(), 0),
            press: None, at: (-1., -1.), inside: false, tip_for: None, hold: None, cut: HashSet::new(), cut_id: 0, undo: vec![], busy: 0, say: None, say_undo: false, guard: load::Watch::bin(), full: None, tasks: vec![], card: None, dlg: None, line: VecDeque::new(), quit: false, asking: ask.is_some(), ask,
        });
        f.fill_places();
        if let Some(p) = pick { f.want = vec![p]; f.show_want = true }
        f.fit();
        f.enter(first, 0., false);
        load::find_disks();
        if f.ask.is_none() { load::bg(|| post(Msg::Bin(bin::full()))) }
        if let Some(a) = &f.ask { a.bind(h); SetTimer(Some(h), T_ASK, 100, None); }
        APP.set(Some(f));
        let _ = ops::Catch::on(h);
        let _ = AddClipboardFormatListener(h);
        #[cfg(feature = "probe")]
        crate::log(&format!("fisiere: gata de afisat in {:?}", t0.elapsed()));
        // in probe nu luam tastele omului
        let test = cfg!(feature = "probe") && std::env::var_os("ABUR_PROBA").is_some();
        let _ = ShowWindow(h, if test { SW_SHOWNOACTIVATE } else if max { SW_SHOWMAXIMIZED } else { SW_SHOW });
        if !test { sys::front(h) }
        with(|f| { f.fit(); f.called_open() });
        crate::mem("fisiere deschis");
        let mut m = MSG::default();
        loop {
            if with(|f| f.live) == Some(true) {
                if !PeekMessageW(&mut m, None, 0, 0, PM_REMOVE).as_bool() { with(|f| f.frame()); let _ = DwmFlush(); continue }
            } else if !PeekMessageW(&mut m, None, 0, 0, PM_REMOVE).as_bool() {
                with(|f| f.flush());
                if !GetMessageW(&mut m, None, 0, 0).as_bool() { break }
            }
            if m.message == WM_QUIT { break }
            let _ = TranslateMessage(&m);
            DispatchMessageW(&m);
            while let Some(l) = LATER.with_borrow_mut(|q| q.pop_front()) { with(|f| f.flush()); MODAL.store(true, SeqCst); run_later(l); MODAL.store(false, SeqCst) }
        }
        APP.with(|a| { if let Ok(mut a) = a.try_borrow_mut() { a.take(); } });
        menu::gone_all();
        Ok(())
    }
}
/// Fara animatiile Windows, cat o facem noi.
unsafe fn still(h: HWND, on: bool) { let v = BOOL::from(on); let _ = DwmSetWindowAttribute(h, DWMWA_TRANSITIONS_FORCEDISABLED, &v as *const _ as _, 4); }
unsafe extern "system" fn plain(h: HWND, m: u32, w: WPARAM, l: LPARAM) -> LRESULT { DefWindowProcW(h, m, w, l) }
/// Unde se deschide: unde ai lasat-o ultima data, putin mutata daca mai e una deschisa acolo.
fn place(c: &Cfg) -> ([i32; 4], f32) {
    unsafe {
        let (m, s) = sys::primary();
        let (w, h) = (((1376. * s) as i32).min((m.right - m.left) * 9 / 10), ((808. * s) as i32).min((m.bottom - m.top) * 86 / 100));
        let mut p = c.pos.unwrap_or([m.left + (m.right - m.left - w) / 2, m.top + (m.bottom - m.top - h) / 2, w, h]);
        let r = RECT { left: p[0] + 80, top: p[1], right: p[0] + p[2] - 80, bottom: p[1] + 60 };
        // monitorul de atunci poate fi scos intre timp
        if MonitorFromRect(&r, MONITOR_DEFAULTTONULL).is_invalid() { p = [m.left + (m.right - m.left - w) / 2, m.top + (m.bottom - m.top - h) / 2, w, h] }
        let mut o = None;
        while let Ok(x) = FindWindowExW(None, o, CLASS, None) {
            let mut q = RECT::default();
            let _ = GetWindowRect(x, &mut q);
            if (q.left - p[0]).abs() < 12 && (q.top - p[1]).abs() < 12 { p[0] += (32. * s) as i32; p[1] += (32. * s) as i32; o = None } else { o = Some(x) }
        }
        let mon = MonitorFromPoint(POINT { x: p[0] + p[2] / 2, y: p[1] + p[3] / 2 }, MONITOR_DEFAULTTONEAREST);
        let (mut x, mut y) = (96, 96);
        let _ = windows::Win32::UI::HiDpi::GetDpiForMonitor(mon, windows::Win32::UI::HiDpi::MDT_EFFECTIVE_DPI, &mut x, &mut y);
        (p, x as f32 / 96.)
    }
}

// ---------- mesajele ferestrei ----------
unsafe extern "system" fn proc(h: HWND, m: u32, w: WPARAM, l: LPARAM) -> LRESULT {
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
            let s = windows::Win32::UI::HiDpi::GetDpiForWindow(h).max(96) as f32 / 96.;
            (*(l.0 as *mut MINMAXINFO)).ptMinTrackSize = POINT { x: (760. * s) as i32, y: (440. * s) as i32 };
            return LRESULT(0);
        }
        // Dockul ne redeschide: crestem singuri din iconita lui, cu sticla adevarata de la inceput. Animatia Windows
        // ar avea in spate doar tapetul si la sfarsit s-ar schimba brusc.
        A_RISE => {
            still(h, true);
            with(|f| { let _ = f.gl.body.StopAnimation(h!("Opacity")); let _ = f.gl.body.SetOpacity(0.); });
            let _ = ShowWindow(h, SW_RESTORE);
            with(|f| { f.fit(); f.rise(w.0 as u16 as i16 as i32) });
            SetTimer(Some(h), T_RISE, 320, None);
            return LRESULT(1);
        }
        WM_NCACTIVATE => return LRESULT(1),
        WM_NCPAINT => return LRESULT(0),
        WM_ERASEBKGND => return LRESULT(1),
        WM_PAINT => { let mut p = PAINTSTRUCT::default(); BeginPaint(h, &mut p); let _ = EndPaint(h, &p); return LRESULT(0) }
        WM_NCHITTEST => return LRESULT(with(|f| f.zone(l.0)).unwrap_or(HTCLIENT) as isize),
        WM_DESTROY => { let _ = windows::Win32::System::Ole::RevokeDragDrop(h); PostQuitMessage(0); return LRESULT(0) }
        _ => {}
    }
    match with(|f| { let r = f.on(m, w, l); if MODAL.load(SeqCst) || m == WM_SIZE { f.flush() } r }) {
        Some(Some(r)) => return r,
        // marimea s-a schimbat chiar din codul nostru: o luam in seama imediat dupa
        None if m == WM_SIZE || m == WM_WINDOWPOSCHANGED => { let _ = PostMessageW(Some(h), A_FIT, WPARAM(0), LPARAM(0)); }
        _ => {}
    }
    DefWindowProcW(h, m, w, l)
}
fn xy(l: isize) -> POINT { POINT { x: (l as i16) as i32, y: ((l >> 16) as i16) as i32 } }
/// Pe desktopul ascuns al probelor nu exista taste adevarate: 1 = Ctrl, 2 = Shift.
#[cfg(feature = "probe")]
static MODS: std::sync::atomic::AtomicU32 = std::sync::atomic::AtomicU32::new(0);
fn down(v: VIRTUAL_KEY) -> bool {
    #[cfg(feature = "probe")]
    if MODS.load(std::sync::atomic::Ordering::SeqCst) & match v { VK_CONTROL => 1, VK_SHIFT => 2, _ => 0 } != 0 { return true }
    unsafe { GetKeyState(v.0 as i32) < 0 }
}

impl Files {
    fn dir(&self) -> &Path { &self.tabs[self.tab].at }
    fn bin(&self) -> bool { bin::is(self.dir()) }
    /// Aici nu se pot pune fisiere: This PC sau lista de foldere a unui server.
    fn bare(&self) -> bool { self.pc() || self.seek.is_none() && places::server(self.dir()).is_some() }
    fn pc(&self) -> bool { self.dir().as_os_str().is_empty() && self.seek.is_none() }
    fn lay(&self) -> Lay {
        let (w, h) = (self.gl.w, self.gl.h);
        let panel = (self.cfg.panel && w >= 1060.).then(|| r(w - 10. - PANEL, 56., PANEL, h - 66.));
        let x = 34. + SIDE;
        let right = panel.map_or(w - 32., |p| p.x - 22.);
        let top = TOP + if self.look.list && !self.pc() { 30. } else { 0. };
        Lay { side: r(10., 10., SIDE, h - 20.), panel, x, w: right - x, top, h: h - top - 10. - if self.ask.is_some() { picker::FOOT } else { 0. } }
    }
    fn on(&mut self, m: u32, w: WPARAM, l: LPARAM) -> Option<LRESULT> {
        let ok = Some(LRESULT(0));
        let p = (xy(l.0).x as f32 / self.gl.s, xy(l.0).y as f32 / self.gl.s);
        unsafe {
            match m {
                A_BOX => { let v = std::mem::take(&mut *BOX.lock().unwrap()); for x in v { self.msg(x) } self.wake(); ok }
                A_FIT => { self.fit(); ok }
                _ if m == crate::opts::msg() => { self.retune(); ok }
                #[cfg(feature = "probe")]
                A_TEST => { self.test(w.0, l.0); ok }
                WM_SIZE => { if w.0 as u32 != SIZE_MINIMIZED { self.fit() } else { self.peek_close(); self.shade.show(&self.g, false) } ok }
                WM_WINDOWPOSCHANGED => { let p = &*(l.0 as *const WINDOWPOS); if p.flags.0 & SWP_HIDEWINDOW.0 != 0 { self.shade.show(&self.g, false) } else if !IsIconic(self.h).as_bool() { self.shade.fit(self.h); self.small_follow() } None }
                WM_DPICHANGED => { let q = &*(l.0 as *const RECT); self.rescale((w.0 & 0xFFFF) as f32 / 96.); let _ = SetWindowPos(self.h, None, q.left, q.top, q.right - q.left, q.bottom - q.top, SWP_NOZORDER | SWP_NOACTIVATE); self.lw = 0.; self.fit(); ok }
                WM_SETTINGCHANGE => { let b = sys::transparency(); self.gl.set_blur(b); self.chrome(None); None }
                WM_ACTIVATE => { if w.0 & 0xFFFF == 0 { self.tip_off(); self.lit = false; self.chrome_ed() } else { self.look_again() } None }
                WM_CLIPBOARDUPDATE => { if !self.cut.is_empty() && GetClipboardSequenceNumber() != self.cut_id { self.cut.clear(); self.repaint() } ok }
                WM_DEVICECHANGE => { load::find_disks(); None }
                WM_TIMER => { self.timer(w.0); ok }
                // se inchide calculatorul: fereastra nu mai primeste WM_CLOSE
                WM_ENDSESSION => { if w.0 != 0 { self.remember() } ok }
                WM_CLOSE => if self.refuse() && self.leave_now() { None } else { ok },
                WM_MOUSEMOVE => { self.moved(p); ok }
                WM_MOUSELEAVE => { self.inside = false; self.at = (-1., -1.); self.hover(); ok }
                WM_NCMOUSEMOVE => { if w.0 as u32 == HTMAXBUTTON { let s = xy(l.0); self.at = self.to_client(s); let mut t = TRACKMOUSEEVENT { cbSize: size_of::<TRACKMOUSEEVENT>() as u32, dwFlags: TME_LEAVE | TME_NONCLIENT, hwndTrack: self.h, dwHoverTime: 0 }; let _ = TrackMouseEvent(&mut t); self.hover(); return ok } if self.gl.hover.is_some() { self.at = (-1., -1.); self.hover() } None }
                WM_NCMOUSELEAVE => { self.at = (-1., -1.); self.hover(); None }
                WM_NCLBUTTONDOWN if w.0 as u32 == HTMAXBUTTON => ok,
                WM_NCLBUTTONUP if w.0 as u32 == HTMAXBUTTON => { self.do_act(F::Max); ok }
                WM_NCLBUTTONDOWN => { self.leave(true); None }
                WM_LBUTTONDOWN | WM_LBUTTONDBLCLK => { self.press(p, m == WM_LBUTTONDBLCLK); ok }
                WM_LBUTTONUP => { self.release(p); ok }
                WM_CAPTURECHANGED => { if matches!(self.press, Some(Press::Band(..))) { let _ = self.band.SetIsVisible(false); } self.press = None; self.bar_fit(); ok }
                WM_RBUTTONDOWN => { self.leave(true); self.pick_under(p); ok }
                WM_RBUTTONUP => { self.context(p); ok }
                WM_CONTEXTMENU => { if l.0 == -1 { let at = self.spot(); later(if self.count() > 0 { Later::Files(false, at) } else { Later::Blank(false, at) }) } ok }
                WM_MBUTTONUP => { self.middle(p); ok }
                WM_XBUTTONUP => { if w.0 >> 16 == 1 { self.step_back(false) } else { self.step_back(true) } Some(LRESULT(1)) }
                WM_MOUSEWHEEL => { let p = self.to_client(xy(l.0)); self.wheel(p, (w.0 >> 16) as i16); ok }
                WM_KEYDOWN | WM_SYSKEYDOWN => { self.held = l.0 >> 30 & 1 != 0; self.key(VIRTUAL_KEY(w.0 as u16), m == WM_SYSKEYDOWN).then_some(LRESULT(0)) }
                WM_CHAR => { self.char(w.0 as u16); ok }
                WM_SETCURSOR if l.0 as u32 & 0xFFFF == HTCLIENT => { let t = self.text_at(self.at); SetCursor(Some(LoadCursorW(None, if t { IDC_IBEAM } else { IDC_ARROW }).ok()?)); Some(LRESULT(1)) }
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
            let (e, k) = (6., 16.);
            let (lf, rt, tp, bt) = (p.0 < e, p.0 >= w - e, p.1 < e, p.1 >= h - e);
            let (lk, rk, tk, bk) = (p.0 < k, p.0 >= w - k, p.1 < k, p.1 >= h - k);
            if tp && lk || lf && tk { return HTTOPLEFT } if tp && rk || rt && tk { return HTTOPRIGHT }
            if bt && lk || lf && bk { return HTBOTTOMLEFT } if bt && rk || rt && bk { return HTBOTTOMRIGHT }
            if lf { return HTLEFT } if rt { return HTRIGHT } if tp { return HTTOP } if bt { return HTBOTTOM }
        }
        match self.gl.at(p) {
            Some((_, Act::F(F::Max))) => HTMAXBUTTON,
            Some(_) => HTCLIENT,
            None if p.1 < 20. || p.1 < 66. && p.0 > SIDE + 10. => HTCAPTION,
            None => HTCLIENT,
        }
    }
    fn rescale(&mut self, s: f32) {
        if s == self.gl.s { return }
        self.peek_close();
        self.gl.s = s;
        self.tiles.clear(); let _ = self.flow.Children().and_then(|c| c.RemoveAll()); let _ = self.flow.Children().and_then(|c| c.InsertAtTop(&self.over));
        self.roll = None; self.tip = None; self.pen = None; self.icons.clear(); self.asked.clear(); self.thumbs.clear();
        self.small_scale();
        if let Ok(t) = Tile::new(&self.g, view::BAR_W, view::BAR_H, s) { let _ = self.act.vis.Parent().and_then(|p| p.Children()).and_then(|c| { c.Remove(&self.act.vis)?; c.InsertAtTop(&t.vis) }); let _ = t.vis.SetOpacity(0.); self.act = t; self.act_on = false; }
    }
    fn fit(&mut self) {
        unsafe {
            let mut c = RECT::default();
            let _ = GetClientRect(self.h, &mut c);
            if c.right < 50 || c.bottom < 50 || IsIconic(self.h).as_bool() { return }
            let z = IsZoomed(self.h).as_bool();
            let s = self.gl.s;
            self.gl.round(if z { 0. } else { RAD });
            let _ = self.gl.size(c.right as f32 / s, c.bottom as f32 / s);
            let l = self.lay();
            if l.w != self.lw { self.layout() }
            self.to = self.to.clamp(0., self.most()); self.y = self.y.clamp(0., self.most());
            self.place_view();
            self.sync();
            self.chrome(None);
            self.bar_place();
            // latita pana apare panoul: afla acum ce n-a avut unde sa arate
            if l.panel.is_some() && self.count() > 0 { self.panel_ask() }
            if IsWindowVisible(self.h).as_bool() { self.shade.fit(self.h); self.shade.show(&self.g, !z); self.small_follow() }
        }
    }
    fn rise(&self, x: i32) {
        let b = self.gl.rect();
        let _ = self.gl.zoom(&self.g, true, 230, ((x - b.left) as f32 / (b.right - b.left).max(1) as f32, 1.), 0.5, 0.25);
    }
    fn place_view(&self) {
        let (l, s) = (self.lay(), self.gl.s);
        let _ = self.view.SetOffset(Vector3 { X: ((l.x - OUT) * s).round(), Y: (l.top * s).round(), Z: 0. });
        let _ = self.view.SetSize(Vector2 { X: ((l.w + 2. * OUT) * s).ceil(), Y: (l.h * s).floor() });
    }
    fn remember(&mut self) {
        // langa o aplicatie stam altfel decat de obicei
        if self.asking { return }
        unsafe {
            let mut p = WINDOWPLACEMENT { length: size_of::<WINDOWPLACEMENT>() as u32, ..Default::default() };
            if GetWindowPlacement(self.h, &mut p).is_err() { return }
            let r = p.rcNormalPosition;
            // ce au schimbat intre timp celelalte ferestre ramane
            let mut c = Cfg::load();
            c.max = IsZoomed(self.h).as_bool() || IsIconic(self.h).as_bool() && p.flags.0 & WPF_RESTORETOMAXIMIZED.0 != 0;
            c.pos = Some([r.left, r.top, r.right - r.left, r.bottom - r.top]);
            // o fereastra deschisa anume pentru un folder nu le schimba pe cele obisnuite
            if self.own || self.tabs.len() > 1 {
                c.tabs = self.tabs.iter().map(|t| t.at.clone()).filter(|p| p.to_str().is_some()).collect();
                c.tab = self.tab;
                if c.tabs.iter().all(|p| bin::is(p)) { c.tabs.clear() }
            }
            c.save();
        }
    }
    fn save(&mut self, f: impl Fn(&mut Cfg)) { f(&mut self.cfg); let mut c = Cfg::load(); f(&mut c); c.save() }

    // ---------- folderul deschis ----------
    fn fill_places(&mut self) {
        self.places = self.known.iter().map(|k| Place { name: k.1.into(), path: k.0.clone(), pin: false }).collect();
        if let Some(d) = self.disks.iter().find(|d| d.name.starts_with("Google Drive")) { self.places.push(Place { name: "Google Drive".into(), path: d.root.clone(), pin: false }) }
        // ce e deja in lista nu mai apare o data
        for (p, n) in &self.clouds { if !self.cfg.pins.contains(p) && !self.places.iter().any(|x| x.path == *p) { self.places.push(Place { name: n.clone(), path: p.clone(), pin: false }) } }
        // din Cos nu se poate alege nimic pentru o aplicatie
        if self.ask.is_none() { self.places.push(Place { name: bin::NAME.into(), path: bin::BIN.into(), pin: false }) }
        for p in &self.cfg.pins { self.places.push(Place { name: places::tail(p), path: p.clone(), pin: true }) }
        let s = self.gl.s;
        let v: Vec<(String, PathBuf, u32)> = self.places.iter().map(|p| (p.path.to_string_lossy().to_string(), p.path.clone(), (48. * s) as u32)).chain(self.disks.iter().map(|d| (d.root.to_string_lossy().to_string(), d.root.clone(), (48. * s) as u32))).collect();
        for (k, p, px) in v { self.want_icon(k, p, px) }
        // folderul obisnuit, pentru file
        self.want_icon("folder".into(), sys::here(), (48. * s) as u32);
    }
    fn name_of(&self, p: &Path) -> String {
        if p.as_os_str().is_empty() { return "This PC".into() }
        if bin::is(p) { return bin::NAME.into() }
        if let Some(k) = self.known.iter().find(|k| k.0 == p) { return k.1.into() }
        if let Some(d) = self.disks.iter().find(|d| d.root == p) { return d.name.clone() }
        places::tail(p)
    }
    fn look_for(&self, p: &Path) -> Look {
        let (all, new) = (self.cfg.list(), bin::is(p) || self.known.get(1).is_some_and(|k| k.0 == p));
        let l = self.cfg.looks.get(&p.to_string_lossy().to_lowercase()).copied().unwrap_or(Look { list: all, by: new as u8, down: new });
        if self.cfg.same { Look { list: all, ..l } } else { l }
    }
    /// Alta fereastra poate fi schimbat intre timp felul in care se vad folderele.
    fn looks_load(&mut self) { let c = Cfg::load(); (self.cfg.same, self.cfg.list, self.cfg.looks) = (c.same, c.list, c.looks) }
    /// S-a schimbat ceva in setari: culoarea, sticla, vederea sau panoul din dreapta.
    fn retune(&mut self) {
        let hue = crate::opts::hue();
        crate::opts::load();
        self.gl.set_blur(sys::transparency());
        if hue != crate::opts::hue() { let _ = self.g.comp.CreateColorBrushWithColor(tone(58)).and_then(|b| self.band.SetBrush(&b)); }
        let (c, see) = (Cfg::load(), load::hidden_shown());
        if c.panel != self.cfg.panel { self.cfg.panel = c.panel; self.lw = 0.; self.fit(); self.panel_ask() }
        if std::mem::replace(&mut self.see, see) != see { self.again() }
        self.look_again();
        self.chrome(None);
        self.repaint();
    }
    fn look_again(&mut self) {
        if self.gen == 0 { return }
        self.looks_load();
        if self.cfg.same && !self.pc() && self.cfg.list() != self.look.list { let l = Look { list: self.cfg.list(), ..self.look }; self.set_look(l) }
    }
    /// Deschide un folder in fila de acum si tine minte de unde ai plecat.
    fn open_dir(&mut self, p: PathBuf) {
        if p == self.dir() && self.seek.is_none() { return }
        let y = self.y;
        let t = &mut self.tabs[self.tab];
        if p != t.at { let old = std::mem::replace(&mut t.at, p.clone()); t.back.push((old, y)); t.fwd.clear(); }
        self.enter(p, 0., true)
    }
    fn step_back(&mut self, fwd: bool) {
        if self.seek.is_some() && !fwd { self.leave(false); return self.seek_end() }
        let y = self.y;
        let t = &mut self.tabs[self.tab];
        let Some((p, to)) = (if fwd { t.fwd.pop() } else { t.back.pop() }) else { return };
        let old = std::mem::replace(&mut t.at, p.clone());
        // la intoarcere ramane ales folderul din care ai iesit
        if !fwd { self.want = vec![old.clone()] }
        let t = &mut self.tabs[self.tab];
        if fwd { t.back.push((old, y)) } else { t.fwd.push((old, y)) }
        self.enter(p, to, true)
    }
    fn up(&mut self) {
        if self.dir().as_os_str().is_empty() { return }
        let p = places::above(self.dir());
        let old = self.dir().to_path_buf();
        self.want = vec![old]; self.show_want = true;
        self.open_dir(p)
    }
    fn enter(&mut self, p: PathBuf, y: f32, slide: bool) {
        self.leave(false);
        self.seek = None; load::SEEK.fetch_add(1, SeqCst); self.seeking = false; self.ed.clear();
        load::forget();
        self.asked.retain(|a| a.1 != 0);
        self.tabs[self.tab].at = p.clone(); self.tabs[self.tab].y = y;
        self.looks_load();
        self.look = self.look_for(&p);
        self.wide = false; self.hot = None; self.cur = None; self.anc = 0; self.err.clear(); self.info = None; self.info_ask.clear();
        self.ents.clear(); self.sel.clear();
        self.watch = None;
        let t = sys::wide(&self.name_of(&p));
        unsafe { let _ = SetWindowTextW(self.h, PCWSTR(t.as_ptr())); }
        let (id, now) = load::list(p.clone(), 90);
        self.gen = id;
        if !p.as_os_str().is_empty() && !bin::is(&p) && places::server(&p).is_none() { self.watch = load::Watch::new(&p, id) }
        self.wait = now.is_none();
        self.y = y; self.to = y;
        match now { Some(v) => self.fill(v), None => { self.layout(); self.sync(); self.chrome(None) } }
        self.place_view();
        self.bar_fit();
        if slide { let _ = rise(&self.g, &self.stage.cast().unwrap(), (0., 0.), true, 14. * self.gl.s, 220); }
    }
    /// A venit lista folderului (prima data sau dupa o schimbare).
    fn fill(&mut self, v: std::result::Result<Vec<Ent>, String>) {
        self.wait = false;
        match v {
            Err(e) => { self.err = e; self.ents.clear(); self.sel.clear() }
            Ok(v) => { self.err.clear(); self.replace(v) }
        }
        self.layout();
        let most = self.most();
        self.y = self.tabs[self.tab].y.min(most).max(self.y.min(most)); self.tabs[self.tab].y = 0.;
        self.to = self.to.min(most).max(self.y);
        self.take_want();
        self.sync(); self.chrome(None); self.bar_fit(); self.panel_ask();
    }
    fn replace(&mut self, v: Vec<Ent>) {
        let old: HashSet<PathBuf> = self.ents.iter().zip(&self.sel).filter(|x| *x.1).map(|x| x.0.path.clone()).collect();
        let cur = self.cur.and_then(|i| self.ents.get(i)).map(|e| e.path.clone());
        self.ents = v;
        if let Some(a) = &self.ask { self.ents.retain(|e| a.fits(e)) }
        self.sort();
        self.sel = self.ents.iter().map(|e| old.contains(&e.path)).collect();
        self.cur = cur.and_then(|c| self.ents.iter().position(|e| e.path == c));
        self.anc = self.cur.unwrap_or(0);
        self.hot = None;
    }
    fn sort(&mut self) { let b = self.bin(); view::sort(&mut self.ents, self.look, b) }
    /// Alege ce tocmai a aparut (lipit, redenumit, creat).
    fn take_want(&mut self) {
        if self.want.is_empty() { return }
        let v: Vec<bool> = self.ents.iter().map(|e| self.want.iter().any(|w| sys::same(&w.to_string_lossy(), &e.path.to_string_lossy()))).collect();
        let Some(i) = v.iter().position(|x| *x) else { return };
        self.sel = v; self.cur = Some(i); self.anc = i;
        self.want.clear();
        if !self.ent_shown(i) { self.wide = true; self.layout() }
        self.reveal(i);
        if std::mem::take(&mut self.show_want) { self.y = self.to }
    }
    /// Cerut de om: si ce tineam minte despre foldere se afla din nou.
    fn again(&mut self) { self.counts.clear(); self.sums.clear(); self.sum_of.clear(); self.refresh() }
    fn refresh(&mut self) {
        if self.seek.is_some() { let v: Vec<Ent> = self.ents.iter().filter(|e| e.path.exists()).cloned().collect(); if v.len() != self.ents.len() { self.replace(v); self.layout(); self.sync(); self.chrome(None); self.bar_fit() } return }
        let p = self.dir().to_path_buf();
        // iconitele si miniaturile se cer din nou doar pentru ce s-a schimbat
        let (id, now) = load::list(p.clone(), 90);
        self.gen = id;
        // paznicul folderului spune numarul vechi; il reluam cu cel nou
        self.watch = if p.as_os_str().is_empty() || bin::is(&p) || places::server(&p).is_some() { None } else { load::Watch::new(&p, id) };
        self.tabs[self.tab].y = self.y;
        if let Some(v) = now { self.fill(v) }
    }
    fn msg(&mut self, m: Msg) {
        match m {
            Msg::List(g, v) => if g == self.gen { self.fill(v) },
            Msg::Bin(on) => {
                if self.full.replace(on) != Some(on) { let v = self.icons.keys().filter(|k| k.0 == bin::BIN).map(|k| Job::Icon(k.0.clone(), bin::BIN.into(), k.1)).collect(); load::ask(v) }
                if self.bin() { let g = self.gen; self.msg(Msg::Changed(g)) }
            }
            Msg::Changed(g) => if g == self.gen && !matches!(self.focus, Focus::Name(_)) && !matches!(self.press, Some(Press::Band(..) | Press::Ent(..))) { self.refresh() } else if g == self.gen { unsafe { SetTimer(Some(self.h), T_LATE, 400, None); } },
            Msg::Found(id, v, end) => if id == self.seek_id {
                if v.is_empty() && !end { return }
                let mut all = std::mem::take(&mut self.ents); let sel = std::mem::take(&mut self.sel);
                let (old, cur): (HashSet<PathBuf>, _) = (all.iter().zip(&sel).filter(|x| *x.1).map(|x| x.0.path.clone()).collect(), self.cur.and_then(|i| all.get(i)).map(|e| e.path.clone()));
                all.extend(v.into_iter().filter(|e| self.ask.as_ref().is_none_or(|a| a.fits(e))));
                view::sort(&mut all, self.look, self.bin());
                self.sel = all.iter().map(|e| old.contains(&e.path)).collect();
                self.cur = cur.and_then(|c| all.iter().position(|e| e.path == c));
                self.ents = all; self.seeking = !end; self.hot = None;
                self.layout(); self.sync(); self.chrome(None); self.bar_fit();
            },
            Msg::Icon(k, px, p) => {
 self.icons.insert((k.clone(), px), p); self.icon_came(&k) }
            Msg::Thumb(p, time, pic, len) => {
                let at = self.ents.iter().position(|e| e.path == p).and_then(|i| self.line_of(i).map(|n| (i, n))).filter(|x| self.lines[x.1].kind == Kind::Cell && self.tiles.contains_key(&x.1));
                let was = self.thumbs.get(&p).is_some_and(|t| t.pic.is_some());
                let l = self.lay();
                let seen = at.is_some_and(|(_, n)| { let x = &self.lines[n]; x.y + x.h > self.y && x.y < self.y + l.h });
                let soft = pic.is_some() && !was && seen;
                self.thumbs.insert(p.clone(), Thumb { time, pic, len, on: !soft });
                if let Some((i, n)) = at { if !soft || self.appear(i, n).is_err() { if let Some(t) = self.thumbs.get_mut(&p) { t.on = true } self.paint(n) } }
            }
            Msg::Count(p, n) => { let i = self.ents.iter().position(|e| e.path == p); self.counts.insert(p, n); if let Some(n) = i.and_then(|i| self.line_of(i)) { self.paint(n) } }
            Msg::Sum(id, p, time, size, done) => if id == self.sum_id { self.sums.insert(p, Sum { size, time, done, at: std::time::Instant::now() }); self.chrome_panel() },
            Msg::Peek(id, s) => self.peek_show(Some(id), s),
            Msg::Info(p, i) => if p == self.info_ask { self.info = Some((p, i)); self.chrome_panel() },
            Msg::Disks(v, c) => { self.disks = v; self.clouds = c; self.fill_places(); if self.pc() { self.refresh() } self.chrome(None) }
            Msg::Go(p) => self.open_dir(p),
            Msg::Online(id, s) => if id == self.gen && s != self.online { self.online = s; self.repaint(); self.chrome_panel() },
            Msg::Job(l) => self.task(l),
            Msg::Ask(q, tx) => self.quiz(q, tx),
            Msg::Done(o) => {
                // discurile fara paznic se citesc din nou dupa fiecare treaba
                load::bg(|| post(Msg::Bin(bin::full())));
                self.busy = self.busy.saturating_sub(1);
                // ce era inauntrul folderelor s-a putut schimba
                self.sums.clear(); self.sum_of.clear();
                if !o.undo && !o.back.is_empty() { self.undo.push(o.back); if self.undo.len() > 50 { self.undo.remove(0); } }
                if let Some(e) = o.fail { self.tell(e, false) } else if let Some(s) = o.say { self.tell(s, false); self.say_undo = true; self.bar_fit() }
                self.want = o.made.into_iter().filter(|p| p.parent() == Some(self.dir())).collect();
                self.refresh();
                self.want.clear();
                load::find_disks();
                // primul fisier sters de pe un disc ii face abia atunci Cosul
                if self.guard.is_none() { self.guard = load::Watch::bin(); load::bg(|| post(Msg::Bin(bin::full()))) }
            }
        }
    }
    fn icon_came(&mut self, k: &str) {
        let v: Vec<usize> = self.tiles.keys().copied().filter(|n| self.lines.get(*n).is_some_and(|l| self.ents[l.a..l.b].iter().any(|e| load::icon_key(e) == k))).collect();
        for n in v { self.paint(n) }
        if k.contains(":\\") || k == "folder" || k == bin::BIN { let l = self.lay(); self.chrome(Some(l.side)); self.chrome(Some(r(l.x, 10., self.gl.w - l.x, 46.))) }
        if self.lay().panel.is_some() { self.chrome_panel() }
    }
    fn want_icon(&mut self, k: String, p: PathBuf, px: u32) { if self.asked.insert((k.clone(), px)) { load::ask(vec![Job::Icon(k, p, px)]) } }

    // ---------- file ----------
    fn tab_new(&mut self, p: PathBuf, go: bool) {
        let t = Tab { at: p.clone(), ..Default::default() };
        if !go { self.tabs.insert(self.tab + 1, t); return self.chrome(None) }
        let y = self.y;
        self.tabs[self.tab].y = y;
        self.tabs.insert(self.tab + 1, t);
        self.tab += 1;
        self.enter(p, 0., true)
    }
    fn tab_go(&mut self, i: usize) {
        if i == self.tab || i >= self.tabs.len() { return }
        self.tabs[self.tab].y = self.y;
        self.tab = i;
        let (p, y) = (self.tabs[i].at.clone(), self.tabs[i].y);
        self.enter(p, y, true)
    }
    fn tab_shut(&mut self, i: usize) {
        if self.tabs.len() == 1 { unsafe { let _ = PostMessageW(Some(self.h), WM_CLOSE, WPARAM(0), LPARAM(0)); } return }
        if i == self.tab { self.tabs[i].y = self.y }
        let t = self.tabs.remove(i);
        self.shut.push((i, t));
        if self.shut.len() > 30 { self.shut.remove(0); }
        if i == self.tab { self.tab = self.tab.min(self.tabs.len() - 1); let (p, y) = (self.tabs[self.tab].at.clone(), self.tabs[self.tab].y); self.enter(p, y, true) }
        else { if i < self.tab { self.tab -= 1 } self.chrome(None) }
    }

    /// Ultima fila inchisa vine inapoi la locul ei, cu drumul pe care il facusesi in ea.
    fn tab_back(&mut self) {
        let Some((i, t)) = self.shut.pop() else { return self.tell("No closed tabs to reopen.".into(), false) };
        self.tabs[self.tab].y = self.y;
        self.tab = i.min(self.tabs.len());
        let (p, y) = (t.at.clone(), t.y);
        self.tabs.insert(self.tab, t);
        self.enter(p, y, true)
    }

    // ---------- ales ----------
    fn count(&self) -> usize { self.sel.iter().filter(|s| **s).count() }
    fn chosen(&self) -> Vec<PathBuf> { self.ents.iter().zip(&self.sel).filter(|x| *x.1).map(|x| x.0.path.clone()).collect() }
    fn mark(&mut self, v: Vec<bool>) {
        let old = std::mem::replace(&mut self.sel, v);
        let n: HashSet<usize> = (0..old.len()).filter(|i| old[*i] != self.sel[*i]).filter_map(|i| self.line_of(i)).filter(|n| self.tiles.contains_key(n)).collect();
        for n in n { self.paint(n) }
        self.name_taken();
        self.bar_fit(); self.panel_ask();
    }
    fn only(&mut self, i: usize) { let mut v = vec![false; self.ents.len()]; if let Some(x) = v.get_mut(i) { *x = true } self.cur = Some(i); self.anc = i; self.mark(v) }
    fn none(&mut self) { self.cur = None; let v = vec![false; self.ents.len()]; self.mark(v) }
    fn range(&mut self, i: usize, add: bool) {
        let (a, b) = (self.anc.min(i), self.anc.max(i));
        let v = (0..self.ents.len()).map(|k| k >= a && k <= b || add && self.sel[k]).collect();
        self.cur = Some(i);
        self.mark(v)
    }
    fn flip(&mut self, i: usize) { let mut v = self.sel.clone(); v[i] = !v[i]; self.cur = Some(i); self.anc = i; self.mark(v) }
    fn all(&mut self) { if !self.wide { self.wide = true; self.layout(); self.sync() } let v = vec![true; self.ents.len()]; if self.cur.is_none() { self.cur = Some(0) } self.mark(v) }
    /// Folderele alese se aduna abia cand stai pe ele: cu sagetile treci peste multe.
    fn sum_ask(&mut self) {
        let on = self.lay().panel.is_some() && self.ask.is_none() && !self.bin() && !self.pc();
        let v: Vec<(PathBuf, u64)> = if on { self.ents.iter().zip(&self.sel).filter(|x| *x.1 && x.0.dir && x.0.disk.is_none()).map(|x| (x.0.path.clone(), x.0.time)).collect() } else { vec![] };
        if v == self.sum_of { return }
        load::tally_off();
        unsafe { if v.is_empty() { let _ = KillTimer(Some(self.h), T_SUM); } else { SetTimer(Some(self.h), T_SUM, 350, None); } }
        self.sum_of = v;
    }
    fn sum_go(&mut self) {
        let old = |s: &Sum, t: u64| !s.done || s.time != t || s.at.elapsed().as_secs() > 120;
        let v: Vec<(PathBuf, u64)> = self.sum_of.iter().filter(|x| self.sums.get(&x.0).is_none_or(|s| old(s, x.1))).cloned().collect();
        if v.first().is_some_and(|x| !load::cloud(&x.0)) { self.sum_id = load::tally(v) }
    }
    fn panel_ask(&mut self) {
        self.sum_ask();
        self.peek_to();
        let Some(p) = self.lay().panel else { return };
        let one = (self.count() == 1).then(|| self.ents[self.sel.iter().position(|s| *s).unwrap()].clone());
        let (who, s) = (one.as_ref().map(|e| e.path.clone()).unwrap_or_default(), self.gl.s);
        if who != self.info_ask {
            self.info_ask = who.clone(); self.info = None;
            let (w, h) = (((p.w - 28.) * s) as u32, (172. * s) as u32);
            if !who.as_os_str().is_empty() { load::ask(vec![Job::Info(who, w.max(h * 16 / 9).max(400), (w, h))]) }
        }
        if let Some(e) = one { let px = (72. * s) as u32; self.want_icon(load::icon_key(&e), e.path, px) }
        else if !self.pc() { let d = self.dir().to_path_buf(); let px = (72. * s) as u32; self.want_icon(d.to_string_lossy().into(), d, px) }
        self.chrome_panel();
    }

    // ---------- derulare si bucati ----------
    fn most(&self) -> f32 { (self.tall - self.lay().h).max(0.) }
    fn wake(&mut self) { if !self.live { self.then = std::time::Instant::now() } self.live = true }
    fn frame(&mut self) {
        #[cfg(feature = "probe")]
        let t0 = std::time::Instant::now();
        let dt = self.then.elapsed().as_secs_f32().min(0.05);
        self.then = std::time::Instant::now();
        let (y, k) = (self.y, 1. - (-dt / 0.055).exp());
        let mut busy = true;
        if (self.to - self.y).abs() < 0.4 { self.y = self.to; busy = false } else { self.y += (self.to - self.y) * k }
        if y != self.y { self.sync(); if !busy { self.hover() } }
        let want = self.act_on as u8 as f32;
        if self.melt_k != want { let d = dt / 0.18; self.melt_k = if want > self.melt_k { (self.melt_k + d).min(1.) } else { (self.melt_k - d).max(0.) }; self.melt(); busy |= self.melt_k != want }
        if !self.fresh.is_empty() { self.settle(tick()); busy |= !self.fresh.is_empty() }
        busy |= self.peek_step(dt);
        self.live = busy;
        self.flush();
        #[cfg(feature = "probe")]
        LAG.with_borrow_mut(|l| l.push((dt * 1000., t0.elapsed().as_secs_f32() * 1000.)));
    }
    /// Deseneaza tot ce s-a schimbat de data trecuta. O suta de iconite venite deodata inseamna un singur desen.
    fn flush(&mut self) {
        if self.stale.is_empty() && self.rects.is_empty() { return }
        for n in std::mem::take(&mut self.stale) { self.paint_now(n) }
        for a in std::mem::take(&mut self.rects) { self.chrome_now(a) }
        unsafe { SetTimer(Some(self.h), T_TIDY, 1500, None); }
    }
    /// Miniatura noua creste in opacitate deasupra randului; o misca DWM, nu noi la fiecare cadru.
    fn appear(&mut self, i: usize, n: usize) -> Result<()> {
        let c = self.cell(n, i);
        let (w, h) = (c.w, c.h - view::LABEL);
        let t = Tile::new(&self.g, w, h, self.gl.s)?;
        t.draw(&self.g, 0., 0., |k| self.v_pic(k, &self.ents[i], r(0., 0., w, h)));
        t.at(c.x + OUT, c.y);
        t.vis.SetOpacity(0.)?;
        self.flow.Children()?.InsertBelow(&t.vis, &self.over)?;
        let a = self.g.comp.CreateScalarKeyFrameAnimation()?;
        a.InsertKeyFrame(0., 0.)?; a.InsertKeyFrame(1., 1.)?; a.SetDuration(secs(view::FADE as i64))?;
        t.vis.StartAnimation(h!("Opacity"), &a)?;
        self.fresh.push((tick() + view::FADE + 20, self.ents[i].path.clone(), c.y, t));
        self.wake();
        Ok(())
    }
    /// Cele aparute de tot intra in randul lor si bucata de deasupra dispare, in acelasi cadru.
    fn settle(&mut self, now: u64) {
        let (done, rest) = std::mem::take(&mut self.fresh).into_iter().partition(|f| f.0 <= now);
        self.fresh = rest;
        let done: Vec<(u64, PathBuf, f32, Tile)> = done;
        if done.is_empty() { return }
        for f in &done { if let Some(t) = self.thumbs.get_mut(&f.1) { t.on = true } }
        let v: HashSet<usize> = done.iter().filter_map(|f| self.ents.iter().position(|e| e.path == f.1)).filter_map(|i| self.line_of(i)).collect();
        for n in v { self.paint_now(n) }
        if let Ok(k) = self.flow.Children() { for f in done { let _ = k.Remove(&f.3.vis); } }
    }
    /// Miniaturile departe de ce se vede se arunca; Windows le are oricum pe disc.
    fn thin(&mut self, max: usize) {
        if self.thumbs.len() <= max { return }
        let (lo, hi) = (self.y - 1400., self.y + self.lay().h + 1400.);
        let near: HashSet<&PathBuf> = self.lines.iter().filter(|x| x.y + x.h > lo && x.y < hi).flat_map(|l| self.ents[l.a..l.b].iter().map(|e| &e.path)).collect();
        self.thumbs.retain(|p, _| near.contains(p));
        self.asked.retain(|a| a.1 != 0 || near.contains(&PathBuf::from(&a.0)));
    }
    /// Pune la locul lor bucatile vizibile; deseneaza numai ce tocmai intra in vedere.
    fn sync(&mut self) {
        let (l, s) = (self.lay(), self.gl.s);
        let _ = self.flow.SetOffset(Vector3 { X: 0., Y: -(self.y * s).round(), Z: 0. });
        let (lo, hi) = (self.y - 260., self.y + l.h + 260.);
        let first = self.lines.partition_point(|x| x.y + x.h < lo);
        let last = self.lines.partition_point(|x| x.y < hi);
        let gone: Vec<usize> = self.tiles.iter().filter(|(n, _)| self.lines.get(**n).is_none_or(|x| x.y + x.h < lo - 400. || x.y > hi + 400.)).map(|x| *x.0).collect();
        let kids = self.flow.Children().unwrap();
        for n in gone { if let Some(t) = self.tiles.remove(&n) { let _ = kids.Remove(&t.vis); } }
        for n in first..last {
            if self.tiles.contains_key(&n) { continue }
            let x = &self.lines[n];
            let Ok(t) = Tile::new(&self.g, l.w + 2. * OUT, x.h + 2. * OUT, s) else { continue };
            t.at(0., x.y - OUT);
            let _ = kids.InsertAtBottom(&t.vis);
            self.tiles.insert(n, t);
            self.ask_for(n);
            self.paint_now(n);
        }
        self.melt();
        self.roll_fit();
        self.thin(170);
    }
    /// Sub bara de jos lista se stinge lin; la fel sus, cand ai derulat.
    fn melt(&self) {
        let h = self.lay().h;
        let up = (self.y / 24.).min(1.);
        for (y, t) in self.tiles.iter().filter_map(|(n, t)| self.lines.get(*n).map(|x| (x.y - OUT, t))).chain(self.fresh.iter().map(|f| (f.2, &f.3))) {
            let top = y - self.y;
            let (a, b) = (h - 140. - top, h - 54. - top);
            let _ = t.melt(&self.g, if self.melt_k > 0. && top + t.h > h - 140. && top < h { Some((a, b, self.melt_k)) } else if up > 0. && top < 22. && top + t.h > 0. { Some((22. - top, -top, up)) } else { None });
        }
    }
    fn ask_for(&mut self, n: usize) {
        let (s, l) = (self.gl.s, &self.lines[n]);
        let (kind, a, b) = (l.kind, l.a, l.b);
        let mut v = vec![];
        for i in a..b {
            let e = self.ents[i].clone();
            let px = ((match kind { Kind::Card => 42., Kind::Cell => 62., _ => 24. }) * s) as u32;
            self.want_icon(load::icon_key(&e), e.path.clone(), px);
            if kind == Kind::Cell && !e.dir {
                let old = self.thumbs.get(&e.path).is_some_and(|t| t.time != e.time);
                if (self.asked.insert((e.path.to_string_lossy().into(), 0)) || old) && self.thumbs.get(&e.path).is_none_or(|t| t.time != e.time) { let z = ((240. * s) as u32, (139. * s) as u32); v.push(Job::Thumb(e.path, e.time, z.0.max(256), z)) }
            } else if kind == Kind::Card && e.disk.is_none() && !self.counts.contains_key(&e.path) { v.push(Job::Count(e.path)) }
        }
        load::ask(v)
    }
    fn repaint(&mut self) { let v: Vec<usize> = self.tiles.keys().copied().collect(); for n in v { self.paint(n) } }
    fn bar_geo(&self) -> (f32, f32) { let h = self.lay().h - 12.; let n = (h * h / self.tall.max(1.)).clamp(34., h); (self.lay().top + 4. + (h - n) * self.y / self.most().max(1.), n) }
    fn roll_fit(&mut self) {
        if self.most() <= 0. { if let Some(t) = self.roll.take() { if let Ok(c) = self.gl.body.Children() { let _ = c.Remove(&t.vis); } } return }
        let (l, (y, n)) = (self.lay(), self.bar_geo());
        if self.roll.as_ref().is_none_or(|t| (t.h - n).abs() > 0.5) { self.roll_draw(n) }
        if let Some(t) = &self.roll { t.at(l.x + l.w + 8., y) }
    }
    fn roll_draw(&mut self, n: f32) {
        let Ok(c) = self.gl.body.Children() else { return };
        if self.roll.as_ref().is_none_or(|t| (t.h - n).abs() > 0.5) {
            if let Some(t) = self.roll.take() { let _ = c.Remove(&t.vis); }
            self.roll = Tile::new(&self.g, 10., n, self.gl.s).ok();
            if let Some(t) = &self.roll { let _ = c.InsertAbove(&t.vis, &self.view); }
        }
        let hot = self.roll_hot || matches!(self.press, Some(Press::Roll(_)));
        if let Some(t) = &self.roll { let w = if hot { 7. } else { 4. }; t.draw(&self.g, 0., 0., |c| c.fill(r(5. - w / 2., 0., w, n), w / 2., rgb(0xffffff, if hot { 0.5 } else { 0.26 }))) }
    }
    fn reveal(&mut self, i: usize) {
        let Some(n) = self.line_of(i) else { return };
        let (x, h) = (&self.lines[n], self.lay().h);
        let foot = if x.kind == Kind::Row { 64. } else { 74. };
        // primul rand il aratam cu titlul lui cu tot
        let top = if n > 0 && self.lines[n - 1].kind == Kind::Head { self.lines[n - 1].y } else { x.y - 10. };
        if top < self.to { self.to = top.max(0.) } else if x.y + x.h > self.to + h - foot { self.to = (x.y + x.h - h + foot).min(self.most()) }
        if self.to != self.y { self.wake() }
    }

    // ---------- mouse ----------
    fn in_view(&self, p: (f32, f32)) -> bool { let l = self.lay(); p.0 >= l.x - 14. && p.0 < l.x + l.w + 6. && p.1 >= l.top && p.1 < l.top + l.h }
    fn ent_at(&self, p: (f32, f32)) -> Option<usize> {
        if !self.in_view(p) { return None }
        let l = self.lay();
        let q = (p.0 - l.x, p.1 - l.top + self.y);
        let n = self.lines.partition_point(|x| x.y + x.h <= q.1);
        let x = self.lines.get(n)?;
        (x.a..x.b).find(|i| self.cell(n, *i).has(q))
    }
    fn head_at(&self, p: (f32, f32)) -> bool {
        let l = self.lay();
        let q = (p.0 - l.x, p.1 - l.top + self.y);
        self.in_view(p) && self.lines.iter().any(|x| x.more && q.1 >= x.y + x.h - 30. && q.1 < x.y + x.h && q.0 >= 0. && q.0 < 260.)
    }
    fn bar_at(&self, p: (f32, f32)) -> Option<F> { let o = self.bar_pos(); if !self.act_on { return None } self.act_hits.iter().find(|x| x.0.has((p.0 - o.0, p.1 - o.1))).map(|x| x.1) }
    fn on_bar(&self, p: (f32, f32)) -> bool { let o = self.bar_pos(); self.act_on && self.bar_box().has((p.0 - o.0, p.1 - o.1)) }
    fn roll_at(&self, p: (f32, f32)) -> bool { let l = self.lay(); self.most() > 0. && p.0 >= l.x + l.w + 6. && p.0 < l.x + l.w + 20. && p.1 >= l.top && p.1 < l.top + l.h }
    fn text_at(&self, p: (f32, f32)) -> bool {
        match &self.focus { Focus::Name(_) if self.pen_box().is_some_and(|b| b.has(p)) => true, Focus::Path if self.path_box().has(p) => true, _ if self.gl.at(p).is_some_and(|x| x.1 == Act::F(F::Called)) => true, _ => self.gl.at(p).is_some_and(|x| x.1 == Act::F(F::Find)) }
    }
    fn hover(&mut self) {
        if !self.rects.is_empty() { self.flush() }
        let p = self.at;
        let over = self.on_bar(p);
        let a = if over || matches!(self.press, Some(Press::Band(..))) { None } else { self.gl.at(p) };
        if a.map(|x| x.1) != self.gl.hover {
            let old = self.gl.hover.and_then(|h| self.gl.hits.iter().find(|x| x.1 == h)).map(|x| x.0);
            self.gl.hover = a.map(|x| x.1);
            for q in [old, a.map(|x| x.0)].into_iter().flatten() { self.chrome(Some(q.inset(-2.))) }
        }
        let b = self.bar_at(p);
        if b != self.act_hot { self.act_hot = b; self.bar_draw() }
        let h = if over || self.press.as_ref().is_some_and(|p| !matches!(p, Press::Ent(..))) { None } else { self.ent_at(p) };
        if h != self.hot {
            let v: HashSet<usize> = [self.hot, h].into_iter().flatten().filter_map(|i| self.line_of(i)).collect();
            self.hot = h;
            for n in v { self.paint(n) }
        }
        let q = self.roll_at(p);
        if q != self.roll_hot { self.roll_hot = q; if self.roll.is_some() { let n = self.bar_geo().1; self.roll_draw(n) } }
        // explicatia apare daca ramai putin pe loc
        let t = self.tip_text();
        if t.as_ref().map(|t| &t.0) != self.tip_for.as_ref().map(|t| &t.0) { self.tip_off(); self.tip_for = t; if self.tip_for.is_some() { unsafe { SetTimer(Some(self.h), T_TIP, 550, None); } } }
    }
    fn tip_off(&mut self) { unsafe { let _ = KillTimer(Some(self.h), T_TIP); } self.tip_for = None; if let Some(t) = self.tip.take() { if let Ok(c) = self.gl.body.Children() { let _ = c.Remove(&t.vis); } } }
    fn moved(&mut self, p: (f32, f32)) {
        if !self.inside { self.inside = true; unsafe { let mut t = TRACKMOUSEEVENT { cbSize: size_of::<TRACKMOUSEEVENT>() as u32, dwFlags: TME_LEAVE, hwndTrack: self.h, dwHoverTime: 0 }; let _ = TrackMouseEvent(&mut t); } }
        if p == self.at { return }
        self.at = p;
        match &self.press {
            Some(Press::Ent(_, from, _)) => if (p.0 - from.0).hypot(p.1 - from.1) > 5. && !self.bare() { self.press = None; self.tip_off(); unsafe { let _ = ReleaseCapture(); } later(Later::Drag) },
            Some(Press::Band(..)) => self.band_to(p),
            Some(Press::Roll(g)) => { let g = *g; let (l, n) = (self.lay(), self.bar_geo().1); self.to = ((p.1 - g - l.top - 4.) / (l.h - 12. - n).max(1.) * self.most()).clamp(0., self.most()); self.y = self.to; self.sync() }
            Some(Press::Text) => { let i = self.text_index(p); self.ed.set(i, true); self.edited(false) }
            _ => self.hover(),
        }
    }
    fn band_to(&mut self, p: (f32, f32)) {
        let l = self.lay();
        let Some(Press::Band(from, old)) = &self.press else { return };
        let (from, old) = (*from, old.clone());
        let q = ((p.0 - l.x).clamp(-OUT, l.w + OUT), (p.1 - l.top + self.y).clamp(0., self.tall.max(l.h)));
        let b = r(from.0.min(q.0), from.1.min(q.1), (from.0 - q.0).abs(), (from.1 - q.1).abs());
        let s = self.gl.s;
        let _ = self.band.SetOffset(Vector3 { X: (b.x + OUT) * s, Y: b.y * s, Z: 0. });
        let _ = self.band.SetSize(Vector2 { X: b.w * s, Y: b.h * s });
        let _ = self.band.SetIsVisible(b.w + b.h > 4.);
        let mut v = old;
        for (n, x) in self.lines.iter().enumerate() {
            if x.y > b.y + b.h || x.y + x.h < b.y { continue }
            for i in x.a..x.b { let c = self.cell(n, i); if c.x < b.x + b.w && c.x + c.w > b.x && c.y < b.y + b.h && c.y + c.h > b.y { v[i] = !v[i] || !down(VK_CONTROL) } }
        }
        if v != self.sel { self.mark(v) }
        // la margine lista curge singura
        let push = if p.1 > l.top + l.h - 24. { p.1 - (l.top + l.h - 24.) } else if p.1 < l.top + 16. { p.1 - l.top - 16. } else { 0. };
        if push != 0. { self.to = (self.to + push.clamp(-40., 40.)).clamp(0., self.most()); self.wake(); unsafe { SetTimer(Some(self.h), T_HOLD, 16, None); } }
    }
    fn press(&mut self, p: (f32, f32), twice: bool) {
        self.at = p; self.tip_off(); self.flush();
        unsafe { SetCapture(self.h); let _ = SetFocus(Some(self.h)); }
        if let Focus::Name(_) = self.focus { if self.pen_box().is_some_and(|b| b.has(p)) { return self.text_down(p) } }
        if self.focus == Focus::Path && self.path_box().has(p) { return self.text_down(p) }
        if let Some(a) = self.bar_at(p) { self.press = Some(Press::Act(a)); return }
        if self.on_bar(p) { return }
        if let Some((_, Act::F(a))) = self.gl.at(p) {
            if a == F::Called { if self.focus != Focus::Called { self.leave(true); self.called_open() } return self.text_down(p) }
            if a == F::Find { if self.focus != Focus::Find { self.leave(true); self.find_open() } return self.text_down(p) }
            self.leave(true);
            if let F::Tab(i) = a { self.tab_go(i) }
            self.press = Some(Press::Act(a));
            return;
        }
        self.leave(true);
        if self.roll_at(p) {
            let (y, n) = self.bar_geo();
            self.press = Some(Press::Roll(if p.1 >= y && p.1 < y + n { p.1 - y } else { n / 2. }));
            self.roll_draw(n);
            self.at = (0., 0.);
            return self.moved(p);
        }
        if let Some(i) = self.ent_at(p) {
            if twice && !down(VK_CONTROL) && !down(VK_SHIFT) { self.press = None; return self.open_ent(i, false) }
            let had = self.sel[i];
            if down(VK_SHIFT) { self.range(i, down(VK_CONTROL)) } else if down(VK_CONTROL) { if !had { self.flip(i) } } else if !had { self.only(i) } else { self.cur = Some(i) }
            self.press = Some(Press::Ent(i, p, had));
        } else if self.in_view(p) {
            if self.head_at(p) { self.wide = !self.wide; self.layout(); self.to = self.to.min(self.most()); self.y = self.y.min(self.most()); return self.sync() }
            if !down(VK_CONTROL) && !down(VK_SHIFT) { self.none() }
            let l = self.lay();
            self.press = Some(Press::Band((p.0 - l.x, p.1 - l.top + self.y), self.sel.clone()));
        }
    }
    fn release(&mut self, p: (f32, f32)) {
        self.flush();
        let was = self.press.take();
        unsafe { let _ = KillTimer(Some(self.h), T_HOLD); let _ = ReleaseCapture(); }
        match was {
            Some(Press::Act(a)) => if self.bar_at(p) == Some(a) || !self.on_bar(p) && self.gl.at(p).is_some_and(|x| x.1 == Act::F(a)) { self.do_act(a) },
            Some(Press::Ent(i, _, had)) if had && i < self.ents.len() => if down(VK_CONTROL) { self.flip(i) } else if !down(VK_SHIFT) { self.only(i) },
            Some(Press::Band(..)) => { let _ = self.band.SetIsVisible(false); self.bar_fit() }
            Some(Press::Roll(_)) => { let n = self.bar_geo().1; self.roll_draw(n) }
            _ => {}
        }
        self.hover();
    }
    fn pick_under(&mut self, p: (f32, f32)) { self.tip_off(); if let Some(i) = self.ent_at(p).filter(|_| !self.on_bar(p)) { if !self.sel[i] { self.only(i) } } else if self.in_view(p) && !self.on_bar(p) { self.none() } }
    fn context(&mut self, p: (f32, f32)) {
        let sh = down(VK_SHIFT);
        match self.gl.at(p).map(|x| x.1) {
            Some(Act::F(F::Side(i))) => later(Later::Side(i)),
            Some(Act::F(F::Disk(i))) => later(Later::Side(1000 + i)),
            Some(Act::F(F::Grid | F::List | F::Sort)) => later(Later::Sort),
            _ if self.on_bar(p) => {}
            _ => if self.ent_at(p).is_some() { later(Later::Files(sh, None)) } else if self.in_view(p) { later(Later::Blank(sh, None)) },
        }
    }
    fn middle(&mut self, p: (f32, f32)) {
        match self.gl.at(p).map(|x| x.1) {
            Some(Act::F(F::Tab(i) | F::Shut(i))) => return self.tab_shut(i),
            Some(Act::F(F::Side(i))) => { let p = self.places[i].path.clone(); return self.tab_new(p, false) }
            Some(Act::F(F::Disk(i))) => { let p = self.side_disks()[i].root.clone(); return self.tab_new(p, false) }
            _ => {}
        }
        if let Some(e) = self.ent_at(p).map(|i| &self.ents[i]).filter(|e| e.dir && !self.bin()) { let p = e.path.clone(); self.tab_new(p, false) }
    }
    fn wheel(&mut self, p: (f32, f32), d: i16) {
        let d = d as f32 / 120.;
        self.tip_off();
        if p.0 < SIDE + 10. { let m = self.side_most(); let y = (self.sy - d * 76.).clamp(0., m); if y != self.sy { self.sy = y; let a = self.lay().side; self.chrome(Some(a)) } return }
        self.to = (self.to - d * if self.look.list { 120. } else { 150. }).clamp(0., self.most());
        if self.to != self.y { self.wake() }
    }

    // ---------- comenzi ----------
    fn do_act(&mut self, a: F) {
        unsafe {
            match a {
                F::Back => self.step_back(false), F::Fwd => self.step_back(true),
                F::Shut(i) => self.tab_shut(i), F::New => { let p = self.dir().to_path_buf(); self.tab_new(p, true) }
                F::Min => { let _ = ShowWindowAsync(self.h, SW_MINIMIZE); }
                F::Max => { let _ = ShowWindowAsync(self.h, if IsZoomed(self.h).as_bool() { SW_RESTORE } else { SW_MAXIMIZE }); }
                F::Close => { let _ = PostMessageW(Some(self.h), WM_CLOSE, WPARAM(0), LPARAM(0)); }
                F::Wipe => { self.leave(false); self.seek_end() }
                F::Side(i) => { let p = self.places[i].path.clone(); if down(VK_CONTROL) { self.tab_new(p, false) } else { self.open_dir(p) } }
                F::Disk(i) => { let p = self.side_disks()[i].root.clone(); if down(VK_CONTROL) { self.tab_new(p, false) } else { self.open_dir(p) } }
                F::Crumb(i) => { let p = self.crumbs()[i].1.clone(); if p == self.dir() { self.seek_end() } else { self.open_dir(p) } }
                F::Path => self.path_open(),
                F::Grid | F::List => if !self.pc() { let l = Look { list: a == F::List, ..self.look }; self.set_look(l) }
                F::Col(b) => { let l = Look { down: if self.look.by == b { !self.look.down } else { b == 1 || b == 3 }, by: b, ..self.look }; self.set_look(l) }
                F::Sort => later(Later::Sort),
                F::Panel => { let on = !self.cfg.panel; self.save(|c| c.panel = on); self.lw = 0.; self.fit(); self.panel_ask() }
                F::Open => self.open_sel(), F::More => later(Later::Files(false, None)),
                F::Copy => self.clip(false), F::Cut => self.clip(true),
                F::Restore => self.restore(false), F::Empty => self.empty(),
                F::Name => self.name_open(), F::Trash => self.trash(down(VK_SHIFT)),
                F::Share => { let (h, v, d) = (self.h, self.chosen(), self.dir().to_path_buf()); ops::verb(h, &v, &d, "Windows.ModernShare") }
                F::Undo => { self.say = None; self.undo() }
                F::Yes => self.accept(), F::Plus => self.more(), F::Kinds => later(Later::Kinds),
                F::Tab(_) | F::Find | F::Called => {}
            }
        }
    }
    fn set_same(&mut self, on: bool) {
        let (l, k) = (self.look, (self.seek.is_none() && !self.pc()).then(|| self.dir().to_string_lossy().to_lowercase()));
        self.save(|c| { c.same = on; if on { c.list = Some(l.list) } else if let Some(k) = &k { c.looks.insert(k.clone(), l); } });
        self.tell(if !on { "Each folder now keeps its own view." } else if l.list { "Every folder now opens as a list." } else { "Every folder now opens with icons." }.into(), false)
    }
    fn set_look(&mut self, l: Look) {
        if l == self.look { return }
        let (old, same) = (std::mem::replace(&mut self.look, l), self.cfg.same);
        if same && self.cfg.list != Some(l.list) { self.save(|c| c.list = Some(l.list)) }
        // ce s-a ales doar pentru folderul asta ramane scris, daca se renunta la vederea comuna
        if self.seek.is_none() && (!same || (old.by, old.down) != (l.by, l.down)) {
            let k = self.dir().to_string_lossy().to_lowercase();
            self.save(|c| { let list = c.looks.get(&k).filter(|_| same).map_or(l.list, |o| o.list); c.looks.insert(k.clone(), Look { list, ..l }); })
        }
        let v = std::mem::take(&mut self.ents);
        let keep: HashSet<PathBuf> = v.iter().zip(&self.sel).filter(|x| *x.1).map(|x| x.0.path.clone()).collect();
        self.ents = v; self.sort();
        self.sel = self.ents.iter().map(|e| keep.contains(&e.path)).collect();
        self.cur = self.sel.iter().position(|s| *s); self.anc = self.cur.unwrap_or(0); self.hot = None;
        self.layout();
        self.y = 0.; self.to = 0.;
        self.place_view(); self.sync(); self.chrome(None); self.bar_fit();
        let _ = rise(&self.g, &self.stage.cast().unwrap(), (0., 0.), true, 10. * self.gl.s, 200);
    }
    fn open_ent(&mut self, i: usize, tab: bool) {
        if self.bin() { self.only(i); return self.restore(true) }
        let e = self.ents[i].clone();
        if e.dir { return if tab { self.tab_new(e.path, false) } else { self.open_dir(e.path) } }
        if self.ask.is_some() { self.only(i); return self.accept() }
        run_file(self.h, e.path)
    }
    fn open_sel(&mut self) {
        if self.bin() { return self.restore(true) }
        if self.ask.is_some() { return self.accept() }
        let v: Vec<usize> = (0..self.ents.len()).filter(|i| self.sel[*i]).collect();
        if let [i] = v[..] { return self.open_ent(i, false) }
        let v: Vec<Ent> = v.iter().take(20).map(|i| self.ents[*i].clone()).collect();
        for e in v { if e.dir { self.tab_new(e.path, false) } else { run_file(self.h, e.path) } }
    }
    fn clip(&mut self, cut: bool) {
        let v = self.chosen();
        // din Cos ceva se poate muta, nu copia
        if v.is_empty() || self.bare() || self.bin() && !cut { return }
        if let Some(n) = ops::clip(&v, cut) { self.cut_id = n; self.cut = if cut { v.iter().cloned().collect() } else { HashSet::new() }; self.repaint(); let n = v.len(); self.tell(format!("{} {}", view::many(n), if cut { "cut" } else { "copied" }), true) }
    }
    fn paste(&mut self, to: Option<PathBuf>) {
        let to = to.unwrap_or_else(|| self.dir().into());
        if to.as_os_str().is_empty() || bin::is(&to) || places::server(&to).is_some() { return }
        let Some((v, cut)) = ops::clipped() else {
            if pic::there() { if let Some(s) = pic::grab(self.h) { self.busy += 1; pic::save(to, s) } else { self.tell("Couldn't read the copied picture.".into(), false) } }
            return
        };
        if v.iter().any(|f| to.starts_with(f)) { return self.tell("Can't put a folder inside itself.".into(), false) }
        if cut && v.iter().all(|f| f.parent() == Some(&to)) { return }
        self.busy += 1;
        work::start(self.h, if cut { Do::Move(v, to) } else { Do::Copy(v, to) });
        if cut { self.cut.clear(); unsafe { if OpenClipboard(Some(self.h)).is_ok() { let _ = EmptyClipboard(); let _ = CloseClipboard(); } } }
    }
    fn trash(&mut self, forever: bool) {
        let v = self.chosen();
        if v.is_empty() || self.bare() { return }
        self.busy += 1;
        work::start(self.h, if forever || self.bin() { Do::Kill(v) } else { Do::Trash(v) })
    }
    /// `ask`: a fost dublu clic sau Enter, deci poate voia doar sa se uite.
    fn restore(&mut self, ask: bool) {
        let v = self.chosen();
        if v.is_empty() || !self.bin() { return }
        self.busy += 1;
        work::start(self.h, Do::Restore(v, ask))
    }
    fn empty(&mut self) { if self.full != Some(false) { self.busy += 1; work::start(self.h, Do::Empty) } }
    fn undo(&mut self) {
        if self.busy > 0 { return }
        let Some(b) = self.undo.pop() else { return self.tell("Nothing to undo.".into(), false) };
        self.busy += 1;
        work::start(self.h, Do::Undo(b))
    }
    fn new_dir(&mut self) {
        if self.seek.is_some() || self.bare() || self.bin() { return }
        match ops::new_dir(self.dir()) {
            Ok(p) => { self.undo.push(vec![Back::Drop(p.clone())]); self.want = vec![p.clone()]; self.refresh(); self.y = self.to; self.sync(); if self.cur.is_some_and(|i| self.ents[i].path == p) { self.name_open() } }
            Err(e) => self.tell(if e.raw_os_error() == Some(5) { "Windows won't let you create folders here.".into() } else { format!("Couldn't create the folder ({e}).") }, false),
        }
    }
    /// Un rand scurt, jos. `soft`: dispare mai repede.
    fn tell(&mut self, s: String, soft: bool) { self.say = Some((s, soft)); self.say_undo = false; unsafe { SetTimer(Some(self.h), T_SAY, if soft { 1600 } else { 5000 }, None); } self.bar_fit() }

    // ---------- scris: cautare, cale, nume ----------
    fn blink(&self) { unsafe { let t = GetCaretBlinkTime(); if t != u32::MAX && t > 0 { SetTimer(Some(self.h), T_BLINK, t, None); } } }
    fn find_open(&mut self) { let q = self.seek.clone().unwrap_or_default(); self.ed.clear(); self.ed.paste(&q); self.ed.all(); self.start_edit(Focus::Find) }
    fn path_open(&mut self) { let p = if self.bin() { bin::NAME.into() } else { self.dir().to_string_lossy().to_string() }; self.ed.clear(); self.ed.paste(&p); self.ed.all(); self.start_edit(Focus::Path) }
    fn name_open(&mut self) {
        if self.bare() || self.bin() { return }
        let Some(i) = self.cur.filter(|i| self.sel.get(*i) == Some(&true)).or_else(|| self.sel.iter().position(|s| *s)) else { return };
        let e = self.ents[i].clone();
        // extensia nu se alege, ca sa nu o stergi din greseala
        let stem = if e.dir { e.name.len() } else { e.name.rfind('.').filter(|n| *n > 0).unwrap_or(e.name.len()) };
        self.group.clear(); self.taken.clear();
        if self.count() > 1 {
            // mai multe: se scrie doar numele, iar fiecare primeste un numar si isi pastreaza extensia
            self.cur = Some(i);
            for (e, s) in self.ents.iter().zip(&self.sel) { if *s { self.group.push((e.path.clone(), e.dir)) } else { self.taken.insert(e.path.to_string_lossy().to_lowercase()); } }
        } else { self.only(i) }
        self.reveal(i); self.y = self.to; self.sync();
        self.ed.clear(); self.ed.paste(if self.group.is_empty() { &e.name } else { &e.name[..stem] });
        self.ed.set(0, false);
        self.ed.set(stem, true);
        self.start_edit(Focus::Name(e.path));
        self.paint_of(i);
    }
    fn batch(&self) -> bool { !self.group.is_empty() && matches!(self.focus, Focus::Name(_)) }
    /// Numele noi, in ordinea din lista: „Trip (1).jpg”, „Trip (2).jpg”…
    fn names(&self) -> Vec<(PathBuf, String)> {
        let (stem, mut i) = (self.ed.s.trim().trim_end_matches('.'), 0);
        self.group.iter().map(|(p, dir)| {
            let n = p.file_name().unwrap_or_default().to_string_lossy();
            let ext = if *dir { "" } else { n.rfind('.').filter(|k| *k > 0).map_or("", |k| &n[k..]) };
            loop { i += 1; let s = format!("{stem} ({i}){ext}"); if !self.taken.contains(&p.with_file_name(&s).to_string_lossy().to_lowercase()) { break (p.clone(), s) } }
        }).collect()
    }
    fn start_edit(&mut self, f: Focus) { self.focus = f; self.off = 0.; self.lit = true; self.idle = 0; self.blink(); self.tip_off(); self.bar_fit(); self.chrome(None); self.edited(false) }
    /// Gata cu scrisul. `keep`: numele nou se pastreaza, ca la Explorer cand dai clic in alta parte.
    fn leave(&mut self, keep: bool) {
        let f = std::mem::replace(&mut self.focus, Focus::List);
        if f == Focus::List { return }
        unsafe { let _ = KillTimer(Some(self.h), T_BLINK); }
        if let Focus::Name(p) = &f {
            if let Some(t) = self.pen.take() { if let Ok(c) = self.over.Children() { let _ = c.Remove(&t.vis); } }
            let n = self.ed.s.trim().trim_end_matches('.').to_string();
            let old = p.file_name().unwrap_or_default().to_string_lossy().to_string();
            if !self.group.is_empty() {
                let dir = self.group.iter().any(|g| g.0 == *p && g.1);
                let stem = if dir { &old[..] } else { &old[..old.rfind('.').filter(|n| *n > 0).unwrap_or(old.len())] };
                let v: Vec<(PathBuf, String)> = if keep && !n.is_empty() && n != stem { self.names() } else { vec![] };
                let v: Vec<(PathBuf, String)> = v.into_iter().filter(|(p, n)| p.file_name().is_none_or(|o| o != n.as_str())).collect();
                self.group.clear(); self.taken.clear();
                if !v.is_empty() { self.busy += 1; work::start(self.h, Do::Names(v)) }
            } else if keep && !n.is_empty() && n != old {
                if !sys::same(&n, &old) && p.with_file_name(&n).exists() { self.tell(format!("“{n}” already exists here."), false) } else { self.busy += 1; work::start(self.h, Do::Name(p.clone(), n)) }
            }
            if let Some(i) = self.ents.iter().position(|e| e.path == *p) { self.paint_of(i) }
        }
        self.bar_fit(); self.chrome(None);
    }
    fn text_down(&mut self, p: (f32, f32)) {
        let i = self.text_index(p);
        let (t, n) = (tick(), if tick() - self.clicks.0 < unsafe { GetDoubleClickTime() } as u64 && (p.0 - self.clicks.1).abs() < 5. { self.clicks.2 % 3 + 1 } else { 1 });
        self.clicks = (t, p.0, n);
        match n { 2 => self.ed.word(i), 3 => self.ed.all(), _ => { self.ed.set(i, down(VK_SHIFT)); self.press = Some(Press::Text) } }
        self.edited(false);
    }
    fn edited(&mut self, new: bool) {
        self.lit = true; self.idle = 0; self.blink();
        let (size, wgt, w) = self.ed_font();
        let (x, all) = (self.g.caret(&self.ed.s, self.ed.cur, size, wgt), self.g.measure(&self.ed.s, size, wgt));
        if x - self.off > w - 2. { self.off = x - w + 2. }
        if x < self.off { self.off = (x - 40.).max(0.) }
        self.off = self.off.min(all - w + 2.).max(0.);
        if new && self.focus == Focus::Find { self.seek_go() }
        if self.focus == Focus::Called { if let Some(a) = &mut self.ask { a.name = self.ed.s.clone() } }
        if self.batch() && self.say.is_none() { self.bar_draw() }
        self.chrome_ed();
    }
    fn seek_go(&mut self) {
        let q = self.ed.s.trim().to_string();
        if q.is_empty() { if self.seek.is_some() { let f = self.ed.clone(); self.seek_end(); self.ed = f; self.focus = Focus::Find; self.blink() } return }
        if self.seek.as_ref() == Some(&q) { return }
        if self.seek.is_none() { self.tabs[self.tab].y = self.y; self.look = Look { list: self.look.list, by: 0, down: false } }
        self.seek = Some(q.clone());
        self.ents.clear(); self.sel.clear(); self.cur = None; self.hot = None; self.y = 0.; self.to = 0.; self.err.clear(); self.seeking = true;
        let roots = if self.dir().as_os_str().is_empty() { self.known.iter().map(|k| k.0.clone()).collect() } else { vec![self.dir().to_path_buf()] };
        self.seek_id = load::seek(roots, &q);
        self.layout(); self.place_view(); self.sync(); self.chrome(None); self.bar_fit(); self.panel_ask();
    }
    fn seek_end(&mut self) { if self.seek.is_none() { return } let (p, y) = (self.dir().to_path_buf(), self.tabs[self.tab].y); self.enter(p, y, true) }
    fn char(&mut self, c: u16) {
        if self.focus == Focus::List {
            if c < 32 || down(VK_CONTROL) { return }
            // litere scrise in lista: sare la primul nume care incepe asa
            let t = tick();
            if t - self.typed.1 > 900 { self.typed.0.clear() }
            // spatiul singur e pentru previzualizare
            if c == 32 && self.typed.0.is_empty() { return }
            self.typed.1 = t;
            self.typed.0.push_str(&String::from_utf16_lossy(&[c]).to_lowercase());
            let q = self.typed.0.clone();
            let n = self.ents.len();
            // aceeasi litera de mai multe ori trece la urmatorul
            let (q, from) = if q.chars().count() > 1 && q.chars().all(|x| Some(x) == q.chars().next()) { (q.chars().take(1).collect::<String>(), 1) } else { let k = (q.chars().count() == 1) as usize; (q, k) };
            let at = self.cur.map_or(0, |c| c + from);
            if let Some(i) = (0..n).map(|k| (at + k) % n).find(|i| self.ents[*i].name.to_lowercase().starts_with(&q)) { if !self.ent_shown(i) { self.wide = true; self.layout(); self.sync() } self.only(i); self.reveal(i) }
            return;
        }
        let sh = down(VK_SHIFT);
        let new = match c {
            1 => { self.ed.all(); false }
            3 | 24 => { let t = self.ed.picked(); if t.is_empty() || !sys::copy(self.h, t) { return } c == 24 && self.ed.del(To::Left) }
            22 => sys::clipboard().is_some_and(|t| self.ed.paste(&t)),
            25 => self.ed.back(true), 26 => self.ed.back(sh), 8 => self.ed.del(To::Left), 127 => self.ed.del(To::WordLeft),
            0..=31 => return,
            _ if matches!(self.focus, Focus::Name(_)) && "\\/:*?\"<>|".encode_utf16().any(|x| x == c) => { self.tell("A name can't contain \\ / : * ? \" < > |".into(), false); return }
            _ => self.ed.typed(c),
        };
        self.edited(new)
    }
    fn edit_key(&mut self, v: VIRTUAL_KEY) -> bool {
        let (c, s) = (down(VK_CONTROL), down(VK_SHIFT));
        let to = match v { VK_LEFT => if c { To::WordLeft } else { To::Left }, VK_RIGHT => if c { To::WordRight } else { To::Right }, VK_HOME => To::Home, VK_END => To::End,
            VK_DELETE => { let n = self.ed.del(if c { To::WordRight } else { To::Right }); self.edited(n); return true }
            VK_ESCAPE if self.focus == Focus::Called => { self.refuse(); return true }
            VK_ESCAPE => { let f = self.focus == Focus::Find; self.leave(false); if f { self.seek_end() } return true }
            VK_RETURN => {
                match self.focus.clone() {
                    Focus::Path => { let t = self.ed.s.trim().trim_matches('"').to_string(); self.leave(false); self.go_text(&t) }
                    Focus::Find => { self.leave(true); if !self.ents.is_empty() { self.only(0) } }
                    Focus::Called => self.accept(),
                    _ => self.leave(true),
                }
                return true;
            }
            VK_DOWN | VK_TAB if self.focus == Focus::Find => { self.leave(true); if !self.ents.is_empty() { self.only(0) } return true }
            VK_UP | VK_DOWN | VK_TAB | VK_PRIOR | VK_NEXT => return true,
            _ => return false,
        };
        self.ed.go(to, s);
        self.edited(false);
        true
    }
    /// Calea scrisa de mana: folder, fisier sau %VARIABILA%.
    fn go_text(&mut self, t: &str) {
        if t.is_empty() { return self.open_dir(PathBuf::new()) }
        if self.ask.is_none() && [bin::NAME, bin::BIN, TRASH].iter().any(|n| sys::same(n, t)) { return self.open_dir(bin::BIN.into()) }
        let mut b = [0u16; 1024];
        let u = sys::wide(t);
        let n = unsafe { windows::Win32::System::Environment::ExpandEnvironmentStringsW(PCWSTR(u.as_ptr()), Some(&mut b)) } as usize;
        let mut t = String::from_utf16_lossy(&b[..n.saturating_sub(1).min(1023)]);
        if t.len() == 2 && t.ends_with(':') { t.push('\\') }
        if self.ask.is_some() && self.dir().join(&t).is_file() {
            // alegem pentru o aplicatie: fisierul nu se deschide, doar se alege
            let p = self.dir().join(&t);
            let d = p.parent().map(|d| d.to_path_buf()).unwrap_or_default();
            self.want = vec![p]; self.show_want = true;
            return if d == self.dir() { self.take_want(); self.name_taken() } else { self.open_dir(d) };
        }
        let p = PathBuf::from(&t);
        let p = if p.is_absolute() { p } else { self.dir().join(p) };
        if let Some(n) = places::server(&p) { self.open_dir(format!("\\\\{n}").into()) } else if p.is_dir() { let p = if p.parent().is_some() { PathBuf::from(p.to_string_lossy().trim_end_matches(['\\', '/'])) } else { p }; self.open_dir(p) } else if p.exists() { run_file(self.h, p) } else { self.tell(format!("Can't find “{t}”."), false) }
    }

    // ---------- tastatura ----------
    fn key(&mut self, v: VIRTUAL_KEY, sys_: bool) -> bool {
        let (c, s) = (down(VK_CONTROL), down(VK_SHIFT));
        self.tip_off();
        if sys_ {
            match v { VK_LEFT => self.step_back(false), VK_RIGHT => self.step_back(true), VK_UP => self.up(), VK_D => { self.leave(true); self.path_open() }, VK_RETURN => self.props(), _ => return false }
            return true;
        }
        if c && !s { match v { VK_F | VK_E => { self.leave(true); self.find_open(); return true } VK_L => { self.leave(true); self.path_open(); return true } VK_T => { self.leave(true); let p = self.dir().to_path_buf(); self.tab_new(p, true); return true } VK_W => { self.leave(true); let i = self.tab; self.tab_shut(i); return true } VK_N => { let p = arg(self.dir()); let _ = sys::me(&["--fisiere".into(), p]).spawn(); return true } _ => {} } }
        if c && s && v == VK_T { self.leave(true); self.tab_back(); return true }
        if c && matches!(v, VK_PRIOR | VK_NEXT) { self.leave(true); let n = self.tabs.len(); let i = if v == VK_PRIOR { (self.tab + n - 1) % n } else { (self.tab + 1) % n }; self.tab_go(i); return true }
        if c && v == VK_TAB { self.leave(true); let n = self.tabs.len(); let i = if s { (self.tab + n - 1) % n } else { (self.tab + 1) % n }; self.tab_go(i); return true }
        if self.focus != Focus::List { return self.edit_key(v) }
        if !c && !(v == VK_SPACE && self.held) && self.peek_key(v) { return true }
        // in mijlocul unui nume scris repede, spatiul e litera
        if v == VK_SPACE && !c && (self.typed.0.is_empty() || tick() - self.typed.1 > 900) { if !self.held { self.typed.0.clear(); self.peek_flip() } return true }
        if c { match v {
            VK_A => self.all(), VK_C if s => self.copy_path(), VK_C => self.clip(false), VK_X => self.clip(true), VK_V => self.paste(None), VK_Z => self.undo(), VK_R => self.again(),
            VK_N if s => self.new_dir(), VK_1 | VK_2 => self.do_act(if v == VK_1 { F::Grid } else { F::List }),
            VK_RETURN => { if let Some(i) = self.cur { self.open_ent(i, true) } }
            VK_SPACE => { if let Some(i) = self.cur { self.flip(i) } }
            VK_HOME | VK_END => return self.arrow(v, s),
            _ => return false,
        } return true }
        match v {
            VK_RETURN => self.open_sel(), VK_DELETE => self.trash(s), VK_F2 => self.name_open(), VK_F5 => self.again(), VK_BACK => self.up(), VK_F3 => self.find_open(), VK_F4 => self.path_open(),
            VK_ESCAPE if self.ask.is_some() && self.seek.is_none() => { self.refuse(); }
            VK_ESCAPE => if self.say.is_some() { self.say = None; self.bar_fit() } else if self.count() > 0 { self.none() } else if self.seek.is_some() { self.seek_end() } else { self.cut.clear(); self.repaint() },
            _ => return self.arrow(v, s),
        }
        true
    }
    fn arrow(&mut self, v: VIRTUAL_KEY, s: bool) -> bool {
        if !matches!(v, VK_LEFT | VK_RIGHT | VK_UP | VK_DOWN | VK_HOME | VK_END | VK_PRIOR | VK_NEXT) { return false }
        let full: Vec<usize> = (0..self.lines.len()).filter(|n| self.lines[*n].b > self.lines[*n].a).collect();
        let (Some(first), Some(last)) = (full.first().map(|n| self.lines[*n].a), full.last().map(|n| self.lines[*n].b - 1)) else { return true };
        let Some(i) = self.cur.filter(|i| self.ent_shown(*i)) else { self.only(if v == VK_END { last } else { first }); self.reveal(self.cur.unwrap()); return true };
        let n = full.iter().position(|n| self.lines[*n].a <= i && i < self.lines[*n].b).unwrap();
        let mid = { let c = self.cell(full[n], i); c.x + c.w / 2. };
        let near = |k: usize| { let l = &self.lines[full[k]]; (l.a..l.b).min_by_key(|j| { let c = self.cell(full[k], *j); ((c.x + c.w / 2. - mid).abs() * 10.) as i32 }).unwrap() };
        let page = || { let h = self.lay().h - 60.; h };
        let j = match v {
            VK_LEFT => if i > self.lines[full[n]].a { i - 1 } else if n > 0 { self.lines[full[n - 1]].b - 1 } else { i },
            VK_RIGHT => if i + 1 < self.lines[full[n]].b { i + 1 } else if n + 1 < full.len() { self.lines[full[n + 1]].a } else { i },
            VK_UP => if n > 0 { near(n - 1) } else { i },
            VK_DOWN => if n + 1 < full.len() { near(n + 1) } else { i },
            VK_HOME => first, VK_END => last,
            VK_PRIOR => { let y = self.lines[full[n]].y - page(); near(full.iter().position(|k| self.lines[*k].y >= y).unwrap_or(0).min(n)) }
            _ => { let y = self.lines[full[n]].y + page(); near(full.iter().rposition(|k| self.lines[*k].y <= y).unwrap_or(0).max(n)) }
        };
        if s { self.range(j, false) } else { self.only(j) }
        self.reveal(j);
        true
    }
    /// Calea, intre ghilimele, ca in Explorer.
    fn copy_path(&mut self) { let b = self.bin(); let v: Vec<String> = self.ents.iter().zip(&self.sel).filter(|x| *x.1).map(|x| format!("\"{}\"", if b { &x.0.was } else { &x.0.path }.display())).collect(); if !v.is_empty() { sys::copy(self.h, &v.join("\r\n")); } }
    /// Unde se deschide meniul cerut din taste: pe fisierul ales, sau in coltul listei.
    fn spot(&self) -> Option<POINT> {
        let l = self.lay();
        let i = self.cur.filter(|i| self.sel.get(*i) == Some(&true)).or_else(|| self.sel.iter().position(|s| *s));
        let (x, y) = i.and_then(|i| self.line_of(i).map(|n| self.cell(n, i))).map_or((l.x + 20., l.top + 20.), |c| (l.x + c.x + c.w.min(300.) / 2., (l.top + c.y - self.y + c.h / 2.).clamp(l.top, l.top + l.h)));
        let mut o = POINT::default();
        unsafe { let _ = ClientToScreen(self.h, &mut o); }
        Some(POINT { x: o.x + (x * self.gl.s) as i32, y: o.y + (y * self.gl.s) as i32 })
    }
    fn props(&mut self) { let (h, mut v) = (self.h, self.chosen()); let d = self.dir().to_path_buf(); if v.is_empty() { if self.pc() { return } v = vec![d.clone()] } ops::verb(h, &v, &d, "properties") }
    fn timer(&mut self, t: usize) {
        unsafe {
            match t {
                T_BLINK => { self.idle += 1; self.lit = !self.lit; if self.idle > 60 { self.lit = true; let _ = KillTimer(Some(self.h), T_BLINK); } self.chrome_ed() }
                T_SAY => { let _ = KillTimer(Some(self.h), T_SAY); self.say = None; self.bar_fit() }
                T_TIP => { let _ = KillTimer(Some(self.h), T_TIP); self.tip_show() }
                T_HOLD => if matches!(self.press, Some(Press::Band(..))) { let p = self.to_client(sys::cursor()); let _ = KillTimer(Some(self.h), T_HOLD); self.band_to(p) } else { let _ = KillTimer(Some(self.h), T_HOLD); },
                T_LATE => { let _ = KillTimer(Some(self.h), T_LATE); if matches!(self.focus, Focus::Name(_)) || self.press.is_some() { SetTimer(Some(self.h), T_LATE, 400, None); } else { self.refresh() } }
                T_PEEK => self.peek_tick(),
                T_SUM => { let _ = KillTimer(Some(self.h), T_SUM); self.sum_go() }
                T_WORK => self.work(),
                T_BYE => self.bye(),
                T_ASK => self.ask_tick(),
                T_RISE => { let _ = KillTimer(Some(self.h), T_RISE); still(self.h, false) }
                T_TIDY => { let _ = KillTimer(Some(self.h), T_TIDY); self.thin(60); self.g.tidy(); crate::mem("fisiere curatat"); sys::trim() }
                _ => {}
            }
        }
    }

    /// Pentru probe: scrie in jurnal unde e fiecare lucru pe ecran si ce stare are fereastra.
    #[cfg(feature = "probe")]
    fn test(&mut self, w: usize, _l: isize) {
        match w {
            3 => return LAG.with_borrow_mut(|l| { let n = l.len().max(1); let mut d: Vec<f32> = l.iter().map(|x| x.0).collect(); let mut k: Vec<f32> = l.iter().map(|x| x.1).collect(); d.sort_by(f32::total_cmp); k.sort_by(f32::total_cmp); let at = |v: &[f32], p: f32| v.get((n as f32 * p) as usize).copied().unwrap_or(0.); crate::log(&format!("CADRE {n}: intre ele p50 {:.1} p95 {:.1} max {:.1} ms; munca p50 {:.2} p95 {:.2} max {:.2} ms", at(&d, 0.5), at(&d, 0.95), at(&d, 0.9999), at(&k, 0.5), at(&k, 0.95), at(&k, 0.9999))); l.clear() }),
            8 => return crate::log(&format!("PRIVIRE {}", self.peek_state())),
            9 => return MODS.store(_l as u32, std::sync::atomic::Ordering::SeqCst),
            5 => return crate::log(&format!("MICI busy={} undo={} say={:?}\n{}", self.busy, self.undo.len(), self.say, self.small_state())),
            // ce sa faca scrie in fisierul dat prin ABUR_PROBA: comanda, destinatia, apoi cate un fisier pe rand
            6 => {
                let t = std::fs::read_to_string(std::env::var("ABUR_PROBA").unwrap_or_default()).unwrap_or_default();
                let mut l = t.trim_start_matches('\u{feff}').lines();
                let (what, to, v) = (l.next().unwrap_or("").to_string(), PathBuf::from(l.next().unwrap_or("")), l.map(PathBuf::from).collect::<Vec<_>>());
                if what == "undo" { return self.undo() }
                self.busy += 1;
                return work::start(self.h, match what.as_str() { "restore" => Do::Restore(v, false), "back" => Do::Restore(v, true), "empty" => Do::Empty, "copy" => Do::Copy(v, to), "move" => Do::Move(v, to), "trash" => Do::Trash(v), _ => Do::Kill(v) });
            }
            7 => { match _l { 1 => self.only(0), 2 => self.do_act(F::List), 3 => self.do_act(F::Grid), _ => {} } return self.photo(&format!("{}{_l}", std::env::var("ABUR_POZA").unwrap_or_default())) }
            1 => { crate::mem("inainte de desen"); for _ in 0..10 { self.repaint() } return crate::mem("dupa 10 desene ale listei") }
            2 => { crate::mem("inainte de rama"); for _ in 0..10 { self.chrome(None) } return crate::mem("dupa 10 desene ale ramei") }
            _ => {}
        }
        let (l, s) = (self.lay(), self.gl.s);
        let mut o = POINT::default();
        unsafe { let _ = ClientToScreen(self.h, &mut o); }
        let at = |x: f32, y: f32| format!("{},{}", o.x + (x * s) as i32, o.y + (y * s) as i32);
        let mut t = format!("STARE dir={} seek={:?} n={} ales={} y={:.0}/{:.0} file={} tab={} dus={} undo={} busy={} decupat={} say={:?} tiles={} thumbs={} icons={} list={}\n", self.dir().display(), self.seek, self.ents.len(), self.count(), self.y, self.most(), self.tabs.len(), self.tab, match &self.focus { Focus::Called => "nume".into(), Focus::List => "lista".into(), Focus::Find => "cauta".into(), Focus::Path => "cale".into(), Focus::Name(p) => format!("nume:{}", p.display()) }, self.undo.len(), self.busy, self.cut.len(), self.say, self.tiles.len(), self.thumbs.len(), self.icons.len(), self.look.list);
        for (a, f) in &self.gl.hits { if let Act::F(f) = f { t += &format!("HIT {f:?} {}\n", at(a.x + a.w / 2., a.y + a.h / 2.)) } }
        let b = self.bar_pos();
        if self.act_on { for (a, f) in &self.act_hits { t += &format!("BAR {f:?} {}\n", at(b.0 + a.x + a.w / 2., b.1 + a.y + a.h / 2.)) } }
        for (i, e) in self.ents.iter().enumerate() { if let Some(n) = self.line_of(i) { let c = self.cell(n, i); let y = c.y + l.top - self.y + c.h / 2.; if y > l.top && y < l.top + l.h { t += &format!("ENT {} {}|{}|{}\n", at(c.x + l.x + c.w / 2., y), e.name, self.sel[i], self.cur == Some(i)) } } }
        for (i, x) in self.tabs.iter().enumerate() { t += &format!("FILA {i} {}\n", x.at.display()) }
        for (p, s) in &self.sums { t += &format!("SUMA {} {} {}\n", p.display(), s.size, s.done) }
        if let Focus::Name(_) = &self.focus { t += &format!("NUME {:?} {:?}\n", self.ed.s, self.batch()) }
        crate::log(&t);
        crate::mem("fisiere");
    }

    // ---------- tras peste noi ----------
    /// Peste ce folder e mouse-ul in timpul unei trageri.
    fn aim(&mut self, p: Option<POINT>) -> Option<PathBuf> {
        let q = p.map(|p| self.to_client(p));
        let old = self.aim.take();
        if let Some(q) = q {
            self.aim = match self.gl.at(q).map(|x| x.1) {
                Some(Act::F(F::Side(i))) => Some((self.places[i].path.clone(), None)),
                Some(Act::F(F::Disk(i))) => Some((self.side_disks()[i].root.clone(), None)),
                Some(Act::F(F::Crumb(i))) => Some((self.crumbs()[i].1.clone(), None)).filter(|x| !x.0.as_os_str().is_empty()),
                Some(Act::F(F::Tab(i))) => {
                    // stai putin pe o fila si se deschide
                    let t = tick() as usize;
                    match self.hold { Some(h) if h % 64 == i => if t / 64 * 64 > h + 600 { self.hold = None; self.tab_go(i) }, _ => self.hold = Some(t / 64 * 64 + i) }
                    Some((self.tabs[i].at.clone(), None)).filter(|x| !x.0.as_os_str().is_empty())
                }
                _ => match self.ent_at(q) {
                    Some(i) if self.ents[i].dir && !self.sel[i] && !self.bin() => Some((self.ents[i].path.clone(), Some(i))),
                    _ => (self.seek.is_none() && !self.bare() && q.0 > SIDE).then(|| (self.dir().to_path_buf(), None)),
                },
            };
            let l = self.lay();
            if q.0 > l.x && q.0 < l.x + l.w { let d = if q.1 > l.top + l.h - 40. { 14. } else if q.1 < l.top + 20. && q.1 > l.top - 30. { -14. } else { 0. }; if d != 0. { self.to = (self.to + d).clamp(0., self.most()); self.y = self.to; self.sync() } }
        } else { self.hold = None }
        let of = |a: &Option<(PathBuf, Option<usize>)>| a.as_ref().and_then(|a| a.1);
        if of(&old) != of(&self.aim) { for i in [of(&old), of(&self.aim)].into_iter().flatten() { self.paint_of(i) } }
        if old.as_ref().map(|a| &a.0) != self.aim.as_ref().map(|a| &a.0) { let a = self.lay().side; self.chrome(Some(a)) }
        self.flush();
        self.aim.as_ref().map(|a| a.0.clone())
    }
}
fn drag_over(p: Option<POINT>) -> Option<PathBuf> { with(|f| f.aim(p)).flatten() }
fn act(h: HWND, d: Do) { with(|f| f.busy += 1); work::start(h, d) }

/// Deschide un fisier cu programul lui. O scurtatura catre un folder ramane la noi.
fn run_file(h: HWND, p: PathBuf) {
    let h = h.0 as isize;
    unsafe { let _ = AllowSetForegroundWindow(ASFW_ANY); }
    load::shell(move || unsafe {
        if load::ext(&p.to_string_lossy()) == "lnk" {
            let t = ops::shell_item(&p).and_then(|i| i.cast::<IShellItem2>()).and_then(|i| i.GetString(&crate::apps::TARGET)).map(|t| { let s = t.to_string().unwrap_or_default(); windows::Win32::System::Com::CoTaskMemFree(Some(t.0 as _)); PathBuf::from(s) });
            if let Ok(t) = t { if t.is_dir() { return post(Msg::Go(t)) } }
        }
        let (f, d) = (sys::wide(&p.to_string_lossy()), sys::wide(&p.parent().unwrap_or(&p).to_string_lossy()));
        let mut i = SHELLEXECUTEINFOW { cbSize: size_of::<SHELLEXECUTEINFOW>() as u32, fMask: SEE_MASK_NOASYNC | SEE_MASK_INVOKEIDLIST, hwnd: HWND(h as _), lpFile: PCWSTR(f.as_ptr()), lpDirectory: PCWSTR(d.as_ptr()), nShow: SW_SHOWNORMAL.0, ..Default::default() };
        let _ = ShellExecuteExW(&mut i);
    })
}

// ---------- meniuri si tras, cu starea libera ----------
fn run_later(l: Later) {
    let g: menu::G = &|f| { with(|x| f(&x.g)); };
    let here = sys::cursor();
    let fly = |p: PathBuf| { let _ = sys::me(&["--fisiere".into(), arg(&p)]).spawn(); };
    match l {
        Later::Drag => { let Some((v, p)) = with(|f| (f.chosen(), f.carry())) else { return }; if !v.is_empty() { ops::drag(&v, p) } with(|f| { f.press = None; f.aim(None); f.hover() }); }
        Later::Kinds => { let Some((h, m)) = with(|f| f.kinds_menu()).flatten() else { return }; if let Some(n) = ops::menu(g, h, here, &[], Path::new(""), m, false) { with(|f| f.kind_set(n)); } }
        Later::Sort => {
            let Some((h, k, pc, same, bin)) = with(|f| (f.h, f.look, f.pc(), f.cfg.same, f.bin())) else { return };
            let t = |i: usize, s: &str, on| Row { on, ..row(i, s, ' ', "") };
            let m = vec![t(0, "Name", k.by == 0), t(1, if bin { "Date deleted" } else { "Date modified" }, k.by == 1), t(2, if bin { "Original location" } else { "Type" }, k.by == 2), t(3, "Size", k.by == 3), gap(), t(4, "Ascending", !k.down), t(5, "Descending", k.down), gap(),
                Row { off: pc, hint: "Ctrl+1".into(), ..t(6, "Icons", pc || !k.list) }, Row { off: pc, hint: "Ctrl+2".into(), ..t(7, "List", !pc && k.list) }, gap(), Row { off: pc, ..t(8, "Same view in every folder", same) }];
            let Some(n) = ops::menu(g, h, here, &[], Path::new(""), m, false) else { return };
            with(|f| if n == 8 { f.set_same(!same) } else { f.set_look(match n { 0..=3 => Look { by: n as u8, down: if k.by == n as u8 { k.down } else { n == 1 || n == 3 }, ..k }, 4 => Look { down: false, ..k }, 5 => Look { down: true, ..k }, _ => Look { list: n == 7, ..k } }) });
        }
        Later::Side(i) => {
            let Some((h, p, pin)) = with(|f| if i >= 1000 { f.side_disks().get(i - 1000).map(|d| (f.h, d.root.clone(), false)) } else { f.places.get(i).map(|p| (f.h, p.path.clone(), p.pin)) }).flatten() else { return };
            let mut m = vec![row(0, "Open in new tab", '\u{E710}', ""), row(1, "Open in new window", '\u{E78B}', "")];
            if pin { m.extend([gap(), row(2, "Unpin from sidebar", '\u{E77A}', "")]) }
            if bin::is(&p) { m.extend([gap(), Row { off: with(|f| f.full) == Some(Some(false)), ..row(3, "Empty Recycle Bin", '\u{E74D}', "") }]) }
            match ops::menu(g, h, here, &[], Path::new(""), m, false) {
                Some(0) => { with(|f| f.tab_new(p, false)); }
                Some(1) => fly(p),
                Some(3) => { with(|f| f.empty()); }
                Some(_) => { with(|f| { f.save(|c| c.pins.retain(|x| *x != p)); f.fill_places(); f.chrome(None) }); }
                None => {}
            }
        }
        Later::Files(all, at) => {
            let Some((h, v, dir, one, found, pins, pc)) = with(|f| { let v = f.chosen(); let one = (v.len() == 1).then(|| f.ents[f.sel.iter().position(|s| *s).unwrap()].dir).unwrap_or(false); (f.h, v, f.dir().to_path_buf(), one, f.seek.is_some(), f.cfg.pins.clone(), f.bare()) }) else { return };
            if v.is_empty() { return }
            if bin::is(&dir) {
                let m = vec![Row { bold: true, ..row(0, "Restore", '\u{E7A7}', "") }, row(1, "Open original location", '\u{E8DA}', ""), gap(), row(2, "Cut", '\u{E8C6}', "Ctrl+X"), row(3, if v.len() > 1 { "Copy original paths" } else { "Copy original path" }, '\u{E71B}', "Ctrl+Shift+C"), gap(), row(4, "Delete forever", '\u{E74D}', "Del"), gap(), row(5, "Properties", '\u{E946}', "Alt+Enter")];
                let Some(n) = ops::menu(g, h, at.unwrap_or(here), &[], Path::new(""), m, false) else { return };
                with(|f| match n {
                    0 => f.restore(false), 2 => f.clip(true), 3 => f.copy_path(), 4 => f.trash(true), 5 => f.props(),
                    _ => if let Some(d) = bin::was(&v[0]).and_then(|w| w.parent().map(PathBuf::from)) { if d.is_dir() { f.open_dir(d) } else { f.tell(format!("{} isn't there anymore. Restoring makes it again.", bin::place(&d)), false) } },
                });
                return;
            }
            let pinned = one && pins.contains(&v[0]);
            let mut m = vec![Row { bold: true, ..row(0, "Open", if one { '\u{E838}' } else { '\u{E8E5}' }, "Enter") }];
            if one { m.extend([row(1, "Open in new tab", '\u{E710}', ""), row(2, "Open in new window", '\u{E78B}', "")]); if !pc || places::server(&dir).is_some() { m.push(if pinned { row(3, "Unpin from sidebar", '\u{E77A}', "") } else { row(3, "Pin to sidebar", '\u{E718}', "") }) } }
            if found && v.len() == 1 { m.push(row(4, "Show in folder", '\u{E8DA}', "")) }
            m.push(gap());
            if !pc {
                m.extend([row(5, "Cut", '\u{E8C6}', "Ctrl+X"), row(6, "Copy", '\u{E8C8}', "Ctrl+C")]);
                if one && (ops::can_paste() || pic::there()) { m.push(row(7, if ops::can_paste() { "Paste into folder" } else { "Paste image into folder" }, '\u{E77F}', "")) }
            }
            m.push(row(8, if v.len() > 1 { "Copy paths" } else { "Copy path" }, '\u{E71B}', "Ctrl+Shift+C"));
            if !pc { m.extend([row(9, "Rename", '\u{E8AC}', "F2"), row(10, "Delete", '\u{E74D}', "Del"), gap()]) }
            m.push(row(11, "Properties", '\u{E946}', "Alt+Enter"));
            let Some(n) = ops::menu(g, h, at.unwrap_or(here), &v, &dir, m, all) else { return };
            match n {
                2 => return fly(v[0].clone()),
                _ => {}
            }
            with(|f| match n {
                0 => f.open_sel(),
                1 => f.tab_new(v[0].clone(), false),
                3 => { f.save(|c| if pinned { c.pins.retain(|x| *x != v[0]) } else { c.pins.push(v[0].clone()) }); f.fill_places(); f.chrome(None) }
                4 => { f.leave(false); f.want = v.clone(); f.show_want = true; let d = v[0].parent().map(|p| p.to_path_buf()).unwrap_or_default(); if d == f.dir() { f.seek_end() } else { f.open_dir(d) } }
                5 => f.clip(true), 6 => f.clip(false), 7 => f.paste(Some(v[0].clone())), 8 => f.copy_path(),
                9 => f.name_open(), 10 => f.trash(down(VK_SHIFT)), _ => f.props(),
            });
        }
        Later::Blank(all, at) => {
            let Some((h, dir, pc, found)) = with(|f| (f.h, f.dir().to_path_buf(), f.bare(), f.seek.is_some())) else { return };
            if pc || found { return }
            if bin::is(&dir) {
                let Some(n) = with(|f| f.ents.len()) else { return };
                let m = vec![Row { off: n == 0, ..row(0, "Restore everything", '\u{E7A7}', "") }, Row { off: n == 0, ..row(1, "Empty Recycle Bin", '\u{E74D}', "") }, gap(), row(2, "Refresh", '\u{E72C}', "F5"), row(3, "Properties", '\u{E946}', "")];
                let Some(n) = ops::menu(g, h, at.unwrap_or(here), &[], Path::new(""), m, false) else { return };
                with(|f| match n { 0 => { f.all(); f.restore(true) } 1 => f.empty(), 2 => f.refresh(), _ => f.props() });
                return;
            }
            let m = vec![row(0, "New folder", '\u{E8F4}', "Ctrl+Shift+N"), Row { off: !ops::can_paste() && !pic::there(), ..row(1, if pic::there() { "Paste image" } else { "Paste" }, '\u{E77F}', "Ctrl+V") }, gap(), row(2, "Refresh", '\u{E72C}', "F5"), row(3, "Open in Windows Explorer", '\u{E8A7}', ""), row(4, "Properties", '\u{E946}', "")];
            match ops::menu(g, h, at.unwrap_or(here), &[], &dir, m, all) {
                Some(0) => { with(|f| f.new_dir()); }
                Some(1) => { with(|f| f.paste(None)); }
                Some(2) => { with(|f| f.again()); }
                Some(3) => { use std::os::windows::process::CommandExt; take::spare(); let _ = std::process::Command::new("explorer.exe").raw_arg(format!("\"{}\"", dir.display())).spawn(); }
                Some(_) => { with(|f| f.props()); }
                None => {}
            }
        }
    }
}
