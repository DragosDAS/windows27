//! Lumina mouse-urilor Logitech, vorbita direct cu ele prin receptor sau prin cablu (limba lor se cheama HID++ 2.0).
//! Stim doar doua lucruri: sa citim ce arata si s-o stingem, apoi sa punem la loc exact ce era. Nu se scrie nimic in
//! memoria lor permanenta. Numerele functiilor sunt cele aflate de Solaar si OpenLogi; codul de aici e al nostru.
use crate::sys;
use std::os::windows::io::AsRawHandle;
use std::path::PathBuf;
use windows::core::*;
use windows::Win32::Foundation::*;
use windows::Win32::Storage::FileSystem::*;
use windows::Win32::System::LibraryLoader::*;
use windows::Win32::System::Threading::*;
use windows::Win32::System::IO::*;

/// Ce lumina avea o zona inainte s-o stingem: mouse-ul, locul lui la receptor, apoi zona, efectul si ce tine de el.
type Was = (String, u8, Vec<u8>);
fn file() -> PathBuf {
    #[cfg(feature = "probe")]
    if let Some(p) = std::env::var_os("ABUR_OPTIUNI") { return PathBuf::from(p).with_extension("soarece") }
    sys::here().join("soarece.json")
}
fn kept() -> Vec<Was> { std::fs::read(file()).ok().and_then(|b| serde_json::from_slice(&b).ok()).unwrap_or_default() }
/// A ramas vreunul stins de data trecuta?
pub fn owed() -> bool { file().exists() }

/// Stinge tot ce lumineaza. Ce era se scrie intai pe disc, ca sa stim sa-l aprindem si daca Abur nu mai apuca.
pub fn dim() -> bool {
    #[cfg(feature = "probe")]
    if let Some(ok) = fake("stins") { return ok }
    let (mut was, mut off, mut heard) = (kept(), vec![], false);
    let all = mice();
    for path in &all {
        let Some((m, k, zones)) = open(path) else { continue };
        heard = true;
        for z in 0..zones {
            let (Some(now), Some(info)) = (m.ask(k, 9, &[z, 0]), m.ask(k, 1, &[z])) else { continue };
            // ce e deja negru ramane treaba lui; pe ce am stins noi inainte nu-l tinem minte tot negru
            let kind = m.ask(k, 2, &[z, now[1]]).map_or(0, |e| u16::from_be_bytes([e[2], e[3]]));
            if kind == 0 || kind == 1 && now[2..5] == [0; 3] { continue }
            let Some(none) = (0..info[3].min(16)).find(|e| m.ask(k, 2, &[z, *e]).is_some_and(|i| i[2..4] == [0, 0])) else { continue };
            was.retain(|w| (w.0.as_str(), w.1, w.2[0]) != (path.as_str(), m.at, z));
            was.push((path.clone(), m.at, now[..12].to_vec()));
            off.push((path.clone(), z, none));
        }
    }
    // nimic de stins: fie nu e niciun mouse de-al lor, fie era deja intuneric
    if off.is_empty() { return heard || all.is_empty() }
    if serde_json::to_vec(&was).ok().and_then(|b| std::fs::write(file(), b).ok()).is_none() { return false }
    let mut ok = true;
    for path in &all { if let Some((m, k, _)) = open(path) { for (_, z, e) in off.iter().filter(|o| o.0 == *path) { ok &= m.ask(k, 3, &[*z, *e, 0, 0, 0, 0, 0, 0, 0, 0, 0, 0, 0]).is_some() } } }
    ok
}
/// Pune la loc ce era. Pe disc raman doar cele care n-au raspuns.
pub fn light() -> bool {
    #[cfg(feature = "probe")]
    if let Some(ok) = fake("aprins") { return ok }
    let mut was = kept();
    let mut last: Option<(String, Mouse, u8)> = None;
    was.retain(|(path, at, v)| {
        if v.len() != 12 { return false }
        if last.as_ref().is_none_or(|l| l.0 != *path || l.1.at != *at) { last = open(path).map(|(m, k, _)| (path.clone(), m, k)) }
        // ultimul octet, zero: doar acum, nu si dupa ce se stinge mouse-ul
        last.as_ref().is_none_or(|(_, m, k)| m.ask(*k, 3, &[v.as_slice(), &[0]].concat()).is_none())
    });
    if was.is_empty() { let _ = std::fs::remove_file(file()); return true }
    let _ = serde_json::to_vec(&was).ok().and_then(|b| std::fs::write(file(), b).ok());
    false
}
/// Probele nu ating mouse-ul adevarat: scriu intr-un fisier ce i-ar fi spus.
#[cfg(feature = "probe")]
fn fake(what: &str) -> Option<bool> {
    use std::io::Write;
    let Ok(f) = std::env::var("ABUR_SOARECE") else { return Some(true) };
    if f == "adevarat" { return None }
    std::fs::OpenOptions::new().create(true).append(true).open(f).ok().map(|mut o| writeln!(o, "{} {what}", crate::app::tick()).is_ok())
}

// ---------- vorba cu mouse-ul ----------
struct Mouse { f: std::fs::File, ev: Owned<HANDLE>, /** 1 la un receptor cu un singur mouse, 255 pe cablu */ at: u8 }
impl Mouse {
    fn io(&self, go: impl FnOnce(HANDLE, *mut OVERLAPPED) -> Result<()>, ms: u32) -> Option<u32> {
        unsafe {
            let _ = ResetEvent(*self.ev);
            let (h, mut o, mut n) = (HANDLE(self.f.as_raw_handle()), OVERLAPPED { hEvent: *self.ev, ..Default::default() }, 0);
            if let Err(e) = go(h, &mut o) { if e.code() != ERROR_IO_PENDING.to_hresult() { return None } }
            if WaitForSingleObject(*self.ev, ms) != WAIT_OBJECT_0 { let _ = CancelIoEx(h, Some(&o)); let _ = GetOverlappedResult(h, &o, &mut n, true); return None }
            GetOverlappedResult(h, &o, &mut n, false).is_ok().then_some(n)
        }
    }
    /// Intreaba functia `f` a capitolului `k`. Raspunsul are numarul nostru, 11; ce raspunde altora nu ne priveste.
    fn ask(&self, k: u8, f: u8, a: &[u8]) -> Option<[u8; 16]> {
        let mut m = [0u8; 20];
        m[..4].copy_from_slice(&[0x11, self.at, k, f << 4 | 11]);
        m[4..4 + a.len()].copy_from_slice(a);
        self.io(|h, o| unsafe { WriteFile(h, Some(&m), None, Some(o)) }, 300)?;
        for _ in 0..24 {
            let mut r = [0u8; 20];
            self.io(|h, o| unsafe { ReadFile(h, Some(&mut r), None, Some(o)) }, 300)?;
            if r[1] == self.at && r[2..4] == m[2..4] { return r[4..].try_into().ok() }
            if r[1] == self.at && matches!(r[2], 0xFF | 0x8F) && r[3..5] == m[2..4] { return None }
        }
        None
    }
}
/// Mouse-ul din spatele drumului, capitolul luminii lui si cate zone are.
fn open(path: &str) -> Option<(Mouse, u8, u8)> {
    use std::os::windows::fs::OpenOptionsExt;
    let f = std::fs::OpenOptions::new().read(true).write(true).share_mode(3).custom_flags(FILE_FLAG_OVERLAPPED.0).open(path).ok()?;
    let mut m = Mouse { f, ev: unsafe { Owned::new(CreateEventW(None, true, false, None).ok()?) }, at: 1 };
    for at in [1, 255] {
        m.at = at;
        // capitolul 0 stie unde sunt celelalte; 0x8070 e cel cu lumini
        let Some(k) = m.ask(0, 0, &[0x80, 0x70]).map(|r| r[0]).filter(|k| *k != 0) else { continue };
        let n = m.ask(k, 0, &[])?[0].min(8);
        return Some((m, k, n));
    }
    None
}
/// Toate mufele Logitech prin care se poate vorbi asa: pagina 0xFF00, mesaje de 20 de octeti. Bibliotecile se incarca
/// doar acum, ca nimeni altcineva din Abur sa nu le duca dupa el.
fn mice() -> Vec<String> {
    const HID: GUID = GUID::from_u128(0x4d1e55b2_f16f_11cf_88cb_001111000030);
    #[repr(C)]
    struct Caps { usage: u16, page: u16, inn: u16, out: u16, rest: [u16; 28] }
    unsafe {
        let lib = |n: PCWSTR| LoadLibraryExW(n, None, LOAD_LIBRARY_SEARCH_SYSTEM32).ok();
        let (Some(cfg), Some(hid)) = (lib(w!("cfgmgr32.dll")), lib(w!("hid.dll"))) else { return vec![] };
        let out = (|| {
            let size: unsafe extern "system" fn(*mut u32, *const GUID, PCWSTR, u32) -> u32 = std::mem::transmute(GetProcAddress(cfg, s!("CM_Get_Device_Interface_List_SizeW"))?);
            let list: unsafe extern "system" fn(*const GUID, PCWSTR, *mut u16, u32, u32) -> u32 = std::mem::transmute(GetProcAddress(cfg, s!("CM_Get_Device_Interface_ListW"))?);
            let data: unsafe extern "system" fn(HANDLE, *mut isize) -> bool = std::mem::transmute(GetProcAddress(hid, s!("HidD_GetPreparsedData"))?);
            let free: unsafe extern "system" fn(isize) -> bool = std::mem::transmute(GetProcAddress(hid, s!("HidD_FreePreparsedData"))?);
            let caps: unsafe extern "system" fn(isize, *mut Caps) -> i32 = std::mem::transmute(GetProcAddress(hid, s!("HidP_GetCaps"))?);
            let mut n = 0;
            if size(&mut n, &HID, PCWSTR::null(), 0) != 0 || n < 2 { return None }
            let mut b = vec![0u16; n as usize + 64];
            if list(&HID, PCWSTR::null(), b.as_mut_ptr(), b.len() as u32, 0) != 0 { return None }
            Some(b.split(|c| *c == 0).map(String::from_utf16_lossy).filter(|p| p.to_ascii_lowercase().contains("vid_046d")).filter(|p| {
                let Ok(f) = std::fs::OpenOptions::new().read(true).write(true).open(p) else { return false };
                let (mut d, mut c) = (0, Caps { usage: 0, page: 0, inn: 0, out: 0, rest: [0; 28] });
                if !data(HANDLE(f.as_raw_handle()), &mut d) { return false }
                let _ = (caps(d, &mut c), free(d), c.usage, c.inn, c.rest);
                c.page == 0xFF00 && c.out == 20
            }).collect())
        })();
        let _ = (FreeLibrary(hid), FreeLibrary(cfg));
        out.unwrap_or_default()
    }
}
