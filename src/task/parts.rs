//! Din ce e facut PC-ul si cat lucreaza fiecare bucata: procesor, placa video, memorie, discuri, retea.
//! Ce nu se schimba se citeste o data; ce costa (viteza procesorului, driverul placii video) doar cat ai pagina deschisa.
use crate::stats::{day, Card, CardNow, Stats};
use crate::sys::wide;
use core::ffi::c_void;
use std::sync::Arc;
use std::time::Instant;
use windows::core::*;
use windows::Win32::Foundation::*;
use windows::Win32::Storage::FileSystem::*;
use windows::Win32::System::LibraryLoader::*;
use windows::Win32::System::Power::GetDevicePowerState;
use windows::Win32::System::ProcessStatus::*;
use windows::Win32::System::Registry::*;
use windows::Win32::System::SystemInformation::*;
use windows::Win32::System::Threading::*;

/// cate secunde tine minte un grafic
pub const KEEP: usize = 60;
fn push(h: &mut Vec<f32>, v: f32) { if h.len() >= KEEP { h.remove(0); } h.push(v) }

#[derive(Default, Clone)]
pub struct Line { pub v: f32, pub h: Vec<f32> }
impl Line { fn add(&mut self, v: f32) { self.v = v; push(&mut self.h, v) } }

// ---------- ce nu se schimba ----------
pub struct Core { /// nucleu economic, la procesoarele cu doua feluri de nuclee
    pub eco: bool, pub on: Vec<usize> }
#[derive(Default)]
pub struct Cpu { pub name: String, pub model: String, pub socket: String, pub base: u32, pub packs: usize, pub cores: Vec<Core>, pub cache: [u64; 3], pub virt: bool, pub board: String, pub bios: String }
#[derive(Default)]
pub struct Stick { pub slot: String, /// 0 inseamna loc gol
    pub size: u64, pub kind: &'static str, pub form: &'static str, pub mhz: u32, pub rated: u32, pub maker: String, pub part: String, pub volt: u32 }
#[derive(Default)]
pub struct Ram { pub sticks: Vec<Stick>, pub max: u64, pub ecc: bool, pub installed: u64, pub channels: usize }
#[derive(Default)]
pub struct Fixed { pub cpu: Cpu, pub ram: Ram, pub card: Option<Card> }

pub struct Vol { pub letter: char, pub name: String, pub all: u64, pub free: u64 }
pub struct Disk { pub id: u32, pub name: String, pub kind: &'static str, pub bus: &'static str, pub size: u64, pub vols: Vec<Vol> }

// ---------- ce se schimba mereu ----------
#[derive(Default, Clone)]
pub struct Perf { pub procs: u32, pub threads: u32, pub handles: u32, pub commit: u64, pub limit: u64, pub cached: u64, pub paged: u64, pub fixed: u64 }
#[derive(Default, Clone)]
pub struct DiskNow { pub id: u32, pub busy: Line, pub read: f32, pub write: f32, pub hread: Vec<f32>, pub hwrite: Vec<f32>, /// cat dureaza o cerere, in milisecunde
    pub wait: f32, pub temp: Option<i32>, was: [i64; 7] }
#[derive(Default, Clone)]
pub struct Net { pub name: String, pub what: String, pub ip: String, pub wifi: bool, pub up: bool, pub speed: u64, pub down: f32, pub sent: f32, pub hdown: Vec<f32>, pub hsent: Vec<f32>, pub total: (u64, u64), id: u64, seen: bool, fresh: bool }
/// Ce stie doar driverul NVIDIA; se citeste numai cat te uiti la pagina placii.
#[derive(Default, Clone)]
pub struct Nv { pub watts: f32, pub most: f32, pub cores: u32, pub pcie: (u32, u32), pub pcie_max: (u32, u32), pub core: u32, pub core_max: u32, pub mem: u32, pub bios: String, pub bus: u32, pub fan: Option<u32> }

#[derive(Default, Clone)]
pub struct Live {
    pub fixed: Arc<Fixed>, pub disks: Arc<Vec<Disk>>,
    /// pe fiecare fir de executie al procesorului
    pub threads: Vec<Line>, pub mhz: Vec<f32>, pub speed: f32, pub perf: Perf, pub hram: Vec<f32>,
    pub engines: Vec<Line>, pub hvram: Vec<f32>, pub shared: (f32, f32), pub hshared: Vec<f32>, pub card: CardNow, pub nv: Option<Nv>,
    pub io: Vec<DiskNow>, pub nets: Vec<Net>,
    /// toate discurile si toate placile de retea la un loc, pentru cartonasele de sus
    pub busy: f32, pub disk: f32, pub down: f32, pub up: f32, pub hdisk: Vec<f32>, pub hnet: Vec<f32>,
}
#[derive(Clone, Copy, PartialEq)]
pub enum Look { Cpu, Gpu, Disk, Else }

/// Tine numaratorile dintre o secunda si alta.
#[derive(Default)]
pub struct Meter { pub now: Live, cpu: Vec<[i64; 2]>, pace: Option<Speed>, nv: Option<Nvml>, no_nv: bool, at: Option<Instant>, slow: Option<Instant>, warm: Option<Instant>, /// cand am citit toata lista placilor de retea
    scan: Option<Instant>, ready: bool }

#[link(name = "ntdll", kind = "raw-dylib")]
extern "system" {
    fn NtQuerySystemInformation(class: i32, out: *mut c_void, n: u32, need: *mut u32) -> i32;
    fn NtPowerInformation(what: i32, i: *const c_void, n: u32, out: *mut c_void, m: u32) -> i32;
}
#[link(name = "kernel32", kind = "raw-dylib")]
extern "system" { fn DeviceIoControl(h: HANDLE, code: u32, i: *const c_void, n: u32, o: *mut c_void, m: u32, got: *mut u32, late: *mut c_void) -> BOOL; }
#[link(name = "iphlpapi", kind = "raw-dylib")]
extern "system" { fn GetIfTable2(t: *mut *mut u8) -> u32; fn GetIfEntry2(r: *mut u8) -> u32; fn FreeMibTable(t: *const u8); fn GetIpAddrTable(t: *mut u32, n: *mut u32, sort: BOOL) -> u32; }

impl Meter {
    /// `ram`: cata memorie e ocupata, din `Stats`.
    pub fn sample(&mut self, st: &Stats) {
        let dt = self.at.replace(Instant::now()).map_or(0., |t| t.elapsed().as_secs_f32());
        self.threads();
        self.perf();
        push(&mut self.now.hram, st.ram.0 / st.ram.1.max(1.));
        let e = st.engines();
        self.now.engines.resize(e.len(), Line::default());
        for (l, v) in self.now.engines.iter_mut().zip(e) { l.add(*v) }
        push(&mut self.now.hvram, st.vram.0 / st.vram.1.max(0.1));
        self.now.shared = st.shared();
        let s = self.now.shared;
        push(&mut self.now.hshared, s.0 / s.1.max(0.1));
        self.disks(dt);
        self.nets(dt);
        if !std::mem::replace(&mut self.ready, true) { self.now.fixed = Arc::new(Fixed { cpu: cpu(), ram: ram(), card: st.card() }) }
    }
    /// Ce cere doar pagina deschisa.
    pub fn more(&mut self, st: &Stats, look: Look) {
        if look == Look::Disk && self.slow.is_none_or(|t| t.elapsed().as_secs() >= 10) {
            self.slow = Some(Instant::now());
            let n = &mut self.now;
            n.disks = Arc::new(disks(&n.io.iter().map(|d| d.id).collect::<Vec<_>>()));
            // un hard disk raspunde greu la intrebarea asta, iar temperatura se schimba incet
            if self.warm.is_none_or(|t| t.elapsed().as_secs() >= 30) { self.warm = Some(Instant::now()); for d in &mut n.io { d.temp = heat(d.id) } }
        }
        if look == Look::Cpu { if self.pace.is_none() { self.pace = Speed::new() } if let Some(p) = &mut self.pace { (self.now.speed, self.now.mhz) = p.read(self.now.threads.len()) } } else if self.pace.take().is_some() { self.now.mhz.clear(); self.now.speed = 0. }
        if look == Look::Gpu {
            self.now.card = st.card_now();
            if self.nv.is_none() && !self.no_nv { self.nv = self.now.fixed.card.as_ref().filter(|c| c.name.contains("NVIDIA")).and_then(Nvml::new); self.no_nv = self.nv.is_none() }
            self.now.nv = self.nv.as_ref().map(|n| n.read());
        } else { self.nv = None }
    }
    fn threads(&mut self) {
        let mut b = [[0i64; 6]; 256];
        let mut n = 0;
        unsafe { if NtQuerySystemInformation(8, b.as_mut_ptr() as _, size_of_val(&b) as u32, &mut n) < 0 { return } }
        // timp liber, apoi nucleu (cu cel liber cu tot) si programe
        let v: Vec<[i64; 2]> = b[..n as usize / 48].iter().map(|x| [x[0], x[1] + x[2]]).collect();
        self.now.threads.resize(v.len(), Line::default());
        if self.cpu.len() == v.len() {
            for ((a, b), l) in v.iter().zip(&self.cpu).zip(&mut self.now.threads) { let all = a[1] - b[1]; if all > 0 { l.add((1. - (a[0] - b[0]) as f32 / all as f32).clamp(0., 1.)) } }
        }
        self.cpu = v;
    }
    fn perf(&mut self) {
        let mut p = PERFORMANCE_INFORMATION { cb: size_of::<PERFORMANCE_INFORMATION>() as u32, ..Default::default() };
        if unsafe { GetPerformanceInfo(&mut p, p.cb) }.is_err() { return }
        let b = |v: usize| v as u64 * p.PageSize as u64;
        self.now.perf = Perf { procs: p.ProcessCount, threads: p.ThreadCount, handles: p.HandleCount, commit: b(p.CommitTotal), limit: b(p.CommitLimit), cached: b(p.SystemCache), paged: b(p.KernelPaged), fixed: b(p.KernelNonpaged) }
    }
    fn disks(&mut self, dt: f32) {
        let n = &mut self.now;
        let (mut seen, mut all, mut top) = (vec![], 0., 0f32);
        // deschise doar cat intrebam: altfel un disc pe USB nu s-ar mai putea scoate in siguranta
        for id in 0..24 {
            let Some(h) = Dev::open(&format!("\\\\.\\PhysicalDrive{id}")) else { continue };
            seen.push(id);
            let i = n.io.iter().position(|d| d.id == id).unwrap_or_else(|| { n.io.push(DiskNow { id, ..Default::default() }); n.io.len() - 1 });
            let d = &mut n.io[i];
            // DISK_PERFORMANCE: 0 citit, 8 scris, 16 si 24 timpul lor, 32 timp liber, 40 si 44 cate cereri, 56 ora
            let mut b = [0i64; 11];
            if h.ask(0x70020, &[], &mut b) < 64 { continue }
            let now = [b[0], b[1], b[2] + b[3], b[4], (b[5] & 0xFFFF_FFFF) + (b[5] >> 32 & 0xFFFF_FFFF), b[7], 1];
            let was = std::mem::replace(&mut d.was, now);
            if was[6] == 0 || now[5] <= was[5] || dt <= 0. { continue }
            let g = |i: usize| (now[i] - was[i]).max(0) as f32;
            d.busy.add((1. - g(3) / g(5)).clamp(0., 1.));
            (d.read, d.write, d.wait) = (g(0) / dt, g(1) / dt, if g(4) > 0. { g(2) / g(4) / 1e4 } else { 0. });
            push(&mut d.hread, d.read); push(&mut d.hwrite, d.write);
            all += d.read + d.write; top = top.max(d.busy.v);
        }
        n.io.retain(|d| seen.contains(&d.id));
        n.io.sort_by_key(|d| d.id);
        (n.disk, n.busy) = (all, top);
        push(&mut n.hdisk, top);
        if n.disks.iter().map(|d| d.id).ne(seen.iter().copied()) { n.disks = Arc::new(disks(&seen)); self.warm = None }
    }
    fn nets(&mut self, dt: f32) {
        let n = &mut self.now;
        unsafe {
            // Lista intreaga si adresele vin greu, si aproape niciodata nu se schimba: intre timp intrebam doar placile stiute.
            // Cand una se conecteaza, pleaca sau dispare, citim iar tot.
            let whole = self.scan.is_none_or(|t| t.elapsed().as_secs() >= 10) || !n.nets.iter_mut().all(|x| {
                let (mut b, up) = ([0u64; ROW / 8], x.up);
                b[0] = x.id;
                GetIfEntry2(b.as_mut_ptr() as _) == 0 && { x.fill(b.as_ptr() as _, dt); x.up == up }
            });
            if whole {
                self.scan = Some(Instant::now());
                let mut t = std::ptr::null_mut();
                if GetIfTable2(&mut t) != 0 { return }
                let ips = ips();
                n.nets.iter_mut().for_each(|x| x.seen = false);
                for i in 0..(t as *const u32).read() as usize {
                    let p = t.add(8 + i * ROW);
                    if *p.add(1152) & 1 == 0 { continue } // doar placi adevarate
                    let (id, at) = ((p as *const u64).read(), (p.add(8) as *const u32).read());
                    let k = n.nets.iter().position(|x| x.id == id).unwrap_or_else(|| { n.nets.push(Net { id, ..Default::default() }); n.nets.len() - 1 });
                    let x = &mut n.nets[k];
                    x.fill(p, dt);
                    x.seen = true;
                    x.ip = ips.iter().find(|a| a.1 == at).map(|a| a.0.clone()).unwrap_or_default();
                }
                FreeMibTable(t);
                n.nets.retain(|x| x.seen);
            }
        }
        for x in &mut n.nets { push(&mut x.hdown, x.down); push(&mut x.hsent, x.sent); x.fresh = false }
        n.nets.sort_by(|a, b| b.up.cmp(&a.up).then_with(|| a.name.cmp(&b.name)));
        (n.down, n.up) = n.nets.iter().filter(|x| x.up).fold((0., 0.), |a, x| (a.0 + x.down, a.1 + x.sent));
        push(&mut n.hnet, n.down + n.up);
    }
}
/// MIB_IF_ROW2
const ROW: usize = 1352;
impl Net {
    unsafe fn fill(&mut self, p: *const u8, dt: f32) {
        // deja citita in secunda asta
        if std::mem::replace(&mut self.fresh, true) { return }
        let (u4, u8_) = (|o: usize| (p.add(o) as *const u32).read(), |o: usize| (p.add(o) as *const u64).read());
        let s = |o: usize| { let w = std::slice::from_raw_parts(p.add(o) as *const u16, 256); String::from_utf16_lossy(&w[..w.iter().position(|c| *c == 0).unwrap_or(0)]) };
        let per = |a: u64, b: u64| if dt > 0. && b > 0 { a.saturating_sub(b) as f32 / dt } else { 0. };
        (self.up, self.wifi) = (u4(1156) == 1, u4(1128) == 71);
        (self.name, self.what) = (s(28), s(542));
        self.speed = if self.up { u8_(1200) } else { 0 };
        let now = (u8_(1208), u8_(1280));
        (self.down, self.sent) = (per(now.0, self.total.0), per(now.1, self.total.1));
        self.total = now;
    }
}
unsafe fn ips() -> Vec<(String, u32)> {
    // MIB_IPADDRTABLE: numarul de randuri, apoi cate 24 de octeti: adresa, placa
    let (mut b, mut n) = (vec![0u32; 1024], 4096);
    if GetIpAddrTable(b.as_mut_ptr(), &mut n, false.into()) != 0 { return vec![] }
    b[1..].chunks_exact(6).take(b[0] as usize).filter(|r| r[0] != 0).map(|r| { let a = r[0].to_ne_bytes(); (format!("{}.{}.{}.{}", a[0], a[1], a[2], a[3]), r[1]) }).collect()
}

// ---------- discuri ----------
struct Dev(HANDLE);
impl Drop for Dev { fn drop(&mut self) { unsafe { let _ = CloseHandle(self.0); } } }
impl Dev {
    /// Fara drept de citire: cerem doar date despre disc, si asta are voie oricine.
    fn open(p: &str) -> Option<Dev> { let p = wide(p); unsafe { CreateFileW(PCWSTR(p.as_ptr()), 0, FILE_SHARE_READ | FILE_SHARE_WRITE, None, OPEN_EXISTING, Default::default(), None).ok().map(Dev) } }
    fn ask<T>(&self, code: u32, i: &[u32], o: &mut [T]) -> usize {
        let mut n = 0;
        unsafe { if DeviceIoControl(self.0, code, i.as_ptr() as _, size_of_val(i) as u32, o.as_mut_ptr() as _, size_of_val(o) as u32, &mut n, std::ptr::null_mut()).as_bool() { n as usize } else { 0 } }
    }
}
const ASK: u32 = 0x2D1400;
fn heat(id: u32) -> Option<i32> {
    let (d, mut b) = (Dev::open(&format!("\\\\.\\PhysicalDrive{id}"))?, [0i16; 64]);
    // un disc oprit din economie ramane oprit
    let mut on = BOOL(1);
    if unsafe { GetDevicePowerState(d.0, &mut on) }.as_bool() && !on.as_bool() { return None }
    (d.ask(ASK, &[52, 0, 0], &mut b) >= 28 && b[6] > 0).then(|| b[13] as i32).filter(|t| (1..120).contains(t))
}
fn disks(ids: &[u32]) -> Vec<Disk> {
    let mut v: Vec<Disk> = ids.iter().filter_map(|id| {
        let (d, mut b) = (Dev::open(&format!("\\\\.\\PhysicalDrive{id}"))?, [0u8; 1024]);
        let n = d.ask(ASK, &[0, 0, 0], &mut b);
        let at = |o: usize| u32::from_le_bytes(b[o..o + 4].try_into().unwrap()) as usize;
        let s = |o: usize| { let a = at(o); if a == 0 || a >= n { return String::new() } String::from_utf8_lossy(b[a..].split(|c| *c == 0).next().unwrap_or(&[])).trim().to_string() };
        let (maker, name) = (s(12), s(16));
        let bus = match at(28) { 3 | 11 => "SATA", 7 => "USB", 8 => "RAID", 10 => "SAS", 12 => "SD card", 13 => "SD card", 17 => "NVMe", 14 | 15 => "Virtual", _ => "" };
        // la SATA numele firmei e de obicei "ATA"; la USB e chiar firma
        let name = if maker.is_empty() || ["ATA", "NVMe"].contains(&maker.as_str()) || name.to_lowercase().contains(&maker.to_lowercase()) { name } else { format!("{maker} {name}") };
        // Seagate isi scrie doar modelul, cu un cod de fabrica la coada
        let name = if name.len() > 6 && name.starts_with("ST") && name.as_bytes()[2].is_ascii_digit() { format!("Seagate {}", name.split('-').next().unwrap_or(&name)) } else { name };
        let mut p = [0u8; 12];
        let spins = d.ask(ASK, &[7, 0, 0], &mut p) >= 9 && p[8] != 0;
        let solid = d.ask(ASK, &[7, 0, 0], &mut p) >= 9 && p[8] == 0;
        let mut g = [0u64; 32];
        let size = if d.ask(0x700A0, &[], &mut g) >= 32 { g[3] } else { 0 };
        Some(Disk { id: *id, name, kind: if spins { "hard disk" } else if solid || at(28) == 17 { "SSD" } else { "drive" }, bus, size, vols: vec![] })
    }).collect();
    let mask = unsafe { GetLogicalDrives() };
    for l in (0..26u8).filter(|i| mask >> i & 1 == 1).map(|i| (b'A' + i) as char) {
        // pe care disc sta fiecare litera
        let (Some(h), mut b) = (Dev::open(&format!("\\\\.\\{l}:")), [0u32; 3]) else { continue };
        if h.ask(0x2D1080, &[], &mut b) < 12 || b[0] != 7 { continue }
        let Some(d) = v.iter_mut().find(|d| d.id == b[1]) else { continue };
        let (w, mut free, mut all, mut name) = (wide(&format!("{l}:\\")), 0, 0, [0u16; 64]);
        unsafe {
            if GetDiskFreeSpaceExW(PCWSTR(w.as_ptr()), None, Some(&mut all), Some(&mut free)).is_err() { continue }
            let _ = GetVolumeInformationW(PCWSTR(w.as_ptr()), Some(&mut name), None, None, None, None);
        }
        d.vols.push(Vol { letter: l, name: String::from_utf16_lossy(&name[..name.iter().position(|c| *c == 0).unwrap_or(0)]), all, free });
    }
    v
}

// ---------- procesor si memorie: ce scrie placa de baza (SMBIOS) ----------
fn reg(k: PCWSTR, v: PCWSTR) -> String {
    let (mut b, mut n) = ([0u16; 256], 512);
    unsafe { if RegGetValueW(HKEY_LOCAL_MACHINE, k, v, RRF_RT_REG_SZ, None, Some(b.as_mut_ptr() as _), Some(&mut n)).is_err() { return String::new() } }
    String::from_utf16_lossy(&b[..(n as usize / 2).saturating_sub(1)]).trim().into()
}
struct Table<'a> { kind: u8, b: &'a [u8], text: Vec<String> }
impl Table<'_> {
    fn n1(&self, o: usize) -> u8 { self.b.get(o).copied().unwrap_or(0) }
    fn n2(&self, o: usize) -> u32 { self.n1(o) as u32 | (self.n1(o + 1) as u32) << 8 }
    fn n4(&self, o: usize) -> u32 { self.n2(o) | self.n2(o + 2) << 16 }
    fn s(&self, o: usize) -> String {
        let t = (self.n1(o) as usize).checked_sub(1).and_then(|i| self.text.get(i)).map_or("", |s| s.trim());
        // multi producatori lasa textul de umplutura
        if ["default string", "to be filled by o.e.m.", "unknown", "not specified", "system product name", "undefined", "none"].contains(&t.to_lowercase().as_str()) { String::new() } else { t.into() }
    }
}
fn tables(b: &[u8]) -> Vec<Table<'_>> {
    let (mut v, mut i) = (vec![], 0);
    while i + 4 <= b.len() {
        let n = b[i + 1] as usize;
        if n < 4 || i + n > b.len() { break }
        let (mut j, mut text) = (i + n, vec![]);
        // textele vin dupa structura, fiecare cu un zero la coada; doua zerouri o incheie
        while j < b.len() && b[j] != 0 { let e = b[j..].iter().position(|c| *c == 0).map_or(b.len(), |e| j + e); text.push(String::from_utf8_lossy(&b[j..e]).into()); j = e + 1 }
        v.push(Table { kind: b[i], b: &b[i..i + n], text });
        i = if j == i + n { j + 2 } else { j + 1 };
    }
    v
}
fn smbios() -> Vec<u8> {
    unsafe {
        let n = GetSystemFirmwareTable(RSMB, 0, None) as usize;
        let mut b = vec![0u8; n];
        let n = GetSystemFirmwareTable(RSMB, 0, Some(&mut b)) as usize;
        if n < 8 || n > b.len() { return vec![] }
        b.truncate(n); b.drain(..8);
        b
    }
}
fn short(s: &str) -> String {
    let mut s = s.replace("(R)", "").replace("(TM)", "").replace("(tm)", "");
    for (cut, keep) in [(" CPU @", ""), (" @ ", ""), (" with Radeon", " with Radeon")] { if let Some(i) = s.find(cut) { s.truncate(i); if !keep.is_empty() { s.push_str(keep) } } }
    // "8-Core Processor" spune ce se vede oricum mai jos
    let w: Vec<&str> = s.split_whitespace().filter(|w| !w.ends_with("-Core") && *w != "Processor").collect();
    w.join(" ")
}
fn cpu() -> Cpu {
    const K: PCWSTR = w!("HARDWARE\\DESCRIPTION\\System\\CentralProcessor\\0");
    let b = smbios();
    let t = tables(&b);
    let one = |k: u8| t.iter().find(|t| t.kind == k);
    let mut c = Cpu { name: short(&reg(K, w!("ProcessorNameString"))), model: reg(K, w!("Identifier")), ..Default::default() };
    if let Some(p) = one(4) { c.socket = p.s(4) }
    if let Some(p) = one(2) { c.board = [maker(&p.s(4)), p.s(5)].iter().filter(|s| !s.is_empty()).cloned().collect::<Vec<_>>().join(" ") }
    if let Some(p) = one(0) { c.bios = [p.s(5), day(&p.s(8))].iter().filter(|s| !s.is_empty()).cloned().collect::<Vec<_>>().join(", ") }
    let (mut hz, mut n) = (0u32, 4);
    unsafe {
        let _ = RegGetValueW(HKEY_LOCAL_MACHINE, K, w!("~MHz"), RRF_RT_REG_DWORD, None, Some(&mut hz as *mut _ as _), Some(&mut n));
        // viteza scrisa pe cutie: al doilea numar din fiecare sase (registrul are una masurata la pornire)
        let mut p = [[0u32; 6]; 256];
        c.base = if NtPowerInformation(11, std::ptr::null(), 0, p.as_mut_ptr() as _, size_of_val(&p) as u32) >= 0 { p.iter().map(|x| x[1]).max().unwrap_or(hz) } else { hz };
        c.virt = IsProcessorFeaturePresent(PROCESSOR_FEATURE_ID(21)).as_bool() || core::arch::x86_64::__cpuid(1).ecx >> 31 & 1 == 1;
        let mut n = 0;
        let _ = GetLogicalProcessorInformationEx(RelationAll, None, &mut n);
        let mut b = vec![0u64; n as usize / 8 + 1];
        if GetLogicalProcessorInformationEx(RelationAll, Some(b.as_mut_ptr() as _), &mut n).is_err() { return c }
        let (p, mut i, mut top) = (b.as_ptr() as *const u8, 0, 0);
        let mut kinds = vec![];
        while i + 8 < n as usize {
            let p = p.add(i);
            let four = |o: usize| (p.add(o) as *const u32).read_unaligned();
            match four(0) {
                // nucleu: 9 ce fel e, 32 care fire sunt ale lui, 40 din ce grup
                0 => {
                    let (mask, g) = ((p.add(32) as *const u64).read_unaligned(), (p.add(40) as *const u16).read_unaligned() as usize);
                    kinds.push(*p.add(9)); top = top.max(*p.add(9));
                    c.cores.push(Core { eco: false, on: (0..64).filter(|i| mask >> i & 1 == 1).map(|i| g * 64 + i).collect() });
                }
                // memorie ascunsa: 8 nivelul, 12 cat de mare
                2 => if let Some(x) = c.cache.get_mut((*p.add(8) as usize).wrapping_sub(1)) { *x += four(12) as u64 },
                3 => c.packs += 1,
                _ => {}
            }
            i += four(4).max(8) as usize;
        }
        for (x, k) in c.cores.iter_mut().zip(kinds) { x.eco = k < top }
    }
    c.cores.sort_by_key(|x| (x.eco, x.on.first().copied()));
    c
}
/// Unele placute au doar numarul firmei.
fn maker(s: &str) -> String {
    let l = s.to_uppercase();
    for (k, n) in [("029E", "Corsair"), ("04CD", "G.Skill"), ("0198", "Kingston"), ("80CE", "Samsung"), ("80AD", "SK hynix"), ("802C", "Micron"), ("859B", "Crucial"), ("04CB", "ADATA"), ("04EF", "Team Group"), ("0502", "Patriot"), ("ASUSTEK", "ASUS"), ("MICRO-STAR", "MSI"), ("GIGABYTE", "Gigabyte"), ("ASROCK", "ASRock"), ("HEWLETT", "HP")] { if l.starts_with(k) { return n.into() } }
    s.into()
}
fn ram() -> Ram {
    let b = smbios();
    let mut r = Ram::default();
    for t in tables(&b) {
        if t.kind == 16 && t.n1(5) == 3 {
            r.ecc = matches!(t.n1(6), 5 | 6);
            r.max += match t.n4(7) { 0x8000_0000 => t.n4(15) as u64 | (t.n4(19) as u64) << 32, k => (k as u64) << 10 };
        }
        if t.kind != 17 { continue }
        let size = match t.n2(12) { 0 | 0xFFFF => 0, 0x7FFF => ((t.n4(28) & 0x7FFF_FFFF) as u64) << 20, k if k & 0x8000 != 0 => ((k & 0x7FFF) as u64) << 10, m => (m as u64) << 20 };
        let speed = |o: usize, far: usize| match t.n2(o) { 0xFFFF => t.n4(far), v => v };
        let (rated, set) = (speed(21, 84), speed(32, 88));
        r.sticks.push(Stick {
            slot: t.s(16), size, rated, mhz: if set > 0 { set } else { rated }, maker: maker(&t.s(23)), part: t.s(26), volt: t.n2(38),
            kind: match t.n1(18) { 24 => "DDR3", 26 => "DDR4", 27 | 28 | 29 => "LPDDR3", 30 => "LPDDR4", 34 => "DDR5", 35 => "LPDDR5", _ => "" }, form: match t.n1(14) { 9 => "DIMM", 13 => "SODIMM", 11 | 5 => "Soldered", 21 => "CAMM", _ => "" },
        });
    }
    // "DIMM_A1", "ChannelB-DIMM0", "P0 CHANNEL A": litera e canalul
    let mut ch: Vec<char> = r.sticks.iter().filter(|s| s.size > 0).filter_map(|s| { let u = s.slot.to_uppercase(); ["CHANNEL ", "CHANNEL", "DIMM_", "DIMM "].iter().find_map(|k| u.find(k).and_then(|i| u[i + k.len()..].chars().next())).filter(|c| ('A'..='H').contains(c)) }).collect();
    ch.sort(); ch.dedup();
    r.channels = ch.len();
    let mut kb = 0;
    if unsafe { GetPhysicallyInstalledSystemMemory(&mut kb) }.is_ok() { r.installed = kb << 10 }
    r
}

// ---------- viteza procesorului ----------
// Contoarele Windows pentru viteza, cerute direct: pdh.dll ar incarca intai numele tuturor contoarelor din PC.
#[link(name = "advapi32", kind = "raw-dylib")]
extern "system" { fn PerfOpenQueryHandle(pc: PCWSTR, q: *mut isize) -> u32; fn PerfAddCounters(q: isize, c: *mut u32, n: u32) -> u32; fn PerfQueryCounterData(q: isize, out: *mut u8, n: u32, need: *mut u32) -> u32; fn PerfCloseQueryHandle(q: isize) -> u32; }
struct Speed { q: isize, was: Vec<(usize, u64, u64)> }
impl Speed {
    fn new() -> Option<Speed> {
        // setul "Processor Information", apoi: stare, marime, toate contoarele, toate instantele, numele "*"
        let mut c = [0xb4fc721a, 0x476f0378, 0xa7a5ba89, 0x360b819f, 0, 48, !0, !0, 0, 0, '*' as u32, 0];
        let mut q = 0;
        unsafe {
            if PerfOpenQueryHandle(PCWSTR::null(), &mut q) != 0 { return None }
            let s = Speed { q, was: vec![] };
            (PerfAddCounters(q, c.as_mut_ptr(), 48) == 0 && c[4] == 0).then_some(s)
        }
    }
    /// (in medie, pe fiecare fir), in MHz
    fn read(&mut self, n: usize) -> (f32, Vec<f32>) {
        let (mut b, mut need) = (vec![0u8; 1024 * (n + 8)], 0);
        if unsafe { PerfQueryCounterData(self.q, b.as_mut_ptr(), b.len() as u32, &mut need) } != 0 { return Default::default() }
        b.truncate(need as usize);
        let now = speeds(&b).unwrap_or_default();
        let (mut v, mut all) = (vec![0.; n], (0., 0.));
        for (i, hz, a, d) in &now {
            let Some(w) = self.was.iter().find(|w| w.0 == *i) else { continue };
            let (a, d) = (a.wrapping_sub(w.1), d.wrapping_sub(w.2));
            if d == 0 || d > 1 << 40 { continue }
            let m = (*hz as f64 * a as f64 / d as f64 / 100.) as f32;
            if let Some(x) = v.get_mut(*i) { *x = m; all = (all.0 + m, all.1 + 1.) }
        }
        self.was = now.into_iter().map(|x| (x.0, x.2, x.3)).collect();
        (if all.1 > 0. { all.0 / all.1 } else { 0. }, v)
    }
}
impl Drop for Speed { fn drop(&mut self) { unsafe { PerfCloseQueryHandle(self.q); } } }
/// Din raspunsul Windows: (firul, viteza de baza, cat a lucrat, fata de cat).
fn speeds(b: &[u8]) -> Option<Vec<(usize, u64, u64, u64)>> {
    let u = |o: usize| Some(u32::from_le_bytes(b.get(o..o + 4)?.try_into().ok()?));
    // 48 de octeti despre raspuns, 16 despre set: starea, apoi felul (6: mai multe contoare, mai multe instante)
    if u(48)? != 0 || u(52)? != 6 { return None }
    let (ids, mut p) = ((0..u(68)? as usize).map(|i| u(72 + i * 4)).collect::<Option<Vec<_>>>()?, 64 + u(64)? as usize);
    let mut v = vec![];
    let n = u(p + 4)?;
    p += 8;
    for _ in 0..n {
        let k = u(p)? as usize;
        let name: String = b.get(p + 8..p + k)?.chunks_exact(2).map(|c| u16::from_le_bytes([c[0], c[1]])).take_while(|c| *c != 0).filter_map(|c| char::from_u32(c as u32)).collect();
        p += k;
        let mut x = [0u64; 3];
        for id in &ids {
            let (has, k) = (u(p)? as usize, u(p + 4)? as usize);
            if let Some(i) = [17, 24, 25].iter().position(|q| q == id) { let mut w = [0; 8]; let has = has.min(8); w[..has].copy_from_slice(b.get(p + 8..p + 8 + has)?); x[i] = u64::from_le_bytes(w) }
            p += k.max(8);
        }
        // "0,5": grupul si firul; randurile "_Total" nu ne trebuie
        if let Some((g, i)) = name.split_once(',').and_then(|(g, i)| Some((g.parse::<usize>().ok()?, i.parse::<usize>().ok()?))) { v.push((g * 64 + i, x[0], x[1], x[2])) }
    }
    Some(v)
}

// ---------- NVIDIA ----------
type Fun = unsafe extern "system" fn() -> isize;
unsafe fn fun<T: Copy>(m: HMODULE, n: PCSTR) -> Option<T> { let f: Fun = GetProcAddress(m, n)?; Some(std::mem::transmute_copy(&f)) }
type G1 = unsafe extern "system" fn(isize, *mut u32) -> i32;
type G2 = unsafe extern "system" fn(isize, u32, *mut u32) -> i32;
/// nvml.dll vine cu driverul NVIDIA si spune ce nu stie Windows: wati, PCIe, cate nuclee are placa.
struct Nvml { m: HMODULE, d: isize, fixed: Nv }
impl Nvml {
    /// Cea din System32 doar o cauta pe cea adevarata si o lasa incarcata; din folderul driverului o luam direct.
    fn new(c: &Card) -> Option<Nvml> {
        let (bus, p) = (c.bus, wide(&format!("{}\\nvml.dll", c.dir)));
        unsafe {
            let m = if c.dir.is_empty() { Err(Error::empty()) } else { LoadLibraryExW(PCWSTR(p.as_ptr()), None, LOAD_LIBRARY_SEARCH_SYSTEM32 | LOAD_LIBRARY_SEARCH_DLL_LOAD_DIR) }.or_else(|_| LoadLibraryExW(w!("nvml.dll"), None, LOAD_LIBRARY_SEARCH_SYSTEM32)).ok()?;
            let init: unsafe extern "system" fn() -> i32 = fun(m, s!("nvmlInit_v2"))?;
            let count: unsafe extern "system" fn(*mut u32) -> i32 = fun(m, s!("nvmlDeviceGetCount_v2"))?;
            let find: unsafe extern "system" fn(u32, *mut isize) -> i32 = fun(m, s!("nvmlDeviceGetHandleByIndex_v2"))?;
            let pci: unsafe extern "system" fn(isize, *mut u32) -> i32 = fun(m, s!("nvmlDeviceGetPciInfo_v3"))?;
            if init() != 0 { let _ = FreeLibrary(m); return None }
            let mut x = Nvml { m, d: 0, fixed: Nv::default() };
            let mut n = 0;
            count(&mut n);
            for i in 0..n {
                // nvmlPciInfo_t: 16 octeti de text, apoi domeniul, magistrala, aparatul
                let (mut d, mut b) = (0, [0u32; 32]);
                if find(i, &mut d) == 0 && pci(d, b.as_mut_ptr()) == 0 && (b[5] == bus || n == 1) { x.d = d }
            }
            if x.d == 0 { return None }
            let f = &mut x.fixed;
            let text: Option<unsafe extern "system" fn(isize, *mut u8, u32) -> i32> = fun(m, s!("nvmlDeviceGetVbiosVersion"));
            let mut b = [0u8; 64];
            if text.is_some_and(|t| t(x.d, b.as_mut_ptr(), 64) == 0) { f.bios = String::from_utf8_lossy(b.split(|c| *c == 0).next().unwrap_or(&[])).into() }
            let d = x.d;
            let one = |n: PCSTR| { let mut v = 0; fun::<G1>(m, n).is_some_and(|g| g(d, &mut v) == 0).then_some(v) };
            f.cores = one(s!("nvmlDeviceGetNumGpuCores")).unwrap_or(0);
            f.bus = one(s!("nvmlDeviceGetMemoryBusWidth")).unwrap_or(0);
            f.most = one(s!("nvmlDeviceGetEnforcedPowerLimit")).unwrap_or(0) as f32 / 1000.;
            f.pcie_max = (one(s!("nvmlDeviceGetMaxPcieLinkGeneration")).unwrap_or(0), one(s!("nvmlDeviceGetMaxPcieLinkWidth")).unwrap_or(0));
            let mut v = 0;
            if fun::<G2>(m, s!("nvmlDeviceGetMaxClockInfo")).is_some_and(|g| g(d, 0, &mut v) == 0) { f.core_max = v }
            Some(x)
        }
    }
    fn read(&self) -> Nv {
        unsafe {
            let one = |n: PCSTR| { let mut v = 0; fun::<G1>(self.m, n).is_some_and(|g| g(self.d, &mut v) == 0).then_some(v) };
            let hz = |k: u32| { let mut v = 0; if fun::<G2>(self.m, s!("nvmlDeviceGetClockInfo")).is_some_and(|g| g(self.d, k, &mut v) == 0) { v } else { 0 } };
            Nv { watts: one(s!("nvmlDeviceGetPowerUsage")).unwrap_or(0) as f32 / 1000., pcie: (one(s!("nvmlDeviceGetCurrPcieLinkGeneration")).unwrap_or(0), one(s!("nvmlDeviceGetCurrPcieLinkWidth")).unwrap_or(0)), core: hz(0), mem: hz(2), fan: one(s!("nvmlDeviceGetFanSpeed")), ..self.fixed.clone() }
        }
    }
}
impl Drop for Nvml { fn drop(&mut self) { unsafe { if let Some(f) = fun::<unsafe extern "system" fn() -> i32>(self.m, s!("nvmlShutdown")) { f(); } let _ = FreeLibrary(self.m); } } }

#[cfg(test)]
mod tests {
    use super::*;
    /// Nu verifica valori, ca fiecare PC e altfel; cu --nocapture le arata pe toate.
    #[test] fn reads_every_part() {
        let (mut m, mut st) = (Meter::default(), Stats::default());
        for (i, l) in [Look::Else, Look::Cpu, Look::Cpu, Look::Gpu, Look::Disk, Look::Disk].into_iter().enumerate() {
            st.sample(false);
            let t = Instant::now(); m.sample(&st); m.more(&st, l); println!("{i}: {:?}", t.elapsed());
            let n = &m.now;
            if i == 2 {
                let c = &n.fixed.cpu;
                println!("CPU {} | {} | soclu {} | baza {} | {} nuclee, {} fire, {} pachete, eco {} | L1 {} L2 {} L3 {} KB | virt {} | {} | bios {}", c.name, c.model, c.socket, c.base, c.cores.len(), n.threads.len(), c.packs, c.cores.iter().filter(|c| c.eco).count(), c.cache[0] >> 10, c.cache[1] >> 10, c.cache[2] >> 10, c.virt, c.board, c.bios);
                println!("viteza {:.0} pe fire {:?}\nocupare {:?}", n.speed, n.mhz.iter().map(|x| *x as u32).collect::<Vec<_>>(), n.threads.iter().map(|x| (x.v * 100.) as u32).collect::<Vec<_>>());
                assert_eq!(n.threads.len(), c.cores.iter().map(|c| c.on.len()).sum::<usize>());
                assert!(!c.name.is_empty() && c.cache[0] > 0);
            }
            if i == 3 { println!("GPU {:?}\n{:?}\nbuc {:?}\nNV {:?}", n.fixed.card, n.card, n.engines.iter().map(|e| e.v).collect::<Vec<_>>(), n.nv.as_ref().map(|v| (v.watts, v.most, v.cores, v.pcie, v.pcie_max, v.core, v.core_max, v.mem, v.bus, v.bios.clone(), v.fan))) }
            std::thread::sleep(std::time::Duration::from_millis(300));
        }
        let n = &m.now;
        let (r, p) = (&n.fixed.ram, &n.perf);
        for s in &r.sticks { println!("RAM {} {} GB {} {} {}/{} {} [{}] {} mV", s.slot, s.size >> 30, s.kind, s.form, s.mhz, s.rated, s.maker, s.part, s.volt) }
        println!("max {} GB, ecc {}, instalat {} MB, canale {} | procese {} fire {} handle {} | commit {}/{} MB cache {} paged {} non {}", r.max >> 30, r.ecc, r.installed >> 20, r.channels, p.procs, p.threads, p.handles, p.commit >> 20, p.limit >> 20, p.cached >> 20, p.paged >> 20, p.fixed >> 20);
        for d in n.disks.iter() { let w = n.io.iter().find(|x| x.id == d.id).unwrap(); println!("DISC {} {} | {} {} | {} GB | {:?} | {:.1}% citit {:.0} scris {:.0} asteapta {:.2} ms, {:?} grade", d.id, d.name, d.kind, d.bus, d.size / 1_000_000_000, d.vols.iter().map(|v| (v.letter, v.name.len(), v.free >> 30, v.all >> 30)).collect::<Vec<_>>(), w.busy.v * 100., w.read, w.write, w.wait, w.temp) }
        for x in &n.nets { println!("RETEA {} | {} | ip {} | {} Mbps wifi {} up {} | {:.0} {:.0}", x.name, x.what, x.ip.len(), x.speed / 1_000_000, x.wifi, x.up, x.down, x.sent) }
        assert!(n.io.len() == n.disks.len() && p.threads > 100 && n.hdisk.len() == 6);
    }
    #[test] fn reads_the_memory_table() {
        // o placuta si un loc gol, asa cum le scrie placa de baza
        let mut a = vec![17u8, 40, 1, 0]; a.resize(40, 0);
        a[12..14].copy_from_slice(&16384u16.to_le_bytes()); a[14] = 9; a[16] = 1; a[18] = 26; a[21..23].copy_from_slice(&3200u16.to_le_bytes()); a[23] = 2; a[26] = 3; a[27] = 2; a[32..34].copy_from_slice(&3600u16.to_le_bytes()); a[38..40].copy_from_slice(&1350u16.to_le_bytes());
        let mut b = a.clone();
        b.extend(b"DIMM_A1\0029E\0ABC-16 \0\0");
        let mut e = a; e[12] = 0; e[13] = 0; e[16] = 0; e[23] = 0; e[26] = 0;
        b.extend(e); b.extend([0, 0]); b.extend([127, 4, 0, 0, 0, 0]);
        let t = tables(&b);
        assert_eq!(t.iter().map(|t| t.kind).collect::<Vec<_>>(), [17, 17, 127]);
        assert_eq!((t[0].s(16), maker(&t[0].s(23)), t[0].s(26), t[0].n2(32), t[1].s(16)), ("DIMM_A1".into(), "Corsair".into(), "ABC-16".into(), 3600, String::new()));
        for n in 0..b.len() { tables(&b[..n]); }
    }
    #[test] fn reads_the_speed_answer() {
        // doua fire si totalul, cu cele trei contoare care ne trebuie
        let mut b = vec![0u8; 48];
        let u = |b: &mut Vec<u8>, v: &[u32]| for x in v { b.extend(x.to_le_bytes()) };
        u(&mut b, &[0, 6, 0, 0, 24, 3, 17, 24, 25, 0, 0, 3]);
        for (n, k) in [("0,0", 1u64), ("1,2", 2), ("0,_Total", 3)] {
            let mut w: Vec<u8> = n.encode_utf16().chain([0]).flat_map(u16::to_le_bytes).collect();
            w.resize(w.len().next_multiple_of(8), 0);
            u(&mut b, &[8 + w.len() as u32, 0]); b.extend(w);
            u(&mut b, &[4, 16, 3000, 0]);
            for v in [1000 * k, 10 * k] { u(&mut b, &[8, 16]); b.extend(v.to_le_bytes()) }
        }
        assert_eq!(speeds(&b), Some(vec![(0, 3000, 1000, 10), (66, 3000, 2000, 20)]));
        for n in 0..b.len() { speeds(&b[..n]); }
        b[48] = 1; assert_eq!(speeds(&b), None);
    }
    #[test] fn shortens_names() {
        for (a, b) in [("AMD Ryzen 7 5700X3D 8-Core Processor           ", "AMD Ryzen 7 5700X3D"), ("Intel(R) Core(TM) i7-9700K CPU @ 3.60GHz", "Intel Core i7-9700K"), ("12th Gen Intel(R) Core(TM) i5-12600K", "12th Gen Intel Core i5-12600K")] { assert_eq!(short(a), b) }
    }
}
