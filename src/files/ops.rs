//! Legatura cu restul Windows-ului: clipboard, tras cu mouse-ul si meniul de click dreapta.
use super::{bin, work::Do};
use crate::gfx::Pix;
use crate::menu::{self, Row};
use crate::sys;
use std::cell::RefCell;
use std::path::{Path, PathBuf};
use std::sync::atomic::{AtomicBool, AtomicU32, Ordering::*};
use std::sync::mpsc::{channel, Receiver, Sender, TryRecvError};
use std::sync::Arc;
use std::time::Instant;
use windows::core::*;
use windows::Win32::Foundation::*;
use windows::Win32::Graphics::Gdi::*;
use windows::Win32::System::Com::*;
use windows::Win32::System::DataExchange::*;
use windows::Win32::System::Memory::*;
use windows::Win32::System::Ole::*;
use windows::Win32::System::SystemServices::*;
use windows::Win32::UI::Shell::Common::ITEMIDLIST;
use windows::Win32::UI::Controls::{DRAWITEMSTRUCT, MEASUREITEMSTRUCT};
use windows::Win32::UI::Shell::*;
use windows::Win32::UI::WindowsAndMessaging::*;

pub fn shell_item(p: &Path) -> Result<IShellItem> { let u = sys::wide(&p.to_string_lossy()); unsafe { SHCreateItemFromParsingName(PCWSTR(u.as_ptr()), None) } }
fn same(a: &Path, b: &Path) -> bool { sys::same(&a.to_string_lossy(), &b.to_string_lossy()) }

/// Un nume liber pentru un folder nou.
pub fn new_dir(d: &Path) -> std::io::Result<PathBuf> {
    for i in 1.. {
        let p = d.join(if i == 1 { "New folder".to_string() } else { format!("New folder ({i})") });
        match std::fs::create_dir(&p) { Ok(_) => return Ok(p), Err(e) if e.kind() == std::io::ErrorKind::AlreadyExists => continue, Err(e) => return Err(e) }
    }
    unreachable!()
}

// ---------- clipboard si tras cu mouse-ul ----------
/// Cele din Cos, asa cum le stie Windows: cu numele lor adevarat, nu cu cel de pe disc. Asa ajung bine si in alte programe.
unsafe fn binned(v: &[PathBuf]) -> Result<Vec<*const ITEMIDLIST>> {
    let all: IEnumShellItems = shell_item(Path::new(bin::BIN))?.BindToHandler(None, &BHID_EnumItems)?;
    let mut out = vec![];
    while out.len() < v.len() {
        let (mut one, mut n) = ([None], 0);
        if all.Next(&mut one, Some(&mut n)).is_err() || n == 0 { break }
        let Some(i) = one[0].take() else { break };
        let Ok(s) = i.GetDisplayName(SIGDN_FILESYSPATH) else { continue };
        let p = PathBuf::from(s.to_string().unwrap_or_default());
        CoTaskMemFree(Some(s.0 as _));
        if v.iter().any(|x| same(x, &p)) { if let Ok(id) = SHGetIDListFromObject(&i) { out.push(id as *const _) } }
    }
    if out.is_empty() { Err(E_FAIL.into()) } else { Ok(out) }
}
unsafe fn array(v: &[PathBuf]) -> Result<IShellItemArray> {
    let old = if v.iter().any(|p| bin::inside(p)) { binned(v).ok() } else { None };
    let ids: Vec<*const ITEMIDLIST> = if let Some(v) = old { v } else { v.iter().map(|p| { let u = sys::wide(&p.to_string_lossy()); ILCreateFromPathW(PCWSTR(u.as_ptr())) as *const _ }).filter(|p: &*const ITEMIDLIST| !p.is_null()).collect() };
    if ids.is_empty() { return Err(E_FAIL.into()) }
    let a = SHCreateShellItemArrayFromIDLists(&ids);
    for i in ids { ILFree(Some(i)) }
    a
}
pub fn data(v: &[PathBuf]) -> Result<IDataObject> { unsafe { array(v)?.BindToHandler(None, &BHID_DataObject) } }
fn effect_id() -> u16 { unsafe { RegisterClipboardFormatW(CFSTR_PREFERREDDROPEFFECT) as u16 } }
const fn fmt(id: u16) -> FORMATETC { FORMATETC { cfFormat: id, ptd: std::ptr::null_mut(), dwAspect: DVASPECT_CONTENT.0, lindex: -1, tymed: TYMED_HGLOBAL.0 as u32 } }
/// Pune fisierele in clipboard, pentru oricare alt program. Intoarce numarul de ordine al clipboardului.
pub fn clip(v: &[PathBuf], cut: bool) -> Option<u32> {
    unsafe {
        let d = data(v).ok()?;
        let g = GlobalAlloc(GMEM_MOVEABLE, 4).ok()?;
        *(GlobalLock(g) as *mut u32) = if cut { DROPEFFECT_MOVE.0 } else { DROPEFFECT_COPY.0 | DROPEFFECT_LINK.0 };
        let _ = GlobalUnlock(g);
        let m = STGMEDIUM { tymed: TYMED_HGLOBAL.0 as u32, u: STGMEDIUM_0 { hGlobal: g }, pUnkForRelease: std::mem::ManuallyDrop::new(None) };
        let _ = d.SetData(&fmt(effect_id()), &m, true);
        OleSetClipboard(&d).ok()?;
        // ramane in clipboard si dupa ce inchizi fereastra
        let _ = OleFlushClipboard();
        Some(GetClipboardSequenceNumber())
    }
}
pub fn files_in(d: &IDataObject) -> Vec<PathBuf> {
    unsafe {
        let Ok(mut m) = d.GetData(&fmt(CF_HDROP.0)) else { return vec![] };
        let h = HDROP(m.u.hGlobal.0);
        let v = (0..DragQueryFileW(h, u32::MAX, None)).map(|i| { let mut b = vec![0u16; DragQueryFileW(h, i, None) as usize + 1]; let n = DragQueryFileW(h, i, Some(&mut b)) as usize; PathBuf::from(String::from_utf16_lossy(&b[..n])) }).collect();
        ReleaseStgMedium(&mut m);
        v
    }
}
/// Ce e in clipboard: fisierele si daca trebuie mutate.
pub fn clipped() -> Option<(Vec<PathBuf>, bool)> {
    unsafe {
        let d = OleGetClipboard().ok()?;
        let v = files_in(&d);
        if v.is_empty() { return None }
        let mut cut = false;
        if let Ok(mut m) = d.GetData(&fmt(effect_id())) { let p = GlobalLock(m.u.hGlobal) as *const u32; if !p.is_null() { cut = *p & DROPEFFECT_MOVE.0 != 0 && *p & DROPEFFECT_COPY.0 == 0; let _ = GlobalUnlock(m.u.hGlobal); } ReleaseStgMedium(&mut m); }
        Some((v, cut))
    }
}
pub fn can_paste() -> bool { unsafe { IsClipboardFormatAvailable(CF_HDROP.0 as u32).is_ok() } }

/// Tras dintr-un folder in altul: pe acelasi disc se muta, pe altul se copiaza; Ctrl si Shift schimba asta.
pub fn effect(from: &[PathBuf], to: &Path, k: MODIFIERKEYS_FLAGS, can: DROPEFFECT) -> DROPEFFECT {
    // in Cos numai se muta, iar de acolo nimeni nu vrea sa ramana o copie
    if bin::is(to) { return if can.0 & DROPEFFECT_MOVE.0 != 0 && !from.iter().any(|f| bin::holds(f)) { DROPEFFECT_MOVE } else { DROPEFFECT_NONE } }
    if can.0 & DROPEFFECT_MOVE.0 != 0 && k.0 & MK_CONTROL.0 == 0 && from.iter().any(|f| bin::inside(f)) { return DROPEFFECT_MOVE }
    let root = |p: &Path| p.components().next().map(|c| c.as_os_str().to_ascii_lowercase());
    let in_it = from.iter().any(|f| to.starts_with(f));
    let e = if in_it { DROPEFFECT_NONE } else if k.0 & MK_CONTROL.0 != 0 { DROPEFFECT_COPY } else if k.0 & MK_SHIFT.0 != 0 { DROPEFFECT_MOVE }
        else if from.iter().all(|f| f.parent().is_some_and(|p| same(p, to))) { DROPEFFECT_NONE }
        else if from.first().is_some_and(|f| root(f) == root(to)) { DROPEFFECT_MOVE } else { DROPEFFECT_COPY };
    if e.0 & can.0 != 0 { e } else if e != DROPEFFECT_NONE && can.0 & DROPEFFECT_COPY.0 != 0 { DROPEFFECT_COPY } else { DROPEFFECT_NONE }
}
/// Tinta de tras a unui folder, asa cum o da Windows: stie si lucruri care nu sunt inca fisiere (poze din
/// browser, atasamente), si meniul de la tras cu butonul drept.
pub fn target(own: HWND, d: &Path) -> Result<IDropTarget> { unsafe { shell_item(d)?.BindToHandler::<_, IShellFolder>(None, &BHID_SFObject)?.CreateViewObject(own) } }

pub struct Aim { v: Vec<PathBuf>, right: bool, other: Option<(PathBuf, IDropTarget)> }
#[implement(IDropTarget)]
pub struct Catch { h: HWND, help: Option<IDropTargetHelper>, d: RefCell<Option<(IDataObject, Aim)>> }
impl Catch {
    pub fn on(h: HWND) -> Result<()> {
        unsafe {
            let help = CoCreateInstance(&CLSID_DragDropHelper, None, CLSCTX_ALL).ok();
            let t: IDropTarget = Catch { h, help, d: RefCell::new(None) }.into();
            RegisterDragDrop(h, &t)
        }
    }
}
impl Catch_Impl {
    unsafe fn over(&self, k: MODIFIERKEYS_FLAGS, pt: &POINTL, e: *mut DROPEFFECT) {
        let to = super::drag_over(Some(POINT { x: pt.x, y: pt.y }));
        let mut g = self.d.borrow_mut();
        let Some((d, a)) = g.as_mut() else { *e = DROPEFFECT_NONE; return };
        let Some(to) = to else { *e = DROPEFFECT_NONE; if let Some((_, o)) = a.other.take() { let _ = o.DragLeave(); } return };
        if !a.v.is_empty() && (!a.right && k.0 & 0x20 == 0 || bin::is(&to)) { *e = effect(&a.v, &to, k, *e); return }
        // restul le stie Windows
        if a.other.as_ref().is_none_or(|o| o.0 != to) {
            if let Some((_, o)) = a.other.take() { let _ = o.DragLeave(); }
            if let Ok(t) = target(self.h, &to) { let mut x = *e; let _ = t.DragEnter(&*d, k, *pt, &mut x); a.other = Some((to, t)) }
        }
        match &a.other { Some((_, t)) => { let _ = t.DragOver(k, *pt, e); } None => *e = DROPEFFECT_NONE }
    }
}
impl IDropTarget_Impl for Catch_Impl {
    fn DragEnter(&self, d: Ref<IDataObject>, k: MODIFIERKEYS_FLAGS, pt: &POINTL, e: *mut DROPEFFECT) -> Result<()> {
        unsafe {
            let d = d.ok()?;
            *self.d.borrow_mut() = Some((d.clone(), Aim { v: files_in(d), right: k.0 & MK_RBUTTON.0 != 0, other: None }));
            self.over(k, pt, e);
            if let Some(h) = &self.help { let _ = h.DragEnter(self.h, d, &POINT { x: pt.x, y: pt.y }, *e); }
            Ok(())
        }
    }
    fn DragOver(&self, k: MODIFIERKEYS_FLAGS, pt: &POINTL, e: *mut DROPEFFECT) -> Result<()> {
        unsafe { self.over(k, pt, e); if let Some(h) = &self.help { let _ = h.DragOver(&POINT { x: pt.x, y: pt.y }, *e); } Ok(()) }
    }
    fn DragLeave(&self) -> Result<()> {
        unsafe {
            super::drag_over(None);
            if let Some((_, a)) = self.d.borrow_mut().take() { if let Some((_, o)) = a.other { let _ = o.DragLeave(); } }
            if let Some(h) = &self.help { let _ = h.DragLeave(); }
            Ok(())
        }
    }
    fn Drop(&self, d: Ref<IDataObject>, k: MODIFIERKEYS_FLAGS, pt: &POINTL, e: *mut DROPEFFECT) -> Result<()> {
        unsafe {
            let d = d.ok()?;
            self.over(k, pt, e);
            if let Some(h) = &self.help { let _ = h.Drop(d, &POINT { x: pt.x, y: pt.y }, *e); }
            let to = super::drag_over(Some(POINT { x: pt.x, y: pt.y }));
            super::drag_over(None);
            let Some((_, a)) = self.d.borrow_mut().take() else { return Ok(()) };
            if let Some((_, t)) = a.other { return t.Drop(d, k, *pt, e) }
            let Some(to) = to else { return Ok(()) };
            // mutarea o facem noi pana la capat; cui a tras ii spunem ca nu mai are nimic de sters
            if *e == DROPEFFECT_MOVE { super::act(self.h, if bin::is(&to) { Do::Trash(a.v) } else { Do::Move(a.v, to) }) } else if *e == DROPEFFECT_COPY { super::act(self.h, Do::Copy(a.v, to)); return Ok(()) }
            *e = DROPEFFECT_NONE;
            Ok(())
        }
    }
}
#[implement(IDropSource)]
struct Hand;
impl IDropSource_Impl for Hand_Impl {
    fn QueryContinueDrag(&self, esc: BOOL, k: MODIFIERKEYS_FLAGS) -> HRESULT { if esc.as_bool() { DRAGDROP_S_CANCEL } else if k.0 & (MK_LBUTTON.0 | MK_RBUTTON.0) == 0 { DRAGDROP_S_DROP } else { S_OK } }
    fn GiveFeedback(&self, e: DROPEFFECT) -> HRESULT {
        // la mutare ramane sageata simpla; plusul si semnul de interzis sunt ale Windows
        if e.0 & 7 != DROPEFFECT_MOVE.0 { return DRAGDROP_S_USEDEFAULTCURSORS }
        unsafe { if let Ok(c) = LoadCursorW(None, IDC_ARROW) { SetCursor(Some(c)); } }
        S_OK
    }
}
/// Porneste tragerea; se intoarce cand ai dat drumul. `pic` e ce tii sub mouse.
pub fn drag(v: &[PathBuf], pic: Option<Pix>) {
    unsafe {
        let Ok(d) = data(v) else { return };
        if let Some(p) = pic {
            let b = BITMAPINFO { bmiHeader: BITMAPINFOHEADER { biSize: size_of::<BITMAPINFOHEADER>() as u32, biWidth: p.w as i32, biHeight: -(p.h as i32), biPlanes: 1, biBitCount: 32, ..Default::default() }, ..Default::default() };
            let mut to = std::ptr::null_mut();
            if let (Ok(h), Ok(help)) = (CreateDIBSection(None, &b, DIB_RGB_COLORS, &mut to, None, 0), CoCreateInstance::<_, IDragSourceHelper>(&CLSID_DragDropHelper, None, CLSCTX_ALL)) {
                std::ptr::copy_nonoverlapping(p.data.as_ptr(), to as *mut u8, p.data.len());
                let i = SHDRAGIMAGE { sizeDragImage: SIZE { cx: p.w as i32, cy: p.h as i32 }, ptOffset: POINT { x: p.w as i32 / 2, y: p.h as i32 * 3 / 5 }, hbmpDragImage: h, crColorKey: COLORREF(0xFFFF_FFFF) };
                if help.InitializeFromBitmap(&i, &d).is_err() { let _ = DeleteObject(h.into()); }
            }
        }
        let s: IDropSource = Hand.into();
        let mut e = DROPEFFECT_NONE;
        let _ = DoDragDrop(&d, &s, DROPEFFECT_COPY | DROPEFFECT_MOVE | DROPEFFECT_LINK, &mut e);
    }
}

// ---------- meniul de click dreapta ----------
enum Want { Sub(menu::Sub), Run(usize, POINT), End }
/// Optiunile celorlalte programe se incarca pe un fir separat: meniul nostru e deja pe ecran pana raspund ele.
struct Host { tid: Arc<AtomicU32>, tx: Sender<Want> }
impl Host {
    fn say(&self, w: Want) {
        let _ = self.tx.send(w);
        let t = self.tid.load(SeqCst);
        if t != 0 { unsafe { let _ = PostThreadMessageW(t, WM_NULL, WPARAM(0), LPARAM(0)); } }
    }
}
/// Randurile noastre, apoi cele ale programelor pentru fisierele alese (sau pentru fundalul folderului `dir`).
/// Ce e al nostru se intoarce; restul se executa aici.
pub fn menu(g: menu::G, own: HWND, at: POINT, v: &[PathBuf], dir: &Path, ours: Vec<Row>, all: bool) -> Option<usize> { menu_with(g, own, at, v, dir, ours, all, &|_| vec![]) }
/// `sub`: randurile submeniurilor noastre, cele cu numar negativ.
pub fn menu_with(g: menu::G, own: HWND, at: POINT, v: &[PathBuf], dir: &Path, ours: Vec<Row>, all: bool, sub: &dyn Fn(isize) -> Vec<Row>) -> Option<usize> {
    if v.is_empty() && dir.as_os_str().is_empty() || crate::demo() { return menu::run(g, menu::Ask { own, at, way: menu::Way::Free, late: None, sub: &|_| {} }, ours) }
    let gen = menu::next();
    let (tx, rx) = channel();
    let host_ = Host { tid: Arc::new(AtomicU32::new(0)), tx };
    let (t, o, v2, d) = (host_.tid.clone(), own.0 as isize, v.to_vec(), dir.to_path_buf());
    super::load::shell(move || unsafe { host(o, v2, d, all, gen, t, rx) });
    let kind = if v.is_empty() { 3 } else if v[0].is_dir() { 2 } else { 1 };
    let mark = |v: Vec<Row>| v.into_iter().map(|r| Row { id: r.id + OURS, ..r }).collect::<Vec<_>>();
    let ours = mark(ours);
    let n = menu::run(g, menu::Ask { own, at, way: menu::Way::Free, late: Some((gen, kind)), sub: &|s| if s.0 < 0 { menu::feed(gen, s.0, mark(sub(s.0))) } else { host_.say(Want::Sub(s)) } }, ours);
    match n {
        Some(n) if n >= OURS => { host_.say(Want::End); Some(n - OURS) }
        Some(n) => { RAN.store(true, SeqCst); BUSY.fetch_add(1, SeqCst); host_.say(Want::Run(n, at)); None }
        None => { host_.say(Want::End); None }
    }
}
const OURS: usize = 0x7800;
/// S-a ales ceva din ale altor programe, si cate dintre ele inca lucreaza.
pub static RAN: AtomicBool = AtomicBool::new(false);
pub static BUSY: AtomicU32 = AtomicU32::new(0);
/// Programele din Store raspund abia dupa ce Windows le porneste. Un proces abia deschis le mai intreaba o data.
pub static COLD: AtomicBool = AtomicBool::new(false);
/// Comenzile venite la a doua intrebare au numere de aici in sus.
const MORE: usize = 0x3800;
/// Desktopul intreg, cu tot ce pune Windows pe el, nu doar folderul de pe disc.
pub const DESK: &str = "::desktop";
/// Meniul Windows pentru fisierele alese sau pentru fundalul folderului.
unsafe fn of(own: HWND, v: &[PathBuf], dir: &Path) -> Option<IContextMenu> {
    if v.is_empty() { if dir == Path::new(DESK) { SHGetDesktopFolder() } else { shell_item(dir).and_then(|i| i.BindToHandler(None, &BHID_SFObject)) }.and_then(|f: IShellFolder| f.CreateViewObject(own)).ok() } else { array(v).and_then(|a| a.BindToHandler(None, &BHID_SFUIObject)).ok() }
}
unsafe fn host(own: isize, v: Vec<PathBuf>, dir: PathBuf, all: bool, gen: u32, tid: Arc<AtomicU32>, rx: Receiver<Want>) {
    let own = HWND(own as _);
    let mut m = MSG::default();
    let _ = PeekMessageW(&mut m, None, 0, 0, PM_NOREMOVE);
    let me = windows::Win32::System::Threading::GetCurrentThreadId();
    tid.store(me, SeqCst);
    #[cfg(feature = "probe")]
    let t0 = Instant::now();
    // cu semnul de Explorer, pe desktop NVIDIA nu se mai arata
    let ask = |from: usize| {
        let (c, h) = (of(own, &v, &dir)?, CreatePopupMenu().ok()?);
        if from > 0 && v.is_empty() && dir == Path::new(DESK) { if let (Ok(s), Ok(d)) = (c.cast::<IObjectWithSite>(), super::desk::site()) { let _ = s.SetSite(&d); } }
        let _ = c.QueryContextMenu(h, 0, from as u32 + 1, (from + MORE) as u32, CMF_NORMAL | CMF_CANRENAME | if dir == Path::new(DESK) { 0 } else { CMF_EXPLORE } | if all { CMF_EXTENDEDVERBS } else { 0 });
        relay(&c, WM_INITMENUPOPUP, h.0 as usize, 0);
        Some((c, h))
    };
    let Some((c, h)) = ask(0) else { return menu::feed(gen, 0, vec![]) };
    let rows = menu::signed(read(&c, h, !all, 0), true);
    let mut known: Vec<String> = rows.iter().map(|r| r.text.clone()).collect();
    menu::feed(gen, 0, rows);
    // a doua intrebare; submeniurile ei sunt tinute minte, ca sa stim cui ii cerem randurile
    let (mut more, mut subs): (Option<(IContextMenu, HMENU)>, Vec<isize>) = (None, vec![]);
    let (mut left, wait) = (if COLD.load(SeqCst) { 2 } else { 0 }, if COLD.load(SeqCst) { SetTimer(None, 0, 350, None) } else { 0 });
    #[cfg(feature = "probe")]
    crate::log(&format!("meniu: {}", menu::signed(read(&c, h, false, 0), true).iter().map(|r| format!("{}{}{}", r.text, if r.sub.is_some() { ">" } else { "" }, match r.glyph { Some(g) => format!(" [{:X}]", g as u32), None if r.pic.is_some() => " [poza]".into(), _ => String::new() })).collect::<Vec<_>>().join(" | ")));
    #[cfg(feature = "probe")]
    crate::log(&format!("meniu: programele au raspuns in {:?}", t0.elapsed()));
    let ran = loop {
        match rx.try_recv() {
            Ok(Want::Sub((k, n))) => {
                let (c, from) = match &more { Some(m) if subs.contains(&k) => (&m.0, MORE), _ => (&c, 0) };
                relay(c, WM_INITMENUPOPUP, k as usize, n as isize);
                let v = menu::signed(read(c, HMENU(k as _), false, from), false);
                #[cfg(feature = "probe")]
                crate::log(&format!("submeniu: {}", v.iter().map(|r| format!("{} [{}]", r.text, r.glyph.map_or(if r.pic.is_some() { "poza".into() } else { String::new() }, |g| format!("{:X}", g as u32)))).collect::<Vec<_>>().join(" | ")));
                if from > 0 { subs.extend(v.iter().filter_map(|r| r.sub.map(|s| s.0))) }
                menu::feed(gen, k, v)
            }
            Ok(Want::Run(n, p)) => {
                let (c, n) = match &more { Some(m) if n > MORE => (&m.0, n - MORE), _ => (&c, n) };
                call(c, own, &dir, PCSTR((n - 1) as *const u8), PCWSTR((n - 1) as *const u16), p);
                break true
            }
            Ok(Want::End) | Err(TryRecvError::Disconnected) => break false,
            Err(TryRecvError::Empty) => { if !GetMessageW(&mut m, None, 0, 0).as_bool() { break false } let _ = TranslateMessage(&m); DispatchMessageW(&m); }
        }
        if left > 0 && m.message == WM_TIMER && m.hwnd.is_invalid() && m.wParam.0 == wait {
            left -= 1;
            m.message = WM_NULL;
            if let Some(a) = ask(MORE) {
                #[cfg(feature = "probe")]
                crate::log(&format!("meniu, a doua oara la {:?}: {}", t0.elapsed(), read(&a.0, a.1, false, MORE).iter().map(|r| r.text.as_str()).collect::<Vec<_>>().join(" | ")));
                let v: Vec<Row> = menu::signed(read(&a.0, a.1, !all, MORE), true).into_iter().filter(|r| !r.gap && !known.contains(&r.text)).collect();
                if v.is_empty() { let _ = DestroyMenu(a.1); } else {
                    known.extend(v.iter().map(|r| r.text.clone()));
                    subs.extend(v.iter().filter_map(|r| r.sub.map(|s| s.0)));
                    more = Some(a);
                    left = 0;
                    menu::feed(gen, 0, v)
                }
            }
            if left == 0 { let _ = KillTimer(None, wait); }
        }
    };
    if ran {
        // ferestrele deschise de comanda traiesc pe firul asta; stam cat timp sunt pe ecran
        unsafe extern "system" fn any(h: HWND, l: LPARAM) -> BOOL { if IsWindowVisible(h).as_bool() { *(l.0 as *mut bool) = true; } BOOL(1) }
        let t = Instant::now();
        let tm = SetTimer(None, 0, 500, None);
        loop {
            let mut up = false;
            let _ = EnumThreadWindows(me, Some(any), LPARAM(&mut up as *mut _ as isize));
            if !up && t.elapsed().as_secs() >= 3 || !GetMessageW(&mut m, None, 0, 0).as_bool() { break }
            let _ = TranslateMessage(&m);
            DispatchMessageW(&m);
        }
        let _ = KillTimer(None, tm);
        BUSY.fetch_sub(1, SeqCst);
    }
    let _ = DestroyMenu(h);
    if let Some(a) = more { if let Ok(s) = a.0.cast::<IObjectWithSite>() { let _ = s.SetSite(None); } let _ = DestroyMenu(a.1); }
}
unsafe fn relay(c: &IContextMenu, m: u32, w: usize, l: isize) {
    if let Ok(c) = c.cast::<IContextMenu3>() { let mut r = LRESULT(0); let _ = c.HandleMenuMsg2(m, WPARAM(w), LPARAM(l), Some(&mut r)); }
    else if let Ok(c) = c.cast::<IContextMenu2>() { let _ = c.HandleMenuMsg(m, WPARAM(w), LPARAM(l)); }
}
/// Ce facem noi insine, mai sus in meniu. Cu Shift apasat raman si ale Windows-ului.
const DROP: [&str; 20] = ["open", "cut", "copy", "paste", "delete", "rename", "properties", "pintohome", "unpinfromhome", "pintostartscreen", "copyaspath", "refresh", "undo", "redo", "opennewwindow", "opennewtab", "explore", "windows.modernshare", "display", "personalize"];
unsafe fn name(c: &IContextMenu, n: usize, what: u32) -> String {
    let mut b = [0u16; 260];
    c.GetCommandString(n, what, None, PSTR(b.as_mut_ptr() as _), 259).map(|_| PCWSTR(b.as_ptr()).to_string().unwrap_or_default()).unwrap_or_default()
}
/// `from`: de la ce numar incep comenzile acestui meniu.
unsafe fn read(c: &IContextMenu, m: HMENU, skip: bool, from: usize) -> Vec<Row> {
    let mut out: Vec<Row> = vec![];
    for i in 0..GetMenuItemCount(Some(m)).max(0) as u32 {
        let mut b = [0u16; 300];
        let mut it = MENUITEMINFOW { cbSize: size_of::<MENUITEMINFOW>() as u32, fMask: MIIM_FTYPE | MIIM_STRING | MIIM_BITMAP | MIIM_ID | MIIM_SUBMENU | MIIM_STATE | MIIM_DATA | MIIM_CHECKMARKS, dwTypeData: PWSTR(b.as_mut_ptr()), cch: 299, ..Default::default() };
        if GetMenuItemInfoW(m, i, true, &mut it).is_err() { continue }
        if it.fType.contains(MFT_SEPARATOR) { if out.last().is_some_and(|r| !r.gap) { out.push(menu::gap()) } continue }
        let id = it.wID as usize;
        let cmd = it.hSubMenu.is_invalid() && (from + 1..=from + MORE).contains(&id);
        let verb = if skip && cmd { name(c, id - from - 1, GCS_VERBW) } else { String::new() };
        if DROP.contains(&verb.to_lowercase().as_str()) { continue }
        b[299] = 0;
        let raw = PCWSTR(b.as_ptr()).to_string().unwrap_or_default();
        let (t, hint) = raw.split_once('\t').unwrap_or((&raw, ""));
        // „&” marcheaza litera de la tastatura, „&&” e un & adevarat
        let mut text = t.replace("&&", "\u{1}").replace('&', "").replace('\u{1}', "&").trim().to_string();
        if text.is_empty() && cmd { text = name(c, id - from - 1, GCS_HELPTEXTW) }
        if text.is_empty() { #[cfg(feature = "probe")] crate::log(&format!("meniu: rand fara text, id {id}")); continue }
        let pic = picture(c, m, &it);
        out.push(Row { id, glyph: if pic.is_some() { None } else { menu::sign(&verb, &text) }, text, hint: hint.into(), on: it.fState.contains(MFS_CHECKED) && !(pic.is_some() && it.hbmpItem.0.is_null()), pic, off: it.fState.0 & MFS_DISABLED.0 != 0, sub: (!it.hSubMenu.is_invalid()).then_some((it.hSubMenu.0 as isize, i as u16)), ..Default::default() });
    }
    while out.last().is_some_and(|r| r.gap) { out.pop(); }
    out
}
unsafe fn picture(c: &IContextMenu, m: HMENU, it: &MENUITEMINFOW) -> Option<Pix> {
    match it.hbmpItem.0 as isize {
        -1 => drawn(c, m, it),
        1..=11 => None,
        // unele isi pun iconita in locul bifei; atunci „bifat” nu inseamna nimic
        0 => [it.hbmpUnchecked, it.hbmpChecked].into_iter().find(|b| !b.is_invalid()).and_then(|b| crate::apps::pixels(b)),
        _ => crate::apps::pixels(it.hbmpItem),
    }
}
/// Unele programe isi deseneaza singure iconita. O cerem pe negru si pe alb: din diferenta iese transparenta.
unsafe fn drawn(c: &IContextMenu, m: HMENU, it: &MENUITEMINFOW) -> Option<Pix> {
    let mut ms = MEASUREITEMSTRUCT { CtlType: windows::Win32::UI::Controls::ODT_MENU, itemID: it.wID, itemData: it.dwItemData, ..Default::default() };
    relay(c, WM_MEASUREITEM, 0, &mut ms as *mut _ as isize);
    let (w, h) = ((ms.itemWidth as i32).clamp(16, 64), (ms.itemHeight as i32).clamp(16, 64));
    let bi = BITMAPINFO { bmiHeader: BITMAPINFOHEADER { biSize: size_of::<BITMAPINFOHEADER>() as u32, biWidth: w, biHeight: -h, biPlanes: 1, biBitCount: 32, ..Default::default() }, ..Default::default() };
    let n = (w * h * 4) as usize;
    let shot = |back: u8| -> Option<Vec<u8>> {
        let dc = CreateCompatibleDC(None);
        let mut p = std::ptr::null_mut();
        let b = CreateDIBSection(Some(dc), &bi, DIB_RGB_COLORS, &mut p, None, 0).ok();
        let out = b.map(|b| {
            std::ptr::write_bytes(p as *mut u8, back, n);
            let old = SelectObject(dc, b.into());
            let ds = DRAWITEMSTRUCT { CtlType: windows::Win32::UI::Controls::ODT_MENU, itemID: it.wID, itemAction: windows::Win32::UI::Controls::ODA_DRAWENTIRE, hwndItem: HWND(m.0), hDC: dc, rcItem: RECT { left: 0, top: 0, right: w, bottom: h }, itemData: it.dwItemData, ..Default::default() };
            relay(c, WM_DRAWITEM, 0, &ds as *const _ as isize);
            let _ = GdiFlush();
            let v = std::slice::from_raw_parts(p as *const u8, n).to_vec();
            SelectObject(dc, old);
            let _ = DeleteObject(b.into());
            v
        });
        let _ = DeleteDC(dc);
        out
    };
    let (mut k, a) = (shot(0)?, shot(255)?);
    for (p, q) in k.chunks_mut(4).zip(a.chunks(4)) { let gone = (0..3).map(|i| q[i].saturating_sub(p[i])).max().unwrap(); p[3] = 255 - gone; for i in 0..3 { p[i] = p[i].min(p[3]) } }
    k.chunks(4).any(|p| p[3] > 8).then_some(Pix { w: w as u32, h: h as u32, data: k })
}
// lipsesc din windows-rs; sunt aceleasi valori ca SEE_MASK_*
const CMIC_MASK_UNICODE: u32 = 0x4000;
const CMIC_MASK_ASYNCOK: u32 = 0x10_0000;
unsafe fn call(c: &IContextMenu, own: HWND, dir: &Path, a: PCSTR, w: PCWSTR, p: POINT) {
    // programele pornesc in folderul adevarat
    let dir = if dir == Path::new(DESK) { sys::folder(&FOLDERID_Desktop) } else { dir.to_path_buf() };
    let d = sys::wide(&dir.to_string_lossy());
    let mut i = CMINVOKECOMMANDINFOEX { cbSize: size_of::<CMINVOKECOMMANDINFOEX>() as u32, fMask: CMIC_MASK_UNICODE | CMIC_MASK_PTINVOKE | CMIC_MASK_ASYNCOK, hwnd: own, lpVerb: a, lpVerbW: w, lpDirectoryW: PCWSTR(d.as_ptr()), nShow: SW_SHOWNORMAL.0, ptInvoke: p, ..Default::default() };
    if sys_down(0x10) { i.fMask |= CMIC_MASK_SHIFT_DOWN }
    if sys_down(0x11) { i.fMask |= CMIC_MASK_CONTROL_DOWN }
    if let Err(e) = c.InvokeCommand(&i as *const _ as _) { if !super::work::gave_up(e.code()) { crate::log(&format!("meniu: {e}")) } }
}
fn sys_down(v: i32) -> bool { unsafe { windows::Win32::UI::Input::KeyboardAndMouse::GetAsyncKeyState(v) < 0 } }
/// O comanda Windows dupa nume, fara meniu: proprietati, trimitere.
pub fn verb(own: HWND, v: &[PathBuf], dir: &Path, name: &str) {
    unsafe {
        let Some(c) = of(own, v, dir) else { return };
        // numele unor comenzi e cunoscut abia dupa ce meniul e construit
        let Ok(m) = CreatePopupMenu() else { return };
        let _ = c.QueryContextMenu(m, 0, 1, 0x7000, CMF_NORMAL);
        let (a, w) = (std::ffi::CString::new(name).unwrap(), sys::wide(name));
        call(&c, own, dir, PCSTR(a.as_ptr() as _), PCWSTR(w.as_ptr()), sys::cursor());
        let _ = DestroyMenu(m);
    }
}
