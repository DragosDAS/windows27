//! Cat de gros scrie Windows pe fiecare ecran. Sunt reglajele lui, din contul tau: nu intram in niciun program si nu
//! schimbam niciun font. Ce era inainte sta in `scris.json`, ca sa poata fi pus la loc oricand.
use crate::gfx::Print;
use crate::screen::{How, One, Set, K};
use crate::{lean, sys};
use serde::{Deserialize, Serialize};
use serde_json::{json, Value};
use std::collections::BTreeMap;
use std::path::PathBuf;
use windows::core::*;
use windows::Win32::Foundation::*;
use windows::Win32::Graphics::Gdi::*;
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
type Vals = BTreeMap<String, i32>;
/// Un monitor la care am schimbat ceva: ce avea inainte si, cat e scos, ce avea cand a plecat.
#[derive(Default, Serialize, Deserialize)]
#[serde(default)]
struct Mon { was: Vals, now: Vals }
#[derive(Default, Serialize, Deserialize)]
#[serde(default)]
struct Kept { #[serde(skip_serializing_if = "Value::is_null")] all: Value, /** ce monitor purta fiecare nume, ultima data */ on: BTreeMap<String, String>, mon: BTreeMap<String, Mon>, /** pana la 0.7 se tineau pe nume */ #[serde(flatten, skip_serializing)] old: BTreeMap<String, Value> }
impl Kept {
    fn read() -> Kept {
        let mut k: Kept = std::fs::read(file()).ok().and_then(|b| serde_json::from_slice(&b).ok()).unwrap_or_default();
        for (scr, v) in std::mem::take(&mut k.old) {
            let was = EACH.iter().filter_map(|n| Some((n.to_string(), v.get(n)?.as_i64()? as i32))).collect();
            k.mon.insert(owner(&scr), Mon { was, now: Vals::new() });
        }
        if k.on.is_empty() { k.on = owners() }
        k
    }
    fn save(&self) -> bool { std::fs::write(file(), serde_json::to_vec_pretty(self).unwrap_or_default()).is_ok() }
    fn empty(&self) -> bool { self.all.is_null() && self.mon.is_empty() }
}
/// Ce e scris acum in contul tau pentru un nume de ecran.
fn vals(scr: &str) -> Vals { EACH.iter().filter_map(|n| Some((n.to_string(), lean::read(&key(scr), n)? as i32))).collect() }
fn lay(scr: &str, v: &Vals) { for n in EACH { put(scr, n, v.get(n).copied()) } }
/// Inainte de prima schimbare: tine minte ce era. `scr` gol: cele comune tuturor ecranelor.
fn keep(scr: &str) -> bool {
    let (mut k, who) = (Kept::read(), owner(scr));
    if scr.is_empty() { if !k.all.is_null() { return true } k.all = json!({ "type": smooth(), "menus": menus() }) }
    else { if k.mon.contains_key(&who) { return true } k.mon.insert(who, Mon { was: vals(scr), now: Vals::new() }); }
    k.save()
}
fn undo() {
    let (k, cur) = (Kept::read(), owners());
    // un monitor scos n-are nimic de pus la loc: numele lui e liber sau al altuia
    for (id, m) in &k.mon { if let Some(scr) = cur.iter().find(|c| c.1 == id).map(|c| c.0).or(id.starts_with("DISPLAY").then_some(id)) { lay(scr, &m.was) } }
    if let Some(t) = k.all["type"].as_i64() { smooth_set(t as i32) }
    if let Ok(w) = serde_json::from_value::<[i32; 5]>(k.all["menus"].clone()) { menus_set(w) }
    let _ = std::fs::remove_file(file());
    tell();
}

// ---------- pe ce monitor ----------
/// Numele ecranelor si monitorul care poarta fiecare nume acum, ca „GBT2729#5&11d0e1c1&0&UID37120”.
fn owners() -> BTreeMap<String, String> {
    // in probe: „DISPLAY1=a,DISPLAY2=b”, sau un fisier in care scrie asta
    #[cfg(any(feature = "probe", test))]
    if let Ok(s) = std::env::var("ABUR_ECRANE") { let s = if s.contains('=') { s } else { std::fs::read_to_string(s).unwrap_or_default() }; return s.trim().split(',').filter_map(|x| x.split_once('=')).map(|(a, b)| (a.into(), b.into())).collect() }
    let mut v = BTreeMap::new();
    let new = || DISPLAY_DEVICEW { cb: size_of::<DISPLAY_DEVICEW>() as u32, ..Default::default() };
    for i in 0..64 {
        let (mut a, mut m) = (new(), new());
        unsafe {
            if !EnumDisplayDevicesW(None, i, &mut a, 0).as_bool() { break }
            if !a.StateFlags.contains(DISPLAY_DEVICE_ATTACHED_TO_DESKTOP) || !EnumDisplayDevicesW(PCWSTR(a.DeviceName.as_ptr()), 0, &mut m, EDD_GET_DEVICE_INTERFACE_NAME).as_bool() { continue }
        }
        let id = String::from_utf16_lossy(&m.DeviceID);
        v.insert(name(&a.DeviceName), id.trim_end_matches('\0').split('#').skip(1).take(2).collect::<Vec<_>>().join("#"));
    }
    v
}
fn owner(scr: &str) -> String { owners().remove(scr).filter(|s| !s.is_empty()).unwrap_or_else(|| scr.into()) }
/// Windows mai schimba intre ele numele monitoarelor si tine reglajele pe nume: le ducem dupa monitorul lor.
/// Doar daca ai schimbat ceva de aici; altfel nu ne atingem de nimic. Spune daca a mutat ceva.
pub fn follow() -> bool {
    static ONE: std::sync::Mutex<()> = std::sync::Mutex::new(());
    let _one = ONE.lock();
    // o proba nu umbla niciodata la reglajele adevarate
    if cfg!(feature = "probe") && toy().is_none() || !file().exists() { return false }
    let (mut k, on) = (Kept::read(), owners());
    if k.mon.is_empty() || on.is_empty() { return false }
    // in alta mufa, acelasi monitor are alta coada; daca e singurul de felul lui, tot el e
    let kind = |s: &str| s.split('#').next().unwrap_or_default().to_string();
    let mut same = true;
    for id in k.mon.keys().cloned().collect::<Vec<_>>() {
        if on.values().any(|o| *o == id) { continue }
        let v: Vec<&String> = on.values().filter(|o| kind(o) == kind(&id) && !k.mon.contains_key(*o) && !k.on.values().any(|x| x == *o)).collect();
        if let [o] = v[..] { for x in k.on.values_mut() { if *x == id { *x = o.clone() } } if let Some(m) = k.mon.remove(&id) { k.mon.insert(o.clone(), m); } same = false }
    }
    if on == k.on { if !same { k.save(); } return false }
    let old: BTreeMap<&String, Vals> = k.on.keys().chain(on.keys()).map(|n| (n, vals(n))).collect();
    for (n, id) in &k.on { if let Some(m) = k.mon.get_mut(id) { m.now = old[n].clone() } }
    let mut moved = false;
    for (n, id) in &on {
        let then = k.on.iter().find(|x| x.1 == id).map(|x| x.0);
        if then == Some(n) { continue }
        let before = k.on.get(n);
        let v = match (k.mon.get(id), then) {
            (Some(m), _) => m.now.clone(),
            (None, Some(t)) => old[t].clone(),
            // un monitor nou, pe numele unuia reglat de tine, o ia de la inceput
            _ if before.is_some_and(|w| k.mon.contains_key(w)) => Vals::new(),
            _ => continue,
        };
        if v == old[n] { continue }
        // cel care a purtat numele e scos: isi gaseste valorile cand revine
        if let Some(w) = before { if !k.mon.contains_key(w) && !on.values().any(|x| x == w) && !old[n].is_empty() { k.mon.insert(w.clone(), Mon { was: old[n].clone(), now: old[n].clone() }); } }
        lay(n, &v);
        moved = true;
    }
    k.on = on;
    k.save();
    if moved { tell() }
    moved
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
    let was = !Kept::read().empty();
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
    // amandoua probele scriu in aceeasi cheie
    static ONE: std::sync::Mutex<()> = std::sync::Mutex::new(());
    #[test] fn text_choices_follow_their_monitor() {
        let _one = ONE.lock();
        std::env::set_var("ABUR_SCRIS", "Software\\Abur-test-scris");
        let clean = || { unsafe { let _ = RegDeleteTreeW(HKEY_CURRENT_USER, w!("Software\\Abur-test-scris")); } let _ = std::fs::remove_file(file()); };
        let on = |s: &str| std::env::set_var("ABUR_ECRANE", s);
        let see = || ["DISPLAY1", "DISPLAY2"].map(|n| (get(n, GAMMA), get(n, GRAY)));
        let d1 = dev("\\\\.\\DISPLAY1");
        clean();
        on("DISPLAY1=GBT#a,DISPLAY2=SAM#b");
        // cat n-ai schimbat nimic, nu ne atingem de ce e acolo
        put("DISPLAY1", GAMMA, Some(1500)); on("DISPLAY1=SAM#b,DISPLAY2=GBT#a");
        assert!(!follow() && see() == [(Some(1500), None), (None, None)] && !file().exists());
        on("DISPLAY1=GBT#a,DISPLAY2=SAM#b"); put("DISPLAY2", GAMMA, Some(1100));
        assert!(set(T::Dark, &d1, 400, &[d1]) && !follow());
        let own = [(Some(1500), Some(400)), (Some(1100), None)];
        assert_eq!(see(), own);
        // numele se schimba intre ele: fiecare isi ia valorile cu el, si pe cele puse de altcineva
        on("DISPLAY1=SAM#b,DISPLAY2=GBT#a");
        assert!(follow() && see() == [own[1], own[0]] && !follow());
        // unul pleaca, celalalt ii ia numele, apoi revin
        on("DISPLAY1=GBT#a");
        assert!(follow() && see()[0] == own[0]);
        on("DISPLAY1=SAM#b,DISPLAY2=GBT#a");
        assert!(follow() && see() == [own[1], own[0]]);
        // in alta mufa e tot el; un monitor nou pe numele lui o ia de la inceput
        on("DISPLAY1=GBT#z,DISPLAY2=LG#c");
        assert!(follow());
        assert_eq!(see(), [own[0], (None, None)]);
        // „cum era” ajunge tot la el
        set(T::Undo, &[0; 32], 0, &[]);
        assert_eq!(see(), [(Some(1500), None), (None, None)]);
        // fisierul vechi, pe nume
        clean();
        on("DISPLAY1=GBT#a,DISPLAY2=SAM#b"); put("DISPLAY1", GAMMA, Some(2000));
        std::fs::write(file(), r#"{"DISPLAY1":{"GammaLevel":1300,"PixelStructure":null}}"#).unwrap();
        assert!(!follow() && Kept::read().mon["GBT#a"].was == Vals::from([("GammaLevel".into(), 1300)]) && Kept::read().save());
        on("DISPLAY1=SAM#b,DISPLAY2=GBT#a");
        assert!(follow() && see() == [(None, None), (Some(2000), None)]);
        set(T::Undo, &[0; 32], 0, &[]);
        assert_eq!(see(), [(None, None), (Some(1300), None)]);
        clean();
        for v in ["ABUR_SCRIS", "ABUR_ECRANE"] { std::env::remove_var(v) }
    }
    #[test] fn text_choices_come_back_as_they_were() {
        let _one = ONE.lock();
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
