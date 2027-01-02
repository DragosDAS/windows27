#![windows_subsystem = "windows"]
#![allow(unsafe_op_in_unsafe_fn, non_upper_case_globals)]
mod app; mod apps; mod badge; mod beam; mod boot; mod calc; mod clip; mod cmd; mod desks; mod edit; mod files; mod gear; mod gfx; mod hidpp; mod grab;
mod grow; mod keys; mod lean; mod links; mod media; mod menu; mod mouse; mod net; mod ocr; mod opts; mod pages; mod ram; mod rest; mod text; mod prog; mod qr; mod screen; mod setup; mod shot; mod sound; mod stats; mod sys; mod task; mod tools; mod tray; mod update;
use std::io::Write;
use windows::core::*;
use windows::Win32::Foundation::*;
use windows::Win32::System::Com::*;
use windows::Win32::System::Threading::*;
use windows::Win32::UI::HiDpi::*;

/// Calea oficiala RivaTuner de a cere "nu te atasa la mine" (vezi build.rs).
#[no_mangle]
#[used]
pub static RTSSHooksCompatibility: u32 = 0;

pub fn log(s: &str) {
    if let Ok(mut f) = std::fs::OpenOptions::new().create(true).append(true).open(std::env::var_os("ABUR_JURNAL").map_or_else(|| sys::here().join("abur.log"), Into::into)) { let _ = writeln!(f, "{s}"); }
}
/// Numai in varianta de probe: date inventate, pentru capturi de ecran.
pub fn demo() -> bool { cfg!(feature = "probe") && std::env::var_os("ABUR_DEMO").is_some() }
#[cfg(feature = "probe")]
pub fn mem(s: &str) {
    use windows::Win32::System::ProcessStatus::*;
    unsafe {
        let mut c = PROCESS_MEMORY_COUNTERS_EX::default();
        let _ = GetProcessMemoryInfo(GetCurrentProcess(), &mut c as *mut _ as _, size_of_val(&c) as u32);
        log(&format!("{s}: {:.1} MB", c.PrivateUsage as f32 / 1048576.));
    }
}
#[cfg(not(feature = "probe"))]
pub fn mem(_: &str) {}
fn main() {
    let a = files::route(std::env::args().collect());
    if apps::helper(&a) || files::desk::main(&a) || files::main(&a) || lean::main(&a) || task::main(&a) || shot::main(&a) || setup::main(&a) || ram::main(&a) || calc::win::main(&a) { return }
    // proba izolata: cat ocupa un proces gol cu fereastra, cu RivaTuner pornit
    #[cfg(feature = "probe")]
    if a.get(1).is_some_and(|x| x == "--mem") {
        unsafe { let _ = CoInitializeEx(None, COINIT_APARTMENTTHREADED); let _ = windows::Win32::UI::WindowsAndMessaging::GetDesktopWindow(); }
        std::thread::sleep(std::time::Duration::from_secs(4));
        mem("proba");
        return;
    }
    // paznicul: daca aplicatia moare oricum, taskbar-ul Windows tot se intoarce
    // il porneste un proces care iese imediat, ca "End task" pe Abur sa nu-l gaseasca printre copiii lui
    if a.len() == 3 && a[1] == "--guard" { let _ = sys::me(&["--guard".into(), a[2].clone(), "singur".into()]).spawn(); return }
    if a.len() == 4 && a[1] == "--guard" {
        unsafe {
            if let Ok(p) = OpenProcess(PROCESS_SYNCHRONIZE, false, a[2].parse().unwrap_or(0)) { sys::trim(); WaitForSingleObject(p, INFINITE); }
            let _ = SetProcessDpiAwarenessContext(DPI_AWARENESS_CONTEXT_PER_MONITOR_AWARE_V2);
        }
        if !update::handed() { sys::restore() }
        return;
    }
    update::take_over(&a);
    mem("intrare");
    unsafe {
        let _ = CreateMutexW(None, true, w!("Abur.unic"));
        // merge deja: pornit inca o data inseamna ca il cauti, deci iti aratam setarile
        if GetLastError() == ERROR_ALREADY_EXISTS && !demo() { if a.len() == 1 { setup::open("") } return }
        let _ = SetProcessDpiAwarenessContext(DPI_AWARENESS_CONTEXT_PER_MONITOR_AWARE_V2);
        mem("dpi");
        let _ = CoInitializeEx(None, COINIT_APARTMENTTHREADED);
    }
    std::panic::set_hook(Box::new(|i| { sys::restore(); log(&format!("panica: {i}")) }));
    mem("start");
    if let Err(e) = app::run() { sys::restore(); log(&format!("eroare: {e}")) }
}
