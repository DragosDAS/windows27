//! Ce li se intampla fisierelor. Copiatul, mutatul si stersul le face motorul Windows (acelasi ca in Explorer):
//! cu fereastra lui de progres, cu intrebari cand exista deja un fisier si cu Cosul de reciclare. Noi doar
//! notam ce s-a facut, ca sa putem da inapoi cu Ctrl+Z.
use super::{load::Msg, post};
use crate::gfx::Pix;
use crate::menu::{self, Row};
use crate::sys;
use std::cell::{Cell, RefCell};
use std::path::{Path, PathBuf};
use std::rc::Rc;
use std::sync::atomic::{AtomicU32, Ordering::*};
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

#[derive(Clone, Debug)]
pub enum Do { Copy(Vec<PathBuf>, PathBuf), Move(Vec<PathBuf>, PathBuf), Trash(Vec<PathBuf>), Kill(Vec<PathBuf>), Name(PathBuf, String), Undo(Vec<Back>) }
/// Un pas inapoi.
#[derive(Clone, Debug)]
pub enum Back { Drop(PathBuf), Put(PathBuf, PathBuf, String) }
#[derive(Default)]
pub struct Out { pub made: Vec<PathBuf>, pub back: Vec<Back>, pub fail: Option<String>, pub undo: bool }

pub fn shell_item(p: &Path) -> Result<IShellItem> { let u = sys::wide(&p.to_string_lossy()); unsafe { SHCreateItemFromParsingName(PCWSTR(u.as_ptr()), None) } }
fn path_of(i: &IShellItem) -> Option<PathBuf> {
    unsafe { let p = i.GetDisplayName(SIGDN_FILESYSPATH).ok()?; let s = p.to_string().ok(); CoTaskMemFree(Some(p.0 as _)); s.map(PathBuf::from) }
}
fn same(a: &Path, b: &Path) -> bool { sys::same(&a.to_string_lossy(), &b.to_string_lossy()) }

#[derive(Default)]
struct Log { ask: Vec<PathBuf>, had: Vec<PathBuf>, made: RefCell<Vec<PathBuf>>, back: RefCell<Vec<Back>>, undo: bool, err: Cell<HRESULT> }
#[implement(IFileOperationProgressSink)]
struct Sink(Rc<Log>);
impl Log {
    /// Ne intereseaza doar ce am cerut noi, nu si fiecare fisier din interiorul unui folder.
    fn mine(&self, i: Ref<IShellItem>, hr: HRESULT) -> Option<PathBuf> {
        if hr.is_err() { if self.err.get().is_ok() { self.err.set(hr) } return None }
        let p = path_of(i.as_ref()?)?;
        self.ask.iter().any(|a| same(a, &p)).then_some(p)
    }
    fn new(&self, i: Ref<IShellItem>) -> Option<PathBuf> { let p = path_of(i.as_ref()?)?; self.made.borrow_mut().push(p.clone()); Some(p) }
}
fn split(p: &Path) -> (PathBuf, String) { (p.parent().unwrap_or(p).into(), p.file_name().unwrap_or_default().to_string_lossy().into()) }
impl IFileOperationProgressSink_Impl for Sink_Impl {
    fn StartOperations(&self) -> Result<()> { Ok(()) }
    fn FinishOperations(&self, _: HRESULT) -> Result<()> { Ok(()) }
    fn PreRenameItem(&self, _: u32, _: Ref<IShellItem>, _: &PCWSTR) -> Result<()> { Ok(()) }
    fn PostRenameItem(&self, _: u32, i: Ref<IShellItem>, _: &PCWSTR, hr: HRESULT, n: Ref<IShellItem>) -> Result<()> {
        if let Some(old) = self.0.mine(i, hr) { if let Some(new) = self.0.new(n) { let (d, n) = split(&old); self.0.back.borrow_mut().push(Back::Put(new, d, n)) } }
        Ok(())
    }
    fn PreMoveItem(&self, _: u32, _: Ref<IShellItem>, _: Ref<IShellItem>, _: &PCWSTR) -> Result<()> { Ok(()) }
    fn PostMoveItem(&self, _: u32, i: Ref<IShellItem>, _: Ref<IShellItem>, _: &PCWSTR, hr: HRESULT, n: Ref<IShellItem>) -> Result<()> {
        if let Some(old) = self.0.mine(i, hr) { if let Some(new) = self.0.new(n) {
            // doua foldere unite nu se mai pot desparti
            if !self.0.had.iter().any(|h| same(h, &new)) { let (d, n) = split(&old); self.0.back.borrow_mut().push(Back::Put(new, d, n)) }
        } }
        Ok(())
    }
    fn PreCopyItem(&self, _: u32, _: Ref<IShellItem>, _: Ref<IShellItem>, _: &PCWSTR) -> Result<()> { Ok(()) }
    fn PostCopyItem(&self, _: u32, i: Ref<IShellItem>, _: Ref<IShellItem>, _: &PCWSTR, hr: HRESULT, n: Ref<IShellItem>) -> Result<()> {
        if self.0.mine(i, hr).is_some() { if let Some(new) = self.0.new(n) { if !self.0.had.iter().any(|h| same(h, &new)) { self.0.back.borrow_mut().push(Back::Drop(new)) } } }
        Ok(())
    }
    fn PreDeleteItem(&self, _: u32, _: Ref<IShellItem>) -> Result<()> { Ok(()) }
    fn PostDeleteItem(&self, _: u32, i: Ref<IShellItem>, hr: HRESULT, n: Ref<IShellItem>) -> Result<()> {
        if let Some(old) = self.0.mine(i, hr) { if let Some(bin) = n.as_ref().and_then(path_of) { let (d, n) = split(&old); self.0.back.borrow_mut().push(Back::Put(bin, d, n)) } }
        Ok(())
    }
    fn PreNewItem(&self, _: u32, _: Ref<IShellItem>, _: &PCWSTR) -> Result<()> { Ok(()) }
    fn PostNewItem(&self, _: u32, _: Ref<IShellItem>, _: &PCWSTR, _: &PCWSTR, _: u32, _: HRESULT, _: Ref<IShellItem>) -> Result<()> { Ok(()) }
    fn UpdateProgress(&self, _: u32, _: u32) -> Result<()> { Ok(()) }
    fn ResetTimer(&self) -> Result<()> { Ok(()) }
    fn PauseTimer(&self) -> Result<()> { Ok(()) }
    fn ResumeTimer(&self) -> Result<()> { Ok(()) }
}

pub fn start(own: HWND, d: Do) {
    let own = own.0 as isize;
    super::load::shell(move || {
        let (made, back, fail, undo) = match run(HWND(own as _), &d) { Ok(l) => (l.made.take(), l.back.take(), (l.err.get().is_err() && !gave_up(l.err.get())).then(|| why(l.err.get())), l.undo), Err(e) => (vec![], vec![], (!gave_up(e.code())).then(|| why(e.code())), false) };
        post(Msg::Done(Out { made, back, fail, undo }))
    });
}
/// Oprit de tine din fereastra Windows, nu o eroare.
fn gave_up(h: HRESULT) -> bool { matches!(h.0 as u32, 0x8027_0000 | 0x8000_4004 | 0x8007_04C7) }
fn why(h: HRESULT) -> String { format!("Didn't work: {}", h.message().trim().trim_end_matches('.')) }
fn run(own: HWND, d: &Do) -> Result<Rc<Log>> {
    unsafe {
        let op: IFileOperation = CoCreateInstance(&FileOperation, None, CLSCTX_ALL)?;
        op.SetOwnerWindow(own)?;
        let mut log = Log::default();
        let into = |v: &[PathBuf], to: &Path| -> Vec<PathBuf> { v.iter().filter_map(|p| p.file_name()).map(|n| to.join(n)).filter(|p| p.exists()).collect() };
        let mut f = FOF_ALLOWUNDO | FOF_NOCONFIRMMKDIR;
        match d {
            Do::Copy(v, to) => {
                log.ask = v.clone();
                // copie langa original: Windows ii da singur alt nume
                if v.iter().all(|p| p.parent().is_some_and(|q| same(q, to))) { f |= FOF_RENAMEONCOLLISION } else { log.had = into(v, to) }
            }
            Do::Move(v, to) => { log.ask = v.clone(); log.had = into(v, to) }
            Do::Trash(v) => { log.ask = v.clone(); f |= FOF_NOCONFIRMATION | FOF_WANTNUKEWARNING; op.SetOperationFlags(FILEOPERATION_FLAGS(f.0 as _))?; f |= FILEOPERATION_FLAGS(FOFX_RECYCLEONDELETE.0 as _) }
            Do::Kill(v) => { log.ask = v.clone(); f = FILEOPERATION_FLAGS(FOF_WANTNUKEWARNING.0 as _) }
            Do::Name(p, _) => log.ask = vec![p.clone()],
            Do::Undo(_) => { log.undo = true; f |= FOF_NOCONFIRMATION | FILEOPERATION_FLAGS(FOFX_RECYCLEONDELETE.0 as _) }
        }
        op.SetOperationFlags(FILEOPERATION_FLAGS(f.0 as _))?;
        let log = Rc::new(log);
        let sink: IFileOperationProgressSink = Sink(log.clone()).into();
        let id = op.Advise(&sink)?;
        match d {
            Do::Copy(v, to) => { let t = shell_item(to)?; for p in v { op.CopyItem(&shell_item(p)?, &t, None, None)? } }
            Do::Move(v, to) => { let t = shell_item(to)?; for p in v { op.MoveItem(&shell_item(p)?, &t, None, None)? } }
            Do::Trash(v) | Do::Kill(v) => for p in v { op.DeleteItem(&shell_item(p)?, None)? },
            Do::Name(p, n) => { let n = sys::wide(n); op.RenameItem(&shell_item(p)?, PCWSTR(n.as_ptr()), None)? }
            Do::Undo(v) => for b in v.iter().rev() {
                match b {
                    Back::Drop(p) => op.DeleteItem(&shell_item(p)?, None)?,
                    Back::Put(from, d, n) => {
                        let n = sys::wide(n);
                        let i = shell_item(from)?;
                        if from.parent().is_some_and(|q| same(q, d)) { op.RenameItem(&i, PCWSTR(n.as_ptr()), None)? } else { op.MoveItem(&i, &shell_item(d)?, PCWSTR(n.as_ptr()), None)? }
                    }
                }
            },
        }
        let r = op.PerformOperations();
        let _ = op.Unadvise(id);
        if let Err(e) = r { if log.back.borrow().is_empty() { return Err(e) } }
        // perechea $I a unui fisier scos din Cos ramane uneori in urma; fara fisierul ei, e un rand gol in Cos
        // ce s-a intors la locul lui ramane ales
        if let Do::Undo(v) = d { *log.made.borrow_mut() = v.iter().filter_map(|b| if let Back::Put(_, d, n) = b { Some(d.join(n)) } else { None }).filter(|p| p.exists()).collect() }
        if let Do::Undo(v) = d { for b in v { if let Back::Put(from, ..) = b { let (q, n) = split(from); if let Some(x) = n.strip_prefix("$R") { if !from.exists() { let _ = std::fs::remove_file(q.join(format!("$I{x}"))); } } } } }
        Ok(log)
    }
}
/// Un nume liber pentru un folder nou.
pub fn new_dir(d: &Path) -> std::io::Result<PathBuf> {
    for i in 1.. {
        let p = d.join(if i == 1 { "New folder".to_string() } else { format!("New folder ({i})") });
        match std::fs::create_dir(&p) { Ok(_) => return Ok(p), Err(e) if e.kind() == std::io::ErrorKind::AlreadyExists => continue, Err(e) => return Err(e) }
    }
    unreachable!()
}

// ---------- clipboard si tras cu mouse-ul ----------
unsafe fn array(v: &[PathBuf]) -> Result<IShellItemArray> {
    let ids: Vec<*const ITEMIDLIST> = v.iter().map(|p| { let u = sys::wide(&p.to_string_lossy()); ILCreateFromPathW(PCWSTR(u.as_ptr())) as *const _ }).filter(|p: &*const ITEMIDLIST| !p.is_null()).collect();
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
        if !a.v.is_empty() && !a.right && k.0 & 0x20 == 0 { *e = effect(&a.v, &to, k, *e); return }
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
            if *e == DROPEFFECT_MOVE { super::act(self.h, Do::Move(a.v, to)) } else if *e == DROPEFFECT_COPY { super::act(self.h, Do::Copy(a.v, to)); return Ok(()) }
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

// ---------- meniul de la clic dreapta ----------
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
pub fn menu(g: menu::G, own: HWND, at: POINT, v: &[PathBuf], dir: &Path, ours: Vec<Row>, all: bool) -> Option<usize> {
    if v.is_empty() && dir.as_os_str().is_empty() || crate::demo() { return menu::run(g, menu::Ask { own, at, up: false, late: None, sub: &|_| {} }, ours) }
    let gen = menu::next();
    let (tx, rx) = channel();
    let host_ = Host { tid: Arc::new(AtomicU32::new(0)), tx };
    let (t, o, v2, d) = (host_.tid.clone(), own.0 as isize, v.to_vec(), dir.to_path_buf());
    super::load::shell(move || unsafe { host(o, v2, d, all, gen, t, rx) });
    let kind = if v.is_empty() { 3 } else if v[0].is_dir() { 2 } else { 1 };
    let ours = ours.into_iter().map(|r| Row { id: r.id + OURS, ..r }).collect();
    let n = menu::run(g, menu::Ask { own, at, up: false, late: Some((gen, kind)), sub: &|s| host_.say(Want::Sub(s)) }, ours);
    match n {
        Some(n) if n >= OURS => { host_.say(Want::End); Some(n - OURS) }
        Some(n) => { host_.say(Want::Run(n, at)); None }
        None => { host_.say(Want::End); None }
    }
}
const OURS: usize = 0x7800;
unsafe fn host(own: isize, v: Vec<PathBuf>, dir: PathBuf, all: bool, gen: u32, tid: Arc<AtomicU32>, rx: Receiver<Want>) {
    let own = HWND(own as _);
    let mut m = MSG::default();
    let _ = PeekMessageW(&mut m, None, 0, 0, PM_NOREMOVE);
    let me = windows::Win32::System::Threading::GetCurrentThreadId();
    tid.store(me, SeqCst);
    #[cfg(feature = "probe")]
    let t0 = Instant::now();
    let c: Option<IContextMenu> = if v.is_empty() {
        shell_item(&dir).and_then(|i| i.BindToHandler::<_, IShellFolder>(None, &BHID_SFObject)).and_then(|f| f.CreateViewObject(own)).ok()
    } else { array(&v).and_then(|a| a.BindToHandler(None, &BHID_SFUIObject)).ok() };
    let (Some(c), Ok(h)) = (c, CreatePopupMenu()) else { return menu::feed(gen, 0, vec![]) };
    let _ = c.QueryContextMenu(h, 0, 1, 0x7000, CMF_NORMAL | CMF_CANRENAME | CMF_EXPLORE | if all { CMF_EXTENDEDVERBS } else { 0 });
    relay(&c, WM_INITMENUPOPUP, h.0 as usize, 0);
    menu::feed(gen, 0, read(&c, h, !all));
    #[cfg(feature = "probe")]
    crate::log(&format!("meniu: programele au raspuns in {:?}", t0.elapsed()));
    let ran = loop {
        match rx.try_recv() {
            Ok(Want::Sub((k, n))) => { relay(&c, WM_INITMENUPOPUP, k as usize, n as isize); menu::feed(gen, k, read(&c, HMENU(k as _), false)) }
            Ok(Want::Run(n, p)) => { call(&c, own, &dir, PCSTR((n - 1) as *const u8), PCWSTR((n - 1) as *const u16), p); break true }
            Ok(Want::End) | Err(TryRecvError::Disconnected) => break false,
            Err(TryRecvError::Empty) => { if !GetMessageW(&mut m, None, 0, 0).as_bool() { break false } let _ = TranslateMessage(&m); DispatchMessageW(&m); }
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
    }
    let _ = DestroyMenu(h);
}
unsafe fn relay(c: &IContextMenu, m: u32, w: usize, l: isize) {
    if let Ok(c) = c.cast::<IContextMenu3>() { let mut r = LRESULT(0); let _ = c.HandleMenuMsg2(m, WPARAM(w), LPARAM(l), Some(&mut r)); }
    else if let Ok(c) = c.cast::<IContextMenu2>() { let _ = c.HandleMenuMsg(m, WPARAM(w), LPARAM(l)); }
}
/// Ce facem noi insine, mai sus in meniu. Cu Shift apasat raman si ale Windows-ului.
const DROP: [&str; 18] = ["open", "cut", "copy", "paste", "delete", "rename", "properties", "pintohome", "unpinfromhome", "pintostartscreen", "copyaspath", "refresh", "undo", "redo", "opennewwindow", "opennewtab", "explore", "windows.modernshare"];
unsafe fn name(c: &IContextMenu, n: usize, what: u32) -> String {
    let mut b = [0u16; 260];
    c.GetCommandString(n, what, None, PSTR(b.as_mut_ptr() as _), 259).map(|_| PCWSTR(b.as_ptr()).to_string().unwrap_or_default()).unwrap_or_default()
}
unsafe fn read(c: &IContextMenu, m: HMENU, skip: bool) -> Vec<Row> {
    let mut out: Vec<Row> = vec![];
    for i in 0..GetMenuItemCount(Some(m)).max(0) as u32 {
        let mut b = [0u16; 300];
        let mut it = MENUITEMINFOW { cbSize: size_of::<MENUITEMINFOW>() as u32, fMask: MIIM_FTYPE | MIIM_STRING | MIIM_BITMAP | MIIM_ID | MIIM_SUBMENU | MIIM_STATE | MIIM_DATA | MIIM_CHECKMARKS, dwTypeData: PWSTR(b.as_mut_ptr()), cch: 299, ..Default::default() };
        if GetMenuItemInfoW(m, i, true, &mut it).is_err() { continue }
        if it.fType.contains(MFT_SEPARATOR) { if out.last().is_some_and(|r| !r.gap) { out.push(menu::gap()) } continue }
        let id = it.wID as usize;
        let cmd = it.hSubMenu.is_invalid() && (1..=0x7000).contains(&id);
        if skip && cmd && DROP.contains(&name(c, id - 1, GCS_VERBW).to_lowercase().as_str()) { continue }
        b[299] = 0;
        let raw = PCWSTR(b.as_ptr()).to_string().unwrap_or_default();
        let (t, hint) = raw.split_once('\t').unwrap_or((&raw, ""));
        // „&” marcheaza litera de la tastatura, „&&” e un & adevarat
        let mut text = t.replace("&&", "\u{1}").replace('&', "").replace('\u{1}', "&").trim().to_string();
        if text.is_empty() && cmd { text = name(c, id - 1, GCS_HELPTEXTW) }
        if text.is_empty() { #[cfg(feature = "probe")] crate::log(&format!("meniu: rand fara text, id {id}")); continue }
        out.push(Row { id, text, hint: hint.into(), pic: picture(c, m, &it), on: it.fState.contains(MFS_CHECKED), off: it.fState.0 & MFS_DISABLED.0 != 0, sub: (!it.hSubMenu.is_invalid()).then_some((it.hSubMenu.0 as isize, i as u16)), ..Default::default() });
    }
    while out.last().is_some_and(|r| r.gap) { out.pop(); }
    out
}
unsafe fn picture(c: &IContextMenu, m: HMENU, it: &MENUITEMINFOW) -> Option<Pix> {
    match it.hbmpItem.0 as isize {
        -1 => drawn(c, m, it),
        1..=11 => None,
        0 => if it.hbmpUnchecked.is_invalid() { None } else { crate::apps::pixels(it.hbmpUnchecked) },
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
    let d = sys::wide(&dir.to_string_lossy());
    let mut i = CMINVOKECOMMANDINFOEX { cbSize: size_of::<CMINVOKECOMMANDINFOEX>() as u32, fMask: CMIC_MASK_UNICODE | CMIC_MASK_PTINVOKE | CMIC_MASK_ASYNCOK, hwnd: own, lpVerb: a, lpVerbW: w, lpDirectoryW: PCWSTR(d.as_ptr()), nShow: SW_SHOWNORMAL.0, ptInvoke: p, ..Default::default() };
    if sys_down(0x10) { i.fMask |= CMIC_MASK_SHIFT_DOWN }
    if sys_down(0x11) { i.fMask |= CMIC_MASK_CONTROL_DOWN }
    if let Err(e) = c.InvokeCommand(&i as *const _ as _) { if !gave_up(e.code()) { crate::log(&format!("meniu: {e}")) } }
}
fn sys_down(v: i32) -> bool { unsafe { windows::Win32::UI::Input::KeyboardAndMouse::GetAsyncKeyState(v) < 0 } }
/// O comanda Windows dupa nume, fara meniu: proprietati, trimitere.
pub fn verb(own: HWND, v: &[PathBuf], dir: &Path, name: &str) {
    unsafe {
        let Ok(c) = array(v).and_then(|a| a.BindToHandler::<_, IContextMenu>(None, &BHID_SFUIObject)) else { return };
        // numele unor comenzi e cunoscut abia dupa ce meniul e construit
        let Ok(m) = CreatePopupMenu() else { return };
        let _ = c.QueryContextMenu(m, 0, 1, 0x7000, CMF_NORMAL);
        let (a, w) = (std::ffi::CString::new(name).unwrap(), sys::wide(name));
        call(&c, own, dir, PCSTR(a.as_ptr() as _), PCWSTR(w.as_ptr()), sys::cursor());
        let _ = DestroyMenu(m);
    }
}
