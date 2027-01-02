//! Space pe un fisier: se vede mare, pe loc, fara sa pornim alta aplicatie. Poze, clipuri, sunet, text, pagini de PDF.
//! Fereastra nu ia tastele: sagetile trec mai departe prin lista, iar ce se vede vine dupa ele. Inchisa, nu ramane nimic.
use super::ask::{pane, short};
use super::view::{bytes, many, when, w, FAINT, INK};
use super::*;
use std::sync::atomic::AtomicU32;
use std::sync::mpsc::{sync_channel, SendError, SyncSender};
use std::time::{Duration, Instant};
use windows::Foundation::{Size, TimeSpan, TypedEventHandler};
use windows::Media::Core::MediaSource;
use windows::Media::Playback::*;

pub enum Show { /** poza, marimea ei adevarata, are nevoie de fundal deschis */ Pic(Pix, Option<(u32, u32)>, bool), Page(Pix, u32, u32), Text(Vec<String>, bool), /** iconita sau coperta si ce mai e de spus */ Card(Option<Pix>, String), Film(MediaPlayer), Open, Bad }
/// Cererea de acum; firele care lucreaza la una veche se opresc.
static NOW: AtomicU32 = AtomicU32::new(0);

struct Scene { root: ContainerVisual, _t: Vec<Tile> }
struct Text { flow: ContainerVisual, rows: Vec<String>, parts: HashMap<usize, Tile>, knob: Tile, y: f32, to: f32 }
/// `run` si `knob` merg singure, cu o animatie in DWM; noi doar le potrivim cand se schimba ceva. `at`: de cand, de unde, daca merge.
struct Film { m: MediaPlayer, s: MediaPlaybackSession, ctl: Tile, run: SpriteVisual, knob: Tile, _surf: Option<MediaPlayerSurface>, open: bool, sound: bool, lit: bool, at: (Instant, f64, bool), drawn: Option<(u64, bool, bool, Option<usize>)> }
pub struct Peek {
    pub gl: Glass, sh: Shade, stage: ContainerVisual, ent: Ent, id: u32, real: Option<(u32, u32)>, page: Option<(u32, u32)>,
    /// de cand asteptam, daca asteptam
    wait: Option<Instant>, now: Scene, old: Option<(Scene, Instant)>, text: Option<Text>, film: Option<Film>, hot: Option<usize>, down: Option<usize>, moved: Instant,
}
const OPEN: usize = 0;
const SHUT: usize = 1;
const PLAY: usize = 2;
const MUTE: usize = 3;
const SEEK: usize = 4;
const BODY: usize = 5;
const TOP: f32 = 54.;
const PAD: f32 = 14.;
const LINE: f32 = 20.;
const FONT: f32 = 14.;
/// cate randuri de text sunt pe o bucata
const PART: usize = 30;
const CTL: (f32, f32) = (560., 54.);
/// bara de timp: de unde incepe si cat e de lunga
const BAR: (f32, f32) = (108., 344.);

fn fade(g: &Gfx, v: &Visual, on: bool, ms: i64) -> Result<()> {
    let a = g.comp.CreateScalarKeyFrameAnimation()?;
    if on { a.InsertKeyFrame(0., 0.)? }
    a.InsertKeyFrame(1., on as u8 as f32)?;
    a.SetDuration(secs(ms))?;
    v.StartAnimation(h!("Opacity"), &a)
}
/// Afla ce se poate arata. `tx`: fereastra asteapta putin dupa primul raspuns, ca sa se deschida gata plina.
fn find(id: u32, e: Ent, page: u32, room: (u32, u32), cols: usize, mut tx: Option<SyncSender<Show>>) {
    let x = load::ext(&e.name);
    let (sound, pdf) = (!e.dir && load::is_audio(&x), !e.dir && x == "pdf");
    let media = sound || !e.dir && load::is_video(&x);
    let go = move || {
        // sagetile tinute apasate trec peste zeci de fisiere; lucram abia la cel pe care te-ai oprit
        if tx.is_none() && page == 0 { std::thread::sleep(Duration::from_millis(25)) }
        let mut say = |s: Show| {
            if NOW.load(SeqCst) != id { return }
            let s = match tx.take() { Some(t) => match t.send(s) { Ok(_) => return, Err(SendError(s)) => s }, None => s };
            post(Msg::Peek(id, s))
        };
        if NOW.load(SeqCst) != id { return }
        let p = &e.path;
        let icon = |n: &str| Show::Card(load::big(p, 256, true), n.into());
        if e.dir { return say(icon(&load::inside(p).map_or(String::new(), many))) }
        if e.away() || load::cloud(p) { return say(icon("It's only in the cloud. Open it to download it.")) }
        if media {
            if sound { say(Show::Card(load::face(p, 320).0, String::new())) }
            match player(p, id) { Ok((m, s)) => { say(Show::Film(m.clone())); if NOW.load(SeqCst) == id { let _ = m.SetSource(&s); } } Err(_) => say(Show::Bad) }
            return;
        }
        if pdf { if let Ok((i, n)) = pic::page(p, page, room) { return say(Show::Page(i, page, n)) } }
        if let Ok((i, z)) = pic::open(p, room) { let d = pic::dim(&i); return say(Show::Pic(i, Some(z), d)) }
        if !matches!(x.as_str(), "rtf" | "svg") { if let Some((t, more)) = pic::words(p) { return say(if t.trim().is_empty() { icon("It's empty.") } else { Show::Text(pic::rows(&t, cols), more) }) } }
        // documentele isi au uneori prima pagina la ele
        match load::big(p, room.0.min(room.1).min(1400), false) { Some(i) if i.w.max(i.h) > 300 => { let d = pic::dim(&i); say(Show::Pic(i, None, d)) } _ => say(icon("")) }
    };
    // redarea si PDF-ul isi trimit raspunsurile pe fire de-ale lor
    if media || pdf { load::free(go) } else { load::shell(go) }
}
fn player(p: &Path, id: u32) -> Result<(MediaPlayer, MediaSource)> {
    let f = windows::Storage::StorageFile::GetFileFromPathAsync(&HSTRING::from(p.as_os_str()))?.join()?;
    let (m, s) = (MediaPlayer::new()?, MediaSource::CreateFromStorageFile(&f)?);
    // nu aparem langa ceas ca o aplicatie care canta
    m.CommandManager()?.SetIsEnabled(false)?;
    m.SetAutoPlay(true)?;
    m.MediaOpened(&TypedEventHandler::new(move |_, _| { post(Msg::Peek(id, Show::Open)); Ok(()) }))?;
    m.MediaFailed(&TypedEventHandler::new(move |_, _| { post(Msg::Peek(id, Show::Bad)); Ok(()) }))?;
    Ok((m, s))
}
/// Inchiderea unui clip poate dura; nu tinem fereastra dupa ea.
fn done(m: MediaPlayer) { let _ = m.Pause(); load::free(move || { let _ = m.Close(); }) }
/// Poza, cu colturile rotunjite, la mijlocul locului ei.
fn sheet(g: &Gfx, p: &Pix, a: R, s: f32, pale: bool) -> Result<Tile> {
    let (pw, ph) = (p.w as f32 / s, p.h as f32 / s);
    let m = if pale { 20f32.min((a.w - pw) / 2.).min((a.h - ph) / 2.).max(0.) } else { 0. };
    let t = Tile::new(g, pw + 2. * m, ph + 2. * m, s)?;
    t.draw(g, 0., 0., |c| {
        if pale { c.fill(r(0., 0., t.w, t.h), 14., rgb(0xeceef4, 1.)) }
        c.image(p, r(m, m, pw, ph), if pale { 0. } else { 12f32.min(pw.min(ph) / 8.) });
    });
    t.at((a.w - t.w) / 2., (a.h - t.h) / 2.);
    Ok(t)
}

impl Peek {
    /// Unde sta continutul, in fereastra.
    fn area(&self) -> R { r(PAD, TOP, self.gl.w - 2. * PAD, self.gl.h - TOP - PAD) }
    fn ctl(&self) -> R { r(((self.gl.w - CTL.0) / 2.).round(), self.gl.h - PAD - 14. - CTL.1, CTL.0, CTL.1) }
    fn hit(&self, p: (f32, f32)) -> Option<usize> {
        if let Some((_, Act::Row(i))) = self.gl.at(p) { return Some(i) }
        if self.film.as_ref().is_none_or(|f| !f.open) { return None }
        let a = self.ctl();
        if a.has(p) {
            let q = (p.0 - a.x, p.1 - a.y);
            return if q.0 < 50. { Some(PLAY) } else if q.0 > CTL.0 - 50. { Some(MUTE) } else if q.0 > BAR.0 - 8. && q.0 < BAR.0 + BAR.1 + 8. { Some(SEEK) } else { None };
        }
        self.area().has(p).then_some(BODY)
    }
    fn draw(&mut self, g: &Gfx, bin: bool) {
        let e = &self.ent;
        let mut info = load::kind(e);
        if !e.dir { info += &format!("  ·  {}", bytes(e.size)) }
        if let Some((a, b)) = self.real { info += &format!("  ·  {a} × {b}") }
        if let Some((i, n)) = self.page { info += &format!("  ·  Page {} of {n}", i + 1) }
        let (wd, name) = (self.gl.w, view::show(e).to_string());
        self.gl.hover = self.hot.map(Act::Row);
        self.gl.draw(g, |c| {
            let end = wd - PAD - 34.;
            c.ibtn(r(end, 11., 34., 34.), '\u{E711}', 12., Act::Row(SHUT), false);
            let end = if bin { end } else { c.pill(r(end - 84., 13., 74., 30.), "Open", Act::Row(OPEN), false); end - 84. };
            let iw = g.measure(&info, 13., 400);
            let n = short(g, &name, 15., 600, (end - 24. - 14. - iw - 20.).max(120.));
            c.text(&n, r(24., 11., end - 30., 33.), 15., 600, INK, Al::L);
            let x = 24. + g.measure(&n, 15., 600) + 14.;
            c.text(&info, r(x, 12., (end - x - 12.).max(0.), 33.), 13., 400, FAINT, Al::L);
        });
    }
    /// Ce se vede se schimba lin: noul creste peste cel vechi.
    fn swap(&mut self, g: &Gfx, t: Vec<Tile>, v: Option<Visual>) -> Result<()> {
        let root = g.comp.CreateContainerVisual()?;
        for t in &t { root.Children()?.InsertAtTop(&t.vis)?; }
        if let Some(v) = v { root.Children()?.InsertAtTop(&v)?; }
        self.stage.Children()?.InsertAtTop(&root)?;
        fade(g, &root.cast()?, true, 170)?;
        let was = std::mem::replace(&mut self.now, Scene { root, _t: t });
        fade(g, &was.root.cast()?, false, 190)?;
        if let Some((o, _)) = self.old.replace((was, Instant::now())) { self.stage.Children()?.Remove(&o.root)? }
        (self.text, self.wait) = (None, None);
        Ok(())
    }
    fn film_off(&mut self) { if let Some(f) = self.film.take() { for v in [&f.ctl.vis, &f.run, &f.knob.vis] { let _ = self.gl.body.Children().and_then(|c| c.Remove(v)); } done(f.m) } }
    fn put(&mut self, g: &Gfx, s: Show, bin: bool) -> Result<()> {
        let (a, sc) = (self.area(), self.gl.s);
        match s {
            Show::Pic(p, z, pale) => { self.real = z; let t = sheet(g, &p, a, sc, pale)?; self.swap(g, vec![t], None)? }
            Show::Page(p, i, n) => { self.page = Some((i, n)); let t = sheet(g, &p, a, sc, false)?; self.swap(g, vec![t], None)? }
            Show::Text(mut rows, more) => {
                if more { rows.extend([String::new(), "… and more. Open it to see the rest.".into()]) }
                let back = Tile::new(g, a.w, a.h, sc)?;
                back.draw(g, 0., 0., |c| { let b = r(0., 0., a.w, a.h); c.fill(b, 14., rgb(0x12141d, 0.5)); c.line(b.inset(0.5), 13.5, 1., w(0.06)) });
                let flow = g.comp.CreateContainerVisual()?;
                self.swap(g, vec![back], Some(flow.cast()?))?;
                let all = rows.len() as f32 * LINE + 32.;
                let kh = if all > a.h { (a.h / all * (a.h - 16.)).max(36.) } else { 0. };
                let knob = Tile::new(g, 5., kh.max(1.), sc)?;
                if kh > 0. { knob.draw(g, 0., 0., |c| c.fill(r(0., 0., 5., kh), 2.5, w(0.28))) }
                self.now.root.Children()?.InsertAtTop(&knob.vis)?;
                self.text = Some(Text { flow, rows, parts: HashMap::new(), knob, y: 0., to: 0. });
                self.flow(g)
            }
            Show::Card(p, note) => {
                let t = Tile::new(g, a.w, a.h, sc)?;
                let (e, n) = (&self.ent, view::show(&self.ent).to_string());
                let what = if e.dir { load::kind(e) } else { format!("{}  ·  {}", load::kind(e), bytes(e.size)) };
                let line = if e.time > 0 { format!("{what}  ·  {}", when(e.time)) } else { what };
                t.draw(g, 0., 0., |c| {
                    let (cover, mid) = (p.as_ref().is_some_and(|p| p.w >= 300), a.h / 2. - 26.);
                    let z = if cover { 220. } else { 128. };
                    let b = r(((a.w - z) / 2.).round(), (mid - z + 24.).round(), z, z);
                    match &p { Some(p) if cover => { c.shadow(b, 18., 30., 10., 0.5); c.cover(p, b, 18., 1.); c.line(b.inset(0.5), 17.5, 1., w(0.12)) } Some(p) => c.image(p, b, 0.), None => c.icon('\u{E8A5}', b, 72., w(0.6)) }
                    c.text(&n, r(40., b.y + z + 22., a.w - 80., 32.), 21., 600, INK, Al::C);
                    c.text(&line, r(40., b.y + z + 54., a.w - 80., 24.), 13.5, 400, FAINT, Al::C);
                    c.text(&note, r(40., b.y + z + 84., a.w - 80., 24.), 13.5, 400, FAINT, Al::C);
                });
                self.swap(g, vec![t], None)?
            }
            Show::Film(m) => {
                self.film_off();
                let b = self.ctl();
                let (ctl, knob, run) = (Tile::new(g, CTL.0, CTL.1, sc)?, Tile::new(g, 14., 14., sc)?, g.comp.CreateSpriteVisual()?);
                knob.draw(g, 0., 0., |c| c.fill(r(1., 1., 12., 12.), 6., WHITE));
                run.SetBrush(&g.comp.CreateColorBrushWithColor(tone(255))?)?;
                ctl.at(b.x, b.y);
                let px = |v: f32| (v * sc).round();
                run.SetOffset(Vector3 { X: px(b.x + BAR.0), Y: px(b.y + CTL.1 / 2. - 2.), Z: 0. })?;
                run.SetSize(Vector2 { X: 0., Y: px(4.) })?;
                knob.at(b.x + BAR.0 - 7., b.y + CTL.1 / 2. - 7.);
                for v in [&ctl.vis, &run, &knob.vis] { v.SetOpacity(0.)?; self.gl.body.Children()?.InsertAtTop(v)?; }
                let sound = load::is_audio(&load::ext(&self.ent.name));
                self.film = Some(Film { s: m.PlaybackSession()?, m, ctl, run, knob, _surf: None, open: false, sound, lit: false, at: (Instant::now(), 0., false), drawn: None });
            }
            Show::Open => {
                let Some(f) = &mut self.film else { return Ok(()) };
                f.open = true;
                let (vw, vh) = (f.s.NaturalVideoWidth()? as f32, f.s.NaturalVideoHeight()? as f32);
                self.moved = Instant::now();
                if vw > 0. && vh > 0. {
                    self.real = Some((vw as u32, vh as u32));
                    let k = (a.w * sc / vw).min(a.h * sc / vh);
                    let z = Vector2 { X: (vw * k).round(), Y: (vh * k).round() };
                    f.m.SetSurfaceSize(Size { Width: z.X, Height: z.Y })?;
                    let u = f.m.GetSurface(&g.comp)?;
                    let b = g.comp.CreateSurfaceBrushWithSurface(&u.CompositionSurface()?)?;
                    b.SetStretch(CompositionStretch::Uniform)?;
                    let v = g.comp.CreateSpriteVisual()?;
                    v.SetBrush(&b)?; v.SetSize(z)?;
                    v.SetOffset(Vector3 { X: ((a.w * sc - z.X) / 2.).round(), Y: ((a.h * sc - z.Y) / 2.).round(), Z: 0. })?;
                    let q = g.comp.CreateRoundedRectangleGeometry()?;
                    q.SetSize(z)?; q.SetCornerRadius(Vector2 { X: 14. * sc, Y: 14. * sc })?;
                    v.SetClip(&g.comp.CreateGeometricClipWithGeometry(&q)?)?;
                    f._surf = Some(u);
                    self.swap(g, vec![], Some(v.cast()?))?;
                } else { self.wait = None }
                self.beat(g);
            }
            Show::Bad => { self.film_off(); let p = load::big(&self.ent.path, 256, true); self.put(g, Show::Card(p, "Windows can't play this one.".into()), bin)? }
        }
        self.draw(g, bin);
        Ok(())
    }

    // ---------- text ----------
    fn most(&self) -> f32 { self.text.as_ref().map_or(0., |t| (t.rows.len() as f32 * LINE + 32. - self.area().h).max(0.)) }
    /// Bucatile de text care se vad; restul se arunca.
    fn flow(&mut self, g: &Gfx) {
        let (a, s, most) = (self.area(), self.gl.s, self.most());
        let Some(t) = &mut self.text else { return };
        let _ = t.flow.SetOffset(Vector3 { X: 0., Y: -(t.y * s).round(), Z: 0. });
        t.knob.at(a.w - 11., 8. + if most > 0. { t.y / most * (a.h - 16. - t.knob.h) } else { 0. });
        let ph = PART as f32 * LINE;
        let (x, y) = (((t.y - 16.) / ph).max(0.) as usize, ((t.y + a.h - 16.) / ph).max(0.) as usize);
        for i in x..=y.min(t.rows.len().saturating_sub(1) / PART) {
            if t.parts.contains_key(&i) { continue }
            let v = &t.rows[i * PART..(i * PART + PART).min(t.rows.len())];
            let Ok(p) = Tile::new(g, a.w - 44., v.len() as f32 * LINE, s) else { return };
            p.draw(g, 0., 0., |c| for (j, l) in v.iter().enumerate() { c.mono(l, r(0., j as f32 * LINE, a.w - 44., LINE), FONT, w(0.88)) });
            p.at(22., 16. + i as f32 * ph);
            if let Ok(c) = t.flow.Children() { let _ = c.InsertAtTop(&p.vis); }
            t.parts.insert(i, p);
        }
        let far: Vec<usize> = t.parts.keys().copied().filter(|i| *i + 2 < x || *i > y + 2).collect();
        for i in far { if let (Some(p), Ok(c)) = (t.parts.remove(&i), t.flow.Children()) { let _ = c.Remove(&p.vis); } }
    }

    // ---------- clipuri si sunet ----------
    /// (unde a ajuns, cat tine), in secunde
    fn time(f: &Film) -> (f64, f64) { let t = |t: Result<TimeSpan>| t.map_or(0., |t| t.Duration as f64 / 1e7); (t(f.s.Position()), t(f.s.NaturalDuration())) }
    fn beat(&mut self, g: &Gfx) {
        let (b, sc, hot, held) = (self.ctl(), self.gl.s, self.hot, self.down == Some(SEEK));
        let Some(f) = self.film.as_mut().filter(|f| f.open) else { return };
        let (pos, all) = Self::time(f);
        let on = f.s.PlaybackState().is_ok_and(|s| s == MediaPlaybackState::Playing);
        // bara merge singura; o potrivim doar cand s-a oprit, a pornit sau a sarit
        let guess = f.at.1 + if f.at.2 { f.at.0.elapsed().as_secs_f64() } else { 0. };
        if f.drawn.is_none() || on != f.at.2 || (guess - pos).abs() > 0.25 || held {
            f.at = (Instant::now(), pos, on && !held);
            let _ = Self::glide(g, f, b, sc, if all > 0. { (pos / all).clamp(0., 1.) as f32 } else { 0. }, if on && !held { (all - pos).max(0.01) } else { 0. });
        }
        let hot = hot.filter(|h| *h == PLAY || *h == MUTE);
        let now = (pos as u64, on, f.m.IsMuted().unwrap_or(false), hot);
        if f.drawn != Some(now) {
            f.drawn = Some(now);
            f.ctl.draw(g, 0., 0., |c| {
                let a = r(0., 0., CTL.0, CTL.1);
                c.fill(a, 18., rgb(0x1b1d28, 0.88)); c.line(a.inset(0.5), 17.5, 1., w(0.1));
                let btn = |x: f32, ch: char, i: usize| { let q = r(x, 8., 38., 38.); if hot == Some(i) { c.fill(q, 12., w(0.13)) } c.icon(ch, q, 16., w(if hot == Some(i) { 1. } else { 0.9 })) };
                btn(8., if on { '\u{E769}' } else { '\u{E768}' }, PLAY);
                btn(CTL.0 - 46., if now.2 { '\u{E74F}' } else { '\u{E767}' }, MUTE);
                c.text(&load::mmss(pos as u64), r(46., 0., 52., 53.), 12.5, 500, w(0.9), Al::R);
                c.text(&load::mmss(all as u64), r(BAR.0 + BAR.1 + 10., 0., 52., 53.), 12.5, 500, FAINT, Al::L);
                c.fill(r(BAR.0, CTL.1 / 2. - 2., BAR.1, 4.), 2., w(0.18));
            });
        }
        // peste clip, butoanele se ascund cand mouse-ul sta
        let lit = f.sound || !on || held || self.moved.elapsed() < Duration::from_millis(2200);
        if lit != f.lit { f.lit = lit; for v in [&f.ctl.vis, &f.run, &f.knob.vis] { if let Ok(v) = v.cast() { let _ = fade(g, &v, lit, 200); } } }
    }
    /// Bara pleaca de la `k` si ajunge la capat in `left` secunde; 0: sta.
    fn glide(g: &Gfx, f: &Film, b: R, s: f32, k: f32, left: f64) -> Result<()> {
        let x = |k: f32| BAR.1 * k * s;
        let base = ((b.x + BAR.0 - 7.) * s).round();
        f.run.StopAnimation(h!("Size.X"))?; f.knob.vis.StopAnimation(h!("Offset.X"))?;
        let (z, o) = (f.run.Size()?, f.knob.vis.Offset()?);
        f.run.SetSize(Vector2 { X: x(k), ..z })?; f.knob.vis.SetOffset(Vector3 { X: base + x(k), ..o })?;
        if left <= 0. { return Ok(()) }
        let e = g.comp.CreateLinearEasingFunction()?;
        for (v, n, at) in [(&f.run, h!("Size.X"), 0.), (&f.knob.vis, h!("Offset.X"), base)] {
            let a = g.comp.CreateScalarKeyFrameAnimation()?;
            a.InsertKeyFrame(0., at + x(k))?; a.InsertKeyFrameWithEasingFunction(1., at + x(1.), &e)?;
            a.SetDuration(TimeSpan { Duration: (left * 1e7) as i64 })?; // timpul clipului, nu al animatiilor
            v.StartAnimation(n, &a)?;
        }
        Ok(())
    }
    fn play(&mut self) {
        let Some(f) = &self.film else { return };
        let (pos, all) = Self::time(f);
        if f.s.PlaybackState().is_ok_and(|s| s == MediaPlaybackState::Playing) { let _ = f.m.Pause(); return }
        if all > 0. && pos > all - 0.1 { let _ = f.s.SetPosition(TimeSpan::default()); }
        let _ = f.m.Play();
    }
    fn seek(&mut self, x: f32) {
        let k = ((x - self.ctl().x - BAR.0) / BAR.1).clamp(0., 1.) as f64;
        if let Some(f) = &self.film { let _ = f.s.SetPosition(TimeSpan { Duration: (Self::time(f).1 * k * 1e7) as i64 }); }
    }
}

impl Files {
    fn peek_ent(&self) -> Option<Ent> {
        let i = self.cur.filter(|i| self.sel.get(*i) == Some(&true)).or_else(|| self.sel.iter().position(|s| *s))?;
        self.ents.get(i).filter(|e| e.disk.is_none()).cloned()
    }
    pub fn peek_flip(&mut self) {
        if self.peek.is_some() { return self.peek_close() }
        let Some(e) = self.peek_ent() else { return };
        match self.peek_new(e) {
            Ok(k) => {
                self.peek = Some(k);
                let (tx, rx) = sync_channel(0);
                self.peek_ask(0, Some(tx));
                if let Ok(s) = rx.recv_timeout(Duration::from_millis(130)) { self.peek_show(None, s) }
                drop(rx);
                let bin = self.bin();
                let Some(k) = &mut self.peek else { return };
                k.draw(&self.g, bin);
                k.sh.fit(k.gl.hwnd);
                let _ = k.gl.pop(&self.g, true, 210, (0.5, 0.5));
                k.gl.show(true);
                k.sh.show(&self.g, true);
            }
            Err(e) => crate::log(&format!("previzualizare: {e}")),
        }
    }
    fn peek_new(&self, ent: Ent) -> Result<Peek> {
        unsafe {
            let (mut i, s) = (MONITORINFO { cbSize: size_of::<MONITORINFO>() as u32, ..Default::default() }, self.gl.s);
            let _ = GetMonitorInfoW(MonitorFromWindow(self.h, MONITOR_DEFAULTTONEAREST), &mut i);
            let b = i.rcWork;
            let (bw, bh) = ((b.right - b.left) as f32 / s, (b.bottom - b.top) as f32 / s);
            let (wd, h) = ((bw * 0.68).clamp(700., 1500.).min(bw - 40.).round(), (bh * 0.8).clamp(460., 1100.).min(bh - 40.).round());
            let at = ((b.left + b.right - (wd * s) as i32) / 2, (b.top + b.bottom - (h * s) as i32) / 2);
            let (mut gl, sh) = pane(&self.g, self.h, at, (wd, h), s, RAD, true)?;
            gl.veil = 0.72;
            let c = &self.g.comp;
            let (stage, root) = (c.CreateContainerVisual()?, c.CreateContainerVisual()?);
            let a = r(PAD, TOP, wd - 2. * PAD, h - TOP - PAD);
            stage.SetOffset(Vector3 { X: (a.x * s).round(), Y: (a.y * s).round(), Z: 0. })?;
            stage.SetSize(Vector2 { X: (a.w * s).ceil(), Y: (a.h * s).ceil() })?;
            stage.SetClip(&c.CreateInsetClip()?)?;
            stage.Children()?.InsertAtTop(&root)?;
            gl.body.Children()?.InsertAtTop(&stage)?;
            Ok(Peek { gl, sh, stage, ent, id: 0, real: None, page: None, wait: None, now: Scene { root, _t: vec![] }, old: None, text: None, film: None, hot: None, down: None, moved: Instant::now() })
        }
    }
    fn peek_ask(&mut self, page: u32, tx: Option<SyncSender<Show>>) {
        let Some(k) = &mut self.peek else { return };
        k.id = NOW.fetch_add(1, SeqCst) + 1;
        k.wait = Some(Instant::now());
        let (a, s) = (k.area(), k.gl.s);
        find(k.id, k.ent.clone(), page, ((a.w * s) as u32, (a.h * s) as u32), (((a.w - 46.) / self.g.mono(FONT)) as usize).max(20), tx);
        unsafe { SetTimer(Some(self.h), T_PEEK, 120, None); }
    }
    /// S-a ales altceva in lista: se vede acela. Nimic ales: nu mai e ce arata.
    pub fn peek_to(&mut self) {
        let Some(k) = &self.peek else { return };
        let Some(e) = self.peek_ent() else { return self.peek_close() };
        if e.path == k.ent.path { return }
        let bin = self.bin();
        let Some(k) = &mut self.peek else { return };
        k.film_off();
        (k.ent, k.real, k.page) = (e, None, None);
        k.draw(&self.g, bin);
        self.peek_ask(0, None)
    }
    /// `id`: la care cerere raspunde; una veche nu mai intereseaza.
    pub fn peek_show(&mut self, id: Option<u32>, s: Show) {
        let bin = self.bin();
        let k = match &mut self.peek { Some(k) if id.is_none_or(|i| i == k.id) => k, _ => { if let Show::Film(m) = s { done(m) } return } };
        if let Err(e) = k.put(&self.g, s, bin) { crate::log(&format!("previzualizare: {e}")) }
        unsafe { SetTimer(Some(self.h), T_PEEK, 120, None); }
    }
    pub fn peek_close(&mut self) {
        let Some(mut k) = self.peek.take() else { return };
        NOW.fetch_add(1, SeqCst);
        k.film_off();
        menu::bury(&self.g, k.gl, k.sh);
        unsafe { let _ = KillTimer(Some(self.h), T_PEEK); SetTimer(Some(self.h), T_TIDY, 1500, None); }
    }
    pub fn peek_tick(&mut self) {
        let Some(k) = &mut self.peek else { unsafe { let _ = KillTimer(Some(self.h), T_PEEK); } return };
        if k.old.as_ref().is_some_and(|o| o.1.elapsed() > Duration::from_millis(260)) { if let (Some((o, _)), Ok(c)) = (k.old.take(), k.stage.Children()) { let _ = c.Remove(&o.root); } }
        if k.wait.is_some_and(|t| t.elapsed() > Duration::from_millis(450)) {
            let a = k.area();
            if let Ok(t) = Tile::new(&self.g, 200., 30., k.gl.s) { t.draw(&self.g, 0., 0., |c| c.text("Loading…", r(0., 0., 200., 30.), 14., 400, FAINT, Al::C)); t.at((a.w - 200.) / 2., a.h / 2. - 15.); let _ = k.swap(&self.g, vec![t], None); }
        }
        k.beat(&self.g);
        if k.old.is_none() && k.wait.is_none() && k.film.is_none() { unsafe { let _ = KillTimer(Some(self.h), T_PEEK); } }
    }
    /// Un pas din derularea textului; `true`: mai are de mers.
    pub fn peek_step(&mut self, dt: f32) -> bool {
        let Some(k) = &mut self.peek else { return false };
        let Some(t) = &mut k.text else { return false };
        if t.y == t.to { return false }
        if (t.to - t.y).abs() < 0.4 { t.y = t.to } else { t.y += (t.to - t.y) * (1. - (-dt / 0.055).exp()) }
        let busy = t.y != t.to;
        k.flow(&self.g);
        busy
    }
    /// Cu cat se misca: textul in unitati de ecran, PDF-ul cate o pagina.
    fn peek_scroll(&mut self, dy: f32) {
        let Some(k) = &mut self.peek else { return };
        let most = k.most();
        if let Some(t) = &mut k.text { t.to = (t.to + dy).clamp(0., most); return self.wake() }
        if let Some((i, n)) = k.page { let to = if dy < -9999. { 0 } else if dy > 9999. { n - 1 } else if dy < 0. { i.saturating_sub(1) } else { (i + 1).min(n - 1) }; if to != i { k.page = Some((to, n)); let bin = self.bin(); let Some(k) = &mut self.peek else { return }; k.draw(&self.g, bin); self.peek_ask(to, None) } }
    }
    /// Tastele care sunt ale previzualizarii; restul trec la lista.
    pub fn peek_key(&mut self, v: VIRTUAL_KEY) -> bool {
        let Some(k) = &self.peek else { return false };
        let (long, page) = (k.text.is_some() || k.page.is_some(), k.area().h - 60.);
        match v {
            VK_SPACE | VK_ESCAPE => self.peek_close(),
            VK_RETURN => { self.peek_close(); return false }
            VK_PRIOR if long => self.peek_scroll(-page), VK_NEXT if long => self.peek_scroll(page),
            VK_HOME if long => self.peek_scroll(-1e6), VK_END if long => self.peek_scroll(1e6),
            _ => return false,
        }
        true
    }
    fn peek_go(&mut self, i: usize) {
        let Some(k) = &mut self.peek else { return };
        match i {
            OPEN => { self.peek_close(); self.open_sel() }
            SHUT => self.peek_close(),
            PLAY | BODY => { k.play(); k.beat(&self.g) }
            MUTE => { if let Some(f) = &k.film { let _ = f.m.SetIsMuted(!f.m.IsMuted().unwrap_or(false)); } k.beat(&self.g) }
            _ => {}
        }
    }
    pub fn peek_msg(&mut self, h: HWND, m: u32, wp: WPARAM, l: LPARAM) -> Option<LRESULT> {
        let (ok, bin) = (Some(LRESULT(0)), self.bin());
        let k = self.peek.as_mut()?;
        let p = k.gl.pt(l.0);
        unsafe {
            match m {
                WM_NCHITTEST => {
                    let mut q = xy(l.0);
                    let _ = ScreenToClient(h, &mut q);
                    Some(LRESULT(if k.hit((q.x as f32 / k.gl.s, q.y as f32 / k.gl.s)).is_some() { HTCLIENT } else { HTCAPTION } as isize))
                }
                WM_WINDOWPOSCHANGED => { k.sh.fit(h); ok }
                WM_MOUSEMOVE => {
                    let mut t = TRACKMOUSEEVENT { cbSize: size_of::<TRACKMOUSEEVENT>() as u32, dwFlags: TME_LEAVE, hwndTrack: h, dwHoverTime: 0 };
                    let _ = TrackMouseEvent(&mut t);
                    k.moved = Instant::now();
                    if k.down == Some(SEEK) { k.seek(p.0) }
                    self.peek_over(Some(p), bin); ok
                }
                WM_MOUSELEAVE | WM_NCMOUSEMOVE => { self.peek_over(None, bin); None }
                WM_LBUTTONDOWN | WM_LBUTTONDBLCLK => {
                    k.down = k.hit(p);
                    if k.down == Some(SEEK) { SetCapture(h); k.seek(p.0); k.beat(&self.g) }
                    ok
                }
                WM_LBUTTONUP => {
                    let (a, was) = (k.hit(p), k.down.take());
                    if was == Some(SEEK) { let _ = ReleaseCapture(); k.beat(&self.g) } else if let (Some(i), true) = (a, a == was) { self.peek_go(i) }
                    ok
                }
                WM_MOUSEWHEEL => { self.peek_scroll(-((wp.0 >> 16) as i16 as f32) / 120. * 3. * LINE); ok }
                WM_CLOSE => { self.peek_close(); ok }
                _ => None,
            }
        }
    }
    fn peek_over(&mut self, p: Option<(f32, f32)>, bin: bool) {
        let Some(k) = &mut self.peek else { return };
        let a = p.and_then(|p| k.hit(p));
        if a == k.hot { return }
        let head = |x: Option<usize>| x.is_some_and(|i| i <= SHUT);
        let (was, now) = (head(k.hot), head(a));
        k.hot = a;
        if was || now { k.draw(&self.g, bin) }
        k.beat(&self.g);
    }
    /// Pentru probe: ce arata si unde se apasa.
    #[cfg(feature = "probe")]
    pub fn peek_state(&self) -> String {
        let Some(k) = &self.peek else { return "FARA".into() };
        let (b, c, s) = (k.gl.rect(), k.ctl(), k.gl.s);
        let at = |x: f32, y: f32| format!("{},{}", b.left + (x * s) as i32, b.top + (y * s) as i32);
        let f = k.film.as_ref().map(|f| { let t = Peek::time(f); format!("film gata={} merge={} {:.1}/{:.1} mut={} butoane={}", f.open, f.s.PlaybackState().is_ok_and(|s| s == MediaPlaybackState::Playing), t.0, t.1, f.m.IsMuted().unwrap_or(false), f.lit) });
        format!("{} fereastra={:x} {},{} {}x{} real={:?} pagina={:?} text={:?} asteapta={} {}\nOPEN {}\nSHUT {}\nPLAY {}\nMUTE {}\nSEEK {}", k.ent.name, k.gl.hwnd.0 as isize, b.left, b.top, b.right - b.left, b.bottom - b.top, k.real, k.page, k.text.as_ref().map(|t| (t.rows.len(), t.y as i32, t.parts.len())), k.wait.is_some(), f.unwrap_or_default(),
            at(k.gl.w - PAD - 34. - 47., 28.), at(k.gl.w - PAD - 17., 28.), at(c.x + 27., c.y + 27.), at(c.x + CTL.0 - 27., c.y + 27.), at(c.x + BAR.0 + BAR.1 / 2., c.y + 27.))
    }
}
