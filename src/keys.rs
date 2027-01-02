//! Tasta Windows si Alt+Tab, prinse inainte sa ajunga la Windows.
//! Are firul ei si nu face nimic altceva: o tasta nu asteapta niciodata dupa desenele noastre. Daca restul
//! aplicatiei nu mai raspunde, tastele trec mai departe si merg ca inainte.
use crate::{app, opts, opts::S};
use std::sync::atomic::{AtomicU16, AtomicU32, AtomicU8, Ordering::*};
use windows::Win32::Foundation::*;
use windows::Win32::System::LibraryLoader::GetModuleHandleW;
use windows::Win32::System::Threading::*;
use windows::Win32::UI::Input::KeyboardAndMouse::*;
use windows::Win32::UI::WindowsAndMessaging::*;

#[derive(Clone, Copy, PartialEq, Debug)]
#[repr(usize)]
pub enum Key { Start = 1, Next, Prev, Left, Right, Up, Down, Go, Cancel, Shut, Files, Tasks, Clips, Snip, /** a cata iconita din dock, de la 0; cu 100 in plus, o fereastra noua */ Nth, Calc }
pub const ALL: [Key; 16] = [Key::Start, Key::Next, Key::Prev, Key::Left, Key::Right, Key::Up, Key::Down, Key::Go, Key::Cancel, Key::Shut, Key::Files, Key::Tasks, Key::Clips, Key::Snip, Key::Nth, Key::Calc];

/// Comutatorul de ferestre: 0 inchis, 1 deschis cat tii Alt, 2 ramane deschis (Ctrl+Alt+Tab).
static SWITCH: AtomicU8 = AtomicU8::new(0);
/// Tasta Windows: 0 sus, 1 apasata singura, 2 apasata impreuna cu alta.
static WIN: AtomicU8 = AtomicU8::new(0);
/// Cifra sau Esc tinuta apasata: cat o tii, vine de mai multe ori, dar conteaza o data.
static HELD: AtomicU16 = AtomicU16::new(0);
/// Cand a venit ultima data. Daca ecranul s-a blocat intre timp, ridicarea tastei n-a mai ajuns la noi.
static LAST: AtomicU32 = AtomicU32::new(0);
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
/// O scurtatura a Windows, apasata de noi: pe rand in jos, apoi inapoi in sus.
pub fn combo(v: &[VIRTUAL_KEY]) {
    #[cfg(feature = "probe")]
    if crate::demo() { return crate::log(&format!("APAS {:?}", v.iter().map(|k| k.0).collect::<Vec<_>>())) }
    let one = |k: &VIRTUAL_KEY, up: bool| {
        let far = matches!(*k, VK_LEFT | VK_RIGHT | VK_UP | VK_DOWN | VK_LWIN | VK_RWIN | VK_RCONTROL | VK_RMENU);
        (k.0, unsafe { MapVirtualKeyW(k.0 as u32, MAPVK_VK_TO_VSC) as u16 }, KEYBD_EVENT_FLAGS(if up { KEYEVENTF_KEYUP.0 } else { 0 } | if far { KEYEVENTF_EXTENDEDKEY.0 } else { 0 }))
    };
    send(&v.iter().map(|k| one(k, false)).chain(v.iter().rev().map(|k| one(k, true))).collect::<Vec<_>>());
}
/// Ctrl+V in fereastra din fata. Tastele ramase apasate (Shift de la Shift+Enter) l-ar face alta scurtatura.
pub fn paste() {
    const TAP: KEYBD_EVENT_FLAGS = KEYBD_EVENT_FLAGS(0);
    let code = |k: VIRTUAL_KEY| unsafe { MapVirtualKeyW(k.0 as u32, MAPVK_VK_TO_VSC) as u16 };
    let mut v = vec![];
    if [VK_LWIN, VK_RWIN, VK_MENU].into_iter().any(down) { v.extend([(NONE, 0, TAP), (NONE, 0, KEYEVENTF_KEYUP)]) }
    for k in [VK_LSHIFT, VK_RSHIFT, VK_LMENU, VK_LCONTROL] { if down(k) { v.push((k.0, code(k), KEYEVENTF_KEYUP)) } }
    for k in [VK_RMENU, VK_RCONTROL, VK_LWIN, VK_RWIN] { if down(k) { v.push((k.0, code(k), KEYEVENTF_KEYUP | KEYEVENTF_EXTENDEDKEY)) } }
    let (c, k) = ((VK_CONTROL.0, code(VK_CONTROL)), (VK_V.0, code(VK_V)));
    v.extend([(c.0, c.1, TAP), (k.0, k.1, TAP), (k.0, k.1, KEYEVENTF_KEYUP), (c.0, c.1, KEYEVENTF_KEYUP)]);
    send(&v);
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
    let tell = |k: Key, n: isize| { let _ = PostMessageW(Some(ctl), app::A_KEY, WPARAM(k as usize), LPARAM(n)); true };
    let say = |k: Key| tell(k, 0);
    let shift = || down(VK_SHIFT);
    let modifier = matches!(v, VK_LMENU | VK_RMENU | VK_MENU | VK_LCONTROL | VK_RCONTROL | VK_CONTROL | VK_LSHIFT | VK_RSHIFT | VK_SHIFT);

    let hold = || { HELD.store(v.0, SeqCst); LAST.store(k.time, SeqCst) };
    let mut held = HELD.load(SeqCst) == v.0;
    if held && k.time.wrapping_sub(LAST.load(SeqCst)) > 1500 { HELD.store(0, SeqCst); held = false }
    if held {
        LAST.store(k.time, SeqCst);
        if !press { HELD.store(0, SeqCst) }
        return true;
    }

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
        if WIN.swap(0, SeqCst) != 1 || !opts::on(S::Win) || IsHungAppWindow(ctl).as_bool() { return false }
        send(&[(NONE, 0, TAP), (NONE, 0, KEYEVENTF_KEYUP), (v.0, k.scanCode as u16, KEYEVENTF_KEYUP | KEYEVENTF_EXTENDEDKEY)]);
        return say(Key::Start);
    }
    if !press { return false }
    if WIN.load(SeqCst) == 1 { WIN.store(2, SeqCst) }
    // Win+E: fereastra noastra de fisiere
    if v == VK_E && opts::on(S::WinE) && (down(VK_LWIN) || down(VK_RWIN)) && !down(VK_CONTROL) && !down(VK_MENU) && !shift() && !IsHungAppWindow(ctl).as_bool() {
        send(&[(NONE, 0, TAP), (NONE, 0, KEYEVENTF_KEYUP)]);
        return say(Key::Files);
    }
    // Win+V: ce ai copiat
    if v == VK_V && opts::on(S::WinV) && (down(VK_LWIN) || down(VK_RWIN)) && !down(VK_CONTROL) && !down(VK_MENU) && !shift() && !IsHungAppWindow(ctl).as_bool() {
        hold();
        send(&[(NONE, 0, TAP), (NONE, 0, KEYEVENTF_KEYUP)]);
        return say(Key::Clips);
    }
    // Win+Shift+S: captura de ecran; Print Screen, la fel
    let win = down(VK_LWIN) || down(VK_RWIN);
    if (v == VK_S && win && shift() && opts::on(S::Snip) || v == VK_SNAPSHOT && !win && !shift() && opts::on(S::PrtSc)) && !down(VK_CONTROL) && !down(VK_MENU) && !IsHungAppWindow(ctl).as_bool() {
        hold();
        if win { send(&[(NONE, 0, TAP), (NONE, 0, KEYEVENTF_KEYUP)]) }
        return say(Key::Snip);
    }
    // tasta de calculator de pe unele tastaturi
    if v == VK_LAUNCH_APP2 && opts::on(S::Calc) && !IsHungAppWindow(ctl).as_bool() { hold(); return say(Key::Calc) }
    // Win+1…9: a cata iconita din dock; cu Shift, o fereastra noua a ei
    if (VK_1.0..=VK_9.0).contains(&v.0) && opts::on(S::WinNum) && (down(VK_LWIN) || down(VK_RWIN)) && !down(VK_CONTROL) && !down(VK_MENU) && !IsHungAppWindow(ctl).as_bool() {
        hold();
        send(&[(NONE, 0, TAP), (NONE, 0, KEYEVENTF_KEYUP)]);
        return tell(Key::Nth, (v.0 - VK_1.0) as isize + if shift() { 100 } else { 0 });
    }
    // cand e apasat si Ctrl, semnul pentru Alt lipseste
    let alt = k.flags.0 & LLKHF_ALTDOWN.0 != 0 || down(VK_MENU);
    if v == VK_TAB && alt && opts::on(S::AltTab) && !down(VK_LWIN) && !down(VK_RWIN) && !IsHungAppWindow(ctl).as_bool() {
        SWITCH.store(if down(VK_CONTROL) { 2 } else { 1 }, SeqCst);
        send(&[(NONE, 0, TAP), (NONE, 0, KEYEVENTF_KEYUP)]);
        return say(if shift() { Key::Prev } else { Key::Next });
    }
    // Ctrl+Esc deschide si el meniul Start
    if v == VK_ESCAPE && !alt && opts::on(S::Win) && down(VK_CONTROL) && !shift() && !IsHungAppWindow(ctl).as_bool() { return say(Key::Start) }
    // Ctrl+Shift+Esc: fereastra noastra de sarcini
    if v == VK_ESCAPE && !alt && opts::on(S::TaskKey) && down(VK_CONTROL) && shift() && !IsHungAppWindow(ctl).as_bool() { hold(); return say(Key::Tasks) }
    false
}
