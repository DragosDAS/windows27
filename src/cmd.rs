//! Ce se poate face scriind in cautare: setarile Windows si comenzile. Doar adrese pe care Windows le documenteaza.
use crate::sys;

#[derive(Clone, Copy, PartialEq, Debug)]
pub enum Do {
    /// o pagina din setarile Windows
    Page(&'static str),
    /// un program din Windows, cu ce primeste
    Tool(&'static str, &'static str),
    /// ca in meniul Start: 0 blocheaza, 1 repaus, 2 reporneste, 3 opreste, 4 iese din cont
    Power(u8),
    Shot, Tasks, Clips, /** ce ai copiat, catre alt aparat */ Beam, Bin, EmptyBin, Mute, Wifi, Bluetooth, Desktop,
}
/// `words`: alte cuvinte dupa care se gaseste.
pub struct Cmd { pub name: &'static str, words: &'static str, pub ic: char, pub run: Do }
const fn c(name: &'static str, words: &'static str, ic: char, run: Do) -> Cmd { Cmd { name, words, ic, run } }
const fn s(name: &'static str, words: &'static str, ic: char, page: &'static str) -> Cmd { Cmd { name, words, ic, run: Do::Page(page) } }
use Do::*;
pub const ALL: &[Cmd] = &[
    c("Lock", "lock screen", '\u{E72E}', Power(0)), c("Sleep", "suspend", '\u{E708}', Power(1)), c("Restart", "reboot", '\u{E777}', Power(2)), c("Shut down", "shutdown power off turn", '\u{E7E8}', Power(3)), c("Sign out", "log off logout signout", '\u{F3B1}', Power(4)),
    c("Take a screenshot", "snip capture picture", '\u{E722}', Shot), c("Task Manager", "processes performance cpu", '\u{E9D9}', Tasks), c("Clipboard history", "copied paste", '\u{E77F}', Clips), c("Send what I copied", "phone device nearby share localsend clipboard", '\u{E724}', Beam),
    c("Open Recycle Bin", "trash deleted", '\u{E74D}', Bin), c("Empty Recycle Bin", "trash delete", '\u{E74D}', EmptyBin), c("Mute or unmute", "sound volume silence", '\u{E74F}', Mute),
    c("Turn Wi-Fi on or off", "wifi wireless", '\u{E701}', Wifi), c("Turn Bluetooth on or off", "wireless", '\u{E702}', Bluetooth), c("Show desktop", "minimize all", '\u{E7F4}', Desktop),
    s("Bluetooth and devices", "pair headphones", '\u{E702}', "bluetooth"), s("Wi-Fi", "wifi wireless network internet", '\u{E701}', "network-wifi"), s("Network and internet", "ethernet ip address connection", '\u{E774}', "network-status"),
    s("VPN", "network", '\u{E705}', "network-vpn"), s("Mobile hotspot", "share internet tethering", '\u{E88A}', "network-mobilehotspot"), s("Airplane mode", "flight", '\u{E709}', "network-airplanemode"), s("Proxy", "network", '\u{E774}', "network-proxy"),
    s("Display settings", "screen resolution monitor scale hdr refresh rate brightness", '\u{E7F4}', "display"), s("Night light", "blue light warm", '\u{E708}', "nightlight"), s("Graphics settings", "gpu", '\u{E7F4}', "display-advancedgraphics"),
    s("Sound settings", "audio speakers microphone output input", '\u{E767}', "sound"), s("Notifications", "do not disturb focus", '\u{EA8F}', "notifications"), s("Focus", "concentration do not disturb", '\u{E708}', "focus"),
    s("Power and battery", "sleep energy plan saver", '\u{E83F}', "powersleep"), s("Storage", "disk space cleanup free", '\u{EDA2}', "storagesense"), s("Multitasking", "snap windows virtual desktops", '\u{E7C4}', "multitasking"), s("Projecting to this PC", "cast wireless display miracast", '\u{EBC6}', "project"),
    s("Remote Desktop", "rdp", '\u{E8AF}', "remotedesktop"), s("About this PC", "system info specs version name rename", '\u{E946}', "about"), s("Windows Update", "updates", '\u{E895}', "windowsupdate"), s("Update history", "windows updates installed", '\u{E81C}', "windowsupdate-history"),
    s("Recovery", "reset advanced startup", '\u{E777}', "recovery"), s("Activation", "license product key", '\u{E8D7}', "activation"), s("Troubleshoot", "fix problems", '\u{E90F}', "troubleshoot"), s("For developers", "developer mode sudo", '\u{EC7A}', "developers"),
    s("Background", "wallpaper desktop picture", '\u{E91B}', "personalization-background"), s("Colors", "dark mode light mode accent theme", '\u{E790}', "colors"), s("Themes", "personalize icons cursor", '\u{E771}', "themes"), s("Lock screen", "picture", '\u{E72E}', "lockscreen"), s("Fonts", "typeface", '\u{E8D2}', "fonts"),
    s("Installed apps", "uninstall remove programs features", '\u{ECAA}', "appsfeatures"), s("Default apps", "browser open with", '\u{E71D}', "defaultapps"), s("Startup apps", "autostart boot", '\u{E7B5}', "startupapps"), s("Optional features", "windows components", '\u{E710}', "optionalfeatures"),
    s("Your account", "profile picture microsoft", '\u{E77B}', "yourinfo"), s("Sign-in options", "password pin fingerprint face hello", '\u{E8D7}', "signinoptions"), s("Other users", "family accounts add", '\u{E716}', "otherusers"), s("Email and accounts", "mail", '\u{E715}', "emailandaccounts"),
    s("Date and time", "clock time zone", '\u{E823}', "dateandtime"), s("Language and region", "keyboard layout country format", '\u{F2B7}', "regionlanguage"), s("Typing", "keyboard autocorrect suggestions", '\u{E765}', "typing"), s("Speech", "voice", '\u{E720}', "speech"),
    s("Mouse", "pointer speed scroll buttons", '\u{E962}', "mousetouchpad"), s("Touchpad", "gestures", '\u{EFA5}', "devices-touchpad"), s("Printers and scanners", "print", '\u{E749}', "printers"), s("USB", "devices", '\u{E88E}', "usb"), s("Cameras", "webcam", '\u{E722}', "camera"),
    s("Game Mode", "gaming", '\u{E7FC}', "gaming-gamemode"), s("Game captures", "recording gaming clips", '\u{E7FC}', "gaming-gamedvr"), s("Text size", "accessibility bigger", '\u{E8E9}', "easeofaccess-display"), s("Magnifier", "zoom accessibility", '\u{E71E}', "easeofaccess-magnifier"), s("Visual effects", "animations transparency", '\u{E790}', "easeofaccess-visualeffects"),
    s("Privacy", "permissions", '\u{E72E}', "privacy"), s("Camera privacy", "permissions webcam", '\u{E722}', "privacy-webcam"), s("Microphone privacy", "permissions", '\u{E720}', "privacy-microphone"), s("Location", "privacy gps", '\u{E81D}', "privacy-location"), s("Windows Security", "antivirus defender firewall virus", '\u{EA18}', "windowsdefender"),
    s("Clipboard settings", "sync history", '\u{E77F}', "clipboard"), s("Taskbar settings", "windows", '\u{E90E}', "taskbar"), s("Windows settings", "control options", '\u{E713}', ""),
    c("Control Panel", "classic", '\u{E713}', Tool("control.exe", "")), c("Device Manager", "drivers hardware", '\u{E772}', Tool("devmgmt.msc", "")), c("Disk Management", "partitions format drive letter", '\u{EDA2}', Tool("diskmgmt.msc", "")),
    c("Network connections", "adapters ethernet ncpa", '\u{E968}', Tool("ncpa.cpl", "")), c("Programs and Features", "uninstall appwiz", '\u{ECAA}', Tool("appwiz.cpl", "")), c("Sound devices", "mmsys playback recording classic", '\u{E7F5}', Tool("mmsys.cpl", "")),
    c("System properties", "sysdm advanced computer name", '\u{E770}', Tool("SystemPropertiesAdvanced.exe", "")), c("Environment variables", "path", '\u{E943}', Tool("rundll32.exe", "sysdm.cpl,EditEnvironmentVariables")), c("Power plans", "energy high performance", '\u{E945}', Tool("powercfg.cpl", "")), c("Mouse properties", "pointer main.cpl classic", '\u{E962}', Tool("main.cpl", "")),
];

/// Cat de bine se potriveste: 0 e chiar numele, 1 incepe asa, 2 un cuvant din nume, 3 unul din celelalte. Doar inceputuri
/// de cuvant, ca „ock” sa nu aduca „Lock”.
fn fit(c: &Cmd, q: &str) -> Option<i32> {
    let n = c.name.to_lowercase();
    if n == q { return Some(0) }
    if n.starts_with(q) { return Some(1) }
    let has = |s: &str, w: &str| s.split([' ', '-']).any(|x| x.starts_with(w));
    if q.split_whitespace().all(|w| has(&n, w)) { return Some(2) }
    q.split_whitespace().all(|w| has(&n, w) || has(c.words, w)).then_some(3)
}
/// Cele mai potrivite, cu cat de bine se potriveste fiecare.
pub fn find(q: &str) -> Vec<(i32, usize)> {
    if q.chars().count() < 2 { return vec![] }
    let mut v: Vec<(i32, usize)> = ALL.iter().enumerate().filter_map(|(i, c)| Some((fit(c, q)? * 1000 + c.name.len() as i32, i))).collect();
    v.sort();
    v
}
/// Cele care se intreaba o data: nu se pot intoarce.
pub fn ask(d: Do) -> Option<&'static str> {
    match d { Power(2) => Some("Press Enter again to restart"), Power(3) => Some("Press Enter again to shut down"), Power(4) => Some("Press Enter again to sign out"), EmptyBin => Some("Press Enter again to delete it all"), _ => None }
}
/// Ce tine doar de Windows; restul il face dockul.
pub fn run(d: Do) {
    // probele nu deschid nimic si nu opresc nimic
    #[cfg(feature = "probe")]
    if crate::demo() { return crate::log(&format!("COMANDA {d:?}")) }
    match d {
        Page(p) => sys::open(&format!("ms-settings:{p}")),
        Tool(f, a) => if a.is_empty() { sys::open(f) } else { let _ = std::process::Command::new(f).args(a.split(' ')).spawn(); },
        Power(n) => sys::power(n),
        _ => {}
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    fn top(q: &str) -> &'static str { find(q).first().map_or("", |x| ALL[x.1].name) }
    #[test] fn words_lead_to_the_right_place() {
        for (q, n) in [("lock", "Lock"), ("restart", "Restart"), ("reboot", "Restart"), ("bluetooth", "Bluetooth and devices"), ("blue", "Bluetooth and devices"), ("shut", "Shut down"), ("dark mode", "Colors"), ("wallpaper", "Background"), ("empty", "Empty Recycle Bin"), ("drivers", "Device Manager"), ("uninstall", "Installed apps"), ("vpn", "VPN"), ("resolution", "Display settings"), ("wi-fi", "Wi-Fi"), ("wifi", "Wi-Fi"), ("path", "Environment variables")] { assert_eq!(top(q), n, "{q}") }
        // o singura litera sau o bucata din mijlocul unui cuvant nu aduc nimic
        assert!(find("l").is_empty() && find("ock").is_empty());
    }
    #[test] fn every_command_is_written_once() {
        for (i, c) in ALL.iter().enumerate() {
            assert!(ALL.iter().skip(i + 1).all(|o| o.name != c.name && o.run != c.run), "{}", c.name);
            assert!(c.words.chars().all(|x| !x.is_uppercase()), "{}", c.name);
        }
        // tot ce nu se poate intoarce intreaba intai
        assert!(ALL.iter().filter(|c| matches!(c.run, Power(2..) | EmptyBin)).all(|c| ask(c.run).is_some()));
    }
}
