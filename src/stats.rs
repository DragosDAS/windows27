//! Cifre despre PC, toate luate direct din Windows.
use crate::sys;
use std::collections::HashMap;
use windows::core::*;
use windows::Wdk::Graphics::Direct3D::*;
use windows::Win32::Foundation::*;
use windows::Win32::Storage::FileSystem::GetDiskFreeSpaceExW;
use windows::Win32::System::Memory::*;
use windows::Win32::System::ProcessStatus::*;
use windows::Win32::System::Registry::*;
use windows::Win32::System::SystemInformation::*;
use windows::Win32::System::Threading::*;

/// Placa video, citita direct din nucleul Windows, ca in Task Manager. Nu incarcam driverul.
struct Gpu { h: u32, luid: LUID, segs: u32, nodes: u32, /// pe fiecare parte: cat a lucrat de la pornire, si cand am intrebat
    run: Vec<(i64, u64)>, /// cat a lucrat fiecare parte
    each: Vec<f32>, /// in cate secunde a adunat ce are nou, de cand s-au numarat programele; 0 daca n-are nimic nou
    span: Vec<f32>, turn: u32 }
/// Ce scrie pe placa si in driver.
#[derive(Default, Debug)]
pub struct Card { pub name: String, pub bios: String, pub driver: String, pub date: String, pub bus: u32, /// folderul driverului
    pub dir: String, /// numele partilor, in aceeasi ordine ca `Stats::engines`
    pub parts: Vec<String> }
#[derive(Default, Clone, Debug)]
pub struct CardNow { /// in MHz
    pub core: u32, pub mem: u32, pub fan: u32, /// la suta din cat are voie
    pub power: f32 }
impl Gpu {
    unsafe fn ask(luid: LUID, t: D3DKMT_QUERYSTATISTICS_TYPE, id: u32) -> Option<D3DKMT_QUERYSTATISTICS> {
        let mut q = D3DKMT_QUERYSTATISTICS { Type: t, AdapterLuid: luid, ..Default::default() };
        *(&mut q.Anonymous as *mut _ as *mut u32) = id;
        let p: *mut D3DKMT_QUERYSTATISTICS = &mut q;
        D3DKMTQueryStatistics(p).is_ok().then(|| std::ptr::read_volatile(p))
    }
    unsafe fn mem(luid: LUID, segs: u32) -> (f32, f32) { Self::space(luid, segs, false) }
    /// `shared`: cat imprumuta din memoria PC-ului.
    unsafe fn space(luid: LUID, segs: u32, shared: bool) -> (f32, f32) {
        let (mut used, mut all) = (0, 0);
        for i in 0..segs {
            if let Some(q) = Self::ask(luid, D3DKMT_QUERYSTATISTICS_SEGMENT, i) {
                let s = q.QueryResult.SegmentInformation;
                // unele zone nu au limita, deci nu spun nimic
                if (s.Aperture != 0) == shared && s.CommitLimit < 1 << 46 { used += s.BytesResident; all += s.CommitLimit }
            }
        }
        (used as f32 / G, all as f32 / G)
    }
    fn best() -> Option<Gpu> {
        unsafe {
            let mut a = [D3DKMT_ADAPTERINFO::default(); 16];
            let mut e = D3DKMT_ENUMADAPTERS2 { NumAdapters: 16, pAdapters: a.as_mut_ptr() };
            if D3DKMTEnumAdapters2(&mut e).is_err() { return None }
            a[..e.NumAdapters as usize].iter().filter_map(|a| {
                let i = Self::ask(a.AdapterLuid, D3DKMT_QUERYSTATISTICS_ADAPTER, 0)?.QueryResult.AdapterInformation;
                Some((Self::mem(a.AdapterLuid, i.NbSegments).1, Gpu { h: a.hAdapter, luid: a.AdapterLuid, segs: i.NbSegments, nodes: i.NodeCount, run: vec![(0, 0); i.NodeCount as usize], each: vec![0.; i.NodeCount as usize], span: vec![0.; i.NodeCount as usize], turn: 0 }))
            }).max_by(|a, b| a.0.total_cmp(&b.0)).filter(|x| x.0 > 0.4).map(|x| x.1)
        }
    }
    /// Cat a lucrat fiecare parte a placii pentru un program. `old`: ce stiam; partile care n-au lucrat deloc nu se mai intreaba.
    unsafe fn of(&self, p: HANDLE, old: Option<&[i64]>) -> Vec<i64> {
        (0..self.nodes).map(|i| {
            if let Some(v) = old.and_then(|o| o.get(i as usize)).filter(|_| self.span[i as usize] == 0.) { return *v }
            let mut q = D3DKMT_QUERYSTATISTICS { Type: D3DKMT_QUERYSTATISTICS_PROCESS_NODE, AdapterLuid: self.luid, hProcess: p, ..Default::default() };
            *(&mut q.Anonymous as *mut _ as *mut u32) = i;
            let p: *mut D3DKMT_QUERYSTATISTICS = &mut q;
            if D3DKMTQueryStatistics(p).is_ok() { std::ptr::read_volatile(p).QueryResult.ProcessNodeInformation.RunningTime } else { 0 }
        }).collect()
    }
    unsafe fn info<T>(&self, t: KMTQUERYADAPTERINFOTYPE, mut p: T) -> Option<T> {
        let mut q = D3DKMT_QUERYADAPTERINFO { hAdapter: self.h, Type: t, pPrivateDriverData: &mut p as *mut _ as _, PrivateDriverDataSize: size_of::<T>() as u32 };
        D3DKMTQueryAdapterInfo(&mut q).is_ok().then_some(p)
    }
    fn card(&self) -> Card {
        let s = |w: &[u16]| String::from_utf16_lossy(&w[..w.iter().position(|c| *c == 0).unwrap_or(w.len())]).trim().to_string();
        unsafe {
            let i = self.info(KMTQAITYPE_ADAPTERREGISTRYINFO, D3DKMT_ADAPTERREGISTRYINFO { AdapterString: [0; 260], BiosString: [0; 260], DacType: [0; 260], ChipType: [0; 260] });
            let (name, bios) = i.map_or_else(Default::default, |i| (s(&i.AdapterString), s(&i.BiosString)));
            let parts = (0..self.nodes).map(|n| {
                let Some(m) = self.info(KMTQAITYPE_NODEMETADATA, D3DKMT_NODEMETADATA { NodeOrdinalAndAdapterIndex: n, ..Default::default() }) else { return String::new() };
                let (k, f) = (m.NodeData.EngineType, m.NodeData.FriendlyName);
                let f = s(&f);
                if !f.is_empty() { return f }
                match k { DXGK_ENGINE_TYPE_3D => "3D", DXGK_ENGINE_TYPE_COPY => "Copy", DXGK_ENGINE_TYPE_VIDEO_DECODE => "Video decode", DXGK_ENGINE_TYPE_VIDEO_ENCODE => "Video encode", DXGK_ENGINE_TYPE_VIDEO_PROCESSING => "Video processing", _ => "Other" }.into()
            }).collect();
            let (driver, date, dir) = driver(&name);
            Card { name, bios, driver, date, dir, bus: self.info(KMTQAITYPE_ADAPTERADDRESS, D3DKMT_ADAPTERADDRESS::default()).map_or(u32::MAX, |a| a.BusNumber), parts }
        }
    }
    fn now(&self) -> CardNow {
        unsafe {
            let p = self.info(KMTQAITYPE_ADAPTERPERFDATA, D3DKMT_ADAPTER_PERFDATA::default()).unwrap_or_default();
            let n = self.info(KMTQAITYPE_NODEPERFDATA, D3DKMT_NODE_PERFDATA::default()).unwrap_or_default();
            CardNow { core: (n.Frequency / 1_000_000) as u32, mem: (p.MemoryFrequency / 1_000_000) as u32, fan: p.FanRPM, power: p.Power as f32 / 1000. }
        }
    }
    /// (ocupare, temperatura, memorie). `whole`: cineva se uita la fiecare parte in parte.
    fn read(&mut self, whole: bool) -> (f32, u32, (f32, f32)) {
        unsafe {
            self.turn += 1;
            for i in 0..self.nodes as usize {
                // fiecare intrebare trece prin driver si tine o treime de milisecunda: partile care lucreaza le intrebam mereu,
                // cele care dorm pe rand, iar cele care n-au lucrat niciodata si mai rar
                let (was, at) = self.run[i];
                let nap = if self.turn <= 2 || self.each[i] > 0. { 1 } else if was == 0 { 12 } else if whole { 1 } else { 3 };
                if (self.turn + i as u32) % nap != 0 { continue }
                let Some(q) = Self::ask(self.luid, D3DKMT_QUERYSTATISTICS_NODE, i as u32) else { continue };
                let (a, now) = (q.QueryResult.NodeInformation.GlobalInformation.RunningTime, crate::app::tick());
                if at != 0 {
                    let dt = (now - at).max(1) as f32 / 1000.;
                    if a > was { self.span[i] = self.span[i].max(dt) }
                    self.each[i] = ((a - was) as f32 / dt / 1e7).clamp(0., 1.);
                }
                self.run[i] = (a, now);
            }
            let busy = self.each.iter().copied().fold(0., f32::max);
            let p = self.info(KMTQAITYPE_ADAPTERPERFDATA, D3DKMT_ADAPTER_PERFDATA::default()).unwrap_or_default();
            (busy, p.Temperature / 10, Self::mem(self.luid, self.segs))
        }
    }
}

#[derive(Default)]
pub struct Stats {
    pub cpu: f32, /** cat de cald e procesorul; 0 cand nu stie nimeni */ pub hot: u32, pub gpu: f32, pub temp: u32, pub vram: (f32, f32), pub ram: (f32, f32), /// litera, cat e ocupat si cat are, pentru cele alese
    pub disks: Vec<(char, f32, f32)>,
    pub hcpu: Vec<f32>, pub hgpu: Vec<f32>, pub top: Vec<(String, f32)>,
    /// cineva se uita la fiecare parte a placii video
    pub whole: bool, /// nimeni nu se uita la placa video, deci nici n-o intrebam
    pub blind: bool,
    last: (u64, u64), nv: Option<Gpu>, tried: bool,
}
const G: f32 = 1073741824.;
impl Stats {
    /// Cifrele de acum, fara legatura cu placa video; bune de trimis intre fire.
    pub fn copy(&self) -> Stats { Stats { cpu: self.cpu, hot: self.hot, gpu: self.gpu, temp: self.temp, vram: self.vram, ram: self.ram, disks: self.disks.clone(), hcpu: self.hcpu.clone(), hgpu: self.hgpu.clone(), ..Default::default() } }
    /// Nimic daca nu avem voie sa intrebam despre programul asta. `old`: raspunsul de data trecuta.
    pub fn gpu_of(&self, pid: u32, old: Option<&[i64]>) -> Option<Vec<i64>> {
        unsafe {
            let (n, p) = (self.nv.as_ref()?, OpenProcess(PROCESS_QUERY_INFORMATION, false, pid).ok()?);
            let v = n.of(p, old);
            let _ = CloseHandle(p);
            Some(v)
        }
    }
    /// In cate secunde a adunat fiecare parte a placii ce are nou.
    pub fn spans(&self) -> &[f32] { self.nv.as_ref().map_or(&[], |n| &n.span) }
    /// Programele au fost numarate: de aici incolo strangem iar ce e nou.
    pub fn counted(&mut self) { if let Some(n) = &mut self.nv { n.span.fill(0.) } }
    pub fn has_gpu(&self) -> bool { self.nv.is_some() }
    pub fn engines(&self) -> &[f32] { self.nv.as_ref().map_or(&[], |n| &n.each) }
    /// Cat imprumuta placa video din memoria PC-ului, si cat are voie.
    pub fn shared(&self) -> (f32, f32) { self.nv.as_ref().map_or((0., 0.), |n| unsafe { Gpu::space(n.luid, n.segs, true) }) }
    pub fn card(&self) -> Option<Card> { self.nv.as_ref().map(|n| n.card()) }
    pub fn card_now(&self) -> CardNow { self.nv.as_ref().map(|n| n.now()).unwrap_or_default() }
    pub fn sample(&mut self, top: bool) {
        if !self.tried { self.tried = true; self.nv = Gpu::best() }
        unsafe {
            let (mut i, mut k, mut u) = (FILETIME::default(), FILETIME::default(), FILETIME::default());
            if GetSystemTimes(Some(&mut i), Some(&mut k), Some(&mut u)).is_ok() {
                let t = |f: FILETIME| (f.dwHighDateTime as u64) << 32 | f.dwLowDateTime as u64;
                let now = (t(i), t(k) + t(u));
                let (di, da) = (now.0 - self.last.0, now.1 - self.last.1);
                if self.last.1 != 0 && da > 0 { self.cpu = (1. - di as f32 / da as f32).clamp(0., 1.) }
                self.last = now;
            }
            self.hot = heat().unwrap_or(0);
            let mut m = MEMORYSTATUSEX { dwLength: size_of::<MEMORYSTATUSEX>() as u32, ..Default::default() };
            if GlobalMemoryStatusEx(&mut m).is_ok() { self.ram = ((m.ullTotalPhys - m.ullAvailPhys) as f32 / G, m.ullTotalPhys as f32 / G) }
            if let Some(n) = self.nv.as_mut().filter(|_| !self.blind) { (self.gpu, self.temp, self.vram) = n.read(self.whole) }
        }
        for (h, v) in [(&mut self.hcpu, self.cpu), (&mut self.hgpu, self.gpu)].into_iter().take(2 - self.blind as usize) {
            if h.len() >= 45 { h.remove(0); }
            h.push(v);
        }
        if top { self.top = busiest() }
    }
}
impl Stats {
    /// Discurile alese in `see`. Cel scos din calculator nu mai are rand, dar ramane ales.
    pub fn drives(&mut self, see: i32) { self.disks = (0..26).filter(|i| see & 8 << i != 0).filter_map(|i| { let l = (b'A' + i) as char; space(l).map(|s| (l, s.0, s.1)) }).collect() }
}
/// Cat de cald e procesorul. Windows n-o spune, iar cititul direct cere un driver si drepturi de administrator. MSI
/// Afterburner o citeste oricum si o lasa intr-o memorie pe care o poate vedea orice program, deci o luam de acolo.
fn heat() -> Option<u32> {
    if crate::demo() { return Some(61) }
    unsafe {
        #[cfg(feature = "probe")]
        let name = sys::wide(&std::env::var("ABUR_CALD").unwrap_or("MAHMSharedMemory".into()));
        #[cfg(not(feature = "probe"))]
        let name = sys::wide("MAHMSharedMemory");
        let m = Owned::new(OpenFileMappingW(FILE_MAP_READ.0, false, PCWSTR(name.as_ptr())).ok()?);
        let p = MapViewOfFile(*m, FILE_MAP_READ, 0, 0, 0);
        if p.Value.is_null() { return None }
        let mut i = MEMORY_BASIC_INFORMATION::default();
        let n = if VirtualQuery(Some(p.Value), &mut i, size_of_val(&i)) > 0 { i.RegionSize } else { 0 };
        let now = std::time::SystemTime::now().duration_since(std::time::UNIX_EPOCH).map_or(0, |t| t.as_secs() as i64);
        // el scrie in ea chiar acum, deci citim octet cu octet, fara sa presupunem ca sta pe loc
        let t = warm(&|at| (at + 4 <= n).then(|| std::ptr::read_unaligned((p.Value as *const u8).add(at) as *const u32)), now);
        let _ = UnmapViewOfFile(p);
        t
    }
}
/// Citeste lista lui Afterburner: un antet (semn, versiune, cat are, cate randuri, cat are un rand, cand), apoi randurile.
/// Fiecare incepe cu cinci nume de cate 260 de octeti, apoi valoarea; al saselea numar de dupa nume spune ce masoara.
fn warm(at: &dyn Fn(usize) -> Option<u32>, now: i64) -> Option<u32> {
    const HEAD: usize = 24;
    const VALUE: usize = 1300;
    const WHAT: usize = 1320;
    const CPU: u32 = 0x80;
    if at(0)? != 0x4D41_484D || at(4)? < 0x2_0000 { return None }
    let (head, rows, size) = (at(8)? as usize, at(12)?.min(512) as usize, at(16)? as usize);
    // ramasa de la unul care nu mai masoara
    if head < HEAD || size < WHAT + 4 || size > 1 << 16 || (now - at(20)? as i64).abs() > 30 { return None }
    (0..rows).filter_map(|i| { let a = head + i * size; (at(a + WHAT)? == CPU).then(|| at(a + VALUE)).flatten() }).map(f32::from_bits)
        .filter(|t| (1. ..150.).contains(t)).max_by(f32::total_cmp).map(|t| t.round() as u32)
}
/// Cat e ocupat si cat are un disc, in GB.
fn space(l: char) -> Option<(f32, f32)> {
    // in poze si in probe, doua discuri inventate
    if crate::demo() { return match l { 'C' => Some((719., 931.)), 'D' => Some((1240., 1863.)), _ => None } }
    let (mut free, mut tot) = (0, 0);
    unsafe { GetDiskFreeSpaceExW(PCWSTR(sys::wide(&format!("{l}:\\")).as_ptr()), Some(&mut free), Some(&mut tot), None).ok()? };
    (tot > 0).then_some(((tot - free) as f32 / G, tot as f32 / G))
}
/// Tot ce poate arata widgetul: bitul din `S::See` si numele.
pub fn sights() -> Vec<(i32, String)> {
    let mut v: Vec<(i32, String)> = [(1, "CPU"), (2, "GPU"), (4, "RAM")].map(|x| (x.0, x.1.into())).into();
    let mut all: Vec<char> = if crate::demo() { vec!['C', 'D'] } else { crate::tools::drives().iter().filter_map(|p| p.to_str()?.chars().next()).filter(char::is_ascii_uppercase).collect() };
    all.dedup();
    v.extend(all.into_iter().filter(|l| space(*l).is_some()).map(|l| (8 << (l as u8 - b'A'), format!("Drive {l}"))));
    v
}
/// Pune sau scoate un rand. Ultimul din cele care se vad ramane: un widget gol nu spune nimic.
pub fn flip(see: i32, bit: i32, all: &[(i32, String)]) -> i32 { let v = see ^ bit; if all.iter().any(|a| v & a.0 != 0) { v } else { see } }
/// "3-22-2024" sau "03/22/2024", scris pe intelesul tuturor.
pub fn day(s: &str) -> String {
    let p: Vec<usize> = s.split(['-', '/']).filter_map(|x| x.parse().ok()).collect();
    let m = ["Jan", "Feb", "Mar", "Apr", "May", "Jun", "Jul", "Aug", "Sep", "Oct", "Nov", "Dec"];
    if let [a, b, c] = p[..] { if let Some(m) = m.get(a.wrapping_sub(1)) { return format!("{b} {m} {c}") } }
    s.into()
}
/// (versiunea driverului, de cand e, folderul lui), din registru.
fn driver(name: &str) -> (String, String, String) {
    for i in 0..32 {
        let k = sys::wide(&format!("SYSTEM\\CurrentControlSet\\Control\\Class\\{{4d36e968-e325-11ce-bfc1-08002be10318}}\\{i:04}"));
        let get = |v: PCWSTR| {
            let (mut b, mut n) = ([0u16; 1024], 2048);
            unsafe { RegGetValueW(HKEY_LOCAL_MACHINE, PCWSTR(k.as_ptr()), v, RRF_RT_REG_SZ | RRF_RT_REG_MULTI_SZ, None, Some(b.as_mut_ptr() as _), Some(&mut n)).is_ok().then(|| PCWSTR(b.as_ptr()).to_string().unwrap_or_default()) }
        };
        if get(w!("DriverDesc")).as_deref() != Some(name) { continue }
        let v = get(w!("DriverVersion")).unwrap_or_default();
        // NVIDIA isi scrie numarul in ultimele cinci cifre: 32.0.15.6094 e 560.94
        let d: String = v.chars().filter(|c| c.is_ascii_digit()).collect();
        let v = if name.contains("NVIDIA") && d.len() > 5 { let d = &d[d.len() - 5..]; format!("{}.{}", &d[..3], &d[3..]) } else { v };
        let date = get(w!("DriverDate")).unwrap_or_default();
        let dir = get(w!("UserModeDriverName")).and_then(|p| p.rsplit_once('\\').map(|p| p.0.to_string())).unwrap_or_default();
        return (v, day(&date), dir);
    }
    Default::default()
}
fn busiest() -> Vec<(String, f32)> {
    let mut ids = [0u32; 2048];
    let mut n = 0;
    let mut by: HashMap<String, f32> = HashMap::new();
    unsafe {
        if EnumProcesses(ids.as_mut_ptr(), size_of_val(&ids) as u32, &mut n).is_err() { return vec![] }
        for &pid in &ids[..n as usize / 4] {
            let Ok(p) = OpenProcess(PROCESS_QUERY_LIMITED_INFORMATION, false, pid) else { continue };
            let mut c = PROCESS_MEMORY_COUNTERS::default();
            let ok = GetProcessMemoryInfo(p, &mut c, size_of_val(&c) as u32).is_ok();
            let _ = CloseHandle(p);
            if ok && c.WorkingSetSize > 40 << 20 { *by.entry(crate::apps::exe_name(&sys::exe_of(pid))).or_default() += c.WorkingSetSize as f32 / G }
        }
    }
    let mut v: Vec<_> = by.into_iter().filter(|x| !x.0.is_empty()).collect();
    v.sort_by(|a, b| b.1.total_cmp(&a.1));
    v.truncate(4);
    v
}

#[cfg(test)]
mod tests {
    use super::*;
    #[test] fn reads_the_processors_heat() {
        let row = |what: u32, v: f32| { let mut r = vec![0u8; 1324]; r[1300..1304].copy_from_slice(&v.to_le_bytes()); r[1320..1324].copy_from_slice(&what.to_le_bytes()); r };
        let list = |rows: &[Vec<u8>]| { let mut b: Vec<u8> = [0x4D41_484D, 0x2_0000, 32, rows.len() as u32, 1324, 1000, 0, 0].iter().flat_map(|x: &u32| x.to_le_bytes()).collect(); rows.iter().for_each(|r| b.extend(r)); b };
        let ask = |b: &[u8], now| warm(&|at| Some(u32::from_le_bytes(b.get(at..at + 4)?.try_into().ok()?)), now);
        let b = list(&[row(0, 52.), row(0x80, 43.75), row(0x80, 47.5), row(0x90, 99.)]);
        assert_eq!(ask(&b, 1001), Some(48));
        // veche, taiata, goala, sau cu „nu stiu” in loc de cifra
        assert_eq!((ask(&b, 1100), ask(&b[..100], 1001), ask(&[], 1001)), (None, None, None));
        assert_eq!(ask(&list(&[row(0x80, f32::MAX), row(0, 52.)]), 1001), None);
    }
    #[test] fn the_last_row_stays() {
        let all = [(1, "CPU".to_string()), (2, "GPU".into()), (32, "Drive C".into())];
        assert_eq!(flip(39, 2, &all), 37);
        assert_eq!(flip(1, 32, &all), 33);
        // nici cand ramane ales doar un disc care nu mai e aici
        assert_eq!((flip(1, 1, &all), flip(1 | 64, 1, &all)), (1, 65));
    }
}
