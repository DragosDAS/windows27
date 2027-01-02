//! Poze si texte: cea copiata (o captura, „Copy image” din browser) devine fisier la Ctrl+V; cele de pe disc se
//! citesc aici pentru previzualizare.
use super::load::{self, Msg};
use super::post;
use super::work::{Back, Out};
use crate::gfx::Pix;
use std::io::Write;
use std::path::{Path, PathBuf};
use windows::core::*;
use windows::Win32::Foundation::*;
use windows::Win32::Graphics::Imaging::*;
use windows::Win32::System::Com::*;
use windows::Win32::System::DataExchange::*;
use windows::Win32::System::Memory::*;
use windows::Win32::System::Ole::*;
use windows::Win32::System::SystemInformation::GetLocalTime;
use windows::Win32::UI::Shell::SHCreateMemStream;

pub enum Shot { Png(Vec<u8>), Bmp(Vec<u8>) }

fn kind() -> u32 { unsafe { RegisterClipboardFormatW(w!("PNG")) } }
/// Se poate lipi ca poza? Un tabel sau un text formatat vine si el cu o poza a lui; pe acela nu-l luam.
pub fn there() -> bool {
    unsafe {
        let has = |f: u32| IsClipboardFormatAvailable(f).is_ok();
        !has(CF_HDROP.0 as u32) && (has(kind()) || has(CF_DIB.0 as u32)) && !(has(CF_UNICODETEXT.0 as u32) && has(RegisterClipboardFormatW(w!("Rich Text Format"))))
    }
}
pub fn grab(h: HWND) -> Option<Shot> {
    unsafe {
        OpenClipboard(Some(h)).ok()?;
        let s = held(usize::MAX);
        let _ = CloseClipboard();
        s
    }
}
/// Poza dintr-un clipboard deja deschis, daca nu trece de `most` octeti.
pub fn held(most: usize) -> Option<Shot> {
    unsafe {
        let take = |f: u32| -> Option<Vec<u8>> {
            let g = HGLOBAL(GetClipboardData(f).ok()?.0);
            if GlobalSize(g) > most { return None }
            let p = GlobalLock(g) as *const u8;
            if p.is_null() { return None }
            let v = std::slice::from_raw_parts(p, GlobalSize(g)).to_vec();
            let _ = GlobalUnlock(g);
            Some(v)
        };
        take(kind()).filter(|v| v.starts_with(b"\x89PNG")).map(|mut v| {
            // memoria din clipboard e rotunjita in sus; fisierul se termina la IEND
            if let Some(i) = v.windows(4).rposition(|w| w == b"IEND") { v.truncate(i + 8) }
            Shot::Png(v)
        }).or_else(|| take(CF_DIB.0 as u32).and_then(|d| bmp(&d)).map(Shot::Bmp))
    }
}
/// Poza din clipboard e un BMP fara inceput; i-l punem la loc.
fn bmp(d: &[u8]) -> Option<Vec<u8>> {
    let n = |i: usize| Some(u32::from_le_bytes(d.get(i..i + 4)?.try_into().ok()?));
    let (head, bits, kind, used) = (n(0)?, n(12)? >> 16, n(16)?, n(32)?);
    if head < 40 { return None }
    let masks = if head == 40 { match kind { 3 => 12, 6 => 16, _ => 0 } } else { 0 };
    let colors = if used > 0 { used } else if bits <= 8 { 1 << bits } else { 0 };
    let at = 14 + head.checked_add(masks)?.checked_add(colors.checked_mul(4)?)?;
    if at as usize > d.len() + 14 { return None }
    Some([b"BM".as_slice(), &(d.len() as u32 + 14).to_le_bytes(), &[0; 4], &at.to_le_bytes(), d].concat())
}
unsafe fn to_png(v: &[u8]) -> Result<Vec<u8>> {
    let f = wic()?;
    let s = SHCreateMemStream(Some(v)).ok_or(E_OUTOFMEMORY)?;
    let d = f.CreateDecoderFromStream(&s, std::ptr::null(), WICDecodeMetadataCacheOnDemand)?.GetFrame(0)?;
    let c = f.CreateFormatConverter()?;
    c.Initialize(&d, &GUID_WICPixelFormat24bppBGR, WICBitmapDitherTypeNone, None, 0., WICBitmapPaletteTypeCustom)?;
    pack(&f, &c.cast()?)
}
/// Pixelii fara transparenta, ca PNG.
pub fn png(p: &Pix) -> Result<Vec<u8>> {
    unsafe {
        let f = wic()?;
        let b = f.CreateBitmapFromMemory(p.w, p.h, &GUID_WICPixelFormat32bppBGR, p.w * 4, &p.data)?;
        let c = f.CreateFormatConverter()?;
        c.Initialize(&b, &GUID_WICPixelFormat24bppBGR, WICBitmapDitherTypeNone, None, 0., WICBitmapPaletteTypeCustom)?;
        pack(&f, &c.cast()?)
    }
}
unsafe fn pack(f: &IWICImagingFactory, c: &IWICBitmapSource) -> Result<Vec<u8>> {
    let out = SHCreateMemStream(None).ok_or(E_OUTOFMEMORY)?;
    let e = f.CreateEncoder(&GUID_ContainerFormatPng, std::ptr::null())?;
    e.Initialize(&out, WICBitmapEncoderNoCache)?;
    let mut p = None;
    e.CreateNewFrame(&mut p, std::ptr::null_mut())?;
    let p = p.ok_or(E_FAIL)?;
    p.Initialize(None)?;
    p.WriteSource(c, std::ptr::null())?;
    p.Commit()?;
    e.Commit()?;
    let mut n = 0;
    out.Seek(0, STREAM_SEEK_END, Some(&mut n))?;
    out.Seek(0, STREAM_SEEK_SET, None)?;
    let mut v = vec![0u8; n as usize];
    out.Read(v.as_mut_ptr() as _, n as u32, None).ok()?;
    Ok(v)
}
/// Ca PNG, oricum ar fi venit.
pub fn packed(s: Shot) -> Option<Vec<u8>> { match s { Shot::Png(v) => Some(v), Shot::Bmp(v) => unsafe { to_png(&v) }.ok() } }
fn write(to: &Path, s: Shot) -> std::io::Result<PathBuf> {
    let v = match s { Shot::Png(v) => v, Shot::Bmp(v) => unsafe { to_png(&v) }.map_err(std::io::Error::other)? };
    let t = unsafe { GetLocalTime() };
    let n = format!("Image {}-{:02}-{:02} {:02}.{:02}", t.wYear, t.wMonth, t.wDay, t.wHour, t.wMinute);
    keep(to, &n, &v)
}
/// Un PNG nou in `to`; daca numele e luat, primeste un numar.
pub fn keep(to: &Path, n: &str, v: &[u8]) -> std::io::Result<PathBuf> {
    for i in 1.. {
        let p = to.join(if i == 1 { format!("{n}.png") } else { format!("{n} ({i}).png") });
        match std::fs::OpenOptions::new().write(true).create_new(true).open(&p) {
            Ok(mut f) => return match f.write_all(v) { Ok(_) => Ok(p), Err(e) => { drop(f); let _ = std::fs::remove_file(&p); Err(e) } },
            Err(e) if e.kind() == std::io::ErrorKind::AlreadyExists => continue,
            Err(e) => return Err(e),
        }
    }
    unreachable!()
}
pub fn save(to: PathBuf, s: Shot) {
    load::shell(move || post(Msg::Done(match write(&to, s) {
        Ok(p) => Out { back: vec![Back::Drop(p.clone())], made: vec![p], ..Default::default() },
        Err(e) => Out { fail: Some(match e.raw_os_error() { Some(5) => "Windows won't let you save files here.".into(), Some(39 | 112) => "Couldn't save the picture. The drive is full.".into(), _ => format!("Couldn't save the picture ({e}).") }), ..Default::default() },
    })))
}

// ---------- citit, pentru previzualizare ----------
unsafe fn wic() -> Result<IWICImagingFactory> { CoCreateInstance(&CLSID_WICImagingFactory, None, CLSCTX_INPROC_SERVER) }
/// Poza intreaga, asezata drept si micsorata cat sa incapa in `room` (pixeli); niciodata marita. Si marimea ei adevarata.
pub fn open(p: &Path, room: (u32, u32)) -> Result<(Pix, (u32, u32))> {
    unsafe {
        let (f, n) = (wic()?, crate::sys::wide(&p.to_string_lossy()));
        let d = f.CreateDecoderFromFilename(PCWSTR(n.as_ptr()), None, GENERIC_READ, WICDecodeMetadataCacheOnDemand)?;
        // un .ico are mai multe marimi: cea mai mare
        let z = |i: u32| d.GetFrame(i).and_then(|f| { let (mut w, mut h) = (0, 0); f.GetSize(&mut w, &mut h)?; Ok(w as u64 * h as u64) }).unwrap_or(0);
        let best = if d.GetContainerFormat()? == GUID_ContainerFormatIco { (0..d.GetFrameCount()?).max_by_key(|i| z(*i)).unwrap_or(0) } else { 0 };
        fit(&f, &d.GetFrame(best)?, room)
    }
}
/// La fel, dintr-un sir de octeti deja deschis (o pagina de PDF).
pub fn stream(s: &IStream, room: (u32, u32)) -> Result<(Pix, (u32, u32))> { unsafe { let f = wic()?; fit(&f, &f.CreateDecoderFromStream(s, std::ptr::null(), WICDecodeMetadataCacheOnDemand)?.GetFrame(0)?, room) } }
unsafe fn fit(f: &IWICImagingFactory, d: &IWICBitmapFrameDecode, (rw, rh): (u32, u32)) -> Result<(Pix, (u32, u32))> {
    let (mut w, mut h) = (0, 0);
    d.GetSize(&mut w, &mut h)?;
    if w == 0 || h == 0 { return Err(E_FAIL.into()) }
    // telefoanele scriu poza culcata si noteaza separat cum se tine
    let turn = d.GetMetadataQueryReader().and_then(|q| { let mut v = Default::default(); q.GetMetadataByName(w!("System.Photo.Orientation"), &mut v)?; u16::try_from(&v) }).unwrap_or(1);
    let (sw, sh) = if turn >= 5 { (h, w) } else { (w, h) };
    let k = (rw as f64 / sw as f64).min(rh as f64 / sh as f64).min(1.);
    let (tw, th) = (((w as f64 * k).round() as u32).max(1), ((h as f64 * k).round() as u32).max(1));
    let plain = |s: &IWICBitmapSource| -> Result<IWICBitmapSource> { let c = f.CreateFormatConverter()?; c.Initialize(s, &GUID_WICPixelFormat32bppPBGRA, WICBitmapDitherTypeNone, None, 0., WICBitmapPaletteTypeCustom)?; c.cast() };
    let small = |s: &IWICBitmapSource| -> Result<IWICBitmapSource> { if (tw, th) == (w, h) { return Ok(s.clone()) } let c = f.CreateBitmapScaler()?; c.Initialize(s, tw, th, WICBitmapInterpolationModeHighQualityCubic)?; c.cast() };
    let s: IWICBitmapSource = d.cast()?;
    // un JPEG se poate citi direct mai mic; la cele cu paleta, culorile trebuie aflate inainte de micsorare
    let mut s = if d.GetPixelFormat()? == GUID_WICPixelFormat24bppBGR { plain(&small(&s)?)? } else { small(&plain(&s)?)? };
    let (mut ow, mut oh) = (tw, th);
    if (2..=8).contains(&turn) {
        let b = f.CreateBitmapFromSource(&s, WICBitmapCacheOnLoad)?;
        let r = f.CreateBitmapFlipRotator()?;
        let (a, x, y) = (WICBitmapTransformRotate90.0, WICBitmapTransformFlipHorizontal.0, WICBitmapTransformFlipVertical.0);
        r.Initialize(&b, WICBitmapTransformOptions(match turn { 2 => x, 3 => WICBitmapTransformRotate180.0, 4 => y, 5 => a | x, 6 => a, 7 => WICBitmapTransformRotate270.0 | x, _ => WICBitmapTransformRotate270.0 }))?;
        if turn >= 5 { (ow, oh) = (th, tw) }
        s = r.cast()?;
    }
    let mut data = vec![0u8; (ow * oh * 4) as usize];
    s.CopyPixels(std::ptr::null(), ow * 4, &mut data)?;
    Ok((Pix { w: ow, h: oh, data }, (sw, sh)))
}
/// Un desen inchis la culoare pe fundal gol nu s-ar vedea pe sticla.
pub fn dim(p: &Pix) -> bool {
    let (mut gone, mut sum, mut n) = (0u64, 0u64, 0u64);
    for c in p.data.chunks_exact(4).step_by(13) { let a = c[3] as u64; if a < 128 { gone += 1 } else { sum += (c[0] as u64 * 29 + c[1] as u64 * 150 + c[2] as u64 * 77) / a; n += 1 } }
    gone * 20 > gone + n && (n == 0 || sum / n < 90)
}
/// O pagina de PDF si cate sunt.
pub fn page(p: &Path, n: u32, room: (u32, u32)) -> Result<(Pix, u32)> {
    use windows::Data::Pdf::*;
    use windows::Storage::{StorageFile, Streams::InMemoryRandomAccessStream};
    let f = StorageFile::GetFileFromPathAsync(&HSTRING::from(p.as_os_str()))?.join()?;
    let d = PdfDocument::LoadFromFileAsync(&f)?.join()?;
    let all = d.PageCount()?;
    let g = d.GetPage(n.min(all.saturating_sub(1)))?;
    let z = g.Size()?;
    let k = (room.0 as f32 / z.Width.max(1.)).min(room.1 as f32 / z.Height.max(1.));
    let (o, s) = (PdfPageRenderOptions::new()?, InMemoryRandomAccessStream::new()?);
    o.SetDestinationWidth((z.Width * k) as u32)?;
    o.SetDestinationHeight((z.Height * k) as u32)?;
    // BMP: nu se mai pierde vremea cu impachetatul
    o.SetBitmapEncoderId(GUID::from_u128(0x69be8bb4_d66d_47c8_865a_ed1589433782))?;
    g.RenderWithOptionsToStreamAsync(&s, &o)?.join()?;
    let s: IStream = unsafe { windows::Win32::System::WinRT::CreateStreamOverRandomAccessStream(&s)? };
    Ok((stream(&s, room)?.0, all))
}
/// Textul unui fisier, daca e text: inceputul lui (64 KB) si daca mai urmeaza.
pub fn words(p: &Path) -> Option<(String, bool)> {
    use std::io::Read;
    const MAX: usize = 64 << 10;
    let f = std::fs::File::open(p).ok()?;
    let mut v = vec![];
    f.take(MAX as u64 + 1).read_to_end(&mut v).ok()?;
    let more = v.len() > MAX;
    v.truncate(MAX);
    text_of(&v, more).map(|t| (t, more))
}
fn text_of(v: &[u8], more: bool) -> Option<String> {
    let wide = |v: &[u8], big: bool| String::from_utf16_lossy(&v.chunks_exact(2).map(|c| if big { u16::from_be_bytes([c[0], c[1]]) } else { u16::from_le_bytes([c[0], c[1]]) }).collect::<Vec<_>>());
    if let Some(v) = v.strip_prefix(b"\xEF\xBB\xBF") { return Some(String::from_utf8_lossy(v).into()) }
    if let Some(v) = v.strip_prefix(b"\xFF\xFE") { return Some(wide(v, false)) }
    if let Some(v) = v.strip_prefix(b"\xFE\xFF") { return Some(wide(v, true)) }
    let nul = v.iter().filter(|b| **b == 0).count();
    if nul > 0 {
        // UTF-16 fara semn la inceput: din doi in doi octeti, unul e zero
        let odd = v.iter().skip(1).step_by(2).filter(|b| **b == 0).count();
        return (nul == odd && odd * 5 > v.len() * 2).then(|| wide(v, false));
    }
    match std::str::from_utf8(v) {
        Ok(t) => Some(t.into()),
        // taiat la mijlocul unei litere
        Err(e) if more && e.valid_up_to() + 4 > v.len() => Some(String::from_utf8_lossy(&v[..e.valid_up_to()]).into()),
        Err(_) => unsafe {
            use windows::Win32::Globalization::*;
            if v.iter().filter(|b| **b < 32 && !matches!(**b, 9 | 10 | 12 | 13 | 27)).count() * 50 > v.len() { return None }
            let mut o = vec![0u16; v.len()];
            let n = MultiByteToWideChar(CP_ACP, MULTI_BYTE_TO_WIDE_CHAR_FLAGS(0), v, Some(&mut o));
            Some(String::from_utf16_lossy(&o[..n.max(0) as usize]))
        }
    }
}
/// Randurile asa cum incap pe ecran, la `cols` litere: se rup la spatiu, daca se poate.
pub fn rows(t: &str, cols: usize) -> Vec<String> {
    let mut out = vec![];
    for l in t.lines() {
        let mut c: Vec<char> = vec![];
        for x in l.chars() { if x == '\t' { let n = 4 - c.len() % 4; c.extend(std::iter::repeat_n(' ', n)) } else if !x.is_control() { c.push(x) } }
        let mut a = 0;
        while c.len() - a > cols {
            let b = (a + cols / 2..a + cols).rev().find(|i| c[*i] == ' ').map_or(a + cols, |i| i + 1);
            out.push(c[a..b].iter().collect::<String>().trim_end().to_string());
            a = b;
        }
        out.push(c[a..].iter().collect());
    }
    out
}
#[cfg(test)]
mod test {
    #[test]
    fn bmp_head() {
        // 2x1, 32 de biti cu masti: antet de 40 + 12 octeti de masti + 8 de pixeli
        let mut d = vec![0u8; 60];
        d[0] = 40; d[4] = 2; d[8] = 1; d[12] = 1; d[14] = 32; d[16] = 3;
        let b = super::bmp(&d).unwrap();
        assert_eq!((&b[..2], u32::from_le_bytes(b[10..14].try_into().unwrap()), b.len()), (b"BM".as_slice(), 66, 74));
        d[16] = 0; d[14] = 8;
        assert!(super::bmp(&d).is_none());
        assert!(super::bmp(&[12, 0, 0, 0]).is_none());
    }
    #[test]
    fn text() {
        let t = super::text_of;
        assert_eq!(t(b"abc", false).as_deref(), Some("abc"));
        assert_eq!(t(b"\xFF\xFEa\0b\0", false).as_deref(), Some("ab"));
        assert_eq!(t(b"a\0b\0c\0", false).as_deref(), Some("abc"));
        assert_eq!(t("ță".as_bytes().split_last().unwrap().1, true).as_deref(), Some("ț"));
        assert!(t(b"MZ\x90\0\x03\0\0\0\x04", false).is_none());
        assert_eq!(super::rows("ab\tc\n\nunu doi trei", 8), ["ab  c", "", "unu doi", "trei"]);
        assert_eq!(super::rows("abcdefghij", 4), ["abcd", "efgh", "ij"]);
    }
}
