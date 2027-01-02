//! Luminile de pe memorie (Corsair, pe placi AMD). Jocul de lumini il face chiar memoria: ii scriem o data ce vrem si il
//! tine minte singura, deci nu ramane nimic pornit. Ce inseamna fiecare octet au aflat cei de la OpenRGB
//! (https://openrgb.org); codul de aici e al nostru.
//!
//! La memorie se ajunge prin PawnIO, un driver semnat, si numai cu drepturi de administrator. Le are doar o copie a
//! noastra, pornita cu acordul tau, care traieste cat fereastra de setari si stie un singur lucru: sa aprinda luminile.
//! Daca nu vrei sa fii intrebat de fiecare data, copia sta in Program Files, unde n-o poate schimba decat un
//! administrator, iar Abur o cheama printr-o sarcina Windows pusa o singura data.
//! Un singur joc nu-l stie memoria: unda din iCUE. Pe acela il picteaza copia, bec cu bec, cat timp merge Abur.
use crate::gfx::{mix, rgb, Col};
use crate::opts::{self, S};
use crate::screen::{How, One, Set, K};
use crate::{sys, task};
use std::io::{Read, Write};
use std::sync::{Condvar, Mutex};
use std::os::windows::io::AsRawHandle;
use std::time::{Duration, Instant};
use windows::core::*;
use windows::Win32::Foundation::*;
use windows::Win32::Storage::FileSystem::*;
use windows::Win32::System::Com::*;
use windows::Win32::System::LibraryLoader::*;
use windows::Win32::System::Pipes::*;
use windows::Win32::System::TaskScheduler::*;
use windows::Win32::System::Threading::*;
use windows::Win32::System::Variant::VARIANT;
use windows::Win32::System::IO::*;
use windows::Win32::UI::Shell::*;
use windows::Win32::Media::{timeBeginPeriod, timeEndPeriod};
use windows::Win32::UI::WindowsAndMessaging::{FindWindowW, SW_HIDE};

#[derive(Clone, Copy, PartialEq, Debug)]
pub enum R { /** betele de memorie, desenate */ Show, Ask, Close, Kind, A, B, Random, Way, Speed, Level, Word, /** vin singure cu Windows */ Boot, /** stinse cat esti plecat */ Rest }

// ---------- jocurile de lumini ----------
type Ways = &'static [(&'static str, u8)];
pub struct Game { name: &'static str, note: &'static str, /** numarul lui pentru memorie; fara, culoarea sta pe loc */ code: Option<u8>, colors: u8, random: bool, ways: Ways, moves: bool, /** tine cont de luminozitate */ level: bool, /** il pictam noi; numarul e al celui care ramane cand ne oprim */ paint: bool }
const UP: Ways = &[("Up", 0), ("Down", 1)];
const ALL4: Ways = &[("Up", 0), ("Down", 1), ("Left", 2), ("Right", 3)];
const ALONG: Ways = &[("Along each stick", 1), ("Across all sticks", 3)];
const fn g(name: &'static str, note: &'static str, code: u8, colors: u8, random: bool, ways: Ways, level: bool) -> Game { Game { name, note, code: Some(code), colors, random, ways, moves: true, level, paint: false } }
pub const GAMES: [Game; 12] = [
    Game { name: "Off", note: "", code: None, colors: 0, random: false, ways: &[], moves: false, level: false, paint: false },
    Game { name: "One color", note: "", code: None, colors: 1, random: false, ways: &[], moves: false, level: true, paint: false },
    g("Rainbow", "All lights change color together", 0x08, 0, false, &[], false), g("Rainbow wave", "Kept by the memory, each stick at its own pace", 0x03, 0, false, ALL4, false),
    Game { name: "Rainbow wave, like iCUE", note: "Abur paints all sticks at once, for as long as it runs", code: Some(0x03), colors: 0, random: false, ways: UP, moves: true, level: true, paint: true },
    g("Color shift", "One color fades into the other", 0x00, 2, true, &[], true), g("Pulse", "Fades in and out", 0x01, 2, true, &[], true), g("Wave", "One color pushes the other", 0x04, 2, true, ALL4, true),
    g("Visor", "A light goes back and forth", 0x05, 2, true, ALONG, true), g("Rain", "Drops fall", 0x06, 2, true, UP, true), g("Marquee", "Dots that move along", 0x07, 1, false, &[], true), g("Fill up", "Light by light", 0x09, 1, true, UP, true),
];
/// Locul lui „Color shift”.
const SHIFT: usize = 5;
/// Tot ce ai ales.
#[derive(Clone, Copy, PartialEq, Debug)]
pub struct Fx { pub game: usize, pub a: u32, pub b: u32, pub random: bool, pub way: u8, pub speed: u8, /** in procente */ pub level: u8 }
impl Fx {
    pub fn saved() -> Fx { Fx { game: opts::n(S::Ram) as usize, a: opts::n(S::RamA) as u32, b: opts::n(S::RamB) as u32, random: opts::on(S::RamRandom), way: opts::n(S::RamWay) as u8, speed: opts::n(S::RamSpeed) as u8, level: opts::n(S::RamLevel) as u8 } }
    pub fn moves(&self) -> bool { self.of().moves }
    fn of(&self) -> &'static Game { &GAMES[self.game.min(GAMES.len() - 1)] }
    /// Directia, daca jocul asta o are; altfel prima din ale lui.
    fn to(&self) -> u8 { let w = self.of().ways; w.iter().find(|x| x.1 == self.way).or(w.first()).map_or(0, |x| x.1) }
    /// Stins si o culoare care sta trec ca un joc, din culoarea aia tot in ea: culorile date bec cu bec betele le pun
    /// deoparte, spun ca e bine si isi canta mai departe jocul (vazut pe betele adevarate).
    fn plain(&self) -> Fx {
        match self.game {
            0 => Fx { game: SHIFT, a: 0, b: 0, random: false, level: 0, ..*self },
            1 => Fx { game: SHIFT, b: self.a, random: false, ..*self },
            _ => *self,
        }
    }
    /// Cum trece prin teava catre copia cu drepturi; o copie mai veche stie si ea tot ce trimitem.
    fn pack(&self) -> [u8; 12] { let s = self.plain(); let (a, b) = (s.a.to_be_bytes(), s.b.to_be_bytes()); [1, s.game as u8, s.speed, s.random as u8, s.way, s.level, a[1], a[2], a[3], b[1], b[2], b[3]] }
    /// Ce nu e exact cum trebuie nu ajunge la memorie.
    fn unpack(m: &[u8; 12]) -> Option<Fx> {
        let c = |i: usize| u32::from_be_bytes([0, m[i], m[i + 1], m[i + 2]]);
        (m[0] == 1 && (m[1] as usize) < GAMES.len() && m[2] <= 2 && m[3] <= 1 && m[4] <= 3 && m[5] <= 100).then(|| Fx { game: m[1] as usize, speed: m[2], random: m[3] == 1, way: m[4], level: m[5], a: c(6), b: c(9) })
    }
    /// Cei 20 de octeti ai jocului.
    fn effect(&self) -> [u8; 20] {
        let f = self.plain();
        let g = f.of();
        let (a, b, l) = (f.a.to_be_bytes(), f.b.to_be_bytes(), if g.level { (f.level as u32 * 255 / 100) as u8 } else { 255 });
        let mut v = [0; 20];
        v[..4].copy_from_slice(&[g.code.unwrap_or(0), f.speed, !(g.random && f.random) as u8, f.to()]);
        if g.colors > 0 { v[4..8].copy_from_slice(&[a[1], a[2], a[3], l]) }
        if g.colors > 1 { v[8..12].copy_from_slice(&[b[1], b[2], b[3], l]) }
        v
    }
}

/// Unda din iCUE, masurata bec cu bec: sapte culori la distante egale, o tura la 3,33 secunde, fiecare bec putin in urma
/// celui dinainte. Toate betele arata la fel.
const FLOW: [u32; 7] = [0x0000ff, 0x4900cb, 0x7d00ff, 0xff0000, 0xff8000, 0xffff00, 0x00ff00];
const LAG: f32 = 0.065 * 5.;
fn flow(f: &Fx, t: f64, i: usize, n: usize) -> [u8; 3] {
    let i = if f.to() == 1 { i } else { n - 1 - i };
    let at = (t / [5.5, 10. / 3., 1.9][f.speed.min(2) as usize] - (i as f32 * LAG / (n.max(2) - 1) as f32) as f64).rem_euclid(1.) as f32 * 7.;
    let (a, b) = (FLOW[at as usize % 7].to_be_bytes(), FLOW[(at as usize + 1) % 7].to_be_bytes());
    [1, 2, 3].map(|c| ((a[c] as f32 + (b[c] as f32 - a[c] as f32) * at.fract()) * f.level as f32 / 100.).round() as u8)
}
/// O imagine pentru un bat: cate becuri, culorile lor si suma de control.
fn frame(f: &Fx, t: f64, n: usize) -> Vec<u8> {
    let mut v = vec![n as u8];
    for i in 0..n { v.extend(flow(f, t, i, n)) }
    v.push(crc(&v));
    v
}

// ---------- desenul de pe pagina ----------
/// Nuanta `h`, de la 0 la 1, in culoarea ei plina.
pub fn hue(h: f32) -> u32 {
    let k = |n: f32| { let k = (n + h.rem_euclid(1.) * 6.) % 6.; ((1. - (k.min(4. - k)).clamp(0., 1.)) * 255.).round() as u32 };
    k(5.) << 16 | k(3.) << 8 | k(1.)
}
/// Invers: unde sta culoarea pe curcubeu. Cele fara culoare (alb, gri) nu au loc pe el.
pub fn place(c: u32) -> Option<f32> {
    let (r, g, b) = ((c >> 16 & 255) as f32, (c >> 8 & 255) as f32, (c & 255) as f32);
    let (hi, lo) = (r.max(g).max(b), r.min(g).min(b));
    if hi - lo < 8. { return None }
    let d = hi - lo;
    Some((if hi == r { (g - b) / d } else if hi == g { 2. + (b - r) / d } else { 4. + (r - g) / d } / 6.).rem_euclid(1.))
}
/// Cum arata becul `i` din `n` de pe batul `k` din `m`, la secunda `t`. Doar ca sa vezi ce alegi: ritmul exact il tine memoria.
pub fn look(f: &Fx, t: f32, (k, m): (usize, usize), (i, n): (usize, usize)) -> Col {
    let g = f.of();
    if g.paint { let [r, g, b] = flow(f, t as f64, i, n); return rgb(u32::from_be_bytes([0, r, g, b]), 1.) }
    let (up, across) = ((n - 1 - i) as f32 / n as f32, k as f32 / m as f32);
    let t = t / [5.2, 3.2, 1.8][f.speed.min(2) as usize];
    let blend = |a: Col, b: Col, k: f32| Col { r: a.r + (b.r - a.r) * k, g: a.g + (b.g - a.g) * k, b: a.b + (b.b - a.b) * k, a: 1. };
    let (dark, smooth) = (rgb(0, 1.), |k: f32| 0.5 - 0.5 * (k * std::f32::consts::TAU).cos());
    // la intamplare: alta culoare la fiecare tura
    let any = |n: f32| rgb(hue(mix(n as i64 as u64, 77) as u32 as f32 / u32::MAX as f32), 1.);
    let (a, b) = if f.random && g.random { (any(t.floor()), any(t.floor() + 1.)) } else { (rgb(f.a, 1.), rgb(f.b, 1.)) };
    // cat de departe e becul pe drumul luminii
    let along = match (g.ways.is_empty(), f.to()) { (true, _) | (_, 1) => 1. - up, (_, 0) => up, (_, 2) => 1. - across, _ => across };
    let c = match g.code {
        None => if g.colors == 0 { dark } else { a },
        Some(0x08) => rgb(hue(t * 0.5), 1.), Some(0x03) => rgb(hue(t * 0.5 - along), 1.),
        Some(0x00) => if f.random { blend(a, b, t.fract()) } else { blend(a, b, smooth(t * 0.5)) },
        Some(0x01) => blend(dark, if t.floor() as i64 % 2 == 0 { a } else { b }, smooth(t)),
        Some(0x04) => { let x = (t - along).rem_euclid(2.); blend(b, a, if x < 1. { smooth(x).powf(0.6) } else { 0. }) }
        Some(0x05) => { let p = 1. - ((t * 0.9).rem_euclid(2.) - 1.).abs(); let x = match f.to() { 3 => (k as f32 + 0.5) / m as f32, _ => (i as f32 + 0.5) / n as f32 }; blend(b, a, (1. - (x - p).abs() * 3.2).max(0.)) }
        Some(0x06) => { let at = (t * 1.4 + (k * 7 % 5) as f32 * 0.37).rem_euclid(1.6); let d = at - along; blend(dark, if (t * 1.4 + k as f32).floor() as i64 % 2 == 0 { a } else { b }, if (0. ..0.5).contains(&d) { 1. - d * 2. } else { 0. }) }
        Some(0x07) => if (i as i64 + (t * 4.) as i64) % 3 == 0 { a } else { dark },
        _ => if along < (t * 0.8).fract() * 1.25 { a } else { dark },
    };
    if g.level { blend(dark, c, f.level as f32 / 100.) } else { c }
}

// ---------- pagina ----------
#[derive(Clone, PartialEq)]
enum State { Idle, /** Windows intreaba */ Asking, Ready { sticks: u8, leds: u8, /** nu se lasa pictata */ own: bool }, No(&'static str) }
static STATE: Mutex<State> = Mutex::new(State::Idle);
/// Ultima alegere netrimisa: daca te joci cu bara, conteaza doar unde ai lasat-o.
static NEXT: (Mutex<Option<[u8; 12]>>, Condvar) = (Mutex::new(None), Condvar::new());
const ICUE: &str = "iCUE.exe";
pub fn sticks() -> (usize, usize) { match *STATE.lock().unwrap() { State::Ready { sticks, leds, .. } => (sticks as usize, (leds as usize).max(1)), _ => (4, 6) } }
pub fn rows() -> Vec<Set> {
    let (f, st) = (Fx::saved(), STATE.lock().unwrap().clone());
    let mut v = vec![];
    let mut add = |head: &str, name, note: &str, what, how| v.push(Set { on: 3, head: head.into(), name, note: note.into(), how, what: K::Ram(what), dev: [0; 32] });
    const TOP: &str = "Lights on the memory";
    add(TOP, "", "", R::Show, How::Show);
    match &st {
        State::Ready { sticks, leds, .. } => add(TOP, "Connected", &format!("{sticks} {}, {leds} lights each. What you choose below shows right away.", if *sticks == 1 { "stick" } else { "sticks" }), R::Word, How::Word),
        State::Asking => add(TOP, "Waiting for your answer", "Windows is asking if Abur may reach the memory.", R::Word, How::Word),
        State::Idle if boot() => add(TOP, "Ready", "What you choose below shows right away.", R::Word, How::Word),
        State::Idle => add(TOP, "Light them up", "Windows asks first. The memory then keeps the lights by itself.", R::Ask, How::Push("Apply", true)),
        State::No(why) => add(TOP, "The lights didn't answer", why, R::Ask, How::Push("Try again", true)),
    }
    if task::runs(ICUE) { add(TOP, "iCUE is running", "It keeps painting its own lights over these.", R::Close, How::Push("Close iCUE", true)) }
    let g = f.of();
    add(TOP, "Come back with Windows", "Windows asks once. After that your lights return by themselves.", R::Boot, How::Flip(boot()));
    if boot() { add(TOP, "Off while you're away", "While the screen saver runs, the screens are off or the PC sleeps.", R::Rest, How::Flip(opts::on(S::RamRest))) }
    const FX: &str = "What they do";
    add(FX, "Effect", if g.paint && matches!(st, State::Ready { own: true, .. }) { "These sticks refused the painted wave, so they play their own" } else { g.note }, R::Kind, How::List(GAMES.iter().enumerate().map(|(i, g)| One::new(g.name, "", i as i32)).collect(), f.game.min(GAMES.len() - 1)));
    if g.random { add(FX, "Random colors", "", R::Random, How::Flip(f.random)) }
    if g.colors > 0 && !(g.random && f.random) { add(FX, if g.colors > 1 { "First color" } else { "Color" }, "", R::A, How::Tint(f.a)) }
    if g.colors > 1 && !(g.random && f.random) { add(FX, "Second color", "", R::B, How::Tint(f.b)) }
    if !g.ways.is_empty() { add(FX, "Direction", "", R::Way, How::List(g.ways.iter().map(|w| One::new(w.0, "", w.1 as i32)).collect(), g.ways.iter().position(|w| w.1 == f.to()).unwrap_or(0))) }
    if g.moves { add(FX, "Speed", "", R::Speed, How::List(["Slow", "Medium", "Fast"].iter().enumerate().map(|(i, s)| One::new(s, "", i as i32)).collect(), f.speed.min(2) as usize)) }
    if g.level { add(FX, "Brightness", "", R::Level, How::Bar { range: (10, 100), step: 5, def: Some(100), val: f.level as i32, say: |v| format!("{v}%") }) }
    v
}
/// Alegerea `v`, pusa peste celelalte; cat tragi, pagina o arata inainte sa fie scrisa.
pub fn with(f: &mut Fx, r: R, v: i32) {
    match r { R::Kind => f.game = v as usize, R::A => f.a = v as u32, R::B => f.b = v as u32, R::Random => f.random = v != 0, R::Way => f.way = v as u8, R::Speed => f.speed = v as u8, R::Level => f.level = v as u8, _ => {} }
}
/// `done`: s-a schimbat ceva pe pagina, de pe alt fir.
pub fn set(r: R, v: i32, done: fn()) {
    let s = match r {
        R::Ask => return start(done),
        R::Close => { std::thread::spawn(move || { task::end(ICUE); done() }); return }
        R::Kind => S::Ram, R::A => S::RamA, R::B => S::RamB, R::Random => S::RamRandom, R::Way => S::RamWay, R::Speed => S::RamSpeed, R::Level => S::RamLevel,
        R::Boot => { std::thread::spawn(move || { if v != 0 { if settle(true) { opts::put(&[(S::RamBoot, 1)], false); start(done) } } else { opts::put(&[(S::RamBoot, 0)], false); settle(false); } done() }); return }
        R::Rest => return opts::put(&[(S::RamRest, v)], false),
        R::Show | R::Word => return,
    };
    opts::put(&[(s, v)], true);
    push();
    // fara intrebare, deci poate porni si singura
    if boot() { start(done) }
}
/// Ai spus sa nu te mai intrebe.
fn boot() -> bool { opts::on(S::RamBoot) }
fn push() { *NEXT.0.lock().unwrap() = Some(Fx::saved().pack()); NEXT.1.notify_all() }

// ---------- teava catre copia cu drepturi de administrator ----------
const PIPE: &str = "\\\\.\\pipe\\Abur.lumini.";
/// Ce raspunde copia: 1 cu cate bete si becuri, 2 dupa fiecare alegere, sau de ce nu se poate.
const WHY: [&str; 4] = ["It needs PawnIO, a small signed driver. Get it from pawnio.eu", "Can't reach the memory on this motherboard. Only AMD works for now.", "No Corsair memory with lights was found.", "The memory didn't take it. Close other lighting apps and try again."];
fn say(s: State, done: fn()) { *STATE.lock().unwrap() = s; done() }
fn start(done: fn()) {
    { let mut s = STATE.lock().unwrap(); if matches!(*s, State::Asking | State::Ready { .. }) { return } *s = State::Asking; }
    done();
    std::thread::spawn(move || { let why = unsafe { talk(done) }; say(why.map_or(State::Idle, State::No), done) });
}
/// Porneste copia si ii trimite alegerile pana se inchide una dintre parti. Intoarce de ce s-a oprit, daca nu a fost „Nu”-ul tau.
unsafe fn talk(done: fn()) -> Option<&'static str> {
    let mut w = match Wire::open(boot()) { Ok(w) => w, Err(e) => return e };
    say(State::Ready { sticks: w.has.0, leds: w.has.1, own: false }, done);
    push();
    loop {
        let m = { let mut n = NEXT.0.lock().unwrap(); loop { if let Some(m) = n.take() { break m } n = NEXT.1.wait(n).unwrap() } };
        // cat ai fost plecat, dockul a stins luminile cu alta copie, iar a noastra a iesit
        let back = match w.tell(&m) { None if boot() => { w = match Wire::open(true) { Ok(w) => w, Err(e) => return e }; w.tell(&m) } b => b };
        let Some((true, refused)) = back else { return Some(WHY[3]) };
        let new = match &mut *STATE.lock().unwrap() { State::Ready { own, .. } if *own != refused => { *own = refused; true } _ => false };
        if new { done() }
    }
}
/// Aprinde ce ai ales sau stinge tot, fara intrebare: cheama copia, ii spune si o lasa. Merge mai departe singura doar
/// daca are ceva de pictat.
pub fn play(on: bool) -> bool {
    let f = Fx::saved();
    if !on && f.game == 0 { return true }
    let m = if on { f } else { Fx { game: 0, ..f } }.pack();
    unsafe { Wire::open(true).is_ok_and(|w| w.tell(&m).is_some_and(|a| a.0)) }
}
/// Teava pana la copie.
struct Wire { p: Owned<HANDLE>, ev: Owned<HANDLE>, child: Option<Owned<HANDLE>>, /** cate bete si cate becuri pe fiecare */ has: (u8, u8) }
impl Wire {
/// `quiet`: prin sarcina, fara intrebare. Fara motiv inseamna ca ai spus tu nu.
unsafe fn open(quiet: bool) -> std::result::Result<Wire, Option<&'static str>> {
    let _ = CoInitializeEx(None, COINIT_APARTMENTTHREADED);
    let no = Some(WHY[3]);
    let mut salt = [0u8; 16];
    let _ = windows::Win32::Security::Cryptography::BCryptGenRandom(None, &mut salt, windows::Win32::Security::Cryptography::BCRYPT_USE_SYSTEM_PREFERRED_RNG);
    let name = format!("{PIPE}{:032x}", u128::from_le_bytes(salt));
    let w = sys::wide(&name);
    let p = Owned::new(CreateNamedPipeW(PCWSTR(w.as_ptr()), PIPE_ACCESS_DUPLEX | FILE_FLAG_FIRST_PIPE_INSTANCE | FILE_FLAG_OVERLAPPED, PIPE_TYPE_BYTE | PIPE_READMODE_BYTE | PIPE_WAIT | PIPE_REJECT_REMOTE_CLIENTS, 1, 64, 64, 0, None));
    if p.is_invalid() { return Err(no) }
    let ev = Owned::new(CreateEventW(None, true, false, None).map_err(|_| no)?);
    let child = if quiet { None } else { Some(Owned::new(launch(&name).ok_or(None)?)) };
    if quiet && !call(&name) { return Err(Some("Windows no longer starts Abur's helper. Turn “Come back with Windows” off and on again.")) }
    let mut w = Wire { p, ev, child, has: (0, 0) };
    let mut o = w.new();
    let r = ConnectNamedPipe(*w.p, Some(&mut o));
    if w.wait(&mut o, r, 15_000).is_none() { return Err(no) }
    // pe teava intra doar copia pornita de noi; cea chemata prin sarcina a aflat numele, ales la intamplare, tot de la noi
    let mut who = 0;
    if let Some(c) = &w.child { if GetNamedPipeClientProcessId(*w.p, &mut who).is_err() || who != GetProcessId(**c) { return Err(no) } }
    match w.hear() { Some([1, sticks, leds]) => { w.has = (sticks, leds); Ok(w) } Some([_, e, _]) => Err(Some(WHY[(e as usize).min(3)])), None => Err(no) }
}
unsafe fn new(&self) -> OVERLAPPED { let _ = ResetEvent(*self.ev); OVERLAPPED { hEvent: *self.ev, ..Default::default() } }
unsafe fn wait(&self, o: &mut OVERLAPPED, r: Result<()>, ms: u32) -> Option<u32> {
        if let Err(e) = r { if e.code() == ERROR_PIPE_CONNECTED.to_hresult() { return Some(0) } if e.code() != ERROR_IO_PENDING.to_hresult() { return None } }
        // copia care moare elibereaza si ea asteptarea
        let on = [*self.ev, self.child.as_ref().map_or(HANDLE::default(), |c| **c)];
        if WaitForMultipleObjects(&on[..1 + self.child.is_some() as usize], false, ms) != WAIT_OBJECT_0 { let _ = CancelIoEx(*self.p, Some(o)); let mut n = 0; let _ = GetOverlappedResult(*self.p, o, &mut n, true); return None }
        let mut n = 0;
        GetOverlappedResult(*self.p, o, &mut n, false).is_ok().then_some(n)
}
unsafe fn hear(&self) -> Option<[u8; 3]> { let (mut b, mut o) = ([0u8; 3], self.new()); let r = ReadFile(*self.p, Some(&mut b), None, Some(&mut o)); (self.wait(&mut o, r, 20_000)? == 3).then_some(b) }
/// Un joc de lumini: l-a luat memoria, si daca nu s-a lasat pictata.
unsafe fn tell(&self, m: &[u8; 12]) -> Option<(bool, bool)> {
    let mut o = self.new();
    let r = WriteFile(*self.p, Some(m), None, Some(&mut o));
    self.wait(&mut o, r, 5_000)?;
    self.hear().and_then(|a| (a[0] == 2).then_some((a[1] == 0, a[2] != 0)))
}
}

// ---------- fara intrebare ----------
const TASK: &str = "Abur lights";
unsafe fn tasks() -> Result<ITaskFolder> {
    let (s, e): (ITaskService, _) = (CoCreateInstance(&TaskScheduler, None, CLSCTX_INPROC_SERVER)?, VARIANT::default());
    s.Connect(&e, &e, &e, &e)?;
    s.GetFolder(&BSTR::from("\\"))
}
/// Cheama copia prin sarcina; numele tevii e singurul lucru pe care i-l spunem.
unsafe fn call(pipe: &str) -> bool {
    #[cfg(feature = "probe")]
    { return fake() && sys::me(&["--lumini".into(), pipe.into()]).spawn().is_ok() }
    #[allow(unreachable_code)]
    tasks().and_then(|f| f.GetTask(&BSTR::from(TASK))?.Run(&VARIANT::from(BSTR::from(pipe)))).is_ok()
}
/// Pune sau scoate sarcina. Windows intreaba, in afara de cazul in care e deja pusa.
fn settle(on: bool) -> bool {
    #[cfg(feature = "probe")]
    { return fake() || on && false }
    #[allow(unreachable_code)]
    unsafe {
        let _ = CoInitializeEx(None, COINIT_APARTMENTTHREADED);
        if on && tasks().and_then(|f| f.GetTask(&BSTR::from(TASK))).is_ok() && home().is_some_and(|h| h.exists()) { return true }
        let Some(h) = run(&format!("--lumini-sarcina {}", if on { "pune" } else { "scoate" })) else { return false };
        let (h, mut code) = (Owned::new(h), 1);
        WaitForSingleObject(*h, 30_000);
        GetExitCodeProcess(*h, &mut code).is_ok() && code == 0
    }
}
/// Locul copiei, unde scrie doar un administrator.
fn home() -> Option<std::path::PathBuf> {
    unsafe {
        let d = SHGetKnownFolderPath(&FOLDERID_ProgramFiles, KF_FLAG_DEFAULT, None).ok()?;
        let p = d.to_string().ok();
        CoTaskMemFree(Some(d.0 as _));
        Some(std::path::Path::new(&p?).join("Abur").join("AburLights.exe"))
    }
}
/// Partea cu drepturi a lui `settle`.
unsafe fn plant(on: bool) -> Result<()> {
    let _ = CoInitializeEx(None, COINIT_APARTMENTTHREADED);
    let (to, f) = (home().ok_or(Error::empty())?, tasks()?);
    let dir = to.parent().ok_or(Error::empty())?;
    if !on {
        let _ = f.DeleteTask(&BSTR::from(TASK), 0);
        // poate inca picteaza: o oprim si o stergem
        instead();
        for n in 0..20 { if n > 0 { std::thread::sleep(Duration::from_millis(100)) } if std::fs::remove_file(&to).is_ok() || !to.exists() { break } }
        let _ = std::fs::remove_dir(dir);
        return Ok(());
    }
    std::fs::create_dir_all(dir)?;
    std::fs::copy(std::env::current_exe()?, &to)?;
    let xml = format!("<Task version=\"1.4\" xmlns=\"http://schemas.microsoft.com/windows/2004/02/mit/task\"><RegistrationInfo><Description>Lets Abur set the lights on the memory without asking each time. Started by Abur, never by itself.</Description></RegistrationInfo><Principals><Principal id=\"Author\"><LogonType>InteractiveToken</LogonType><RunLevel>HighestAvailable</RunLevel></Principal></Principals><Settings><MultipleInstancesPolicy>Parallel</MultipleInstancesPolicy><DisallowStartIfOnBatteries>false</DisallowStartIfOnBatteries><StopIfGoingOnBatteries>false</StopIfGoingOnBatteries><ExecutionTimeLimit>PT0S</ExecutionTimeLimit><Priority>5</Priority></Settings><Actions Context=\"Author\"><Exec><Command>\"{}\"</Command><Arguments>--lumini $(Arg0)</Arguments></Exec></Actions></Task>", to.display().to_string().replace('&', "&amp;"));
    let e = VARIANT::default();
    f.RegisterTask(&BSTR::from(TASK), &BSTR::from(xml), TASK_CREATE_OR_UPDATE.0, &e, &e, TASK_LOGON_INTERACTIVE_TOKEN, &e).map(|_| ())
}
/// Porneste copia. Nimic daca ai spus nu.
unsafe fn launch(pipe: &str) -> Option<HANDLE> { run(&format!("--lumini {pipe}")) }
unsafe fn run(args: &str) -> Option<HANDLE> {
    let (e, a) = (sys::wide(&std::env::current_exe().ok()?.to_string_lossy()), sys::wide(args));
    // proba joaca si rolul memoriei, fara drepturi si fara intrebare
    let verb = if fake() { w!("open") } else { w!("runas") };
    let mut i = SHELLEXECUTEINFOW { cbSize: size_of::<SHELLEXECUTEINFOW>() as u32, fMask: SEE_MASK_NOCLOSEPROCESS | SEE_MASK_NOASYNC, lpVerb: verb, lpFile: PCWSTR(e.as_ptr()), lpParameters: PCWSTR(a.as_ptr()), nShow: SW_HIDE.0, ..Default::default() };
    (ShellExecuteExW(&mut i).is_ok() && !i.hProcess.is_invalid()).then_some(i.hProcess)
}
#[cfg(feature = "probe")]
fn fake() -> bool { std::env::var_os("ABUR_RAM").is_some() }
#[cfg(not(feature = "probe"))]
fn fake() -> bool { false }

// ---------- copia cu drepturi de administrator ----------
/// Stie doar sa gaseasca memoria si sa-i scrie un joc de lumini din tabel.
pub fn main(a: &[String]) -> bool {
    if a.get(1).is_some_and(|x| x == "--lumini-sarcina") && !cfg!(feature = "probe") { std::process::exit(unsafe { plant(a.get(2).is_some_and(|x| x == "pune")) }.is_err() as i32) }
    if a.get(1).is_none_or(|x| x != "--lumini") { return false }
    let Some(name) = a.get(2).filter(|n| n.strip_prefix(PIPE).is_some_and(|r| r.len() == 32 && r.bytes().all(|b| b.is_ascii_hexdigit()))) else { return true };
    let Ok(mut p) = std::fs::OpenOptions::new().read(true).write(true).open(name) else { return true };
    unsafe { instead() }
    #[cfg(feature = "probe")]
    if let Ok(f) = std::env::var("ABUR_RAM") { act(&mut p, Ok(Sim { file: f })); return true }
    let bus = Pawn::open().and_then(|b| { let v = find(&b); if v.is_empty() { Err(2) } else { Ok((b, v)) } });
    act(&mut p, bus.map(|(bus, sticks)| Real { bus, sticks, short: Default::default() }));
    true
}
trait Lamp { fn has(&self) -> (u8, u8); fn light(&self, f: &Fx) -> bool; /** unda noastra, la secunda `t` */ fn paint(&self, f: &Fx, t: f64) -> bool; }
/// Cat asteapta intre doua imagini si cat rabda fara Abur (o versiune noua il inchide si il porneste la loc).
const EACH: u32 = 40;
const ALONE: Duration = Duration::from_secs(if cfg!(feature = "probe") { 3 } else { 20 });
/// Numele dupa care se cheama copiile intre ele; cele de proba nu le ating pe cele adevarate.
fn called() -> Vec<u16> {
    let own = if cfg!(feature = "probe") { std::env::var("ABUR_RAM").unwrap_or_default().replace('\\', "/") } else { String::new() };
    sys::wide(&format!("Local\\Abur.lumini.alta{own}"))
}
/// Picteaza cineva acum? Cea cu drepturi nu ne lasa sa-i deschidem semnul, dar „n-ai voie” inseamna ca exista.
pub fn alive() -> bool {
    match unsafe { OpenEventW(EVENT_MODIFY_STATE, false, PCWSTR(called().as_ptr())) } { Ok(e) => { unsafe { let _ = CloseHandle(e); } true } Err(e) => e.code() == ERROR_ACCESS_DENIED.to_hresult() }
}
fn awake() -> bool { unsafe { FindWindowW(w!("Abur"), None).is_ok() } }
fn act(p: &mut std::fs::File, l: std::result::Result<impl Lamp, u8>) {
    let l = match l { Ok(l) => l, Err(e) => { let _ = p.write_all(&[0, e, 0]); return } };
    let (n, leds) = l.has();
    if p.write_all(&[1, n, leds]).is_err() { return }
    let mut m = [0; 12];
    // alta copie, pornita mai tarziu, o opreste pe cea care picteaza
    let other = unsafe { Owned::new(CreateEventW(None, true, false, PCWSTR(called().as_ptr())).unwrap_or_default()) };
    let mut paint: Option<Fx> = None;
    let (mut open, born, mut seen, mut bad, mut took) = (true, Instant::now(), Instant::now(), 0, 0);
    loop {
        // cat picteaza doar trage cu ochiul la teava; altfel asteapta acolo, fara sa consume nimic
        let came = match paint {
            None if open => p.read_exact(&mut m).is_ok(),
            None => false,
            Some(_) if open => { let mut n = 0; if unsafe { PeekNamedPipe(HANDLE(p.as_raw_handle()), None, 0, None, Some(&mut n), None) }.is_err() { open = false } n >= 12 && p.read_exact(&mut m).is_ok() }
            Some(_) => false,
        };
        if came {
            let f = Fx::unpack(&m);
            // intai jocul memoriei: el ramane daca noi ne oprim; daca e deja acolo, nu mai clipeste degeaba
            let mut ok = f.as_ref().is_some_and(|f| paint.as_ref().is_some_and(|p| f.of().paint && p.effect() == f.effect()) || l.light(f));
            // nu se lasa pictata: merge mai departe cu jocul ei, dar spunem
            let own = ok && f.as_ref().is_some_and(|f| f.of().paint && !(0..3).any(|_| l.paint(f, born.elapsed().as_secs_f64())));
            if own { ok = l.light(f.as_ref().unwrap()) }
            paint = f.filter(|f| ok && !own && f.of().paint);
            (seen, bad) = (Instant::now(), 0);
            if p.write_all(&[2, !ok as u8, own as u8]).is_err() { open = false }
        }
        // teava se rupe cand inchizi setarile; pictatul merge mai departe
        let Some(f) = &paint else { if came && open { continue } return };
        // cat a durat trimiterea se scade din pauza, ca unda sa aiba acelasi ritm pe orice placa
        if unsafe { WaitForSingleObject(*other, EACH.saturating_sub(took).max(5)) } == WAIT_OBJECT_0 { return }
        let t = Instant::now();
        bad = if l.paint(f, born.elapsed().as_secs_f64()) { 0 } else { bad + 1 };
        took = t.elapsed().as_millis() as u32;
        if seen.elapsed() > ALONE / 10 { if open || awake() { seen = Instant::now() } else if seen.elapsed() > ALONE { bad = u32::MAX } }
        // Abur nu mai e, sau memoria nu mai raspunde: ramane jocul ei
        if bad > 100 { l.light(f); return }
    }
}
/// Il opreste pe cel care picteaza acum, daca e vreunul.
unsafe fn instead() {
    let Ok(e) = OpenEventW(EVENT_MODIFY_STATE, false, PCWSTR(called().as_ptr())) else { return };
    let _ = SetEvent(e);
    let _ = CloseHandle(e);
    // numele ramane cat mai traieste el
    for _ in 0..50 { std::thread::sleep(Duration::from_millis(40)); match OpenEventW(EVENT_MODIFY_STATE, false, PCWSTR(called().as_ptr())) { Ok(e) => { let _ = CloseHandle(e); } Err(_) => return } }
}
#[cfg(feature = "probe")]
struct Sim { file: String }
#[cfg(feature = "probe")]
impl Lamp for Sim {
    fn has(&self) -> (u8, u8) { (4, 6) }
    fn light(&self, f: &Fx) -> bool { std::fs::OpenOptions::new().create(true).append(true).open(&self.file).is_ok_and(|mut o| writeln!(o, "{f:?} {:02x?}", f.effect()).is_ok()) }
    fn paint(&self, f: &Fx, t: f64) -> bool { !std::path::Path::new(&format!("{}.refuz", self.file)).exists() && std::fs::OpenOptions::new().create(true).append(true).open(&self.file).is_ok_and(|mut o| writeln!(o, "CADRU {} {t:.3} {:02x?}", std::process::id(), frame(f, t, 6)).is_ok()) }
}

/// Modelele stiute: numarul lor (al doilea al fiecaruia e cu unu mai mare) si cate becuri au.
const MODELS: [(u16, u8); 13] = [(0x0200, 12), (0x0300, 10), (0x0400, 6), (0x0600, 12), (0x0800, 12), (0x0810, 12), (0x0700, 10), (0x0900, 10), (0x0910, 10), (0x0A00, 10), (0x0A10, 10), (0x0B00, 6), (0x0100, 10)];
struct Stick { at: u8, leds: u8 }
struct Real { bus: Pawn, sticks: Vec<Stick>, /** prin placa asta nu trec siruri */ short: std::cell::Cell<bool> }
impl Lamp for Real {
    fn has(&self) -> (u8, u8) { (self.sticks.len() as u8, self.sticks[0].leds) }
    fn light(&self, f: &Fx) -> bool { self.bus.calm(false); let e = f.effect(); write(&self.bus, &self.sticks.iter().map(|s| (s.at, e.to_vec())).collect::<Vec<_>>()) }
    fn paint(&self, f: &Fx, t: f64) -> bool { self.bus.calm(true); self.bus.alone(|| {
        let all = |short: bool| self.sticks.iter().filter(|s| { let d = frame(f, t, s.leds as usize); if short { bits(&self.bus, s.at, &d) } else { send(&self.bus, s.at, &d) } }).count();
        // daca niciun bat nu ia imaginea intreaga, o primesc pe bucati
        let mut n = all(self.short.get());
        if n == 0 { self.short.set(!self.short.get()); n = all(self.short.get()) }
        n == self.sticks.len()
    }) == Some(true) }
}
trait Bus { fn get(&self, at: u8, reg: u8) -> Option<u8>; fn put(&self, at: u8, reg: u8, v: u8) -> bool; /** pana la 32 de octeti deodata */ fn many(&self, at: u8, reg: u8, d: &[u8]) -> bool; /** doi octeti */ fn pair(&self, at: u8, reg: u8, v: [u8; 2]) -> bool; /** cat ruleaza `f`, nimeni altcineva nu vorbeste cu memoria */ fn alone<T>(&self, f: impl FnOnce() -> T) -> Option<T>; fn rest(&self, ms: u64) { std::thread::sleep(Duration::from_millis(ms)) } }
fn crc(b: &[u8]) -> u8 { b.iter().fold(0, |c, x| (0..8).fold(c ^ x, |c, _| if c & 0x80 != 0 { c << 1 ^ 7 } else { c << 1 })) }
/// Betele care raspund ca un controler Corsair. La adresele 0x50..0x57 stau datele memoriei: nu le atingem niciodata.
fn find(b: &impl Bus) -> Vec<Stick> {
    // intai adresele de la DDR4; celelalte sunt de la DDR5
    for r in [0x58..=0x5Fu8, 0x18..=0x1F] {
        let v: Vec<Stick> = r.filter_map(|at| { let s = b.alone(|| who(b, at)).flatten(); b.rest(10); s }).collect();
        if !v.is_empty() { return v }
    }
    vec![]
}
fn who(b: &impl Bus, at: u8) -> Option<Stick> {
    if !matches!(b.get(at, 0x43)?, 0x1A..=0x1C) || !matches!(b.get(at, 0x44)?, 1 | 3 | 4) { return None }
    for _ in 0..3 {
        if !b.put(at, 0x61, 0) || !b.put(at, 0x21, 0) { continue }
        let d: Vec<u8> = (0..32).map_while(|_| b.get(at, 0x40)).collect();
        if d.len() < 32 || b.get(at, 0x42) != Some(crc(&d)) { b.rest(5); continue }
        let id = u16::from_le_bytes([d[2], d[3]]);
        return MODELS.iter().find(|m| m.0 == id & !1).map(|m| Stick { at, leds: m.1 });
    }
    None
}
/// O imagine intreaga, dintr-o data: 32 de octeti, iar ce nu incape vine dupa.
fn send(b: &impl Bus, at: u8, d: &[u8]) -> bool {
    let mut v = [0; 32];
    let n = d.len().min(32);
    v[..n].copy_from_slice(&d[..n]);
    b.many(at, 0x31, &v) && (d.len() <= 32 || b.many(at, 0x32, &d[32..]))
}
/// Aceeasi imagine, pentru o placa prin care nu trec siruri: cate cinci octeti in doua scrieri scurte, al treilea fiind
/// rupt in doua si ascuns in numarul locului unde scriem. Prima scriere incepe imaginea, celelalte o continua.
fn bits(b: &impl Bus, at: u8, d: &[u8]) -> bool {
    d.chunks(5).enumerate().all(|(k, c)| {
        let g = |i: usize| c.get(i).copied().unwrap_or(0);
        b.pair(at, if k == 0 { 0x90 } else { 0xA0 } | g(2) & 15, [g(0), g(1)]) && (c.len() < 3 || b.pair(at, 0xA0 | g(2) >> 4, [g(3), g(4)]))
    })
}
/// Trimite fiecarui bat octetii lui. Ii porneste abia dupa ce i-au primit toate, una dupa alta, ca sa plece deodata;
/// unul care nu i-a primit intregi ramane cum era.
fn write(b: &impl Bus, to: &[(u8, Vec<u8>)]) -> bool {
    let load = |at: u8, d: &[u8]| (0..4).any(|n| {
        if n > 0 { b.rest(15) }
        b.put(at, 0x0B, 0) && b.put(at, 0x21, 0) && d.iter().all(|x| b.put(at, 0x20, *x)) && b.get(at, 0x42) == Some(crc(d))
    });
    let go = || {
        let full: Vec<u8> = to.iter().filter(|(at, d)| load(*at, d)).map(|t| t.0).collect();
        let lit: Vec<u8> = full.into_iter().filter(|at| b.put(*at, 0x82, 1)).collect();
        lit.iter().filter(|at| (0..20).any(|_| { let ok = b.get(**at, 0x30).is_some_and(|s| s & 8 == 0); if !ok { b.rest(10) } ok })).count() == to.len()
    };
    // cat vorbeste altcineva cu memoria, mai incearca
    (0..4).find_map(|n| { if n > 0 { b.rest(15) } b.alone(go) }) == Some(true)
}

/// PawnIO ruleaza doar module semnate; al nostru e cel pentru placile AMD, din PawnIO.Modules 0.2.12
/// (github.com/namazso/PawnIO.Modules, LGPL 2.1; licenta e langa el, in assets).
const MODULE: &[u8] = include_bytes!("../assets/SmbusPIIX4.bin");
type Exec = unsafe extern "system" fn(HANDLE, PCSTR, *const u64, usize, *mut u64, usize, *mut usize) -> HRESULT;
struct Pawn { h: HANDLE, exec: Exec, shut: unsafe extern "system" fn(HANDLE) -> HRESULT, one: Owned<HANDLE>, calm: std::cell::Cell<bool> }
impl Drop for Pawn { fn drop(&mut self) { unsafe { let _ = (self.shut)(self.h); } } }
impl Pawn {
    fn open() -> std::result::Result<Pawn, u8> {
        unsafe {
            // din locul unde scriu doar administratorii, nu de unde zice mediul
            let dir = SHGetKnownFolderPath(&FOLDERID_ProgramFiles, KF_FLAG_DEFAULT, None).map_err(|_| 0u8)?;
            let path = sys::wide(&format!("{}\\PawnIO\\PawnIOLib.dll", dir.to_string().unwrap_or_default()));
            CoTaskMemFree(Some(dir.0 as _));
            let m = LoadLibraryExW(PCWSTR(path.as_ptr()), None, LOAD_LIBRARY_SEARCH_DLL_LOAD_DIR | LOAD_LIBRARY_SEARCH_SYSTEM32).map_err(|_| 0u8)?;
            let f = |n: PCSTR| GetProcAddress(m, n).ok_or(0u8);
            let open: unsafe extern "system" fn(*mut HANDLE) -> HRESULT = std::mem::transmute(f(s!("pawnio_open"))?);
            let load: unsafe extern "system" fn(HANDLE, *const u8, usize) -> HRESULT = std::mem::transmute(f(s!("pawnio_load"))?);
            let (exec, shut) = (std::mem::transmute::<_, Exec>(f(s!("pawnio_execute"))?), std::mem::transmute(f(s!("pawnio_close"))?));
            // acelasi lacat ca la celelalte programe care vorbesc cu placa
            let one = Owned::new(CreateMutexW(None, false, w!("Global\\Access_SMBUS.HTP.Method")).map_err(|_| 3u8)?);
            let mut h = HANDLE::default();
            if open(&mut h).is_err() { return Err(0) }
            let p = Pawn { h, exec, shut, one, calm: Default::default() };
            if load(h, MODULE.as_ptr(), MODULE.len()).is_err() { return Err(1) }
            Ok(p)
        }
    }
    fn run(&self, n: PCSTR, i: &[u64], o: &mut [u64]) -> bool { let mut z = 0; unsafe { (self.exec)(self.h, n, i.as_ptr(), i.len(), o.as_mut_ptr(), o.len(), &mut z).is_ok() } }
    /// Cat pictam, modulul doarme in timpul unei scrieri lungi, in loc sa tina procesorul pe loc; pentru asta ceasul trebuie
    /// sa bata la o milisecunda, altfel ar dormi cate 15. Comenzile scurte merg mai repede fara somn.
    fn calm(&self, on: bool) {
        if self.calm.replace(on) == on { return }
        unsafe { let _ = if on { timeBeginPeriod(1) } else { timeEndPeriod(1) }; }
        self.run(s!("ioctl_set_sleep_mode"), &[on as u64], &mut []);
    }
    /// 2 inseamna „un octet”; citirea e 1, scrierea 0.
    fn xfer(&self, at: u8, read: bool, reg: u8, v: u8) -> Option<u8> { let mut o = [0; 5]; self.run(s!("ioctl_smbus_xfer"), &[at as u64, read as u64, reg as u64, 2, v as u64, 0, 0, 0, 0], &mut o).then_some(o[0] as u8) }
}
impl Bus for Pawn {
    fn get(&self, at: u8, reg: u8) -> Option<u8> { self.xfer(at, true, reg, 0) }
    fn put(&self, at: u8, reg: u8, v: u8) -> bool { self.xfer(at, false, reg, v).is_some() }
    fn many(&self, at: u8, reg: u8, d: &[u8]) -> bool {
        // intai cati sunt, apoi ei, pe rand, in cinci numere mari; 5 inseamna „un sir”
        let mut b = [0u8; 40];
        if d.len() > 32 { return false }
        b[0] = d.len() as u8;
        b[1..=d.len()].copy_from_slice(d);
        let mut i = [at as u64, 0, reg as u64, 5, 0, 0, 0, 0, 0];
        for (k, c) in b.chunks(8).enumerate() { i[4 + k] = u64::from_le_bytes(c.try_into().unwrap()) }
        self.run(s!("ioctl_smbus_xfer"), &i, &mut [0; 5])
    }
    fn pair(&self, at: u8, reg: u8, v: [u8; 2]) -> bool { self.run(s!("ioctl_smbus_xfer"), &[at as u64, 0, reg as u64, 3, u16::from_le_bytes(v) as u64, 0, 0, 0, 0], &mut [0; 5]) }
    fn alone<T>(&self, f: impl FnOnce() -> T) -> Option<T> {
        unsafe {
            if !matches!(WaitForSingleObject(*self.one, 3000), WAIT_OBJECT_0 | WAIT_ABANDONED) { return None }
            // alt program putea sa lase ales alt drum
            let r = self.run(s!("ioctl_piix4_port_sel"), &[0], &mut [0]).then(f);
            let _ = ReleaseMutex(*self.one);
            r
        }
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use std::cell::RefCell;
    use std::collections::HashMap;
    /// O memorie de jucarie: tine minte tot ce i s-a scris si raspunde ca una adevarata.
    #[derive(Default)]
    struct Toy { at: Vec<u8>, id: u16, buf: RefCell<HashMap<u8, Vec<u8>>>, pos: RefCell<usize>, info: RefCell<bool>, lit: RefCell<HashMap<u8, (u8, Vec<u8>)>>, seen: RefCell<Vec<u8>>, /** cate scrieri strica */ bad: RefCell<u32>, /** cine a pornit si cat primisera toate atunci */ order: RefCell<Vec<(u8, usize)>> }
    impl Toy { fn data(&self) -> Vec<u8> { let mut d = vec![0; 32]; d[0] = 0x1C; d[1] = 0x1B; d[2..4].copy_from_slice(&self.id.to_le_bytes()); d[28] = 4; d } }
    impl Bus for Toy {
        fn get(&self, at: u8, reg: u8) -> Option<u8> {
            self.seen.borrow_mut().push(at);
            if !self.at.contains(&at) { return None }
            Some(match reg { 0x43 => 0x1B, 0x44 => 4, 0x40 => { let mut p = self.pos.borrow_mut(); *p += 1; self.data()[*p - 1] } 0x42 => if *self.info.borrow() { crc(&self.data()) } else { crc(&self.buf.borrow()[&at]) }, _ => 0 })
        }
        fn put(&self, at: u8, reg: u8, v: u8) -> bool {
            self.seen.borrow_mut().push(at);
            match reg {
                0x61 => *self.info.borrow_mut() = true, 0x21 => *self.pos.borrow_mut() = 0, 0x0B => { self.buf.borrow_mut().insert(at, vec![]); *self.info.borrow_mut() = false }
                0x20 => { let mut b = self.bad.borrow_mut(); let v = if *b > 0 { *b -= 1; v ^ 1 } else { v }; self.buf.borrow_mut().entry(at).or_default().push(v) }
                0x82 => { self.lit.borrow_mut().insert(at, (v, self.buf.borrow()[&at].clone())); self.order.borrow_mut().push((at, self.buf.borrow().values().map(|b| b.len()).sum())) } _ => return false,
            }
            self.at.contains(&at)
        }
        fn many(&self, at: u8, reg: u8, d: &[u8]) -> bool { self.seen.borrow_mut().push(at); self.lit.borrow_mut().insert(at, (reg, d.to_vec())); self.at.contains(&at) }
        fn pair(&self, at: u8, reg: u8, v: [u8; 2]) -> bool { self.buf.borrow_mut().entry(at).or_default().extend([reg, v[0], v[1]]); self.at.contains(&at) }
        fn alone<T>(&self, f: impl FnOnce() -> T) -> Option<T> { Some(f()) }
        fn rest(&self, _: u64) {}
    }
    const FX: Fx = Fx { game: 3, a: 0x112233, b: 0x445566, random: false, way: 2, speed: 1, level: 50 };
    #[test] fn finds_only_the_light_controllers() {
        let t = Toy { at: vec![0x50, 0x51, 0x58, 0x59, 0x5A, 0x5B], id: 0x0401, ..Default::default() };
        assert_eq!(find(&t).iter().map(|s| (s.at, s.leds)).collect::<Vec<_>>(), [(0x58, 6), (0x59, 6), (0x5A, 6), (0x5B, 6)]);
        // datele memoriei n-au fost nici macar intrebate
        assert!(t.seen.borrow().iter().all(|a| !(0x50..0x58).contains(a)));
        // un model nestiut ramane in pace
        assert!(find(&Toy { at: vec![0x58], id: 0x1234, ..Default::default() }).is_empty());
    }
    #[test] fn effects_arrive_whole_or_not_at_all() {
        let t = Toy { at: vec![0x58], id: 0x0400, ..Default::default() };
        let one = |f: &Fx| write(&t, &[(0x58, f.effect().to_vec())]);
        assert!(one(&FX));
        assert_eq!(t.lit.borrow()[&0x58], (1, vec![3, 1, 1, 2, 0, 0, 0, 0, 0, 0, 0, 0, 0, 0, 0, 0, 0, 0, 0, 0]));
        // un octet stricat pe drum: se trimite din nou
        *t.bad.borrow_mut() = 1;
        let f = Fx { game: 7, ..FX };
        assert!(one(&f));
        assert_eq!(t.lit.borrow()[&0x58].1[..12], [4, 1, 1, 2, 0x11, 0x22, 0x33, 127, 0x44, 0x55, 0x66, 127]);
        // stricat mereu: ramane ce era
        *t.bad.borrow_mut() = 1000;
        assert!(!one(&FX) && t.lit.borrow()[&0x58].1[0] == 4);
        assert_eq!(crc(b"123456789"), 0xF4);
    }
    #[test] fn all_sticks_start_together() {
        let t = Toy { at: vec![0x58, 0x59, 0x5B], id: 0x0400, ..Default::default() };
        let to = |v: &[u8]| v.iter().map(|at| (*at, FX.effect().to_vec())).collect::<Vec<_>>();
        assert!(write(&t, &to(&[0x58, 0x59, 0x5B])));
        // primul porneste abia cand ultimul are toti octetii, iar intre porniri nu se asteapta nimic
        assert_eq!(*t.order.borrow(), [(0x58, 60), (0x59, 60), (0x5B, 60)]);
        let seen = t.seen.borrow(); assert_eq!(seen[seen.len() - 6..], [0x58, 0x59, 0x5B, 0x58, 0x59, 0x5B]); drop(seen);
        // unul mut nu le stinge pe celelalte, dar se spune
        t.order.borrow_mut().clear();
        assert!(!write(&t, &to(&[0x58, 0x5A, 0x5B])) && t.order.borrow().iter().map(|o| o.0).eq([0x58, 0x5B]));
    }
    /// Ca joc al memoriei, nu ca niste culori pe care le-ar tine deoparte; si asa cum le primeste o copie mai veche.
    #[test] fn dark_and_one_color_are_effects_too() {
        for (game, c) in [(0, [0, 0, 0, 0]), (1, [0x11, 0x22, 0x33, 127])] {
            let f = Fx { game, random: true, ..FX };
            let sent = Fx::unpack(&f.pack()).unwrap();
            assert_eq!((GAMES[sent.game].name, f.effect()), ("Color shift", sent.effect()));
            let e = f.effect();
            assert!(e[..4] == [0, 1, 1, 0] && e[4..8] == c && e[8..12] == c && e[12..] == [0; 8]);
        }
        // la intamplare: fara culorile alese; directia necunoscuta devine prima din lista
        assert_eq!(Fx { game: 9, random: true, way: 3, ..FX }.effect()[..4], [6, 1, 0, 0]);
    }
    /// Ce arata iCUE pe cele sase becuri, citit cu uneltele Corsair la cateva clipe diferite.
    #[test] fn the_painted_wave_is_the_one_from_icue() {
        let f = Fx { game: 4, way: 1, level: 100, ..FX };
        let real = [(0.0, [(185, 255, 0), (255, 232, 0), (255, 173, 0), (255, 114, 0), (255, 56, 0), (252, 0, 5)]), (4.669, [(82, 0, 209), (51, 0, 219), (16, 0, 244), (0, 62, 193), (0, 179, 76), (42, 255, 0)]), (9.32, [(255, 115, 0), (255, 57, 0), (254, 0, 2), (195, 0, 120), (136, 0, 237), (107, 0, 234)])];
        // unde era in tura lui cand a inceput masuratoarea
        let zero = (0..1000).min_by_key(|k| (0..6).map(|i| { let (a, b) = (flow(&f, *k as f64 / 300., i, 6), real[0].1[i]); (a[0] as i32 - b.0).abs() + (a[1] as i32 - b.1).abs() + (a[2] as i32 - b.2).abs() }).sum::<i32>()).unwrap() as f64 / 300.;
        for (t, v) in real { for (i, c) in v.iter().enumerate() { let a = flow(&f, zero + t, i, 6); assert!((a[0] as i32 - c.0).abs().max((a[1] as i32 - c.1).abs()).max((a[2] as i32 - c.2).abs()) < 26, "{t} {i}: {a:?} {c:?}") } }
        // in sus e aceeasi unda, intoarsa; luminozitatea o stinge
        assert_eq!(flow(&Fx { way: 0, ..f }, 1., 5, 6), flow(&f, 1., 0, 6));
        assert_eq!(frame(&Fx { level: 0, ..f }, 1., 2)[..7], [2, 0, 0, 0, 0, 0, 0]);
        // cand ne oprim, memoria ramane cu unda ei
        assert_eq!(f.effect()[..4], [3, 1, 1, 1]);
    }
    #[test] fn a_painted_frame_goes_whole() {
        let t = Toy { at: vec![0x58], id: 0x0400, ..Default::default() };
        let (f, n) = (Fx { game: 4, way: 1, ..FX }, |n| frame(&FX, 0., n).len());
        assert!((n(6), n(12)) == (20, 38) && send(&t, 0x58, &frame(&f, 1., 6)));
        let (reg, v) = t.lit.borrow()[&0x58].clone();
        assert_eq!((reg, v.len(), v[0], crc(&v[..19]), &v[20..]), (0x31, 32, 6, v[19], &[0u8; 12][..]));
        assert!(send(&t, 0x58, &frame(&f, 1., 12)) && t.lit.borrow()[&0x58].0 == 0x32 && t.lit.borrow()[&0x58].1.len() == 6);
        assert!(!send(&t, 0x59, &v));
        // pe bucati: pusi la loc, sunt aceiasi octeti
        for n in [6, 10, 12] {
            let d = frame(&f, 1., n);
            t.buf.borrow_mut().clear();
            assert!(bits(&t, 0x58, &d));
            let (w, mut back) = (t.buf.borrow()[&0x58].clone(), vec![]);
            assert!(w[0] >> 4 == 9 && w[3..].chunks(3).all(|c| c[0] >> 4 == 10));
            for c in w.chunks(6) { back.extend([c[1], c[2]]); if c.len() == 6 { back.extend([c[0] & 15 | c[3] << 4, c[4], c[5]]) } }
            back.truncate(d.len());
            assert_eq!(back, d);
        }
    }
    #[test] fn the_helper_takes_only_what_it_knows() {
        assert_eq!(Fx::unpack(&FX.pack()), Some(FX));
        for (i, v) in [(0, 2), (1, GAMES.len() as u8), (2, 3), (3, 2), (4, 4), (5, 101)] { let mut m = FX.pack(); m[i] = v; assert_eq!(Fx::unpack(&m), None, "{i}") }
    }
    #[test] fn colors_find_their_place() {
        assert_eq!((hue(0.), hue(1. / 3.), hue(2. / 3.), hue(1. / 6.)), (0xff0000, 0x00ff00, 0x0000ff, 0xffff00));
        for h in [0., 0.1, 0.34, 0.5, 0.77, 0.95] { assert!((place(hue(h)).unwrap() - h).abs() < 0.01, "{h}") }
        assert_eq!((place(0xffffff), place(0)), (None, None));
        for g in 0..GAMES.len() { for t in 0..200 { for i in 0..6 { let c = look(&Fx { game: g, random: t % 2 == 0, ..FX }, t as f32 * 0.13, (i % 4, 4), (i, 6)); assert!([c.r, c.g, c.b].iter().all(|v| (-0.001..=1.001).contains(v)), "{g} {t} {i}") } } }
    }
}
