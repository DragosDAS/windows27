//! Fisiere si texte intre aparatele din aceeasi casa, pe limba lui LocalSend (protocolul 2.1), deci merge cu orice telefon
//! care il are. Totul ramane in reteaua ta. Ascultam pe doua fire care dorm pana le striga cineva; oprit din setari, nu exista deloc.
use crate::app::{post, Ui};
use crate::opts::{self, S};
use crate::sys;
use serde_json::{json, Value};
use std::collections::HashMap;
use std::io::{self, BufReader, Read, Write};
use std::net::*;
use std::path::{Path, PathBuf};
use std::sync::atomic::{AtomicBool, AtomicU64, AtomicUsize, Ordering::SeqCst};
use std::sync::{Arc, Condvar, Mutex};
use std::time::{Duration, Instant, SystemTime};
use windows::Win32::UI::Shell::*;

mod http;
mod tls;
use http::{bad, Body};
use tls::{Line, Own};

const PORT: u16 = 53317;
const GROUP: Ipv4Addr = Ipv4Addr::new(224, 0, 0, 167);
const API: &str = "/api/localsend/v2/";
/// cate fisiere incap intr-o trimitere
const MANY: usize = 20_000;

/// Un aparat din retea.
#[derive(Clone, PartialEq, Debug)]
pub struct Peer { pub name: String, pub model: String, pub kind: char, pub ip: IpAddr, port: u16, safe: bool, mark: String }
#[derive(Clone)]
pub enum What { Files(Vec<PathBuf>), Text(String) }
/// Cum s-a terminat.
pub enum End { /** ce s-a salvat si cate nu */ Saved(Vec<PathBuf>, usize), Sent, /** nu vrea */ No, Busy, Pin, /** celalalt a oprit */ Left, Fail(&'static str) }
pub enum News {
    /// gata de treaba, sau de ce nu
    On(Result<(), &'static str>),
    /// de trimis: venit din fereastra de fisiere, de pe desktop sau din cautare
    Send(What),
    /// s-a mai gasit un aparat
    Seen,
    /// cineva vrea sa trimita; asteapta raspuns
    Ask(Arc<Job>, /** nu mai intreaba */ bool), Text(String, String),
    End(u64, End),
}
/// O trimitere, intr-o parte sau in cealalta. Cartonasul se uita singur la cat e gata.
pub struct Job { pub id: u64, pub who: String, ip: IpAddr, pub names: Vec<String>, pub many: usize, pub total: u64, pub got: AtomicU64, pub now: Mutex<String>, stop: AtomicBool, line: Mutex<Option<TcpStream>>, seen: AtomicU64, /** cate conexiuni scriu chiar acum */ busy: AtomicUsize }
impl Job {
    fn new(who: String, ip: IpAddr, names: Vec<String>, many: usize, total: u64) -> Arc<Job> {
        static N: AtomicU64 = AtomicU64::new(1);
        Arc::new(Job { id: N.fetch_add(1, SeqCst), who, ip, names, many, total, got: AtomicU64::new(0), now: Mutex::default(), stop: AtomicBool::new(false), line: Mutex::new(None), seen: AtomicU64::new(ticks()), busy: AtomicUsize::new(0) })
    }
    fn off(&self) -> bool { self.stop.load(SeqCst) }
    fn end(&self) { self.stop.store(true, SeqCst); if let Some(s) = self.line.lock().unwrap().take() { cut(&s) } }
}
fn ticks() -> u64 { crate::app::tick() }

/// Ce primim acum.
struct Guest { job: Arc<Job>, sid: String, say: Option<bool>, files: HashMap<String, Slot>, left: usize, dir: PathBuf, /** folderele lui de la varf si cum le-am spus noi */ roots: HashMap<String, String>, saved: Vec<PathBuf>, bad: usize, back: Option<Peer> }
struct Slot { token: String, path: PathBuf, size: u64, when: Option<SystemTime> }
struct Live { stop: AtomicBool, own: Arc<Own>, home: Ipv4Addr, port: u16, udp: UdpSocket, calls: AtomicUsize, answers: AtomicUsize }

static LIVE: Mutex<Option<Arc<Live>>> = Mutex::new(None);
/// cat dureaza pornirea, a doua cerere asteapta
static TURN: Mutex<()> = Mutex::new(());
static GUEST: Mutex<Option<Guest>> = Mutex::new(None);
static BELL: Condvar = Condvar::new();
static OUT: Mutex<Option<Arc<Job>>> = Mutex::new(None);
static SEEN: Mutex<Vec<Peer>> = Mutex::new(vec![]);

fn bg(f: impl FnOnce() + Send + 'static) -> bool { std::thread::Builder::new().stack_size(512 << 10).spawn(f).is_ok() }

// ---------- pornit si oprit ----------
pub fn set(on: bool) {
    bg(move || {
        let _turn = TURN.lock().unwrap();
        let was = LIVE.lock().unwrap().take_if(|_| !on);
        if let Some(l) = was { l.end(); if let Some(j) = OUT.lock().unwrap().take() { j.end() } if let Some(g) = GUEST.lock().unwrap().take() { g.job.end(); BELL.notify_all() } SEEN.lock().unwrap().clear() }
        if on && LIVE.lock().unwrap().is_none() {
            let r = Live::start(place()).map(|l| *LIVE.lock().unwrap() = Some(l));
            if let Err(e) = &r { crate::log(&format!("aproape: {e}")) }
            post(Ui::Beam(News::On(r)))
        }
    });
}
/// Unde ascultam: peste tot in casa; probele numai inauntrul calculatorului.
fn place() -> (Ipv4Addr, u16) {
    #[cfg(feature = "probe")]
    if let Some(p) = std::env::var("ABUR_APROAPE").ok().and_then(|p| p.parse().ok()) { return (Ipv4Addr::LOCALHOST, p) }
    (Ipv4Addr::UNSPECIFIED, PORT)
}
impl Live {
    fn start((home, first): (Ipv4Addr, u16)) -> Result<Arc<Live>, &'static str> {
        let own = Arc::new(Own::get().ok_or("Windows couldn't make a key for it.")?);
        // locul obisnuit poate fi luat de LocalSend insusi; ceilalti afla din anunt unde suntem
        let tcp = (0..20).find_map(|i| TcpListener::bind((home, first + i)).ok()).ok_or("Another app is using its place on the network.")?;
        let port = tcp.local_addr().map_err(|_| "The network didn't answer.")?.port();
        let udp = ears(home, first).map_err(|_| "The network didn't answer.")?;
        let l = Arc::new(Live { stop: AtomicBool::new(false), own, home, port, udp, calls: AtomicUsize::new(0), answers: AtomicUsize::new(0) });
        let (a, b) = (l.clone(), l.clone());
        if !bg(move || a.doors(tcp)) || !bg(move || b.hear()) { l.end(); return Err("Windows couldn't start it.") }
        Ok(l)
    }
    /// Firele dorm in retea: le trezim cu o vizita de-a noastra.
    fn end(&self) {
        self.stop.store(true, SeqCst);
        let me = Ipv4Addr::LOCALHOST;
        let _ = TcpStream::connect_timeout(&(me, self.port).into(), Duration::from_millis(500));
        if let (Ok(s), Ok(a)) = (UdpSocket::bind((me, 0)), self.udp.local_addr()) { let _ = s.send_to(b"-", (me, a.port())); }
    }
    fn off(&self) -> bool { self.stop.load(SeqCst) }
    fn alone(&self) -> bool { self.home.is_loopback() }
    fn doors(self: Arc<Live>, tcp: TcpListener) {
        loop {
            let got = tcp.accept();
            if self.off() { return }
            let Ok((s, from)) = got else { std::thread::sleep(Duration::from_millis(100)); continue };
            // numai vecinii, si nu oricat de multi odata
            if !near(from.ip()) || self.calls.load(SeqCst) >= 32 { continue }
            self.calls.fetch_add(1, SeqCst);
            let l = self.clone();
            if !bg(move || { let _ = l.serve(s, from.ip()); l.calls.fetch_sub(1, SeqCst); }) { self.calls.fetch_sub(1, SeqCst); }
        }
    }
    /// Cine suntem, pentru ceilalti.
    fn card(&self, call: Option<bool>) -> Value {
        let mut v = json!({ "alias": name(), "version": "2.1", "deviceModel": "Windows", "deviceType": "desktop", "fingerprint": self.own.mark, "port": self.port, "protocol": "https", "download": false });
        if let Some(c) = call { v["announce"] = c.into(); v["announcement"] = c.into() }
        v
    }

    // ---------- cine e prin preajma ----------
    fn hear(self: Arc<Live>) {
        let (mut b, mut at, mut last) = ([0u8; 4096], self.join(), Instant::now());
        self.call(true);
        loop {
            let got = self.udp.recv_from(&mut b);
            if self.off() { return }
            match got {
                Ok((n, from)) => if let Ok(v) = serde_json::from_slice::<Value>(&b[..n]) { if near(from.ip()) { self.heard(&v, from.ip()) } },
                Err(e) if matches!(e.kind(), io::ErrorKind::TimedOut | io::ErrorKind::WouldBlock) => {}
                Err(_) => std::thread::sleep(Duration::from_millis(200)),
            }
            // alta retea, sau calculatorul tocmai s-a trezit: ne asezam din nou
            let gap = last.elapsed();
            if gap > Duration::from_secs(50) { last = Instant::now(); if homes() != at || gap > Duration::from_secs(150) { at = self.join(); self.call(true) } }
        }
    }
    fn join(&self) -> Vec<Ipv4Addr> {
        let v = homes();
        if self.alone() { return v }
        for h in &v { let _ = self.udp.leave_multicast_v4(&GROUP, h); let _ = self.udp.join_multicast_v4(&GROUP, h); }
        v
    }
    /// „Sunt aici”, in fiecare retea. `ask`: raspundeti-mi.
    fn call(&self, ask: bool) {
        let m = self.card(Some(ask)).to_string();
        // in probe, vecinul sta la portul urmator
        if self.alone() { let _ = self.udp.send_to(m.as_bytes(), (self.home, self.udp.local_addr().map_or(0, |a| a.port()) ^ 1)); return }
        for h in homes() { if let Ok(s) = out(h) { let _ = s.send_to(m.as_bytes(), (GROUP, PORT)); } }
    }
    fn heard(self: &Arc<Live>, v: &Value, ip: IpAddr) {
        let Some(p) = peer(v, ip).filter(|p| p.mark != self.own.mark) else { return };
        see(p.clone());
        if v["announce"] != true && v["announcement"] != true { return }
        if self.answers.fetch_add(1, SeqCst) >= 4 { self.answers.fetch_sub(1, SeqCst); return }
        let l = self.clone();
        let ok = bg(move || {
            let hi = l.card(None).to_string();
            let r = Talk::to(&l.own, &p, None).and_then(|mut t| t.json("register", &hi, 5));
            if r.is_err() { l.call(false) }
            l.answers.fetch_sub(1, SeqCst);
        });
        if !ok { self.answers.fetch_sub(1, SeqCst); }
    }
    /// Cand routerul nu lasa anunturile sa treaca: batem pe rand la fiecare usa din retea, ca LocalSend.
    fn sweep(self: &Arc<Live>) {
        let hi = self.card(None).to_string();
        for h in homes().into_iter().filter(|h| h.is_private()).take(3) {
            let (next, [a, b, c, me]) = (Arc::new(AtomicUsize::new(1)), h.octets());
            for _ in 0..32 {
                let (l, next, hi) = (self.clone(), next.clone(), hi.clone());
                bg(move || loop {
                    let n = next.fetch_add(1, SeqCst);
                    if n > 254 || l.off() || !looking() { return }
                    let ip = IpAddr::from([a, b, c, n as u8]);
                    if n as u8 == me || TcpStream::connect_timeout(&(ip, PORT).into(), Duration::from_millis(600)).is_err() { continue }
                    for safe in [true, false] {
                        let p = Peer { name: String::new(), model: String::new(), kind: ' ', ip, port: PORT, safe, mark: String::new() };
                        let Ok(mut t) = Talk::to(&l.own, &p, None) else { continue };
                        let Ok((200, b)) = t.json("register", &hi, 4) else { continue };
                        let Some(mut q) = serde_json::from_slice::<Value>(&b).ok().and_then(|v| peer(&v, ip)) else { continue };
                        (q.port, q.safe) = (PORT, safe);
                        if safe { q.mark = t.mark.clone() }
                        if q.mark != l.own.mark { see(q) }
                        break
                    }
                });
            }
        }
    }

    // ---------- ce ne cer ----------
    fn serve(self: &Arc<Live>, s: TcpStream, ip: IpAddr) -> io::Result<()> {
        let _ = s.set_nodelay(true);
        s.set_read_timeout(Some(Duration::from_secs(20)))?;
        s.set_write_timeout(Some(Duration::from_secs(20)))?;
        let mut r = BufReader::with_capacity(16 << 10, Line::new(self.own.clone(), s, false)?);
        while let Some(h) = http::head(&mut r)? {
            if self.off() { break }
            let mut w = h.first.split(' ');
            let (how, at) = (w.next().unwrap_or(""), w.next().unwrap_or(""));
            let (path, args) = http::split(at);
            let arg = |k: &str| args.iter().find(|a| a.0 == k).map_or("", |a| a.1.as_str());
            if h.wait { r.get_mut().write_all(b"HTTP/1.1 100 Continue\r\n\r\n")? }
            let api = path.strip_prefix("/api/localsend/").and_then(|p| p.strip_prefix("v2/").or(p.strip_prefix("v1/")));
            // fisierul se scrie pe masura ce vine; restul cererilor sunt scurte
            if (how, api) == ("POST", Some("upload")) {
                let code = take(ip, arg("sessionId"), arg("fileId"), arg("token"), &h, &mut Body::new(&mut r, &h, false));
                // ce n-am citit ar fi luat drept cererea urmatoare
                http::reply(r.get_mut(), code, "", code != 200)?;
                if code != 200 { break }
                continue
            }
            let b = match Body::new(&mut r, &h, false).all(8 << 20) { Ok(b) => b, Err(e) => { let _ = http::reply(r.get_mut(), 413, "", true); return Err(e) } };
            let v: Value = serde_json::from_slice(&b).unwrap_or(Value::Null);
            let (code, text) = match (how, api) {
                ("GET", Some("info")) => (200, self.card(None).to_string()),
                ("POST", Some("register")) => { if let Some(p) = peer(&v, ip).filter(|p| p.mark != self.own.mark) { see(p) } (200, self.card(None).to_string()) }
                ("POST", Some("prepare-upload")) => prepare(&v, ip, &|| r.get_ref().gone()),
                ("POST", Some("cancel")) => { left(ip, arg("sessionId")); (200, String::new()) }
                _ => (404, String::new()),
            };
            http::reply(r.get_mut(), code, &text, h.close)?;
            if h.close { break }
        }
        Ok(())
    }
}

/// Urechile: portul il poate asculta si LocalSend in acelasi timp.
fn ears(home: Ipv4Addr, port: u16) -> io::Result<UdpSocket> {
    use windows::Win32::Networking::WinSock::*;
    // std porneste reteaua Windows la prima folosire
    drop(UdpSocket::bind((Ipv4Addr::LOCALHOST, 0))?);
    unsafe {
        let s = socket(AF_INET.0 as i32, SOCK_DGRAM, 0).map_err(|_| bad("fara retea"))?;
        let u = <UdpSocket as std::os::windows::io::FromRawSocket>::from_raw_socket(s.0 as _);
        setsockopt(s, SOL_SOCKET, SO_REUSEADDR, Some(&1i32.to_ne_bytes()));
        let a = SOCKADDR_IN { sin_family: AF_INET, sin_port: port.to_be(), sin_addr: IN_ADDR { S_un: IN_ADDR_0 { S_addr: u32::from_ne_bytes(home.octets()) } }, ..Default::default() };
        if bind(s, &a as *const _ as _, size_of_val(&a) as i32) != 0 { return Err(io::Error::last_os_error()) }
        u.set_read_timeout(Some(Duration::from_secs(60)))?;
        Ok(u)
    }
}
/// Gura: un anunt care pleaca prin placa de retea cu adresa asta.
fn out(h: Ipv4Addr) -> io::Result<UdpSocket> {
    use std::os::windows::io::AsRawSocket;
    use windows::Win32::Networking::WinSock::*;
    let s = UdpSocket::bind((h, 0))?;
    unsafe { setsockopt(SOCKET(s.as_raw_socket() as _), IPPROTO_IP.0, IP_MULTICAST_IF, Some(&h.octets())); }
    Ok(s)
}
/// Adresele noastre din retelele in care suntem.
fn homes() -> Vec<Ipv4Addr> {
    let mut v: Vec<Ipv4Addr> = ("", 0u16).to_socket_addrs().into_iter().flatten().filter_map(|a| match a.ip() { IpAddr::V4(i) if !i.is_loopback() && near(a.ip()) => Some(i), _ => None }).collect();
    v.sort();
    v.dedup();
    v
}
/// E din casa, nu de pe internet?
fn near(ip: IpAddr) -> bool {
    match ip { IpAddr::V4(i) => i.is_private() || i.is_loopback() || i.is_link_local() || (i.octets()[0] == 100 && i.octets()[1] & 0xc0 == 64), IpAddr::V6(_) => false }
}
fn name() -> String { if crate::demo() { "Studio PC".into() } else { neat(&std::env::var("COMPUTERNAME").unwrap_or_default(), 60).unwrap_or("Abur".into()) } }
/// Un text scris de altii, bun de aratat: fara semne care nu se vad sau intorc randul.
fn neat(s: &str, most: usize) -> Option<String> {
    let odd = |c: char| c.is_control() || matches!(c, '\u{200B}'..='\u{200F}' | '\u{2028}'..='\u{202E}' | '\u{2060}'..='\u{2069}' | '\u{FEFF}');
    let t: String = s.chars().take(most * 4).map(|c| if c.is_whitespace() { ' ' } else { c }).filter(|c| !odd(*c)).collect();
    let t: String = t.trim().chars().take(most).collect();
    (!t.is_empty()).then_some(t)
}
fn peer(v: &Value, ip: IpAddr) -> Option<Peer> {
    let s = |k: &str, n| v[k].as_str().and_then(|s| neat(s, n));
    let kind = match v["deviceType"].as_str() { Some("desktop") => '\u{E977}', Some("web") => '\u{E774}', Some("headless" | "server") => '\u{E839}', _ => '\u{E8EA}' };
    Some(Peer { name: s("alias", 60)?, model: s("deviceModel", 40).unwrap_or_default(), kind, ip, port: v["port"].as_u64().and_then(|p| p.try_into().ok()).filter(|p| *p > 0).unwrap_or(PORT), safe: v["protocol"] != "http", mark: s("fingerprint", 128).unwrap_or_default() })
}
fn see(p: Peer) {
    let mut v = SEEN.lock().unwrap();
    let old = v.iter().position(|q| (q.ip, q.port) == (p.ip, p.port) || (!p.mark.is_empty() && q.mark == p.mark));
    match old { Some(i) if v[i] == p => return, Some(i) => v[i] = p, None if v.len() < 64 => v.push(p), None => return }
    drop(v);
    if looking() { post(Ui::Beam(News::Seen)) }
}
pub fn peers() -> Vec<Peer> { SEEN.lock().unwrap().clone() }

static LOOK: AtomicU64 = AtomicU64::new(0);
fn looking() -> bool { LOOK.load(SeqCst) & 1 == 1 }
/// Cauta aparate cat e lista pe ecran.
pub fn look(on: bool) {
    let n = LOOK.try_update(SeqCst, SeqCst, |x| Some((x | 1) + if on { 2 } else { 1 })).unwrap_or(0);
    if !on { return }
    let n = (n | 1) + 2;
    SEEN.lock().unwrap().clear();
    bg(move || for i in 0u64.. {
        if LOOK.load(SeqCst) != n { return }
        let Some(l) = LIVE.lock().unwrap().clone() else { std::thread::sleep(Duration::from_millis(200)); continue };
        l.call(true);
        if i == 4 && !l.alone() && SEEN.lock().unwrap().is_empty() { l.sweep() }
        for _ in 0..if i < 4 { 3 } else { 20 } { std::thread::sleep(Duration::from_millis(200)); if LOOK.load(SeqCst) != n { return } }
    });
}

// ---------- primit ----------
/// Numele unui fisier trimis de altcineva, facut bun de scris pe disc: nu poate iesi din folderul in care il punem.
fn tame(s: &str) -> Option<PathBuf> {
    let mut v = PathBuf::new();
    for x in s.split(['/', '\\']).filter(|x| !matches!(*x, "" | "." | "..")).take(24) {
        let t: String = x.chars().filter(|c| !matches!(c, '\u{200B}'..='\u{200F}' | '\u{202A}'..='\u{202E}' | '\u{2066}'..='\u{2069}')).map(|c| if c.is_control() || "<>:\"|?*".contains(c) { '_' } else { c }).collect();
        let t = t.trim_start().trim_end_matches(['.', ' ']);
        // lungimea se taie din nume, nu din terminatie
        let (a, e) = match t.rfind('.').filter(|i| *i > 0 && t.len() - i <= 16) { Some(i) => t.split_at(i), None => (t, "") };
        let a: String = a.chars().take(120).collect();
        let t = format!("{}{e}", a.trim_end_matches(['.', ' ']));
        if t.is_empty() { continue }
        let stem = t.split('.').next().unwrap_or("").trim_end().to_ascii_uppercase();
        let port = |p: &str| stem.strip_prefix(p).is_some_and(|n| n.chars().count() == 1 && n.chars().all(|c| c.is_ascii_digit() || "¹²³".contains(c)));
        v.push(if matches!(stem.as_str(), "CON" | "PRN" | "AUX" | "NUL" | "CONIN$" | "CONOUT$") || port("COM") || port("LPT") { format!("_{t}") } else { t });
    }
    (!v.as_os_str().is_empty()).then_some(v)
}
/// „2024-01-02T03:04:05.123Z”, ora la care a fost facut.
fn date(s: &str) -> Option<SystemTime> {
    let n = |a: usize, b: usize| s.get(a..b)?.parse::<i64>().ok();
    let b = s.as_bytes();
    if b.len() < 19 || (b[4], b[7], b[13], b[16]) != (b'-', b'-', b':', b':') { return None }
    let (y, m, d, h, i, c) = (n(0, 4)?, n(5, 7)?, n(8, 10)?, n(11, 13)?, n(14, 16)?, n(17, 19)?);
    if !(1980..2200).contains(&y) || !(1..=12).contains(&m) || !(1..=31).contains(&d) || h > 23 || i > 59 || c > 60 { return None }
    let (y, m) = if m > 2 { (y, m - 3) } else { (y - 1, m + 9) };
    let days = y * 365 + y / 4 - y / 100 + y / 400 + (m * 153 + 2) / 5 + d - 1 - 719468;
    let mut t = days * 86400 + h * 3600 + i * 60 + c;
    // „+02:00” in loc de Z
    if let Some(z) = s.get(19..).and_then(|z| z.rfind(['+', '-']).and_then(|i| z.get(i..))) { if let (Some(h), Some(m)) = (z.get(1..3).and_then(|x| x.parse::<i64>().ok()), z.get(4..6).and_then(|x| x.parse::<i64>().ok())) { t -= (h * 3600 + m * 60) * if z.starts_with('-') { -1 } else { 1 } } }
    SystemTime::UNIX_EPOCH.checked_add(Duration::from_secs(t.try_into().ok()?))
}
fn key() -> String {
    use windows::Win32::Security::Cryptography::*;
    let mut b = [0u8; 20];
    let _ = unsafe { BCryptGenRandom(None, &mut b, BCRYPT_USE_SYSTEM_PREFERRED_RNG) };
    tls::hex(&b)
}
fn dir() -> PathBuf {
    #[cfg(any(test, feature = "probe"))]
    if let Some(d) = std::env::var_os("ABUR_PRIMITE") { return d.into() }
    let to = opts::n(S::BeamTo);
    home(to, if to == 3 { opts::beam_dir() } else { None })
}
/// Folderul ales de tine poate fi pe un disc scos intre timp: atunci ajung in Downloads, nu se pierd.
fn home(to: i32, own: Option<PathBuf>) -> PathBuf {
    if let Some(d) = own { if d.is_dir() || std::fs::create_dir_all(&d).is_ok() { return d } }
    sys::folder(match to { 1 => &FOLDERID_Desktop, 2 => &FOLDERID_Documents, _ => &FOLDERID_Downloads })
}
/// Cineva vrea sa trimita. Raspunsul pleaca abia dupa ce spui da sau nu; `gone`: a renuntat intre timp.
fn prepare(v: &Value, ip: IpAddr, gone: &dyn Fn() -> bool) -> (u16, String) {
    let no = |c| (c, String::new());
    let (Some(from), Some(list)) = (peer(&v["info"], ip), v["files"].as_object()) else { return no(400) };
    if list.is_empty() || list.len() > MANY { return no(400) }
    let fresh = |f: &Value| Some(Slot { token: key(), path: tame(f["fileName"].as_str()?)?, size: f["size"].as_u64()?, when: f["metadata"]["modified"].as_str().and_then(date) });
    let Some(files) = list.iter().map(|(k, f)| Some((k.clone(), fresh(f)?))).collect::<Option<HashMap<_, _>>>() else { return no(400) };
    let text = list.values().next().filter(|f| list.len() == 1 && f["fileType"].as_str().is_some_and(|t| t.starts_with("text"))).and_then(|f| f["preview"].as_str()).filter(|t| !t.is_empty());
    let (id, sid) = {
        let mut g = GUEST.lock().unwrap();
        if g.is_some() || OUT.lock().unwrap().is_some() { return no(409) }
        // un text se arata direct, n-are ce salva
        if let Some(t) = text { post(Ui::Beam(News::Text(from.name, t.chars().take(1 << 20).collect()))); return no(204) }
        let mut names: Vec<String> = files.values().map(|f| f.path.file_name().unwrap_or_default().to_string_lossy().into_owned()).collect();
        names.sort();
        names.truncate(3);
        let job = Job::new(from.name.clone(), ip, names, files.len(), files.values().fold(0, |a, f| a.saturating_add(f.size)));
        let (id, sid, sure) = (job.id, key(), !opts::on(S::BeamAsk));
        *g = Some(Guest { job: job.clone(), sid: sid.clone(), say: sure.then_some(true), left: files.len(), files, dir: dir(), roots: HashMap::new(), saved: vec![], bad: 0, back: Some(from) });
        post(Ui::Beam(News::Ask(job, sure)));
        (id, sid)
    };
    let end = Instant::now() + Duration::from_secs(300);
    let mut g = GUEST.lock().unwrap();
    loop {
        // intre timp a oprit el, sau s-a inchis totul
        let Some(me) = g.as_mut().filter(|x| x.job.id == id) else { return no(403) };
        match me.say {
            Some(true) => {
                me.job.seen.store(ticks(), SeqCst);
                let files: serde_json::Map<String, Value> = me.files.iter().map(|(k, f)| (k.clone(), f.token.clone().into())).collect();
                return (200, json!({ "sessionId": sid, "files": files }).to_string())
            }
            Some(false) => { *g = None; return no(403) }
            None => {}
        }
        if Instant::now() > end || gone() { *g = None; drop(g); post(Ui::Beam(News::End(id, End::Left))); return no(403) }
        g = BELL.wait_timeout(g, Duration::from_millis(400)).unwrap().0;
    }
}
/// Raspunsul tau.
pub fn answer(id: u64, yes: bool) {
    if let Some(g) = GUEST.lock().unwrap().as_mut().filter(|g| g.job.id == id) { g.say = Some(yes) }
    BELL.notify_all();
}
/// Opreste ce merge acum, de la noi.
pub fn stop(id: u64) {
    let g = GUEST.lock().unwrap().take_if(|g| g.job.id == id);
    if let Some(g) = g {
        g.job.end();
        // ii spunem, ca sa nu creada ca a cazut reteaua
        if let (Some(p), Some(l)) = (g.back, LIVE.lock().unwrap().clone()) { bg(move || { let _ = Talk::to(&l.own, &p, None).and_then(|mut t| t.json(&format!("cancel?sessionId={}", g.sid), "", 4)); }); }
    }
    let o = OUT.lock().unwrap().clone().filter(|j| j.id == id);
    if let Some(j) = o { j.end() }
}
/// Celalalt a renuntat.
fn left(ip: IpAddr, sid: &str) {
    let g = GUEST.lock().unwrap().take_if(|g| g.job.ip == ip && (sid.is_empty() || g.sid == sid));
    if let Some(g) = g { g.job.end(); BELL.notify_all(); return over(g, true) }
    let o = OUT.lock().unwrap().clone().filter(|j| j.ip == ip);
    if let Some(j) = o { *j.now.lock().unwrap() = "\0".into(); j.end() }
}
fn over(g: Guest, early: bool) {
    let e = if g.saved.is_empty() { if early { End::Left } else { End::Fail("Nothing could be saved. Is there room on the drive?") } } else { End::Saved(g.saved, g.bad + if early { g.left } else { 0 }) };
    post(Ui::Beam(News::End(g.job.id, e)));
}
/// A spus ca trimite si apoi n-a mai zis nimic.
pub fn tend() {
    let g = GUEST.lock().unwrap().take_if(|g| g.say == Some(true) && g.job.busy.load(SeqCst) == 0 && ticks().saturating_sub(g.job.seen.load(SeqCst)) > 45_000);
    if let Some(g) = g { over(g, true) }
}
/// Un loc liber cu numele asta sau cu „ (2)” dupa el.
fn spot<T>(dir: &Path, name: &str, make: impl Fn(&Path) -> io::Result<T>) -> io::Result<(T, PathBuf)> {
    let (a, e) = match name.rfind('.').filter(|i| *i > 0) { Some(i) => name.split_at(i), None => (name, "") };
    for n in 1..5000 {
        let p = dir.join(if n == 1 { name.into() } else { format!("{a} ({n}){e}") });
        match make(&p) { Ok(t) => return Ok((t, p)), Err(x) if x.kind() == io::ErrorKind::AlreadyExists => {} Err(x) => return Err(x) }
    }
    Err(bad("prea multe cu acelasi nume"))
}
/// Programele venite de la altcineva sunt insemnate ca cele luate de pe internet, ca Windows sa intrebe inainte sa le porneasca.
fn wary(p: &Path) {
    const RUNS: [&str; 24] = ["exe", "msi", "msix", "appx", "bat", "cmd", "com", "scr", "ps1", "psm1", "vbs", "vbe", "js", "jse", "wsf", "hta", "lnk", "url", "reg", "jar", "cpl", "dll", "iso", "chm"];
    if p.extension().is_some_and(|e| RUNS.iter().any(|r| e.eq_ignore_ascii_case(r))) { let mut s = p.as_os_str().to_owned(); s.push(":Zone.Identifier"); let _ = std::fs::write(s, "[ZoneTransfer]\r\nZoneId=3\r\n"); }
}
/// Un fisier care vine chiar acum.
fn take(ip: IpAddr, sid: &str, id: &str, token: &str, h: &http::Head, body: &mut impl Read) -> u16 {
    let (job, s, to) = {
        let mut g = GUEST.lock().unwrap();
        let Some(g) = g.as_mut().filter(|g| g.say == Some(true) && g.sid == sid && g.job.ip == ip) else { return 403 };
        // fiecare cheie merge o singura data
        if g.files.get(id).is_none_or(|s| s.token != token) { return 403 }
        let s = g.files.remove(id).unwrap();
        // un folder intreg isi pastreaza asezarea, sub un nume nou daca mai e unul la fel
        let mut it = s.path.components().map(|c| c.as_os_str().to_string_lossy().into_owned());
        let top = it.next().unwrap_or_default();
        let to = if s.path.components().count() > 1 {
            let name = match g.roots.get(&top) { Some(n) => Ok(n.clone()), None => { let _ = std::fs::create_dir_all(&g.dir); spot(&g.dir, &top, |p| std::fs::create_dir(p)).map(|(_, p)| { let n = p.file_name().unwrap_or_default().to_string_lossy().into_owned(); g.roots.insert(top, n.clone()); g.saved.push(p); n }) } };
            name.ok().and_then(|n| s.path.parent().map(|p| g.dir.join(n).join(p.components().skip(1).collect::<PathBuf>())))
        } else { Some(g.dir.clone()) };
        g.job.busy.fetch_add(1, SeqCst);
        (g.job.clone(), s, to)
    };
    let name = s.path.file_name().unwrap_or_default().to_string_lossy().into_owned();
    *job.now.lock().unwrap() = name.clone();
    let r = to.ok_or_else(|| bad("fara folder")).and_then(|d| {
        if h.size.is_some_and(|n| n != s.size) { return Err(bad("alta marime")) }
        std::fs::create_dir_all(&d)?;
        let (f, p) = spot(&d, &name, |p| std::fs::OpenOptions::new().write(true).create_new(true).open(p))?;
        let r = pour(body, f, s.size, &job).and_then(|f| { if let Some(t) = s.when { let _ = f.set_modified(t); } Ok(()) });
        if r.is_err() { let _ = std::fs::remove_file(&p); }
        r.map(|_| { wary(&p); p })
    });
    job.busy.fetch_sub(1, SeqCst);
    job.seen.store(ticks(), SeqCst);
    let mut lock = GUEST.lock().unwrap();
    let Some(g) = lock.as_mut().filter(|g| g.job.id == job.id) else { if let Ok(p) = r { let _ = std::fs::remove_file(p); } return 403 };
    g.left -= 1;
    let ok = r.is_ok();
    match r { Ok(p) => if s.path.components().count() == 1 { g.saved.push(p) }, Err(e) => { crate::log(&format!("aproape, un fisier: {e}")); g.bad += 1 } }
    if g.left == 0 { let g = lock.take().unwrap(); drop(lock); over(g, false) }
    if ok { 200 } else { 500 }
}
/// Din retea pe disc, pana la marimea anuntata si nici un octet mai mult.
fn pour(from: &mut impl Read, mut to: std::fs::File, size: u64, job: &Job) -> io::Result<std::fs::File> {
    let (mut b, mut n) = (vec![0u8; 256 << 10], 0u64);
    loop {
        // strangem cate o bucata mare, ca discul sa nu fie deranjat pentru fiecare pachet
        let mut k = 0;
        while k < b.len() {
            if job.off() { return Err(bad("oprit")) }
            match from.read(&mut b[k..])? { 0 => break, x => { k += x; n += x as u64; job.got.fetch_add(x as u64, SeqCst); job.seen.store(ticks(), SeqCst) } }
            if n > size { return Err(bad("mai mult decat a spus")) }
        }
        to.write_all(&b[..k])?;
        if k < b.len() { return if n == size { Ok(to) } else { Err(bad("taiat")) } }
    }
}

// ---------- trimis ----------
/// Un fir catre un aparat.
enum Wire { Safe(Line), Bare(TcpStream) }
impl Read for Wire { fn read(&mut self, b: &mut [u8]) -> io::Result<usize> { match self { Wire::Safe(l) => l.read(b), Wire::Bare(s) => s.read(b) } } }
impl Write for Wire {
    fn write(&mut self, b: &[u8]) -> io::Result<usize> { match self { Wire::Safe(l) => l.write(b), Wire::Bare(s) => s.write(b) } }
    fn flush(&mut self) -> io::Result<()> { Ok(()) }
}
struct Talk { own: Arc<Own>, to: Peer, job: Option<Arc<Job>>, mark: String, /** a raspuns deja la ceva pe firul asta */ used: bool, r: Option<BufReader<Wire>>, s: Option<TcpStream> }
impl Talk {
    fn to(own: &Arc<Own>, p: &Peer, job: Option<Arc<Job>>) -> io::Result<Talk> { let mut t = Talk { own: own.clone(), to: p.clone(), job, mark: String::new(), used: false, r: None, s: None }; t.open()?; Ok(t) }
    fn open(&mut self) -> io::Result<()> {
        (self.r, self.s, self.used) = (None, None, false);
        let s = TcpStream::connect_timeout(&(self.to.ip, self.to.port).into(), Duration::from_secs(5))?;
        s.set_nodelay(true)?;
        s.set_read_timeout(Some(Duration::from_secs(20)))?;
        s.set_write_timeout(Some(Duration::from_secs(30)))?;
        // oprirea din cartonas taie firul, oriunde ar fi ajuns
        if let Some(j) = &self.job { *j.line.lock().unwrap() = Some(s.try_clone()?); if j.off() { return Err(bad("oprit")) } }
        self.s = Some(s.try_clone()?);
        let w = if self.to.safe {
            let l = Line::new(self.own.clone(), s, true)?;
            self.mark = l.who();
            // alt certificat decat cel din anunt: altcineva raspunde in locul lui, deci nu ii spunem nimic
            if !self.to.mark.is_empty() && !self.mark.eq_ignore_ascii_case(&self.to.mark) { return Err(bad("alt certificat")) }
            Wire::Safe(l)
        } else { Wire::Bare(s) };
        self.r = Some(BufReader::with_capacity(16 << 10, w));
        Ok(())
    }
    fn json(&mut self, what: &str, body: &str, secs: u64) -> io::Result<(u16, Vec<u8>)> { self.ask(what, "application/json", body.len() as u64, secs, &mut |w| w.write_all(body.as_bytes())) }
    /// O cerere si raspunsul ei.
    fn ask(&mut self, what: &str, kind: &str, size: u64, secs: u64, body: &mut dyn FnMut(&mut dyn Write) -> io::Result<()>) -> io::Result<(u16, Vec<u8>)> {
        let used = self.used && self.r.is_some();
        let first = self.once(what, kind, size, secs, body);
        // firul vechi putea fi inchis intre timp: mai incercam o data, cu unul nou
        let r = match first { Err(_) if used && !self.job.as_ref().is_some_and(|j| j.off()) => { self.open()?; self.once(what, kind, size, secs, body)? } r => r? };
        self.used = true;
        Ok(r)
    }
    fn once(&mut self, what: &str, kind: &str, size: u64, secs: u64, body: &mut dyn FnMut(&mut dyn Write) -> io::Result<()>) -> io::Result<(u16, Vec<u8>)> {
        if self.r.is_none() { self.open()? }
        if let Some(s) = &self.s { s.set_read_timeout(Some(Duration::from_secs(secs)))? }
        let mut r = self.r.take().ok_or_else(|| bad("fara fir"))?;
        r.get_mut().write_all(format!("POST {API}{what} HTTP/1.1\r\nHost: {}:{}\r\nUser-Agent: Abur\r\nContent-Type: {kind}\r\nContent-Length: {size}\r\n\r\n", self.to.ip, self.to.port).as_bytes())?;
        // poate raspunde „nu” fara sa astepte tot fisierul; atunci ce a spus conteaza mai mult decat ca a inchis
        let sent = body(r.get_mut());
        let h = loop { match http::head(&mut r) { Ok(Some(h)) if h.first.split(' ').nth(1).is_some_and(|c| c.starts_with('1')) => {} Ok(Some(h)) => break h, Ok(None) => return Err(sent.err().unwrap_or_else(|| bad("fara raspuns"))), Err(e) => return Err(sent.err().unwrap_or(e)) } };
        let code = h.first.split(' ').nth(1).and_then(|c| c.parse().ok()).ok_or_else(|| bad("raspuns ciudat"))?;
        let b = if code == 204 { vec![] } else { Body::new(&mut r, &h, true).all(4 << 20)? };
        if sent.is_ok() && !h.close && (h.size.is_some() || h.parts || code == 204) { self.r = Some(r) }
        Ok((code, b))
    }
}
/// Inchide un fir chiar daca altcineva asteapta in el: pe Windows `shutdown` singur nu trezeste o citire deja pornita.
fn cut(s: &TcpStream) {
    use std::os::windows::io::AsRawSocket;
    let _ = s.shutdown(Shutdown::Both);
    unsafe { let _ = windows::Win32::System::IO::CancelIoEx(windows::Win32::Foundation::HANDLE(s.as_raw_socket() as _), None); }
}
struct Item { id: String, name: String, size: u64, kind: &'static str, path: PathBuf, when: Option<SystemTime> }
fn kind(p: &Path) -> &'static str {
    match p.extension().map(|e| e.to_string_lossy().to_ascii_lowercase()).as_deref().unwrap_or("") {
        "jpg" | "jpeg" => "image/jpeg", "png" => "image/png", "gif" => "image/gif", "webp" => "image/webp", "heic" => "image/heic", "avif" => "image/avif", "bmp" => "image/bmp", "svg" => "image/svg+xml",
        "mp4" | "m4v" => "video/mp4", "mov" => "video/quicktime", "mkv" => "video/x-matroska", "webm" => "video/webm", "avi" => "video/x-msvideo",
        "mp3" => "audio/mpeg", "wav" => "audio/wav", "flac" => "audio/flac", "m4a" => "audio/mp4", "ogg" => "audio/ogg",
        "pdf" => "application/pdf", "zip" => "application/zip", "apk" => "application/vnd.android.package-archive", "txt" | "log" => "text/plain", "json" => "application/json", "html" | "htm" => "text/html", "csv" => "text/csv",
        "docx" => "application/vnd.openxmlformats-officedocument.wordprocessingml.document", "xlsx" => "application/vnd.openxmlformats-officedocument.spreadsheetml.sheet", "pptx" => "application/vnd.openxmlformats-officedocument.presentationml.presentation",
        _ => "application/octet-stream",
    }
}
/// Ce e de trimis; folderele isi pastreaza asezarea.
fn pack(v: &[PathBuf]) -> Vec<Item> {
    fn add(p: &Path, name: String, deep: usize, out: &mut Vec<Item>) {
        if out.len() > MANY || deep > 20 { return }
        let Ok(m) = std::fs::metadata(p) else { return };
        if m.is_dir() {
            // o scurtatura catre alt folder ne-ar putea plimba in cerc
            if deep > 0 && std::fs::symlink_metadata(p).is_ok_and(|m| m.is_symlink()) { return }
            let mut v: Vec<_> = std::fs::read_dir(p).into_iter().flatten().flatten().collect();
            v.sort_by_key(|e| e.file_name());
            for e in v { add(&e.path(), format!("{name}/{}", e.file_name().to_string_lossy()), deep + 1, out) }
        } else { out.push(Item { id: format!("f{}", out.len()), name, size: m.len(), kind: kind(p), path: p.into(), when: m.modified().ok() }) }
    }
    let mut out = vec![];
    for p in v { add(p, p.file_name().map_or_else(|| "Drive".into(), |n| n.to_string_lossy().into_owned()), 0, &mut out) }
    out
}
fn stamp(t: SystemTime) -> Option<String> {
    let s = t.duration_since(SystemTime::UNIX_EPOCH).ok()?.as_secs() as i64;
    let (z, r) = (s / 86400 + 719468, s % 86400);
    let era = z / 146097;
    let d = z - era * 146097;
    let y = (d - d / 1460 + d / 36524 - d / 146096) / 365;
    let d = d - (365 * y + y / 4 - y / 100);
    let m = (5 * d + 2) / 153;
    let (day, mon) = (d - (153 * m + 2) / 5 + 1, if m < 10 { m + 3 } else { m - 9 });
    Some(format!("{:04}-{mon:02}-{day:02}T{:02}:{:02}:{:02}.000Z", y + era * 400 + (mon <= 2) as i64, r / 3600, r / 60 % 60, r % 60))
}
/// Cate fisiere si cati octeti sunt de fapt in ce s-a ales; poate dura putin la foldere mari.
pub fn send(to: Peer, what: What) -> Option<Arc<Job>> {
    let l = LIVE.lock().unwrap().clone()?;
    let (list, text) = match &what { What::Files(v) => (pack(v), None), What::Text(t) => (vec![Item { id: "f0".into(), name: format!("{}.txt", &key()[..8]), size: t.len() as u64, kind: "text/plain", path: PathBuf::new(), when: None }], Some(t.clone())) };
    let job = Job::new(to.name.clone(), to.ip, list.iter().take(3).map(|i| i.name.rsplit('/').next().unwrap_or_default().into()).collect(), list.len(), list.iter().map(|i| i.size).sum());
    *OUT.lock().unwrap() = Some(job.clone());
    let j = job.clone();
    bg(move || {
        let e = if list.is_empty() { End::Fail("There's nothing in it to send.") } else if list.len() > MANY { End::Fail("Too many files at once.") } else { deliver(&l, &to, &list, text, &j) };
        j.line.lock().unwrap().take();
        // „\0”: a oprit celalalt, nu noi
        let e = if *j.now.lock().unwrap() == "\0" { End::Left } else { e };
        OUT.lock().unwrap().take_if(|x| x.id == j.id);
        post(Ui::Beam(News::End(j.id, e)));
    });
    Some(job)
}
fn deliver(l: &Arc<Live>, to: &Peer, list: &[Item], text: Option<String>, job: &Arc<Job>) -> End {
    const AWAY: &str = "It didn't answer. Is LocalSend still open there?";
    let Ok(mut t) = Talk::to(&l.own, to, Some(job.clone())) else { return End::Fail(AWAY) };
    let files: serde_json::Map<String, Value> = list.iter().map(|i| {
        let mut f = json!({ "id": i.id, "fileName": i.name, "size": i.size, "fileType": i.kind });
        if let Some(t) = &text { f["preview"] = t.clone().into() }
        if let Some(s) = i.when.and_then(stamp) { f["metadata"] = json!({ "modified": s }) }
        (i.id.clone(), f)
    }).collect();
    let (code, b) = match t.json("prepare-upload", &json!({ "info": l.card(None), "files": files }).to_string(), 600) {
        Ok(r) => r,
        // LocalSend 1.17 nu vede ca s-a inchis legatura: fara vorba asta ar ramane cu intrebarea pe ecran
        Err(_) => { if job.off() { let _ = Talk::to(&l.own, to, None).and_then(|mut t| t.json("cancel", "", 4)); } return End::Fail(AWAY) }
    };
    match code { 200 => {} 204 => return End::Sent, 401 => return End::Pin, 403 => return End::No, 409 | 429 => return End::Busy, _ => return End::Fail("The other device had a problem.") }
    let v: Value = serde_json::from_slice(&b).unwrap_or(Value::Null);
    let (Some(sid), Some(want)) = (v["sessionId"].as_str(), v["files"].as_object()) else { return End::Fail("The other device had a problem.") };
    let (mut bad_, mut before) = (0, 0);
    for i in list {
        // poate alege numai unele
        let Some(token) = want.get(&i.id).and_then(|t| t.as_str()) else { continue };
        *job.now.lock().unwrap() = i.name.rsplit('/').next().unwrap_or("").into();
        let at = format!("upload?sessionId={}&fileId={}&token={}", crate::net::enc(sid), crate::net::enc(&i.id), crate::net::enc(token));
        let r = t.ask(&at, i.kind, i.size, 60, &mut |w| {
            job.got.store(before, SeqCst);
            if let Some(t) = &text { return w.write_all(t.as_bytes()) }
            let (mut f, mut b, mut left) = (std::fs::File::open(&i.path)?, vec![0u8; 256 << 10], i.size);
            while left > 0 {
                if job.off() { return Err(bad("oprit")) }
                let n = f.read(&mut b)?.min(left as usize);
                if n == 0 { return Err(bad("s-a scurtat")) }
                w.write_all(&b[..n])?;
                left -= n as u64;
                job.got.fetch_add(n as u64, SeqCst);
            }
            Ok(())
        });
        before += i.size;
        job.got.store(before, SeqCst);
        if job.off() {
            // de la noi: ii spunem ca nu mai vine nimic, pe un fir nou
            if *job.now.lock().unwrap() != "\0" { let _ = Talk::to(&l.own, to, None).and_then(|mut t| t.json(&format!("cancel?sessionId={}", crate::net::enc(sid)), "", 4)); }
            return End::Left
        }
        match r { Ok((200..=299, _)) => {} Ok((403, _)) => return End::Left, r => { crate::log(&format!("aproape, {}", r.map_or_else(|e| e.to_string(), |r| r.0.to_string()))); bad_ += 1; if Talk::to(&l.own, to, None).is_err() { return End::Fail("The connection was lost.") } } }
    }
    if bad_ > 0 { End::Fail(if list.len() == bad_ { "It couldn't be sent." } else { "Some of the files couldn't be sent." }) } else { End::Sent }
}

// ---------- din alte ferestre ale noastre ----------
const MARK: usize = 0xAB07;
/// Fereastra de fisiere si desktopul spun dockului ce e de trimis.
pub fn offer(v: &[PathBuf]) {
    use std::os::windows::ffi::OsStrExt;
    use windows::Win32::{Foundation::*, System::DataExchange::COPYDATASTRUCT, UI::WindowsAndMessaging::*};
    let Some(h) = opts::dock() else { return };
    let s: Vec<u16> = v.iter().flat_map(|p| p.as_os_str().encode_wide().chain([0])).collect();
    let d = COPYDATASTRUCT { dwData: MARK, cbData: (s.len() * 2) as u32, lpData: s.as_ptr() as _ };
    unsafe { SendMessageTimeoutW(h, WM_COPYDATA, WPARAM(0), LPARAM(&d as *const _ as isize), SMTO_ABORTIFHUNG, 2000, None); }
}
/// Ce a venit asa; `false` daca nu e pentru noi.
pub unsafe fn offered(l: isize) -> bool {
    use std::os::windows::ffi::OsStringExt;
    let d = &*(l as *const windows::Win32::System::DataExchange::COPYDATASTRUCT);
    if d.dwData != MARK || d.lpData.is_null() { return false }
    let s: Vec<u16> = (0..d.cbData as usize / 2).map(|i| std::ptr::read_unaligned((d.lpData as *const u16).add(i))).collect();
    let v: Vec<PathBuf> = s.split(|c| *c == 0).filter(|p| !p.is_empty()).map(|p| std::ffi::OsString::from_wide(p).into()).collect();
    if !v.is_empty() { post(Ui::Beam(News::Send(What::Files(v)))) }
    true
}
/// „24 KB”, „1.3 GB”.
pub fn much(b: u64) -> String { let k = b as f64 / 1024.; match b { 0..1024 => format!("{b} bytes"), 1024..1_048_576 => format!("{k:.0} KB"), 1_048_576..1_073_741_824 => format!("{:.1} MB", k / 1024.), _ => format!("{:.2} GB", k / 1_048_576.) } }
pub fn count(n: usize) -> String { if n == 1 { "a file".into() } else { format!("{n} files") } }

#[cfg(test)]
mod tests {
    use super::*;
    #[test] fn stopping_wakes_a_waiting_read() {
        let l = TcpListener::bind((Ipv4Addr::LOCALHOST, 0)).unwrap();
        let mut a = TcpStream::connect(l.local_addr().unwrap()).unwrap();
        let (_b, c) = (l.accept().unwrap(), a.try_clone().unwrap());
        a.set_read_timeout(Some(Duration::from_secs(20))).unwrap();
        let t = std::thread::spawn(move || { let w = Instant::now(); let _ = a.read(&mut [0; 8]); w.elapsed() });
        std::thread::sleep(Duration::from_millis(300));
        cut(&c);
        assert!(t.join().unwrap() < Duration::from_secs(2));
    }
    /// O trimitere intreaga, de la noi la noi, criptata, fara sa iasa din calculator.
    #[test] fn files_arrive_as_they_left() {
        let d = std::env::temp_dir().join(format!("abur_aproape_{}", std::process::id()));
        let (from, to) = (d.join("de"), d.join("la"));
        std::fs::create_dir_all(from.join("Trip/day 1")).unwrap();
        std::env::set_var("ABUR_PRIMITE", &to);
        let big: Vec<u8> = (0..3_000_001u32).map(|i| (i.wrapping_mul(2654435761) >> 13) as u8).collect();
        std::fs::write(from.join("mare.bin"), &big).unwrap();
        std::fs::write(from.join("Trip/day 1/a.txt"), "salut").unwrap();
        std::fs::write(from.join("Trip/gol.jpg"), "").unwrap();
        std::fs::File::options().write(true).open(from.join("Trip/gol.jpg")).unwrap().set_modified(date("2001-09-09T01:46:40Z").unwrap()).unwrap();
        let l = Live::start((Ipv4Addr::LOCALHOST, 41317)).unwrap();
        let me = || Peer { name: "Noi".into(), model: String::new(), kind: ' ', ip: Ipv4Addr::LOCALHOST.into(), port: l.port, safe: true, mark: l.own.mark.clone() };
        let yes = |say: bool| std::thread::spawn(move || for _ in 0..200 { let id = GUEST.lock().unwrap().as_ref().filter(|g| g.say.is_none()).map(|g| g.job.id); if let Some(i) = id { answer(i, say); return } std::thread::sleep(Duration::from_millis(25)) });
        let go = |list: &[Item], p: &Peer| { let j = Job::new("Noi".into(), p.ip, vec![], list.len(), 0); deliver(&l, p, list, None, &j) };
        let list = pack(&[from.join("mare.bin"), from.join("Trip")]);
        assert_eq!(list.iter().map(|i| i.name.as_str()).collect::<Vec<_>>(), ["mare.bin", "Trip/day 1/a.txt", "Trip/gol.jpg"]);
        for n in ["", " (2)"] {
            let y = yes(true);
            assert!(matches!(go(&list, &me()), End::Sent));
            y.join().unwrap();
            assert!(std::fs::read(to.join(format!("mare{n}.bin"))).unwrap() == big);
            assert_eq!(std::fs::read(to.join(format!("Trip{n}/day 1/a.txt"))).unwrap(), b"salut");
            assert_eq!(std::fs::metadata(to.join(format!("Trip{n}/gol.jpg"))).unwrap().modified().unwrap(), date("2001-09-09T01:46:40Z").unwrap());
            assert!(GUEST.lock().unwrap().is_none());
        }
        // refuzat, si altcineva care raspunde in locul lui
        let y = yes(false);
        assert!(matches!(go(&list, &me()), End::No));
        y.join().unwrap();
        assert!(matches!(go(&list, &Peer { mark: "AB".repeat(32), ..me() }), End::Fail(_)));
        assert!(GUEST.lock().unwrap().is_none());
        // gunoi pe fir: nimeni nu cade, iar ceilalti sunt serviti mai departe
        for i in 0..40u32 { if let Ok(mut s) = TcpStream::connect((Ipv4Addr::LOCALHOST, l.port)) { let _ = s.write_all(&(0..i * 37).map(|x| (x * 31 + i) as u8).collect::<Vec<_>>()); let _ = s.write_all(&[22, 3, 1, 255, 255]); } }
        let mut t = Talk::to(&l.own, &me(), None).unwrap();
        for (what, body, code) in [("register", "nu e json", 200), ("prepare-upload", "{}", 400), ("prepare-upload", r#"{"info":{"alias":"x"},"files":{"a":{"fileName":"..","size":1}}}"#, 400), ("prepare-upload", r#"{"info":{"alias":"x"},"files":{"a":{"fileName":"b","size":-1}}}"#, 400), ("cancel", "", 200), ("altceva", "", 404), ("upload?sessionId=x&fileId=y&token=z", "abc", 403)] {
            assert_eq!(t.json(what, body, 5).unwrap().0, code, "{what} {body}");
        }
        // un text scris
        let j = Job::new("Noi".into(), me().ip, vec![], 1, 5);
        let item = Item { id: "f0".into(), name: "x.txt".into(), size: 5, kind: "text/plain", path: PathBuf::new(), when: None };
        assert!(matches!(deliver(&l, &me(), &[item], Some("salut".into()), &j), End::Sent));
        l.end();
        std::thread::sleep(Duration::from_millis(200));
        assert!(TcpListener::bind((Ipv4Addr::LOCALHOST, l.port)).is_ok(), "usa a ramas ocupata");
        tls::forget("Abur nearby test");
        std::fs::remove_dir_all(&d).unwrap();
    }
    #[test] fn our_addresses_are_found() { assert!(homes().iter().all(|h| !h.is_loopback())); }
    #[test] fn names_stay_inside_the_folder() {
        for (a, b) in [("IMG 1.jpg", "IMG 1.jpg"), ("../../Windows/x.dll", "Windows\\x.dll"), ("C:\\Users\\a.txt", "C_\\Users\\a.txt"), ("/etc/passwd", "etc\\passwd"), ("a<b>c?.txt", "a_b_c_.txt"), ("nul.txt", "_nul.txt"), ("COM1", "_COM1"), ("com10.txt", "com10.txt"),
            ("name. . ", "name"), ("x.txt:ads", "x.txt_ads"), ("Trip/./../b.png", "Trip\\b.png"), (".nomedia", ".nomedia"), ("foto\u{202E}gpj.exe", "fotogpj.exe"), ("\\\\server\\share\\f", "server\\share\\f")] { assert_eq!(tame(a).unwrap(), PathBuf::from(b), "{a}") }
        for a in ["", "..", "/", "...", " . ", "\\\\"] { assert_eq!(tame(a), None, "{a:?}") }
        let long = tame(&format!("{}.jpeg", "é".repeat(400))).unwrap();
        assert!(long.to_string_lossy().chars().count() == 125 && long.extension().unwrap() == "jpeg");
    }
    #[test] fn dates_go_both_ways() {
        for s in ["2024-02-29T23:59:58.000Z", "1999-12-31T00:00:00.000Z", "2027-01-02T10:20:30.000Z", "2100-03-01T00:00:01.000Z"] { assert_eq!(stamp(date(s).unwrap()).unwrap(), s) }
        assert_eq!(date("2024-05-01T02:00:00.123456+02:00"), date("2024-05-01T00:00:00Z"));
        for s in ["", "azi", "2024-13-01T00:00:00Z", "2024-05-01", "2024-05-01T0é:00:00Z", "é024-05-01T00:00:00Z"] { assert_eq!(date(s), None, "{s}") }
    }
    #[test] fn knows_the_neighbours() {
        assert!(["192.168.1.7", "10.0.0.2", "172.20.1.1", "127.0.0.1", "169.254.3.4", "100.100.1.1"].iter().all(|i| near(i.parse().unwrap())));
        assert!(["8.8.8.8", "172.40.1.1", "100.1.1.1", "::1"].iter().all(|i| !near(i.parse().unwrap())));
        let p = |s: &str| peer(&serde_json::from_str(s).unwrap(), "10.0.0.2".parse().unwrap());
        let a = p(r#"{"alias":"  Nice\u202e Orange \n","deviceType":"mobile","port":70000,"protocol":"http"}"#).unwrap();
        assert_eq!((a.name.as_str(), a.port, a.safe), ("Nice Orange", PORT, false));
        assert!(p(r#"{"alias":"  "}"#).is_none() && p("[]").is_none());
    }
    #[test] fn your_folder_or_downloads() {
        let d = std::env::temp_dir().join(format!("abur_ales_{}", std::process::id()));
        assert_eq!(home(3, Some(d.join("nou"))), d.join("nou"));
        assert!(d.join("nou").is_dir());
        // ce nu se poate face (aici, un folder intr-un fisier) nu opreste primirea
        std::fs::write(d.join("f"), "x").unwrap();
        assert_eq!(home(3, Some(d.join("f").join("x"))), home(0, None));
        assert_eq!(home(3, None), home(0, None));
        std::fs::remove_dir_all(&d).unwrap();
    }
    #[test] fn free_names_are_found() {
        let d = std::env::temp_dir().join(format!("abur_loc_{}", std::process::id()));
        std::fs::create_dir_all(&d).unwrap();
        let mk = |n: &str| spot(&d, n, |p| std::fs::OpenOptions::new().write(true).create_new(true).open(p)).unwrap().1.file_name().unwrap().to_string_lossy().into_owned();
        assert_eq!([mk("a.b.txt"), mk("a.b.txt"), mk("a.b.txt"), mk(".x"), mk(".x")], ["a.b.txt", "a.b (2).txt", "a.b (3).txt", ".x", ".x (2)"]);
        std::fs::remove_dir_all(&d).unwrap();
    }
}
