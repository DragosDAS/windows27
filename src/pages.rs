//! Paginile din browser, gasite din cautare: cele salvate si cele pe care le-ai mai deschis. Se citesc din fisierele
//! browserului chiar atunci cand scrii si se uita imediat; nimic nu se tine, nu se copiaza si nu pleaca de pe PC.
//! Istoricul e o baza SQLite, citita cu biblioteca pe care Windows o are deja.
use crate::app::{post, Ui};
use crate::gfx::Pix;
use crate::{links, opts, opts::S, sys};
use std::collections::HashSet;
use std::ffi::c_void;
use std::path::{Path, PathBuf};
use std::sync::atomic::{AtomicU32, Ordering::*};
use windows::core::*;
use windows::Win32::Foundation::*;
use windows::Win32::System::Com::*;
use windows::Win32::System::LibraryLoader::*;
use windows::Win32::System::Registry::*;
use windows::Win32::UI::Shell::*;

pub struct Page { pub url: String, pub title: String, pub host: String, /** e salvata la semne de carte */ pub star: bool, pub pic: Option<Pix> }
pub static GEN: AtomicU32 = AtomicU32::new(0);
const MOST: usize = 3;
pub fn stop() { GEN.fetch_add(1, SeqCst); }
/// O cautare noua o opreste pe cea veche. `px`: cat de mari sa fie iconitele.
pub fn find(q: String, px: u32) {
    let my = GEN.fetch_add(1, SeqCst) + 1;
    let _ = std::thread::Builder::new().stack_size(512 << 10).spawn(move || {
        std::thread::sleep(std::time::Duration::from_millis(70));
        if GEN.load(SeqCst) != my { return }
        #[cfg(feature = "probe")]
        let t = std::time::Instant::now();
        let v = if crate::demo() && !toy() { sample(&q) } else { look(&q, px, &|| GEN.load(Relaxed) != my) };
        // doar cate si cat a durat, niciodata ce
        #[cfg(feature = "probe")]
        crate::log(&format!("PAGINI {} in {:.1} ms, {} cu poza", v.len(), t.elapsed().as_secs_f32() * 1000., v.iter().filter(|p| p.pic.is_some()).count()));
        if GEN.load(SeqCst) == my { post(Ui::Pages(my, v)) }
    });
}
/// Probele isi aduc browserul lor.
fn toy() -> bool { cfg!(feature = "probe") && std::env::var_os("ABUR_BROWSER").is_some() }
/// Pagini inventate, pentru poze; istoricul adevarat nu se citeste.
fn sample(q: &str) -> Vec<Page> {
    let words = words(q);
    [("https://www.youtube.com/", "YouTube", true), ("https://github.com/DragosDAS/windows27", "DragosDAS/windows27: a dock for Windows", true), ("https://www.rust-lang.org/learn", "Learn Rust", false), ("https://docs.rs/windows/latest/windows/", "windows - Rust", false)].iter()
        .filter(|p| grade(&words, p.0, p.1).is_some()).take(MOST).map(|p| Page { url: p.0.into(), title: p.1.into(), host: site(p.0), star: p.2, pic: None }).collect()
}

/// Cat vin cele noi, raman pe loc cele care inca se potrivesc: randurile de sub ele nu sar.
pub fn still(v: &mut Vec<Page>, q: &str) { let w = words(q); v.retain(|p| !w.is_empty() && grade(&w, &p.url, &p.title).is_some()) }

// ---------- browserul ----------
/// Folderul in care browserul tau obisnuit isi tine datele. Firefox le tine altfel, deci ramane pe dinafara.
fn browser() -> Option<PathBuf> {
    #[cfg(feature = "probe")]
    if let Some(p) = std::env::var_os("ABUR_BROWSER") { return Some(p.into()) }
    const AT: &str = "Software\\Microsoft\\Windows\\Shell\\Associations\\UrlAssociations\\https";
    let read = |k: &str| unsafe {
        let (k, mut b, mut n) = (sys::wide(k), [0u16; 200], 400u32);
        RegGetValueW(HKEY_CURRENT_USER, PCWSTR(k.as_ptr()), w!("ProgId"), RRF_RT_REG_SZ, None, Some(b.as_mut_ptr() as _), Some(&mut n)).is_ok().then(|| String::from_utf16_lossy(&b[..(n as usize / 2).saturating_sub(1)]))
    };
    let id = read(&format!("{AT}\\UserChoiceLatest\\ProgId")).or_else(|| read(&format!("{AT}\\UserChoice")))?;
    let (base, at) = [("ChromeHTML", "Google\\Chrome"), ("MSEdgeHTM", "Microsoft\\Edge"), ("BraveHTML", "BraveSoftware\\Brave-Browser"), ("VivaldiHTM", "Vivaldi"), ("ChromiumHTM", "Chromium")].iter().find(|b| id.starts_with(b.0))
        .map(|b| (&FOLDERID_LocalAppData, format!("{}\\User Data", b.1))).or_else(|| id.starts_with("Opera").then(|| (&FOLDERID_RoamingAppData, "Opera Software\\Opera Stable".into())))?;
    Some(sys::folder(base).join(at))
}
/// Profilul folosit ultima data.
fn profile(root: &Path) -> Option<PathBuf> {
    let last = std::fs::read(root.join("Local State")).ok().and_then(|b| serde_json::from_slice::<serde_json::Value>(&b).ok()).and_then(|v| Some(v.get("profile")?.get("last_used")?.as_str()?.to_string()));
    let at = last.iter().map(String::as_str).chain(["Default", ""]).filter(|n| !n.contains(['\\', '/', ':']) && *n != "..").map(|n| root.join(n)).find(|p| p.join("History").exists() || p.join("Bookmarks").exists());
    at
}

// ---------- potrivirea ----------
/// Litere mici, fara semnele de deasupra si de dedesubt: „știri” se gaseste si cu „stiri”.
fn fold(s: &str, out: &mut String) {
    out.clear();
    for c in s.chars() {
        if c.is_ascii() { out.push(c.to_ascii_lowercase()); continue }
        match c.to_lowercase().next().unwrap_or(c) {
            'ă' | 'â' | 'á' | 'à' | 'ä' | 'ã' | 'å' => out.push('a'), 'î' | 'í' | 'ì' | 'ï' => out.push('i'), 'ș' | 'ş' | 'š' => out.push('s'), 'ț' | 'ţ' => out.push('t'),
            'é' | 'è' | 'ê' | 'ë' => out.push('e'), 'ó' | 'ò' | 'ô' | 'ö' | 'õ' | 'ő' => out.push('o'), 'ú' | 'ù' | 'û' | 'ü' | 'ű' => out.push('u'), 'ç' | 'č' => out.push('c'), 'ñ' => out.push('n'), 'ž' => out.push('z'), c => out.push(c),
        }
    }
}
fn words(q: &str) -> Vec<String> { let mut s = String::new(); fold(q, &mut s); s.split_whitespace().map(|w| w.trim_start_matches("https://").trim_start_matches("http://").trim_start_matches("www.").to_string()).filter(|w| !w.is_empty()).collect() }
/// Linkul fara „https://www.”
fn bare(url: &str) -> &str { let s = url.split_once("://").map_or(url, |x| x.1); s.strip_prefix("www.").unwrap_or(s) }
pub fn site(url: &str) -> String { let s = bare(url); s[..s.find(['/', '?', '#']).unwrap_or(s.len())].to_ascii_lowercase() }
/// Cat de bine se potriveste; fiecare cuvant trebuie sa fie undeva. Inceputul site-ului conteaza cel mai mult.
fn grade(words: &[String], url: &str, title: &str) -> Option<f32> {
    thread_local! { static T: std::cell::RefCell<(String, String)> = const { std::cell::RefCell::new((String::new(), String::new())) } }
    T.with_borrow_mut(|(u, t)| {
        fold(bare(url), u);
        fold(title, t);
        let end = u.find(['/', '?', '#']).unwrap_or(u.len());
        // ce e dupa „?” sunt numere si coduri, nu cuvinte
        let path = &u[..u.find(['?', '#']).unwrap_or(u.len())];
        let (host, path) = (&u[..end], &path[end..]);
        let starts = |s: &str, w: &str| s.match_indices(w).any(|(i, _)| i == 0 || !s[..i].chars().next_back().is_some_and(char::is_alphanumeric));
        let mut sum = 0.;
        for w in words {
            let w = w.as_str();
            let long = w.chars().count() > 3;
            sum += if host.starts_with(w) || u.starts_with(w) { 7. } else if t.starts_with(w) { 5.5 } else if starts(t, w) { 4.5 } else if starts(host, w) { 4. } else if starts(path, w) { 2.5 } else if long && (t.contains(w) || host.contains(w)) { 1.5 } else { return None };
        }
        // chiar site-ul, nu o pagina din el
        if path.len() < 2 && words.len() == 1 && host.starts_with(words[0].as_str()) { sum += 3. }
        Some(sum / words.len().max(1) as f32)
    })
}
/// Cautari, intrari in cont si pagini care doar te trimit mai departe: nimeni nu vrea sa ajunga inapoi la ele.
fn dull(url: &str) -> bool {
    if !(url.starts_with("https://") || url.starts_with("http://")) || url.len() > 2000 { return true }
    let (h, rest) = (site(url), bare(url));
    let path = rest[rest.find(['/', '?', '#']).unwrap_or(rest.len())..].to_ascii_lowercase();
    let brand = |n: &str| h.split('.').any(|l| l == n);
    (brand("google") || brand("bing") || h == "search.brave.com" || h == "ecosia.org") && (path.starts_with("/search") || path.starts_with("/url")) || h == "duckduckgo.com" && path.contains("q=") || brand("youtube") && path.starts_with("/results")
        || h.starts_with("accounts.") || h.starts_with("login.") || h.starts_with("auth.") || h.starts_with("sso.")
        || path.split(['/', '?', '&', '=']).any(|p| matches!(p, "login" | "signin" | "sign-in" | "sign_in" | "log-in" | "oauth" | "oauth2" | "authorize" | "callback" | "logout" | "signup" | "redirect"))
}
/// Titlul fara numarul de mesaje necitite din fata; o pagina fara titlu se cheama ca linkul ei.
fn called(title: &str, url: &str) -> String {
    let t = title.trim();
    let t = t.strip_prefix('(').and_then(|r| r.split_once(')')).filter(|(n, _)| !n.is_empty() && n.len() < 6 && n.chars().all(|c| c.is_ascii_digit() || c == '+')).map_or(t, |x| x.1.trim());
    let t: String = t.chars().filter(|c| !c.is_control()).take(160).collect();
    if t.is_empty() { bare(url).trim_end_matches('/').chars().take(120).collect() } else { t }
}
struct Hit { score: f32, url: String, title: String, star: bool }
/// `off`: intre timp ai mai scris ceva.
fn look(q: &str, px: u32, off: &dyn Fn() -> bool) -> Vec<Page> { browser().and_then(|r| profile(&r)).map_or(vec![], |p| search(&p, q, opts::n(S::InPages) == 0, px, off)) }
fn search(at: &Path, q: &str, past: bool, px: u32, off: &dyn Fn() -> bool) -> Vec<Page> {
    let words = words(q);
    if words.is_empty() { return vec![] }
    let marks = marks(at);
    let stars: HashSet<&str> = marks.iter().map(|m| m.0.as_str()).collect();
    let mut hits: Vec<Hit> = vec![];
    for (url, title) in &marks { if let Some(g) = grade(&words, url, title) { hits.push(Hit { score: g * 1.5 + 4., url: url.clone(), title: title.clone(), star: true }) } }
    let sql = Sql::open();
    if let Some(db) = sql.as_ref().filter(|_| past).and_then(|s| s.db(&at.join("History"))) {
        // ceasul browserului numara microsecunde din 1601, ca fisierele Windows
        let now = unsafe { let t = windows::Win32::System::SystemInformation::GetSystemTimeAsFileTime(); ((t.dwHighDateTime as i64) << 32 | t.dwLowDateTime as i64) / 10 };
        let mut n = 0;
        db.each("SELECT url, title, visit_count, typed_count, last_visit_time FROM urls WHERE hidden = 0", &[], |r| {
            n += 1;
            if n % 512 == 0 && off() { return false }
            let (Some(url), title) = (r.text(0), r.text(1).unwrap_or("")) else { return true };
            let Some(g) = grade(&words, url, title) else { return true };
            if dull(url) { return true }
            let days = (now - r.int(4)).max(0) as f32 / 86_400e6;
            let fresh = if days < 1. { 3. } else if days < 7. { 2. } else if days < 30. { 1.2 } else if days < 90. { 0.5 } else { 0. };
            let star = stars.contains(url);
            hits.push(Hit { score: g * 1.5 + (1. + r.int(2).max(0) as f32 + 3. * r.int(3).max(0) as f32).ln() + fresh + if star { 4. } else { 0. } - (url.len() as f32 / 100.).min(1.5), url: url.into(), title: title.into(), star });
            true
        });
        if off() { return vec![] }
    }
    hits.sort_by(|a, b| b.score.total_cmp(&a.score));
    // aceeasi pagina, cu alta coada sau cu alt titlu, apare o singura data
    let (mut seen, mut out): (HashSet<String>, Vec<Page>) = Default::default();
    for h in hits {
        let plain = links::clean(&h.url).unwrap_or(h.url.clone());
        let (host, title) = (site(&h.url), called(&h.title, &h.url));
        let key = bare(&plain).split('#').next().unwrap_or("").trim_end_matches('/').to_ascii_lowercase();
        if !seen.insert(key) | !seen.insert(format!("{host}\n{title}")) { continue }
        out.push(Page { url: h.url, title, host, star: h.star, pic: None });
        if out.len() == MOST { break }
    }
    if let Some(db) = sql.as_ref().and_then(|s| s.db(&at.join("Favicons"))) { unsafe { let _ = CoInitializeEx(None, COINIT_MULTITHREADED); } for p in &mut out { if off() { break } p.pic = face(&db, &p.url, px) } }
    out
}
/// Semnele de carte: linkul si numele pus de tine.
fn marks(at: &Path) -> Vec<(String, String)> {
    fn walk(v: &serde_json::Value, out: &mut Vec<(String, String)>) {
        let t = |k: &str| v.get(k).and_then(|x| x.as_str());
        if let (Some("url"), Some(u)) = (t("type"), t("url")) { if u.starts_with("http") { out.push((u.into(), t("name").unwrap_or("").into())) } }
        for c in v.get("children").and_then(|c| c.as_array()).into_iter().flatten() { walk(c, out) }
    }
    let mut out = vec![];
    if let Some(v) = std::fs::read(at.join("Bookmarks")).ok().and_then(|b| serde_json::from_slice::<serde_json::Value>(&b).ok()) { for r in v.get("roots").and_then(|r| r.as_object()).into_iter().flat_map(|r| r.values()) { walk(r, &mut out) } }
    out
}
/// Iconita paginii; daca n-a fost deschisa niciodata, a alteia de pe acelasi site.
fn face(db: &Db, url: &str, px: u32) -> Option<Pix> {
    const PICK: &str = "SELECT b.image_data FROM icon_mapping m JOIN favicon_bitmaps b ON b.icon_id = m.icon_id WHERE b.image_data IS NOT NULL AND";
    let top = &url[..url.find("://")? + 3];
    let top = format!("{top}{}", { let s = &url[top.len()..]; &s[..s.find(['/', '?', '#']).unwrap_or(s.len())] });
    let mut got = None;
    let mut take = |r: &Row| { got = r.blob(0).map(<[u8]>::to_vec); false };
    db.each(&format!("{PICK} m.page_url = ?1 ORDER BY b.width < 32, b.width LIMIT 1"), &[url], &mut take);
    if got.is_none() { db.each(&format!("{PICK} m.page_url >= ?1 AND m.page_url < ?2 ORDER BY b.width < 32, b.width LIMIT 1"), &[&format!("{top}/"), &format!("{top}0")], |r| { got = r.blob(0).map(<[u8]>::to_vec); false }); }
    Some(crate::files::pic::stream(&unsafe { SHCreateMemStream(Some(&got?)) }?, (px, px)).ok()?.0)
}

// ---------- SQLite ----------
type P = *mut c_void;
struct Sql {
    lib: HMODULE,
    open: unsafe extern "system" fn(*const u8, *mut P, i32, *const u8) -> i32, close: unsafe extern "system" fn(P) -> i32,
    prepare: unsafe extern "system" fn(P, *const u8, i32, *mut P, *mut *const u8) -> i32, bind: unsafe extern "system" fn(P, i32, *const u8, i32, isize) -> i32, step: unsafe extern "system" fn(P) -> i32, done: unsafe extern "system" fn(P) -> i32,
    text: unsafe extern "system" fn(P, i32) -> *const u8, blob: unsafe extern "system" fn(P, i32) -> *const u8, size: unsafe extern "system" fn(P, i32) -> i32, int: unsafe extern "system" fn(P, i32) -> i64,
}
impl Sql {
    /// Biblioteca se incarca doar cat cautam.
    fn open() -> Option<Sql> {
        unsafe {
            let lib = LoadLibraryExW(w!("winsqlite3.dll"), None, LOAD_LIBRARY_SEARCH_SYSTEM32).ok()?;
            macro_rules! f { ($n:literal) => { match GetProcAddress(lib, s!($n)) { Some(p) => std::mem::transmute(p), None => { let _ = FreeLibrary(lib); return None } } } }
            Some(Sql { lib, open: f!("sqlite3_open_v2"), close: f!("sqlite3_close"), prepare: f!("sqlite3_prepare_v2"), bind: f!("sqlite3_bind_text"), step: f!("sqlite3_step"), done: f!("sqlite3_finalize"), text: f!("sqlite3_column_text"), blob: f!("sqlite3_column_blob"), size: f!("sqlite3_column_bytes"), int: f!("sqlite3_column_int64") })
        }
    }
    /// Doar citita, fara sa cerem nimic browserului care o tine deschisa.
    fn db(&self, p: &Path) -> Option<Db<'_>> {
        if !p.exists() { return None }
        let mut u = String::from("file:///");
        for b in p.to_string_lossy().replace('\\', "/").bytes() { if b.is_ascii_alphanumeric() || b"/:._-".contains(&b) { u.push(b as char) } else { u += &format!("%{b:02X}") } }
        u += "?immutable=1\0";
        let mut h = std::ptr::null_mut();
        // 1: doar citire, 0x40: numele e un link
        let ok = unsafe { (self.open)(u.as_ptr(), &mut h, 0x41, std::ptr::null()) } == 0;
        let d = Db { s: self, h };
        ok.then_some(d)
    }
}
impl Drop for Sql { fn drop(&mut self) { unsafe { let _ = FreeLibrary(self.lib); } } }
struct Db<'a> { s: &'a Sql, h: P }
impl Drop for Db<'_> { fn drop(&mut self) { unsafe { (self.s.close)(self.h); } } }
impl Db<'_> {
    /// Randurile, unul cate unul, cat timp `f` mai vrea.
    fn each(&self, q: &str, with: &[&str], mut f: impl FnMut(&Row) -> bool) {
        let mut r = Row { s: self.s, h: std::ptr::null_mut() };
        unsafe {
            if (self.s.prepare)(self.h, q.as_ptr(), q.len() as i32, &mut r.h, std::ptr::null_mut()) != 0 { return }
            // -1: isi face copia ei
            for (i, v) in with.iter().enumerate() { (self.s.bind)(r.h, i as i32 + 1, v.as_ptr(), v.len() as i32, -1); }
            while (self.s.step)(r.h) == 100 && f(&r) {}
        }
    }
}
struct Row<'a> { s: &'a Sql, h: P }
impl Drop for Row<'_> { fn drop(&mut self) { unsafe { (self.s.done)(self.h); } } }
impl Row<'_> {
    fn raw(&self, i: i32, f: unsafe extern "system" fn(P, i32) -> *const u8) -> Option<&[u8]> { unsafe { let p = f(self.h, i); (!p.is_null()).then(|| std::slice::from_raw_parts(p, (self.s.size)(self.h, i).max(0) as usize)) } }
    fn text(&self, i: i32) -> Option<&str> { std::str::from_utf8(self.raw(i, self.s.text)?).ok() }
    fn blob(&self, i: i32) -> Option<&[u8]> { self.raw(i, self.s.blob) }
    fn int(&self, i: i32) -> i64 { unsafe { (self.s.int)(self.h, i) } }
}

#[cfg(test)]
mod tests {
    use super::*;
    /// Un browser de jucarie: semne de carte, istoric si o iconita.
    fn toy(name: &str) -> PathBuf {
        let d = std::env::temp_dir().join(format!("abur pagini % {name} {}", std::process::id()));
        let p = d.join("Profile 2");
        std::fs::create_dir_all(&p).unwrap();
        std::fs::write(d.join("Local State"), r#"{"profile":{"last_used":"Profile 2"}}"#).unwrap();
        std::fs::write(p.join("Bookmarks"), r#"{"roots":{"bookmark_bar":{"type":"folder","children":[{"type":"url","name":"Știri de azi","url":"https://ziar.example/azi"},{"type":"folder","children":[{"type":"url","name":"Panou","url":"https://panou.example/"}]}]},"sync_transaction_version":"1"}}"#).unwrap();
        let s = Sql::open().unwrap();
        let make = |f: &str, q: &str| unsafe {
            let (u, mut h) = (format!("{}\0", p.join(f).display()), std::ptr::null_mut());
            assert_eq!((s.open)(u.as_ptr(), &mut h, 6, std::ptr::null()), 0);
            let d = Db { s: &s, h };
            for q in q.split(';') { d.each(q, &[], |_| true) }
        };
        let now = unsafe { let t = windows::Win32::System::SystemInformation::GetSystemTimeAsFileTime(); ((t.dwHighDateTime as i64) << 32 | t.dwLowDateTime as i64) / 10 };
        let row = |u: &str, t: &str, n: i32, days: i64, hidden: i32| format!("INSERT INTO urls VALUES('{u}','{t}',{n},0,{},{hidden})", now - days * 86_400_000_000);
        make("History", &["CREATE TABLE urls(url TEXT, title TEXT, visit_count INT, typed_count INT, last_visit_time INT, hidden INT)".to_string(),
            row("https://www.youtube.com/", "(3) YouTube", 900, 0, 0), row("https://www.youtube.com/watch?v=1", "Un clip despre panouri", 2, 1, 0), row("https://www.youtube.com/watch?v=1&pp=abc", "Un clip despre panouri", 1, 1, 0), row("https://www.youtube.com/results?search_query=youtube", "youtube - YouTube", 5, 0, 0),
            row("https://www.google.com/search?q=youtube", "youtube - Google Search", 50, 0, 0), row("https://accounts.youtube.com/x", "youtube", 50, 0, 0), row("https://panou.example/", "Panou", 40, 0, 0), row("https://ascuns.example/", "Panou ascuns", 40, 0, 1), row("chrome://panou/", "Panou", 40, 0, 0)].join(";"));
        make("Favicons", "CREATE TABLE icon_mapping(page_url TEXT, icon_id INT);CREATE TABLE favicon_bitmaps(icon_id INT, width INT, image_data BLOB);INSERT INTO icon_mapping VALUES('https://panou.example/alta',1);INSERT INTO favicon_bitmaps VALUES(1,16,x'89504E470D0A1A0A0000000D4948445200000001000000010806000000 1F15C4890000000D49444154789C6360F8CFF01F00050001FF89993D1D0000000049454E44AE426082')".replace(" 1F15", "1F15").as_str());
        d
    }
    fn names(v: &[Page]) -> Vec<(&str, &str, bool)> { v.iter().map(|p| (p.title.as_str(), p.host.as_str(), p.star)).collect() }
    #[test] fn finds_what_you_open_most() {
        let d = toy("unu");
        let p = profile(&d).unwrap();
        assert!(p.ends_with("Profile 2"));
        let go = |q: &str, past| search(&p, q, past, 32, &|| false);
        // site-ul intai; cautarile, conturile si paginile browserului lipsesc, clipul apare o singura data
        assert_eq!(names(&go("youtube", true)), [("YouTube", "youtube.com", false), ("Un clip despre panouri", "youtube.com", false)]);
        let v = go("panou", true);
        assert_eq!(names(&v), [("Panou", "panou.example", true), ("Un clip despre panouri", "youtube.com", false)]);
        assert!(v[1].pic.is_none());
        // fara semne deasupra literelor; doar semnele de carte
        assert_eq!(names(&go("stiri", false)), [("Știri de azi", "ziar.example", true)]);
        assert_eq!(names(&go("clip", false)), []);
        assert!(go("", true).is_empty() && go("nimic asa", true).is_empty() && search(&p, "youtube", true, 32, &|| true).is_empty());
        // browserul n-a fost schimbat cu nimic
        assert!(!p.join("History-journal").exists() && !p.join("History-wal").exists());
        let _ = std::fs::remove_dir_all(d);
    }
    #[test] fn words_match_where_they_begin() {
        let g = |q: &str, u: &str, t: &str| grade(&words(q), u, t);
        assert!(g("git", "https://github.com/", "GitHub") > g("git", "https://example.com/x", "About git"));
        assert!(g("hub", "https://github.com/", "GitHub").is_none() && g("thub", "https://github.com/", "GitHub").is_some());
        assert!(g("github abur", "https://github.com/a/abur", "x").is_some() && g("github nimic", "https://github.com/a/abur", "x").is_none());
        // codul din coada linkului nu e un cuvant
        assert!(g("cod", "https://a.example/?k=cod", "x").is_none());
        assert!(g("https://www.git", "https://github.com/", "").is_some());
        assert_eq!((called("(12) Mesaje", "u").as_str(), called("(c) Ceva", "u").as_str(), called(" ", "https://www.a.b/c/").as_str()), ("Mesaje", "(c) Ceva", "a.b/c"));
    }
}
