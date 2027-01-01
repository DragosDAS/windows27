//! Tasta Windows si Alt+Tab, prinse inainte sa ajunga la Windows.
//! Are firul ei si nu face nimic altceva: o tasta nu asteapta niciodata dupa desenele noastre. Daca restul
//! aplicatiei nu mai raspunde, tastele trec mai departe si merg ca inainte.
use crate::app;
use std::sync::atomic::{AtomicU8, Ordering::*};
use windows::Win32::Foundation::*;
use windows::Win32::System::LibraryLoader::GetModuleHandleW;
use windows::Win32::System::Threading::*;
use windows::Win32::UI::Input::KeyboardAndMouse::*;
use windows::Win32::UI::WindowsAndMessaging::*;

#[derive(Clone, Copy, PartialEq, Debug)]
#[repr(usize)]
pub enum Key { Start = 1, Next, Prev, Left, Right, Up, Down, Go, Cancel, Shut, Files }
pub const ALL: [Key; 11] = [Key::Start, Key::Next, Key::Prev, Key::Left, Key::Right, Key::Up, Key::Down, Key::Go, Key::Cancel, Key::Shut, Key::Files];

/// Comutatorul de ferestre: 0 inchis, 1 deschis cat tii Alt, 2 ramane deschis (Ctrl+Alt+Tab).
static SWITCH: AtomicU8 = AtomicU8::new(0);
/// Tasta Windows: 0 sus, 1 apasata singura, 2 apasata impreuna cu alta.
static WIN: AtomicU8 = AtomicU8::new(0);
/// Semnul pe tastele trimise de noi, ca sa nu le prindem tot noi.
const MARK: usize = 0x4162_7572;
/// O tasta care nu exista. Apasata intre timp, Windows nu mai crede ca Alt sau tasta Windows a fost apasata singura.
const NONE: u16 = 0xE8;

pub fn start() {
    let _ = std::thread::Builder::new().stack_size(128 * 1024).spawn(|| unsafe {
        let _ = SetThreadPriority(GetCurrentThread(), THREAD_PRIORITY_HIGHEST);
        let Ok(me) = GetModuleHandleW(None) else { return };
        if let Err(e) = SetWindowsHookExW(WH_KEYBOARD_LL, Some(hook), Some(me.into()), 0) { return crate::log(&format!("taste: {e}")) }
        let mut m = MSG::default();
        while GetMessageW(&mut m, None, 0, 0).as_bool() { DispatchMessageW(&m); }
    });
}
/// Comutatorul s-a inchis altfel decat din taste (clic, fereastra disparuta).
pub fn closed() { SWITCH.store(0, SeqCst) }
/// Se tine deschis doar cat e apasat Alt?
pub fn held() -> bool { SWITCH.load(SeqCst) == 1 }
pub fn down(v: VIRTUAL_KEY) -> bool { unsafe { GetAsyncKeyState(v.0 as i32) < 0 } }

fn send(v: &[(u16, u16, KEYBD_EVENT_FLAGS)]) {
    let v: Vec<INPUT> = v.iter().map(|k| INPUT { r#type: INPUT_KEYBOARD, Anonymous: INPUT_0 { ki: KEYBDINPUT { wVk: VIRTUAL_KEY(k.0), wScan: k.1, dwFlags: k.2, time: 0, dwExtraInfo: MARK } } }).collect();
    unsafe { SendInput(&v, size_of::<INPUT>() as i32); }
}

unsafe extern "system" fn hook(n: i32, w: WPARAM, l: LPARAM) -> LRESULT {
    let pass = || CallNextHookEx(None, n, w, l);
    if n != 0 { return pass() }
    let k = &*(l.0 as *const KBDLLHOOKSTRUCT);
    if k.dwExtraInfo == MARK { return pass() }
    if take(k, matches!(w.0 as u32, WM_KEYDOWN | WM_SYSKEYDOWN)) { LRESULT(1) } else { pass() }
}
/// Spune daca tasta ramane la noi.
unsafe fn take(k: &KBDLLHOOKSTRUCT, press: bool) -> bool {
    const TAP: KEYBD_EVENT_FLAGS = KEYBD_EVENT_FLAGS(0);
    let v = VIRTUAL_KEY(k.vkCode as u16);
    let ctl = app::ctl();
    let say = |k: Key| { let _ = PostMessageW(Some(ctl), app::A_KEY, WPARAM(k as usize), LPARAM(0)); true };
    let shift = || down(VK_SHIFT);
    let modifier = matches!(v, VK_LMENU | VK_RMENU | VK_MENU | VK_LCONTROL | VK_RCONTROL | VK_CONTROL | VK_LSHIFT | VK_RSHIFT | VK_SHIFT);

    // ---- comutatorul e deschis: toate tastele sunt ale lui
    let open = SWITCH.load(SeqCst);
    if open != 0 {
        if matches!(v, VK_LMENU | VK_RMENU | VK_MENU) && !press && open == 1 { SWITCH.store(0, SeqCst); say(Key::Go); return false }
        if modifier || v == VK_LWIN || v == VK_RWIN { return false }
        if !press { return true }
        return match v {
            VK_TAB => say(if shift() { Key::Prev } else { Key::Next }),
            VK_LEFT => say(Key::Left), VK_RIGHT => say(Key::Right), VK_UP => say(Key::Up), VK_DOWN => say(Key::Down),
            VK_DELETE => say(Key::Shut),
            VK_ESCAPE => { SWITCH.store(0, SeqCst); say(Key::Cancel) }
            VK_RETURN | VK_SPACE => { SWITCH.store(0, SeqCst); say(Key::Go) }
            _ => true,
        };
    }
    // ---- tasta Windows apasata si lasata singura
    if v == VK_LWIN || v == VK_RWIN {
        if press {
            // cat o tii apasata vine de mai multe ori; conteaza doar prima
            if !down(v) { WIN.store(if down(VK_CONTROL) || down(VK_MENU) || shift() { 2 } else { 1 }, SeqCst) }
            return false;
        }
        if WIN.swap(0, SeqCst) != 1 || IsHungAppWindow(ctl).as_bool() { return false }
        send(&[(NONE, 0, TAP), (NONE, 0, KEYEVENTF_KEYUP), (v.0, k.scanCode as u16, KEYEVENTF_KEYUP | KEYEVENTF_EXTENDEDKEY)]);
        return say(Key::Start);
    }
    if !press { return false }
    if WIN.load(SeqCst) == 1 { WIN.store(2, SeqCst) }
    // Win+E: fereastra noastra de fisiere
    if v == VK_E && (down(VK_LWIN) || down(VK_RWIN)) && !down(VK_CONTROL) && !down(VK_MENU) && !shift() && !IsHungAppWindow(ctl).as_bool() {
        send(&[(NONE, 0, TAP), (NONE, 0, KEYEVENTF_KEYUP)]);
        return say(Key::Files);
    }
    // cand e apasat si Ctrl, semnul pentru Alt lipseste
    let alt = k.flags.0 & LLKHF_ALTDOWN.0 != 0 || down(VK_MENU);
    if v == VK_TAB && alt && !down(VK_LWIN) && !down(VK_RWIN) && !IsHungAppWindow(ctl).as_bool() {
        SWITCH.store(if down(VK_CONTROL) { 2 } else { 1 }, SeqCst);
        send(&[(NONE, 0, TAP), (NONE, 0, KEYEVENTF_KEYUP)]);
        return say(if shift() { Key::Prev } else { Key::Next });
    }
    // Ctrl+Esc deschide si el meniul Start
    if v == VK_ESCAPE && !alt && down(VK_CONTROL) && !shift() && !IsHungAppWindow(ctl).as_bool() { return say(Key::Start) }
    false
}
