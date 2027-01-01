//! Cifre despre PC, toate luate direct din Windows.
use crate::sys;
use std::collections::HashMap;
use windows::core::*;
use windows::Wdk::Graphics::Direct3D::*;
use windows::Win32::Foundation::*;
use windows::Win32::Storage::FileSystem::GetDiskFreeSpaceExW;
use windows::Win32::System::ProcessStatus::*;
use windows::Win32::System::SystemInformation::*;
use windows::Win32::System::Threading::*;

/// Placa video, citita direct din nucleul Windows, ca in Task Manager. Nu incarcam driverul.
struct Gpu { h: u32, luid: LUID, segs: u32, nodes: u32, run: Vec<i64>, at: u64 }
impl Gpu {
    unsafe fn ask(luid: LUID, t: D3DKMT_QUERYSTATISTICS_TYPE, id: u32) -> Option<D3DKMT_QUERYSTATISTICS> {
        let mut q = D3DKMT_QUERYSTATISTICS { Type: t, AdapterLuid: luid, ..Default::default() };
        *(&mut q.Anonymous as *mut _ as *mut u32) = id;
        let p: *mut D3DKMT_QUERYSTATISTICS = &mut q;
        D3DKMTQueryStatistics(p).is_ok().then(|| std::ptr::read_volatile(p))
    }
    unsafe fn mem(luid: LUID, segs: u32) -> (f32, f32) {
        let (mut used, mut all) = (0, 0);
        for i in 0..segs {
            if let Some(q) = Self::ask(luid, D3DKMT_QUERYSTATISTICS_SEGMENT, i) {
                let s = q.QueryResult.SegmentInformation;
                if s.Aperture == 0 { used += s.BytesResident; all += s.CommitLimit }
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
                Some((Self::mem(a.AdapterLuid, i.NbSegments).1, Gpu { h: a.hAdapter, luid: a.AdapterLuid, segs: i.NbSegments, nodes: i.NodeCount, run: vec![], at: 0 }))
            }).max_by(|a, b| a.0.total_cmp(&b.0)).filter(|x| x.0 > 0.4).map(|x| x.1)
        }
    }
    /// Cat a lucrat fiecare parte a placii pentru un program.
    unsafe fn of(&self, p: HANDLE) -> Vec<i64> {
        (0..self.nodes).map(|i| {
            let mut q = D3DKMT_QUERYSTATISTICS { Type: D3DKMT_QUERYSTATISTICS_PROCESS_NODE, AdapterLuid: self.luid, hProcess: p, ..Default::default() };
            *(&mut q.Anonymous as *mut _ as *mut u32) = i;
            let p: *mut D3DKMT_QUERYSTATISTICS = &mut q;
            if D3DKMTQueryStatistics(p).is_ok() { std::ptr::read_volatile(p).QueryResult.ProcessNodeInformation.RunningTime } else { 0 }
        }).collect()
    }
    /// (ocupare, temperatura, memorie)
    fn read(&mut self) -> (f32, u32, (f32, f32)) {
        unsafe {
            let now = crate::app::tick();
            let run: Vec<i64> = (0..self.nodes).map(|i| Self::ask(self.luid, D3DKMT_QUERYSTATISTICS_NODE, i).map_or(0, |q| q.QueryResult.NodeInformation.GlobalInformation.RunningTime)).collect();
            let dt = (now - self.at).max(1) as f32 * 10_000.;
            let busy = run.iter().zip(&self.run).map(|(a, b)| (a - b) as f32 / dt).fold(0., f32::max).clamp(0., 1.);
            self.run = run; self.at = now;
            let mut p = D3DKMT_ADAPTER_PERFDATA::default();
            let mut q = D3DKMT_QUERYADAPTERINFO { hAdapter: self.h, Type: KMTQAITYPE_ADAPTERPERFDATA, pPrivateDriverData: &mut p as *mut _ as _, PrivateDriverDataSize: size_of_val(&p) as u32 };
            let _ = D3DKMTQueryAdapterInfo(&mut q);
            (busy, p.Temperature / 10, Self::mem(self.luid, self.segs))
        }
    }
}

#[derive(Default)]
pub struct Stats {
    pub cpu: f32, pub gpu: f32, pub temp: u32, pub vram: (f32, f32), pub ram: (f32, f32), pub disk: (f32, f32),
    pub hcpu: Vec<f32>, pub hgpu: Vec<f32>, pub top: Vec<(String, f32)>,
    last: (u64, u64), nv: Option<Gpu>, tried: bool,
}
const G: f32 = 1073741824.;
impl Stats {
    /// Cifrele de acum, fara legatura cu placa video; bune de trimis intre fire.
    pub fn copy(&self) -> Stats { Stats { cpu: self.cpu, gpu: self.gpu, temp: self.temp, vram: self.vram, ram: self.ram, disk: self.disk, hcpu: self.hcpu.clone(), hgpu: self.hgpu.clone(), ..Default::default() } }
    /// Nimic daca nu avem voie sa intrebam despre programul asta.
    pub fn gpu_of(&self, pid: u32) -> Option<Vec<i64>> {
        unsafe {
            let (n, p) = (self.nv.as_ref()?, OpenProcess(PROCESS_QUERY_INFORMATION, false, pid).ok()?);
            let v = n.of(p);
            let _ = CloseHandle(p);
            Some(v)
        }
    }
    pub fn has_gpu(&self) -> bool { self.nv.is_some() }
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
            let mut m = MEMORYSTATUSEX { dwLength: size_of::<MEMORYSTATUSEX>() as u32, ..Default::default() };
            if GlobalMemoryStatusEx(&mut m).is_ok() { self.ram = ((m.ullTotalPhys - m.ullAvailPhys) as f32 / G, m.ullTotalPhys as f32 / G) }
            let (mut free, mut tot) = (0, 0);
            if GetDiskFreeSpaceExW(w!("C:\\"), Some(&mut free), Some(&mut tot), None).is_ok() { self.disk = ((tot - free) as f32 / G, tot as f32 / G) }
            if let Some(n) = &mut self.nv { (self.gpu, self.temp, self.vram) = n.read() }
        }
        for (h, v) in [(&mut self.hcpu, self.cpu), (&mut self.hgpu, self.gpu)] {
            if h.len() >= 45 { h.remove(0); }
            h.push(v);
        }
        if top { self.top = busiest() }
    }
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
