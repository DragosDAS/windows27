//! Desktopurile virtuale ale Windows: cate sunt si pe care esti. Windows le scrie in registru si ne trezeste cand se
//! schimba ceva; mutatul se face cu scurtaturile lui, ca sa nu depindem de nimic ascuns.
use crate::app::{post, Ui};
use crate::{keys, sys};
use std::sync::atomic::{AtomicIsize, Ordering::*};
use windows::core::*;
use windows::Win32::Foundation::*;
use windows::Win32::System::Registry::*;
use windows::Win32::System::Threading::*;
use windows::Win32::UI::Input::KeyboardAndMouse::*;

#[derive(Clone, Default, PartialEq, Debug)]
pub struct Desks { pub now: usize, pub names: Vec<String> }

fn root() -> String {
    // probele au desktopurile lor, inventate
    #[cfg(feature = "probe")]
    if let Ok(s) = std::env::var("ABUR_DESKTOPURI") { return s }
    "Software\\Microsoft\\Windows\\CurrentVersion\\Explorer\\VirtualDesktops".into()
}
fn bytes(key: &str, val: PCWSTR, kind: REG_ROUTINE_FLAGS) -> Option<Vec<u8>> {
    let (k, mut n) = (sys::wide(key), 0u32);
    unsafe {
        RegGetValueW(HKEY_CURRENT_USER, PCWSTR(k.as_ptr()), val, kind, None, None, Some(&mut n)).ok().ok()?;
        let mut b = vec![0u8; n as usize];
        RegGetValueW(HKEY_CURRENT_USER, PCWSTR(k.as_ptr()), val, kind, None, Some(b.as_mut_ptr() as _), Some(&mut n)).ok().ok()?;
        b.truncate(n as usize);
        Some(b)
    }
}
/// Numele unei chei: `{D0E1…}`, din cei 16 octeti.
fn guid(b: &[u8]) -> String {
    let n = |v: &[u8]| v.iter().map(|b| format!("{b:02X}")).collect::<String>();
    let back = |v: &[u8]| v.iter().rev().map(|b| format!("{b:02X}")).collect::<String>();
    format!("{{{}-{}-{}-{}-{}}}", back(&b[..4]), back(&b[4..6]), back(&b[6..8]), n(&b[8..10]), n(&b[10..16]))
}
pub fn read() -> Desks {
    let r = root();
    let all = bytes(&r, w!("VirtualDesktopIDs"), RRF_RT_REG_BINARY).unwrap_or_default();
    // Windows 10 il tine pe al sau la sesiunea ta
    let now = bytes(&r, w!("CurrentVirtualDesktop"), RRF_RT_REG_BINARY).or_else(|| {
        let mut s = 0;
        unsafe { windows::Win32::System::RemoteDesktop::ProcessIdToSessionId(std::process::id(), &mut s).ok()?; }
        bytes(&format!("Software\\Microsoft\\Windows\\CurrentVersion\\Explorer\\SessionInfo\\{s}\\VirtualDesktops"), w!("CurrentVirtualDesktop"), RRF_RT_REG_BINARY)
    }).unwrap_or_default();
    sort(&all, &now, |g| bytes(&format!("{r}\\Desktops\\{g}"), w!("Name"), RRF_RT_REG_SZ).map(|b| String::from_utf16_lossy(&b.chunks_exact(2).map(|c| u16::from_le_bytes([c[0], c[1]])).take_while(|c| *c != 0).collect::<Vec<_>>())))
}
fn sort(all: &[u8], now: &[u8], name: impl Fn(&str) -> Option<String>) -> Desks {
    let names: Vec<String> = all.chunks_exact(16).enumerate().map(|(i, g)| name(&guid(g)).filter(|n| !n.is_empty()).unwrap_or_else(|| format!("Desktop {}", i + 1))).collect();
    // cat nu ai facut niciunul in plus, Windows nu scrie nimic
    if names.is_empty() { return Desks { now: 0, names: vec!["Desktop 1".into()] } }
    Desks { now: all.chunks_exact(16).position(|g| g == now).unwrap_or(0), names }
}

/// Semnul cu care se opreste firul care asteapta; 0 cand nu merge niciunul.
static STOP: AtomicIsize = AtomicIsize::new(0);
pub fn start() {
    if STOP.load(SeqCst) != 0 { return }
    let Ok(end) = (unsafe { CreateEventW(None, true, false, None) }) else { return };
    let end = end.0 as isize;
    STOP.store(end, SeqCst);
    let _ = std::thread::Builder::new().stack_size(128 << 10).spawn(move || unsafe {
        let end = HANDLE(end as _);
        let (k, mut h) = (sys::wide(&root()), HKEY::default());
        if let (Ok(()), Ok(ev)) = (RegOpenKeyExW(HKEY_CURRENT_USER, PCWSTR(k.as_ptr()), None, KEY_NOTIFY, &mut h).ok(), CreateEventW(None, false, false, None)) {
            loop {
                if RegNotifyChangeKeyValue(h, true, REG_NOTIFY_CHANGE_NAME | REG_NOTIFY_CHANGE_LAST_SET, Some(ev), true).is_err() { break }
                // intai cerem vestea, apoi citim: ce se schimba intre ele tot ajunge la noi
                post(Ui::Desks(read()));
                if WaitForMultipleObjects(&[end, ev], false, INFINITE) != WAIT_EVENT(WAIT_OBJECT_0.0 + 1) { break }
            }
            let _ = CloseHandle(ev);
            let _ = RegCloseKey(h);
        } else { post(Ui::Desks(read())) }
        let _ = CloseHandle(end);
    });
}
pub fn stop() { let h = STOP.swap(0, SeqCst); if h != 0 { unsafe { let _ = SetEvent(HANDLE(h as _)); } } }

/// Trece pe alt desktop: atatea apasari de Ctrl+Win+sageata cate sunt pana acolo.
pub fn go(from: usize, to: usize) { for _ in 0..from.abs_diff(to) { keys::combo(&[VK_LCONTROL, VK_LWIN, if to > from { VK_RIGHT } else { VK_LEFT }]) } }
pub fn add() { keys::combo(&[VK_LCONTROL, VK_LWIN, VK_D]) }
pub fn close() { keys::combo(&[VK_LCONTROL, VK_LWIN, VK_F4]) }
pub fn all() { keys::combo(&[VK_LWIN, VK_TAB]) }

#[cfg(test)]
mod tests {
    use super::*;
    #[test] fn desktops_come_in_order() {
        let a: Vec<u8> = (1..=16).collect();
        let b: Vec<u8> = (17..=32).collect();
        let all = [a.clone(), b.clone()].concat();
        assert_eq!(guid(&a), "{04030201-0605-0807-090A-0B0C0D0E0F10}");
        let d = sort(&all, &b, |g| (g == guid(&b)).then(|| "Work".to_string()));
        assert_eq!(d, Desks { now: 1, names: vec!["Desktop 1".into(), "Work".into()] });
        // nimic scris inca, sau ceva ce nu se potriveste
        assert_eq!(sort(&[], &[], |_| None), Desks { now: 0, names: vec!["Desktop 1".into()] });
        assert_eq!(sort(&all, &[0; 16], |_| Some(String::new())).now, 0);
    }
}
