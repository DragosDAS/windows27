//! Tabul Create: pui un link de pe YouTube, TikTok, Instagram sau alt site, vezi ce e si il salvezi cum vrei.
//! Treaba grea o face yt-dlp, care nu e al nostru si nu vine cu Abur; aici il pornim, il ascultam si il putem opri.
use crate::app::{post, Act, Ui};
use crate::gfx::{acc, r, rgb, Col, Ctx, Pix, Al, DIM, R, SOFT, WHITE};
use crate::opts::{self, S};
use crate::{files::pic, net, sys};
use serde_json::Value;
use std::collections::VecDeque;
use std::io::{BufRead, BufReader};
use std::os::windows::io::AsRawHandle;
use std::os::windows::process::CommandExt;
use std::path::{Path, PathBuf};
use std::process::{Command, Stdio};
use std::sync::atomic::{AtomicIsize, Ordering::SeqCst};
use windows::core::PCWSTR;
use windows::Win32::Foundation::{CloseHandle, HANDLE};
use windows::Win32::System::JobObjects::*;
use windows::Win32::UI::Shell::*;

#[derive(Clone, Copy, PartialEq, Debug)]
pub enum A { Paste, Clear, /** cum se salveaza */ As(u8), Prem, Go, Stop, /** il arata in folder */ Show, Play, /** aduce yt-dlp la zi */ Fix, /** il instaleaza */ Get }
pub enum News { Look(u32, std::result::Result<Info, Fail>), Face(u32, Pix), Step(u32, f32, String), End(std::result::Result<PathBuf, Fail>), Fixed(bool) }

// ---------- linkul ----------
/// Siturile pe care le stim dupa nume, cu culoarea lor.
const SITES: [(&str, &str, u32); 6] = [("youtube.com", "YouTube", 0xff4a44), ("youtu.be", "YouTube", 0xff4a44), ("tiktok.com", "TikTok", 0x2af0ea), ("instagram.com", "Instagram", 0xf0468c), ("vimeo.com", "Vimeo", 0x32b8e8), ("facebook.com", "Facebook", 0x5a96ff)];
fn host(u: &str) -> &str { u.split_once("://").map_or("", |x| x.1).split(['/', '?', '#']).next().unwrap_or("") }
fn site(u: &str) -> Option<(&'static str, u32)> { let h = host(u).to_ascii_lowercase(); SITES.iter().find(|s| h == s.0 || h.strip_suffix(s.0).is_some_and(|x| x.ends_with('.'))).map(|s| (s.1, s.2)) }
fn copied() -> Option<String> {
    // clipboardul e al tuturor; probele au un fisier in locul lui
    #[cfg(feature = "probe")]
    if let Some(p) = std::env::var_os("ABUR_LINK") { return std::fs::read_to_string(p).ok().and_then(|s| link(&s)) }
    sys::clipboard().and_then(|s| link(&s))
}
/// Un singur link, fara altceva pe langa el.
fn link(s: &str) -> Option<String> {
    let s = s.trim();
    ((s.starts_with("https://") || s.starts_with("http://")) && s.len() < 2000 && !s.contains(|c: char| c.is_whitespace() || c.is_control()) && host(s).contains('.')).then(|| s.into())
}
/// Il luam singuri doar daca duce sigur la un clip, nu la un canal sau la o pagina oarecare.
fn clip(u: &str) -> bool {
    let p = u.split_once("://").and_then(|x| x.1.split_once('/')).map_or("", |x| x.1);
    let on = |v: &[&str]| v.iter().any(|x| p.starts_with(x));
    match site(u).map(|s| s.0) {
        Some("YouTube") => if host(u).eq_ignore_ascii_case("youtu.be") { !p.is_empty() } else { on(&["watch?", "shorts/", "live/"]) },
        // vm.tiktok.com/abc e forma scurta
        Some("TikTok") => p.contains("/video/") || p.contains("/photo/") || on(&["t/"]) || host(u).starts_with('v') && p.len() > 4,
        Some("Instagram") => on(&["reel/", "reels/", "p/", "tv/"]) || p.contains("/reel/"),
        Some("Facebook") => on(&["reel/", "watch", "share/v/", "share/r/"]) || p.contains("/videos/"),
        Some("Vimeo") => p.starts_with(|c: char| c.is_ascii_digit()),
        _ => false,
    }
}

// ---------- ce e la link ----------
/// Cea mai buna imagine gasita: latura scurta, cadrele pe secunda si cat ar cantari, cu tot cu sunet.
#[derive(Clone, Copy, PartialEq, Debug, Default)]
struct Cut { res: u32, fps: u32, size: u64 }
#[derive(Clone, PartialEq, Debug, Default)]
pub struct Info { title: String, by: String, secs: u64, live: bool, tall: bool, video: bool, voice: bool, best: Cut, hd: Cut, face: String }
fn read(line: &str, formats: &str) -> Option<Info> {
    let (j, f): (Value, Value) = (serde_json::from_str(line).ok()?, serde_json::from_str(formats).unwrap_or_default());
    let s = |k: &str| j[k].as_str().unwrap_or("").trim().to_string();
    let secs = j["duration"].as_f64().unwrap_or(0.).max(0.) as u64;
    let none = vec![];
    let all = f.as_array().unwrap_or(&none);
    let (num, off) = (|v: &Value| v.as_f64().unwrap_or(0.), |v: &Value| v.as_str() == Some("none"));
    let size = |v: &Value| [num(&v["filesize"]), num(&v["filesize_approx"]), num(&v["tbr"]) * 125. * secs as f64].into_iter().find(|x| *x > 0.).unwrap_or(0.) as u64;
    let sound = all.iter().filter(|v| off(&v["vcodec"]) && !off(&v["acodec"])).max_by_key(|v| num(&v["tbr"]) as u64).map_or(0, size);
    let cut = |most: u32| {
        let v: Vec<(Cut, u64)> = all.iter().filter(|v| !off(&v["vcodec"]) && num(&v["height"]) > 0.).map(|v| {
            let (w, h) = (num(&v["width"]) as u32, num(&v["height"]) as u32);
            let z = size(v);
            (Cut { res: if w > 0 { w.min(h) } else { h }, fps: num(&v["fps"]).round() as u32, size: if z > 0 && off(&v["acodec"]) { z + sound } else { z } }, num(&v["tbr"]) as u64)
        }).collect();
        // daca nimic nu incape, cea mai mica de peste
        let (fit, over): (Vec<_>, Vec<_>) = v.into_iter().partition(|c| c.0.res <= most);
        fit.into_iter().max_by_key(|c| (c.0.res, c.0.fps, c.1)).or_else(|| over.into_iter().min_by_key(|c| c.0.res)).map(|c| c.0).unwrap_or_default()
    };
    let by = [s("uploader"), s("channel")].into_iter().find(|x| !x.is_empty()).unwrap_or_default();
    let id = s("id");
    // pozele YouTube in formatul lor de 16:9, mici si mereu JPEG
    let face = if s("extractor_key") == "Youtube" && id.len() == 11 { format!("https://i.ytimg.com/vi/{id}/mqdefault.jpg") } else { s("thumbnail") };
    Some(Info {
        title: s("title"), by, secs, face, live: j["is_live"].as_bool() == Some(true), tall: num(&j["height"]) > num(&j["width"]),
        video: all.is_empty() || all.iter().any(|v| !off(&v["vcodec"])), voice: all.is_empty() || all.iter().any(|v| !off(&v["acodec"])), best: cut(u32::MAX), hd: cut(1080),
    })
}
fn res(c: Cut) -> String {
    let n = match c.res { 4000.. => "8K".into(), 2000.. => "4K".into(), 1400.. => "1440p".into(), n => format!("{n}p") };
    if c.fps > 32 { format!("{n}, {} fps", c.fps) } else { n }
}
fn short(s: &str, n: usize) -> String { if s.chars().count() <= n { s.into() } else { format!("{}…", s.chars().take(n - 1).collect::<String>().trim_end()) } }
fn weight(b: u64) -> String { let m = b as f64 / 1048576.; if m >= 1000. { format!("{:.1} GB", m / 1024.) } else if m >= 10. { format!("{m:.0} MB") } else { format!("{:.1} MB", m.max(0.1)) } }

// ---------- de ce n-a mers ----------
#[derive(Clone, PartialEq, Debug)]
pub struct Fail { why: String, /** o versiune noua de yt-dlp ar putea rezolva */ fix: bool }
/// Ce spune yt-dlp, pe scurt si pe intelesul tuturor.
fn why(e: &str) -> Fail {
    const SAY: &[(&[&str], &str, bool)] = &[
        (&["No space left", "not enough space"], "The drive is full.", false),
        (&["ffmpeg not found", "ffprobe and ffmpeg not found", "ffmpeg is not installed"], "It needs ffmpeg, a free tool, to put the file together.", false),
        (&["IP address is blocked"], "The site doesn't show this video to your connection.", false),
        (&["Private video", "is private", "login required", "log in", "logged in", "logged-in", "Sign in", "cookies", "empty media response", "members-only", "comfortable for some audiences"], "Only people who are signed in there can see it.", false),
        (&["audio codec with ffprobe", "no audio"], "This video has no sound.", false),
        (&["no video in this post", "No video formats"], "There's no video in this post.", false),
        (&["unavailable", "not available", "removed", "deleted", "HTTP Error 404", "does not exist"], "It isn't there anymore, or not in your country.", false),
        (&["Unsupported URL", "is not a valid URL", "No video could be found"], "Couldn't find a video at this link.", false),
        (&["getaddrinfo", "Failed to resolve", "timed out", "Connection", "Unable to connect", "WinError 100"], "Can't reach the site. Check your internet.", false),
        (&["HTTP Error 403", "HTTP Error 429", "challenge", "Requested format is not available", "Unable to extract", "please report this issue"], "The site refused. A newer yt-dlp usually fixes it.", true),
    ];
    if let Some(s) = SAY.iter().find(|s| s.0.iter().any(|k| e.contains(k))) { return Fail { why: s.1.into(), fix: s.2 } }
    let e = e.trim_start_matches("ERROR: ").trim();
    // „[youtube] abc: ” de la inceput nu ajuta pe nimeni
    let e = if e.starts_with('[') { e.split_once(": ").map_or(e, |x| x.1) } else { e };
    Fail { why: if e.is_empty() { "It didn't work. Try again in a moment.".into() } else { e.chars().take(110).collect() }, fix: true }
}
/// Merita incercat si in alt fel, nu doar spus.
fn stubborn(e: &str) -> bool { ["HTTP Error 403", "challenge", "Requested format is not available", "nsig", "n function"].iter().any(|k| e.contains(k)) }

// ---------- yt-dlp ----------
/// Unde pune winget programele fara instalator; un Abur pornit mai demult nu-l are inca in PATH.
fn links() -> PathBuf { PathBuf::from(std::env::var_os("LOCALAPPDATA").unwrap_or_default()).join("Microsoft\\WinGet\\Links") }
fn on_path(n: &str) -> Option<PathBuf> { std::env::split_paths(&std::env::var_os("PATH").unwrap_or_default()).chain([links()]).map(|d| d.join(n)).find(|p| p.is_file()) }
fn tool() -> Option<PathBuf> {
    // probele au un yt-dlp de jucarie
    #[cfg(feature = "probe")]
    if let Some(p) = std::env::var_os("ABUR_YTDLP") { return Some(p.into()).filter(|p: &PathBuf| p.is_file()) }
    on_path("yt-dlp.exe")
}
/// `node`: numai cu el. YouTube cere rezolvata o mica problema in JavaScript, iar uneori unul dintre programele care o
/// pot face se strica; de aceea intai cu unul si, daca nu iese, cu celalalt.
fn start(node: bool) -> Option<Command> {
    let mut c = Command::new(tool()?);
    c.args(["--ignore-config", "--no-playlist", "--no-warnings", "--no-colors", "--encoding", "utf-8", "--socket-timeout", "15"]);
    c.args(if node { &["--no-js-runtimes", "--js-runtimes", "node"][..] } else { &["--js-runtimes", "deno", "--js-runtimes", "node"][..] });
    if let Ok(p) = std::env::join_paths(std::env::split_paths(&std::env::var_os("PATH").unwrap_or_default()).chain([links()])) { c.env("PATH", p); }
    // fara fereastra neagra si cu prioritate mica
    c.stdin(Stdio::null()).stdout(Stdio::piped()).stderr(Stdio::piped()).creation_flags(0x0800_0000 | 0x4000);
    Some(c)
}
fn bg(f: impl FnOnce() + Send + 'static) { std::thread::Builder::new().stack_size(512 << 10).spawn(f).ok(); }
const MISSING: &str = "Saving videos needs yt-dlp, a free tool.";

fn look(no: u32, url: String) {
    bg(move || {
        let ask = |node| -> std::result::Result<Info, (String, Fail)> {
            let bad = |e: &str| (e.to_string(), why(e));
            let mut c = start(node).ok_or((String::new(), Fail { why: MISSING.into(), fix: false }))?;
            c.args(["--print", "%(.{id,title,uploader,channel,duration,extractor_key,thumbnail,is_live,width,height})j", "--print", "%(formats.:.{width,height,fps,vcodec,acodec,filesize,filesize_approx,tbr})j", "--"]).arg(&url);
            let o = c.output().map_err(|e| bad(&e.to_string()))?;
            let t = String::from_utf8_lossy(&o.stdout);
            let mut l = t.lines();
            if let Some(i) = l.next().and_then(|a| read(a, l.next().unwrap_or(""))) { return Ok(i) }
            let e = String::from_utf8_lossy(&o.stderr);
            Err(bad(e.lines().rfind(|l| l.starts_with("ERROR")).unwrap_or("")))
        };
        let node = on_path("node.exe").is_some();
        let got = ask(node).or_else(|e| if node && stubborn(&e.0) { ask(false) } else { Err(e) }).map_err(|e| e.1);
        let face = got.as_ref().ok().map(|i| i.face.clone()).unwrap_or_default();
        post(Ui::Vid(News::Look(no, got)));
        if let Some(p) = picture(&face) { post(Ui::Vid(News::Face(no, p))) }
    });
}
fn picture(u: &str) -> Option<Pix> {
    #[cfg(feature = "probe")]
    if let Some(p) = u.strip_prefix("file:") { sys::com(); return pic::open(Path::new(p), (320, 320)).ok().map(|x| x.0) }
    let (h, p) = u.strip_prefix("https://")?.split_once('/')?;
    let v = net::pull(h, &format!("/{p}"), 8 << 20, |_| {})?;
    sys::com();
    let s = unsafe { SHCreateMemStream(Some(&v)) }?;
    pic::stream(&s, (320, 320)).ok().map(|x| x.0)
}

// ---------- salvat ----------
pub fn dir() -> PathBuf {
    #[cfg(feature = "probe")]
    if let Some(p) = std::env::var_os("ABUR_VIDEO") { return p.into() }
    match opts::n(S::VidTo) { 1 => sys::folder(&FOLDERID_Downloads), 2 => sys::folder(&FOLDERID_Desktop), _ => sys::folder(&FOLDERID_Videos).join("Abur") }
}
#[derive(Clone, PartialEq, Debug)]
struct Job { no: u32, url: String, kind: u8, prem: bool, name: String, /** pana la 1080p exista gata facut ce vrea Premiere */ hd: bool, /** cati octeti ne asteptam sa vina */ want: u64 }
impl Job {
    fn same(&self, o: &Job) -> bool { (&self.url, self.kind, self.prem) == (&o.url, o.kind, o.prem) }
    fn args(&self) -> Vec<&'static str> {
        const MP4: [&str; 3] = ["--merge-output-format", "mp4", "--embed-metadata"];
        let mut v = match (self.kind, self.prem) {
            (2, true) => return vec!["-f", "ba/b", "-x", "--audio-format", "wav"],
            (2, _) => return vec!["-f", "ba/b", "-x", "--audio-format", "mp3", "--audio-quality", "0", "--embed-metadata", "--embed-thumbnail", "--convert-thumbnails", "jpg"],
            (3, _) => return vec!["--skip-download", "--write-thumbnail", "--convert-thumbnails", "png"],
            (1, true) => vec!["-f", "bv*+ba/b", "-S", "vcodec:h264,res:1080,fps,acodec:aac"],
            (_, true) if self.hd => vec!["-f", "bv*+ba/b", "-S", "vcodec:h264,res,fps,acodec:aac"],
            // peste 1080p nu se gaseste H.264, asa ca il facem noi
            (_, true) => return vec!["-f", "bv*+ba/b", "-S", "res,fps,acodec:aac", "--recode-video", "mov", "--postprocessor-args", if nvidia() { "VideoConvertor:-c:v h264_nvenc -preset p5 -cq 19 -pix_fmt yuv420p -c:a aac -b:a 320k" } else { "VideoConvertor:-c:v libx264 -preset fast -crf 18 -pix_fmt yuv420p -c:a aac -b:a 320k" }],
            (1, _) => vec!["-f", "bv*+ba/b", "-S", "res:1080,fps,acodec:aac"],
            _ => vec!["-f", "bv*+ba/b", "-S", "res,fps,acodec:aac"],
        };
        v.extend(MP4);
        v
    }
}
fn nvidia() -> bool { PathBuf::from(std::env::var_os("SystemRoot").unwrap_or_default()).join("System32\\nvEncodeAPI64.dll").exists() }
/// Grupul in care ruleaza yt-dlp cu tot ce porneste el; cand se inchide, se inchid toate.
static RUN: AtomicIsize = AtomicIsize::new(0);
fn stop() { let h = RUN.swap(0, SeqCst); if h != 0 { unsafe { let _ = TerminateJobObject(HANDLE(h as _), 1); let _ = CloseHandle(HANDLE(h as _)); } } }
unsafe fn group(c: &std::process::Child) {
    let Ok(h) = CreateJobObjectW(None, PCWSTR::null()) else { return };
    let mut x = JOBOBJECT_EXTENDED_LIMIT_INFORMATION::default();
    x.BasicLimitInformation.LimitFlags = JOB_OBJECT_LIMIT_KILL_ON_JOB_CLOSE;
    let _ = SetInformationJobObject(h, JobObjectExtendedLimitInformation, &x as *const _ as _, size_of_val(&x) as u32);
    let _ = AssignProcessToJobObject(h, HANDLE(c.as_raw_handle()));
    RUN.store(h.0 as isize, SeqCst);
}
/// Imaginea si sunetul vin pe rand; de aici iese un singur mers, care nu da niciodata inapoi.
#[derive(Default)]
struct Meter { done: f64, now: f64, all: f64, want: f64, top: f32 }
impl Meter {
    /// Cat e gata, de la 0 la 1, si cati octeti mai sunt.
    fn step(&mut self, got: f64, total: f64) -> (f32, f64) {
        if got < self.now { self.done += self.all }
        (self.now, self.all) = (got, total.max(got));
        let all = self.want.max(self.done + self.all).max(1.);
        self.top = self.top.max((((self.done + self.now) / all) as f32).min(0.99));
        (self.top, all - self.done - self.now)
    }
}
fn eta(s: f64) -> String { match s as u64 { 0..=1 => "almost there".into(), s @ 2..=59 => format!("{s} s left"), s @ 60..=3599 => format!("{} min left", s.div_ceil(60)), s => format!("{} h {} min left", s / 3600, s / 60 % 60) } }

fn save(j: Job) {
    bg(move || {
        // ce e pe jumatate sta deoparte si pleaca odata cu el; in folderul tau ajunge doar fisierul intreg
        let (out, tmp) = (dir(), std::env::temp_dir().join("Abur video"));
        let _ = std::fs::remove_dir_all(&tmp);
        let _ = std::fs::create_dir_all(&out);
        let node = on_path("node.exe").is_some();
        let mut end = once(&j, node, &out, &tmp);
        if let Err((e, false)) = &end { if node && stubborn(e) { end = once(&j, false, &out, &tmp) } }
        let _ = std::fs::remove_dir_all(&tmp);
        post(Ui::Vid(News::End(end.map_err(|(e, stop)| if stop { Fail { why: String::new(), fix: false } } else if tool().is_none() { Fail { why: MISSING.into(), fix: false } } else { why(&e) }))));
    });
}
/// La eroare: ce a spus si daca l-ai oprit tu.
fn once(j: &Job, node: bool, out: &Path, tmp: &Path) -> std::result::Result<PathBuf, (String, bool)> {
    let mut c = start(node).ok_or((String::new(), false))?;
    let under = |p: &Path, t: &str| { let mut s = std::ffi::OsString::from(t); s.push(p); s };
    c.args(["--newline", "--no-quiet", "--progress", "--no-mtime", "--windows-filenames", "-N", "4", "--progress-template", "download:@%(progress.downloaded_bytes)s|%(progress.total_bytes)s|%(progress.total_bytes_estimate)s|%(progress.speed)s", "--print", "after_move:#%(filepath)s", "-o", "%(title).100B [%(id)s].%(ext)s"]);
    c.arg("-P").arg(out).arg("-P").arg(under(tmp, "temp:")).args(j.args()).arg("--").arg(&j.url);
    let mut p = c.spawn().map_err(|e| (e.to_string(), false))?;
    unsafe { group(&p) }
    let err = p.stderr.take().map(|e| std::thread::spawn(move || BufReader::new(e).lines().map_while(|l| l.ok()).filter(|l| l.starts_with("ERROR")).last()));
    let (mut m, mut file, mut told) = (Meter { want: j.want as f64, ..Default::default() }, None, std::time::Instant::now() - std::time::Duration::from_secs(1));
    let mut o = BufReader::new(p.stdout.take().unwrap());
    let mut b = vec![];
    // cu octeti, nu cu litere: un nume stricat nu trebuie sa opreasca ascultatul
    while { b.clear(); o.read_until(b'\n', &mut b).is_ok_and(|n| n > 0) } {
        let l = String::from_utf8_lossy(&b);
        let l = l.trim_end();
        if let Some(x) = l.strip_prefix('@') {
            let v: Vec<f64> = x.split('|').map(|x| x.trim().parse().unwrap_or(0.)).collect();
            if v.len() < 4 { continue }
            let (k, left) = m.step(v[0], if v[1] > 0. { v[1] } else { v[2] });
            // de cateva ori pe secunda ajunge
            if told.elapsed().as_millis() < 200 { continue }
            told = std::time::Instant::now();
            let fast = if v[3] > 1. { format!("  ·  {}/s  ·  {}", weight(v[3] as u64), eta(left / v[3])) } else { String::new() };
            post(Ui::Vid(News::Step(j.no, k, format!("{}%{fast}", (k * 100.) as i32))));
        } else if let Some(x) = l.strip_prefix('#') { file = Some(PathBuf::from(x)) }
        else if let Some((_, x)) = l.strip_prefix("[MoveFiles]").and_then(|x| x.rsplit_once(" to \"")) { if file.is_none() || j.kind == 3 { file = Some(PathBuf::from(x.trim_end_matches('"'))) } }
        else if l.contains("has already been downloaded") { post(Ui::Vid(News::Step(j.no, 1., "You already have it".into()))) }
        else if ["[VideoConvertor]", "[Merger]", "[ExtractAudio]", "[ThumbnailsConvertor]"].iter().any(|k| l.starts_with(k)) { post(Ui::Vid(News::Step(j.no, 1., if l.starts_with("[VideoConvertor]") { "Making it ready for Premiere…" } else { "Putting the file together…" }.into()))) }
    }
    let ok = p.wait().is_ok_and(|s| s.success());
    let e = err.and_then(|h| h.join().ok()).flatten().unwrap_or_default();
    // daca grupul nu mai e al nostru, l-ai oprit tu
    let h = RUN.swap(0, SeqCst);
    if h == 0 { return Err((e, true)) }
    unsafe { let _ = CloseHandle(HANDLE(h as _)); }
    match file { Some(f) if ok && f.exists() => Ok(f), _ => Err((e, false)) }
}
/// Il aduce la zi cu propria lui comanda.
fn fix() {
    bg(|| {
        let ok = start(true).and_then(|mut c| c.arg("-U").output().ok()).is_some_and(|o| { let t = String::from_utf8_lossy(&o.stdout); o.status.success() && (t.contains("Updated yt-dlp") || t.contains("is up to date")) });
        post(Ui::Vid(News::Fixed(ok)));
    });
}
/// winget intreaba singur, in fereastra lui, tot ce are de intrebat.
fn get() { let _ = Command::new("cmd").args(["/c", "winget install -e --id yt-dlp.yt-dlp & pause"]).creation_flags(0x10).spawn(); }

// ---------- tabul ----------
#[derive(Default)]
enum Look { #[default] None, Asking, Known(Info), No(Fail) }
#[derive(Default)]
pub struct Grab {
    link: String, /** ultimul luat singur din clipboard */ seen: String, no: u32, look: Look, face: Option<Pix>,
    run: Option<(Job, f32, String)>, line: VecDeque<Job>, done: Option<(Job, PathBuf)>, fail: Option<(Job, Fail)>, say: String, fixing: bool, missing: bool,
}
const KINDS: [&str; 4] = ["Highest quality", "1080p", "Audio only", "Thumbnail"];
impl Grab {
    /// Ai deschis tabul, sau s-a copiat ceva cat era deschis.
    pub fn peek(&mut self) {
        self.missing = tool().is_none();
        if self.missing || !opts::on(S::VidClip) { return }
        if let Some(u) = copied().filter(|u| *u != self.seen && clip(u)) { self.seen = u.clone(); if u != self.link { self.take(u) } }
    }
    fn take(&mut self, u: String) {
        self.no += 1;
        (self.link, self.look, self.face) = (u, Look::Asking, None);
        self.say.clear();
        look(self.no, self.link.clone());
    }
    fn info(&self) -> Option<&Info> { if let Look::Known(i) = &self.look { Some(i) } else { None } }
    /// Ce se poate face cu el; la o postare cu poze ramane doar sunetul.
    fn can(&self, k: u8) -> bool { self.info().is_none_or(|i| match k { 2 => i.voice, 3 => !i.face.is_empty(), _ => i.video }) }
    fn kind(&self) -> u8 { let k = opts::n(S::Vid) as u8; if self.can(k) { k } else { (0..4).find(|k| self.can(*k)).unwrap_or(k) } }
    fn job(&self) -> Job {
        let (k, i) = (self.kind(), self.info().cloned().unwrap_or_default());
        let prem = opts::on(S::VidPrem) && k != 3;
        Job { no: self.no, url: self.link.clone(), kind: k, prem, hd: i.best.res > 0 && i.best.res <= 1080, want: match k { 0 => i.best.size, 1 => i.hd.size, _ => 0 }, name: i.title }
    }
    /// Intoarce daca s-a terminat ceva, ca sa afli si cand panoul e inchis.
    pub fn heard(&mut self, n: News) -> Option<(char, String)> {
        match n {
            News::Look(no, v) if no == self.no && !self.link.is_empty() => self.look = match v { Ok(i) => Look::Known(i), Err(f) => { self.missing = tool().is_none(); Look::No(f) } },
            News::Face(no, p) if no == self.no => self.face = Some(p),
            News::Step(no, k, s) => if let Some(x) = self.run.as_mut().filter(|x| x.0.no == no) { (x.1, x.2) = (k, s) },
            News::End(v) => {
                let (j, ..) = self.run.take()?;
                let name = if j.name.is_empty() { KINDS[j.kind as usize].to_string() } else { j.name.clone() };
                let back = match v {
                    Ok(p) => { self.fail = None; self.done = Some((j, p)); Some(('\u{E73E}', format!("Saved: {name}"))) }
                    Err(f) if f.why.is_empty() => { self.say = "Stopped. Nothing was kept.".into(); None }
                    Err(f) => { self.done = None; self.fail = Some((j, f)); Some(('\u{E783}', format!("Couldn't save: {name}"))) }
                };
                self.next();
                return back.filter(|_| opts::on(S::VidSay));
            }
            News::Fixed(ok) => { self.fixing = false; self.fail = None; self.say = if ok { "yt-dlp is up to date. Try again." } else { "Couldn't update yt-dlp. Try again later." }.into(); if let Look::No(_) = self.look { let u = self.link.clone(); self.take(u) } }
            _ => {}
        }
        None
    }
    fn next(&mut self) { if self.run.is_none() { if let Some(j) = self.line.pop_front() { self.run = Some((j.clone(), 0., "Starting…".into())); save(j) } } }
    /// Intoarce daca panoul trebuie sa se inchida.
    pub fn act(&mut self, a: A) -> bool {
        match a {
            A::Paste => match copied() { Some(u) => { self.seen = u.clone(); self.take(u) } None => self.say = "There's no link in the clipboard.".into() },
            A::Clear => { self.no += 1; self.link.clear(); (self.look, self.face) = (Look::None, None); self.say.clear(); self.fail = None }
            A::As(k) => if self.can(k) { self.say.clear(); opts::put(&[(S::Vid, k as i32)], false) },
            A::Prem => opts::put(&[(S::VidPrem, !opts::on(S::VidPrem) as i32)], false),
            A::Go => {
                // dupa o eroare la citit, butonul intreaba din nou
                if let Look::No(_) = self.look { let u = self.link.clone(); self.take(u); return false }
                if self.link.is_empty() || self.waits() { return false }
                // un numar nou pentru fiecare, dar cel al linkului de pe cartonas ramane al lui
                let j = self.job();
                self.say.clear(); self.fail = None;
                self.line.push_back(j);
                self.next();
            }
            A::Stop => stop(),
            A::Show => if let Some((_, p)) = &self.done { sys::reveal(&p.to_string_lossy()); return true },
            A::Play => if let Some((_, p)) = &self.done { sys::open(&p.to_string_lossy()); return true },
            A::Fix => if !self.fixing { self.fixing = true; fix() },
            A::Get => { get(); return true }
        }
        false
    }
    /// Exact asta se salveaza acum sau isi asteapta randul.
    fn waits(&self) -> bool { let j = self.job(); self.run.as_ref().is_some_and(|x| x.0.same(&j)) || self.line.iter().any(|x| x.same(&j)) }
    fn ready(&self) -> bool { let j = self.job(); self.done.as_ref().is_some_and(|d| d.0.same(&j) && d.1.exists()) }
    /// Ce fisier iese, cu cuvinte.
    fn result(&self) -> String {
        let (j, Some(i)) = (self.job(), self.info()) else { return String::new() };
        if i.live { return "It's live now. You can save it after it ends.".into() }
        let about = |n: u64| if n > 0 { format!(", about {}", weight(n)) } else { String::new() };
        match (j.kind, j.prem) {
            (3, _) => "The cover picture, as PNG".into(),
            (2, true) => format!("WAV sound{}", about(i.secs * 192_000)), (2, _) => format!("MP3 with its cover{}", about(i.secs * 30_000)),
            (k, p) => { let c = if k == 0 { i.best } else { i.hd }; let t = if p { if j.hd || k == 1 { "MP4 (H.264)" } else { "MOV (H.264)" } } else { "MP4" }; format!("{t}{}{}", if c.res > 0 { format!(", {}", res(c)) } else { String::new() }, if p && !j.hd && k == 0 { String::new() } else { about(c.size) }) }
        }
    }

    // ---------- desenat ----------
    pub fn draw(&self, c: &Ctx, w: f32, wide: &dyn Fn(&str, f32, u32) -> f32) {
        let a = r(18., 52., w - 36., 92.);
        c.fill(a, 16., rgb(0x000000, 0.20));
        if self.missing { self.v_word(c, a, '\u{E896}', "Saving videos needs yt-dlp", "A free tool, from its makers. You only install it once.", "Get it", A::Get) }
        else if self.link.is_empty() { self.v_word(c, a, '\u{E71B}', "Paste a video link", "YouTube, TikTok, Instagram and most other sites.", "Paste", A::Paste) }
        else { self.v_card(c, a, wide) }
        let mut x = 18.;
        let (y, now) = (152., self.kind());
        for (i, n) in KINDS.iter().enumerate() {
            let b = r(x, y, wide(n, 12.5, 600).ceil() + 26., 30.);
            x += b.w + 6.;
            if self.can(i as u8) { c.pill(b, n, Act::Vid(A::As(i as u8)), now == i as u8 && !self.missing) } else { c.ghost(b, 0.35, || { c.fill(b, 15., rgb(0xffffff, 0.11)); c.text(n, b, 12.5, 600, WHITE, Al::C) }) }
        }
        c.fill(r(x + 3., y + 7., 1., 16.), 0., rgb(0xffffff, 0.16));
        let b = r(x + 10., y, wide("For Premiere", 12.5, 600).ceil() + 26., 30.);
        if now != 3 { c.pill(b, "For Premiere", Act::Vid(A::Prem), opts::on(S::VidPrem)) } else { c.ghost(b, 0.35, || { c.fill(b, 15., rgb(0xffffff, 0.11)); c.text("For Premiere", b, 12.5, 600, WHITE, Al::C) }) }
        self.v_go(c, r(w - 18. - 104., y, 104., 30.));
        for (n, act, b) in [("Screenshot", Act::Shot, r(w - 18. - 108. - 8. - 98., 192., 98., 30.)), ("Open folder", Act::Folder, r(w - 18. - 108., 192., 108., 30.))] { c.pill(b, n, act, false) }
        self.v_state(c, r(20., 190., w - 20. - 18. - 108. - 8. - 98. - 16., 34.));
    }
    fn v_word(&self, c: &Ctx, a: R, ic: char, t: &str, sub: &str, b: &str, act: A) {
        let d = r(a.x + 16., a.y + 22., 48., 48.);
        c.fill(d, 24., rgb(0xffffff, 0.10));
        c.icon(ic, d, 19., WHITE);
        c.text(t, r(a.x + 80., a.y + 24., 360., 24.), 15.5, 650, WHITE, Al::L);
        c.text(sub, r(a.x + 80., a.y + 47., 390., 20.), 12.5, 400, SOFT, Al::L);
        strong(c, r(a.x + a.w - 16. - 92., a.y + 29., 92., 34.), b, Act::Vid(act));
    }
    fn v_card(&self, c: &Ctx, a: R, wide: &dyn Fn(&str, f32, u32) -> f32) {
        let i = self.info();
        let t = r(a.x + 8., a.y + 8., if i.is_some_and(|i| i.tall) { 57. } else { 135. }, 76.);
        match &self.face { Some(p) => c.cover(p, t, 10., 1.), None => { c.fill(t, 10., rgb(0xffffff, 0.08)); c.icon(if matches!(self.look, Look::No(_)) { '\u{E783}' } else { '\u{E714}' }, t, 20., DIM) } }
        if let Some(i) = i.filter(|i| i.secs > 0 && !i.tall) {
            let s = crate::files::mmss(i.secs);
            let w = wide(&s, 11., 600).ceil() + 10.;
            let b = r(t.x + t.w - w - 5., t.y + t.h - 22., w, 17.);
            c.fill(b, 5., rgb(0x000000, 0.72));
            c.text(&s, r(b.x, b.y - 0.5, b.w, b.h), 11., 600, WHITE, Al::C);
        }
        let x = t.x + t.w + 14.;
        let w = a.x + a.w - 40. - x;
        let (name, tint) = site(&self.link).map(|s| (s.0.to_string(), s.1)).unwrap_or_else(|| (host(&self.link).trim_start_matches("www.").to_string(), 0xffffff));
        let (title, more) = match &self.look {
            Look::Known(i) => {
                let len = if i.tall && i.secs > 0 { crate::files::mmss(i.secs) } else { String::new() };
                let what = if !i.video { "Photos with sound".into() } else if i.best.res > 0 { format!("Up to {}", res(i.best)) } else { String::new() };
                (if i.title.is_empty() { "Untitled".into() } else { i.title.clone() }, [len, what, if i.video && !i.voice { "no sound".into() } else { String::new() }].into_iter().filter(|s| !s.is_empty()).collect::<Vec<_>>().join("  ·  "))
            }
            Look::No(f) => (f.why.clone(), String::new()),
            _ => ("Looking at the video…".into(), String::new()),
        };
        // un titlu scurt sta pe un rand, iar restul urca dupa el
        let two = wide(&title, 14.5, 650) > w;
        let y = a.y + if two { 9. } else if more.is_empty() { 26. } else { 17. };
        c.wrap(&title, r(x, y, w, if two { 39. } else { 20. }), 14.5, 650, if self.info().is_some() { WHITE } else { SOFT }, Al::L);
        let y = y + if two { 41. } else { 23. };
        c.fill(r(x + 1., y + 6., 8., 8.), 4., rgb(tint, 1.));
        let by = self.info().filter(|i| !i.by.is_empty()).map_or(name.clone(), |i| format!("{name}  ·  {}", i.by));
        c.text(&by, r(x + 16., y, w - 16., 19.), 12.5, 500, SOFT, Al::L);
        c.text(&more, r(x, y + 19., w, 18.), 12., 450, DIM, Al::L);
        c.ibtn(r(a.x + a.w - 34., a.y + 8., 26., 26.), '\u{E711}', 10.5, Act::Vid(A::Clear), false);
    }
    fn v_go(&self, c: &Ctx, b: R) {
        let asks = matches!(self.look, Look::No(_));
        if self.missing || self.link.is_empty() || self.info().is_some_and(|i| i.live) { return c.ghost(b, 0.35, || { c.fill(b, 15., acc()); c.text("Download", b, 12.5, 650, DARK, Al::C) }) }
        if self.waits() { return if self.run.as_ref().is_some_and(|x| x.0.same(&self.job())) { c.pill(b, "Cancel", Act::Vid(A::Stop), false) } else { c.ghost(b, 0.6, || { c.fill(b, 15., rgb(0xffffff, 0.11)); c.text("In line", b, 12.5, 600, WHITE, Al::C) }) } }
        if self.ready() { strong(c, b, "Show file", Act::Vid(A::Show)) } else { strong(c, b, if asks { "Try again" } else { "Download" }, Act::Vid(A::Go)) }
    }
    /// Jos in stanga: ce se descarca, ce s-a intamplat, sau ce fisier ar iesi.
    fn v_state(&self, c: &Ctx, a: R) {
        let one = r(a.x, a.y, a.w, 34.);
        if let Some((j, k, s)) = &self.run {
            c.bar(r(a.x, a.y + 5., a.w, 5.), *k, acc());
            // alt clip decat cel de pe cartonas: spune care
            let who = if j.url != self.link && !j.name.is_empty() { format!("{}  ·  {}", short(&j.name, 24), s.split("  ·  ").next().unwrap_or("")) } else { s.clone() };
            let more = if self.line.is_empty() { String::new() } else { format!("{} more", self.line.len()) };
            c.text(&who, r(a.x, a.y + 14., a.w - if more.is_empty() { 0. } else { 60. }, 20.), 12.5, 500, SOFT, Al::L);
            return c.text(&more, r(a.x + a.w - 60., a.y + 14., 60., 20.), 12.5, 500, DIM, Al::R);
        }
        let bad = self.fail.as_ref().map(|f| &f.1).or(if let Look::No(f) = &self.look { Some(f) } else { None });
        if self.fixing { return c.text("Updating yt-dlp…", one, 12.5, 500, SOFT, Al::L) }
        if let Some(f) = bad {
            let b = r(a.x + a.w - 84., a.y + 2., 84., 30.);
            if f.fix { c.pill(b, "Update", Act::Vid(A::Fix), false) }
            // motivul celui de pe cartonas e deja scris acolo
            let s = if self.fail.is_some() { &f.why } else if f.fix { "A newer yt-dlp may help." } else { "" };
            return c.wrap(s, r(a.x, a.y, a.w - if f.fix { 94. } else { 0. }, 34.), 12.5, 500, SOFT, Al::L);
        }
        if !self.say.is_empty() { return c.text(&self.say, one, 12.5, 500, SOFT, Al::L) }
        if self.ready() {
            c.icon('\u{E73E}', r(a.x, a.y, 16., 34.), 12., acc());
            let b = r(a.x + a.w - 64., a.y + 2., 64., 30.);
            c.pill(b, if self.kind() == 2 { "Play" } else { "Open" }, Act::Vid(A::Play), false);
            let n = self.done.as_ref().and_then(|d| d.1.file_name()).unwrap_or_default().to_string_lossy();
            return c.text(&format!("Saved: {n}"), r(a.x + 22., a.y, a.w - 22. - 74., 33.), 12.5, 500, SOFT, Al::L);
        }
        c.text(&self.result(), one, 12.5, 500, SOFT, Al::L);
    }
    #[cfg(feature = "probe")]
    pub fn state(&self) -> String {
        let look = match &self.look { Look::None => "nimic".into(), Look::Asking => "intreb".into(), Look::Known(i) => format!("stiu:{}", i.title.chars().take(12).collect::<String>()), Look::No(f) => format!("nu:{}", f.why) };
        format!("CREATE link={} cum={} {look} | merge={:?} rand={} gata={:?} esec={:?} spune={} iese={} fata={}\n", self.link, self.kind(), self.run.as_ref().map(|r| (r.0.kind, r.2.as_str())), self.line.len(), self.done.as_ref().map(|d| d.1.file_name().unwrap_or_default()), self.fail.as_ref().map(|f| &f.1), self.say, self.result(), self.face.is_some())
    }
    /// Un clip inventat, pentru poze.
    #[cfg(feature = "probe")]
    pub fn sample(face: Pix) -> Grab {
        let i = Info { title: "Night drive through the city, no talking".into(), by: "Sample Channel".into(), secs: 754, live: false, tall: false, video: true, voice: true, best: Cut { res: 2160, fps: 60, size: 1_260_000_000 }, hd: Cut { res: 1080, fps: 60, size: 210_000_000 }, face: "x".into() };
        let mut g = Grab { link: "https://www.youtube.com/watch?v=sample".into(), look: Look::Known(i), face: Some(face), ..Default::default() };
        g.run = Some((g.job(), 0.42, "42%  ·  38 MB/s  ·  19 s left".into()));
        g
    }
}
const DARK: Col = rgb(0x0d1a2b, 1.);
fn strong(c: &Ctx, b: R, s: &str, a: Act) {
    let h = c.hit(b, a);
    c.fill(b, b.h / 2., if h { crate::gfx::lit() } else { acc() });
    c.text(s, r(b.x, b.y - 0.5, b.w, b.h), 12.5, 650, DARK, Al::C);
}

#[cfg(test)]
mod tests {
    use super::*;
    #[test] fn links_are_told_apart() {
        for (u, s, c) in [
            ("https://www.youtube.com/watch?v=aqz-KE-bpKQ&t=3", Some("YouTube"), true), ("https://youtu.be/aqz-KE-bpKQ?si=x", Some("YouTube"), true), ("https://m.youtube.com/shorts/abc", Some("YouTube"), true),
            ("https://www.youtube.com/@Blender", Some("YouTube"), false), ("https://www.tiktok.com/@a/video/77", Some("TikTok"), true), ("https://vm.tiktok.com/ZMabc12/", Some("TikTok"), true), ("https://www.tiktok.com/@a", Some("TikTok"), false),
            ("https://www.instagram.com/reel/Chunk8-jurw/", Some("Instagram"), true), ("https://www.instagram.com/p/abc/", Some("Instagram"), true), ("https://www.instagram.com/someone/", Some("Instagram"), false),
            ("https://notyoutube.com/watch?v=1", None, false), ("https://example.com/video/1", None, false),
        ] { assert_eq!((site(u).map(|x| x.0), clip(u)), (s, c), "{u}"); assert!(link(u).is_some()) }
        for u in ["", "hello", "https://a b.com", "ftp://x.com/a", "https://localhost", "https://x.com/1\nhttps://x.com/2"] { assert_eq!(link(u), None, "{u}") }
        assert_eq!(link("  https://x.com/a/status/1 \r\n").as_deref(), Some("https://x.com/a/status/1"));
    }
    #[test] fn a_video_is_read_right() {
        let f = r#"[{"vcodec":"none","acodec":"none","width":320,"height":180},{"vcodec":"none","acodec":"opus","filesize":1000,"tbr":129.4},{"vcodec":"none","acodec":"mp4a","filesize":900,"tbr":48},
            {"vcodec":"vp9","acodec":"none","width":3840,"height":2160,"fps":60,"filesize":50000,"tbr":900},{"vcodec":"av01","acodec":"none","width":3840,"height":2160,"fps":30,"filesize":40000,"tbr":990},{"vcodec":"avc1","acodec":"none","width":1920,"height":1080,"fps":60,"filesize_approx":7000.5,"tbr":400}]"#;
        let i = read(r#"{"id":"aqz-KE-bpKQ","title":"Big","uploader":null,"channel":"Blender","duration":635.2,"extractor_key":"Youtube","thumbnail":"https://a/b.webp","is_live":false,"width":3840,"height":2160}"#, f).unwrap();
        assert_eq!((i.title.as_str(), i.by.as_str(), i.secs, i.tall, i.video, i.voice), ("Big", "Blender", 635, false, true, true));
        assert_eq!((i.best, i.hd), (Cut { res: 2160, fps: 60, size: 51000 }, Cut { res: 1080, fps: 60, size: 8000 }));
        assert_eq!(i.face, "https://i.ytimg.com/vi/aqz-KE-bpKQ/mqdefault.jpg");
        // in picioare: conteaza latura scurta
        let i = read(r#"{"title":"T","width":1080,"height":1920,"thumbnail":"https://a/b.jpg"}"#, r#"[{"vcodec":"h264","acodec":"aac","width":1080,"height":1920,"fps":30,"tbr":100}]"#).unwrap();
        assert_eq!((i.tall, i.best, i.face.as_str()), (true, Cut { res: 1080, fps: 30, size: 0 }, "https://a/b.jpg"));
        // o postare cu poze: doar sunet; un clip fara sunet; ceva ce nu se poate citi
        let i = read("{}", r#"[{"vcodec":"none","acodec":"aac"}]"#).unwrap();
        assert!(!i.video && i.voice && i.best == Cut::default());
        assert!(!read("{}", r#"[{"vcodec":"h264","acodec":"none","height":720}]"#).unwrap().voice);
        assert!(read("nu", "").is_none() && read("{}", "nu").unwrap().video);
    }
    #[test] fn errors_are_plain() {
        let f = |s: &str| { let f = why(s); (f.why, f.fix) };
        assert_eq!(f("ERROR: unable to download video data: HTTP Error 403: Forbidden"), ("The site refused. A newer yt-dlp usually fixes it.".into(), true));
        assert_eq!(f("ERROR: [TikTok] 74: Your IP address is blocked from accessing this post"), ("The site doesn't show this video to your connection.".into(), false));
        assert_eq!(f("ERROR: [youtube] x: Private video. Sign in if you've been granted access").0, "Only people who are signed in there can see it.");
        assert_eq!(f("ERROR: [youtube] x: Video unavailable").0, "It isn't there anymore, or not in your country.");
        assert_eq!(f("ERROR: Postprocessing: WARNING: unable to obtain file audio codec with ffprobe").0, "This video has no sound.");
        assert_eq!(f("ERROR: [x] 12: Something new"), ("Something new".into(), true));
        assert!(stubborn("HTTP Error 403: Forbidden") && !stubborn("Video unavailable"));
    }
    #[test] fn progress_never_goes_back() {
        // imaginea de 800 si sunetul de 200, cu totul stiut dinainte
        let mut m = Meter { want: 1000., ..Default::default() };
        assert_eq!([m.step(0., 800.).0, m.step(400., 800.).0, m.step(800., 800.).0, m.step(0., 200.).0, m.step(100., 200.).0, m.step(200., 200.).0], [0., 0.4, 0.8, 0.8, 0.9, 0.99]);
        // fara sa stim cat vine
        let mut m = Meter::default();
        let v: Vec<f32> = [(50., 100.), (100., 100.), (1., 10.), (10., 10.)].iter().map(|x| m.step(x.0, x.1).0).collect();
        assert!(v.windows(2).all(|w| w[1] >= w[0]) && v[0] == 0.5, "{v:?}");
        assert_eq!((eta(1.5), eta(19.9), eta(61.), eta(7300.)), ("almost there".into(), "19 s left".into(), "2 min left".into(), "2 h 1 min left".into()));
    }
    #[test] fn every_choice_asks_for_its_file() {
        let j = |kind, prem, hd| Job { no: 0, url: String::new(), kind, prem, name: String::new(), hd, want: 0 }.args().join(" ");
        assert!(j(0, false, false).contains("-S res,fps") && j(1, false, false).contains("res:1080") && j(2, false, false).contains("mp3") && j(2, true, false).contains("wav") && j(3, false, false).contains("--skip-download"));
        // pentru Premiere: refacut doar cand nu exista gata
        assert!(j(0, true, false).contains("--recode-video mov") && !j(0, true, true).contains("recode") && j(1, true, false).contains("vcodec:h264"));
    }
}
