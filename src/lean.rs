//! Ce face Windows fara sa fie rugat: indexul de cautare, datele trimise acasa, sugestiile si aplicatiile venite cu el.
//! Nimic nu se schimba singur; fiecare are butonul lui, iar pornit la loc inseamna ca intr-un Windows nou.
use crate::sys;
use windows::core::*;
use windows::Management::Deployment::*;
use windows::Win32::Foundation::*;
use windows::Win32::System::Com::*;
use windows::Win32::System::Registry::*;
use windows::Win32::System::Services::*;
use windows::Win32::System::Threading::*;
use windows::Win32::UI::Shell::*;
use windows::Win32::UI::WindowsAndMessaging::*;

/// Un serviciu al sistemului, sau valori ale contului tau: unde, ce nume si cat e cand lucrul e oprit.
enum How { Service(&'static str, /** porneste ceva mai tarziu */ bool), Keys(&'static [(&'static str, &'static str, u32)]) }
use How::*;
const FEED: &str = "Software\\Microsoft\\Windows\\CurrentVersion\\ContentDeliveryManager";
const SHELL: &str = "Software\\Microsoft\\Windows\\CurrentVersion\\Explorer\\Advanced";
/// In ordinea din `setup::O`, de la `Index` in jos.
const ALL: [How; 9] = [
    Service("WSearch", true),
    Service("DiagTrack", false),
    Keys(&[("Software\\Microsoft\\Windows\\CurrentVersion\\AdvertisingInfo", "Enabled", 0)]),
    Keys(&[("Software\\Microsoft\\Windows\\CurrentVersion\\Privacy", "TailoredExperiencesWithDiagnosticDataEnabled", 0)]),
    Keys(&[(FEED, "SilentInstalledAppsEnabled", 0)]),
    Keys(&[(FEED, "SubscribedContent-338389Enabled", 0), (FEED, "SubscribedContent-310093Enabled", 0), (FEED, "SubscribedContent-338393Enabled", 0), (FEED, "SubscribedContent-353694Enabled", 0), (FEED, "SubscribedContent-353696Enabled", 0),
        ("Software\\Microsoft\\Windows\\CurrentVersion\\UserProfileEngagement", "ScoobeSystemSettingEnabled", 0)]),
    Keys(&[(SHELL, "Start_IrisRecommendations", 0), (SHELL, "ShowSyncProviderNotifications", 0)]),
    Keys(&[(FEED, "RotatingLockScreenOverlayEnabled", 0), (FEED, "SubscribedContent-338387Enabled", 0)]),
    Keys(&[("Software\\Microsoft\\Windows\\CurrentVersion\\GameDVR", "AppCaptureEnabled", 0), ("System\\GameConfigStore", "GameDVR_Enabled", 0)]),
];
pub const COUNT: usize = ALL.len();

pub fn read(k: &str, n: &str) -> Option<u32> {
    let (k, n, mut v, mut z) = (sys::wide(k), sys::wide(n), 0u32, 4u32);
    unsafe { RegGetValueW(HKEY_CURRENT_USER, PCWSTR(k.as_ptr()), PCWSTR(n.as_ptr()), RRF_RT_REG_DWORD, None, Some(&mut v as *mut _ as _), Some(&mut z)) }.is_ok().then_some(v)
}
/// Fara valoare, Windows se poarta ca la inceput.
pub fn write(k: &str, n: &str, v: Option<u32>) {
    let (k, n) = (sys::wide(k), sys::wide(n));
    unsafe { let _ = match v { Some(v) => RegSetKeyValueW(HKEY_CURRENT_USER, PCWSTR(k.as_ptr()), PCWSTR(n.as_ptr()), REG_DWORD.0, Some(&v as *const _ as _), 4), None => RegDeleteKeyValueW(HKEY_CURRENT_USER, PCWSTR(k.as_ptr()), PCWSTR(n.as_ptr())) }; }
}
/// Un serviciu deschis cu drepturile cerute; manerele se inchid singure.
struct Svc(SC_HANDLE, SC_HANDLE);
impl Drop for Svc { fn drop(&mut self) { unsafe { let _ = CloseServiceHandle(self.1); let _ = CloseServiceHandle(self.0); } } }
fn svc(n: &str, how: u32) -> Option<Svc> {
    unsafe {
        let m = OpenSCManagerW(None, None, SC_MANAGER_CONNECT).ok()?;
        let n = sys::wide(n);
        match OpenServiceW(m, PCWSTR(n.as_ptr()), how) { Ok(s) => Some(Svc(m, s)), Err(_) => { let _ = CloseServiceHandle(m); None } }
    }
}
/// Porneste cu Windows? `None`: nu e pe calculatorul asta.
fn starts(n: &str) -> Option<bool> {
    let s = svc(n, SERVICE_QUERY_CONFIG)?;
    // structura si textele ei; 8 KB e cat poate avea cel mult
    let (mut b, mut z) = ([0u64; 1024], 0);
    unsafe { QueryServiceConfigW(s.1, Some(b.as_mut_ptr() as _), 8192, &mut z).ok()?; Some((*(b.as_ptr() as *const QUERY_SERVICE_CONFIGW)).dwStartType != SERVICE_DISABLED) }
}
/// Doar cu drepturi de administrator. Oprit ramane oprit si dupa repornire.
fn service(n: &str, late: bool, on: bool) -> bool {
    let Some(s) = svc(n, SERVICE_CHANGE_CONFIG | SERVICE_START | SERVICE_STOP | SERVICE_QUERY_STATUS) else { return false };
    unsafe {
        let t = if on { SERVICE_AUTO_START } else { SERVICE_DISABLED };
        if ChangeServiceConfigW(s.1, ENUM_SERVICE_TYPE(SERVICE_NO_CHANGE), t, SERVICE_ERROR(SERVICE_NO_CHANGE), None, None, None, None, None, None, None).is_err() { return false }
        if on {
            let d = SERVICE_DELAYED_AUTO_START_INFO { fDelayedAutostart: late.into() };
            let _ = ChangeServiceConfig2W(s.1, SERVICE_CONFIG_DELAYED_AUTO_START_INFO, Some(&d as *const _ as _));
            let _ = StartServiceW(s.1, None);
        } else {
            let mut q = SERVICE_STATUS::default();
            let _ = ControlService(s.1, SERVICE_CONTROL_STOP, &mut q);
            // indexul isi inchide intai fisierele
            for _ in 0..100 { if QueryServiceStatus(s.1, &mut q).is_err() || q.dwCurrentState == SERVICE_STOPPED { break } std::thread::sleep(std::time::Duration::from_millis(100)) }
        }
    }
    true
}
pub fn on(i: usize) -> bool {
    // in poze toate sunt cum vin cu Windows, iar clicurile nu schimba nimic
    if crate::demo() { return true }
    match &ALL[i] { Service(n, _) => starts(n) == Some(true), Keys(v) => !v.iter().all(|(k, n, off)| read(k, n) == Some(*off)) }
}
/// Serviciile cer acordul de administrator: le schimba o copie a noastra, iar `done` vine dupa ce termina.
pub fn set(i: usize, on: bool, done: fn()) {
    if crate::demo() { return done() }
    match &ALL[i] {
        Keys(v) => for (k, n, off) in *v { write(k, n, (!on).then_some(*off)) },
        Service(..) => { std::thread::spawn(move || { ask(&format!("--lean {i} {}", on as u8)); done() }); }
    }
}
fn ask(args: &str) {
    let (e, a) = (sys::wide(&std::env::current_exe().unwrap_or_default().to_string_lossy()), sys::wide(args));
    unsafe {
        let _ = CoInitializeEx(None, COINIT_APARTMENTTHREADED);
        let mut i = SHELLEXECUTEINFOW { cbSize: size_of::<SHELLEXECUTEINFOW>() as u32, fMask: SEE_MASK_NOCLOSEPROCESS | SEE_MASK_NOASYNC, lpVerb: w!("runas"), lpFile: PCWSTR(e.as_ptr()), lpParameters: PCWSTR(a.as_ptr()), nShow: SW_HIDE.0, ..Default::default() };
        if ShellExecuteExW(&mut i).is_ok() && !i.hProcess.is_invalid() { WaitForSingleObject(i.hProcess, 30_000); let _ = CloseHandle(i.hProcess); }
    }
}
/// Copia cu drepturi de administrator: stie doar sa porneasca sau sa opreasca serviciile din tabel.
pub fn main(a: &[String]) -> bool {
    if a.get(1).is_none_or(|x| x != "--lean") { return false }
    if let (Some(Service(n, late)), Some(on)) = (a.get(2).and_then(|x| x.parse().ok()).and_then(|i: usize| ALL.get(i)), a.get(3)) { service(n, *late, on == "1"); }
    true
}

// ---------- aplicatiile venite cu Windows ----------
/// Ce se poate scoate fara sa strice ceva. Magazinul, driverele, codecurile si conectarea Xbox ceruta de jocuri nu sunt aici.
const APPS: &[(&str, &str, &str)] = &[
    ("Clipchamp.Clipchamp", "Clipchamp", "Video editor."), ("Microsoft.Copilot", "Copilot", ""), ("Microsoft.BingNews", "News", ""), ("Microsoft.BingWeather", "Weather", ""), ("Microsoft.BingSearch", "Bing search", "Web results in the Windows search."),
    ("Microsoft.GetHelp", "Get Help", ""), ("Microsoft.Getstarted", "Tips", ""), ("Microsoft.WindowsFeedbackHub", "Feedback Hub", ""), ("Microsoft.MicrosoftOfficeHub", "Microsoft 365", "The shop window for Office, not Office itself."),
    ("Microsoft.MicrosoftSolitaireCollection", "Solitaire Collection", "With ads."), ("Microsoft.Todos", "To Do", ""), ("Microsoft.PowerAutomateDesktop", "Power Automate", ""), ("Microsoft.OutlookForWindows", "Outlook (new)", "If you read your mail somewhere else."),
    ("MSTeams", "Teams", ""), ("Microsoft.Windows.DevHome", "Dev Home", ""), ("MicrosoftCorporationII.QuickAssist", "Quick Assist", "Help from someone else over the internet."), ("MicrosoftCorporationII.MicrosoftFamily", "Family", ""), ("7EE7776C.LinkedInforWindows", "LinkedIn", ""),
    ("Microsoft.549981C3F5F10", "Cortana", ""), ("Microsoft.SkypeApp", "Skype", ""), ("Microsoft.WindowsMaps", "Maps", ""), ("Microsoft.People", "People", ""), ("Microsoft.Microsoft3DViewer", "3D Viewer", ""), ("Microsoft.MixedReality.Portal", "Mixed Reality", ""),
    ("MicrosoftWindows.Client.WebExperience", "Windows widgets", "The news board, not Abur's widgets."), ("Microsoft.YourPhone", "Phone Link", "Messages and calls from your phone."), ("Microsoft.ZuneMusic", "Media Player", "If you play music and films in something else."), ("Microsoft.WindowsSoundRecorder", "Sound Recorder", ""),
    ("Microsoft.GamingApp", "Xbox", "Keep it if you play Game Pass games."), ("Microsoft.XboxGamingOverlay", "Game Bar", "Win + G, recording and some controllers' buttons."),
];
#[derive(Clone)]
pub struct App { pub full: String, pub id: String, pub name: &'static str, pub note: &'static str }
/// Cele de pe calculatorul asta, in ordinea din tabel. Dureaza, deci se cheama de pe alt fir.
pub fn apps() -> Vec<App> {
    if crate::demo() { return [0, 1, 5, 9, 10, 26].iter().filter_map(|i| APPS.get(*i)).map(|a| App { full: a.0.into(), id: format!("{}_8wekyb3d8bbwe!App", a.0), name: a.1, note: a.2 }).collect() }
    sys::com();
    let go = || -> Result<Vec<(usize, App)>> {
        let mut v = vec![];
        for p in PackageManager::new()?.FindPackagesByUserSecurityId(&HSTRING::new())? {
            let Ok(n) = p.Id().and_then(|i| i.Name()) else { continue };
            let Some(at) = APPS.iter().position(|a| n == a.0) else { continue };
            let full = p.Id()?.FullName()?.to_string();
            let id = p.GetAppListEntries().and_then(|e| e.GetAt(0)?.AppUserModelId()).map(|s| s.to_string()).unwrap_or_default();
            v.push((at, App { full, id, name: APPS[at].1, note: APPS[at].2 }));
        }
        v.sort_by_key(|x| x.0);
        Ok(v)
    };
    go().unwrap_or_default().into_iter().map(|x| x.1).collect()
}
/// O scoate doar din contul tau; se poate pune la loc din Microsoft Store.
pub fn remove(full: &str) -> bool {
    if crate::demo() { return false }
    sys::com();
    (|| PackageManager::new()?.RemovePackageAsync(&HSTRING::from(full))?.join()?.ExtendedErrorCode()?.ok())().is_ok()
}

#[cfg(test)]
mod tests {
    use super::*;
    const K: &str = "Software\\Abur-test-lean";
    #[test] fn writes_and_forgets() {
        assert_eq!(read(K, "a"), None);
        write(K, "a", Some(0));
        assert_eq!(read(K, "a"), Some(0));
        write(K, "a", None);
        assert_eq!(read(K, "a"), None);
        unsafe { let _ = RegDeleteKeyW(HKEY_CURRENT_USER, w!("Software\\Abur-test-lean")); }
    }
    /// Doar citeste: niciun test nu schimba ceva in Windows.
    #[test] fn reads_services() {
        assert_eq!(starts("RpcSs"), Some(true));
        assert_eq!(starts("no-such-service"), None);
        // fara drepturi de administrator nu se poate schimba nimic
        for i in 0..COUNT { let _ = on(i); }
    }
    #[test] fn names_are_there_once() {
        for (i, a) in APPS.iter().enumerate() { assert!(APPS[..i].iter().all(|b| b.0 != a.0 && b.1 != a.1), "{}", a.1) }
        for a in apps() { assert!(a.full.contains('_')) }
    }
}
