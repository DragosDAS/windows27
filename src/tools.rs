//! Unelte: descarcat video cu yt-dlp, curatat fisiere temporare, cautat fisiere.
use crate::app::{post, Ui};
use crate::sys;
use std::io::{BufRead, BufReader};
use std::os::windows::process::CommandExt;
use std::path::{Path, PathBuf};
use std::process::{Command, Stdio};
use std::sync::atomic::{AtomicU32, Ordering::*};
use std::time::{Duration, SystemTime};
use windows::Win32::UI::Shell::*;

pub fn out_dir() -> PathBuf { sys::folder(&FOLDERID_Videos).join("Abur") }
fn bg(f: impl FnOnce() + Send + 'static) { std::thread::Builder::new().stack_size(512 << 10).spawn(f).ok(); }

/// fmt: 0 = 1080p, 1 = 4K, 2 = doar sunet
pub fn download(url: String, fmt: u8, premiere: bool) {
    bg(move || {
        let dir = out_dir();
        let _ = std::fs::create_dir_all(&dir);
        let mut c = Command::new("yt-dlp");
        c.args(["--no-playlist", "--js-runtimes", "node", "--newline", "--no-colors", "--progress-template", "download:@%(progress._percent_str)s|%(progress._speed_str)s", "-P"]).arg(&dir).args(["-o", "%(title).120B [%(id)s].%(ext)s"]);
        match (fmt, premiere) {
            (2, true) => { c.args(["-x", "--audio-format", "wav"]); }
            (2, false) => { c.args(["-x", "--audio-format", "mp3", "--audio-quality", "0"]); }
            (0, true) => { c.args(["-S", "vcodec:h264,res:1080,acodec:m4a", "--merge-output-format", "mp4"]); }
            // peste 1080p YouTube nu da h264, asa ca il convertim pe placa video
            (_, true) => { c.args(["-S", "res:2160", "--recode-video", "mov", "--postprocessor-args", "VideoConvertor:-c:v h264_nvenc -preset p5 -cq 19 -c:a aac -b:a 320k"]); }
            (0, _) => { c.args(["-S", "res:1080", "--merge-output-format", "mp4"]); }
            _ => { c.args(["-S", "res:2160", "--merge-output-format", "mp4"]); }
        }
        let p = c.arg("--").arg(&url).stdout(Stdio::piped()).stderr(Stdio::piped()).stdin(Stdio::null()).creation_flags(0x0800_0000 | 0x4000).spawn();
        let Ok(mut p) = p else { post(Ui::Dl(-1., "yt-dlp isn't installed on this PC".into())); return };
        let err = p.stderr.take().map(|e| std::thread::spawn(move || BufReader::new(e).lines().map_while(|l| l.ok()).filter(|l| l.starts_with("ERROR")).last()));
        let mut last = -1.;
        for l in BufReader::new(p.stdout.take().unwrap()).lines().map_while(|l| l.ok()) {
            if let Some((a, b)) = l.strip_prefix('@').and_then(|x| x.split_once('|')) {
                let v: f32 = a.trim().trim_end_matches('%').parse().unwrap_or(0.);
                if (v - last).abs() >= 1. { last = v; post(Ui::Dl(v / 100., format!("{}%  {}", v as i32, b.trim()))) }
            } else if l.starts_with("[VideoConvertor]") || l.starts_with("[Merger]") || l.starts_with("[ExtractAudio]") { post(Ui::Dl(1., "Preparing the file…".into())) }
        }
        let ok = p.wait().is_ok_and(|s| s.success());
        let e = err.and_then(|h| h.join().ok()).flatten();
        post(Ui::Dl(-1., if ok { "Done. Saved in Videos\\Abur".into() } else { e.map_or("Didn't work".into(), |e| e.trim_start_matches("ERROR: ").chars().take(90).collect()) }));
    });
}

/// Doar fisiere din %TEMP% neatinse de cel putin doua zile.
fn temp(dir: &Path, del: bool, depth: u32) -> u64 {
    let old = SystemTime::now() - Duration::from_secs(2 * 86400);
    let mut sum = 0;
    for e in std::fs::read_dir(dir).into_iter().flatten().flatten() {
        let Ok(m) = e.metadata() else { continue };
        if m.file_type().is_symlink() { continue }
        if m.is_dir() {
            if depth < 12 { sum += temp(&e.path(), del, depth + 1) }
        } else if m.modified().is_ok_and(|t| t < old) && m.created().is_ok_and(|t| t < old) && (!del || std::fs::remove_file(e.path()).is_ok()) { sum += m.len() }
    }
    sum
}
pub fn clean(del: bool) { bg(move || post(Ui::Temp(temp(&std::env::temp_dir(), del, 0), del))) }

pub static GEN: AtomicU32 = AtomicU32::new(0);
/// Cauta direct pe disc, fara index tinut in memorie. O cautare noua o opreste pe cea veche.
pub fn find(q: String) {
    let my = GEN.fetch_add(1, SeqCst) + 1;
    bg(move || {
        std::thread::sleep(Duration::from_millis(140));
        let words: Vec<String> = q.to_lowercase().split_whitespace().map(String::from).collect();
        let mut out = vec![];
        for f in [&FOLDERID_Desktop, &FOLDERID_Downloads, &FOLDERID_Documents, &FOLDERID_Pictures, &FOLDERID_Videos, &FOLDERID_Music] { walk(&sys::folder(f), &words, &mut out, my, 0) }
        if GEN.load(SeqCst) == my { post(Ui::Files(my, out)) }
    });
}
fn walk(d: &Path, words: &[String], out: &mut Vec<PathBuf>, my: u32, depth: u32) {
    let mut subs = vec![];
    for e in std::fs::read_dir(d).into_iter().flatten().flatten() {
        if out.len() >= 6 || GEN.load(Relaxed) != my { return }
        let n = e.file_name().to_string_lossy().to_lowercase();
        if n.starts_with(['.', '$']) || n == "desktop.ini" { continue }
        if words.iter().all(|w| n.contains(w.as_str())) { out.push(e.path()) }
        if e.file_type().is_ok_and(|t| t.is_dir()) && !matches!(n.as_str(), "node_modules" | "target" | "__pycache__") { subs.push(e.path()) }
    }
    if depth < 5 { for s in subs { walk(&s, words, out, my, depth + 1) } }
}
