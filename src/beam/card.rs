//! Cartonasul din colt pentru fisierele trimise si primite: cui, de la cine, cat a mers si unde a ajuns.
use super::*;
use crate::beam::{self, count, much, End, Job, News as Word, Peer, What};
use std::sync::Arc;

#[derive(Clone, Copy, PartialEq, Debug)]
pub enum B { /** aparatul ales */ To(u8), Yes, No, Stop, Copy, Open, Show, Close }
enum Stage {
    Pick(What, Vec<Peer>), Ask(Arc<Job>), /** `true`: pleaca de la noi */ Run(Arc<Job>, bool),
    /// de la cine, ce, si randurile in care incape
    Text(String, String, Vec<String>),
    Over { ic: char, col: Col, head: String, sub: String, got: Vec<PathBuf> },
}
#[derive(Default)]
pub struct Beam { at: Option<Stage>, pub w: Option<Glass>, /** octetii de data trecuta, cand, si cati trec pe secunda */ pace: (u64, u64, f64), /** texte care asteapta sa fie vazute */ later: Vec<(String, String)> }

const W: f32 = 392.;
const ROW: f32 = 50.;
/// unde incepe textul, dupa iconita
const X: f32 = 72.;
const LINE: f32 = 20.;
/// cate aparate si cate randuri de text incap
const TOP: usize = 6;
const OK: Col = rgb(0x8fe3a6, 1.);
const WARN: Col = rgb(0xffc37a, 1.);

/// Randurile unui text, cel mult `most`; ultimul spune ca mai e.
fn fold(g: &Gfx, s: &str, w: f32, most: usize) -> Vec<String> {
    let fits = |t: &str| g.measure(t, 14., 500) <= w;
    let mut out: Vec<String> = vec![];
    for l in s.trim().lines().take(most + 1) {
        let mut now = String::new();
        for word in l.chars().take(2000).collect::<String>().split_inclusive(' ') {
            if fits(&(now.clone() + word.trim_end())) { now += word; continue }
            if !now.is_empty() { out.push(std::mem::take(&mut now)) }
            if out.len() > most { break }
            // un cuvant mai lung decat randul, cum sunt adresele, se rupe unde se termina locul
            for c in word.chars() { now.push(c); if !fits(&now) { now.pop(); out.push(std::mem::take(&mut now)); now.push(c); if out.len() > most { break } } }
        }
        out.push(now);
        if out.len() > most { break }
    }
    if out.len() > most { out.truncate(most); if let Some(l) = out.last_mut() { while !fits(&format!("{}…", l.trim_end())) && l.pop().is_some() {} *l = format!("{}…", l.trim_end()) } }
    out
}
fn left(s: f64) -> String { let s = s.ceil() as u64; if s < 60 { format!("{} s left", s.max(1)) } else if s < 3600 { format!("{} min left", s.div_ceil(60)) } else { format!("{} h {} min left", s / 3600, s / 60 % 60) } }

impl Beam {
    fn high(&self) -> f32 {
        match &self.at { Some(Stage::Pick(_, v)) => 76. + ROW * v.len().clamp(1, TOP) as f32 + 52., Some(Stage::Text(_, _, l)) => 46. + LINE * l.len() as f32 + 56., Some(Stage::Run(..)) => 124., _ => 114. }
    }
    pub fn view(&self, c: &Ctx) {
        let Some(at) = &self.at else { return };
        let top = |ic: char, col: Col, head: &str, sub: &str| {
            c.fill(r(16., 16., 42., 42.), 21., Col { a: 0.18, ..col });
            c.icon(ic, r(16., 16., 42., 42.), 17., col);
            c.text(head, r(X, 14., W - X - 16., 24.), 15., 650, WHITE, Al::L);
            c.text(sub, r(X, 37., W - X - 16., 20.), 12.5, 450, SOFT, Al::L);
        };
        let pills = |y: f32, v: &[(&str, B, bool)]| {
            let mut x = X;
            for (t, b, on) in v { let w = (c.g.measure(t, 12.5, 600) + 32.).max(74.); c.pill(r(x, y, w, 30.), t, Act::Beam(*b), *on); x += w + 8. }
        };
        match at {
            Stage::Pick(what, v) => {
                let head = match what { What::Files(f) if f.len() == 1 => format!("Send {}", f[0].file_name().map_or_else(|| "a drive".into(), |n| n.to_string_lossy().into_owned())), What::Files(f) => format!("Send {} items", f.len()), What::Text(_) => "Send what you copied".into() };
                let sub = match what { What::Text(t) => t.split_whitespace().take(40).collect::<Vec<_>>().join(" "), _ => "Choose where it goes".into() };
                top('\u{E724}', acc(), &head, &sub);
                if v.is_empty() {
                    c.text("Looking for devices…", r(X, 76., W - X - 16., 22.), 13.5, 600, WHITE, Al::L);
                    c.text("Open LocalSend on the other one, on the same Wi-Fi.", r(X, 97., W - X - 12., 20.), 12.5, 450, SOFT, Al::L);
                }
                for (i, p) in v.iter().take(TOP).enumerate() {
                    let b = r(8., 72. + ROW * i as f32, W - 16., ROW);
                    if c.hit(b, Act::Beam(B::To(i as u8))) { c.fill(b, 14., rgb(0xffffff, 0.10)) }
                    c.icon(p.kind, r(b.x + 8., b.y, 42., ROW), 19., acc());
                    let two = !p.model.is_empty() && p.model != p.name;
                    c.text(&p.name, r(X, b.y + if two { 6. } else { 14. }, W - X - 20., 21.), 14., 600, WHITE, Al::L);
                    if two { c.text(&p.model, r(X, b.y + 26., W - X - 20., 18.), 12.5, 450, SOFT, Al::L) }
                }
                pills(self.high() - 44., &[("Cancel", B::Close, false)]);
            }
            Stage::Ask(j) => {
                top('\u{E896}', acc(), &format!("{} wants to send {}", j.who, count(j.many)), &format!("{}  ·  {}", names(j), much(j.total)));
                pills(70., &[("Accept", B::Yes, true), ("Decline", B::No, false)]);
            }
            Stage::Run(j, out) => {
                let (got, now) = (j.got.load(SeqCst).min(j.total), j.now.lock().unwrap().clone());
                let wait = *out && now.is_empty();
                let head = if wait { format!("Waiting for {}", j.who) } else if *out { format!("Sending {} to {}", count(j.many), j.who) } else { format!("Getting {} from {}", count(j.many), j.who) };
                let sub = if wait { "Press Accept on it.".into() } else {
                    let speed = self.pace.2;
                    let rest = if speed > 1000. && got < j.total { format!("  ·  {}/s  ·  {}", much(speed as u64), left((j.total - got) as f64 / speed)) } else { String::new() };
                    format!("{} of {}{rest}", much(got), much(j.total))
                };
                top(if *out { '\u{E724}' } else { '\u{E896}' }, acc(), &head, &sub);
                c.bar(r(X, 67., W - X - 20., 5.), if j.total == 0 { 0. } else { (got as f64 / j.total as f64) as f32 }, acc());
                pills(82., &[("Cancel", B::Stop, false)]);
            }
            Stage::Text(who, t, l) => {
                c.fill(r(16., 16., 42., 42.), 21., Col { a: 0.18, ..acc() });
                c.icon('\u{E8BD}', r(16., 16., 42., 42.), 17., acc());
                c.text(&format!("From {who}"), r(X, 14., W - X - 16., 20.), 12.5, 500, SOFT, Al::L);
                for (i, l) in l.iter().enumerate() { c.text(l, r(X, 36. + LINE * i as f32, W - X - 12., LINE), 14., 500, WHITE, Al::L) }
                let y = self.high() - 44.;
                if clip::link(t.trim()) { pills(y, &[("Open", B::Open, true), ("Copy", B::Copy, false), ("Close", B::Close, false)]) } else { pills(y, &[("Copy", B::Copy, true), ("Close", B::Close, false)]) }
            }
            Stage::Over { ic, col, head, sub, got } => {
                top(*ic, *col, head, sub);
                match got.len() { 0 => pills(70., &[("Close", B::Close, false)]), 1 => pills(70., &[("Open", B::Open, true), ("Show in folder", B::Show, false), ("Close", B::Close, false)]), _ => pills(70., &[("Show in folder", B::Show, true), ("Close", B::Close, false)]) }
            }
        }
    }
}
fn names(j: &Job) -> String { let n = j.many - j.names.len().min(j.many); j.names.join(", ") + &if n > 0 { format!(" and {n} more") } else { String::new() } }

impl App {
    pub(super) fn beam_heard(&mut self, n: Word) {
        match n {
            Word::On(r) => if let Err(e) = r { self.beam_over('\u{E7BA}', WARN, "Sharing nearby isn't working".into(), e.into(), vec![]) },
            Word::Send(w) => {
                if matches!(self.beam.at, Some(Stage::Ask(_) | Stage::Run(..))) { self.say = Some(('\u{E724}', "One at a time".into())); return self.osd() }
                beam::look(true);
                self.beam_show(Stage::Pick(w, vec![]));
            }
            Word::Seen => if let Some(Stage::Pick(_, v)) = &mut self.beam.at { *v = beam::peers(); self.beam_fit() },
            Word::Ask(j, sure) => { self.beam.pace = (0, tick(), 0.); self.beam_show(if sure { Stage::Run(j, false) } else { Stage::Ask(j) }) }
            Word::Text(who, t) => { let l = fold(&self.g, &t, W - X - 20., TOP); self.beam_show(Stage::Text(who, t, l)) }
            Word::End(id, e) => {
                let (who, out, many, what) = match &self.beam.at { Some(Stage::Run(j, o)) if j.id == id => (j.who.clone(), *o, j.many, names(j)), Some(Stage::Ask(j)) if j.id == id => (j.who.clone(), false, j.many, String::new()), _ => return };
                let (bad, no) = ('\u{E7BA}', '\u{E711}');
                let (ic, col, head, sub, got) = match e {
                    End::Saved(v, n) => {
                        let at = v.first().and_then(|p| p.parent()?.file_name().map(|n| n.to_string_lossy().into_owned())).unwrap_or_default();
                        if n == 0 { ('\u{E73E}', OK, format!("Got {} from {who}", count(many)), format!("Saved in {at}"), v) } else { (bad, WARN, format!("Got {} of {many} files from {who}", many - n.min(many)), format!("What arrived is in {at}"), v) }
                    }
                    End::Sent => ('\u{E73E}', OK, format!("Sent to {who}"), what, vec![]),
                    End::No => (no, WARN, format!("{who} said no"), what, vec![]),
                    End::Busy => (bad, WARN, format!("{who} is busy"), "Close what LocalSend shows there, then send again.".into(), vec![]),
                    End::Pin => (bad, WARN, format!("{who} asks for a PIN"), "Turn the PIN off in LocalSend there, then send again.".into(), vec![]),
                    End::Left => (no, WARN, if out { format!("{who} stopped it") } else { format!("{who} stopped sending") }, if out { what } else { "Nothing was saved.".into() }, vec![]),
                    End::Fail(s) => (bad, WARN, if out { format!("Couldn't send to {who}") } else { "Couldn't save it".into() }, s.into(), vec![]),
                };
                self.beam_over(ic, col, head, sub, got);
            }
        }
    }
    fn beam_over(&mut self, ic: char, col: Col, head: String, sub: String, got: Vec<PathBuf>) { self.beam_show(Stage::Over { ic, col, head, sub, got }) }
    fn beam_show(&mut self, s: Stage) {
        let new = self.beam.at.is_none();
        if matches!(self.beam.at, Some(Stage::Pick(..))) && !matches!(s, Stage::Pick(..)) { beam::look(false) }
        // un text pe care nu l-ai inchis inca se intoarce dupa ce se termina asta
        if let Some(Stage::Text(a, b, _)) = self.beam.at.replace(s) { self.beam.later.push((a, b)); if self.beam.later.len() > 20 { self.beam.later.remove(0); } }
        let s = self.bays[0].mon.s;
        if self.beam.w.is_none() { self.beam.w = window(K::Beam, WS_EX_NOACTIVATE | WS_EX_NOREDIRECTIONBITMAP | WS_EX_TOPMOST).and_then(|x| Glass::new(&self.g, x, W, self.beam.high(), s, 20.)).ok(); }
        self.beam_fit();
        let Some(g) = &self.beam.w else { return };
        if new { let _ = g.pop(&self.g, true, 260, (1., 1.)); }
        g.show(true);
        stop(self.ctl, T::Beam);
        match &self.beam.at { Some(Stage::Run(..)) => timer(self.ctl, T::Beam, 250), Some(Stage::Over { .. }) => timer(self.ctl, T::Beam, 12_000), _ => {} }
    }
    /// Pe cat e de inalt, in coltul lui; cand mai creste, creste in sus.
    pub(super) fn beam_fit(&mut self) {
        let h = self.beam.high();
        let (m, s, z) = { let b = &self.bays[0]; (b.mon.m, b.mon.s, b.zone(self.tw)) };
        let up = self.news_w.as_ref().filter(|g| g.shown.get()).map(|g| g.rect().top);
        let Some(g) = &mut self.beam.w else { return };
        g.scale(s);
        if g.h != h { let _ = g.size(W, h); }
        let ((w, h), gap) = (g.px(), (12. * s) as i32);
        let (mut x, mut y) = (m.right - w - gap, m.bottom - h - gap);
        if z.right > x - gap && z.bottom > y - gap { if self.side == Side::Right { x = z.left - w - gap } else if self.side == Side::Bottom { y = z.top - h - gap } }
        // vestea despre versiunea noua sta in acelasi colt
        if let Some(t) = up { y = y.min(t - h - gap) }
        g.place(x, y, HWND_TOPMOST);
        self.draw(K::Beam);
    }
    fn beam_close(&mut self) {
        if matches!(self.beam.at, Some(Stage::Pick(..))) { beam::look(false) }
        self.beam.at = None;
        if let Some((who, t)) = self.beam.later.pop() { let l = fold(&self.g, &t, W - X - 20., TOP); return self.beam_show(Stage::Text(who, t, l)) }
        if let Some(g) = &self.beam.w { let _ = g.pop(&self.g, false, 150, (1., 1.)); }
        timer(self.ctl, T::Beam, 150);
    }
    pub(super) fn beam_timer(&mut self) {
        match &self.beam.at {
            None => if let Some(g) = self.beam.w.take() { g.show(false); let h = g.hwnd; drop(g); unsafe { let _ = DestroyWindow(h); } },
            Some(Stage::Run(j, _)) => {
                beam::tend();
                let (n, t, p) = (j.got.load(SeqCst), tick(), self.beam.pace);
                // viteza se aseaza lin, ca cifrele sa se poata citi
                if t - p.1 >= 480 { let v = n.saturating_sub(p.0) as f64 * 1000. / (t - p.1) as f64; self.beam.pace = (n, t, if p.2 == 0. { v } else { p.2 * 0.7 + v * 0.3 }) }
                self.draw(K::Beam);
                timer(self.ctl, T::Beam, 250);
            }
            // nu dispare de sub mouse
            Some(Stage::Over { .. }) => if self.beam.w.as_ref().is_some_and(|g| g.hover.is_some()) { timer(self.ctl, T::Beam, 3_000) } else { self.beam_close() },
            _ => {}
        }
    }
    pub(super) fn beam_act(&mut self, b: B) {
        match (b, self.beam.at.take()) {
            (B::To(i), Some(Stage::Pick(w, v))) => {
                beam::look(false);
                self.beam.pace = (0, tick(), 0.);
                let Some(p) = v.get(i as usize).cloned() else { return self.beam.at = Some(Stage::Pick(w, v)) };
                // fereastra ramane aceeasi, se schimba doar ce scrie in ea
                self.beam.at = Some(Stage::Pick(w.clone(), vec![]));
                if let Some(j) = beam::send(p, w) { self.beam_show(Stage::Run(j, true)) } else { self.beam_close() }
            }
            (B::Yes, Some(Stage::Ask(j))) => { beam::answer(j.id, true); self.beam.pace = (0, tick(), 0.); self.beam.at = Some(Stage::Ask(j.clone())); self.beam_show(Stage::Run(j, false)) }
            (B::No, Some(Stage::Ask(j))) => { beam::answer(j.id, false); self.beam_close() }
            (B::Stop, Some(Stage::Run(j, _))) => { beam::stop(j.id); self.beam_close() }
            (B::Copy, Some(Stage::Text(_, t, _))) => { sys::copy(self.ctl, &t); self.beam_close(); self.say = Some(('\u{E8C8}', "Copied".into())); self.osd() }
            (B::Open, Some(Stage::Text(_, t, _))) => { sys::open(t.trim()); self.beam_close() }
            (B::Open, Some(Stage::Over { got, .. })) => { if let Some(p) = got.first() { sys::open(&p.to_string_lossy()) } self.beam_close() }
            (B::Show, Some(Stage::Over { got, .. })) => { if let Some(p) = got.first() { sys::reveal(&p.to_string_lossy()) } self.beam_close() }
            (B::Close, Some(s)) => { self.beam.at = Some(s); self.beam_close() }
            (_, s) => self.beam.at = s,
        }
    }
    /// Ce ai copiat, de trimis: fisiere, o poza sau un text.
    pub(super) fn beam_copied(&mut self) {
        let what = if let Some((v, _)) = crate::files::ops::clipped() { Some(What::Files(v)) } else if crate::files::pic::there() {
            let d = std::env::temp_dir().join("Abur");
            crate::files::pic::grab(self.ctl).and_then(crate::files::pic::packed).and_then(|b| { std::fs::create_dir_all(&d).ok()?; let _ = std::fs::remove_file(d.join("Copied picture.png")); crate::files::pic::keep(&d, "Copied picture", &b).ok() }).map(|p| What::Files(vec![p]))
        } else { sys::clipboard().filter(|t| !t.trim().is_empty()).map(What::Text) };
        match what { Some(w) => self.beam_heard(Word::Send(w)), None => { self.say = Some(('\u{E724}', "Nothing copied yet".into())); self.osd() } }
    }
}
