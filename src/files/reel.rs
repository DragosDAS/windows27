//! Un clip se misca sub mouse, ca in Premiere: unde e mouse-ul pe latimea pozei, acolo e si clipul. Lucreaza un singur
//! fir, cu placa video daca se poate, si doar pentru ultimul loc cerut. Dupa cateva clipe de stat pe loc fisierul se
//! inchide, apoi firul si tot ce a incarcat; inainte de orice apasare se inchide pe loc, ca sa se poata muta sau sterge.
use super::*;
use std::ffi::c_void;
use std::mem::ManuallyDrop;
use std::sync::Condvar;
use std::time::{Duration, Instant};
use windows::Win32::Graphics::Direct3D::*;
use windows::Win32::Graphics::Direct3D11::*;
use windows::Win32::Graphics::Dxgi::IDXGIDevice3;
use windows::Win32::Media::MediaFoundation::*;
use windows::Win32::System::Com::StructuredStorage::PROPVARIANT;
use windows::Win32::System::Com::*;
use windows::Win32::System::LibraryLoader::*;

/// O clipa din clip; `at` si `len` in sutimi de nanosecunda. `size` e cea adevarata, asa cum se vede.
pub struct Shot { pub pic: Pix, pub at: i64, pub len: i64, pub size: (u32, u32) }
#[derive(Clone)]
struct Want { id: u32, path: PathBuf, px: (u32, u32), at: f32 }
struct Desk { want: Option<Want>, /** creste la fiecare cerere */ turn: u32, run: bool, open: bool }
static DESK: Mutex<Desk> = Mutex::new(Desk { want: None, turn: 0, run: false, open: false });
static BELL: Condvar = Condvar::new();
const SEC: i64 = 10_000_000;
/// cat ramane deschis fisierul cu mouse-ul pe loc si cat mai asteapta firul dupa aceea
const REST: Duration = Duration::from_secs(2);
const END: Duration = Duration::from_secs(5);

/// `at`: de la 0 la 1. Ce se cerea inainte nu mai conteaza.
pub fn aim(id: u32, path: &Path, px: (u32, u32), at: f32) {
    let mut d = DESK.lock().unwrap();
    d.want = Some(Want { id, path: path.into(), px, at });
    d.turn += 1;
    if !d.run { d.run = std::thread::Builder::new().stack_size(1 << 20).spawn(work).is_ok() }
    BELL.notify_all();
}
/// Fisierul se inchide. `wait`: ne intoarcem abia cand e liber (de obicei imediat).
pub fn off(wait: bool) {
    let mut d = DESK.lock().unwrap();
    if d.want.take().is_some() { d.turn += 1; BELL.notify_all() }
    let end = Instant::now() + Duration::from_millis(400);
    while wait && d.open { let Some(t) = end.checked_duration_since(Instant::now()) else { break }; d = BELL.wait_timeout(d, t).unwrap().0 }
}
fn work() {
    unsafe { let _ = CoInitializeEx(None, COINIT_MULTITHREADED); }
    let (mut mf, mut film, mut seen): (Option<Mf>, Option<Film>, u32) = (None, None, 0);
    loop {
        let w = {
            let mut d = DESK.lock().unwrap();
            let mut since = Instant::now();
            loop {
                // alt clip sau niciunul: cel vechi se inchide intai
                let keep = d.want.as_ref().is_some_and(|w| film.as_ref().is_none_or(|f| f.path == w.path && f.px == w.px)) && (film.is_none() || since.elapsed() < REST);
                if film.is_some() && !keep { drop(d); film = None; if let Some(m) = &mf { m.tidy() } d = DESK.lock().unwrap(); d.open = false; BELL.notify_all(); since = Instant::now(); continue }
                if d.turn != seen { seen = d.turn; since = Instant::now(); if let Some(w) = d.want.clone() { d.open = true; break w } continue }
                let left = if film.is_some() { REST } else { END }.saturating_sub(since.elapsed());
                if left.is_zero() && film.is_none() { d.run = false; drop(mf.take()); drop(d); unsafe { CoUninitialize() } return post(Msg::Reel(0, None)) }
                d = BELL.wait_timeout(d, left.max(Duration::from_millis(1))).unwrap().0;
            }
        };
        if mf.is_none() { mf = Mf::open() }
        let (Some(m), stale) = (&mf, || DESK.lock().unwrap().turn != seen) else { closed(); continue };
        if film.is_none() {
            #[cfg(feature = "probe")]
            let t = Instant::now();
            film = Film::open(m, &w.path, w.px).map_err(|e| { crate::log(&format!("clip {e}")); e }).ok();
            #[cfg(feature = "probe")]
            crate::log(&format!("clip deschis in {} ms: {}", t.elapsed().as_millis(), film.as_ref().map_or("nu".into(), |f| format!("{:?} pas {}, {} s, placa video {}", f.size, f.step, f.len / SEC, m.gpu.is_some()))));
        }
        let Some(f) = film.as_mut() else { closed(); continue };
        #[cfg(feature = "probe")]
        let t = Instant::now();
        let ok = f.show(w.at, &stale, &mut |s| post(Msg::Reel(w.id, Some(s)))).is_ok();
        #[cfg(feature = "probe")]
        crate::log(&format!("clip gata in {} ms la {:.3}: {:.3} s, bine={ok}", t.elapsed().as_millis(), w.at, f.now as f64 / SEC as f64));
        if !ok { film = None; closed() }
    }
}
/// Nu s-a putut deschide: nimeni n-are de ce sa astepte.
fn closed() { DESK.lock().unwrap().open = false; BELL.notify_all() }

// ---------- Media Foundation, incarcat doar cat trebuie ----------
type Url = unsafe extern "system" fn(PCWSTR, *mut c_void, *mut *mut c_void) -> HRESULT;
type Attr = unsafe extern "system" fn(*mut *mut c_void, u32) -> HRESULT;
type Out = unsafe extern "system" fn(*mut *mut c_void) -> HRESULT;
struct Mf { libs: [HMODULE; 2], stop: unsafe extern "system" fn() -> HRESULT, attr: Attr, kind: Out, url: Url, gpu: ManuallyDrop<Option<(IMFDXGIDeviceManager, ID3D11Device)>> }
impl Mf {
    /// Un clip mare lasa in urma sute de MB in placa video; ii dam inapoi imediat.
    fn tidy(&self) { if let Some((_, d)) = &*self.gpu { unsafe { if let Ok(c) = d.GetImmediateContext() { c.ClearState(); c.Flush() } if let Ok(x) = d.cast::<IDXGIDevice3>() { x.Trim() } } } }
    fn open() -> Option<Mf> {
        unsafe {
            let a = LoadLibraryExW(w!("mfplat.dll"), None, LOAD_LIBRARY_SEARCH_SYSTEM32).ok()?;
            let Ok(b) = LoadLibraryExW(w!("mfreadwrite.dll"), None, LOAD_LIBRARY_SEARCH_SYSTEM32) else { let _ = FreeLibrary(a); return None };
            macro_rules! f { ($l:expr, $n:literal) => { match GetProcAddress($l, s!($n)) { Some(p) => std::mem::transmute(p), None => { let _ = FreeLibrary(b); let _ = FreeLibrary(a); return None } } } }
            let start: unsafe extern "system" fn(u32, u32) -> HRESULT = f!(a, "MFStartup");
            let many: unsafe extern "system" fn(*mut u32, *mut *mut c_void) -> HRESULT = f!(a, "MFCreateDXGIDeviceManager");
            let mut m = Mf { libs: [a, b], stop: f!(a, "MFShutdown"), attr: f!(a, "MFCreateAttributes"), kind: f!(a, "MFCreateMediaType"), url: f!(b, "MFCreateSourceReaderFromURL"), gpu: ManuallyDrop::new(None) };
            // 1: fara retea
            if start(MF_VERSION, 1).is_err() { let _ = FreeLibrary(b); let _ = FreeLibrary(a); std::mem::forget(m); return None }
            *m.gpu = Self::gpu(many).ok();
            Some(m)
        }
    }
    /// Placa video desface clipurile mari mult mai repede; fara ea merge si asa.
    unsafe fn gpu(many: unsafe extern "system" fn(*mut u32, *mut *mut c_void) -> HRESULT) -> Result<(IMFDXGIDeviceManager, ID3D11Device)> {
        #[cfg(feature = "probe")]
        if std::env::var_os("ABUR_MOALE").is_some() { return Err(E_FAIL.into()) }
        let (mut dev, mut n, mut p) = (None, 0, std::ptr::null_mut());
        D3D11CreateDevice(None, D3D_DRIVER_TYPE_HARDWARE, HMODULE::default(), D3D11_CREATE_DEVICE_VIDEO_SUPPORT | D3D11_CREATE_DEVICE_BGRA_SUPPORT, None, D3D11_SDK_VERSION, Some(&mut dev), None, None)?;
        let dev = dev.ok_or(E_FAIL)?;
        let _ = dev.cast::<ID3D11Multithread>()?.SetMultithreadProtected(true);
        many(&mut n, &mut p).ok()?;
        let m = IMFDXGIDeviceManager::from_raw(p);
        m.ResetDevice(&dev, n)?;
        Ok((m, dev))
    }
}
impl Drop for Mf { fn drop(&mut self) { unsafe { ManuallyDrop::drop(&mut self.gpu); let _ = (self.stop)(); for l in self.libs { let _ = FreeLibrary(l); } } } }

struct Film { path: PathBuf, px: (u32, u32), r: IMFSourceReader, len: i64, size: (u32, u32), /** cat tine o imagine */ step: i64, /** cat de mare iese: acopera locul, ca miniatura, si ce trece se taie */ out: (u32, u32), /** ultima imagine desfacuta si cea aratata */ now: i64, seen: i64, /** cat am avut de mers de la ultima imagine intreaga; de atat in atat se poate sari */ gap: i64, /** cand s-a aratat ultima imagine */ told: Instant, end: bool }
const PIC: u32 = MF_SOURCE_READER_FIRST_VIDEO_STREAM.0 as u32;
fn pair(v: u64) -> (u32, u32) { ((v >> 32) as u32, v as u32) }
impl Film {
    fn open(m: &Mf, path: &Path, px: (u32, u32)) -> Result<Film> {
        unsafe {
            let mut p = std::ptr::null_mut();
            (m.attr)(&mut p, 4).ok()?;
            let a = IMFAttributes::from_raw(p);
            a.SetUINT32(&MF_SOURCE_READER_ENABLE_ADVANCED_VIDEO_PROCESSING, 1)?;
            a.SetUINT32(&MF_READWRITE_ENABLE_HARDWARE_TRANSFORMS, 1)?;
            if let Some((g, _)) = &*m.gpu { a.SetUnknown(&MF_SOURCE_READER_D3D_MANAGER, g)? }
            let (u, mut p) = (sys::wide(&path.to_string_lossy()), std::ptr::null_mut());
            (m.url)(PCWSTR(u.as_ptr()), a.as_raw(), &mut p).ok()?;
            let r = IMFSourceReader::from_raw(p);
            r.SetStreamSelection(MF_SOURCE_READER_ALL_STREAMS.0 as u32, false)?;
            r.SetStreamSelection(PIC, true)?;
            let len = r.GetPresentationAttribute(MF_SOURCE_READER_MEDIASOURCE.0 as u32, &MF_PD_DURATION).ok().and_then(|v| u64::try_from(&v).ok()).unwrap_or(0) as i64;
            if len < SEC / 5 { return Err(E_FAIL.into()) }
            let t = r.GetNativeMediaType(PIC, 0)?;
            let (w, h) = pair(t.GetUINT64(&MF_MT_FRAME_SIZE)?);
            let (x, y) = t.GetUINT64(&MF_MT_PIXEL_ASPECT_RATIO).map(pair).ok().filter(|p| p.0 > 0 && p.1 > 0).unwrap_or((1, 1));
            let (n, d) = t.GetUINT64(&MF_MT_FRAME_RATE).map(pair).unwrap_or((0, 1));
            let wide = (w as u64 * x as u64 / y as u64) as u32;
            // un clip filmat cu telefonul in picioare iese deja rotit, numai sa-i cerem forma buna
            let size = if t.GetUINT32(&MF_MT_VIDEO_ROTATION).unwrap_or(0) % 180 == 90 { (h, wide) } else { (wide, h) };
            if size.0 == 0 || size.1 == 0 { return Err(E_FAIL.into()) }
            let k = (px.0 as f32 / size.0 as f32).max(px.1 as f32 / size.1 as f32);
            let out = ((size.0 as f32 * k).round().max(px.0 as f32) as u32, (size.1 as f32 * k).round().max(px.1 as f32) as u32);
            let mut f = Film { path: path.into(), px, r, len, size, step: (SEC as f32 / (n as f32 / d.max(1) as f32).clamp(5., 240.)) as i64, out, now: -1, seen: -1, gap: SEC, told: Instant::now(), end: false };
            // unele imagini cer laturi pare
            if f.shape(m, out).is_err() { f.out = ((out.0 + 1) & !1, (out.1 + 1) & !1); f.shape(m, f.out)? }
            Ok(f)
        }
    }
    fn shape(&self, m: &Mf, out: (u32, u32)) -> Result<()> {
        unsafe {
            let mut p = std::ptr::null_mut();
            (m.kind)(&mut p).ok()?;
            let t = IMFMediaType::from_raw(p);
            t.SetGUID(&MF_MT_MAJOR_TYPE, &MFMediaType_Video)?;
            t.SetGUID(&MF_MT_SUBTYPE, &MFVideoFormat_RGB32)?;
            t.SetUINT64(&MF_MT_FRAME_SIZE, (out.0 as u64) << 32 | out.1 as u64)?;
            t.SetUINT64(&MF_MT_PIXEL_ASPECT_RATIO, 1 << 32 | 1)?;
            t.SetUINT32(&MF_MT_INTERLACE_MODE, MFVideoInterlace_Progressive.0 as u32)?;
            self.r.SetCurrentMediaType(PIC, None, &t)
        }
    }
    /// Merge pana la locul cerut; pe drum arata ce are, ca sa se miste si intr-un clip greu. `stale`: se cere deja altceva.
    fn show(&mut self, at: f32, stale: &dyn Fn() -> bool, tell: &mut dyn FnMut(Shot)) -> Result<()> {
        unsafe {
            let goal = ((self.len as f64 * at.clamp(0., 1.) as f64) as i64).min(self.len - SEC / 10).max(0);
            let step = self.step;
            // putin inainte se ajunge mai repede mergand decat sarind: saltul ne-ar duce tot in urma
            let near = self.now >= 0 && !self.end && goal >= self.now && goal - self.now < self.gap;
            if near && goal - self.now < step && self.seen == self.now { return Ok(()) }
            if !near { self.end = false; self.r.SetCurrentPosition(&GUID::zeroed(), &PROPVARIANT::from(goal))? }
            // cand mergi inapoi, drumul trece prin imagini de dinaintea locului cerut; aratate des, ar parea ca tremura
            let (wait, mut fresh) = (Duration::from_millis(if near && self.seen <= goal { 45 } else if self.seen < 0 { 100 } else { 500 }), !near);
            let mut last: Option<IMFSample> = None;
            loop {
                let (mut flags, mut time, mut s) = (0u32, 0i64, None);
                self.r.ReadSample(PIC, 0, None, Some(&mut flags), Some(&mut time), Some(&mut s))?;
                if flags & MF_SOURCE_READERF_ERROR.0 as u32 != 0 { return Err(E_FAIL.into()) }
                let end = flags & MF_SOURCE_READERF_ENDOFSTREAM.0 as u32 != 0;
                if s.is_some() {
                    last = s; self.now = time;
                    if fresh { fresh = false; self.gap = self.gap.max(goal - time).min(SEC * 20) }
                }
                let there = end || self.now + step > goal && last.is_some();
                let next = stale();
                // pe drum numai ce e mai aproape decat ce se vede deja, ca sa nu sara inapoi
                let closer = self.seen < 0 || (self.now - goal).abs() < (self.seen - goal).abs();
                if let Some(s) = last.as_ref().filter(|_| there || closer && self.told.elapsed() > wait) { tell(Shot { pic: self.pic(s)?, at: self.now, len: self.len, size: self.size }); self.seen = self.now; self.told = Instant::now(); last = None }
                self.end = end;
                if there || next { return Ok(()) }
            }
        }
    }
    unsafe fn pic(&self, s: &IMFSample) -> Result<Pix> {
        let (w, h) = (self.out.0 as usize, self.out.1 as usize);
        let b = if s.GetBufferCount()? == 1 { s.GetBufferByIndex(0)? } else { s.ConvertToContiguousBuffer()? };
        let mut px = vec![0u8; w * h * 4];
        let mut copy = |p: *const u8, pitch: isize| for y in 0..h { std::ptr::copy_nonoverlapping(p.offset(y as isize * pitch), px[y * w * 4..].as_mut_ptr(), w * 4) };
        if let Ok(d) = b.cast::<IMF2DBuffer>() {
            let (mut p, mut n) = (std::ptr::null_mut(), 0);
            d.Lock2D(&mut p, &mut n)?;
            copy(p, n as isize);
            d.Unlock2D()?;
        } else {
            let (mut p, mut n) = (std::ptr::null_mut(), 0);
            b.Lock(&mut p, None, Some(&mut n))?;
            if n as usize >= w * h * 4 { copy(p, w as isize * 4) }
            b.Unlock()?;
        }
        for a in px.iter_mut().skip(3).step_by(4) { *a = 255 }
        Ok(middle(Pix { w: w as u32, h: h as u32, data: px }, self.px))
    }
}
/// Mijlocul pozei, de marimea ceruta.
fn middle(p: Pix, z: (u32, u32)) -> Pix {
    let (w, h) = (z.0.min(p.w), z.1.min(p.h));
    if (w, h) == (p.w, p.h) { return p }
    let (x, y) = (((p.w - w) / 2) as usize, ((p.h - h) / 2) as usize);
    let data = (0..h as usize).flat_map(|n| p.data[((y + n) * p.w as usize + x) * 4..][..w as usize * 4].iter().copied()).collect();
    Pix { w, h, data }
}

// ---------- in fereastra ----------
/// Clipul de sub mouse. Bucata lui sta deasupra randului, deci randul nu se redeseneaza.
#[derive(Default)]
pub struct Reel { id: u32, path: PathBuf, /** locul miniaturii din lista, unde e poza in el si cat de mare in pixeli */ base: R, at: R, px: (u32, u32), to: f32, run: bool, tile: Option<Tile>, /** cele care se sting */ gone: Vec<Tile>, #[cfg(feature = "probe")] shot: Option<Shot> }
const FADE: i64 = 130;
impl Files {
    /// Clipul de sub mouse si locul pozei lui.
    fn reel_under(&self) -> Option<(PathBuf, R, R)> {
        if !crate::opts::on(crate::opts::S::Scrub) || !self.inside || self.press.is_some() || self.peek.is_some() || self.dlg.is_some() || self.busy > 0 || self.bin() { return None }
        let i = self.hot?;
        let (e, n, l) = (self.ents.get(i)?, self.line_of(i)?, self.lay());
        if e.dir || self.lines[n].kind != Kind::Cell || !load::is_video(&load::ext(&e.name)) || e.away() || load::cloud(&e.path) { return None }
        let q = self.thumbs.get(&e.path)?.pic.as_ref()?;
        let c = self.cell(n, i);
        let b = r(c.x, c.y, c.w, c.h - view::LABEL);
        let o = b.hold(q.w as f32, q.h as f32);
        o.has((self.at.0 - l.x, self.at.1 - l.top + self.y)).then(|| (e.path.clone(), b, o))
    }
    /// Dupa orice miscare a mouse-ului sau a listei.
    pub fn reel_aim(&mut self) {
        let Some((path, b, o)) = self.reel_under() else { return self.reel_off(false) };
        let (l, s) = (self.lay(), self.gl.s);
        let to = ((self.at.0 - l.x - o.x) / o.w.max(1.)).clamp(0., 1.);
        if self.reel.path != path || self.reel.at != o {
            self.reel_off(false);
            self.reel.id = self.reel.id.wrapping_add(1).max(1);
            self.reel.path = path; self.reel.base = b; self.reel.at = o; self.reel.px = ((o.w * s).round().max(2.) as u32, (o.h * s).round().max(2.) as u32);
            // cine doar trece peste poze nu porneste nimic
            unsafe { SetTimer(Some(self.h), T_REEL, 140, None); }
        } else if to == self.reel.to { return }
        self.reel.to = to;
        if self.reel.run { aim(self.reel.id, &self.reel.path, self.reel.px, to) }
    }
    pub fn reel_tick(&mut self) {
        unsafe { let _ = KillTimer(Some(self.h), T_REEL); }
        if let Ok(k) = self.flow.Children() { for t in self.reel.gone.drain(..) { let _ = k.Remove(&t.vis); } }
        if self.reel.path.as_os_str().is_empty() || self.reel.run { return }
        self.reel.run = true;
        aim(self.reel.id, &self.reel.path, self.reel.px, self.reel.to);
    }
    /// `free`: fisierul trebuie sa fie liber cand ne intoarcem.
    pub fn reel_off(&mut self, free: bool) {
        if self.reel.run { off(free) }
        if self.reel.path.as_os_str().is_empty() { return }
        self.reel.path = PathBuf::new();
        self.reel.run = false;
        unsafe { let _ = KillTimer(Some(self.h), T_REEL); }
        let Some(t) = self.reel.tile.take() else { if !self.reel.gone.is_empty() { unsafe { SetTimer(Some(self.h), T_REEL, FADE as u32 + 40, None); } } return };
        let _ = self.reel_fade(&t, false);
        self.reel.gone.push(t);
        unsafe { SetTimer(Some(self.h), T_REEL, FADE as u32 + 40, None); }
    }
    fn reel_fade(&self, t: &Tile, on: bool) -> Result<()> {
        let a = self.g.comp.CreateScalarKeyFrameAnimation()?;
        if on { a.InsertKeyFrame(0., 0.)? }
        a.InsertKeyFrame(1., on as u8 as f32)?;
        a.SetDuration(secs(FADE))?;
        t.vis.StartAnimation(h!("Opacity"), &a)
    }
    pub fn reel_show(&mut self, id: u32, s: Option<Shot>) {
        // firul s-a oprit: memoria lui se da inapoi
        let Some(s) = s else { unsafe { SetTimer(Some(self.h), T_TIDY, 1500, None); } return };
        if id != self.reel.id || !self.reel.run { return }
        let b = self.reel.base;
        #[cfg(feature = "probe")]
        crate::log(&format!("CLIP {} la {:.2} din {:.2} s, cerut {:.3}, {}x{} {:?}", self.reel.path.file_name().map(|n| n.to_string_lossy().into_owned()).unwrap_or_default(), s.at as f64 / SEC as f64, s.len as f64 / SEC as f64, self.reel.to, s.pic.w, s.pic.h, s.size));
        let new = self.reel.tile.is_none();
        if new {
            let Ok(t) = Tile::new(&self.g, b.w, b.h, self.gl.s) else { return };
            t.at(b.x + OUT, b.y);
            let _ = t.vis.SetOpacity(0.);
            if self.flow.Children().and_then(|k| k.InsertBelow(&t.vis, &self.over)).is_err() { return }
            self.reel.tile = Some(t);
        }
        let Some(t) = &self.reel.tile else { return };
        t.draw(&self.g, 0., 0., |c| self.v_shot(c, &s));
        if new { let _ = self.reel_fade(t, true); }
        #[cfg(feature = "probe")]
        { self.reel.shot = Some(s); }
    }
    #[cfg(feature = "probe")]
    pub fn reel_photo(&self, c: &Ctx, go: &dyn Fn(f32, f32)) {
        let (Some(s), true, l) = (&self.reel.shot, self.reel.tile.is_some(), self.lay()) else { return };
        go(l.x + self.reel.base.x, l.top - self.y + self.reel.base.y);
        self.v_shot(c, s);
    }
    #[cfg(feature = "probe")]
    pub fn reel_state(&self) -> String { let d = DESK.lock().unwrap(); format!("REEL cere={} arata={} deschis={} fir={} {}", self.reel.run, self.reel.tile.is_some(), d.open, d.run, self.reel.path.display()) }
    fn v_shot(&self, c: &Ctx, s: &Shot) {
        let w = |a| rgb(0xffffff, a);
        let (p, o) = (self.reel.base, self.reel.at);
        let a = r(o.x - p.x, o.y - p.y, o.w, o.h);
        // aceeasi rotunjire ca poza de dedesubt
        let all = o.w > p.w - 1. && o.h > p.h - 1.;
        let d = if all { 14. } else { 8. };
        c.cover(&s.pic, a, d, 1.);
        // langa o poza ingusta eticheta veche se vede, deci a noastra o acopera de tot
        let pill = |t: &str, right: bool, y: f32| {
            let tw = self.g.measure(t, 11.5, 600) + 14.;
            let q = r(if right { p.w - 8. - tw } else { 8. }, y, tw, 19.);
            c.fill(q, 7., if all { rgb(0x08090f, 0.68) } else { rgb(0x12141c, 1.) });
            c.text(t, r(q.x, q.y - 0.5, q.w, q.h), 11.5, 600, w(0.95), Al::C);
        };
        pill(&format!("{} × {}", s.size.0, s.size.1), false, 8.);
        pill(&format!("{} / {}", load::mmss((s.at / SEC) as u64), load::mmss((s.len / SEC) as u64)), true, p.h - 27.);
        // pana unde s-a ajuns
        let b = r(a.x + 11., a.y + a.h - 5.5, a.w - 22., 2.5);
        c.fill(b, 1.25, rgb(0x08090f, 0.45)); c.fill(b, 1.25, w(0.3));
        c.fill(r(b.x, b.y, (b.w * s.at as f32 / s.len.max(1) as f32).max(2.5), b.h), 1.25, acc());
        c.line(a.inset(0.5), d - 0.5, 1., w(0.2));
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    #[test] fn only_the_middle_is_kept() {
        let p = Pix { w: 3, h: 3, data: (0..9u8).flat_map(|i| [i, i, i, 255]).collect() };
        let see = |p: Pix| (p.w, p.h, p.data.chunks(4).map(|c| c[0]).collect::<Vec<_>>());
        assert_eq!(see(middle(p.clone(), (1, 3))), (1, 3, vec![1, 4, 7]));
        assert_eq!(see(middle(p.clone(), (3, 1))), (3, 1, vec![3, 4, 5]));
        assert_eq!(see(middle(p.clone(), (9, 9))), see(p));
    }
}
