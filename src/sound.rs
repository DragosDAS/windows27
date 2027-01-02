//! Volum, iesiri audio, microfon, Bluetooth si Wi-Fi. Totul se citeste doar cand deschizi panoul.
use windows::core::*;
use windows::Devices::Radios::*;
use windows::Win32::Foundation::PROPERTYKEY;
use windows::Win32::Media::Audio::Endpoints::*;
use windows::Win32::Media::Audio::*;
use windows::Win32::System::Com::*;

#[derive(Clone)]
pub struct Dev { pub id: String, pub name: String, pub on: bool }
#[derive(Clone, Default)]
pub struct Radios { pub bt: Option<bool>, pub wifi: Option<bool>, /** „Do not disturb” */ pub quiet: Option<bool>, /** a raspuns macar o data */ pub told: bool }

/// Un capat audio: boxele sau microfonul folosite acum.
pub struct End(IAudioEndpointVolume);
impl End {
    pub fn vol(&self) -> f32 { unsafe { self.0.GetMasterVolumeLevelScalar().unwrap_or(0.) } }
    pub fn mute(&self) -> bool { unsafe { self.0.GetMute().is_ok_and(|b| b.as_bool()) } }
    pub fn set(&self, v: f32) { unsafe { let _ = self.0.SetMasterVolumeLevelScalar(v.clamp(0., 1.), std::ptr::null()); if v > 0. && self.mute() { self.set_mute(false) } } }
    pub fn set_mute(&self, on: bool) { unsafe { let _ = self.0.SetMute(on, std::ptr::null()); } }
}
fn all() -> Result<IMMDeviceEnumerator> { unsafe { CoCreateInstance(&MMDeviceEnumerator, None, CLSCTX_ALL) } }
fn end(f: EDataFlow) -> Option<End> { unsafe { all().ok()?.GetDefaultAudioEndpoint(f, eConsole).ok()?.Activate(CLSCTX_ALL, None).ok().map(End) } }
pub fn out() -> Option<End> { end(eRender) }
pub fn mic() -> Option<End> { end(eCapture) }

unsafe fn id(d: &IMMDevice) -> Result<String> { let p = d.GetId()?; let s = p.to_string().unwrap_or_default(); CoTaskMemFree(Some(p.0 as _)); Ok(s) }
pub fn devs() -> Vec<Dev> {
    const NAME: PROPERTYKEY = PROPERTYKEY { fmtid: GUID::from_u128(0xa45c254e_df1c_4efd_8020_67d146a850e0), pid: 14 };
    let go = || -> Result<Vec<Dev>> {
        unsafe {
            let e = all()?;
            let now = e.GetDefaultAudioEndpoint(eRender, eConsole).and_then(|d| id(&d)).unwrap_or_default();
            let c = e.EnumAudioEndpoints(eRender, DEVICE_STATE_ACTIVE)?;
            let mut v = vec![];
            for i in 0..c.GetCount()? {
                let d = c.Item(i)?;
                let id = id(&d)?;
                let name = d.OpenPropertyStore(STGM_READ)?.GetValue(&NAME)?.to_string();
                v.push(Dev { on: id == now, id, name });
            }
            Ok(v)
        }
    };
    go().unwrap_or_default()
}
/// Schimba iesirea implicita. Windows nu are o cale documentata; toate programele de acest fel folosesc IPolicyConfig.
pub fn choose(dev: &str) -> Result<()> {
    unsafe {
        let x: IUnknown = CoCreateInstance(&GUID::from_u128(0x870af99c_171d_4f9e_af0d_e63df40c2bc9), None, CLSCTX_ALL)?;
        let mut p = std::ptr::null_mut();
        x.query(&GUID::from_u128(0xf8679f50_850a_41cf_9c72_430f290290c8), &mut p).ok()?;
        let hold = IUnknown::from_raw(p);
        type Set = unsafe extern "system" fn(*mut std::ffi::c_void, PCWSTR, i32) -> HRESULT;
        let f: Set = std::mem::transmute(*(*(p as *const *const usize)).add(13));
        let w = HSTRING::from(dev);
        for role in 0..3 { f(hold.as_raw(), PCWSTR(w.as_ptr()), role).ok()? }
        Ok(())
    }
}

// ---------- volumul fiecarei aplicatii ----------
enum Knob { End(End), One(ISimpleAudioVolume) }
/// Un program care are sunet, cu toate legaturile lui, pe orice iesire. `exe` gol: sunetele Windows; `ALL`: tot sunetul.
pub struct Voice { pub exe: String, pub name: String, pub vol: f32, pub mute: bool, knobs: Vec<Knob> }
pub const ALL: &str = "*";
impl Voice {
    pub fn set(&mut self, v: f32) {
        let v = v.clamp(0., 1.);
        for k in &self.knobs { match k { Knob::End(e) => e.set(v), Knob::One(x) => unsafe { let _ = x.SetMasterVolume(v, std::ptr::null()); } } }
        self.vol = v;
        if v > 0. && self.mute { self.set_mute(false) }
    }
    pub fn set_mute(&mut self, on: bool) {
        for k in &self.knobs { match k { Knob::End(e) => e.set_mute(on), Knob::One(x) => unsafe { let _ = x.SetMute(on, std::ptr::null()); } } }
        self.mute = on;
    }
}
/// Intai tot sunetul, apoi programele dupa nume, la urma sunetele Windows. `name`: cum se cheama un program.
pub fn voices(mut name: impl FnMut(&str) -> String) -> Vec<Voice> {
    let mut v: Vec<(Voice, bool)> = vec![];
    let mut go = || -> Result<()> {
        unsafe {
            let c = all()?.EnumAudioEndpoints(eRender, DEVICE_STATE_ACTIVE)?;
            for i in 0..c.GetCount()? {
                // o iesire care nu raspunde nu le ascunde pe celelalte
                let Ok(s) = c.Item(i).and_then(|d| d.Activate::<IAudioSessionManager2>(CLSCTX_ALL, None)).and_then(|m| m.GetSessionEnumerator()) else { continue };
                for j in 0..s.GetCount().unwrap_or(0) {
                    let Ok(x) = s.GetSession(j).and_then(|x| x.cast::<IAudioSessionControl2>()) else { continue };
                    let st = x.GetState().unwrap_or(AudioSessionStateExpired);
                    if st == AudioSessionStateExpired { continue }
                    let exe = if x.IsSystemSoundsSession() == windows::Win32::Foundation::S_OK { String::new() } else { match crate::sys::exe_of(x.GetProcessId().unwrap_or(0)) { e if e.is_empty() => continue, e => e } };
                    let Ok(k) = x.cast::<ISimpleAudioVolume>() else { continue };
                    let (vol, mute, on) = (k.GetMasterVolume().unwrap_or(1.), k.GetMute().is_ok_and(|b| b.as_bool()), st == AudioSessionStateActive);
                    match v.iter_mut().find(|o| crate::sys::same(&o.0.exe, &exe)) {
                        // se vede volumul celei care chiar canta acum
                        Some((o, was)) => { o.knobs.push(Knob::One(k)); if on && !*was { (o.vol, o.mute, *was) = (vol, mute, true) } }
                        None => { let name = if exe.is_empty() { "Windows sounds".into() } else { name(&exe) }; v.push((Voice { exe, name, vol, mute, knobs: vec![Knob::One(k)] }, on)) }
                    }
                }
            }
            Ok(())
        }
    };
    let _ = go();
    let mut v: Vec<Voice> = v.into_iter().map(|x| x.0).collect();
    v.sort_by_key(|x| (x.exe.is_empty(), x.name.to_lowercase(), x.exe.to_lowercase()));
    if let Some(e) = out() { v.insert(0, Voice { exe: ALL.into(), name: "Everything".into(), vol: e.vol(), mute: e.mute(), knobs: vec![Knob::End(e)] }) }
    v
}

// Radiourile raspund greu: se cheama numai de pe alt fir.
fn radios() -> Result<Vec<Radio>> { let _ = Radio::RequestAccessAsync()?.join()?; Ok(Radio::GetRadiosAsync()?.join()?.into_iter().collect()) }
pub fn radio() -> Radios {
    #[cfg(feature = "probe")]
    if let Some(r) = fake(|_| ()) { return r }
    let mut o = Radios { quiet: quiet(), told: true, ..Default::default() };
    for r in radios().unwrap_or_default() {
        let on = r.State().is_ok_and(|s| s == RadioState::On);
        match r.Kind() { Ok(RadioKind::Bluetooth) => o.bt = Some(on), Ok(RadioKind::WiFi) => o.wifi = Some(on), _ => {} }
    }
    o
}
pub fn radio_set(wifi: bool, on: bool) {
    #[cfg(feature = "probe")]
    if fake(|r| if wifi { r.wifi = Some(on) } else { r.bt = Some(on) }).is_some() { return }
    let k = if wifi { RadioKind::WiFi } else { RadioKind::Bluetooth };
    for r in radios().unwrap_or_default() {
        if r.Kind().is_ok_and(|x| x == k) { if let Err(e) = r.SetStateAsync(if on { RadioState::On } else { RadioState::Off }).and_then(|a| a.join()) { crate::log(&format!("radio: {e}")) } }
    }
}

/// Probele nu umbla la radiourile omului: au unele de jucarie, `ABUR_RADIO=wifi,bt,quiet` cu 0, 1 sau -.
#[cfg(feature = "probe")]
fn fake(f: impl FnOnce(&mut Radios)) -> Option<Radios> {
    static R: std::sync::Mutex<Option<Radios>> = std::sync::Mutex::new(None);
    let e = std::env::var("ABUR_RADIO").ok()?;
    let mut g = R.lock().unwrap();
    let r = g.get_or_insert_with(|| { let v: Vec<Option<bool>> = e.split(',').map(|x| (x != "-").then_some(x == "1")).collect(); Radios { wifi: v[0], bt: v[1], quiet: v[2], told: true } });
    f(r);
    Some(r.clone())
}
/// „Do not disturb” din Windows nu are nici el o cale documentata: se alege profilul, ca in setarile lui.
fn hush<T>(f: impl FnOnce(*mut std::ffi::c_void, *const usize) -> Result<T>) -> Result<T> {
    unsafe {
        let _ = CoInitializeEx(None, COINIT_MULTITHREADED);
        let x: IUnknown = CoCreateInstance(&GUID::from_u128(0xf53321fa_34f8_4b7f_b9a3_361877cb94cf), None, CLSCTX_ALL)?;
        let mut p = std::ptr::null_mut();
        x.query(&GUID::from_u128(0x6bff4732_81ec_4ffb_ae67_b6c1bc29631f), &mut p).ok()?;
        let _hold = IUnknown::from_raw(p);
        f(p, *(p as *const *const usize))
    }
}
const LOUD: PCWSTR = w!("Microsoft.QuietHoursProfile.Unrestricted");
const QUIET: PCWSTR = w!("Microsoft.QuietHoursProfile.PriorityOnly");
fn quiet() -> Option<bool> {
    hush(|p, t| unsafe {
        type Get = unsafe extern "system" fn(*mut std::ffi::c_void, *mut PWSTR) -> HRESULT;
        let (f, mut s): (Get, _) = (std::mem::transmute(*t.add(3)), PWSTR::null());
        f(p, &mut s).ok()?;
        let on = !s.is_null() && s.to_string().is_ok_and(|s| !s.ends_with(".Unrestricted"));
        CoTaskMemFree(Some(s.0 as _));
        Ok(on)
    }).ok()
}
pub fn quiet_set(on: bool) {
    #[cfg(feature = "probe")]
    if fake(|r| r.quiet = Some(on)).is_some() { return }
    let r = hush(|p, t| unsafe {
        type Put = unsafe extern "system" fn(*mut std::ffi::c_void, PCWSTR) -> HRESULT;
        let f: Put = std::mem::transmute(*t.add(4));
        f(p, if on { QUIET } else { LOUD }).ok()
    });
    if let Err(e) = r { crate::log(&format!("nu deranja: {e}")) }
}
