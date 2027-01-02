//! Cat de gros scrie Windows pe fiecare ecran. Sunt reglajele lui, din contul tau: nu intram in niciun program si nu
//! schimbam niciun font. Ce era inainte sta in `scris.json`, ca sa poata fi pus la loc oricand.
use crate::gfx::Print;
use crate::screen::{How, One, Set, K};
use crate::{lean, sys};
use serde_json::{json, Map, Value};
use std::path::PathBuf;
use windows::core::*;
use windows::Win32::Foundation::*;
use windows::Win32::System::LibraryLoader::GetModuleHandleW;
use windows::Win32::System::Registry::*;
use windows::Win32::UI::WindowsAndMessaging::*;

#[derive(Clone, Copy, PartialEq, Debug)]
pub enum T { /** scrisul de proba */ Show, Dark, Light, Edge, Menus, Undo, /** doar o vorba */ Word }

const GAMMA: &str = "GammaLevel";
const GRAY: &str = "GrayscaleEnhancedContrastLevel";
const COLOR: &str = "EnhancedContrastLevel";
const CLEAR: &str = "ClearTypeLevel";
const PIXEL: &str = "PixelStructure";
const WPF: &str = "TextContrastLevel";
const EACH: [&str; 6] = [GAMMA, GRAY, COLOR, CLEAR, PIXEL, WPF];
/// Peste ele, Windows nu mai tine cont deloc de numar si se intoarce la scrisul subtire.
pub const DARK: (i32, i32) = (0, 400);
pub const LIGHT: (i32, i32) = (1000, 2200);
const EDGES: [&str; 3] = ["Gray", "Color, red first", "Color, blue first"];
const WEIGHTS: [(&str, i32); 3] = [("Normal", 400), ("Thicker", 600), ("Bold", 700)];

// ---------- unde stau ----------
/// Probele scriu intr-o cheie a lor si nu ating nimic din Windows.
#[cfg(any(feature = "probe", test))]
fn toy() -> Option<String> { std::env::var("ABUR_SCRIS").ok() }
#[cfg(not(any(feature = "probe", test)))]
fn toy() -> Option<String> { None }
fn root() -> String { toy().unwrap_or_else(|| "Software\\Microsoft\\Avalon.Graphics".into()) }
fn file() -> PathBuf { match toy() { Some(k) => std::env::temp_dir().join(k.replace('\\', "-") + ".json"), None => sys::here().join("scris.json") } }
/// „DISPLAY1”, din numele lui lung.
fn name(dev: &[u16; 32]) -> String { String::from_utf16_lossy(dev).trim_end_matches('\0').trim_start_matches("\\\\.\\").into() }
fn key(scr: &str) -> String { format!("{}\\{scr}", root()) }
/// Din contul tau; altfel, ce e pus pentru tot calculatorul.
fn get(scr: &str, n: &str) -> Option<i32> {
    let all = || { let (k, n, mut v, mut z) = (sys::wide(&key(scr)), sys::wide(n), 0u32, 4u32); unsafe { RegGetValueW(HKEY_LOCAL_MACHINE, PCWSTR(k.as_ptr()), PCWSTR(n.as_ptr()), RRF_RT_REG_DWORD, None, Some(&mut v as *mut _ as _), Some(&mut z)) }.is_ok().then_some(v) };
    lean::read(&key(scr), n).or_else(all).map(|v| v as i32)
}
fn put(scr: &str, n: &str, v: Option<i32>) { lean::write(&key(scr), n, v.map(|v| v as u32)) }
/// O valoare in afara limitelor e, pentru Windows, ca si cum n-ar fi.
fn sane(v: Option<i32>, (lo, hi): (i32, i32), def: i32) -> i32 { v.filter(|v| (lo..=hi).contains(v)).unwrap_or(def) }

/// Cum scrie Windows acum pe ecranul asta.
fn now(scr: &str) -> Print {
    let edge = edge(scr);
    let dark = if edge == 0 { sane(get(scr, GRAY), DARK, 100) } else { sane(get(scr, COLOR), DARK, 50) };
    Print { gamma: sane(get(scr, GAMMA), LIGHT, 1800) as f32 / 1000., dark: dark as f32 / 100., edge: edge as u8 }
}
fn edge(scr: &str) -> usize { if smooth() != 2 || get(scr, CLEAR) == Some(0) { 0 } else if get(scr, PIXEL) == Some(2) { 2 } else { 1 } }

// ---------- ce e la fel pe toate ecranele ----------
/// 1 inseamna margini gri, 2 margini colorate.
fn smooth() -> i32 {
    if toy().is_some() { return get("Desk", "type").unwrap_or(1) }
    let mut v = 0u32;
    unsafe { let _ = SystemParametersInfoW(SPI_GETFONTSMOOTHINGTYPE, 0, Some(&mut v as *mut _ as _), SYSTEM_PARAMETERS_INFO_UPDATE_FLAGS(0)); }
    v as i32
}
fn smooth_set(v: i32) {
    if toy().is_some() { return put("Desk", "type", Some(v)) }
    unsafe {
        let _ = SystemParametersInfoW(SPI_SETFONTSMOOTHING, 1, None, SPIF_UPDATEINIFILE);
        // valoarea insasi tine loc de adresa
        let _ = SystemParametersInfoW(SPI_SETFONTSMOOTHINGTYPE, 0, Some(v as usize as _), SPIF_UPDATEINIFILE);
    }
}
/// Meniurile, titlurile si butoanele programelor mai vechi: cate o grosime pentru fiecare.
fn menus() -> Option<[i32; 5]> {
    if toy().is_some() { return Some([get("Desk", "weight").unwrap_or(400); 5]) }
    Some(metrics()?.1)
}
fn metrics() -> Option<(NONCLIENTMETRICSW, [i32; 5])> {
    let mut m = NONCLIENTMETRICSW { cbSize: size_of::<NONCLIENTMETRICSW>() as u32, ..Default::default() };
    unsafe { SystemParametersInfoW(SPI_GETNONCLIENTMETRICS, m.cbSize, Some(&mut m as *mut _ as _), SYSTEM_PARAMETERS_INFO_UPDATE_FLAGS(0)).ok()?; }
    let w = [m.lfCaptionFont.lfWeight, m.lfSmCaptionFont.lfWeight, m.lfMenuFont.lfWeight, m.lfStatusFont.lfWeight, m.lfMessageFont.lfWeight];
    Some((m, w))
}
/// Doar grosimea; fontul si marimea raman cele alese de tine. Windows le spune tuturor ferestrelor, deci dureaza.
fn menus_set(w: [i32; 5]) {
    if toy().is_some() { return put("Desk", "weight", Some(w[4])) }
    let Some((mut m, was)) = metrics() else { return };
    if was == w { return }
    for (f, w) in [&mut m.lfCaptionFont, &mut m.lfSmCaptionFont, &mut m.lfMenuFont, &mut m.lfStatusFont, &mut m.lfMessageFont].into_iter().zip(w) { f.lfWeight = w }
    unsafe { let _ = SystemParametersInfoW(SPI_SETNONCLIENTMETRICS, m.cbSize, Some(&mut m as *mut _ as _), SPIF_UPDATEINIFILE | SPIF_SENDCHANGE); }
}
/// Cele care asculta isi iau pe loc noile valori; restul, cand le deschizi din nou.
fn tell() { if toy().is_none() { unsafe { let _ = SendNotifyMessageW(HWND_BROADCAST, WM_SETTINGCHANGE, WPARAM(SPI_SETFONTSMOOTHINGTYPE.0 as usize), LPARAM(0)); } } }

// ---------- cum era ----------
fn kept() -> Map<String, Value> { std::fs::read(file()).ok().and_then(|b| serde_json::from_slice(&b).ok()).unwrap_or_default() }
/// Inainte de prima schimbare: tine minte ce era. `scr` gol: cele comune tuturor ecranelor.
fn keep(scr: &str) -> bool {
    let mut m = kept();
    if m.contains_key(if scr.is_empty() { "all" } else { scr }) { return true }
    if scr.is_empty() { m.insert("all".into(), json!({ "type": smooth(), "menus": menus() })); } else {
        m.insert(scr.into(), EACH.iter().map(|n| (n.to_string(), lean::read(&key(scr), n).into())).collect::<Map<_, _>>().into());
    }
    std::fs::write(file(), serde_json::to_vec_pretty(&m).unwrap_or_default()).is_ok()
}
fn undo() {
    let m = kept();
    for (scr, v) in m.iter().filter(|x| x.0 != "all") { for n in EACH { put(scr, n, v[n].as_i64().map(|v| v as i32)) } }
    if let Some(a) = m.get("all") {
        if let Some(t) = a["type"].as_i64() { smooth_set(t as i32) }
        if let Ok(w) = serde_json::from_value::<[i32; 5]>(a["menus"].clone()) { menus_set(w) }
    }
    let _ = std::fs::remove_file(file());
    tell();
}

// ---------- randurile ----------
/// `scr`: ecranele, cu titlul fiecaruia.
pub fn rows(scr: &[(String, [u16; 32])]) -> Vec<Set> {
    let mut v = vec![];
    // daca MacType e in procesul nostru, e si in celelalte
    if unsafe { GetModuleHandleW(w!("MacType64.Core.dll")).is_ok() } && toy().is_none() {
        v.push(Set { on: 2, head: "MacType is running".into(), name: "Some apps will look different from this page", note: "MacType draws their text its own way, over what you set here.".into(), how: How::Word, what: K::Text(T::Word), dev: [0; 32] });
    }
    for (head, dev) in scr {
        let (n, mut add) = (name(dev), |name, note: &str, what, how| v.push(Set { on: 2, head: head.clone(), name, note: note.into(), how, what: K::Text(what), dev: *dev }));
        let p = now(&n);
        add("", "", T::Show, How::Show);
        add("Dark text", "How thick it gets on a light page.", T::Dark, How::Bar { range: DARK, step: 10, def: Some(100), val: (p.dark * 100.).round() as i32, say: |v| format!("{}%", v / 4) });
        // spre stanga subtire, spre dreapta gros, ca la cealalta bara
        add("Light text", "How thick it gets on a dark page.", T::Light, How::Bar { range: LIGHT, step: 50, def: Some(1800), val: (p.gamma * 1000.).round() as i32, say: |v| format!("{}%", (v - LIGHT.0) / 12) });
    }
    let mut add = |name, note: &str, what, how| v.push(Set { on: 2, head: if scr.len() == 1 { "Everywhere".into() } else { "On every monitor".into() }, name, note: note.into(), how, what: K::Text(what), dev: [0; 32] });
    let list = |v: &[&str], at| How::List(v.iter().enumerate().map(|(i, s)| One::new(s, if i == 0 && *s == EDGES[0] { "Best on OLED" } else { "" }, i as i32)).collect(), at);
    let e = scr.first().map_or(0, |s| edge(&name(&s.1)));
    add("Edges of letters", "Color is sharper on LCD, but leaves colored fringes on OLED.", T::Edge, list(&EDGES, e));
    if let Some(w) = menus() { add("Menus and titles in older apps", "", T::Menus, list(&WEIGHTS.map(|w| w.0), WEIGHTS.iter().rposition(|x| w[4] >= x.1).unwrap_or(0))) }
    let was = !kept().is_empty();
    add("Back to how it was", if was { "What you had before Abur changed anything here." } else { "Nothing changed here yet." }, T::Undo, How::Push("Put back", was));
    add("Open apps keep their old text", "Close and open them again to see the new one.", T::Word, How::Word);
    v
}
/// Alegerea ta; `v` e valoarea barei sau al catelea raspuns. `all`: toate ecranele de pe pagina.
pub fn set(t: T, dev: &[u16; 32], v: i32, all: &[[u16; 32]]) -> bool {
    let one = name(dev);
    match t {
        T::Dark | T::Light => {
            if !keep(&one) { return false }
            if t == T::Light { put(&one, GAMMA, Some(v.clamp(LIGHT.0, LIGHT.1))) } else {
                let v = v.clamp(DARK.0, DARK.1);
                put(&one, GRAY, Some(v)); put(&one, COLOR, Some(v));
                // programele WPF au scara lor, de la 0 la 6; peste 3 literele se umplu
                put(&one, WPF, Some((v + 50) / 150))
            }
            tell();
        }
        T::Edge => {
            if !keep("") || !all.iter().all(|d| keep(&name(d))) { return false }
            for d in all { let n = name(d); put(&n, CLEAR, Some(if v == 0 { 0 } else { 100 })); if v > 0 { put(&n, PIXEL, Some(v)) } }
            smooth_set(if v == 0 { 1 } else { 2 });
            tell();
        }
        T::Menus => { let Some(w) = WEIGHTS.get(v as usize) else { return false }; if !keep("") { return false } menus_set([w.1; 5]) }
        T::Undo => undo(),
        T::Show | T::Word => {}
    }
    true
}

#[cfg(test)]
mod tests {
    use super::*;
    fn dev(s: &str) -> [u16; 32] { let mut d = [0; 32]; for (i, c) in s.encode_utf16().enumerate() { d[i] = c } d }
    #[test] fn text_choices_come_back_as_they_were() {
        const K: &str = "Software\\Abur-test-scris";
        std::env::set_var("ABUR_SCRIS", K);
        let clean = || { unsafe { let _ = RegDeleteTreeW(HKEY_CURRENT_USER, w!("Software\\Abur-test-scris")); } let _ = std::fs::remove_file(file()); };
        clean();
        let (a, b) = (dev("\\\\.\\DISPLAY1"), dev("\\\\.\\DISPLAY2"));
        put("DISPLAY1", GAMMA, Some(1400)); put("DISPLAY1", PIXEL, Some(1));
        let at = |t: T| rows(&[("A".into(), a), ("B".into(), b)]).into_iter().filter(|s| s.what == K::Text(t)).map(|s| match s.how { How::Bar { val, .. } => val, How::List(_, i) => i as i32, How::Push(_, on) => on as i32, _ => -1 }).collect::<Vec<_>>();
        assert_eq!((at(T::Light), at(T::Dark), at(T::Undo)), (vec![1400, 1800], vec![100, 100], vec![0]));
        assert!(set(T::Light, &a, 9999, &[a, b]) && set(T::Dark, &a, 300, &[a, b]) && set(T::Edge, &[0; 32], 2, &[a, b]) && set(T::Menus, &[0; 32], 1, &[a, b]));
        // peste limita, Windows ar uita de tot
        assert_eq!((at(T::Light), at(T::Dark), at(T::Edge), at(T::Menus), at(T::Undo)), (vec![2200, 1800], vec![300, 50], vec![2], vec![1], vec![1]));
        assert_eq!((get("DISPLAY2", PIXEL), get("DISPLAY1", WPF)), (Some(2), Some(2)));
        set(T::Undo, &[0; 32], 0, &[a, b]);
        assert_eq!(EACH.map(|n| get("DISPLAY1", n)), [Some(1400), None, None, None, Some(1), None]);
        assert_eq!((EACH.map(|n| get("DISPLAY2", n)), at(T::Edge), at(T::Menus), at(T::Undo)), ([None; 6], vec![0], vec![0], vec![0]));
        // o valoare pe care Windows n-o primeste se vede aici ca lipsa
        put("DISPLAY1", GAMMA, Some(3000)); put("DISPLAY1", GRAY, Some(900));
        assert_eq!((at(T::Light)[0], at(T::Dark)[0]), (1800, 100));
        clean();
        std::env::remove_var("ABUR_SCRIS");
    }
}
