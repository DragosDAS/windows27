//! Textul dintr-o poza, citit de Windows. Foloseste limbile instalate in Windows si nu trimite nimic nicaieri.
use crate::gfx::Pix;
use windows::core::*;
use windows::Graphics::Imaging::*;
use windows::Media::Ocr::OcrEngine;
use windows::Storage::Streams::{DataWriter, IBuffer};
use windows::Win32::Foundation::E_FAIL;

/// Litera mica se citeste prost: o poza mica o marim de doua ori.
pub fn read(p: &Pix) -> Result<String> {
    let e = OcrEngine::TryCreateFromUserProfileLanguages()?;
    let most = OcrEngine::MaxImageDimension()?;
    let p = if p.w.max(p.h) * 2 <= most.min(4200) { &twice(p) } else { p };
    if p.w > most || p.h > most || p.w == 0 || p.h == 0 { return Err(E_FAIL.into()) }
    let w = DataWriter::new()?;
    w.WriteBytes(&p.data)?;
    let b: IBuffer = w.DetachBuffer()?;
    let b = SoftwareBitmap::CreateCopyFromBuffer(&b, BitmapPixelFormat::Bgra8, p.w as i32, p.h as i32)?;
    let r = e.RecognizeAsync(&b)?.join()?;
    let mut v = vec![];
    for l in r.Lines()? { v.push(l.Text()?.to_string()) }
    Ok(v.join("\r\n").trim().to_string())
}
/// De doua ori mai mare, cu treceri line intre pixeli.
fn twice(p: &Pix) -> Pix {
    let (w, h) = (p.w as usize, p.h as usize);
    let mut data = vec![0u8; w * h * 16];
    for y in 0..h * 2 { for x in 0..w * 2 {
        let (x0, y0) = (x / 2, y / 2);
        let (x1, y1) = (if x % 2 == 0 { x0.saturating_sub(1) } else { (x0 + 1).min(w - 1) }, if y % 2 == 0 { y0.saturating_sub(1) } else { (y0 + 1).min(h - 1) });
        let to = (y * w * 2 + x) * 4;
        for k in 0..4 {
            let at = |x: usize, y: usize| p.data[(y * w + x) * 4 + k] as u32;
            data[to + k] = ((at(x0, y0) * 9 + at(x1, y0) * 3 + at(x0, y1) * 3 + at(x1, y1) + 8) / 16) as u8;
        }
    } }
    Pix { w: p.w * 2, h: p.h * 2, data }
}

#[cfg(test)]
mod tests {
    use super::*;
    #[test] fn twice_keeps_flat_colors() {
        let p = twice(&Pix { w: 3, h: 2, data: [10, 20, 30, 255].repeat(6) });
        assert_eq!((p.w, p.h, p.data.len()), (6, 4, 96));
        assert!(p.data.chunks(4).all(|c| c == [10, 20, 30, 255]));
    }
    /// Text desenat de noi, ca in aplicatii: marunt, pe fundal inchis si pe fundal deschis.
    #[test] fn reads_what_is_written() {
        use crate::gfx::{r, rgb, Al, Gfx};
        unsafe { let _ = windows::Win32::System::Com::CoInitializeEx(None, windows::Win32::System::Com::COINIT_MULTITHREADED); }
        let g = Gfx::new().unwrap();
        for (back, ink) in [(0x202020, 0xffffff), (0xffffff, 0x101010)] {
            let mut p = g.paint(420, 90, |c| {
                c.fill(r(0., 0., 420., 90.), 0., rgb(back, 1.));
                c.text("Meeting moved to Thursday", r(16., 10., 380., 24.), 15., 400, rgb(ink, 1.), Al::L);
                c.text("Invoice 2048 is ready", r(16., 46., 380., 24.), 15., 400, rgb(ink, 1.), Al::L);
            }).unwrap();
            for c in p.data.chunks_exact_mut(4) { c[3] = 255 }
            // fara nicio limba instalata pentru citit nu avem ce proba
            let Ok(t) = read(&p) else { return eprintln!("no language for reading text") };
            assert_eq!(t, "Meeting moved to Thursday\r\nInvoice 2048 is ready");
        }
    }
}
