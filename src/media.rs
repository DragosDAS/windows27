//! Ce se aude acum, din orice aplicatie. Firul doarme pana il trezeste Windows.
use crate::app::{post, Ui};
use crate::gfx::Pix;
use std::sync::mpsc::*;
use std::time::Duration;
use windows::core::*;
use windows::Foundation::TypedEventHandler;
use windows::Media::Control::*;
use windows::Win32::Graphics::Imaging::*;
use windows::Win32::System::Com::*;
use windows::Win32::System::SystemInformation::GetSystemTimeAsFileTime;
use windows::Win32::System::WinRT::*;

#[derive(Clone, Default, PartialEq)]
pub struct Now { /** aplicatia din care se aude, asa cum o numeste Windows */ pub src: String, pub title: String, pub artist: String, pub playing: bool, pub pos: i64, pub len: i64, pub at: u64 }
pub enum Cmd { Changed, Session, Toggle, Next, Prev, Seek(i64) }

pub fn start() -> Sender<Cmd> {
    let (tx, rx) = channel();
    let t = tx.clone();
    std::thread::Builder::new().stack_size(256 << 10).spawn(move || { if let Err(e) = run(t, rx) { crate::log(&format!("muzica: {e}")) } }).ok();
    tx
}
type S = GlobalSystemMediaTransportControlsSession;
fn run(tx: Sender<Cmd>, rx: Receiver<Cmd>) -> Result<()> {
    // probele au melodia lor: „aplicatia|titlul|artistul”
    #[cfg(feature = "probe")]
    if let Ok(s) = std::env::var("ABUR_CANTA") {
        let v: Vec<String> = s.split('|').map(Into::into).collect();
        let mut n = Now { src: v[0].clone(), title: v[1].clone(), artist: v[2].clone(), playing: true, len: 200_000, at: crate::app::tick(), ..Default::default() };
        post(Ui::Media(Some(n.clone())));
        for c in rx {
            crate::log(match c { Cmd::Toggle => "MUZICA pauza", Cmd::Next => "MUZICA urmatoarea", Cmd::Prev => "MUZICA cea dinainte", _ => continue });
            if matches!(c, Cmd::Toggle) { n.playing = !n.playing; post(Ui::Media(Some(n.clone()))) }
        }
        return Ok(())
    }
    unsafe { let _ = CoInitializeEx(None, COINIT_MULTITHREADED); }
    let m = GlobalSystemMediaTransportControlsSessionManager::RequestAsync()?.join()?;
    let t = tx.clone();
    m.CurrentSessionChanged(&TypedEventHandler::new(move |_, _| { let _ = t.send(Cmd::Session); Ok(()) }))?;
    let mut ses: Option<(S, [i64; 3])> = None;
    let mut song = (String::new(), String::new());
    let mut had_art = false;
    let _ = tx.send(Cmd::Session);
    while let Ok(mut c) = rx.recv() {
        loop {
            match c {
                Cmd::Session => {
                    if let Some((s, k)) = ses.take() { let _ = s.RemoveMediaPropertiesChanged(k[0]); let _ = s.RemovePlaybackInfoChanged(k[1]); let _ = s.RemoveTimelinePropertiesChanged(k[2]); }
                    if let Ok(s) = m.GetCurrentSession() {
                        let (a, b, d) = (tx.clone(), tx.clone(), tx.clone());
                        let k = [
                            s.MediaPropertiesChanged(&TypedEventHandler::new(move |_, _| { let _ = a.send(Cmd::Changed); Ok(()) }))?,
                            s.PlaybackInfoChanged(&TypedEventHandler::new(move |_, _| { let _ = b.send(Cmd::Changed); Ok(()) }))?,
                            s.TimelinePropertiesChanged(&TypedEventHandler::new(move |_, _| { let _ = d.send(Cmd::Changed); Ok(()) }))?,
                        ];
                        ses = Some((s, k));
                    }
                }
                Cmd::Changed => {}
                ref x => if let Some((s, _)) = &ses {
                    let _ = match x { Cmd::Toggle => s.TryTogglePlayPauseAsync(), Cmd::Next => s.TrySkipNextAsync(), Cmd::Prev => s.TrySkipPreviousAsync(), Cmd::Seek(ms) => s.TryChangePlaybackPositionAsync(ms * 10_000), _ => unreachable!() };
                }
            }
            // evenimentele vin in rafale: le strangem intr-o singura citire
            match rx.recv_timeout(Duration::from_millis(120)) { Ok(n) => c = n, Err(_) => break }
        }
        let Some((s, _)) = &ses else { song = Default::default(); post(Ui::Media(None)); continue };
        let Ok(p) = s.TryGetMediaPropertiesAsync().and_then(|a| a.join()) else { continue };
        let mut n = Now { title: p.Title().unwrap_or_default().to_string(), artist: p.Artist().unwrap_or_default().to_string(), ..Default::default() };
        n.src = s.SourceAppUserModelId().unwrap_or_default().to_string();
        n.playing = s.GetPlaybackInfo().and_then(|i| i.PlaybackStatus()).is_ok_and(|x| x == GlobalSystemMediaTransportControlsSessionPlaybackStatus::Playing);
        if let Ok(t) = s.GetTimelineProperties() {
            n.pos = t.Position().map_or(0, |x| x.Duration / 10_000);
            n.len = t.EndTime().map_or(0, |x| x.Duration / 10_000);
            let upd = t.LastUpdatedTime().map_or(0, |x| x.UniversalTime);
            let f = unsafe { GetSystemTimeAsFileTime() };
            let now = ((f.dwHighDateTime as i64) << 32) | f.dwLowDateTime as i64;
            let d = (now - upd) / 10_000;
            if n.playing && (0..36_000_000).contains(&d) { n.pos = if n.len > 0 { (n.pos + d).min(n.len) } else { n.pos + d } }
        }
        n.at = crate::app::tick();
        let id = (n.title.clone(), n.artist.clone());
        let fresh = id != song;
        if fresh { song = id; had_art = false }
        post(Ui::Media(Some(n)));
        if fresh || !had_art {
            let a = p.Thumbnail().ok().and_then(|t| art(&t).ok());
            had_art = a.is_some();
            if fresh || had_art { post(Ui::Art(a)) }
        }
    }
    Ok(())
}
fn art(t: &windows::Storage::Streams::IRandomAccessStreamReference) -> Result<Pix> {
    unsafe {
        let s = t.OpenReadAsync()?.join()?;
        let s: IStream = CreateStreamOverRandomAccessStream(&s)?;
        let f: IWICImagingFactory = CoCreateInstance(&CLSID_WICImagingFactory, None, CLSCTX_INPROC_SERVER)?;
        let d = f.CreateDecoderFromStream(&s, std::ptr::null(), WICDecodeMetadataCacheOnDemand)?.GetFrame(0)?;
        let (mut w, mut h) = (0, 0);
        d.GetSize(&mut w, &mut h)?;
        let side = w.min(h).max(1);
        let c = f.CreateBitmapClipper()?;
        c.Initialize(&d, &WICRect { X: ((w - side) / 2) as i32, Y: ((h - side) / 2) as i32, Width: side as i32, Height: side as i32 })?;
        let sc = f.CreateBitmapScaler()?;
        sc.Initialize(&c, 176, 176, WICBitmapInterpolationModeFant)?;
        let v = f.CreateFormatConverter()?;
        v.Initialize(&sc, &GUID_WICPixelFormat32bppPBGRA, WICBitmapDitherTypeNone, None, 0., WICBitmapPaletteTypeCustom)?;
        let mut data = vec![0u8; 176 * 176 * 4];
        v.CopyPixels(std::ptr::null(), 176 * 4, &mut data)?;
        Ok(Pix { w: 176, h: 176, data })
    }
}
/// Culoarea dominanta a copertei, cu accent pe pixelii saturati.
pub fn mood(p: &Pix) -> u32 {
    let mut s = [0f32; 4];
    for c in p.data.chunks(4).step_by(7) {
        let (b, g, r) = (c[0] as f32, c[1] as f32, c[2] as f32);
        let w = 4. + r.max(g).max(b) - r.min(g).min(b);
        s[0] += r * w; s[1] += g * w; s[2] += b * w; s[3] += w;
    }
    let q = |i: usize| (s[i] / s[3].max(1.)).clamp(0., 255.) as u32;
    q(0) << 16 | q(1) << 8 | q(2)
}
