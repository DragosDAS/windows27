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

#[derive(Clone, Copy, Debug, Default, PartialEq)]
pub struct R { pub x: f32, pub y: f32, pub w: f32, pub h: f32 }
pub const fn r(x: f32, y: f32, w: f32, h: f32) -> R { R { x, y, w, h } }
impl R {
    pub fn has(&self, p: (f32, f32)) -> bool { p.0 >= self.x && p.0 < self.x + self.w && p.1 >= self.y && p.1 < self.y + self.h }
    pub fn inset(&self, d: f32) -> R { r(self.x + d, self.y + d, self.w - 2. * d, self.h - 2. * d) }
    fn d2d(&self) -> D2D_RECT_F { D2D_RECT_F { left: self.x, top: self.y, right: self.x + self.w, bottom: self.y + self.h } }
}
pub type Col = D2D1_COLOR_F;
pub const fn rgb(v: u32, a: f32) -> Col {
    Col { r: ((v >> 16) & 255) as f32 / 255., g: ((v >> 8) & 255) as f32 / 255., b: (v & 255) as f32 / 255., a }
}
pub const WHITE: Col = rgb(0xffffff, 0.96);
pub const SOFT: Col = rgb(0xffffff, 0.84);
pub const DIM: Col = rgb(0xffffff, 0.68);
pub const ACC: Col = rgb(0x8fc7ff, 1.);

#[derive(Clone, Copy, PartialEq, Eq, Hash)]
pub enum Al { L, C, R }

/// Pixeli BGRA premultiplicati, buni de trimis intre fire.
#[derive(Clone)]
pub struct Pix { pub w: u32, pub h: u32, pub data: Vec<u8> }

pub struct Gfx {
    pub comp: Compositor,
    dev: CompositionGraphicsDevice,
    d2d: ID2D1Device,
    dxgi: IDXGIDevice3,
    dw: IDWriteFactory,
    fmt: RefCell<HashMap<(u32, u32, Al, u8), IDWriteTextFormat>>,
    line: RefCell<Option<ID2D1StrokeStyle>>,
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
            // WARP isi face un fir si memorie de lucru pentru fiecare nucleu pe care il vede.
            // Noua ne ajung doua; masca o punem la loc imediat, ca sa nu o mosteneasca altii.
            use windows::Win32::System::Threading::*;
            let (mut mine, mut all) = (0, 0);
            let _ = GetProcessAffinityMask(GetCurrentProcess(), &mut mine, &mut all);
            let low = mine & mine.wrapping_neg();
            let rest = mine ^ low;
            let _ = SetProcessAffinityMask(GetCurrentProcess(), low | (rest & rest.wrapping_neg()));
            let mut d3d: Option<ID3D11Device> = None;
            D3D11CreateDevice(None, D3D_DRIVER_TYPE_WARP, HMODULE::default(), D3D11_CREATE_DEVICE_BGRA_SUPPORT, None, D3D11_SDK_VERSION, Some(&mut d3d), None, None)?;
            let dxgi: IDXGIDevice3 = d3d.unwrap().cast()?;
            let d2d = D2D1CreateDevice(&dxgi, None)?;
            let dev = comp.cast::<ICompositorInterop>()?.CreateGraphicsDevice(&d2d)?;
            let _ = SetProcessAffinityMask(GetCurrentProcess(), mine);
            let dw = DWriteCreateFactory(DWRITE_FACTORY_TYPE_SHARED)?;
            Ok(Gfx { comp, dev, d2d, dxgi, dw, fmt: Default::default(), line: Default::default(), _q: q })
        }
    }
    /// Arunca memoria de lucru; se reface singura la urmatorul desen.
    pub fn tidy(&self) { unsafe { self.d2d.ClearResources(0); self.dxgi.Trim(); } }
    fn format(&self, size: f32, weight: u32, al: Al, kind: u8) -> IDWriteTextFormat {
        self.fmt.borrow_mut().entry(((size * 10.) as u32, weight, al, kind)).or_insert_with(|| unsafe {
            let fam = match kind { 1 => w!("Segoe Fluent Icons"), _ if size >= 20. => w!("Segoe UI Variable Display"), _ => w!("Segoe UI Variable Text") };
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
        let Some(l) = self.lay(s, size, weight) else { return 0. };
        let mut m = Default::default();
        unsafe { let _ = l.GetMetrics(&mut m); }
        m.widthIncludingTrailingWhitespace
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
}
impl Ctx<'_> {
    fn brush(&self, c: Col) -> ID2D1SolidColorBrush { unsafe { self.dc.CreateSolidColorBrush(&c, None).unwrap() } }
    pub fn hit(&self, a: R, act: Act) -> bool { self.hits.borrow_mut().push((a, act)); self.hover == Some(act) }
    pub fn fill(&self, a: R, rad: f32, c: Col) {
        unsafe { self.dc.FillRoundedRectangle(&D2D1_ROUNDED_RECT { rect: a.d2d(), radiusX: rad, radiusY: rad }, &self.brush(c)) }
    }
    /// Ce deseneaza `f` nu iese din `a`.
    pub fn inside(&self, a: R, f: impl FnOnce()) {
        unsafe { self.dc.PushAxisAlignedClip(&a.d2d(), D2D1_ANTIALIAS_MODE_ALIASED); f(); self.dc.PopAxisAlignedClip(); }
    }
    /// Tot ce deseneaza `f`, cu opacitatea `k`.
    pub fn ghost(&self, a: R, k: f32, f: impl FnOnce()) {
        if k >= 1. { return f() }
        let p = D2D1_LAYER_PARAMETERS1 { contentBounds: a.d2d(), maskAntialiasMode: D2D1_ANTIALIAS_MODE_ALIASED, maskTransform: Matrix3x2::identity(), opacity: k.max(0.), ..Default::default() };
        unsafe { self.dc.PushLayer(&p, None); f(); self.dc.PopLayer(); }
    }
    pub fn grad(&self, a: R, rad: f32, c0: Col, c1: Col, outline: bool) {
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
    fn put(&self, s: &str, a: R, c: Col, f: &IDWriteTextFormat) {
        let u: Vec<u16> = s.encode_utf16().collect();
        unsafe { self.dc.cast::<ID2D1RenderTarget>().unwrap().DrawText(&u, f, &a.d2d(), &self.brush(c), D2D1_DRAW_TEXT_OPTIONS_CLIP | D2D1_DRAW_TEXT_OPTIONS_ENABLE_COLOR_FONT, DWRITE_MEASURING_MODE_NATURAL) }
    }
    pub fn text(&self, s: &str, a: R, size: f32, weight: u32, c: Col, al: Al) { self.put(s, a, c, &self.g.format(size, weight, al, 0)) }
    pub fn wrap(&self, s: &str, a: R, size: f32, weight: u32, c: Col, al: Al) { self.put(s, a, c, &self.g.format(size, weight, al, 2)) }
    pub fn icon(&self, ch: char, a: R, size: f32, c: Col) { self.put(&ch.to_string(), a, c, &self.g.format(size, 400, Al::C, 1)) }
    pub fn bitmap(&self, p: &Pix) -> Option<ID2D1Bitmap1> {
        unsafe {
            let pr = D2D1_BITMAP_PROPERTIES1 { pixelFormat: D2D1_PIXEL_FORMAT { format: DXGI_FORMAT_B8G8R8A8_UNORM, alphaMode: D2D1_ALPHA_MODE_PREMULTIPLIED }, dpiX: 96., dpiY: 96., ..Default::default() };
            self.dc.CreateBitmap(D2D_SIZE_U { width: p.w, height: p.h }, Some(p.data.as_ptr() as _), p.w * 4, &pr).ok()
        }
    }
    pub fn image(&self, p: &Pix, a: R, rad: f32) {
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
        unsafe {
            let st = [D2D1_GRADIENT_STOP { position: 0., color: c0 }, D2D1_GRADIENT_STOP { position: 1., color: c1 }];
            let rt: ID2D1RenderTarget = self.dc.cast().unwrap();
            let Ok(s) = rt.CreateGradientStopCollection(&st, D2D1_GAMMA_2_2, D2D1_EXTEND_MODE_CLAMP) else { return };
            let p = D2D1_LINEAR_GRADIENT_BRUSH_PROPERTIES { startPoint: Vector2 { X: a.x, Y: a.y }, endPoint: Vector2 { X: a.x + a.w, Y: a.y } };
            if let Ok(b) = rt.CreateLinearGradientBrush(&p, None, &s) { self.dc.FillRoundedRectangle(&D2D1_ROUNDED_RECT { rect: a.d2d(), radiusX: rad, radiusY: rad }, &b) }
        }
    }
    pub fn line(&self, a: R, rad: f32, w: f32, c: Col) {
        unsafe { self.dc.DrawRoundedRectangle(&D2D1_ROUNDED_RECT { rect: a.d2d(), radiusX: rad, radiusY: rad }, &self.brush(c), w, None) }
    }
    /// Umple `a` cu imaginea, taind ce e in plus, ca sa nu se turteasca.
    pub fn cover(&self, p: &Pix, a: R, rad: f32, alpha: f32) {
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
        let Some(b) = self.bitmap(p) else { return };
        let a = r(a.x + a.w * (1. - q) / 2., a.y + a.h * (1. - q) / 2., a.w * q, a.h * q);
        unsafe { self.dc.DrawBitmap(&b, Some(&a.d2d()), alpha, D2D1_INTERPOLATION_MODE_HIGH_QUALITY_CUBIC, None, None) }
    }
    /// Grafic care curge spre stanga: ce e acum sta in dreapta. `keep`: cate valori incap; `top`: cat inseamna plin.
    pub fn graph(&self, v: &[f32], keep: usize, a: R, top: f32, c: Col) {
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
        let Some(p) = self.path(v, keep, a, top, false) else { return };
        unsafe {
            // colturi rotunjite: un varf ascutit ar iesi din chenar
            let mut m = self.g.line.borrow_mut();
            let s = D2D1_STROKE_STYLE_PROPERTIES { lineJoin: D2D1_LINE_JOIN_ROUND, startCap: D2D1_CAP_STYLE_ROUND, endCap: D2D1_CAP_STYLE_ROUND, ..Default::default() };
            if m.is_none() { *m = self.dc.GetFactory().and_then(|f| f.CreateStrokeStyle(&s, None)).ok() }
            self.dc.DrawGeometry(&p, &self.brush(c), 1.5, m.as_ref())
        }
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

/// Cat de inchisa vrei sticla: 0 normal, 1 mai limpede, 2 mai inchis.
pub static GLASS: std::sync::atomic::AtomicU8 = std::sync::atomic::AtomicU8::new(0);

pub struct Glass {
    pub hwnd: HWND,
    _target: DesktopWindowTarget,
    shift: ContainerVisual,
    pub body: ContainerVisual,
    clip: RectangleClip,
    back: SpriteVisual,
    face: SpriteVisual,
    surf: CompositionDrawingSurface,
    pub w: f32,
    pub h: f32,
    pub s: f32,
    /// cat e sticla mutata spre dreapta in fereastra ei, in pixeli
    pub ox: i32,
    cap: f32,
    rad: f32,
    /// spatiu gol deasupra sticlei, ca sa aiba de unde aluneca
    pub pad: f32,
    /// la fel, sub sticla
    pub foot: f32,
    /// fara blur de la Windows lasam sticla doar semitransparenta
    blur: bool,
    /// cat de inchis e voalul
    pub veil: f32,
    pub hits: Vec<(R, Act)>,
    pub hover: Option<Act>,
    pub shown: Cell<bool>,
    pub tint: Option<u32>,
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
            body.Children()?.InsertAtTop(&back)?;
            body.Children()?.InsertAtTop(&face)?;
            let mut gl = Glass { hwnd, _target: target, shift, ox: 0, cap: 0., body, clip, back, face, surf, w: 0., h: 0., s, rad, pad: 0., foot: 0., blur: true, veil: 0.60, hits: vec![], hover: None, shown: Cell::new(false), tint: None };
            gl.size(w, h)?;
            Ok(gl)
        }
    }
    /// Fereastra maximizata are colturi drepte.
    pub fn round(&mut self, rad: f32) { if self.rad != rad { self.rad = rad; let (w, h) = (self.w, self.h); let _ = self.stretch(w, h); } }
    pub fn set_blur(&mut self, on: bool) { self.blur = on; let _ = self.back.SetIsVisible(on); }
    pub fn px(&self) -> (i32, i32) { ((self.w * self.s).ceil() as i32, (self.h * self.s).ceil() as i32) }
    pub fn size(&mut self, w: f32, h: f32) -> Result<()> {
        if self.w == w && self.h == h { return Ok(()) }
        self.cap = 0.;
        self.stretch(w, h)
    }
    /// Ca `size`, dar suprafata de desen se reface numai cand nu mai incape; bun pentru fiecare cadru.
    pub fn stretch(&mut self, w: f32, h: f32) -> Result<()> {
        if w > self.cap || h != self.h {
            self.cap = w;
            unsafe { self.surf.cast::<ICompositionDrawingSurfaceInterop>()?.Resize(SIZE { cx: (w * self.s).ceil() as i32, cy: (h * self.s).ceil() as i32 })?; }
        }
        self.w = w; self.h = h;
        let (pw, ph) = self.px();
        self.face.SetSize(Vector2 { X: (self.cap * self.s).ceil(), Y: ph as f32 })?;
        let v = Vector2 { X: pw as f32, Y: ph as f32 };
        self.body.SetSize(v)?; self.back.SetSize(v)?;
        self.clip.SetLeft(0.5)?; self.clip.SetTop(0.5)?; self.clip.SetRight(v.X - 0.5)?; self.clip.SetBottom(v.Y - 0.5)?;
        let q = Vector2 { X: self.rad * self.s - 0.5, Y: self.rad * self.s - 0.5 };
        self.clip.SetTopLeftRadius(q)?; self.clip.SetTopRightRadius(q)?; self.clip.SetBottomLeftRadius(q)?; self.clip.SetBottomRightRadius(q)?;
        Ok(())
    }
    /// Pe un monitor cu alta scara.
    pub fn scale(&mut self, s: f32) {
        if self.s == s { return }
        self.s = s; self.cap = 0.;
        let (w, h) = (self.w, self.h);
        if w > 0. { let _ = self.stretch(w, h); }
    }
    /// Sticla sta la mijlocul unei ferestre mai late, care nu se misca.
    pub fn center(&mut self, win: i32, rest: bool) {
        self.ox = (win - self.px().0) / 2;
        let x = if rest { self.ox as f32 } else { (win as f32 - self.w * self.s) / 2. };
        let _ = self.shift.SetOffset(Vector3 { X: x, Y: 0., Z: 0. });
    }
    /// Taie fereastra la latimea `w` din mijloc, ca marginile goale sa nu fure clicuri de alaturi.
    pub fn trim(&self, win: i32, w: f32) {
        let w = (w * self.s).ceil() as i32;
        let x = (win - w) / 2;
        unsafe { SetWindowRgn(self.hwnd, Some(CreateRectRgn(x, 0, x + w, ((self.h + self.pad + self.foot) * self.s).ceil() as i32)), false); }
    }
    /// Unde e sticla pe ecran.
    pub fn rect(&self) -> RECT {
        let mut w = RECT::default();
        unsafe { let _ = GetWindowRect(self.hwnd, &mut w); }
        if self.ox != 0 { w.left += self.ox; w.right = w.left + self.px().0 }
        w
    }
    /// Din coordonatele mesajului de mouse in cele de desen.
    pub fn pt(&self, l: isize) -> (f32, f32) { (((l as i16) as i32 - self.ox) as f32 / self.s, ((l >> 16) as i16) as f32 / self.s - self.pad) }
    pub fn draw(&mut self, g: &Gfx, f: impl FnOnce(&Ctx)) {
        // proba fara ecran: fiecare fereastra, meniu sau intrebare ajunge intr-un fisier
        #[cfg(feature = "probe")]
        if let Ok(p) = std::env::var("ABUR_POZE") { self.hits = self.dump(g, &format!("{p}{:x}", self.hwnd.0 as usize), f); return }
        let go = || -> Result<Vec<(R, Act)>> {
            unsafe {
                let it: ICompositionDrawingSurfaceInterop = self.surf.cast()?;
                let mut off = POINT::default();
                let dc: ID2D1DeviceContext = it.BeginDraw(None, &mut off)?;
                dc.SetDpi(96. * self.s, 96. * self.s);
                dc.SetTransform(&Matrix3x2::translation(off.x as f32 / self.s, off.y as f32 / self.s));
                dc.SetTextAntialiasMode(D2D1_TEXT_ANTIALIAS_MODE_GRAYSCALE);
                dc.Clear(None);
                let hits = self.paint(g, dc, f);
                it.EndDraw()?;
                Ok(hits)
            }
        };
        match go() { Ok(h) => self.hits = h, Err(e) => crate::log(&format!("desen: {e}")) }
    }
    /// Ca `draw`, dar reface doar bucata `a`; bun pentru liste care curg.
    pub fn draw_in(&mut self, g: &Gfx, a: R, f: impl FnOnce(&Ctx)) {
        let go = || -> Result<Vec<(R, Act)>> {
            unsafe {
                let it: ICompositionDrawingSurfaceInterop = self.surf.cast()?;
                let mut off = POINT::default();
                let px = RECT { left: (a.x * self.s).floor() as i32, top: (a.y * self.s).floor() as i32, right: ((a.x + a.w) * self.s).ceil() as i32, bottom: ((a.y + a.h) * self.s).ceil() as i32 };
                let dc: ID2D1DeviceContext = it.BeginDraw(Some(&px), &mut off)?;
                dc.SetDpi(96. * self.s, 96. * self.s);
                dc.SetTransform(&Matrix3x2::translation((off.x - px.left) as f32 / self.s, (off.y - px.top) as f32 / self.s));
                dc.SetTextAntialiasMode(D2D1_TEXT_ANTIALIAS_MODE_GRAYSCALE);
                let at = |v: i32| v as f32 / self.s;
                dc.PushAxisAlignedClip(&D2D_RECT_F { left: at(px.left), top: at(px.top), right: at(px.right), bottom: at(px.bottom) }, D2D1_ANTIALIAS_MODE_ALIASED);
                dc.Clear(None);
                let hits = self.paint(g, dc.clone(), f);
                dc.PopAxisAlignedClip();
                it.EndDraw()?;
                Ok(hits)
            }
        };
        match go() { Ok(h) => self.hits = h, Err(e) => crate::log(&format!("desen partial: {e}")) }
    }
    /// Elibereaza suprafata de desen cat fereastra e ascunsa.
    pub fn free(&mut self) {
        if let Ok(i) = self.surf.cast::<ICompositionDrawingSurfaceInterop>() { unsafe { let _ = i.Resize(SIZE { cx: 1, cy: 1 }); } }
        self.cap = 0.; self.w = 0.; self.h = 0.;
    }
    fn paint(&self, g: &Gfx, dc: ID2D1DeviceContext, f: impl FnOnce(&Ctx)) -> Vec<(R, Act)> {
                let c = Ctx { g, dc, hover: self.hover, hits: Default::default(), tint: Default::default() };
                let all = r(0., 0., self.w, self.h);
                // voal inchis pentru lizibilitate, apoi lumina de sus si muchia sticlei
                let veil = (self.veil * [1., 0.6, 1.5][GLASS.load(std::sync::atomic::Ordering::Relaxed).min(2) as usize]).min(0.92);
                c.fill(all, self.rad, rgb(0x0d1017, if self.blur { veil } else { veil.max(0.68) }));
                if let Some(t) = self.tint { c.grad(all, self.rad, rgb(t, 0.30), rgb(t, 0.06), false) }
                c.grad(all, self.rad, rgb(0xffffff, 0.09), rgb(0xffffff, 0.015), false);
                c.grad(all.inset(0.5), self.rad - 0.5, rgb(0xffffff, 0.38), rgb(0xffffff, 0.09), true);
                f(&c);
                c.hits.into_inner()
    }
    /// Doar pentru probe: deseneaza intr-un fisier brut BGRA.
    #[cfg(feature = "probe")]
    pub fn dump(&self, g: &Gfx, path: &str, f: impl FnOnce(&Ctx)) -> Vec<(R, Act)> {
        unsafe {
            let dc = g.d2d.CreateDeviceContext(D2D1_DEVICE_CONTEXT_OPTIONS_NONE).unwrap();
            let (w, h) = (self.w as u32 * 2, self.h as u32 * 2);
            let mut pr = D2D1_BITMAP_PROPERTIES1 { pixelFormat: D2D1_PIXEL_FORMAT { format: DXGI_FORMAT_B8G8R8A8_UNORM, alphaMode: D2D1_ALPHA_MODE_PREMULTIPLIED }, dpiX: 96., dpiY: 96., bitmapOptions: D2D1_BITMAP_OPTIONS_TARGET, ..Default::default() };
            let t = dc.CreateBitmap(D2D_SIZE_U { width: w, height: h }, None, 0, &pr).unwrap();
            dc.SetTarget(&t); dc.SetDpi(192., 192.); dc.BeginDraw(); dc.Clear(None);
            dc.SetTextAntialiasMode(D2D1_TEXT_ANTIALIAS_MODE_GRAYSCALE);
            let hits = self.paint(g, dc.clone(), f);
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
        let h = h + ((self.pad + self.foot) * self.s) as i32;
        unsafe { let _ = SetWindowPos(self.hwnd, Some(after), x, y, w, h, SWP_NOACTIVATE | SWP_NOOWNERZORDER); }
    }
    pub fn show(&self, on: bool) {
        if self.shown.replace(on) != on { unsafe { let _ = ShowWindow(self.hwnd, if on { SW_SHOWNOACTIVATE } else { SW_HIDE }); } }
    }
    /// Animatia ruleaza in DWM, nu in procesul nostru.
    pub fn slide(&self, g: &Gfx, from: f32, to: f32, ms: i64) -> Result<()> {
        let e = g.comp.CreateCubicBezierEasingFunction(Vector2 { X: 0.16, Y: 1. }, Vector2 { X: 0.3, Y: 1. })?;
        let a = g.comp.CreateVector3KeyFrameAnimation()?;
        a.InsertKeyFrame(0., Vector3 { X: 0., Y: from * self.s, Z: 0. })?;
        a.InsertKeyFrameWithEasingFunction(1., Vector3 { X: 0., Y: to * self.s, Z: 0. }, &e)?;
        a.SetDuration(windows::Foundation::TimeSpan { Duration: ms * 10_000 })?;
        self.body.StartAnimation(h!("Offset"), &a)
    }
    pub fn fade(&self, g: &Gfx, ms: i64) -> Result<()> {
        let a = g.comp.CreateScalarKeyFrameAnimation()?;
        a.InsertKeyFrame(0., 0.)?; a.InsertKeyFrame(1., 1.)?;
        a.SetDuration(windows::Foundation::TimeSpan { Duration: ms * 10_000 })?;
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
        let t = windows::Foundation::TimeSpan { Duration: ms * 10_000 };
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
                f(&Ctx { g, dc, hover: None, hits: Default::default(), tint: Default::default() });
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
pub fn secs(ms: i64) -> windows::Foundation::TimeSpan { windows::Foundation::TimeSpan { Duration: ms * 10_000 } }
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
        s.SetStrokeBrush(&c.CreateColorBrushWithColor(windows::UI::Color { A: 255, R: 0x8f, G: 0xc7, B: 0xff })?)?;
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
            k.SetDuration(windows::Foundation::TimeSpan { Duration: if glide { 1_700_000 } else { 10_000 } })?;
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
    pub fn new(on: HWND, ms: i64) -> Result<Pics> {
        unsafe {
            let dev: IDCompositionDesktopDevice = DCompositionCreateDevice3(None)?;
            let t = dev.CreateTargetForHwnd(on, true)?;
            let root = dev.CreateVisual()?;
            t.SetRoot(&root)?;
            // apar odata cu sticla
            if ms > 0 { if let Ok(v) = root.cast::<IDCompositionVisual3>() {
                let a = dev.CreateAnimation()?;
                let d = ms as f64 / 1000.;
                a.AddCubic(0., 0., (1. / d) as f32, 0., 0.)?; a.End(d, 1.)?;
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
}
impl Drop for Pics {
    fn drop(&mut self) { unsafe { let _ = self.root.RemoveAllVisuals(); let _ = self.dev.Commit(); for i in &self.ids { let _ = DwmUnregisterThumbnail(*i); } } }
}
