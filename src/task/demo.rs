//! Numai in varianta de probe: un PC inventat, pentru pozele din README. Nimic din calculatorul pe care se face poza nu ajunge in ea.
use super::parts::*;
use super::{Group, Proc, Snap};
use crate::stats::{Card, CardNow, Stats};
use std::sync::Arc;

const G: u64 = 1 << 30;
/// Un grafic care urca si coboara in jurul lui `mid`; `k` il face altfel de la unul la altul.
fn wave(mid: f32, amp: f32, k: usize) -> Vec<f32> {
    let k = k as f32;
    (0..KEEP).map(|i| { let t = i as f32; (mid + amp * (0.55 * (t * 0.13 + k * 1.7).sin() + 0.3 * (t * 0.41 + k * 2.9).sin() + 0.25 * (t * 1.13 + k * 0.8).sin())).clamp(0.01, 0.99) }).collect()
}
fn line(mid: f32, amp: f32, k: usize) -> Line { let h = wave(mid, amp, k); Line { v: h[KEEP - 1], h } }
/// Cele cu parti ascunse se completeaza dupa ce sunt facute.
fn of<T: Default>(f: impl FnOnce(&mut T)) -> T { let mut t = T::default(); f(&mut t); t }
fn many(v: Vec<f32>, by: f32) -> Vec<f32> { v.into_iter().map(|x| x * by).collect() }

pub fn snap() -> Snap {
    let mut st = of(|s: &mut Stats| { (s.cpu, s.gpu, s.temp, s.vram, s.ram, s.disk) = (0.31, 0.46, 58, (4.2, 8.), (17.3, 31.7), (719., 931.)); (s.hcpu, s.hgpu) = (wave(0.3, 0.2, 1), wave(0.45, 0.22, 4)) });
    let stick = |slot: &str, on: bool| Stick { slot: slot.into(), size: if on { 16 * G } else { 0 }, kind: "DDR5", form: "DIMM", mhz: 6000, rated: 6000, maker: "Sample Memory".into(), part: "SM-16G-6000".into(), volt: 1350 };
    let cpu = Cpu { name: "Sample 8-Core Processor".into(), model: "Family 1 Model 2 Stepping 3".into(), socket: "AM5".into(), base: 3800, packs: 1, cores: (0..8).map(|i| Core { eco: false, on: vec![i * 2, i * 2 + 1] }).collect(), cache: [640 << 10, 8 << 20, 32 << 20], virt: true, board: "Sample Board B650".into(), bios: "1.20, 1 Jun 2026".into() };
    let card = Card { name: "Sample Graphics 8 GB".into(), bios: "90.00.00.00.01".into(), driver: "600.10".into(), date: "1 Dec 2026".into(), bus: 1, dir: String::new(), parts: ["3D", "Video decode", "Video encode", "Copy"].map(String::from).to_vec() };
    let disk = |id, name: &str, bus, size, vols: &[(char, &str, u64, u64)]| Disk { id, name: name.into(), kind: "SSD", bus, size, vols: vols.iter().map(|v| Vol { letter: v.0, name: v.1.into(), all: v.2 * G, free: v.3 * G }).collect() };
    let now = |id: u32, mid: f32, mb: f32, temp| of(|d: &mut DiskNow| { let k = id as usize; (d.id, d.busy, d.read, d.write, d.wait, d.temp) = (id, line(mid, mid * 0.9, k + 6), mb * 1e6, mb * 0.4e6, 0.3 + id as f32 * 0.4, Some(temp)); (d.hread, d.hwrite) = (many(wave(0.5, 0.45, k + 5), mb * 1.7e6), many(wave(0.3, 0.25, k + 9), mb * 1.3e6)) });
    let mut live = Live {
        fixed: Arc::new(Fixed { cpu, ram: Ram { sticks: vec![stick("DIMM A1", false), stick("DIMM A2", true), stick("DIMM B1", false), stick("DIMM B2", true)], max: 128 * G, ecc: false, installed: 32 * G, channels: 2 }, card: Some(card) }),
        disks: Arc::new(vec![disk(0, "Sample SSD 1 TB", "NVMe", 931 * G, &[('C', "Windows", 931, 212)]), disk(1, "Sample SSD 2 TB", "SATA", 1863 * G, &[('D', "Projects", 1863, 640)])]),
        threads: (0..16).map(|i| line([0.52, 0.34, 0.41, 0.18, 0.27, 0.45, 0.12, 0.22][i / 2] * if i % 2 == 0 { 1.1 } else { 0.8 }, 0.24, i)).collect(),
        mhz: (0..16).map(|i| [5210., 5080., 5140., 4620., 4890., 5170., 4410., 4700.][i / 2]).collect(), speed: 5210.,
        perf: Perf { procs: 214, threads: 3120, handles: 98_400, commit: 22 * G, limit: 36 * G, cached: 9 * G, paged: G / 2, fixed: G / 2 }, hram: wave(0.54, 0.05, 3),
        engines: [0.46, 0.21, 0.04, 0.06].iter().enumerate().map(|(i, v)| line(*v, v * 0.7, i + 3)).collect(), hvram: wave(0.52, 0.08, 6), shared: (0.4, 15.9), hshared: wave(0.03, 0.01, 1),
        card: CardNow { core: 2310, mem: 2250, fan: 1180, power: 0.52 }, nv: None,
        io: vec![now(0, 0.24, 86., 41), now(1, 0.08, 12., 36)],
        nets: vec![of(|n: &mut Net| { (n.name, n.what, n.ip) = ("Ethernet".into(), "Sample Network Adapter".into(), "192.0.2.10".into()); (n.up, n.speed, n.down, n.sent, n.total) = (true, 1_000_000_000, 5.2e6, 0.4e6, (14 * G, 2 * G)); (n.hdown, n.hsent) = (many(wave(0.5, 0.4, 2), 9e6), many(wave(0.4, 0.3, 5), 9e5)) })],
        busy: 0.24, disk: 1.2e8, down: 5.2e6, up: 0.4e6, hdisk: wave(0.24, 0.2, 2), hnet: many(wave(0.5, 0.4, 2), 9e6),
    };
    // acelasi numar peste tot: si in cartonase, si pe pagini
    st.gpu = live.engines[0].v;
    st.hgpu = live.engines[0].h.clone();
    live.hdisk = live.io[0].busy.h.clone();
    live.busy = live.io[0].busy.v;
    let mut pid = 1200;
    let mut add = |part, name: &str, path: &str, n: usize, cpu: f32, gpu: f32, io: f32, mb: u64| {
        let image = path.rsplit('\\').next().unwrap_or(path).to_string();
        // primul proces e cel mai mare
        let all: f32 = (1..=n).map(|i| 1. / i as f32).sum();
        let ps = (1..=n).map(|i| { pid += 388; let k = 1. / i as f32 / all; let mem = ((mb << 20) as f32 * k) as u64; Proc { pid, born: i as i64, busy: 0, mem, all: mem, moved: 0, cpu: cpu * k, io: io * k, gpu: Some(gpu * k), hung: false, image: image.clone(), path: path.into() } }).collect();
        Group { key: path.to_lowercase(), name: name.into(), path: path.into(), cpu, gpu: Some(gpu), io, mem: mb << 20, hung: false, part, ps }
    };
    let s = "C:\\Windows\\System32\\";
    let gs = vec![
        add(0, "Google Chrome", "C:\\Program Files\\Google\\Chrome\\Application\\chrome.exe", 14, 0.062, 0.084, 2.4e6, 1840), add(0, "File Explorer", "C:\\Windows\\explorer.exe", 1, 0.004, 0.006, 4e3, 168),
        add(0, "Notepad", &format!("{s}notepad.exe"), 1, 0., 0., 0., 42), add(0, "Command Prompt", &format!("{s}cmd.exe"), 2, 0.118, 0., 8.1e7, 312),
        add(1, "Windows Search", &format!("{s}SearchIndexer.exe"), 1, 0.011, 0., 6.2e5, 74), add(1, "Task Scheduler", &format!("{s}taskhostw.exe"), 2, 0., 0., 0., 21), add(1, "Runtime Broker", &format!("{s}RuntimeBroker.exe"), 4, 0.001, 0., 0., 88),
        add(2, "Desktop Window Manager", &format!("{s}dwm.exe"), 1, 0.013, 0.041, 0., 96), add(2, "Service Host", &format!("{s}svchost.exe"), 61, 0.006, 0., 2.1e4, 780),
    ];
    let n = gs.iter().map(|g| g.ps.len()).sum();
    live.perf.procs = n as u32;
    live.perf.threads = 1180;
    live.perf.handles = 41_300;
    Snap { gs, n, st, live }
}
