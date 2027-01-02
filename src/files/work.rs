//! Ce li se intampla fisierelor. Copiatul, mutatul si stersul le face motorul Windows, acelasi ca in Explorer, dar
//! fara ferestrele lui: ce se suprapune aflam dinainte si intrebam noi, progresul si erorile tot noi le aratam
//! (`ask.rs`). Ce s-a facut se noteaza, ca sa putem da inapoi cu Ctrl+Z.
use super::ask::{Face, Pick, Quiz, Reply};
use super::ops::shell_item;
use super::{bin, load, load::Msg, post};
use crate::sys;
use std::cell::{Cell, RefCell};
use std::collections::{HashMap, HashSet};
use std::path::{Path, PathBuf};
use std::rc::Rc;
use std::sync::atomic::{AtomicBool, AtomicU64, Ordering::*};
use std::sync::mpsc::channel;
use std::sync::{Arc, Mutex};
use std::time::Instant;
use windows::core::*;
use windows::Win32::Foundation::*;
use windows::Win32::Storage::FileSystem::{GetDiskFreeSpaceExW, GetDriveTypeW, GetVolumeNameForVolumeMountPointW, GetVolumePathNameW};
use windows::Win32::System::Registry::*;
use windows::Win32::System::Com::*;
use windows::Win32::System::LibraryLoader::{GetProcAddress, LoadLibraryW};
use windows::Win32::UI::Shell::PropertiesSystem::*;
use windows::Win32::UI::Shell::*;

#[derive(Clone, Debug)]
pub enum Do { Copy(Vec<PathBuf>, PathBuf), Move(Vec<PathBuf>, PathBuf), Trash(Vec<PathBuf>), Kill(Vec<PathBuf>), Name(PathBuf, String), /** mai multe deodata */ Names(Vec<(PathBuf, String)>), Undo(Vec<Back>), /** din Cos la locul lor; `true`: intreaba intai */ Restore(Vec<PathBuf>, bool), /** goleste Cosul */ Empty }
/// Un pas inapoi: il stergem, il punem la locul lui, sau refacem folderul golit.
#[derive(Clone, Debug)]
pub enum Back { Drop(PathBuf), Put(PathBuf, PathBuf, String), Dir(PathBuf) }
#[derive(Default)]
pub struct Out { pub made: Vec<PathBuf>, pub back: Vec<Back>, pub fail: Option<String>, pub undo: bool, /** ce se spune la sfarsit, cu Undo langa */ pub say: Option<String> }

/// Ce se vede din afara despre o operatie in curs, si ce ii cere omul.
pub struct Live {
    pub verb: &'static str, pub what: String, pub born: Instant,
    pub cur: AtomicU64, pub all: AtomicU64, pub done: AtomicU64, pub items: AtomicU64,
    /// din mie, cand marimea nu spune nimic (stersul, mutatul pe acelasi disc)
    pub part: AtomicU64,
    /// a cata trecere e; pregatirile nu se vad
    pub turn: AtomicU64, mute: AtomicBool,
    pub name: Mutex<String>,
    pub hold: AtomicBool, pub stop: AtomicBool, pub end: AtomicBool, pub asks: AtomicBool,
}
impl Live {
    fn new(d: &Do) -> Live {
        let what = |v: &[PathBuf]| if let [p] = v { format!("“{}”", name(p)) } else { super::view::many(v.len()) };
        let (verb, what) = match d { Do::Copy(v, _) => ("Copying", what(v)), Do::Move(v, _) => ("Moving", what(v)), Do::Trash(v) | Do::Kill(v) => ("Deleting", what(v)), Do::Name(p, _) => ("Renaming", what(std::slice::from_ref(p))), Do::Names(v) => ("Renaming", super::view::many(v.len())), Do::Undo(v) => ("Undoing", if v.len() == 1 { "the last change".into() } else { format!("{} changes", v.len()) }), Do::Restore(v, _) => ("Restoring", what(v)), Do::Empty => ("Emptying", "the Recycle Bin".into()) };
        Live { verb, what, born: Instant::now(), cur: 0.into(), all: 0.into(), done: 0.into(), items: 0.into(), part: 0.into(), turn: 0.into(), mute: false.into(), name: Mutex::new(String::new()), hold: false.into(), stop: false.into(), end: false.into(), asks: false.into() }
    }
    /// In pauza stam pe loc chiar aici: daca ii spunem doar „pauza”, Windows mai copiaza din cand in cand o bucata.
    fn rest(&self) { while self.hold.load(SeqCst) && !self.stop.load(SeqCst) { std::thread::sleep(std::time::Duration::from_millis(40)) } }
}
/// In Cos numele e altul; il spunem pe cel stiut de om.
pub fn name(p: &Path) -> String { bin::was(p).as_deref().unwrap_or(p).file_name().map_or_else(|| p.to_string_lossy().into(), |n| n.to_string_lossy().into()) }
fn same(a: &Path, b: &Path) -> bool { sys::same(&a.to_string_lossy(), &b.to_string_lossy()) }
fn key(p: &Path) -> String { p.to_string_lossy().to_lowercase() }
fn up(p: &Path) -> PathBuf { p.parent().unwrap_or(p).into() }
fn path_of(i: &IShellItem) -> Option<PathBuf> {
    unsafe { let p = i.GetDisplayName(SIGDN_FILESYSPATH).ok()?; let s = p.to_string().ok(); CoTaskMemFree(Some(p.0 as _)); s.map(PathBuf::from) }
}
/// Primul nume liber: „raport (2).txt”, sau „raport - Copy.txt” pentru copia de langa original.
fn free(dir: &Path, n: &str, copy: bool, taken: &HashSet<String>) -> String {
    let (stem, ext) = if dir.join(n).is_dir() { (n, "") } else { match n.rfind('.').filter(|i| *i > 0) { Some(i) => n.split_at(i), None => (n, "") } };
    let busy = |s: &str| { let p = dir.join(s); taken.contains(&key(&p)) || p.symlink_metadata().is_ok() };
    if copy {
        let s = format!("{stem} - Copy{ext}");
        if !busy(&s) { return s }
        return (2u32..).map(|i| format!("{stem} - Copy ({i}){ext}")).find(|s| !busy(s)).unwrap();
    }
    // „raport (2)” merge mai departe cu (3), nu cu „(2) (2)”
    let (stem, from) = stem.strip_suffix(')').and_then(|s| s.rsplit_once(" (")).and_then(|(s, i)| Some((s, i.parse::<u32>().ok().filter(|i| *i > 0 && *i < 10_000)? + 1))).unwrap_or((stem, 2));
    (from..).map(|i| format!("{stem} ({i}){ext}")).find(|s| !busy(s)).unwrap()
}

// ---------- o trecere a motorului Windows ----------
#[derive(Clone)]
enum Bit { Copy(PathBuf, PathBuf, Option<String>), Move(PathBuf, PathBuf, Option<String>), Del(PathBuf), Name(PathBuf, String) }
impl Bit { fn from(&self) -> &PathBuf { match self { Bit::Copy(p, ..) | Bit::Move(p, ..) | Bit::Del(p) | Bit::Name(p, _) => p } } }
struct Bad { from: PathBuf, to: Option<PathBuf>, hr: HRESULT }
#[derive(Default)]
struct Got { made: Vec<PathBuf>, back: Vec<Back>, bad: Vec<Bad>, /** nu incap in Cos */ nuke: Vec<PathBuf>, err: Option<HRESULT> }
#[derive(Default)]
struct Log { ask: HashSet<String>, bin: bool, got: RefCell<Got>, last: Cell<Option<Instant>> }
#[implement(IFileOperationProgressSink)]
struct Sink(Rc<Log>, Arc<Live>);
impl Log {
    /// Ne intereseaza doar ce am cerut noi, nu si fiecare fisier din interiorul unui folder; erorile, toate.
    fn mine(&self, i: Ref<IShellItem>, to: Option<Ref<IShellItem>>, hr: HRESULT) -> Option<PathBuf> {
        let p = path_of(i.as_ref()?)?;
        if hr.is_err() { if !gave_up(hr) { self.got.borrow_mut().bad.push(Bad { from: p, to: to.and_then(|t| t.as_ref().and_then(path_of)), hr }) } return None }
        self.ask.contains(&key(&p)).then_some(p)
    }
    fn new(&self, i: Ref<IShellItem>) -> Option<PathBuf> { let p = path_of(i.as_ref()?)?; self.got.borrow_mut().made.push(p.clone()); Some(p) }
    fn back(&self, b: Back) { self.got.borrow_mut().back.push(b) }
}
impl Sink { fn go_on(&self) -> Result<()> { if self.1.stop.load(SeqCst) { Err(E_ABORT.into()) } else { Ok(()) } } }
impl IFileOperationProgressSink_Impl for Sink_Impl {
    fn StartOperations(&self) -> Result<()> { Ok(()) }
    fn FinishOperations(&self, _: HRESULT) -> Result<()> { Ok(()) }
    fn PreRenameItem(&self, _: u32, _: Ref<IShellItem>, _: &PCWSTR) -> Result<()> { self.go_on() }
    fn PostRenameItem(&self, _: u32, i: Ref<IShellItem>, _: &PCWSTR, hr: HRESULT, n: Ref<IShellItem>) -> Result<()> {
        if let Some(old) = self.0.mine(i, None, hr) { if let Some(new) = self.0.new(n) { self.0.back(Back::Put(new, up(&old), name(&old))) } }
        Ok(())
    }
    fn PreMoveItem(&self, _: u32, _: Ref<IShellItem>, _: Ref<IShellItem>, _: &PCWSTR) -> Result<()> { self.go_on() }
    fn PostMoveItem(&self, _: u32, i: Ref<IShellItem>, d: Ref<IShellItem>, _: &PCWSTR, hr: HRESULT, n: Ref<IShellItem>) -> Result<()> {
        if let Some(old) = self.0.mine(i, Some(d), hr) { if let Some(new) = self.0.new(n) { self.0.back(Back::Put(new, up(&old), name(&old))) } }
        Ok(())
    }
    fn PreCopyItem(&self, _: u32, _: Ref<IShellItem>, _: Ref<IShellItem>, _: &PCWSTR) -> Result<()> { self.go_on() }
    fn PostCopyItem(&self, _: u32, i: Ref<IShellItem>, d: Ref<IShellItem>, _: &PCWSTR, hr: HRESULT, n: Ref<IShellItem>) -> Result<()> {
        if self.0.mine(i, Some(d), hr).is_some() { if let Some(new) = self.0.new(n) { self.0.back(Back::Drop(new)) } }
        Ok(())
    }
    fn PreDeleteItem(&self, f: u32, i: Ref<IShellItem>) -> Result<()> {
        #[cfg(feature = "probe")]
        crate::log(&format!("  inainte de sters {f:x} {:?}", i.as_ref().and_then(path_of)));
        // fara semnul asta Windows l-ar sterge de tot, nu l-ar duce in Cos: il sarim si intrebam noi
        if self.0.bin && f & TSF_DELETE_RECYCLE_IF_POSSIBLE.0 as u32 == 0 {
            if let Some(p) = i.as_ref().and_then(path_of) { self.0.got.borrow_mut().nuke.push(p) }
            return Err(Error::from_hresult(E_ABORT));
        }
        self.go_on()
    }
    fn PostDeleteItem(&self, _f: u32, i: Ref<IShellItem>, hr: HRESULT, n: Ref<IShellItem>) -> Result<()> {
        #[cfg(feature = "probe")]
        crate::log(&format!("  dupa sters {_f:x} {:08x} {:?} -> {:?}", hr.0, i.as_ref().and_then(path_of), n.as_ref().and_then(path_of)));
        if let Some(old) = self.0.mine(i, None, hr) { if let Some(bin) = n.as_ref().and_then(path_of) { self.0.back(Back::Put(bin, up(&old), name(&old))) } }
        Ok(())
    }
    fn PreNewItem(&self, _: u32, _: Ref<IShellItem>, _: &PCWSTR) -> Result<()> { Ok(()) }
    fn PostNewItem(&self, _: u32, _: Ref<IShellItem>, _: &PCWSTR, _: &PCWSTR, _: u32, _: HRESULT, _: Ref<IShellItem>) -> Result<()> { Ok(()) }
    fn UpdateProgress(&self, _: u32, _: u32) -> Result<()> { self.0.last.set(Some(Instant::now())); self.go_on() }
    fn ResetTimer(&self) -> Result<()> { Ok(()) }
    fn PauseTimer(&self) -> Result<()> { Ok(()) }
    fn ResumeTimer(&self) -> Result<()> { Ok(()) }
}
/// Ce ar fi fereastra de progres a Windows: doar noteaza numerele si spune daca omul a oprit.
#[implement(IOperationsProgressDialog)]
struct Meter(Arc<Live>);
impl IOperationsProgressDialog_Impl for Meter_Impl {
    fn StartProgressDialog(&self, _: HWND, _: u32) -> Result<()> { Ok(()) }
    fn StopProgressDialog(&self) -> Result<()> { Ok(()) }
    fn SetOperation(&self, _: SPACTION) -> Result<()> { Ok(()) }
    fn SetMode(&self, _: u32) -> Result<()> { Ok(()) }
    fn UpdateProgress(&self, p: u64, pn: u64, s: u64, sn: u64, i: u64, n: u64) -> Result<()> {
        let l = &self.0;
        if l.mute.load(Relaxed) { return Ok(()) }
        l.cur.store(s, Relaxed); l.all.store(sn, Relaxed); l.done.store(i, Relaxed); l.items.store(n, Relaxed);
        l.part.store(if pn > 0 { p.min(pn) * 1000 / pn } else { 0 }, Relaxed);
        l.rest();
        Ok(())
    }
    fn UpdateLocations(&self, _: Ref<IShellItem>, _: Ref<IShellItem>, i: Ref<IShellItem>) -> Result<()> {
        if let Some(p) = i.as_ref().and_then(path_of) { *self.0.name.lock().unwrap() = name(&p) }
        Ok(())
    }
    fn ResetTimer(&self) -> Result<()> { Ok(()) }
    fn PauseTimer(&self) -> Result<()> { Ok(()) }
    fn ResumeTimer(&self) -> Result<()> { Ok(()) }
    fn GetMilliseconds(&self, a: *mut u64, b: *mut u64) -> Result<()> { unsafe { if !a.is_null() { *a = self.0.born.elapsed().as_millis() as u64 } if !b.is_null() { *b = 0 } } Ok(()) }
    fn GetOperationStatus(&self) -> Result<PDOPSTATUS> { self.0.rest(); Ok(if self.0.stop.load(SeqCst) { PDOPS_CANCELLED } else { PDOPS_RUNNING }) }
}
/// Oprit de om, nu o eroare.
pub fn gave_up(h: HRESULT) -> bool { matches!(h.0 as u32, 0x8027_0000 | 0x8027_0001 | 0x8000_4004 | 0x8007_04C7) }

const QUIET: u32 = FOF_NOCONFIRMMKDIR.0 | FOF_NOERRORUI.0;
const BIN: u32 = QUIET | FOF_ALLOWUNDO.0 | FOF_NOCONFIRMATION.0 | FOFX_RECYCLEONDELETE.0 | FOF_WANTNUKEWARNING.0;
const ADMIN: u32 = FOFX_SHOWELEVATIONPROMPT.0 | FOFX_REQUIREELEVATION.0;

struct Run { own: isize, live: Arc<Live> }
impl Run {
    fn stopped(&self) -> bool { self.live.stop.load(SeqCst) }
    fn pass(&self, v: &[Bit], f: u32, bin: bool) -> Got {
        if v.is_empty() || self.stopped() { return Got::default() }
        if !self.live.mute.load(Relaxed) { for x in [&self.live.cur, &self.live.all, &self.live.done, &self.live.items, &self.live.part] { x.store(0, Relaxed) } self.live.turn.fetch_add(1, Relaxed); }
        let log = Rc::new(Log { ask: v.iter().map(|b| key(b.from())).collect(), bin, ..Default::default() });
        let go = || -> Result<()> {
            unsafe {
                let op: IFileOperation = CoCreateInstance(&FileOperation, None, CLSCTX_ALL)?;
                op.SetOwnerWindow(HWND(self.own as _))?;
                op.SetOperationFlags(FILEOPERATION_FLAGS(f))?;
                let meter: IOperationsProgressDialog = Meter(self.live.clone()).into();
                op.SetProgressDialog(&meter)?;
                let sink: IFileOperationProgressSink = Sink(log.clone(), self.live.clone()).into();
                let id = op.Advise(&sink)?;
                let mut to: Option<(PathBuf, IShellItem)> = None;
                let mut any = false;
                for b in v {
                    let mut put = || -> Result<()> {
                        let i = shell_item(b.from())?;
                        match b {
                            Bit::Copy(_, d, n) | Bit::Move(_, d, n) => {
                                if to.as_ref().is_none_or(|t| t.0 != *d) { to = Some((d.clone(), shell_item(d)?)) }
                                let t = &to.as_ref().unwrap().1;
                                let w = n.as_ref().map(|n| sys::wide(n));
                                let n = w.as_ref().map_or(PCWSTR::null(), |w| PCWSTR(w.as_ptr()));
                                if matches!(b, Bit::Copy(..)) { op.CopyItem(&i, t, n, None) } else { op.MoveItem(&i, t, n, None) }
                            }
                            Bit::Del(_) => op.DeleteItem(&i, None),
                            Bit::Name(_, n) => { let n = sys::wide(n); op.RenameItem(&i, PCWSTR(n.as_ptr()), None) }
                        }
                    };
                    match put() { Ok(_) => any = true, Err(e) => log.got.borrow_mut().bad.push(Bad { from: b.from().clone(), to: if let Bit::Copy(_, d, _) | Bit::Move(_, d, _) = b { Some(d.clone()) } else { None }, hr: e.code() }) }
                }
                let r = if any { op.PerformOperations() } else { Ok(()) };
                let _ = op.Unadvise(id);
                #[cfg(feature = "probe")]
                crate::log(&format!("trecere {} bucati, steaguri {f:x}: {r:?}, oprit={:?}", v.len(), op.GetAnyOperationsAborted()));
                r
            }
        };
        let r = go();
        let mut got = log.got.take();
        if let Err(e) = r { got.err = Some(e.code()) }
        // cand un fisier dinauntru nu merge, Windows raporteaza si folderul lui
        let v: Vec<PathBuf> = got.bad.iter().map(|b| b.from.clone()).collect();
        let mut seen = HashSet::new();
        got.bad.retain(|b| seen.insert(key(&b.from)) && !v.iter().any(|x| x != &b.from && x.starts_with(&b.from)));
        #[cfg(feature = "probe")]
        for b in &got.bad { crate::log(&format!("  nu a mers {} spre {:?}: {:08x}", b.from.display(), b.to, b.hr.0)) }
        got
    }
    fn ask(&self, q: Quiz) -> Reply {
        let (tx, rx) = channel();
        self.live.asks.store(true, SeqCst);
        post(Msg::Ask(q, tx));
        let r = rx.recv().unwrap_or(Reply { pick: Pick::Stop, all: false });
        self.live.asks.store(false, SeqCst);
        if r.pick == Pick::Stop { self.live.stop.store(true, SeqCst) }
        r
    }

    fn go(&self, d: Do) -> Out {
        match d {
            Do::Copy(v, to) => self.carry(v.into_iter().map(|f| (f, to.clone())).collect(), "copied"),
            Do::Move(v, to) => self.carry(v.into_iter().map(|f| (f, to.clone())).collect(), "moved"),
            Do::Trash(v) => self.trash(v),
            Do::Kill(v) => if self.sure(&v, (v.len() > 1 && v.iter().any(|p| bin::inside(p))).then_some(GONE)) { self.kill(v) } else { Out::default() },
            Do::Restore(v, ask) => self.restore(v, ask),
            Do::Empty => {
                let v = bin::read();
                if v.is_empty() || self.ask(Quiz::Empty { n: v.len(), size: v.iter().map(|e| e.size).sum() }).pick != Pick::Over { return Out::default() }
                self.kill(v.into_iter().map(|e| e.path).collect())
            }
            Do::Name(p, n) => {
                let g = self.pass(&[Bit::Name(p, n)], QUIET | FOF_ALLOWUNDO.0, false);
                let fail = g.bad.first().map(|b| format!("Couldn't rename it. {}", why(b))).or_else(|| g.err.filter(|h| g.made.is_empty() && !gave_up(*h)).map(plain));
                Out { made: g.made, back: g.back, fail, ..Default::default() }
            }
            Do::Names(mut v) => {
                // intre timp a aparut altceva cu numele asta: numaram mai departe
                let own: HashSet<String> = v.iter().map(|x| key(&x.0)).collect();
                let mut taken: HashSet<String> = v.iter().map(|(p, n)| key(&up(p).join(n))).collect();
                for (p, n) in &mut v {
                    let (d, at) = (up(p), up(p).join(&*n));
                    if !own.contains(&key(&at)) && at.symlink_metadata().is_ok() { *n = free(&d, n, false, &taken); taken.insert(key(&d.join(&*n))); }
                }
                let g = self.rename(v, QUIET | FOF_ALLOWUNDO.0);
                let fail = g.bad.first().map(|b| format!("Couldn't rename {}. {}", if g.bad.len() == 1 { format!("“{}”", name(&b.from)) } else { super::view::many(g.bad.len()) }, why(b))).or_else(|| g.err.filter(|h| g.made.is_empty() && !gave_up(*h)).map(plain));
                let say = (!g.back.is_empty()).then(|| format!("{} renamed.", super::view::many(g.back.len())));
                Out { made: g.made, back: g.back, fail, say, ..Default::default() }
            }
            Do::Undo(v) => self.undo(v),
        }
    }
    /// Mai multe nume deodata. Cand un nume nou e inca al altuia din lot, trec toate intai printr-un nume de rezerva.
    fn rename(&self, v: Vec<(PathBuf, String)>, f: u32) -> Got {
        let from: HashSet<String> = v.iter().map(|x| key(&x.0)).collect();
        let tied = v.iter().any(|(p, n)| { let t = key(&up(p).join(n)); t != key(p) && from.contains(&t) });
        if !tied { return self.pass(&v.into_iter().map(|(p, n)| Bit::Name(p, n)).collect::<Vec<_>>(), f, false) }
        let id = std::process::id();
        let spare = |i: usize| format!("abur-{id}-{i}.tmp");
        let one = self.pass(&v.iter().enumerate().map(|(i, x)| Bit::Name(x.0.clone(), spare(i))).collect::<Vec<_>>(), f, false);
        // ce n-a putut fi mutat ramane unde era; restul primesc numele nou
        let (mut bits, mut was, mut taken) = (vec![], HashMap::new(), HashSet::new());
        for (i, (p, n)) in v.iter().enumerate() {
            let (d, t) = (up(p), up(p).join(spare(i)));
            if t.symlink_metadata().is_err() { continue }
            let n = if d.join(n).symlink_metadata().is_ok() { free(&d, n, false, &taken) } else { n.clone() };
            taken.insert(key(&d.join(&n)));
            was.insert(key(&t), p.clone());
            bits.push(Bit::Name(t, n));
        }
        let mut two = self.pass(&bits, f, false);
        // oprit la mijloc sau refuzat: nimeni nu ramane cu numele de rezerva
        let left: Vec<Bit> = bits.iter().filter(|b| b.from().symlink_metadata().is_ok()).map(|b| {
            let p = &was[&key(b.from())];
            Bit::Name(b.from().clone(), if p.symlink_metadata().is_ok() { free(&up(p), &name(p), false, &HashSet::new()) } else { name(p) })
        }).collect();
        if !left.is_empty() { Run { own: self.own, live: Arc::new(Live::new(&Do::Undo(vec![]))) }.pass(&left, f, false); }
        for b in &mut two.back { if let Back::Put(_, d, n) = b { if let Some(p) = was.get(&key(&d.join(&*n))) { *n = name(p) } } }
        for b in &mut two.bad { if let Some(p) = was.get(&key(&b.from)) { b.from = p.clone() } }
        two.bad.extend(one.bad);
        two.err = two.err.or(one.err);
        two
    }
    fn sure(&self, v: &[PathBuf], why: Option<&'static str>) -> bool {
        let face = if let [p] = v { Some(Face::of(p)) } else { None };
        self.ask(Quiz::Kill { face, n: v.len(), why }).pick == Pick::Over
    }
    /// Arata ce n-a mers. `true`: incearca iar.
    fn again(&self, verb: &'static str, bad: &[Bad]) -> Option<bool> {
        if bad.is_empty() || self.stopped() { return None }
        let admin = bad.iter().all(|b| denied(b.hr));
        let list = bad.iter().take(3).map(|b| (name(&b.from), why(b))).collect();
        (self.ask(Quiz::Fail { verb, list, n: bad.len(), admin }).pick == Pick::Over).then_some(admin)
    }
    fn trash(&self, v: Vec<PathBuf>) -> Out {
        let mut o = Out::default();
        let (mut left, mut nuke, mut f) = (vec![], vec![], BIN);
        let (mut why, mut cap) = (None, Cap::default());
        // Windows compara cu Cosul suma din toata comanda: peste ea ar sterge de tot si fisierele mici. Impartim in transe.
        let (mut later, mut sum) = (vec![], 0u64);
        for p in v {
            if self.stopped() { return o }
            match cap.fits(&p, &self.live) { Err(w) => { why = why.or(Some(w)); nuke.push(p) } Ok(n) => { if sum > 0 && sum + n > cap.of(&p).0 { later.push(std::mem::take(&mut left)); sum = 0 } sum += n; left.push(p) } }
        }
        later.push(left);
        for mut left in later { while !left.is_empty() && !self.stopped() {
            let bits: Vec<Bit> = left.iter().cloned().map(Bit::Del).collect();
            let g = self.pass(&bits, f, true);
            o.back.extend(g.back);
            let full = |h: HRESULT| matches!(h.0 as u32, 0x8027_0035..=0x8027_003A);
            let (big, bad): (Vec<Bad>, Vec<Bad>) = g.bad.into_iter().partition(|b| full(b.hr));
            let new: Vec<PathBuf> = g.nuke.into_iter().chain(big.into_iter().map(|b| b.from)).collect();
            // la primul care nu incape in Cos motorul se opreste; restul mai primesc o trecere
            let skip: HashSet<String> = new.iter().map(|p| key(p)).chain(bad.iter().map(|b| key(&b.from))).collect();
            let rest: Vec<PathBuf> = if new.is_empty() { vec![] } else { left.iter().filter(|p| !skip.contains(&key(p)) && p.symlink_metadata().is_ok()).cloned().collect() };
            nuke.extend(new);
            if !rest.is_empty() { left = rest; continue }
            if bad.is_empty() && nuke.is_empty() { if let Some(h) = g.err.filter(|h| !gave_up(*h)) { o.fail = Some(plain(h)) } }
            match self.again("deleted", &bad) { Some(a) => { f = BIN | if a { ADMIN } else { 0 }; left = bad.into_iter().map(|b| b.from).collect() } None => break }
        } }
        if !nuke.is_empty() && !self.stopped() {
            let why = match why { Some(BIG) | None if nuke.len() > 1 => "They're too big for the Recycle Bin.", w => w.unwrap_or(BIG) };
            if self.sure(&nuke, Some(why)) { o.fail = o.fail.or(self.kill(nuke).fail) }
        }
        o
    }
    fn kill(&self, v: Vec<PathBuf>) -> Out {
        let (all, mut f, mut o) = (v, QUIET | FOF_NOCONFIRMATION.0, Out::default());
        let mut left = all.clone();
        while !left.is_empty() && !self.stopped() {
            let bits: Vec<Bit> = left.into_iter().map(Bit::Del).collect();
            let g = self.pass(&bits, f, false);
            if g.bad.is_empty() { if let Some(h) = g.err.filter(|h| !gave_up(*h)) { o.fail = Some(plain(h)) } }
            match self.again("deleted", &g.bad) { Some(a) => { if a { f |= ADMIN } left = g.bad.into_iter().map(|b| b.from).collect() } None => break }
        }
        bin::tidy(all.iter());
        o
    }
    /// Din Cos, fiecare la locul lui. Folderul in care era se face la loc, daca intre timp a disparut.
    fn restore(&self, v: Vec<PathBuf>, ask: bool) -> Out {
        let v: Vec<(PathBuf, PathBuf)> = v.into_iter().filter_map(|p| { let d = up(&bin::was(&p)?); Some((p, d)) }).collect();
        let Some((one, to)) = v.first().cloned() else { return Out::default() };
        let place = v.iter().all(|x| same(&x.1, &to)).then(|| { let p = bin::place(&to); if p.chars().count() > 34 { to.file_name().map_or(p, |n| n.to_string_lossy().into()) } else { p } });
        if ask && self.ask(Quiz::Back { face: (v.len() == 1).then(|| Face::of(&one)), n: v.len(), to: place.clone() }).pick != Pick::Over { return Out::default() }
        let what = if v.len() == 1 { format!("“{}” is", name(&one)) } else { format!("{} are", super::view::many(v.len())) };
        let all = v.len();
        let made: Vec<PathBuf> = v.iter().map(|x| x.1.clone()).filter(|d| !d.exists() && std::fs::create_dir_all(d).is_ok()).collect();
        let left = |v: &[PathBuf]| v.iter().filter(|p| p.symlink_metadata().is_ok()).count();
        let from: Vec<PathBuf> = v.iter().map(|x| x.0.clone()).collect();
        let mut o = self.carry(v, "restored");
        // un folder facut degeaba nu ramane
        for d in made { let _ = std::fs::remove_dir(d); }
        // doar cand chiar au ajuns toate
        if left(&from) == 0 && o.fail.is_none() && !o.back.is_empty() { o.say = Some(match place { Some(d) => format!("{what} back in {d}"), None if all > 1 => format!("{what} back where they were"), None => format!("{what} back") }) }
        o
    }
    /// Fiecare cu folderul in care ajunge. `verb`: „copied”, „moved” sau „restored”.
    fn carry(&self, v: Vec<(PathBuf, PathBuf)>, verb: &'static str) -> Out {
        let mv = verb != "copied";
        let Some(to) = v.first().map(|x| x.1.clone()) else { return Out::default() };
        let mut p = Plan { mv, ..Default::default() };
        for (f, d) in &v { p.add(f, d, &self.live); if self.stopped() { return Out::default() } }
        // ce se suprapune
        let n = p.clash.len();
        let room = verb == "restored" || space(&to).is_none_or(|free| free > p.steps.iter().map(|s| &s.from).chain(p.clash.iter().map(|c| &c.0)).filter_map(|f| f.symlink_metadata().ok()).filter(|m| m.is_file()).map(|m| m.len()).sum::<u64>());
        let (mut cap, mut sum) = (Cap::default(), 0u64);
        let mut every: Option<(Pick, bool)> = None;
        for (i, (from, at)) in std::mem::take(&mut p.clash).into_iter().enumerate() {
            let twins = from.is_file() && at.is_file();
            // vechiul fisier are loc in Cos? „La fel pentru toate” nu trece si peste cele care s-ar pierde
            let old = if twins && room { cap.fits(&at, &self.live).ok().filter(|n| sum + n <= cap.of(&at).0) } else { None };
            let bin = old.is_some();
            let pick = match every { Some((k, b)) if k != Pick::Over || twins && (bin || !b) => k, _ => {
                let r = self.ask(Quiz::Clash { new: Face::of(&from), old: Face::of(&at), at: name(&up(&at)), i, n, twins, bin });
                if r.all { every = Some((r.pick, bin)) }
                r.pick
            } };
            match pick {
                Pick::Stop => return Out::default(),
                Pick::Skip => {}
                Pick::Both => { let s = free(&up(&at), &name(&at), false, &p.taken); p.take(from, up(&at), Some(s)) }
                Pick::Over => { sum += old.unwrap_or(0); p.steps.push(Step { name: bin::inside(&from).then(|| name(&at)), from, to: up(&at), over: Some(at), bin }) }
            }
        }
        let mut o = Out::default();
        let (mut steps, mut admin) = (std::mem::take(&mut p.steps), false);
        loop {
            let bad = self.round(&steps, mv, admin, &mut o);
            match self.again(verb, &bad) {
                Some(a) => { admin = a; steps = bad.into_iter().map(|b| { let old = steps.iter().find(|s| same(&s.from, &b.from)).cloned(); if mv { p.shells.extend(b.from.ancestors().skip(1).take_while(|a| v.iter().any(|t| a.starts_with(&t.0))).map(PathBuf::from)) } old.unwrap_or(Step { to: b.to.unwrap_or_else(|| to.clone()), from: b.from, name: None, over: None, bin: false }) }).collect() }
                None => break,
            }
        }
        // folderele unite raman goale in urma; cele in care ai sarit ceva raman
        if mv && !self.stopped() { for d in &p.shells { if std::fs::remove_dir(d).is_ok() { o.back.push(Back::Dir(d.clone())) } } }
        o.made.extend(p.tops);
        if v.iter().any(|x| bin::inside(&x.0)) {
            // inapoi inseamna din nou in Cos, nu sub numele pe care il avea acolo
            o.back = o.back.into_iter().filter_map(|b| match b { Back::Put(new, d, _) if bin::holds(&d) => Some(Back::Drop(new)), Back::Dir(d) if bin::holds(&d) => None, b => Some(b) }).collect();
            bin::tidy(v.iter().map(|x| &x.0));
        }
        o
    }
    /// O incercare: intai fisierele vechi merg in Cos, apoi vin cele noi. Ce n-a mai ajuns la loc se pune inapoi.
    fn round(&self, v: &[Step], mv: bool, admin: bool, o: &mut Out) -> Vec<Bad> {
        let mut bad = vec![];
        let extra = if admin { ADMIN } else { 0 };
        let olds: Vec<Bit> = v.iter().filter(|s| s.bin).filter_map(|s| s.over.clone()).filter(|p| p.exists()).map(Bit::Del).collect();
        self.live.mute.store(true, Relaxed);
        let g = self.pass(&olds, BIN | extra, true);
        self.live.mute.store(false, Relaxed);
        let mut binned = g.back;
        for b in g.bad { if let Some(s) = v.iter().find(|s| s.over.as_ref().is_some_and(|p| same(p, &b.from))) { bad.push(Bad { from: s.from.clone(), to: Some(s.to.clone()), hr: if denied(b.hr) { b.hr } else { HRESULT(0x8027_0028u32 as i32) } }) } }
        let stuck: HashSet<String> = bad.iter().map(|b| key(&b.from)).collect();
        let bit = |s: &Step| if mv { Bit::Move(s.from.clone(), s.to.clone(), s.name.clone()) } else { Bit::Copy(s.from.clone(), s.to.clone(), s.name.clone()) };
        // ce nu incape in Cos se scrie direct deasupra, ca in Windows, si nu se mai poate da inapoi
        let (over, plain_ones): (Vec<&Step>, Vec<&Step>) = v.iter().filter(|s| !stuck.contains(&key(&s.from))).partition(|s| s.over.as_ref().is_some_and(|p| p.exists()));
        let base = QUIET | FOF_ALLOWUNDO.0 | extra;
        let a = self.pass(&plain_ones.into_iter().map(bit).collect::<Vec<_>>(), base, false);
        let b = self.pass(&over.iter().map(|s| bit(s)).collect::<Vec<_>>(), base | FOF_NOCONFIRMATION.0, false);
        // vechiul fisier se intoarce daca cel nou n-a mai venit
        let lost: Vec<Back> = binned.iter().filter(|b| matches!(b, Back::Put(_, d, n) if !d.join(n).exists())).cloned().collect();
        if !lost.is_empty() {
            binned.retain(|b| !matches!(b, Back::Put(_, d, n) if !d.join(n).exists()));
            let quiet = Run { own: self.own, live: Arc::new(Live::new(&Do::Undo(vec![]))) };
            quiet.undo(lost);
        }
        if let Some(h) = a.err.or(b.err).filter(|h| a.bad.is_empty() && b.bad.is_empty() && !gave_up(*h)) { o.fail = Some(plain(h)) }
        o.back.extend(binned);
        o.made.extend(a.made); o.back.extend(a.back); o.made.extend(b.made);
        bad.extend(a.bad); bad.extend(b.bad);
        bad
    }
    fn undo(&self, v: Vec<Back>) -> Out {
        for b in v.iter().rev() { if let Back::Dir(p) = b { let _ = std::fs::create_dir(p); } }
        let gone: HashSet<String> = v.iter().filter_map(|b| match b { Back::Drop(p) | Back::Put(p, ..) => Some(key(p)), _ => None }).collect();
        let mut taken = HashSet::new();
        let mut made = vec![];
        let drops: Vec<PathBuf> = v.iter().rev().filter_map(|b| if let Back::Drop(p) = b { Some(p.clone()) } else { None }).collect();
        if !drops.is_empty() { let o = self.trash(drops); if o.fail.is_some() || self.stopped() { return Out { fail: o.fail, ..Default::default() } } }
        let mut names = vec![];
        let bits: Vec<Bit> = v.iter().rev().filter_map(|b| match b {
            Back::Drop(_) => None,
            Back::Put(from, d, n) => {
                // intre timp a aparut altceva cu numele asta: nu calcam peste el
                let at = d.join(n);
                let n = if at.symlink_metadata().is_ok() && !gone.contains(&key(&at)) { free(d, n, false, &taken) } else { n.clone() };
                taken.insert(key(&d.join(&n)));
                made.push(d.join(&n));
                if up(from) == *d { names.push((from.clone(), n)); None } else { Some(Bit::Move(from.clone(), d.clone(), Some(n))) }
            }
            Back::Dir(_) => None,
        }).collect();
        let mut g = self.pass(&bits, QUIET | FOF_NOCONFIRMATION.0, false);
        let k = self.rename(names, QUIET | FOF_NOCONFIRMATION.0);
        g.bad.extend(k.bad); g.err = g.err.or(k.err);
        let fail = g.bad.first().map(|b| format!("Couldn't undo “{}”. {}", name(&b.from), why(b))).or_else(|| g.err.filter(|h| !gave_up(*h)).map(plain));
        bin::tidy(v.iter().filter_map(|b| if let Back::Put(from, ..) = b { Some(from) } else { None }));
        // ce s-a intors la locul lui ramane ales
        Out { made: made.into_iter().filter(|p| p.exists()).collect(), back: vec![], fail, undo: true, say: None }
    }
}
pub fn start(own: HWND, d: Do) {
    let own = own.0 as isize;
    load::shell(move || {
        let live = Arc::new(Live::new(&d));
        post(Msg::Job(live.clone()));
        let o = Run { own, live: live.clone() }.go(d);
        live.end.store(true, SeqCst);
        post(Msg::Done(o))
    });
}

// ---------- planul ----------
#[derive(Clone)]
struct Step { from: PathBuf, to: PathBuf, name: Option<String>, over: Option<PathBuf>, /** vechiul merge intai in Cos */ bin: bool }
/// `clash`: (ce vine, ce e deja acolo). `shells`: folderele unite, cele din adanc intai.
#[derive(Default)]
struct Plan { mv: bool, steps: Vec<Step>, clash: Vec<(PathBuf, PathBuf)>, shells: Vec<PathBuf>, tops: Vec<PathBuf>, taken: HashSet<String> }
impl Plan {
    fn take(&mut self, from: PathBuf, to: PathBuf, name: Option<String>) {
        self.taken.insert(key(&to.join(name.clone().unwrap_or_else(|| self::name(&from)))));
        self.steps.push(Step { from, to, name, over: None, bin: false })
    }
    fn add(&mut self, f: &Path, to: &Path, live: &Live) {
        if live.stop.load(SeqCst) { return }
        let n = name(f);
        let at = to.join(&n);
        // copie langa original
        if f.parent().is_some_and(|q| same(q, to)) { if !self.mv { let s = free(to, &n, true, &self.taken); self.take(f.into(), to.into(), Some(s)) } return }
        // doua fisiere cu acelasi nume, aduse din foldere diferite
        if self.taken.contains(&key(&at)) { let s = free(to, &n, false, &self.taken); return self.take(f.into(), to.into(), Some(s)) }
        let Ok(old) = at.symlink_metadata() else { return self.take(f.into(), to.into(), bin::inside(f).then_some(n)) };
        if old.is_dir() && f.symlink_metadata().is_ok_and(|m| m.is_dir()) {
            if let Ok(d) = std::fs::read_dir(f) {
                for c in d.flatten() { self.add(&c.path(), &at, live) }
                if self.mv { self.shells.push(f.into()) }
                self.tops.push(at);
                return;
            }
            return self.take(f.into(), to.into(), bin::inside(f).then_some(n));
        }
        self.taken.insert(key(&at));
        self.clash.push((f.into(), at))
    }
}
fn disk_of(p: &Path) -> String { p.components().next().map(|c| c.as_os_str().to_string_lossy().to_lowercase()).unwrap_or_default() }
const GONE: &str = "They'll be gone from the Recycle Bin.";
const BIG: &str = "It's too big for the Recycle Bin.";
/// Cat incape in Cosul fiecarui disc. Ce nu incape, Windows sterge de tot fara sa spuna, asa ca aflam noi dinainte.
#[derive(Default)]
struct Cap(Vec<(String, (u64, &'static str))>);
impl Cap {
    /// (octeti, de ce nu merge daca nu merge)
    fn of(&mut self, p: &Path) -> (u64, &'static str) {
        let d = disk_of(p);
        if let Some(x) = self.0.iter().find(|x| x.0 == d) { return x.1 }
        let v = unsafe { room(p) };
        self.0.push((d, v));
        v
    }
    fn fits(&mut self, p: &Path, live: &Live) -> std::result::Result<u64, &'static str> {
        let (max, why) = self.of(p);
        if max == 0 { return Err(why) }
        weigh(p, max, live).ok_or(why)
    }
}
unsafe fn room(p: &Path) -> (u64, &'static str) {
    // in probe, un Cos mic de tot, ca sa nu-l atingem pe al omului
    #[cfg(feature = "probe")]
    if let Some(n) = std::env::var("ABUR_COS").ok().and_then(|v| v.parse().ok()) { return (n, BIG) }
    const NONE: (u64, &str) = (0, "This drive has no Recycle Bin.");
    const OFF: (u64, &str) = (0, "The Recycle Bin is turned off for this drive.");
    let (w, mut root, mut vol) = (sys::wide(&p.to_string_lossy()), [0u16; 300], [0u16; 64]);
    // discurile din retea si stick-urile nu au Cos
    if GetVolumePathNameW(PCWSTR(w.as_ptr()), &mut root).is_err() || GetDriveTypeW(PCWSTR(root.as_ptr())) != 3 { return NONE }
    let num = |hive, path: &str, name: &str| { let (k, n, mut v, mut z) = (sys::wide(path), sys::wide(name), 0u32, 4u32); RegGetValueW(hive, PCWSTR(k.as_ptr()), PCWSTR(n.as_ptr()), RRF_RT_REG_DWORD, None, Some(&mut v as *mut _ as _), Some(&mut z)).is_ok().then_some(v) };
    for hive in [HKEY_CURRENT_USER, HKEY_LOCAL_MACHINE] { if num(hive, "Software\\Microsoft\\Windows\\CurrentVersion\\Policies\\Explorer", "NoRecycleFiles").is_some_and(|v| v != 0) { return OFF } }
    let _ = GetVolumeNameForVolumeMountPointW(PCWSTR(root.as_ptr()), &mut vol);
    let vol = String::from_utf16_lossy(&vol);
    let key = format!("Software\\Microsoft\\Windows\\CurrentVersion\\Explorer\\BitBucket\\Volume\\{}", vol.find('{').and_then(|a| vol.find('}').map(|b| &vol[a..=b])).unwrap_or("?"));
    if num(HKEY_CURRENT_USER, &key, "NukeOnDelete").is_some_and(|v| v != 0) { return OFF }
    let mut all = 0u64;
    let max = num(HKEY_CURRENT_USER, &key, "MaxCapacity").map(|m| (m as u64) << 20).unwrap_or_else(|| { let _ = GetDiskFreeSpaceExW(PCWSTR(root.as_ptr()), None, Some(&mut all), None); all / 20 });
    // putin sub limita: mai bine o intrebare in plus decat un fisier pierdut
    (max / 100 * 98, BIG)
}
/// Cat ocupa, cu tot ce e inauntru; `None` daca trece de `max`.
fn weigh(p: &Path, max: u64, live: &Live) -> Option<u64> {
    let m = p.symlink_metadata().ok();
    let (mut sum, mut go) = (m.as_ref().map_or(0, |m| if m.is_dir() { 0 } else { m.len() }), vec![]);
    if m.is_some_and(|m| m.is_dir() && !m.is_symlink()) { go.push(p.to_path_buf()) }
    while let Some(d) = go.pop() {
        if live.stop.load(SeqCst) { return Some(sum) }
        for e in std::fs::read_dir(d).into_iter().flatten().flatten() {
            let Ok(m) = e.metadata() else { continue };
            if m.is_dir() { if !m.is_symlink() { go.push(e.path()) } } else { sum += m.len() }
        }
        if sum > max { return None }
    }
    (sum <= max).then_some(sum)
}
fn space(p: &Path) -> Option<u64> { let (w, mut n) = (sys::wide(&p.to_string_lossy()), 0u64); unsafe { GetDiskFreeSpaceExW(PCWSTR(w.as_ptr()), Some(&mut n), None, None).ok()?; } Some(n) }

// ---------- de ce n-a mers, pe intelesul omului ----------
fn denied(h: HRESULT) -> bool { matches!(h.0 as u32, 0x8027_0002 | 0x8027_0021 | 0x8027_0022 | 0x8007_0005) }
fn plain(h: HRESULT) -> String { format!("Didn't work: {}", h.message().trim().trim_end_matches('.')) }
fn why(b: &Bad) -> String {
    let at = b.to.as_ref().map(|t| t.join(name(&b.from)));
    let open = |p: Option<&Path>| match p.and_then(holder) { Some(s) => format!("It's open in {s}."), None if p.is_some_and(|p| p.is_dir()) => "Something inside is open in another program.".into(), None => "It's open in another program.".into() };
    match b.hr.0 as u32 {
        0x8027_0027 | 0x8007_0020 | 0x8007_0021 => open(Some(&b.from)),
        0x8027_0028 => open(at.as_deref().filter(|p| p.exists()).or(Some(&b.from))),
        h if denied(HRESULT(h as i32)) => match holder(&b.from) { Some(s) => format!("It's open in {s}."), None => "You need administrator permission for this.".into() },
        0x8027_0032 | 0x8027_0033 | 0x8027_000E | 0x8007_0070 => "There isn't enough space on the drive.".into(),
        0x8027_000D | 0x8007_00DF => "It's too big for this drive.".into(),
        0x8027_001D | 0x8027_001E | 0x8007_00CE | 0x8007_006F => "The path would be too long.".into(),
        0x8007_0002 | 0x8007_0003 if b.from.symlink_metadata().is_ok() => "The folder it should go to isn't there.".into(),
        0x8027_0023 | 0x8007_0002 | 0x8007_0003 => "It isn't there anymore.".into(),
        0x8027_0024 => "The folder isn't there anymore.".into(),
        0x8027_000F | 0x8027_0015 | 0x8007_0013 => "The drive is write-protected.".into(),
        0x8027_0025 | 0x8027_0026 | 0x8007_0015 | 0x8007_001F | 0x8007_0035 | 0x8007_0040 => "The drive stopped responding.".into(),
        _ => { let m = b.hr.message(); let m = m.trim().trim_end_matches('.'); if m.is_empty() { format!("Windows error {:08X}.", b.hr.0) } else { format!("{m}.") } }
    }
}
/// Ce program tine fisierul deschis. Biblioteca se incarca doar cand e nevoie de ea.
fn holder(p: &Path) -> Option<String> {
    #[repr(C)]
    struct App { pid: u32, born: FILETIME, name: [u16; 256], short: [u16; 64], kind: u32, state: u32, sess: u32, again: i32 }
    if !p.is_file() { return None }
    unsafe {
        let m = LoadLibraryW(w!("rstrtmgr.dll")).ok()?;
        let begin: unsafe extern "system" fn(*mut u32, u32, *mut u16) -> u32 = std::mem::transmute(GetProcAddress(m, s!("RmStartSession"))?);
        let add: unsafe extern "system" fn(u32, u32, *const PCWSTR, u32, *const u8, u32, *const PCWSTR) -> u32 = std::mem::transmute(GetProcAddress(m, s!("RmRegisterResources"))?);
        let list: unsafe extern "system" fn(u32, *mut u32, *mut u32, *mut App, *mut u32) -> u32 = std::mem::transmute(GetProcAddress(m, s!("RmGetList"))?);
        let end: unsafe extern "system" fn(u32) -> u32 = std::mem::transmute(GetProcAddress(m, s!("RmEndSession"))?);
        let (mut id, mut k) = (0u32, [0u16; 40]);
        if begin(&mut id, 0, k.as_mut_ptr()) != 0 { return None }
        let w = sys::wide(&p.to_string_lossy());
        let mut out = None;
        if add(id, 1, &PCWSTR(w.as_ptr()), 0, std::ptr::null(), 0, std::ptr::null()) == 0 {
            let (mut need, mut n, mut why) = (0u32, 4u32, 0u32);
            let mut v: [App; 4] = std::mem::zeroed();
            let r = list(id, &mut need, &mut n, v.as_mut_ptr(), &mut why);
            if (r == 0 || r == 234) && n > 0 { let s = String::from_utf16_lossy(&v[0].name); let s = s.trim_end_matches('\0').split('\0').next().unwrap_or("").trim().to_string(); if !s.is_empty() { out = Some(s) } }
        }
        end(id);
        out
    }
}
