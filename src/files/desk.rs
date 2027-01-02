//! Meniul de click dreapta al desktopului. Iconitele raman ale Windows-ului: il intrebam ce e ales, iar el face
//! redenumirea, asezarea si sortarea. Procesul traieste cat e deschis meniul si cat lucreaza ce ai ales din el.
use super::{bin, ops};
use crate::gfx::Gfx;
use crate::menu::{self, gap, row, Row};
use crate::{opts, opts::S, sys};
use std::path::{Path, PathBuf};
use std::sync::atomic::Ordering::*;
use std::time::{Duration, Instant};
use windows::core::*;
use windows::Win32::Foundation::*;
use windows::Win32::Graphics::Gdi::ScreenToClient;
use windows::Win32::Storage::EnhancedStorage::*;
use windows::Win32::System::Com::*;
use windows::Win32::System::LibraryLoader::GetModuleHandleW;
use windows::Win32::System::Variant::VARIANT;
use windows::Win32::UI::Accessibility::AccessibleObjectFromPoint;
use windows::Win32::UI::Shell::*;
use windows::Win32::UI::WindowsAndMessaging::*;

const PC: &str = "::{20D04FE0-3AEA-1069-A2D8-08002B30309D}";
// submeniurile noastre; ale Windows-ului au numere pozitive
const VIEW: isize = -1;
const SORT: isize = -2;
const SIZES: [(&str, i32, char); 3] = [("Large icons", 96, '\u{E739}'), ("Medium icons", 48, '\u{F0E2}'), ("Small icons", 32, '\u{E80A}')];
const SORTS: [(&str, PROPERTYKEY, char); 4] = [("Name", PKEY_ItemNameDisplay, '\u{E8D2}'), ("Size", PKEY_Size, '\u{E740}'), ("Item type", PKEY_ItemTypeText, '\u{E7C3}'), ("Date modified", PKEY_DateModified, '\u{E787}')];

struct Desk { v: IFolderView2, h: HWND }
impl Desk {
    unsafe fn find() -> Result<Desk> {
        let b: IShellBrowser = site()?.cast::<IServiceProvider>()?.QueryService(&SID_STopLevelBrowser)?;
        let s = b.QueryActiveShellView()?;
        Ok(Desk { h: s.GetWindow()?, v: s.cast()? })
    }
    /// Alege iconita de sub mouse, daca nu e deja aleasa.
    unsafe fn pick(&self, i: i32) {
        let Ok(id) = self.v.Item(i) else { return };
        let on = self.v.GetSelectionState(id).unwrap_or(0) & SVSI_SELECT.0 as u32 != 0;
        CoTaskMemFree(Some(id as _));
        if !on { let _ = self.v.SelectItem(i, (SVSI_SELECT.0 | SVSI_DESELECTOTHERS.0 | SVSI_FOCUSED.0) as u32); }
    }
    unsafe fn chosen(&self) -> Vec<PathBuf> {
        let Ok(a) = self.v.Items::<IShellItemArray>(_SVGIO(SVGIO_SELECTION.0 | SVGIO_FLAG_VIEWORDER.0)) else { return vec![] };
        (0..a.GetCount().unwrap_or(0)).filter_map(|i| path(&a.GetItemAt(i).ok()?)).collect()
    }
    /// Cele alese, daca e printre ele cea pe care ai apasat; altfel doar ea. Meniul poate si sterge.
    unsafe fn meant(&self, i: i32) -> Vec<PathBuf> {
        let Some(me) = self.v.GetItem::<IShellItem>(i).ok().and_then(|x| path(&x)) else { return vec![] };
        let v = self.chosen();
        if v.contains(&me) { v } else { vec![me] }
    }
    unsafe fn front(&self) { let _ = SetForegroundWindow(GetAncestor(self.h, GA_ROOT)); }
    unsafe fn rename(&self, i: i32) { self.front(); let _ = self.v.SelectItem(i, (SVSI_EDIT.0 | SVSI_DESELECTOTHERS.0 | SVSI_FOCUSED.0 | SVSI_ENSUREVISIBLE.0) as u32); }
    /// Ce tocmai a aparut pe desktop primeste nume pe loc, cum face si Windows.
    unsafe fn name_new(&self, p: &Path, at: POINT) {
        // altfel Windows vede fisierul nou abia dupa o secunda
        SHChangeNotify(if p.is_dir() { SHCNE_MKDIR } else { SHCNE_CREATE }, SHCNF_PATHW | SHCNF_FLUSH, Some(HSTRING::from(p).as_ptr() as _), None);
        let t = Instant::now();
        while t.elapsed() < Duration::from_secs(2) {
            let n = self.v.ItemCount(SVGIO_ALLVIEW).unwrap_or(0);
            if let Some(i) = (0..n).rev().find(|i| self.v.GetItem::<IShellItem>(*i).ok().and_then(|x| path(&x)).is_some_and(|x| sys::same(&x.to_string_lossy(), &p.to_string_lossy()))) {
                // vine unde ai dat clic, nu in primul loc liber
                let mut q = at;
                let _ = ScreenToClient(self.h, &mut q);
                if let Ok(id) = self.v.Item(i) { let _ = self.v.SelectAndPositionItems(1, &(id as *const _), Some(&q), SVSI_POSITIONITEM.0 as u32); CoTaskMemFree(Some(id as _)); }
                return self.rename(i)
            }
            std::thread::sleep(Duration::from_millis(60));
        }
    }
    unsafe fn flags(&self) -> u32 { self.v.GetCurrentFolderFlags().unwrap_or(0) }
    unsafe fn sub(&self, k: isize) -> Vec<Row> {
        let t = |i: usize, s: &str, c, on| Row { on, ..row(i, s, c, "") };
        if k == SORT {
            let mut c = [SORTCOLUMN::default()];
            let now = self.v.GetSortColumns(&mut c).is_ok().then_some(c[0].propkey);
            return SORTS.iter().enumerate().map(|(i, s)| t(30 + i, s.0, s.2, now == Some(s.1))).collect()
        }
        let (mut m, mut px) = (FOLDERVIEWMODE::default(), 0);
        let _ = self.v.GetViewModeAndIconSize(&mut m, &mut px);
        let f = self.flags();
        let mut v: Vec<Row> = SIZES.iter().enumerate().map(|(i, s)| t(20 + i, s.0, s.2, px == s.1)).collect();
        v.extend([gap(), t(23, "Auto arrange icons", '\u{ECA5}', f & FWF_AUTOARRANGE.0 as u32 != 0), t(24, "Align icons to grid", '\u{E8B3}', f & FWF_SNAPTOGRID.0 as u32 != 0), gap(), t(25, "Show desktop icons", '\u{E7B3}', self.shown())]);
        v
    }
    /// Pe calea tastei F5, ca s-o faca Explorer singur, nu in numele unui proces care tocmai se inchide. Cu iconitele
    /// ascunse n-are ce arata, iar Explorer a ramas odata cu incarcarea la mijloc si cu cursorul de asteptare pe tot desktopul.
    unsafe fn again(&self) { if self.shown() { let _ = PostMessageW(Some(self.h), WM_COMMAND, WPARAM(0x7103), LPARAM(0)); } }
    unsafe fn shown(&self) -> bool { FindWindowExW(Some(self.h), None, w!("SysListView32"), None).is_ok_and(|l| IsWindowVisible(l).as_bool()) }
    unsafe fn arrange(&self, n: usize) {
        let turn = |f: FOLDERFLAGS| self.v.SetCurrentFolderFlags(f.0 as u32, self.flags() ^ f.0 as u32);
        let r = match n {
            20..=22 => self.v.SetViewModeAndIconSize(FVM_ICON, SIZES[n - 20].1),
            23 => turn(FWF_AUTOARRANGE), 24 => turn(FWF_SNAPTOGRID),
            // comanda pe care o da si meniul Windows; asa tine minte si dupa repornire
            25 => { SendMessageTimeoutW(self.h, WM_COMMAND, WPARAM(0x7402), LPARAM(0), SMTO_ABORTIFHUNG, 2000, None); Ok(()) }
            _ => self.v.SetSortColumns(&[SORTCOLUMN { propkey: SORTS[n - 30].1, direction: if n == 33 { SORT_DESCENDING } else { SORT_ASCENDING } }]),
        };
        if let Err(e) = r { crate::log(&format!("desktop: {e}")) }
    }
}
/// Desktopul, asa cum il tine Explorer. Unele programe (AMD) se arata in meniu doar cand afla de la el unde sunt.
pub unsafe fn site() -> Result<IDispatch> {
    let all: IShellWindows = CoCreateInstance(&ShellWindows, None, CLSCTX_ALL)?;
    let mut n = 0;
    all.FindWindowSW(&VARIANT::from(CSIDL_DESKTOP as i32), &VARIANT::default(), SWC_DESKTOP, &mut n, SWFO_NEEDDISPATCH)
}
/// A cata iconita e sub mouse.
unsafe fn hit(at: POINT) -> Option<i32> {
    // pana am pornit, peste desktop putea sa apara altceva
    if sys::class_of(WindowFromPoint(at)) != "SysListView32" { return None }
    let (mut a, mut c) = (None, VARIANT::default());
    AccessibleObjectFromPoint(at, &mut a, &mut c).ok()?;
    i32::try_from(&c).ok().filter(|i| *i > 0).map(|i| i - 1)
}
unsafe fn path(i: &IShellItem) -> Option<PathBuf> {
    let s = i.GetDisplayName(SIGDN_DESKTOPABSOLUTEPARSING).ok()?;
    let p = s.to_string().ok().map(PathBuf::from);
    CoTaskMemFree(Some(s.0 as _));
    p
}
/// „This PC”, Cosul: se deschid, dar nu sunt fisiere.
fn odd(p: &Path) -> bool { p.to_string_lossy().starts_with("::") }
unsafe fn launch(own: HWND, p: &Path, dir: &Path) {
    let s = p.to_string_lossy();
    if sys::same(&s, bin::BIN) && opts::on(S::Bin) { return sys::open(super::TRASH) }
    if sys::same(&s, PC) && opts::on(S::Folders) { return sys::open("shell:MyComputerFolder") }
    if odd(p) || p.is_dir() && !opts::on(S::Folders) { return ops::verb(own, &[p.to_path_buf()], dir, "open") }
    sys::open(&s)
}
fn listed(d: &Path) -> Vec<PathBuf> { std::fs::read_dir(d).into_iter().flatten().flatten().map(|e| e.path()).collect() }

pub fn main(a: &[String]) -> bool {
    if a.get(1).map(String::as_str) != Some("--birou") { return false }
    let n = |i: usize| a.get(i).and_then(|v| v.parse().ok()).unwrap_or(0);
    opts::load();
    if let Err(e) = run(POINT { x: n(2), y: n(3) }) { crate::log(&format!("desktop: {e}")) }
    true
}
windows_core::link!("shcore.dll" "system" fn SetProcessReference(punk: *mut core::ffi::c_void));
fn run(at: POINT) -> Result<()> {
    unsafe {
        #[cfg(feature = "probe")]
        let t0 = Instant::now();
        let _ = windows::Win32::UI::HiDpi::SetProcessDpiAwarenessContext(windows::Win32::UI::HiDpi::DPI_AWARENESS_CONTEXT_PER_MONITOR_AWARE_V2);
        windows::Win32::System::Ole::OleInitialize(None)?;
        sys::dark_menus();
        ops::COLD.store(true, SeqCst);
        // Windows copiaza si sterge pe firele lui si tine de numarul asta cat lucreaza: nu iesim peste ele
        static LIVE: std::sync::atomic::AtomicI32 = std::sync::atomic::AtomicI32::new(0);
        let mut live = None;
        if SHCreateThreadRef(LIVE.as_ptr(), &mut live).is_ok() { if let Some(u) = &live { SetProcessReference(u.as_raw()) } }
        let me: HINSTANCE = GetModuleHandleW(None)?.into();
        RegisterClassW(&WNDCLASSW { lpfnWndProc: Some(super::plain), hInstance: me, lpszClassName: w!("AburBirou"), ..Default::default() });
        let own = CreateWindowExW(WS_EX_TOOLWINDOW | WS_EX_NOREDIRECTIONBITMAP, w!("AburBirou"), w!(""), WS_POPUP, at.x, at.y, 0, 0, None, None, Some(me), None)?;
        // Explorer raspunde uneori abia dupa o jumatate de secunda: pe fundal meniul apare fara sa-l astepte
        let d: Lazy = std::cell::LazyCell::new(|| Desk::find().inspect_err(|e| crate::log(&format!("desktop: {e}"))).ok());
        let (i, mut clear) = (hit(at), None);
        let v = match (i, i.and_then(|_| d.as_ref())) {
            (Some(i), Some(d)) => { d.pick(i); d.meant(i) }
            // in poze meniul nu atinge desktopul
            _ if crate::demo() => vec![],
            // cu iconitele ascunse nu e nimic ales si nu-l deranjam pe Explorer
            _ => {
                if sys::class_of(WindowFromPoint(at)) == "SysListView32" {
                    clear = Some(std::thread::spawn(|| {
                        let _ = windows::Win32::System::Ole::OleInitialize(None);
                        if let Ok(d) = Desk::find() { let _ = d.v.SelectItem(-1, SVSI_DESELECTOTHERS.0 as u32); }
                    }));
                }
                vec![]
            }
        };
        let g = Gfx::new()?;
        #[cfg(feature = "probe")]
        crate::log(&format!("desktop: gata in {:?}, iconita {i:?}, alese {}", t0.elapsed(), v.len()));
        sys::front(own);
        #[cfg(feature = "probe")]
        crate::log(&format!("desktop: meniul porneste la {:?}", t0.elapsed()));
        let ran = show(&d, &g, own, at, i, v);
        if GetForegroundWindow() == own { let _ = SetForegroundWindow(GetShellWindow()); }
        let _ = ShowWindow(own, SW_HIDE);
        if ran { linger(&LIVE) }
        // nu iesim cu o cerere la mijloc: Explorer ar ramane sa astepte dupa un proces care nu mai e
        let t = Instant::now();
        while clear.as_ref().is_some_and(|c| !c.is_finished()) && t.elapsed() < Duration::from_secs(2) { std::thread::sleep(Duration::from_millis(15)) }
        menu::gone_all();
        Ok(())
    }
}
type Lazy = std::cell::LazyCell<Option<Desk>>;
/// Spune daca s-a pornit ceva care poate dura.
unsafe fn show(d: &Lazy, g: &Gfx, own: HWND, at: POINT, i: Option<i32>, v: Vec<PathBuf>) -> bool {
    let dir = sys::folder(&FOLDERID_Desktop);
    let draw: menu::G = &|f| f(g);
    let Some(i) = i.filter(|_| !v.is_empty()) else {
        let sub = |k: isize, s: &str, c| Row { sub: Some((k, 0)), ..row(0, s, c, "") };
        let m = vec![sub(VIEW, "View", '\u{E8A9}'), sub(SORT, "Sort by", '\u{E8CB}'), row(0, "Refresh", '\u{E72C}', ""), gap(), row(1, "New folder", '\u{E8F4}', ""), Row { off: !ops::can_paste(), ..row(2, "Paste", '\u{E77F}', "") },
            gap(), row(3, "Display settings", '\u{E7F4}', ""), row(4, "Personalize", '\u{E771}', "")];
        let was = listed(&dir);
        match ops::menu_with(draw, own, at, &[], Path::new(ops::DESK), m, false, &|k| d.as_ref().map_or(vec![], |d| d.sub(k))) {
            Some(0) => if let Some(d) = &**d { d.again() },
            Some(1) => match ops::new_dir(&dir) { Ok(p) => if let Some(d) = &**d { d.name_new(&p, at) }, Err(e) => crate::log(&format!("desktop: {e}")) },
            Some(2) => { ops::verb(own, &[], Path::new(ops::DESK), "paste"); return true }
            Some(n @ 3..=4) => crate::setup::open(if n == 3 { "display" } else { "personalize" }),
            Some(n) => if let Some(d) = &**d { d.arrange(n) },
            None if ops::RAN.load(SeqCst) => {
                // ceva facut din „New”: numele se scrie pe loc
                let t = Instant::now();
                while t.elapsed() < Duration::from_millis(1500) {
                    if let [p] = &listed(&dir).into_iter().filter(|p| !was.contains(p)).collect::<Vec<_>>()[..] { if let Some(d) = &**d { d.name_new(p, at) } break }
                    std::thread::sleep(Duration::from_millis(50));
                }
                return true
            }
            None => {}
        }
        return false
    };
    let (one, files) = (v.len() == 1, !v.iter().any(|p| odd(p)));
    let mut m = vec![Row { bold: true, ..row(0, "Open", if one && v[0].is_dir() { '\u{E838}' } else { '\u{E8E5}' }, "") }, gap()];
    if files { m.extend([row(1, "Cut", '\u{E8C6}', ""), row(2, "Copy", '\u{E8C8}', ""), row(3, if one { "Copy path" } else { "Copy paths" }, '\u{E71B}', "")]); if opts::on(opts::S::Beam) { m.push(row(7, "Send to a device", '\u{E724}', "")) } }
    m.push(row(4, "Rename", '\u{E8AC}', ""));
    if files { m.push(row(5, "Delete", '\u{E74D}', "")) }
    m.extend([gap(), row(6, "Properties", '\u{E946}', "")]);
    match ops::menu_with(draw, own, at, &v, &dir, m, false, &|_| vec![]) {
        Some(0) => { for p in v.iter().take(20) { launch(own, p, &dir) } true }
        // „cut” lasat Windows-ului ar stinge si iconita, dar numai din fereastra lui
        Some(n @ 1..=2) => { ops::clip(&v, n == 1); false }
        Some(3) => { sys::copy(own, &v.iter().map(|p| format!("\"{}\"", p.display())).collect::<Vec<_>>().join("\r\n")); false }
        Some(4) => { if let Some(d) = &**d { d.rename(i) } false }
        Some(7) => { crate::beam::offer(&v); false }
        Some(n) => { ops::verb(own, &v, &dir, if n == 5 { "delete" } else { "properties" }); true }
        None => ops::RAN.load(SeqCst),
    }
}
/// Stam cat mai lucreaza ceva sau cat mai e pe ecran o fereastra de-a noastra.
unsafe fn linger(live: &std::sync::atomic::AtomicI32) {
    unsafe extern "system" fn any(h: HWND, l: LPARAM) -> BOOL {
        let mut p = 0;
        GetWindowThreadProcessId(h, Some(&mut p));
        if p == std::process::id() && IsWindowVisible(h).as_bool() { *(l.0 as *mut bool) = true; }
        BOOL(1)
    }
    let (mut last, mut seen, mut m) = (Instant::now(), Instant::now(), MSG::default());
    SetTimer(None, 0, 200, None);
    while GetMessageW(&mut m, None, 0, 0).as_bool() {
        let _ = TranslateMessage(&m);
        DispatchMessageW(&m);
        let mut up = false;
        let _ = EnumWindows(Some(any), LPARAM(&mut up as *mut _ as isize));
        if up { seen = Instant::now() }
        if up || live.load(SeqCst) > 1 || ops::BUSY.load(SeqCst) > 0 { last = Instant::now() }
        if last.elapsed() > Duration::from_secs(2) { break }
        // cineva tine de noi fara sa arate nimic: nu ramanem pornit la nesfarsit
        if seen.elapsed() > Duration::from_secs(1800) { break }
    }
}
