//! Ferestre de sticla: Windows.UI.Composition face blur-ul (in DWM), noi desenam doar
//! continutul, cu Direct2D pe WARP, ca sa nu incarcam driverul video in proces.
use std::cell::{Cell, RefCell};
use std::collections::HashMap;
use windows::core::*;
use windows::Foundation::Size;
use windows::Graphics::DirectX::{DirectXAlphaMode, DirectXPixelFormat};
use windows::System::DispatcherQueueController;
use windows::Win32::Foundation::*;
use windows::Win32::Graphics::Direct2D::Common::*;
use windows::Win32::Graphics::Direct2D::*;
use windows::Win32::Graphics::Direct3D::*;
use windows::Win32::Graphics::Direct3D11::*;
use windows::Win32::Graphics::DirectComposition::*;
use windows::Win32::Graphics::DirectWrite::*;
use windows::Win32::Graphics::Dwm::*;
use windows::Win32::Graphics::Dxgi::Common::*;
use windows::Win32::Graphics::Dxgi::IDXGIDevice3;
use windows::Win32::Graphics::Gdi::{CreateRectRgn, SetWindowRgn};
use windows::Win32::System::WinRT::Composition::*;
use windows::Win32::System::WinRT::*;
use windows::Win32::UI::WindowsAndMessaging::*;
use windows::UI::Composition::Desktop::DesktopWindowTarget;
use windows::UI::Composition::*;
use windows_numerics::{Matrix3x2, Vector2, Vector3};

use crate::app::Act;
use crate::opts;

#[derive(Clone, Copy, Debug, Default, PartialEq)]
pub struct R { pub x: f32, pub y: f32, pub w: f32, pub h: f32 }
pub const fn r(x: f32, y: f32, w: f32, h: f32) -> R { R { x, y, w, h } }
impl R {
    pub fn has(&self, p: (f32, f32)) -> bool { p.0 >= self.x && p.0 < self.x + self.w && p.1 >= self.y && p.1 < self.y + self.h }
    pub fn inset(&self, d: f32) -> R { r(self.x + d, self.y + d, self.w - 2. * d, self.h - 2. * d) }
    /// Locul unei imagini de `w`x`h` aici: toata, pe mijloc. Cand ar pierde doar o dunga la margine umple tot locul, iar una
    /// mica nu e marita.
    pub fn hold(&self, w: f32, h: f32) -> R {
        let (a, b) = (self.w / w, self.h / h);
        let k = a.min(b);
        if k <= 1. && a.max(b) <= k * 1.1 { return *self }
        let (w, h) = (w * k.min(1.), h * k.min(1.));
        r(self.x + (self.w - w) / 2., self.y + (self.h - h) / 2., w, h)
    }
    /// Partea comuna.
    fn meet(&self, b: R) -> R { let (x, y) = (self.x.max(b.x), self.y.max(b.y)); r(x, y, ((self.x + self.w).min(b.x + b.w) - x).max(0.), ((self.y + self.h).min(b.y + b.h) - y).max(0.)) }
    fn bits(&self) -> [f32; 4] { [self.x, self.y, self.w, self.h] }
    fn d2d(&self) -> D2D_RECT_F { D2D_RECT_F { left: self.x, top: self.y, right: self.x + self.w, bottom: self.y + self.h } }
}
pub type Col = D2D1_COLOR_F;
pub const fn rgb(v: u32, a: f32) -> Col {
    Col { r: ((v >> 16) & 255) as f32 / 255., g: ((v >> 8) & 255) as f32 / 255., b: (v & 255) as f32 / 255., a }
}
pub const WHITE: Col = rgb(0xffffff, 0.96);
pub const SOFT: Col = rgb(0xffffff, 0.84);
pub const DIM: Col = rgb(0xffffff, 0.68);
/// Culoarea aleasa in setari.
pub fn acc() -> Col { rgb(opts::hue(), 1.) }
/// Aceeasi, putin mai deschisa: butonul plin de sub mouse.
pub fn lit() -> Col { let c = acc(); let k = |v: f32| v + (1. - v) * 0.24; Col { r: k(c.r), g: k(c.g), b: k(c.b), a: 1. } }

#[derive(Clone, Copy, PartialEq, Eq, Hash)]
pub enum Al { L, C, R }

/// Pixeli BGRA premultiplicati, buni de trimis intre fire.
#[derive(Clone)]
pub struct Pix { pub w: u32, pub h: u32, pub data: Vec<u8> }

/// Cum scrie Windows pe un ecran: cat se subtiaza literele deschise, cat se ingroasa cele inchise si marginile lor
/// (0 gri, 1 colorate cu rosu in stanga, 2 cu albastru in stanga).
#[derive(Clone, Copy)]
pub struct Print { pub gamma: f32, pub dark: f32, pub edge: u8 }

pub struct Gfx {
    pub comp: Compositor,
    dev: CompositionGraphicsDevice,
    d2d: ID2D1Device,
    dxgi: IDXGIDevice3,
    dw: IDWriteFactory,
    fmt: RefCell<HashMap<(u32, u32, Al, u8), IDWriteTextFormat>>,
    line: RefCell<Option<ID2D1StrokeStyle>>,
    /// texte asezate, latimi si iconite deja pregatite: la derulare aceleasi apar in fiecare cadru
    laid: RefCell<HashMap<u64, (IDWriteTextLayout, D2D1_DRAW_TEXT_OPTIONS)>>,
    wide: RefCell<HashMap<u64, f32>>,
    pics: RefCell<HashMap<u64, ID2D1Bitmap1>>,
    /// nu deseneaza nicaieri; cu el doar aflam ce ar fi de desenat
    dry: ID2D1DeviceContext,
    _q: DispatcherQueueController,
}

impl Gfx {
    pub fn new() -> Result<Gfx> {
        unsafe {
            let q = CreateDispatcherQueueController(DispatcherQueueOptions {
                dwSize: size_of::<DispatcherQueueOptions>() as u32,
                threadType: DQTYPE_THREAD_CURRENT,
                apartmentType: DQTAT_COM_NONE,
            })?;
            let comp = Compositor::new()?;
            // WARP isi face un fir si memorie de lucru pentru fiecare nucleu. Noi desenam putin odata, asa ca picteaza
            // chiar firul care cere: o treime din munca si jumatate din memorie.
            let mut d3d: Option<ID3D11Device> = None;
            D3D11CreateDevice(None, D3D_DRIVER_TYPE_WARP, HMODULE::default(), D3D11_CREATE_DEVICE_BGRA_SUPPORT | D3D11_CREATE_DEVICE_PREVENT_INTERNAL_THREADING_OPTIMIZATIONS, None, D3D11_SDK_VERSION, Some(&mut d3d), None, None)?;
            let dxgi: IDXGIDevice3 = d3d.unwrap().cast()?;
            let d2d = D2D1CreateDevice(&dxgi, None)?;
            let dev = comp.cast::<ICompositorInterop>()?.CreateGraphicsDevice(&d2d)?;
            let dry = d2d.CreateDeviceContext(D2D1_DEVICE_CONTEXT_OPTIONS_NONE)?;
            let dw = DWriteCreateFactory(DWRITE_FACTORY_TYPE_SHARED)?;
            Ok(Gfx { comp, dev, d2d, dxgi, dw, fmt: Default::default(), line: Default::default(), laid: Default::default(), wide: Default::default(), pics: Default::default(), dry, _q: q })
        }
    }
    /// Arunca memoria de lucru; se reface singura la urmatorul desen.
    pub fn tidy(&self) { self.laid.take(); self.wide.take(); self.pics.take(); unsafe { self.d2d.ClearResources(0); self.dxgi.Trim(); } }
    /// Deseneaza intr-o poza, nu pe ecran.
    pub fn paint(&self, w: u32, h: u32, f: impl FnOnce(&Ctx)) -> Result<Pix> {
        unsafe {
            let (dc, size) = (self.d2d.CreateDeviceContext(D2D1_DEVICE_CONTEXT_OPTIONS_NONE)?, D2D_SIZE_U { width: w, height: h });
            let mut pr = D2D1_BITMAP_PROPERTIES1 { pixelFormat: D2D1_PIXEL_FORMAT { format: DXGI_FORMAT_B8G8R8A8_UNORM, alphaMode: D2D1_ALPHA_MODE_PREMULTIPLIED }, dpiX: 96., dpiY: 96., bitmapOptions: D2D1_BITMAP_OPTIONS_TARGET, ..Default::default() };
            let t = dc.CreateBitmap(size, None, 0, &pr)?;
            dc.SetTarget(&t); dc.BeginDraw(); dc.Clear(None);
            f(&Ctx { g: self, dc: dc.clone(), hover: None, hits: Default::default(), tint: Default::default(), pen: Pen::All, clip: Cell::new(R::default()), salt: Cell::new(0) });
            dc.EndDraw(None, None)?;
            pr.bitmapOptions = D2D1_BITMAP_OPTIONS_CPU_READ | D2D1_BITMAP_OPTIONS_CANNOT_DRAW;
            let c = dc.CreateBitmap(size, None, 0, &pr)?;
            c.CopyFromBitmap(None, &t, None)?;
            let m = c.Map(D2D1_MAP_OPTIONS_READ)?;
            let data = (0..h).flat_map(|y| std::slice::from_raw_parts(m.bits.add((y * m.pitch) as usize), w as usize * 4)).copied().collect();
            let _ = c.Unmap();
            Ok(Pix { w, h, data })
        }
    }
    fn format(&self, size: f32, weight: u32, al: Al, kind: u8) -> IDWriteTextFormat {
        self.fmt.borrow_mut().entry(((size * 10.) as u32, weight, al, kind)).or_insert_with(|| unsafe {
            let fam = match kind { 1 => w!("Segoe Fluent Icons"), 3 => w!("Consolas"), _ if size >= 20. => w!("Segoe UI Variable Display"), _ => w!("Segoe UI Variable Text") };
            let f = self.dw.CreateTextFormat(fam, None, DWRITE_FONT_WEIGHT(weight as i32), DWRITE_FONT_STYLE_NORMAL, DWRITE_FONT_STRETCH_NORMAL, size, w!("ro-ro")).unwrap();
            let _ = f.SetTextAlignment(match al { Al::L => DWRITE_TEXT_ALIGNMENT_LEADING, Al::C => DWRITE_TEXT_ALIGNMENT_CENTER, Al::R => DWRITE_TEXT_ALIGNMENT_TRAILING });
            let _ = f.SetParagraphAlignment(DWRITE_PARAGRAPH_ALIGNMENT_CENTER);
            if kind != 2 { let _ = f.SetWordWrapping(DWRITE_WORD_WRAPPING_NO_WRAP); }
            {
                if kind != 1 {
                    if let Ok(s) = self.dw.CreateEllipsisTrimmingSign(&f) {
                        let _ = f.SetTrimming(&DWRITE_TRIMMING { granularity: DWRITE_TRIMMING_GRANULARITY_CHARACTER, delimiter: 0, delimiterCount: 0 }, &s);
                    }
                }
            }
            f
        }).clone()
    }
    fn lay(&self, s: &str, size: f32, weight: u32) -> Option<IDWriteTextLayout> {
        let u: Vec<u16> = s.encode_utf16().collect();
        unsafe { self.dw.CreateTextLayout(&u, &self.format(size, weight, Al::L, 0), 9000., 100.).ok() }
    }
    pub fn measure(&self, s: &str, size: f32, weight: u32) -> f32 {
        let k = key(key_of(1, s.as_bytes()), &[size, weight as f32]);
        if let Some(w) = self.wide.borrow().get(&k) { return *w }
        let w = self.width(s, size, weight);
        room(&mut self.wide.borrow_mut(), 2000).insert(k, w);
        w
    }
    fn width(&self, s: &str, size: f32, weight: u32) -> f32 {
        let Some(l) = self.lay(s, size, weight) else { return 0. };
        let mut m = Default::default();
        unsafe { let _ = l.GetMetrics(&mut m); }
        m.widthIncludingTrailingWhitespace
    }
    /// Latimea unei litere din scrisul cu litere egale.
    pub fn mono(&self, size: f32) -> f32 {
        let mut m = Default::default();
        unsafe { if let Ok(l) = self.dw.CreateTextLayout(&[48; 100], &self.format(size, 400, Al::L, 3), 9000., 100.) { let _ = l.GetMetrics(&mut m); } }
        if m.width > 0. { m.width / 100. } else { size * 0.55 }
    }
    /// Unde cade pe orizontala pozitia `i` (in octeti) din text.
    pub fn caret(&self, s: &str, i: usize, size: f32, weight: u32) -> f32 {
        let Some(l) = self.lay(s, size, weight) else { return 0. };
        let (mut x, mut y, mut m) = (0., 0., Default::default());
        unsafe { let _ = l.HitTestTextPosition(s[..i].encode_utf16().count() as u32, false, &mut x, &mut y, &mut m); }
        x
    }
    /// Invers: ce pozitie din text e cea mai aproape de `x`.
    pub fn index(&self, s: &str, x: f32, size: f32, weight: u32) -> usize {
        let Some(l) = self.lay(s, size, weight) else { return 0 };
        let (mut after, mut inside, mut m) = (BOOL(0), BOOL(0), DWRITE_HIT_TEST_METRICS::default());
        unsafe { let _ = l.HitTestPoint(x, 50., &mut after, &mut inside, &mut m); }
        let mut n = m.textPosition + if after.as_bool() { m.length } else { 0 };
        s.char_indices().find(|(_, c)| { let hit = n == 0; n = n.saturating_sub(c.len_utf16() as u32); hit }).map_or(s.len(), |c| c.0)
    }
}

pub struct Ctx<'a> {
    pub g: &'a Gfx,
    pub dc: ID2D1DeviceContext,
    pub hover: Option<Act>,
    pub hits: RefCell<Vec<(R, Act)>>,
    tint: RefCell<Vec<(u32, ID2D1LinearGradientBrush)>>,
    pen: Pen,
    /// in ce suntem acum: taietura si opacitatea, ca sa conteze si ele la comparat
    clip: Cell<R>,
    salt: Cell<u64>,
}
/// Cum se plimba desenul: scrie tot, doar noteaza ce ar scrie, sau scrie numai ce atinge o bucata.
enum Pen { All, Note(RefCell<Map>), Only(R) }
/// Amprenta ferestrei pe patratele; cele care raman la fel nu se mai deseneaza.
#[derive(Default)]
struct Map { cols: usize, rows: usize, cells: Vec<u64> }
const CW: f32 = 32.;
const CH: f32 = 16.;
/// Cand s-a umplut, o luam de la capat.
fn room<T>(m: &mut HashMap<u64, T>, most: usize) -> &mut HashMap<u64, T> { if m.len() >= most { m.clear() } m }
pub fn mix(a: u64, b: u64) -> u64 { let x = (a ^ b).wrapping_mul(0x9E37_79B9_7F4A_7C15); x ^ x >> 29 }
fn key(k: u64, v: &[f32]) -> u64 { v.iter().fold(k, |h, x| mix(h, x.to_bits() as u64)) }
fn key_of(k: u64, b: &[u8]) -> u64 {
    let c = b.chunks_exact(8);
    let rest = c.remainder().iter().fold(b.len() as u64, |h, x| h << 8 ^ *x as u64);
    mix(c.fold(k, |h, x| mix(h, u64::from_le_bytes(x.try_into().unwrap()))), rest)
}
fn hue(c: Col) -> [f32; 4] { [c.r, c.g, c.b, c.a] }
impl Map {
    fn new(w: f32, h: f32) -> Map { let (cols, rows) = ((w / CW).ceil().max(1.) as usize, (h / CH).ceil().max(1.) as usize); Map { cols, rows, cells: vec![0; cols * rows] } }
    fn add(&mut self, a: R, k: u64) {
        if a.w <= 0. || a.h <= 0. { return }
        let at = |v: f32, n: usize| (v.max(0.) as usize).min(n);
        let (x0, x1, y0, y1) = (at(a.x / CW, self.cols), at(((a.x + a.w) / CW).ceil(), self.cols), at(a.y / CH, self.rows), at(((a.y + a.h) / CH).ceil(), self.rows));
        for y in y0..y1 { for c in &mut self.cells[y * self.cols + x0..y * self.cols + x1.max(x0)] { *c = mix(*c, k) } }
    }
    /// Bucatile care arata altfel, adunate in cateva dreptunghiuri; None = aproape tot.
    fn news(&self, old: &Map) -> Option<Vec<R>> {
        if (old.cols, old.rows) != (self.cols, self.rows) || old.cells.len() != self.cells.len() { return None }
        // fiecare dreptunghi in plus costa cat o suprafata de atatea patratele
        const EACH: i64 = 24;
        let area = |a: &[i64; 4]| (a[2] - a[0]) * (a[3] - a[1]);
        let join = |a: &[i64; 4], b: &[i64; 4]| [a[0].min(b[0]), a[1].min(b[1]), a[2].max(b[2]), a[3].max(b[3])];
        let mut v: Vec<[i64; 4]> = vec![];
        let put = |v: &mut Vec<[i64; 4]>, a: [i64; 4]| match v.iter_mut().rev().take(6).map(|b| (area(&join(b, &a)) - area(b) - area(&a), b)).min_by_key(|x| x.0) { Some((grow, b)) if grow < EACH / 2 => *b = join(b, &a), _ => v.push(a) };
        for y in 0..self.rows {
            let (n, o) = (&self.cells[y * self.cols..][..self.cols], &old.cells[y * self.cols..][..self.cols]);
            let mut x = 0;
            while x < self.cols {
                if n[x] == o[x] { x += 1; continue }
                let a = x;
                while x < self.cols && n[x] != o[x] { x += 1 }
                put(&mut v, [a as i64, y as i64, x as i64, y as i64 + 1]);
            }
        }
        // apoi le lipim pe cele pentru care nu merita un desen separat
        while v.len() > 1 {
            let (mut best, mut at) = (i64::MAX, (0, 0));
            for i in 0..v.len() { for j in i + 1..v.len() { let g = area(&join(&v[i], &v[j])) - area(&v[i]) - area(&v[j]); if g < best { (best, at) = (g, (i, j)) } } }
            if best >= EACH && v.len() <= 6 { break }
            let b = v.swap_remove(at.1); v[at.0] = join(&v[at.0], &b);
        }
        if v.iter().map(area).sum::<i64>() * 10 > (self.cols * self.rows) as i64 * 8 { return None }
        Some(v.iter().map(|a| r(a[0] as f32 * CW, a[1] as f32 * CH, (a[2] - a[0]) as f32 * CW, (a[3] - a[1]) as f32 * CH)).collect())
    }
}
impl Ctx<'_> {
    /// Nu e nimic de facut: ori doar notam, ori pica in afara bucatii care se reface.
    fn skip(&self, a: R, k: impl FnOnce() -> u64) -> bool {
        match &self.pen {
            Pen::All => false,
            // marginile netezite ies putin din dreptunghi
            Pen::Only(d) => { let a = a.inset(-2.); a.x >= d.x + d.w || a.y >= d.y + d.h || a.x + a.w <= d.x || a.y + a.h <= d.y }
            Pen::Note(m) => { m.borrow_mut().add(a.inset(-1.).meet(self.clip.get()), mix(k(), self.salt.get())); true }
        }
    }
    /// Cat ruleaza `f`, tot ce noteaza tine cont si de `k`.
    fn within(&self, a: R, k: u64, f: impl FnOnce()) {
        let (c, s) = (self.clip.get(), self.salt.get());
        self.clip.set(a.meet(c)); self.salt.set(mix(s, k));
        f();
        self.clip.set(c); self.salt.set(s);
    }
    fn dry(&self) -> bool { matches!(self.pen, Pen::Note(_)) }
    fn brush(&self, c: Col) -> ID2D1SolidColorBrush { unsafe { self.dc.CreateSolidColorBrush(&c, None).unwrap() } }
    pub fn hit(&self, a: R, act: Act) -> bool { self.hits.borrow_mut().push((a, act)); self.hover == Some(act) }
    pub fn fill(&self, a: R, rad: f32, c: Col) {
        if self.skip(a, || key(key(key(1, &a.bits()), &hue(c)), &[rad])) { return }
        unsafe { self.dc.FillRoundedRectangle(&D2D1_ROUNDED_RECT { rect: a.d2d(), radiusX: rad, radiusY: rad }, &self.brush(c)) }
    }
    /// Ce deseneaza `f` nu iese din `a`.
    pub fn inside(&self, a: R, f: impl FnOnce()) {
        self.within(a, key(2, &a.bits()), || {
            if self.dry() { return f() }
            unsafe { self.dc.PushAxisAlignedClip(&a.d2d(), D2D1_ANTIALIAS_MODE_ALIASED); f(); self.dc.PopAxisAlignedClip(); }
        })
    }
    /// Textul scris de `f` arata ca pe un ecran reglat asa. Sub el trebuie sa fie ceva plin, fara transparenta.
    pub fn print(&self, a: R, p: Print, f: impl FnOnce()) {
        self.within(a, key(14, &[p.gamma, p.dark, p.edge as f32]), || {
            if self.dry() { return f() }
            let side = [DWRITE_PIXEL_GEOMETRY_FLAT, DWRITE_PIXEL_GEOMETRY_RGB, DWRITE_PIXEL_GEOMETRY_BGR][p.edge.min(2) as usize];
            let how = self.g.dw.cast::<IDWriteFactory1>().and_then(|w| unsafe { w.CreateCustomRenderingParams(p.gamma, p.dark, p.dark, 1., side, DWRITE_RENDERING_MODE_DEFAULT) });
            let Ok(how) = how else { return f() };
            unsafe {
                self.dc.SetTextRenderingParams(&how);
                // marginile colorate se pot scrie numai peste ceva fara transparenta: un strat care pleaca de la ce e deja desenat
                let q = D2D1_LAYER_PARAMETERS1 { contentBounds: a.d2d(), maskAntialiasMode: D2D1_ANTIALIAS_MODE_ALIASED, maskTransform: Matrix3x2::identity(), opacity: 1., layerOptions: D2D1_LAYER_OPTIONS1_INITIALIZE_FROM_BACKGROUND | D2D1_LAYER_OPTIONS1_IGNORE_ALPHA, ..Default::default() };
                if p.edge > 0 { self.dc.PushLayer(&q, None); self.dc.SetTextAntialiasMode(D2D1_TEXT_ANTIALIAS_MODE_CLEARTYPE) }
                f();
                if p.edge > 0 { self.dc.PopLayer() }
                self.dc.SetTextAntialiasMode(D2D1_TEXT_ANTIALIAS_MODE_GRAYSCALE);
                self.dc.SetTextRenderingParams(None);
            }
        })
    }
    /// Tot ce deseneaza `f`, cu opacitatea `k`.
    pub fn ghost(&self, a: R, k: f32, f: impl FnOnce()) {
        if k >= 1. { return f() }
        if self.dry() { return self.within(a, key(key(3, &a.bits()), &[k]), f) }
        let p = D2D1_LAYER_PARAMETERS1 { contentBounds: a.d2d(), maskAntialiasMode: D2D1_ANTIALIAS_MODE_ALIASED, maskTransform: Matrix3x2::identity(), opacity: k.max(0.), ..Default::default() };
        unsafe { self.dc.PushLayer(&p, None); f(); self.dc.PopLayer(); }
    }
    pub fn grad(&self, a: R, rad: f32, c0: Col, c1: Col, outline: bool) {
        if self.skip(a, || key(key(key(4 + outline as u64, &a.bits()), &hue(c0)), &[c1.r, c1.g, c1.b, c1.a, rad])) { return }
        unsafe {
            let st = [D2D1_GRADIENT_STOP { position: 0., color: c0 }, D2D1_GRADIENT_STOP { position: 1., color: c1 }];
            let rt: ID2D1RenderTarget = self.dc.cast().unwrap();
            let Ok(s) = rt.CreateGradientStopCollection(&st, D2D1_GAMMA_2_2, D2D1_EXTEND_MODE_CLAMP) else { return };
            let p = D2D1_LINEAR_GRADIENT_BRUSH_PROPERTIES { startPoint: Vector2 { X: a.x, Y: a.y }, endPoint: Vector2 { X: a.x, Y: a.y + a.h } };
            let Ok(b) = rt.CreateLinearGradientBrush(&p, None, &s) else { return };
            let rr = D2D1_ROUNDED_RECT { rect: a.d2d(), radiusX: rad, radiusY: rad };
            if outline { self.dc.DrawRoundedRectangle(&rr, &b, 1., None) } else { self.dc.FillRoundedRectangle(&rr, &b) }
        }
    }
    /// `f`: marimea, grosimea, asezarea si felul literelor.
    fn put(&self, s: &str, a: R, c: Col, f: (f32, u32, Al, u8)) {
        if s.is_empty() || self.skip(a, || key(key(key_of(6, s.as_bytes()), &a.bits()), &[c.r, c.g, c.b, c.a, f.0, f.1 as f32, f.2 as u8 as f32, f.3 as f32])) { return }
        let k = key(key_of(2, s.as_bytes()), &[a.w, a.h, f.0, f.1 as f32, f.2 as u8 as f32, f.3 as f32]);
        let mut m = self.g.laid.borrow_mut();
        if !m.contains_key(&k) {
            let u: Vec<u16> = s.encode_utf16().collect();
            let Ok(l) = (unsafe { self.g.dw.CreateTextLayout(&u, &self.g.format(f.0, f.1, f.2, f.3), a.w.max(0.), a.h.max(0.)) }) else { return };
            // taietura rupe desenul in bucati, asa ca o cerem doar cand vreo litera iese din locul ei
            let o = unsafe { l.GetOverhangMetrics() }.map_or(1., |o| o.left.max(o.right).max(o.top).max(o.bottom));
            let how = if o > -0.5 { D2D1_DRAW_TEXT_OPTIONS_CLIP | D2D1_DRAW_TEXT_OPTIONS_ENABLE_COLOR_FONT } else { D2D1_DRAW_TEXT_OPTIONS_ENABLE_COLOR_FONT };
            room(&mut m, 500).insert(k, (l, how));
        }
        let (l, how) = &m[&k];
        unsafe { self.dc.DrawTextLayout(Vector2 { X: a.x, Y: a.y }, l, &self.brush(c), *how) }
    }
    pub fn text(&self, s: &str, a: R, size: f32, weight: u32, c: Col, al: Al) { self.put(s, a, c, (size, weight, al, 0)) }
    pub fn wrap(&self, s: &str, a: R, size: f32, weight: u32, c: Col, al: Al) { self.put(s, a, c, (size, weight, al, 2)) }
    /// Scris cu litere egale, pentru cod si note.
    pub fn mono(&self, s: &str, a: R, size: f32, c: Col) { self.put(s, a, c, (size, 400, Al::L, 3)) }
    pub fn icon(&self, ch: char, a: R, size: f32, c: Col) { self.put(ch.encode_utf8(&mut [0; 4]), a, c, (size, 400, Al::C, 1)) }
    fn bitmap(&self, p: &Pix) -> Option<ID2D1Bitmap1> {
        // doar iconitele mici; pozele mari ar tine prea multa memorie
        if p.w > 64 || p.h > 64 { return self.fresh(p) }
        let k = key(key_of(3, &p.data), &[p.w as f32]);
        if let Some(b) = self.g.pics.borrow().get(&k) { return Some(b.clone()) }
        let b = self.fresh(p)?;
        room(&mut self.g.pics.borrow_mut(), 120).insert(k, b.clone());
        Some(b)
    }
    fn fresh(&self, p: &Pix) -> Option<ID2D1Bitmap1> {
        unsafe {
            let pr = D2D1_BITMAP_PROPERTIES1 { pixelFormat: D2D1_PIXEL_FORMAT { format: DXGI_FORMAT_B8G8R8A8_UNORM, alphaMode: D2D1_ALPHA_MODE_PREMULTIPLIED }, dpiX: 96., dpiY: 96., ..Default::default() };
            self.dc.CreateBitmap(D2D_SIZE_U { width: p.w, height: p.h }, Some(p.data.as_ptr() as _), p.w * 4, &pr).ok()
        }
    }
    pub fn image(&self, p: &Pix, a: R, rad: f32) {
        if self.skip(a, || key(key_of(7, &p.data), &[a.x, a.y, a.w, a.h, rad, p.w as f32])) { return }
        let Some(b) = self.bitmap(p) else { return };
        unsafe {
            if rad <= 0. { self.dc.DrawBitmap(&b, Some(&a.d2d()), 1., D2D1_INTERPOLATION_MODE_LINEAR, None, None); return }
            let Ok(br) = self.dc.CreateBitmapBrush(&b, None, None) else { return };
            br.SetInterpolationMode1(D2D1_INTERPOLATION_MODE_HIGH_QUALITY_CUBIC);
            br.SetTransform(&Matrix3x2 { M11: a.w / p.w as f32, M12: 0., M21: 0., M22: a.h / p.h as f32, M31: a.x, M32: a.y });
            self.dc.FillRoundedRectangle(&D2D1_ROUNDED_RECT { rect: a.d2d(), radiusX: rad, radiusY: rad }, &br);
        }
    }
    /// Culoare care trece dintr-una in alta de la stanga la dreapta.
    pub fn side(&self, a: R, rad: f32, c0: Col, c1: Col) {
        if self.skip(a, || key(key(key(8, &a.bits()), &hue(c0)), &[c1.r, c1.g, c1.b, c1.a, rad])) { return }
        unsafe {
            let st = [D2D1_GRADIENT_STOP { position: 0., color: c0 }, D2D1_GRADIENT_STOP { position: 1., color: c1 }];
            let rt: ID2D1RenderTarget = self.dc.cast().unwrap();
            let Ok(s) = rt.CreateGradientStopCollection(&st, D2D1_GAMMA_2_2, D2D1_EXTEND_MODE_CLAMP) else { return };
            let p = D2D1_LINEAR_GRADIENT_BRUSH_PROPERTIES { startPoint: Vector2 { X: a.x, Y: a.y }, endPoint: Vector2 { X: a.x + a.w, Y: a.y } };
            if let Ok(b) = rt.CreateLinearGradientBrush(&p, None, &s) { self.dc.FillRoundedRectangle(&D2D1_ROUNDED_RECT { rect: a.d2d(), radiusX: rad, radiusY: rad }, &b) }
        }
    }
    pub fn line(&self, a: R, rad: f32, w: f32, c: Col) {
        if self.skip(a.inset(-w / 2.), || key(key(key(9, &a.bits()), &hue(c)), &[rad, w])) { return }
        unsafe { self.dc.DrawRoundedRectangle(&D2D1_ROUNDED_RECT { rect: a.d2d(), radiusX: rad, radiusY: rad }, &self.brush(c), w, None) }
    }
    /// Umple `a` cu imaginea, taind ce e in plus, ca sa nu se turteasca.
    pub fn cover(&self, p: &Pix, a: R, rad: f32, alpha: f32) {
        if self.skip(a, || key(key_of(10, &p.data), &[a.x, a.y, a.w, a.h, rad, alpha, p.w as f32])) { return }
        let Some(b) = self.bitmap(p) else { return };
        unsafe {
            let pr = D2D1_BRUSH_PROPERTIES { opacity: alpha, transform: Matrix3x2::identity() };
            let Ok(br) = self.dc.CreateBitmapBrush(&b, None, Some(&pr)) else { return };
            br.SetInterpolationMode1(D2D1_INTERPOLATION_MODE_HIGH_QUALITY_CUBIC);
            let k = (a.w / p.w as f32).max(a.h / p.h as f32);
            br.SetTransform(&Matrix3x2 { M11: k, M12: 0., M21: 0., M22: k, M31: a.x + (a.w - p.w as f32 * k) / 2., M32: a.y + (a.h - p.h as f32 * k) / 2. });
            self.dc.FillRoundedRectangle(&D2D1_ROUNDED_RECT { rect: a.d2d(), radiusX: rad, radiusY: rad }, &br);
        }
    }
    /// Umbra moale sub un dreptunghi rotunjit.
    pub fn shadow(&self, a: R, rad: f32, size: f32, dy: f32, alpha: f32) {
        let n = (size / 1.5) as i32;
        for i in 0..n {
            let d = size * (1. - i as f32 / n as f32) - size * 0.25;
            self.fill(r(a.x - d, a.y - d + dy, a.w + 2. * d, a.h + 2. * d), (rad + d).max(0.), rgb(0x04060f, alpha * 2. * (i + 1) as f32 / (n * n) as f32));
        }
    }
    /// Scalat din centru, cu transparenta; pentru iconite in miscare.
    pub fn sprite(&self, p: &Pix, a: R, q: f32, alpha: f32) {
        if q == 1. && alpha == 1. { return self.image(p, a, 0.) }
        let a = r(a.x + a.w * (1. - q) / 2., a.y + a.h * (1. - q) / 2., a.w * q, a.h * q);
        if self.skip(a, || key(key_of(11, &p.data), &[a.x, a.y, a.w, a.h, alpha, p.w as f32])) { return }
        let Some(b) = self.bitmap(p) else { return };
        unsafe { self.dc.DrawBitmap(&b, Some(&a.d2d()), alpha, D2D1_INTERPOLATION_MODE_HIGH_QUALITY_CUBIC, None, None) }
    }
    /// Grafic care curge spre stanga: ce e acum sta in dreapta. `keep`: cate valori incap; `top`: cat inseamna plin.
    pub fn graph(&self, v: &[f32], keep: usize, a: R, top: f32, c: Col) {
        if self.skip(a, || key(key(key(key(12, &a.bits()), &hue(c)), &[keep as f32, top]), v)) { return }
        self.fill(a, 6., rgb(0xffffff, 0.035));
        for i in 1..4 { self.fill(r(a.x, (a.y + a.h * i as f32 / 4.).round(), a.w, 1.), 0., rgb(0xffffff, 0.04)) }
        let Some(p) = self.path(v, keep, a, top, true) else { return };
        unsafe {
            // aceeasi pensula pentru toate graficele de o culoare: fiecare degrade nou ar fi o imagine in plus
            let mut m = self.tint.borrow_mut();
            let k = (c.r * 255.) as u32;
            if !m.iter().any(|x| x.0 == k) {
                let st = [D2D1_GRADIENT_STOP { position: 0., color: Col { a: 0.42, ..c } }, D2D1_GRADIENT_STOP { position: 1., color: Col { a: 0.05, ..c } }];
                let rt: ID2D1RenderTarget = self.dc.cast().unwrap();
                let Ok(b) = rt.CreateGradientStopCollection(&st, D2D1_GAMMA_2_2, D2D1_EXTEND_MODE_CLAMP).and_then(|s| rt.CreateLinearGradientBrush(&Default::default(), None, &s)) else { return };
                m.push((k, b));
            }
            if let Some((_, b)) = m.iter().find(|x| x.0 == k) {
                b.SetStartPoint(Vector2 { X: a.x, Y: a.y });
                b.SetEndPoint(Vector2 { X: a.x, Y: a.y + a.h });
                self.dc.FillGeometry(&p, b, None)
            }
        }
        self.trace(v, keep, a, top, c);
    }
    /// Doar linia, ca sa incapa doua in acelasi loc.
    pub fn trace(&self, v: &[f32], keep: usize, a: R, top: f32, c: Col) {
        if self.skip(a, || key(key(key(key(13, &a.bits()), &hue(c)), &[keep as f32, top]), v)) { return }
        let Some(p) = self.path(v, keep, a, top, false) else { return };
        unsafe { self.dc.DrawGeometry(&p, &self.brush(c), 1.5, self.round_line().as_ref()) }
    }
    /// O linie trasa cu mana prin `v`, rotunjita la capete si la cotituri.
    pub fn stroke(&self, v: &[(f32, f32)], w: f32, c: Col) {
        let Some(&a) = v.first() else { return };
        let b = v.iter().fold((a.0, a.1, a.0, a.1), |b, p| (b.0.min(p.0), b.1.min(p.1), b.2.max(p.0), b.3.max(p.1)));
        let all: Vec<f32> = v.iter().flat_map(|p| [p.0, p.1]).collect();
        if self.skip(r(b.0, b.1, b.2 - b.0, b.3 - b.1).inset(-w / 2.), || key(key(key(15, &hue(c)), &[w]), &all)) { return }
        let pt = |p: (f32, f32)| Vector2 { X: p.0, Y: p.1 };
        let go = || -> Result<()> { unsafe {
            let p = self.dc.GetFactory()?.CreatePathGeometry()?;
            let s = p.Open()?;
            s.BeginFigure(pt(a), D2D1_FIGURE_BEGIN_HOLLOW);
            // prin mijlocul dintre puncte, ca sa nu se vada colturile miscarii
            for i in 1..v.len().saturating_sub(1) { s.AddQuadraticBezier(&D2D1_QUADRATIC_BEZIER_SEGMENT { point1: pt(v[i]), point2: pt(((v[i].0 + v[i + 1].0) / 2., (v[i].1 + v[i + 1].1) / 2.)) }) }
            s.AddLine(pt(v[v.len() - 1]));
            s.EndFigure(D2D1_FIGURE_END_OPEN);
            s.Close()?;
            self.dc.DrawGeometry(&p, &self.brush(c), w, self.round_line().as_ref());
            Ok(())
        } };
        let _ = go();
    }
    /// Capete si colturi rotunjite: un varf ascutit ar iesi din chenar.
    fn round_line(&self) -> Option<ID2D1StrokeStyle> {
        let mut m = self.g.line.borrow_mut();
        let s = D2D1_STROKE_STYLE_PROPERTIES { lineJoin: D2D1_LINE_JOIN_ROUND, startCap: D2D1_CAP_STYLE_ROUND, endCap: D2D1_CAP_STYLE_ROUND, ..Default::default() };
        if m.is_none() { *m = unsafe { self.dc.GetFactory().and_then(|f| f.CreateStrokeStyle(&s, None)) }.ok() }
        m.clone()
    }
    fn path(&self, v: &[f32], keep: usize, a: R, top: f32, full: bool) -> Option<ID2D1PathGeometry> {
        let v = &v[v.len().saturating_sub(keep)..];
        if v.len() < 2 { return None }
        let pt = |i: usize| Vector2 { X: a.x + a.w * (keep - v.len() + i) as f32 / (keep - 1) as f32, Y: a.y + 1. + (a.h - 2.) * (1. - (v[i] / top).clamp(0., 1.)) };
        unsafe {
            let p = self.dc.GetFactory().ok()?.CreatePathGeometry().ok()?;
            let s = p.Open().ok()?;
            let foot = |i: usize| Vector2 { X: pt(i).X, Y: a.y + a.h };
            s.BeginFigure(if full { foot(0) } else { pt(0) }, if full { D2D1_FIGURE_BEGIN_FILLED } else { D2D1_FIGURE_BEGIN_HOLLOW });
            for i in !full as usize..v.len() { s.AddLine(pt(i)) }
            if full { s.AddLine(foot(v.len() - 1)) }
            s.EndFigure(if full { D2D1_FIGURE_END_CLOSED } else { D2D1_FIGURE_END_OPEN });
            s.Close().ok()?;
            Some(p)
        }
    }
    pub fn spark(&self, v: &[f32], a: R, c: Col) {
        if self.skip(a, || key(key(key(14, &a.bits()), &hue(c)), v)) { return }
        let b = self.brush(c);
        let n = v.len().max(2) as f32 - 1.;
        let pt = |i: usize| Vector2 { X: a.x + a.w * i as f32 / n, Y: a.y + a.h * (1. - v[i].clamp(0., 1.)) };
        for i in 1..v.len() { unsafe { self.dc.DrawLine(pt(i - 1), pt(i), &b, 1.5, None) } }
    }
    pub fn bar(&self, a: R, v: f32, c: Col) {
        self.fill(a, a.h / 2., rgb(0xffffff, 0.14));
        if v > 0.005 { self.fill(r(a.x, a.y, (a.w * v.min(1.)).max(a.h), a.h), a.h / 2., c) }
    }
    pub fn ibtn(&self, a: R, ch: char, size: f32, act: Act, on: bool) {
        let h = self.hit(a, act);
        if on || h { self.fill(a, a.h.min(a.w) / 2., rgb(0xffffff, if on { 0.22 } else { 0.13 })) }
        self.icon(ch, a, size, if on || h { WHITE } else { SOFT });
    }
    pub fn pill(&self, a: R, s: &str, act: Act, on: bool) {
        let h = self.hit(a, act);
        let (bg, fg) = if on { (rgb(0xffffff, 0.92), rgb(0x101218, 1.)) } else { (rgb(0xffffff, if h { 0.20 } else { 0.11 }), WHITE) };
        self.fill(a, a.h / 2., bg);
        self.text(s, a, 12.5, 600, fg, Al::C);
    }
}

pub struct Glass {
    pub hwnd: HWND,
    _target: DesktopWindowTarget,
    shift: ContainerVisual,
    pub body: ContainerVisual,
    clip: RectangleClip,
    back: SpriteVisual,
    /// sticla de sub desen: o fasie ingusta, desenata o data, cu mijlocul intins de Windows cat fereastra
    base: SpriteVisual,
    strip: CompositionDrawingSurface,
    nine: CompositionNineGridBrush,
    /// cum arata acum fasia
    look: u64,
    face: SpriteVisual,
    surf: CompositionDrawingSurface,
    pub w: f32,
    pub h: f32,
    pub s: f32,
    /// cat e sticla mutata spre dreapta si in jos in fereastra ei, in pixeli
    ox: i32,
    oy: i32,
    /// sticla sta intr-o fereastra mai lunga decat ea: pe latime (false) sau pe inaltime (true)
    seat: Option<bool>,
    /// cat de mult incape pe suprafata de desen
    cap: f32,
    tall: f32,
    rad: f32,
    /// spatiu gol deasupra sticlei, ca sa aiba de unde aluneca
    pub pad: f32,
    /// la fel, sub sticla, la stanga si la dreapta ei
    pub foot: f32,
    pub lead: f32,
    pub tail: f32,
    /// fara blur de la Windows lasam sticla doar semitransparenta
    blur: bool,
    /// cat de inchis e voalul
    pub veil: f32,
    pub hits: Vec<(R, Act)>,
    pub hover: Option<Act>,
    pub shown: Cell<bool>,
    pub tint: Option<u32>,
    /// ce e acum pe suprafata
    map: Map,
    #[cfg(feature = "probe")]
    proof: Option<(ID2D1DeviceContext, [ID2D1Bitmap1; 2])>,
}
impl Glass {
    pub fn new(g: &Gfx, hwnd: HWND, w: f32, h: f32, s: f32, rad: f32) -> Result<Glass> {
        unsafe {
            let on = BOOL(1);
            DwmSetWindowAttribute(hwnd, DWMWA_USE_HOSTBACKDROPBRUSH, &on as *const _ as _, 4)?;
            let c = &g.comp;
            let target = c.cast::<ICompositorDesktopInterop>()?.CreateDesktopWindowTarget(hwnd, true)?;
            let root = c.CreateContainerVisual()?;
            root.SetRelativeSizeAdjustment(Vector2 { X: 1., Y: 1. })?;
            target.SetRoot(&root)?;
            let body = c.CreateContainerVisual()?;
            let clip = c.CreateRectangleClip()?;
            body.SetClip(&c.CreateInsetClip()?)?;
            let shift = c.CreateContainerVisual()?;
            root.Children()?.InsertAtTop(&shift)?;
            shift.Children()?.InsertAtTop(&body)?;
            let back = c.CreateSpriteVisual()?;
            back.SetBrush(&c.CreateHostBackdropBrush()?)?;
            // Rotunjirea taie doar blurul, cu o jumatate de pixel mai inauntru: muchia o da desenul, netezit.
            back.SetClip(&clip)?;
            back.SetBorderMode(CompositionBorderMode::Soft)?;
            let face = c.CreateSpriteVisual()?;
            let surf = g.dev.CreateDrawingSurface(Size { Width: (w * s).ceil(), Height: (h * s).ceil() }, DirectXPixelFormat::B8G8R8A8UIntNormalized, DirectXAlphaMode::Premultiplied)?;
            face.SetBrush(&c.CreateSurfaceBrushWithSurface(&surf)?)?;
            let base = c.CreateSpriteVisual()?;
            let strip = g.dev.CreateDrawingSurface(Size { Width: 1., Height: 1. }, DirectXPixelFormat::B8G8R8A8UIntNormalized, DirectXAlphaMode::Premultiplied)?;
            let (nine, b) = (c.CreateNineGridBrush()?, c.CreateSurfaceBrushWithSurface(&strip)?);
            b.SetStretch(CompositionStretch::Fill)?;
            nine.SetSource(&b)?;
            base.SetBrush(&nine)?;
            body.Children()?.InsertAtTop(&back)?;
            body.Children()?.InsertAtTop(&base)?;
            body.Children()?.InsertAtTop(&face)?;
            let mut gl = Glass { hwnd, _target: target, shift, ox: 0, oy: 0, seat: None, cap: 0., tall: 0., body, clip, back, base, strip, nine, look: 0, face, surf, w: 0., h: 0., s, rad, pad: 0., foot: 0., lead: 0., tail: 0., blur: true, veil: 0.60, hits: vec![], hover: None, shown: Cell::new(false), tint: None, map: Map::default(), #[cfg(feature = "probe")] proof: None };
            gl.size(w, h)?;
            Ok(gl)
        }
    }
    /// Fereastra maximizata are colturi drepte.
    pub fn round(&mut self, rad: f32) { if self.rad != rad { self.rad = rad; let (w, h) = (self.w, self.h); let _ = self.stretch(w, h); } }
    pub fn set_blur(&mut self, on: bool) { let on = on && opts::on(opts::S::Blur); self.blur = on; let _ = self.back.SetIsVisible(on); }
    pub fn px(&self) -> (i32, i32) { ((self.w * self.s).ceil() as i32, (self.h * self.s).ceil() as i32) }
    pub fn size(&mut self, w: f32, h: f32) -> Result<()> {
        if self.w == w && self.h == h { return Ok(()) }
        self.cap = 0.;
        self.stretch(w, h)
    }
    /// Ca `size`, dar suprafata de desen se reface numai cand nu mai incape; bun pentru fiecare cadru.
    pub fn stretch(&mut self, w: f32, h: f32) -> Result<()> {
        // cea care creste in jos isi pastreaza inaltimea suprafetei, ca sa nu o refacem la fiecare cadru
        let up = self.seat == Some(true);
        if w > self.cap || if up { h > self.tall } else { h != self.h } {
            (self.cap, self.tall, self.map) = (w, h, Map::default());
            unsafe { self.surf.cast::<ICompositionDrawingSurfaceInterop>()?.Resize(SIZE { cx: (w * self.s).ceil() as i32, cy: (h * self.s).ceil() as i32 })?; }
        }
        if self.w != w || self.h != h { self.map = Map::default() }
        self.w = w; self.h = h;
        let (pw, ph) = self.px();
        self.face.SetSize(Vector2 { X: (self.cap * self.s).ceil(), Y: (self.tall * self.s).ceil() })?;
        let v = Vector2 { X: pw as f32, Y: ph as f32 };
        self.body.SetSize(v)?; self.back.SetSize(v)?; self.base.SetSize(v)?;
        self.clip.SetLeft(0.5)?; self.clip.SetTop(0.5)?; self.clip.SetRight(v.X - 0.5)?; self.clip.SetBottom(v.Y - 0.5)?;
        let q = Vector2 { X: self.rad * self.s - 0.5, Y: self.rad * self.s - 0.5 };
        self.clip.SetTopLeftRadius(q)?; self.clip.SetTopRightRadius(q)?; self.clip.SetBottomLeftRadius(q)?; self.clip.SetBottomRightRadius(q)?;
        Ok(())
    }
    /// Pe un monitor cu alta scara.
    pub fn scale(&mut self, s: f32) {
        if self.s == s { return }
        self.s = s; self.cap = 0.; self.tall = 0.;
        let (w, h) = (self.w, self.h);
        if w > 0. { let _ = self.stretch(w, h); }
    }
    /// Sticla sta intr-o fereastra mai lunga, care nu se misca: la inceputul (0), mijlocul (0.5) sau sfarsitul ei (1).
    /// `up`: fereastra e lunga in jos, nu spre dreapta.
    pub fn sit(&mut self, win: i32, rest: bool, up: bool, at: f32) {
        self.seat = Some(up);
        let (p, l) = if up { (self.px().1, self.h) } else { (self.px().0, self.w) };
        let o = ((win - p) as f32 * at) as i32;
        let v = if rest { o as f32 } else { (win as f32 - l * self.s) * at };
        (self.ox, self.oy) = if up { (0, o) } else { (o, 0) };
        let _ = self.shift.SetOffset(if up { Vector3 { X: 0., Y: v, Z: 0. } } else { Vector3 { X: v, Y: 0., Z: 0. } });
    }
    /// Taie fereastra la lungimea `l`, ca marginile goale sa nu fure clicuri de alaturi.
    pub fn trim(&self, win: i32, l: f32, at: f32) {
        let l = (l * self.s).ceil() as i32;
        let a = ((win - l) as f32 * at) as i32;
        let all = self.whole();
        unsafe { SetWindowRgn(self.hwnd, Some(if self.seat == Some(true) { CreateRectRgn(0, a, all.0, a + l) } else { CreateRectRgn(a, 0, a + l, all.1) }), false); }
    }
    /// Fereastra cu tot cu spatiul gol din jurul sticlei.
    fn whole(&self) -> (i32, i32) { let c = |v: f32| (v * self.s).ceil() as i32; (c(self.w + self.lead + self.tail), c(self.h + self.pad + self.foot)) }
    fn held(&self) -> (f32, f32) { (self.w.max(self.cap), self.h.max(self.tall)) }
    /// Unde e sticla pe ecran.
    pub fn rect(&self) -> RECT {
        let mut w = RECT::default();
        unsafe { let _ = GetWindowRect(self.hwnd, &mut w); }
        match self.seat { Some(false) => { w.left += self.ox; w.right = w.left + self.px().0 } Some(true) => { w.top += self.oy; w.bottom = w.top + self.px().1 } None => {} }
        w
    }
    /// Din coordonatele mesajului de mouse in cele de desen.
    pub fn pt(&self, l: isize) -> (f32, f32) { (((l as i16) as i32 - self.ox) as f32 / self.s - self.lead, (((l >> 16) as i16) as i32 - self.oy) as f32 / self.s - self.pad) }
    /// Intai afla ce ar fi de desenat, apoi reface doar bucatile care arata altfel decat data trecuta.
    pub fn draw(&mut self, g: &Gfx, f: impl Fn(&Ctx)) {
        // proba fara ecran: fiecare fereastra, meniu sau intrebare ajunge intr-un fisier
        #[cfg(feature = "probe")]
        if let Ok(p) = std::env::var("ABUR_POZE") { self.hits = self.dump(g, &format!("{p}{:x}", self.hwnd.0 as usize), f); return }
        if let Err(e) = self.ground(g) { crate::log(&format!("sticla: {e}")); self.look = 0 }
        let (pen, hits) = self.paint(g, g.dry.clone(), Pen::Note(RefCell::new(Map::new(self.w, self.h))), &f);
        let Pen::Note(m) = pen else { return };
        self.hits = hits;
        let m = m.into_inner();
        let news = m.news(&self.map).unwrap_or_else(|| { let (w, h) = self.held(); vec![r(0., 0., w, h)] });
        #[cfg(feature = "probe")]
        if std::env::var_os("ABUR_DOVADA").is_some() { self.prove(g, &news, &f) }
        self.map = m;
        for a in &news { if let Err(e) = self.part(g, *a, &f) { crate::log(&format!("desen: {e}")); self.map = Map::default() } }
    }
    /// Parcurge desenul fara sa scrie nimic, pentru cele care isi afla marimile pe parcurs.
    pub fn rehearse(&self, g: &Gfx, f: impl Fn(&Ctx)) { self.paint(g, g.dry.clone(), Pen::Note(RefCell::new(Map::new(self.w, self.h))), f); }
    /// Bucata `a` in pixeli si inapoi, rotunjita in afara.
    fn snap(&self, a: R) -> (RECT, R) {
        let (w, h) = self.held();
        let (w, h) = ((w * self.s).ceil() as i32, (h * self.s).ceil() as i32);
        let px = RECT { left: (a.x * self.s).floor().max(0.) as i32, top: (a.y * self.s).floor().max(0.) as i32, right: (((a.x + a.w) * self.s).ceil() as i32).min(w), bottom: (((a.y + a.h) * self.s).ceil() as i32).min(h) };
        let at = |v: i32| v as f32 / self.s;
        (px, r(at(px.left), at(px.top), at(px.right - px.left), at(px.bottom - px.top)))
    }
    fn part(&self, g: &Gfx, a: R, f: &impl Fn(&Ctx)) -> Result<()> {
        unsafe {
            let it: ICompositionDrawingSurfaceInterop = self.surf.cast()?;
            let (px, a) = self.snap(a);
            if px.right <= px.left || px.bottom <= px.top { return Ok(()) }
            let mut off = POINT::default();
            let dc: ID2D1DeviceContext = it.BeginDraw(Some(&px), &mut off)?;
            dc.SetDpi(96. * self.s, 96. * self.s);
            dc.SetTransform(&Matrix3x2::translation((off.x - px.left) as f32 / self.s, (off.y - px.top) as f32 / self.s));
            self.touch(g, dc, a, f);
            it.EndDraw()
        }
    }
    unsafe fn touch(&self, g: &Gfx, dc: ID2D1DeviceContext, a: R, f: &impl Fn(&Ctx)) {
        dc.SetTextAntialiasMode(D2D1_TEXT_ANTIALIAS_MODE_GRAYSCALE);
        dc.PushAxisAlignedClip(&a.d2d(), D2D1_ANTIALIAS_MODE_ALIASED);
        dc.Clear(None);
        self.paint(g, dc.clone(), Pen::Only(a), f);
        dc.PopAxisAlignedClip();
    }
    /// Doar pentru probe: acelasi desen o data pe bucati si o data intreg; trebuie sa iasa la fel, pixel cu pixel.
    #[cfg(feature = "probe")]
    fn prove(&mut self, g: &Gfx, news: &[R], f: &impl Fn(&Ctx)) {
        unsafe {
            let (hw, hh) = self.held();
            let size = D2D_SIZE_U { width: (hw * self.s).ceil().max(1.) as u32, height: (hh * self.s).ceil().max(1.) as u32 };
            let mut pr = D2D1_BITMAP_PROPERTIES1 { pixelFormat: D2D1_PIXEL_FORMAT { format: DXGI_FORMAT_B8G8R8A8_UNORM, alphaMode: D2D1_ALPHA_MODE_PREMULTIPLIED }, dpiX: 96., dpiY: 96., bitmapOptions: D2D1_BITMAP_OPTIONS_TARGET, ..Default::default() };
            if self.proof.as_ref().is_none_or(|p| { let s = p.1[0].GetPixelSize(); (s.width, s.height) != (size.width, size.height) }) {
                let dc = g.d2d.CreateDeviceContext(D2D1_DEVICE_CONTEXT_OPTIONS_NONE).unwrap();
                let b = || dc.CreateBitmap(size, None, 0, &pr).unwrap();
                let b = [b(), b()];
                self.proof = Some((dc, b));
            }
            let (dc, b) = self.proof.clone().unwrap();
            let whole = self.snap(r(0., 0., hw, hh)).1;
            for (i, v) in [news.iter().map(|a| self.snap(*a).1).collect(), vec![whole]].into_iter().enumerate() {
                dc.SetTarget(&b[i]); dc.SetDpi(96. * self.s, 96. * self.s);
                for a in v { dc.BeginDraw(); self.touch(g, dc.clone(), a, f); let _ = dc.EndDraw(None, None); }
            }
            pr.bitmapOptions = D2D1_BITMAP_OPTIONS_CPU_READ | D2D1_BITMAP_OPTIONS_CANNOT_DRAW;
            let read = |b: &ID2D1Bitmap1| {
                let c = dc.CreateBitmap(size, None, 0, &pr).unwrap();
                c.CopyFromBitmap(None, b, None).unwrap();
                let m = c.Map(D2D1_MAP_OPTIONS_READ).unwrap();
                (0..size.height).flat_map(|y| std::slice::from_raw_parts(m.bits.add((y * m.pitch) as usize), size.width as usize * 4).to_vec()).collect::<Vec<u8>>()
            };
            let (x, y) = (read(&b[0]), read(&b[1]));
            let bad: Vec<usize> = (0..x.len()).filter(|i| x[*i].abs_diff(y[*i]) > 2).collect();
            let of = |i: usize| ((i / 4) % size.width as usize, i / 4 / size.width as usize);
            let part: f32 = news.iter().map(|a| a.w * a.h).sum::<f32>() / (self.w * self.h).max(1.);
            crate::log(&format!("dovada {} bucati {:.0}% din {}x{}: {}", news.len(), part * 100., self.w, self.h, if bad.is_empty() { "la fel".into() } else { format!("DIFERIT {} octeti, primul la {:?}", bad.len(), of(bad[0])) }));
        }
    }
    /// Elibereaza suprafata de desen cat fereastra e ascunsa.
    pub fn free(&mut self) {
        if let Ok(i) = self.surf.cast::<ICompositionDrawingSurfaceInterop>() { unsafe { let _ = i.Resize(SIZE { cx: 1, cy: 1 }); } }
        self.cap = 0.; self.tall = 0.; self.w = 0.; self.h = 0.; self.map = Map::default();
    }
    fn ctx<'a>(&self, g: &'a Gfx, dc: ID2D1DeviceContext, pen: Pen) -> Ctx<'a> { Ctx { g, dc, hover: self.hover, hits: Default::default(), tint: Default::default(), pen, clip: Cell::new(r(-1e5, -1e5, 2e5, 2e5)), salt: Cell::new(0) } }
    fn paint(&self, g: &Gfx, dc: ID2D1DeviceContext, pen: Pen, f: impl Fn(&Ctx)) -> (Pen, Vec<(R, Act)>) {
        let c = self.ctx(g, dc, pen);
        f(&c);
        (c.pen, c.hits.into_inner())
    }
    fn dark(&self) -> f32 {
        let veil = (self.veil * opts::n(opts::S::Dark) as f32 / 100.).min(0.94);
        if self.blur { veil } else { veil.max(0.68) }
    }
    /// Voal inchis pentru lizibilitate, apoi lumina de sus si muchia sticlei.
    fn glass(&self, c: &Ctx, w: f32) {
        let all = r(0., 0., w, self.h);
        c.fill(all, self.rad, rgb(0x0d1017, self.dark()));
        if let Some(t) = self.tint { c.grad(all, self.rad, rgb(t, 0.30), rgb(t, 0.06), false) }
        c.grad(all, self.rad, rgb(0xffffff, 0.09), rgb(0xffffff, 0.015), false);
        c.grad(all.inset(0.5), self.rad - 0.5, rgb(0xffffff, 0.38), rgb(0xffffff, 0.09), true);
    }
    /// Reface fasia de sticla, doar daca trebuie sa arate altfel.
    fn ground(&mut self, g: &Gfx) -> Result<()> {
        let (pw, ph) = self.px();
        // de la stanga la dreapta, intre colturi, sticla e la fel: din mijloc ajung cativa pixeli
        let side = (self.rad * self.s).ceil() as i32 + 2;
        let n = pw.min(side * 2 + 4);
        let w = self.w - (pw - n) as f32 / self.s;
        let k = key(1, &[n as f32, w, self.h, self.s, self.rad, self.dark(), self.tint.map_or(-1., |t| t as f32)]);
        if self.look == k || pw < 1 || ph < 1 { return Ok(()) }
        self.look = k;
        unsafe {
            let it: ICompositionDrawingSurfaceInterop = self.strip.cast()?;
            it.Resize(SIZE { cx: n, cy: ph })?;
            let mut off = POINT::default();
            let dc: ID2D1DeviceContext = it.BeginDraw(None, &mut off)?;
            dc.SetDpi(96. * self.s, 96. * self.s);
            dc.SetTransform(&Matrix3x2::translation(off.x as f32 / self.s, off.y as f32 / self.s));
            dc.Clear(None);
            self.glass(&self.ctx(g, dc, Pen::All), w);
            it.EndDraw()?;
        }
        let side = if n < pw { side as f32 } else { 0. };
        self.nine.SetLeftInset(side)?; self.nine.SetRightInset(side)
    }
    /// Doar pentru probe: deseneaza intr-un fisier brut BGRA.
    #[cfg(feature = "probe")]
    pub fn dump(&self, g: &Gfx, path: &str, f: impl Fn(&Ctx)) -> Vec<(R, Act)> {
        unsafe {
            let dc = g.d2d.CreateDeviceContext(D2D1_DEVICE_CONTEXT_OPTIONS_NONE).unwrap();
            let (w, h) = (self.w as u32 * 2, self.h as u32 * 2);
            let mut pr = D2D1_BITMAP_PROPERTIES1 { pixelFormat: D2D1_PIXEL_FORMAT { format: DXGI_FORMAT_B8G8R8A8_UNORM, alphaMode: D2D1_ALPHA_MODE_PREMULTIPLIED }, dpiX: 96., dpiY: 96., bitmapOptions: D2D1_BITMAP_OPTIONS_TARGET, ..Default::default() };
            let t = dc.CreateBitmap(D2D_SIZE_U { width: w, height: h }, None, 0, &pr).unwrap();
            dc.SetTarget(&t); dc.SetDpi(192., 192.); dc.BeginDraw(); dc.Clear(None);
            dc.SetTextAntialiasMode(D2D1_TEXT_ANTIALIAS_MODE_GRAYSCALE);
            self.glass(&self.ctx(g, dc.clone(), Pen::All), self.w);
            let hits = self.paint(g, dc.clone(), Pen::All, f).1;
            dc.EndDraw(None, None).unwrap();
            pr.bitmapOptions = D2D1_BITMAP_OPTIONS_CPU_READ | D2D1_BITMAP_OPTIONS_CANNOT_DRAW;
            let c = dc.CreateBitmap(D2D_SIZE_U { width: w, height: h }, None, 0, &pr).unwrap();
            c.CopyFromBitmap(None, &t, None).unwrap();
            let m = c.Map(D2D1_MAP_OPTIONS_READ).unwrap();
            let mut o = vec![];
            o.extend(w.to_le_bytes()); o.extend(h.to_le_bytes());
            for y in 0..h { o.extend_from_slice(std::slice::from_raw_parts(m.bits.add((y * m.pitch) as usize), w as usize * 4)) }
            let _ = std::fs::write(path, o);
            hits
        }
    }
    pub fn at(&self, p: (f32, f32)) -> Option<(R, Act)> { self.hits.iter().rev().find(|(a, _)| a.has(p)).copied() }
    pub fn place(&self, x: i32, y: i32, after: HWND) {
        let (w, h) = self.px();
        let (w, h) = (w + ((self.lead + self.tail) * self.s) as i32, h + ((self.pad + self.foot) * self.s) as i32);
        unsafe { let _ = SetWindowPos(self.hwnd, Some(after), x, y, w, h, SWP_NOACTIVATE | SWP_NOOWNERZORDER); }
    }
    pub fn show(&self, on: bool) {
        if self.shown.replace(on) != on { unsafe { let _ = ShowWindow(self.hwnd, if on { SW_SHOWNOACTIVATE } else { SW_HIDE }); } }
    }
    /// Animatia ruleaza in DWM, nu in procesul nostru.
    pub fn slide(&self, g: &Gfx, from: f32, to: f32, ms: i64) -> Result<()> { self.slip(g, (0., from), (0., to), ms) }
    pub fn slip(&self, g: &Gfx, from: (f32, f32), to: (f32, f32), ms: i64) -> Result<()> {
        let e = g.comp.CreateCubicBezierEasingFunction(Vector2 { X: 0.16, Y: 1. }, Vector2 { X: 0.3, Y: 1. })?;
        let a = g.comp.CreateVector3KeyFrameAnimation()?;
        let v = |p: (f32, f32)| Vector3 { X: p.0 * self.s, Y: p.1 * self.s, Z: 0. };
        a.InsertKeyFrame(0., v(from))?;
        a.InsertKeyFrameWithEasingFunction(1., v(to), &e)?;
        a.SetDuration(secs(ms))?;
        self.body.StartAnimation(h!("Offset"), &a)
    }
    pub fn fade(&self, g: &Gfx, ms: i64) -> Result<()> {
        let a = g.comp.CreateScalarKeyFrameAnimation()?;
        a.InsertKeyFrame(0., 0.)?; a.InsertKeyFrame(1., 1.)?;
        a.SetDuration(secs(ms))?;
        self.body.StartAnimation(h!("Opacity"), &a)
    }
    /// Apare crescand putin dintr-un punct (0..1 din latime si inaltime), sau dispare la fel.
    pub fn pop(&self, g: &Gfx, open: bool, ms: i64, at: (f32, f32)) -> Result<()> { self.zoom(g, open, ms, at, if open { 0.94 } else { 0.96 }, 0.6) }
    /// `k`: cat de mica e la capatul celalalt; `lit`: dupa ce parte din drum se vede de tot.
    pub fn zoom(&self, g: &Gfx, open: bool, ms: i64, at: (f32, f32), k: f32, lit: f32) -> Result<()> {
        let (w, h) = self.px();
        self.body.SetCenterPoint(Vector3 { X: w as f32 * at.0, Y: h as f32 * at.1, Z: 0. })?;
        let e = g.comp.CreateCubicBezierEasingFunction(Vector2 { X: 0.16, Y: 1. }, Vector2 { X: 0.3, Y: 1. })?;
        let v = |k: f32| Vector3 { X: k, Y: k, Z: 1. };
        let t = secs(ms);
        let (a, b) = if open { (k, 1.) } else { (1., k) };
        let s = g.comp.CreateVector3KeyFrameAnimation()?;
        s.InsertKeyFrame(0., v(a))?; s.InsertKeyFrameWithEasingFunction(1., v(b), &e)?; s.SetDuration(t)?;
        self.body.StartAnimation(h!("Scale"), &s)?;
        let o = g.comp.CreateScalarKeyFrameAnimation()?;
        let (a, b) = if open { (0., 1.) } else { (1., 0.) };
        o.InsertKeyFrame(0., a)?; if open { o.InsertKeyFrame(lit, 1.)? } o.InsertKeyFrame(1., b)?; o.SetDuration(t)?;
        self.body.StartAnimation(h!("Opacity"), &o)
    }
}

/// O bucata de continut cu suprafata ei. O data desenata, o muta DWM: derularea nu redeseneaza nimic.
pub struct Tile { pub vis: SpriteVisual, surf: CompositionDrawingSurface, brush: CompositionSurfaceBrush, melt: RefCell<Option<(CompositionMaskBrush, CompositionLinearGradientBrush, CompositionColorGradientStop)>>, melted: Cell<bool>, pub w: f32, pub h: f32, s: f32 }
impl Tile {
    pub fn new(g: &Gfx, w: f32, h: f32, s: f32) -> Result<Tile> {
        let (pw, ph) = ((w * s).ceil().max(1.), (h * s).ceil().max(1.));
        let surf = g.dev.CreateDrawingSurface(Size { Width: pw, Height: ph }, DirectXPixelFormat::B8G8R8A8UIntNormalized, DirectXAlphaMode::Premultiplied)?;
        let brush = g.comp.CreateSurfaceBrushWithSurface(&surf)?;
        brush.SetStretch(CompositionStretch::None)?;
        let vis = g.comp.CreateSpriteVisual()?;
        vis.SetSize(Vector2 { X: pw, Y: ph })?;
        vis.SetBrush(&brush)?;
        Ok(Tile { vis, surf, brush, melt: RefCell::new(None), melted: Cell::new(false), w, h, s })
    }
    pub fn at(&self, x: f32, y: f32) { let _ = self.vis.SetOffset(Vector3 { X: (x * self.s).round(), Y: (y * self.s).round(), Z: 0. }); }
    /// Originea desenului e in coltul bucatii, mutata cu (dx, dy).
    pub fn draw(&self, g: &Gfx, dx: f32, dy: f32, f: impl FnOnce(&Ctx)) {
        let go = || -> Result<()> {
            unsafe {
                let it: ICompositionDrawingSurfaceInterop = self.surf.cast()?;
                let mut off = POINT::default();
                let dc: ID2D1DeviceContext = it.BeginDraw(None, &mut off)?;
                dc.SetDpi(96. * self.s, 96. * self.s);
                dc.SetTransform(&Matrix3x2::translation(off.x as f32 / self.s + dx, off.y as f32 / self.s + dy));
                dc.SetTextAntialiasMode(D2D1_TEXT_ANTIALIAS_MODE_GRAYSCALE);
                dc.Clear(None);
                f(&Ctx { g, dc, hover: None, hits: Default::default(), tint: Default::default(), pen: Pen::All, clip: Cell::new(R::default()), salt: Cell::new(0) });
                it.EndDraw()
            }
        };
        if let Err(e) = go() { crate::log(&format!("desen bucata: {e}")) }
    }
    /// Se stinge lin intre `a` si `b` (de sus in jos), cu taria `k`. None = intreaga.
    pub fn melt(&self, g: &Gfx, to: Option<(f32, f32, f32)>) -> Result<()> {
        let Some((a, b, k0)) = to else {
            if self.melted.replace(false) { self.vis.SetBrush(&self.brush)? }
            return Ok(());
        };
        let mut m = self.melt.borrow_mut();
        if m.is_none() {
            let l = g.comp.CreateLinearGradientBrush()?;
            l.SetMappingMode(CompositionMappingMode::Absolute)?;
            let stop = |o| g.comp.CreateColorGradientStopWithOffsetAndColor(o, WHOLE);
            let (p, q) = (stop(0.)?, stop(1.)?);
            l.ColorStops()?.Append(&p)?; l.ColorStops()?.Append(&q)?;
            let k = g.comp.CreateMaskBrush()?;
            k.SetSource(&self.brush)?; k.SetMask(&l)?;
            *m = Some((k, l, q));
        }
        let (k, l, q) = m.as_ref().unwrap();
        q.SetColor(windows::UI::Color { A: (255. * (1. - k0)) as u8, ..WHOLE })?;
        l.SetStartPoint(Vector2 { X: 0., Y: a * self.s })?; l.SetEndPoint(Vector2 { X: 0., Y: b * self.s })?;
        if !self.melted.replace(true) { self.vis.SetBrush(k)? }
        Ok(())
    }
}
const WHOLE: windows::UI::Color = windows::UI::Color { A: 255, R: 255, G: 255, B: 255 };
/// Culoarea aleasa, pentru ce coloreaza Windows in locul nostru.
pub fn tone(a: u8) -> windows::UI::Color { let [_, r, g, b] = opts::hue().to_be_bytes(); windows::UI::Color { A: a, R: r, G: g, B: b } }
/// Durata unei animatii, dupa cat de repede se misca totul.
pub fn secs(ms: i64) -> windows::Foundation::TimeSpan { windows::Foundation::TimeSpan { Duration: opts::ms(ms) * 10_000 } }
/// Apare (sau dispare) lin, venind de la `dy` pixeli mai jos.
pub fn rise(g: &Gfx, v: &Visual, at: (f32, f32), on: bool, dy: f32, ms: i64) -> Result<()> {
    let e = g.comp.CreateCubicBezierEasingFunction(Vector2 { X: 0.16, Y: 1. }, Vector2 { X: 0.3, Y: 1. })?;
    let (o, m) = (g.comp.CreateScalarKeyFrameAnimation()?, g.comp.CreateVector3KeyFrameAnimation()?);
    let y = |y| Vector3 { X: at.0, Y: at.1 + y, Z: 0. };
    if on { o.InsertKeyFrame(0., 0.)?; m.InsertKeyFrame(0., y(dy))?; }
    o.InsertKeyFrameWithEasingFunction(1., if on { 1. } else { 0. }, &e)?;
    m.InsertKeyFrameWithEasingFunction(1., y(if on { 0. } else { dy }), &e)?;
    o.SetDuration(secs(ms))?; m.SetDuration(secs(ms))?;
    v.StartAnimation(h!("Opacity"), &o)?;
    v.StartAnimation(h!("Offset"), &m)
}

/// Umbra ferestrei de fisiere: o fereastra goala la mijloc, chiar sub ea. Daca n-ar fi goala, blurul sticlei
/// ar lua umbra drept fundal si s-ar innegri.
pub struct Shade { pub hwnd: HWND, _t: DesktopWindowTarget, vis: SpriteVisual, m: i32 }
impl Shade {
    /// `z`: cat de departe se intinde umbra; 1 pentru fereastra, mai putin pentru meniuri.
    pub fn new(g: &Gfx, hwnd: HWND, s: f32, rad: f32, z: f32) -> Result<Shade> {
        unsafe {
            let rad = rad * s;
            let s = s * z;
            let m = (72. * s) as i32;
            let edge = m + rad as i32 + (30. * s) as i32;
            let n = edge * 2 + 4;
            // departarea pana la marginea unui dreptunghi rotunjit; negativa inauntru
            let far = |x: f32, y: f32, inset: f32, dy: f32| {
                let c = n as f32 / 2.;
                let half = c - m as f32 - inset;
                let (qx, qy) = ((x - c).abs() - half + rad, (y - dy - c).abs() - half + rad);
                qx.max(0.).hypot(qy.max(0.)) + qx.max(qy).min(0.) - rad
            };
            let soft = |d: f32, z: f32| { let t = (1. - (d + z * 0.3) / (z * 1.3)).clamp(0., 1.); t * t * (3. - 2. * t) };
            let mut data = vec![0u8; (n * n * 4) as usize];
            for y in 0..n { for x in 0..n {
                let (fx, fy) = (x as f32 + 0.5, y as f32 + 0.5);
                let out = (far(fx, fy, 0., 0.) + 0.5).clamp(0., 1.);
                let a = 0.40 * soft(far(fx, fy, 6. * s, 20. * s), 50. * s) + 0.22 * soft(far(fx, fy, 0., 3. * s), 12. * s);
                data[((y * n + x) * 4 + 3) as usize] = (out * a.min(1.) * 255.) as u8;
            } }
            let p = Pix { w: n as u32, h: n as u32, data };
            let t = Tile::new(g, n as f32, n as f32, 1.)?;
            t.draw(g, 0., 0., |c| c.image(&p, r(0., 0., n as f32, n as f32), 0.));
            let target = g.comp.cast::<ICompositorDesktopInterop>()?.CreateDesktopWindowTarget(hwnd, true)?;
            let nine = g.comp.CreateNineGridBrush()?;
            nine.SetInsets(edge as f32)?; nine.SetIsCenterHollow(true)?;
            t.brush.SetStretch(CompositionStretch::Fill)?;
            nine.SetSource(&t.brush)?;
            let vis = g.comp.CreateSpriteVisual()?;
            vis.SetRelativeSizeAdjustment(Vector2 { X: 1., Y: 1. })?;
            vis.SetBrush(&nine)?;
            target.SetRoot(&vis)?;
            Ok(Shade { hwnd, _t: target, vis, m })
        }
    }
    /// Se aseaza sub fereastra `of`.
    pub fn fit(&self, of: HWND) {
        unsafe {
            let mut w = RECT::default();
            let _ = GetWindowRect(of, &mut w);
            let _ = SetWindowPos(self.hwnd, Some(of), w.left - self.m, w.top - self.m, w.right - w.left + 2 * self.m, w.bottom - w.top + 2 * self.m, SWP_NOACTIVATE | SWP_NOOWNERZORDER);
        }
    }
    pub fn show(&self, g: &Gfx, on: bool) {
        unsafe {
            if on == IsWindowVisible(self.hwnd).as_bool() { return }
            if on {
                let go = || -> Result<()> { let o = g.comp.CreateScalarKeyFrameAnimation()?; o.InsertKeyFrame(0., 0.)?; o.InsertKeyFrame(1., 1.)?; o.SetDuration(secs(180))?; self.vis.StartAnimation(h!("Opacity"), &o) };
                let _ = go();
            }
            let _ = ShowWindow(self.hwnd, if on { SW_SHOWNOACTIVATE } else { SW_HIDE });
        }
    }
}

/// Lumina care aluneca pe fereastra aleasa; o misca DWM, noi spunem doar unde.
pub struct Ring { pub vis: ShapeVisual, geo: CompositionRoundedRectangleGeometry }
impl Ring {
    pub fn new(g: &Gfx, rad: f32) -> Result<Ring> {
        let c = &g.comp;
        let geo = c.CreateRoundedRectangleGeometry()?;
        geo.SetCornerRadius(Vector2 { X: rad, Y: rad })?;
        let s = c.CreateSpriteShapeWithGeometry(&geo)?;
        s.SetFillBrush(&c.CreateColorBrushWithColor(windows::UI::Color { A: 46, R: 255, G: 255, B: 255 })?)?;
        s.SetStrokeBrush(&c.CreateColorBrushWithColor(tone(255))?)?;
        s.SetStrokeThickness(2.)?;
        let vis = c.CreateShapeVisual()?;
        vis.SetRelativeSizeAdjustment(Vector2 { X: 1., Y: 1. })?;
        vis.SetBorderMode(CompositionBorderMode::Soft)?;
        vis.Shapes()?.Append(&s)?;
        Ok(Ring { vis, geo })
    }
    pub fn to(&self, g: &Gfx, a: R, glide: bool) -> Result<()> {
        let (o, z) = (Vector2 { X: a.x, Y: a.y }, Vector2 { X: a.w, Y: a.h });
        let e = g.comp.CreateCubicBezierEasingFunction(Vector2 { X: 0.2, Y: 0.9 }, Vector2 { X: 0.3, Y: 1. })?;
        for (n, v) in [(h!("Offset"), o), (h!("Size"), z)] {
            let k = g.comp.CreateVector2KeyFrameAnimation()?;
            k.InsertKeyFrameWithEasingFunction(1., v, &e)?;
            k.SetDuration(secs(if glide { 170 } else { 1 }))?;
            self.geo.StartAnimation(n, &k)?;
        }
        Ok(())
    }
}

/// Imaginile vii ale altor ferestre, pe o foaie transparenta de deasupra sticlei. Le deseneaza DWM pe placa
/// video, din ce are deja; la noi nu ajunge niciun pixel. Exista doar cat e deschis Alt+Tab.
pub struct Pics { dev: IDCompositionDesktopDevice, _t: IDCompositionTarget, root: IDCompositionVisual2, on: HWND, ids: Vec<isize> }
type Make = unsafe extern "system" fn(HWND, HWND, u32, *mut DWM_THUMBNAIL_PROPERTIES, *mut core::ffi::c_void, *mut *mut core::ffi::c_void, *mut isize) -> HRESULT;
/// Imaginea altei ferestre, asa cum o are DWM; merge si pentru una minimizata.
unsafe fn thumb(dev: &IDCompositionDesktopDevice, on: HWND, of: HWND, w: f32, h: f32) -> Result<(IDCompositionVisual, isize)> {
    use windows::Win32::System::LibraryLoader::*;
    // aceeasi functie pe care o foloseste si Windows la Alt+Tab; fara ea ramane iconita mare
    let f = GetProcAddress(GetModuleHandleW(w!("dwmapi.dll"))?, PCSTR(147 as *const u8)).ok_or(Error::from(E_NOTIMPL))?;
    let f: Make = std::mem::transmute(f);
    let mut p = DWM_THUMBNAIL_PROPERTIES {
        dwFlags: DWM_TNP_VISIBLE | DWM_TNP_RECTDESTINATION | DWM_TNP_OPACITY | DWM_TNP_SOURCECLIENTAREAONLY | 0x400_0000,
        rcDestination: RECT { left: 0, top: 0, right: w as i32, bottom: h as i32 }, opacity: 255, fVisible: true.into(), ..Default::default()
    };
    let (mut v, mut id) = (std::ptr::null_mut(), 0isize);
    f(on, of, 2, &mut p, dev.as_raw(), &mut v, &mut id).ok()?;
    if v.is_null() { return Err(E_POINTER.into()) }
    Ok((IUnknown::from_raw(v).cast()?, id))
}
unsafe fn round(dev: &IDCompositionDesktopDevice, w: f32, h: f32, rad: f32) -> Result<IDCompositionRectangleClip> {
    let k = dev.CreateRectangleClip()?;
    k.SetRight2(w)?; k.SetBottom2(h)?;
    k.SetTopLeftRadiusX2(rad)?; k.SetTopLeftRadiusY2(rad)?; k.SetTopRightRadiusX2(rad)?; k.SetTopRightRadiusY2(rad)?;
    k.SetBottomLeftRadiusX2(rad)?; k.SetBottomLeftRadiusY2(rad)?; k.SetBottomRightRadiusX2(rad)?; k.SetBottomRightRadiusY2(rad)?;
    Ok(k)
}
/// Imaginea unei ferestre care creste din iconita pana la locul ei. Miscarea o face DWM, cadru cu cadru.
pub struct Flight { dev: IDCompositionDesktopDevice, _t: IDCompositionTarget, root: IDCompositionVisual2, id: isize }
impl Flight {
    pub fn new(on: HWND, of: HWND, from: R, to: R, full: bool, ms: i64) -> Result<Flight> {
        unsafe {
            let dev: IDCompositionDesktopDevice = DCompositionCreateDevice3(None)?;
            let t = dev.CreateTargetForHwnd(on, true)?;
            let (root, body) = (dev.CreateVisual()?, dev.CreateVisual()?);
            let d = ms as f64 / 1000.;
            // 1 - (1 - u)^3, adica porneste repede si se aseaza lin
            let go = |a: f32, b: f32| -> Result<IDCompositionAnimation> {
                let (m, c, d) = (dev.CreateAnimation()?, b - a, d as f32);
                m.AddCubic(0., a, 3. * c / d, -3. * c / (d * d), c / (d * d * d))?;
                m.End(d as f64, b)?;
                Ok(m)
            };
            // Windows pleaca de la 0.35 si creste in jurul mijlocului iconitei; la fel si noi, cu un pas inainte
            let s0 = 0.42;
            let (ax, ay) = (from.x + from.w / 2., from.y + from.h / 2.);
            let k = dev.CreateScaleTransform()?;
            k.SetCenterX2(0.)?; k.SetCenterY2(0.)?;
            let m = go(s0, 1.)?; k.SetScaleX(&m)?; k.SetScaleY(&m)?;
            root.SetTransform(&k)?;
            root.SetOffsetX(&go(ax + (to.x - ax) * s0, to.x)?)?;
            root.SetOffsetY(&go(ay + (to.y - ay) * s0, to.y)?)?;
            if let Ok(v) = root.cast::<IDCompositionVisual3>() {
                let a = dev.CreateAnimation()?;
                a.AddCubic(0., 0., 1. / 0.02, 0., 0.)?; a.End(0.02, 1.)?;
                v.SetOpacity(&a)?;
            }
            let (pic, id) = thumb(&dev, on, of, to.w, to.h)?;
            let f = Flight { dev, _t: t, root, id };
            if !full { body.SetClip(&round(&f.dev, to.w, to.h, 8.)?)?; body.SetBorderMode(DCOMPOSITION_BORDER_MODE_SOFT)?; }
            body.AddVisual(&pic, true, None)?;
            f.root.AddVisual(&body, true, None)?;
            f._t.SetRoot(&f.root)?;
            f.dev.Commit()?;
            #[cfg(feature = "probe")]
            { let z = DwmQueryThumbnailSourceSize(id); crate::log(&format!("deschidere: imagine {:?}, loc {}x{} la {},{}", z.map(|z| (z.cx, z.cy)), to.w, to.h, to.x, to.y)); }
            Ok(f)
        }
    }
}
impl Drop for Flight {
    fn drop(&mut self) { unsafe { let _ = self.root.RemoveAllVisuals(); let _ = self.dev.Commit(); let _ = DwmUnregisterThumbnail(self.id); } }
}
impl Pics {
    /// `wait` si `ms`: dupa cat timp incep sa apara si cat le ia.
    pub fn new(on: HWND, wait: i64, ms: i64) -> Result<Pics> {
        unsafe {
            let dev: IDCompositionDesktopDevice = DCompositionCreateDevice3(None)?;
            let t = dev.CreateTargetForHwnd(on, true)?;
            let root = dev.CreateVisual()?;
            t.SetRoot(&root)?;
            // apar odata cu sticla
            if ms > 0 { if let Ok(v) = root.cast::<IDCompositionVisual3>() {
                let a = dev.CreateAnimation()?;
                let (t, d) = (wait as f64 / 1000., ms as f64 / 1000.);
                if wait > 0 { a.AddCubic(0., 0., 0., 0., 0.)? }
                a.AddCubic(t, 0., (1. / d) as f32, 0., 0.)?; a.End(t + d, 1.)?;
                v.SetOpacity(&a)?;
            } }
            Ok(Pics { dev, _t: t, root, on, ids: vec![] })
        }
    }
    /// Pune fereastra `of` in dreptunghiul `a` (pixeli). Spune daca s-a putut.
    pub fn add(&mut self, of: HWND, a: R, rad: f32) -> bool {
        let go = || -> Result<isize> {
            unsafe {
                let (pic, id) = thumb(&self.dev, self.on, of, a.w, a.h)?;
                let b = self.dev.CreateVisual()?;
                b.SetOffsetX2(a.x)?; b.SetOffsetY2(a.y)?;
                let k = round(&self.dev, a.w, a.h, rad)?;
                b.SetClip(&k)?;
                b.SetBorderMode(DCOMPOSITION_BORDER_MODE_SOFT)?;
                b.AddVisual(&pic, true, None)?;
                self.root.AddVisual(&b, true, None)?;
                Ok(id)
            }
        };
        match go() { Ok(id) => { self.ids.push(id); true } Err(e) => { crate::log(&format!("previzualizare: {e}")); false } }
    }
    pub fn done(&self) { unsafe { let _ = self.dev.Commit(); } }
    /// Se sting in `ms`; dispar de tot abia cand sunt eliberate.
    pub fn leave(&self, ms: i64) {
        let go = || -> Result<()> { unsafe {
            let (a, d) = (self.dev.CreateAnimation()?, ms as f64 / 1000.);
            a.AddCubic(0., 1., (-1. / d) as f32, 0., 0.)?; a.End(d, 0.)?;
            self.root.cast::<IDCompositionVisual3>()?.SetOpacity(&a)?;
            self.dev.Commit()
        } };
        let _ = go();
    }
}
impl Drop for Pics {
    fn drop(&mut self) { unsafe { let _ = self.root.RemoveAllVisuals(); let _ = self.dev.Commit(); for i in &self.ids { let _ = DwmUnregisterThumbnail(*i); } } }
}

#[cfg(test)]
mod tests {
    use super::*;
    fn map(v: &[(R, u64)]) -> Map { let mut m = Map::new(640., 480.); for (a, k) in v { m.add(*a, *k) } m }
    #[test] fn sample_text_follows_the_choices() {
        // MacType ar scrie el in locul Windows-ului
        if unsafe { windows::Win32::System::LibraryLoader::GetModuleHandleW(w!("MacType64.Core.dll")).is_ok() } && std::env::var_os("MACTYPE_FORCE_EXCLUDE").is_none() { return }
        let g = Gfx::new().unwrap();
        let go = |page: u32, ink: u32, p: Print| {
            let a = r(4., 4., 292., 32.);
            let x = g.paint(300, 40, |c| { c.fill(r(0., 0., 300., 40.), 0., rgb(page, 1.)); c.print(a, p, || c.text("Hamburgefonstiv 0123", a, 14., 400, rgb(ink, 1.), Al::L)) }).unwrap();
            // cata cerneala s-a pus si cati pixeli au culoare
            let inked: f32 = x.data.chunks(4).map(|q| (q[1] as f32 - (page & 255) as f32).abs()).sum::<f32>() / 255.;
            (inked, x.data.chunks(4).filter(|q| q[0].abs_diff(q[2]) > 24).count(), x.data.chunks(4).all(|q| q[3] == 255))
        };
        let p = |gamma, dark, edge| Print { gamma, dark, edge };
        let (thin, thick) = (go(0xffffff, 0, p(1.8, 0., 0)), go(0xffffff, 0, p(1.8, 4., 0)));
        assert!(thick.0 > thin.0 * 1.3 && thin.1 == 0 && thin.2, "{thin:?} {thick:?}");
        let (thin, thick) = (go(0, 0xffffff, p(1., 1., 0)), go(0, 0xffffff, p(2.2, 1., 0)));
        assert!(thick.0 > thin.0 * 1.15, "{thin:?} {thick:?}");
        let (red, blue) = (go(0xffffff, 0, p(1.8, 1., 1)), go(0xffffff, 0, p(1.8, 1., 2)));
        assert!(red.1 > 100 && blue.1 > 100 && red.2, "{red:?} {blue:?}");
    }
    #[test] fn pictures_are_held_whole() {
        let a = r(10., 20., 240., 140.);
        // aproape de forma locului: il umple
        assert_eq!(a.hold(1920., 1080.).bits(), a.bits());
        assert_eq!(a.hold(1000., 1000.).bits(), [60., 20., 140., 140.]);
        // una mica ramane mica
        assert_eq!(a.hold(40., 40.).bits(), [110., 70., 40., 40.]);
    }
    #[test] fn redraws_only_what_changed() {
        let (a, b, c) = (r(40., 20., 50., 10.), r(500., 400., 60., 20.), r(0., 0., 640., 480.));
        let old = map(&[(c, 1), (a, 2), (b, 3)]);
        // la fel: nimic de desenat
        assert_eq!(map(&[(c, 1), (a, 2), (b, 3)]).news(&old).unwrap().len(), 0);
        // doar coltul de jos s-a schimbat, iar bucata il cuprinde intreg
        let v = map(&[(c, 1), (a, 2), (b, 4)]).news(&old).unwrap();
        assert!(v.len() == 1 && v[0].x <= b.x && v[0].y <= b.y && v[0].x + v[0].w >= b.x + b.w && v[0].y + v[0].h >= b.y + b.h && v[0].w < 200.);
        // doua locuri departate raman doua bucati
        assert_eq!(map(&[(c, 1), (a, 5), (b, 4)]).news(&old).unwrap().len(), 2);
        // alta ordine inseamna alt desen; totul schimbat sau alta marime inseamna tot
        assert!(!map(&[(c, 1), (b, 3), (a, 2), (a, 3)]).news(&old).unwrap().is_empty());
        assert!(map(&[(c, 9)]).news(&old).is_none() && map(&[]).news(&Map::new(320., 480.)).is_none());
    }
}
