//! Fereastra de setari. E un proces separat, deci inchisa nu costa nimic. Fiecare schimbare se vede pe loc in dock
//! si in ferestrele deschise; lista lor sta intr-un singur tabel, `PARTS`, din care iese si ce se vede, si cautarea.
use crate::app::{hot_now, Act};
use crate::edit::{Field, To};
use crate::gfx::*;
use crate::{apps, files, lean, menu, opts, opts::S, prog, ram, screen, screen::{How, K}, sound, stats, sys, task, text, update};
use std::cell::RefCell;
use std::collections::HashMap;
use std::sync::atomic::{AtomicIsize, Ordering::SeqCst};
use std::sync::Mutex;
use std::time::{Duration, Instant};
use windows::core::*;
use windows::Win32::Foundation::*;
use windows::Win32::Graphics::Dwm::*;
use windows::Win32::Graphics::Gdi::*;
use windows::Win32::System::Com::*;
use windows::Win32::System::DataExchange::COPYDATASTRUCT;
use windows::Win32::System::LibraryLoader::GetModuleHandleW;
use windows::Win32::UI::Controls::WM_MOUSELEAVE;
use windows::Win32::UI::HiDpi::*;
use windows::Win32::UI::Input::KeyboardAndMouse::*;
use windows::Win32::UI::Shell::*;
use windows::Win32::UI::WindowsAndMessaging::*;

/// `Line` randul intreg, `Part` o bucata din el (al catelea raspuns).
#[derive(Clone, Copy, PartialEq, Debug)]
pub enum A { Page(u8), Line(u16), Part(u16, u8), /** volumul programului al catelea, si sunetul lui oprit */ Vol(u16), Mute(u16), /** aplicatia venita cu Windows, de scos */ Drop(u16), /** programul de dezinstalat */ Gone(u16), /** randul despre ecran sau fundal, si raspunsul la „se vede bine?” */ Set(u16), /** tragi de bara randului, sau ii dai culoarea alba */ Tug(u16), White(u16), Keep, Back, Reset, Find, Wipe, Roll, Min, Max, Close }

const CLASS: PCWSTR = w!("AburSetari");
pub const AUMID: &str = "Abur.Setari";
const A_NEWS: u32 = WM_APP + 1;
const A_FIT: u32 = WM_APP + 2;
const A_GO: u32 = WM_APP + 3;
const A_FACE: u32 = WM_APP + 4;
const A_LEAN: u32 = WM_APP + 5;
const A_SEEN: u32 = WM_APP + 6;
/// un monitor a raspuns mai tarziu cat de luminos e
const A_LIT: u32 = WM_APP + 11;
/// ai ales folderul in care ajung fisierele primite, sau te-ai razgandit
const A_DIR: u32 = WM_APP + 12;
const A_LIST: u32 = WM_APP + 7;
const A_PROG: u32 = WM_APP + 8;
const A_OWN: u32 = WM_APP + 10;
#[cfg(feature = "probe")]
const A_TEST: u32 = WM_APP + 9;
const RAD: f32 = 26.;
const T_TIDY: usize = 1;
const T_SURE: usize = 2;
const T_HEAR: usize = 3;
const T_BACK: usize = 4;
/// luminile de pe pagina lor, in miscare
const T_GLOW: usize = 5;
/// Pagina cu volumul programelor. Ele vin si pleaca, deci nu stau in tabel; la taste au numere de la `VOICE` in sus.
const SOUND: u8 = 7;
const VOICE: usize = 1000;
/// Paginile pentru ecrane si pentru fundal. Randurile lor le da Windows; la taste au numere de la `SETS` in sus.
const SCREEN: u8 = 10;
const TEXT: u8 = 11;
const WALL: u8 = 12;
const LIGHTS: u8 = 13;
/// pagina fiecarui fel de rand din `screen`
const HOME: [u8; 4] = [SCREEN, WALL, TEXT, LIGHTS];
const SETS: usize = 3000;
/// Cat asteapta raspunsul dupa ce s-a schimbat imaginea: pe un ecran negru nu ai cum sa apesi nimic.
const PATIENCE: Duration = Duration::from_secs(15);
/// Pagina cu programele instalate; la taste au numere de la `PROGS` in sus.
const PROG: u8 = 14;
const PROGS: usize = 4000;
/// randul „Keep it like this?”
const ASK: usize = 5000;
/// Pagina cu ce e in plus in Windows; aplicatiile venite cu el au la taste numere de la `EXTRA` in sus.
const LEAN: u8 = 15;
const EXTRA: usize = 2000;
const SIDE: f32 = 224.;
const FAINT: Col = rgb(0xffffff, 0.66);

// ---------- ce se poate schimba ----------
/// Ce nu sta in fisierul nostru: pornirea cu Windows si alegerile ferestrei de fisiere.
#[derive(Clone, Copy, PartialEq, Debug)]
#[repr(usize)]
enum O { Auto, Same, List, Info, Hidden, /** de aici in jos, in ordinea din `lean` */ Index, Report, AdId, Offers, Install, Tips, Start, Lock, Record }
const OWN: [O; 14] = [O::Auto, O::Same, O::List, O::Info, O::Hidden, O::Index, O::Report, O::AdId, O::Offers, O::Install, O::Tips, O::Start, O::Lock, O::Record];
const _: () = assert!(OWN.len() == O::Index as usize + lean::COUNT);
#[derive(Clone, Copy, PartialEq, Debug)]
enum D { City, Places, Mixer, Screen, Theme, Apps, Store, Update, Windows, Page, All, Quit, Tuner, Rgb }
#[derive(Clone, Copy)]
enum Kind {
    Flip(S),
    /// pasul si cum se citeste valoarea
    Slide(S, i32, fn(i32) -> String),
    Pick(S, &'static [&'static str]),
    /// mai multe deodata: ce arata widgetul cu cifre
    Many(S),
    /// latura ecranului si locul de pe ea, cu desene
    Side, Align,
    Hue,
    Own(O), OwnPick(O, [&'static str; 2]),
    Do(D),
}
use Kind::*;
struct Line { name: &'static str, note: &'static str, kind: Kind, /** fara ce nu are rost */ need: Option<fn() -> bool> }
const fn l(name: &'static str, note: &'static str, kind: Kind) -> Line { Line { name, note, kind, need: None } }
const fn n(name: &'static str, note: &'static str, kind: Kind, need: fn() -> bool) -> Line { Line { name, note, kind, need: Some(need) } }
struct Part { page: u8, head: &'static str, lines: &'static [Line] }

const PAGES: [(char, &str, &str); 17] = [
    ('\u{E90E}', "Dock", "dock"), ('\u{E71D}', "Icons and previews", "icons"), ('\u{E721}', "Start and search", "start"), ('\u{E7F4}', "Desktop", "widgets"), ('\u{E823}', "Clock and weather", "clock"),
    ('\u{E8D6}', "Hidden panel", "panel"), ('\u{E765}', "Keyboard", "keys"), ('\u{E767}', "Sound", "sound"), ('\u{E8B7}', "Files", "files"), ('\u{E790}', "Look", "look"), ('\u{E7F8}', "Display", "display"), ('\u{E8D2}', "Text", "text"), ('\u{E771}', "Personalize", "personalize"), ('\u{EA80}', "Lights", "lights"), ('\u{ECAA}', "Installed apps", "apps"), ('\u{EA99}', "Windows Debloat", "windows"), ('\u{E713}', "General", "general"),
];
/// „C:\Unu\Doi\Trei” -> „C:\…\Trei”, doar cat trebuie ca sa incapa.
fn short_path(s: String, fits: impl Fn(&str) -> bool) -> String {
    let v: Vec<&str> = s.split('\\').collect();
    if v.len() < 4 || fits(&s) { return s }
    (2..v.len()).map(|i| format!("{}\\…\\{}", v[0], v[i..].join("\\"))).find(|t| fits(t)).unwrap_or_else(|| format!("…\\{}", v[v.len() - 1]))
}
fn px(v: i32) -> String { format!("{v} px") }
fn mins(v: i32) -> String { format!("{v} min") }
fn pct(v: i32) -> String { format!("{v}%") }
fn ms(v: i32) -> String { if v == 0 { "None".into() } else { format!("{v} ms") } }
const PARTS: &[Part] = &[
    Part { page: 0, head: "Place", lines: &[
        l("Screen edge", "", Side),
        l("Full-size dock", "From one end to the other, like the Windows taskbar.", Flip(S::Full)),
        l("Place on that edge", "", Align),
        l("Show it on", "", Pick(S::Mons, &["All monitors", "Main monitor"])),
    ] },
    Part { page: 0, head: "Size", lines: &[
        l("Dock size", "Icons, buttons and text grow together.", Slide(S::Size, 5, pct)),
        l("Space between icons", "", Slide(S::Space, 1, px)),
        n("Distance from the edge", "", Slide(S::Gap, 1, px), || !opts::on(S::Full)),
        n("Rounded corners", "", Slide(S::Round, 1, px), || !opts::on(S::Full)),
    ] },
    Part { page: 0, head: "Showing and hiding", lines: &[
        n("Hide the dock", "Never keeps it on top of your windows.", Pick(S::Hide, &["Under windows", "Never", "Always"]), || !opts::on(S::Full)),
        n("Hide the full-size dock", "Off: it stays, and maximized windows leave it room.", Flip(S::Tuck), || opts::on(S::Full)),
        l("Wait before it comes back", "How long the pointer rests on the edge.", Slide(S::Wait, 10, ms)),
        l("Reach it in full-screen apps", "Touch the edge during a film. Games are left alone.", Flip(S::Over)),
    ] },
    Part { page: 1, head: "Apps", lines: &[
        l("Show apps that aren't pinned", "Off: only the apps you keep in the dock.", Flip(S::Running)),
        l("Show app names", "", Flip(S::Names)),
        l("Mark under open apps", "", Pick(S::Mark, &["Bar", "Dot", "None"])),
        l("Click the active app to minimize it", "", Flip(S::Again)),
        l("Middle click", "", Pick(S::Middle, &["New window", "Close window", "Nothing"])),
        l("Hop when an app starts", "", Flip(S::Bounce)),
        l("Notification badges", "The mark an app puts on its icon, like how many messages you haven't read.", Pick(S::Badge, &["Top", "Bottom", "None"])),
        l("Progress on icons", "Downloads, copies and exports fill a small bar.", Flip(S::Run)),
        l("Light up apps that call you", "", Flip(S::Call)),
        l("Drop files on icons", "Opens them with that app.", Flip(S::Drop)),
    ] },
    Part { page: 1, head: "Window previews", lines: &[
        l("Show previews", "Rest on an icon to see its windows, live.", Flip(S::Hover)),
        n("Wait before they show", "", Slide(S::HoverWait, 20, ms), || opts::on(S::Hover)),
        n("Preview size", "", Pick(S::HoverSize, &["Small", "Medium", "Large"]), || opts::on(S::Hover)),
        n("Music buttons", "Play, back and next, on the app that plays.", Flip(S::HoverPlay), || opts::on(S::Hover)),
    ] },
    Part { page: 1, head: "Buttons", lines: &[
        l("Start", "", Flip(S::BStart)), l("Search", "", Flip(S::BFind)), l("Virtual desktops", "Click a number to switch, right-click to add one.", Flip(S::BDesk)),
        l("System tray", "", Flip(S::BTray)), l("Tray icons in the dock", "Drag them out of the system tray, next to the clock.", Flip(S::Near)),
        l("Keyboard language", "Appears when you have more than one.", Flip(S::BLang)), l("Volume and connections", "", Flip(S::BSound)),
        l("Battery", "Appears on PCs that have one.", Pick(S::BBatt, &["With percent", "Icon only", "None"])), l("Clock", "", Flip(S::BClock)),
        n("Date under the clock", "", Pick(S::Date, &["2 Jan", "Jan 2", "Sat 2", "02.01", "None"]), || opts::on(S::BClock)),
        l("Scroll over the dock for volume", "", Flip(S::Wheel)),
    ] },
    Part { page: 2, head: "Start", lines: &[
        l("Windows key opens Abur's Start", "Off: it opens the Windows one.", Flip(S::Win)),
        l("What it shows", "You can type to find any app in all of them.", Pick(S::Menu, &["All apps and pinned", "Only pinned", "Only all apps"])),
        l("Folder shortcuts", "Downloads, Documents, Pictures, Videos and This PC.", Flip(S::Dirs)),
        l("Your account", "Your name, with its first letter or your Windows picture.", Pick(S::Face, &["Letter", "Picture", "Hidden"])),
        l("Settings buttons", "Windows settings and Abur settings, next to the power button.", Flip(S::Gear)),
    ] },
    Part { page: 2, head: "Search", lines: &[
        l("Shortcut", "Opens the search bar from anywhere.", Pick(S::Hot, &["Alt + Space", "Ctrl + Space", "Alt + Shift + Space", "None"])),
        l("Find files", "", Flip(S::InFiles)),
        n("Look on all drives", "Your own folders come first, then the rest.", Flip(S::InDrives), || opts::on(S::InFiles)),
        l("Pages from your browser", "Chrome, Edge, Brave, Vivaldi or Opera, whichever is your default. Read on this PC, never stored or sent.", Pick(S::InPages, &["Bookmarks and history", "Only bookmarks", "None"])),
        l("Windows settings and commands", "Type bluetooth, dark mode, restart or empty.", Flip(S::InCmds)),
        l("Math and units", "Type 150 + 20% or 5 km in mi.", Flip(S::InCalc)),
        l("Web search", "", Flip(S::InWeb)),
        n("Search with", "", Pick(S::Engine, &["Google", "Bing", "DuckDuckGo"]), || opts::on(S::InWeb)),
    ] },
    Part { page: 2, head: "Calculator", lines: &[
        l("Use Abur's calculator", "From Start, search, the dock and the calculator key. Off: the Windows one.", Flip(S::Calc)),
        l("Remember calculations", "The last 100, on this PC.", Flip(S::CalcLog)),
        l("Currency rates", "Downloaded from frankfurter.dev when you convert money.", Flip(S::Rates)),
    ] },
    Part { page: 3, head: "Widgets", lines: &[
        l("Clock and weather", "", Flip(S::Clock)), l("PC stats", "", Flip(S::Stats)),
        n("What PC stats shows", "Right-click the widget for the same list.", Many(S::See), || opts::on(S::Stats)), l("Music", "", Flip(S::Music)),
        l("Widget size", "", Slide(S::WSize, 5, pct)),
        l("Lock in place", "They can't be dragged by mistake.", Flip(S::Lock)),
        l("Put them back in the corner", "", Do(D::Places)),
    ] },
    Part { page: 3, head: "Side of the screen", lines: &[
        n("Clock and weather", "", Pick(S::ClockAt, &["Left", "Right"]), || opts::on(S::Clock)),
        n("PC stats", "", Pick(S::StatsAt, &["Left", "Right"]), || opts::on(S::Stats)),
        n("Music", "", Pick(S::MusicAt, &["Left", "Right"]), || opts::on(S::Music)),
    ] },
    Part { page: 3, head: "Right-click menu", lines: &[
        l("Abur's menu on the desktop", "Hold Shift for the Windows one.", Flip(S::Desk)),
    ] },
    Part { page: 3, head: "Details", lines: &[
        n("Update PC stats every", "", Slide(S::Every, 1, |v| format!("{v} s")), || opts::on(S::Stats)),
        n("Put music away after", "When nothing has played for a while.", Slide(S::Rest, 5, |v| if v == 0 { "Never".into() } else { format!("{v} min") }), || opts::on(S::Music)),
        l("Synced lyrics", "On the music widget and in the hidden panel.", Flip(S::Lyrics)),
    ] },
    Part { page: 4, head: "Time", lines: &[
        l("Clock", "", Pick(S::H12, &["24-hour", "12-hour"])),
        l("Week starts on", "", Pick(S::Week, &["Monday", "Sunday"])),
        n("Buttons under the calendar", "Wi-Fi, Bluetooth, microphone, do not disturb and receiving files.", Flip(S::CalBtn), || opts::on(S::BClock)),
    ] },
    Part { page: 4, head: "Weather", lines: &[
        l("Show weather", "On the clock widget.", Flip(S::Sky)),
        n("City", "", Do(D::City), || opts::on(S::Sky)),
        n("Temperature", "", Pick(S::Fahr, &["Celsius", "Fahrenheit"]), || opts::on(S::Sky)),
    ] },
    Part { page: 5, head: "Music, PC and Create", lines: &[
        l("Use the hidden panel", "Rest the pointer on the middle of the screen edge.", Flip(S::Panel)),
        n("Comes from", "With a top or bottom dock, it takes the other edge.", Pick(S::PanelEdge, &["Top", "Bottom"]), || opts::on(S::Panel) && opts::n(S::Side) >= 2),
        n("Wait before it opens", "", Slide(S::PanelWait, 20, ms), || opts::on(S::Panel)),
        n("Opens on", "", Pick(S::PanelTab, &["Last used", "Music", "PC", "Create"]), || opts::on(S::Panel)),
    ] },
    Part { page: 5, head: "Saving videos", lines: &[
        n("Save them as", "", Pick(S::Vid, &["Highest quality", "1080p video", "Audio only", "Thumbnail"]), || opts::on(S::Panel)),
        n("Ready for Premiere", "H.264 video and WAV sound, which every editor opens.", Flip(S::VidPrem), || opts::on(S::Panel)),
        n("Put them in", "", Pick(S::VidTo, &["Videos \\ Abur", "Downloads", "Desktop"]), || opts::on(S::Panel)),
        n("Pick up copied links", "Copy a video link, open Create and it's already there.", Flip(S::VidClip), || opts::on(S::Panel)),
        n("Say when a video is ready", "Even if the panel is closed.", Flip(S::VidSay), || opts::on(S::Panel)),
    ] },
    Part { page: 6, head: "Switching windows", lines: &[
        l("Use Abur's Alt + Tab", "Off: the Windows one.", Flip(S::AltTab)),
        n("Picture size", "", Pick(S::TabSize, &["Small", "Medium", "Large"]), || opts::on(S::AltTab)),
        n("Include minimized windows", "", Flip(S::TabMin), || opts::on(S::AltTab)),
    ] },
    Part { page: 6, head: "Shortcuts", lines: &[
        l("Win + E opens Abur's files", "", Flip(S::WinE)),
        l("Win + V opens Abur's clipboard history", "The last 50 things you copied, kept only until you quit. Off: the Windows one.", Flip(S::WinV)),
        l("Clean copied links", "Removes the tracking tail, like ?si= and utm_, as you copy. The link opens the same page.", Flip(S::Links)),
        l("Win + Shift + S takes a picture with Abur", "Pick an area, draw on it, copy or save it. It reads QR codes too. Off: the Windows one.", Flip(S::Snip)),
        n("Copy text from a picture", "Adds a button that reads the words in the area you picked.", Flip(S::Ocr), || opts::on(S::Snip)),
        l("Print Screen does the same", "Off: what Windows does with it.", Flip(S::PrtSc)),
        l("Win + 1 to 9 opens apps from the dock", "", Flip(S::WinNum)),
        l("Ctrl + Shift + Esc opens Abur's Task Manager", "", Flip(S::TaskKey)),
    ] },
    Part { page: SOUND, head: "Volume keys", lines: &[
        l("Volume keys use Abur's indicator", "Off: the Windows one.", Flip(S::VolKeys)),
        l("Change per step", "", Slide(S::VolStep, 1, pct)),
        l("Brightness slider", "Under the volume, on screens that allow it.", Flip(S::Glow)),
    ] },
    Part { page: SOUND, head: "Windows", lines: &[l("Sound in Windows", "Choose a speaker or a microphone for each app.", Do(D::Mixer))] },
    Part { page: 8, head: "In place of File Explorer", lines: &[
        l("Folders", "Folders opened by other apps open in Abur too.", Flip(S::Folders)),
        l("Choosing and saving files", "When an app asks for a file.", Flip(S::Picker)),
        l("Recycle Bin", "", Flip(S::Bin)),
    ] },
    Part { page: 8, head: "Phones and computers nearby", lines: &[
        l("Send and receive", "With LocalSend on the other one. Windows may ask about your network: press Allow.", Flip(S::Beam)),
        n("Ask before receiving", "Off: saves whatever comes.", Flip(S::BeamAsk), || opts::on(S::Beam)),
        n("Save to", "Where files from your other devices go.", Pick(S::BeamTo, &["Downloads", "Desktop", "Documents", "Other folder"]), || opts::on(S::Beam)),
    ] },
    Part { page: 8, head: "File window", lines: &[
        l("Bring back the last tabs", "", Flip(S::Tabs)),
        l("Same view in every folder", "", Own(O::Same)),
        n("View", "", OwnPick(O::List, ["Icons", "List"]), || files::pref(0)),
        l("Details on the right", "In wide windows.", Own(O::Info)),
        l("Play videos under the mouse", "Move across a video's picture to go through it.", Flip(S::Scrub)),
        l("Hidden files", "Changes it in Windows too.", Own(O::Hidden)),
    ] },
    Part { page: 9, head: "Color", lines: &[l("Accent", "", Hue)] },
    Part { page: 9, head: "Glass", lines: &[
        l("Blur what's behind", "", Flip(S::Blur)),
        l("Darkness", "", Slide(S::Dark, 5, pct)),
    ] },
    Part { page: 9, head: "Motion", lines: &[l("Animations", "", Pick(S::Pace, &["Normal", "Fast", "Off"]))] },
    Part { page: SCREEN, head: "Windows", lines: &[l("Display in Windows", "Night light, HDR and how several screens sit together.", Do(D::Screen))] },
    Part { page: TEXT, head: "From Windows", lines: &[
        l("Windows text tuner", "Its own steps, with pictures to choose from.", Do(D::Tuner)),
    ] },
    Part { page: WALL, head: "Windows", lines: &[l("Personalization in Windows", "Themes, accent color, slide show and lock screen.", Do(D::Theme))] },
    Part { page: LIGHTS, head: "Mouse light", lines: &[
        l("Off while you're away", "Logitech G mice. Saves battery: dark during the screen saver, sleep, or when the mouse rests.", Flip(S::MouseRest)),
        n("When it rests for", "It lights up again as soon as you move it.", Slide(S::MouseWait, 1, mins), || opts::on(S::MouseRest)),
    ] },
    Part { page: LIGHTS, head: "Thanks to", lines: &[
        l("OpenRGB", "Its authors worked out how to talk to these lights.", Do(D::Rgb)),
    ] },
    Part { page: PROG, head: "Order", lines: &[l("Sort by", "", Pick(S::AppsBy, &["Name", "Size", "Newest"]))] },
    Part { page: PROG, head: "Windows", lines: &[l("Installed apps in Windows", "Optional features, default apps and repairing an app.", Do(D::Apps))] },
    Part { page: LEAN, head: "Memory and background work", lines: &[
        l("Search index", "Off frees memory. Abur's search doesn't use it. Asks for permission.", Own(O::Index)),
        l("Background game recording", "The last seconds of play, kept ready by the Game Bar.", Own(O::Record)),
    ] },
    Part { page: LEAN, head: "Privacy", lines: &[
        l("Diagnostic data service", "Sends Microsoft how the PC is doing. Insider builds need it. Asks for permission.", Own(O::Report)),
        l("Advertising ID", "Lets apps show ads picked for you.", Own(O::AdId)),
        l("Offers based on diagnostic data", "", Own(O::Offers)),
    ] },
    Part { page: LEAN, head: "Ads and suggestions", lines: &[
        l("Suggested apps install themselves", "", Own(O::Install)),
        l("Tips and \"finish setting up\" screens", "", Own(O::Tips)),
        l("Suggestions in Start and File Explorer", "In the Windows ones.", Own(O::Start)),
        l("Facts and tips on the lock screen", "", Own(O::Lock)),
    ] },
    Part { page: LEAN, head: "Changed your mind?", lines: &[l("Get an app back", "Search for its name in the Microsoft Store.", Do(D::Store))] },
    Part { page: 16, head: "Updates", lines: &[
        l("Version", "", Do(D::Update)),
        l("Look for updates", "Twice a day. Nothing installs without you.", Flip(S::Check)),
    ] },
    Part { page: 16, head: "Windows", lines: &[
        l("Start with Windows", "", Own(O::Auto)),
        l("Windows settings", "", Do(D::Windows)),
    ] },
    Part { page: 16, head: "Abur", lines: &[
        l("Project page", "Source code and what's new.", Do(D::Page)),
        l("Reset every setting", "Pinned apps and folders stay.", Do(D::All)),
        l("Quit Abur", "The Windows taskbar comes back.", Do(D::Quit)),
    ] },
];
/// Cu ce alte cuvinte se mai gasesc randurile din Windows, in ordinea din `HOME`.
const WORDS: [&str; 4] = ["screen monitor display size zoom hz rotate brighter dim darker", "wallpaper desktop background theme light dark mode", "font thickness bold thin contrast gamma cleartype oled mactype smooth antialiasing", "rgb led ram memory corsair icue color colour lighting openrgb"];
/// Curcubeul se opreste putin inainte sa ajunga iar la rosu, ca fiecare culoare sa aiba un singur loc.
const RAINBOW: f32 = 0.94;
/// Titlurile celor doua feluri de programe.
const GROUPS: [&str; 2] = ["Apps and games", "Drivers and parts other apps use"];
/// Tot ce scrie pe un rand, cu alegerile lui si cu titlul grupului.
fn says(p: &Part, x: &Line) -> String {
    format!("{} {} {} {}", x.name, x.note, p.head, match &x.kind { Pick(_, v) => v.join(" "), Side => "bottom top left right position location".into(), Align => "left center right start end".into(), Hue => "colour color theme".into(), Many(_) => "cpu gpu ram processor graphics card memory disk drive widget".into(), _ => String::new() })
}
/// Fiecare cuvant din `q` e undeva in text.
fn fits(s: &str, q: &str) -> bool { let s = s.to_lowercase(); q.split_whitespace().all(|w| s.contains(w)) }
fn line(i: usize) -> &'static Line { let mut i = i; for p in PARTS { if i < p.lines.len() { return &p.lines[i] } i -= p.lines.len() } unreachable!() }
fn live(x: &Line) -> bool { x.need.is_none_or(|f| f()) }
/// Setarea unui rand, daca e una de-a noastra.
fn set_of(k: Kind) -> Option<S> { match k { Flip(s) | Slide(s, ..) | Pick(s, _) | Many(s) => Some(s), Side => Some(S::Side), Align => Some(S::Align), Hue => Some(S::Accent), _ => None } }
/// Unde se tine valoarea care se vede: setarile noastre, apoi celelalte.
fn slot(k: Kind) -> Option<usize> { match k { Own(o) | OwnPick(o, _) => Some(opts::COUNT + o as usize), k => set_of(k).map(|s| s as usize) } }
/// \u{201e}Drive C\u{201d}, pe scurt.
fn brief(s: &str) -> String { s.strip_prefix("Drive ").map_or(s.to_string(), |l| format!("{l}:")) }
fn choices(k: Kind) -> usize { match k { Pick(_, v) => v.len(), OwnPick(..) => 2, Side => 4, Align => 3, Hue => opts::HUES.len() + 1, _ => 0 } }
fn own(o: O) -> i32 { (match o { O::Auto => sys::autostart(), O::Same => files::pref(0), O::List => files::pref(1), O::Info => files::pref(2), O::Hidden => files::hidden(), o => lean::on(o as usize - O::Index as usize) }) as i32 }
fn own_set(o: O, on: bool) {
    match o { O::Auto => sys::autostart_set(on), O::Same => files::pref_set(0, on), O::List => files::pref_set(1, on), O::Info => files::pref_set(2, on), O::Hidden => files::hidden_set(on), o => return lean::set(o as usize - O::Index as usize, on, || ring(A_LEAN)) }
    if o != O::Auto { opts::tell(0, 0) }
}

// ---------- fereastra ----------
/// De pe alt fir: anunta fereastra ca e ceva nou.
fn ring(m: u32) { unsafe { let _ = PostMessageW(Some(HWND(WND.load(SeqCst) as _)), m, WPARAM(0), LPARAM(0)); } }
pub fn shone() { ring(A_LIT) }
static DIR: Mutex<Option<std::path::PathBuf>> = Mutex::new(None);
#[derive(Clone, PartialEq)]
enum News { Idle, Busy, Latest, Here(String), Fail }
static NEWS: Mutex<News> = Mutex::new(News::Idle);
/// Iconitele venite de la procesul ajutator, pana le ia fereastra.
static FACES: Mutex<Vec<(String, Option<Pix>)>> = Mutex::new(vec![]);
/// Aplicatiile venite cu Windows, gasite pe alt fir, si cea pe care Windows n-a lasat-o sa plece.
static FOUND: Mutex<Option<(Vec<lean::App>, String)>> = Mutex::new(None);
/// Ce s-a aflat despre programele instalate, pana le ia fereastra.
static TOLD: Mutex<Vec<prog::Tell>> = Mutex::new(vec![]);
/// Ce se poate alege la ecrane si la fundal, citit pe alt fir, si cum a iesit ultima alegere.
static SEEN: Mutex<Option<(Vec<screen::Set>, Option<screen::Done>)>> = Mutex::new(None);
static WND: AtomicIsize = AtomicIsize::new(0);
/// Ce e pe pagina: un titlu sau un rand, de unde incepe si cat e de inalt.
#[derive(Clone, Copy)]
enum What { Page(u8), Head(&'static str), Line(usize, /** primul si ultimul din grupul lui */ bool, bool), /** la fel, pentru un program cu sunet */ Voice(usize, bool, bool), /** o aplicatie venita cu Windows */ Extra(usize, bool, bool), /** un program instalat, titlul grupului lui si locul gol cat le cautam */ Prog(usize, bool, bool), Tally(bool), Wait, /** titlul si randul unei alegeri din Windows */ Group(usize), Set(usize, bool, bool), Ask, Quiet, Reset }
struct Setup {
    g: Gfx, h: HWND, gl: Glass, shade: Shade,
    page: u8, rows: Vec<(What, f32, f32)>, tall: f32, ed: Field,
    /// unde se duce fiecare valoare si cat se vede acum din ea
    want: Vec<i32>, vals: Vec<f32>, /// trase sau in drum spre alta valoare, inca nescrise in fisier
    loose: Vec<usize>, grab: Option<usize>, roll: Option<f32>,
    y: f32, to: f32, live: bool, then: Instant, turn: f32, at: (f32, f32), inside: bool, stale: bool, foc: Option<usize>, sure: bool,
    /// folderul ales pentru fisierele primite; `asking`: il alegi chiar acum
    beam: String, asking: bool,
    news: News, city: String, hot: Option<&'static str>, clear: bool,
    voices: Vec<sound::Voice>, names: HashMap<String, String>, faces: HashMap<String, Option<Pix>>, /** programul de al carui volum tragi */ hold: Option<usize>,
    /// aplicatiile venite cu Windows: le-am cautat deja?, cele in curs de scos, cea pe care ai apasat o data, cea ramasa
    extra: Vec<lean::App>, asked: bool, going: Vec<String>, sure_of: Option<String>, kept: String,
    /// ecranele si fundalul: le citim chiar acum?, mai e ceva nou de citit?, alegerea pe drum, cea refuzata, lista deschisa
    sets: Vec<screen::Set>, reading: bool, again: bool, sent: bool, no: Option<(String, &'static str)>, open: Option<usize>,
    /// programele instalate: le citim chiar acum?, mai trebuie o data?, de cand le stim, cele in curs de scos, ce n-a mers, cel cautat din Start
    progs: Vec<prog::Prog>, counting: bool, recount: bool, /** le-am cerut si marimile */ weighed: bool, counted: Option<Instant>, busy: Vec<String>, said: Option<(String, &'static str)>, wish: Option<String>,
    /// imaginea schimbata de care nu stim daca se vede, si pana cand asteptam
    back: Option<(screen::Back, Instant)>,
    /// ce poate arata widgetul cu cifre si pe care din ele esti cu tastele
    sights: Vec<(i32, String)>, chip: usize,
    /// bara unui rand din Windows, de care tragi acum, si de cand se misca luminile
    tug: Option<usize>, born: Instant,
}
thread_local! { static APP: RefCell<Option<Box<Setup>>> = const { RefCell::new(None) }; }
fn with<T>(f: impl FnOnce(&mut Setup) -> T) -> Option<T> { APP.with(|a| a.try_borrow_mut().ok().and_then(|mut a| a.as_mut().map(|a| f(a)))) }

/// Fereastra asta cere sa fie lasata in pace de MacType: pagina de text arata cum scrie Windows, nu el.
fn apart() -> std::process::Command { let mut c = sys::me(&[]); c.env("MACTYPE_FORCE_EXCLUDE", "1"); c }
/// Deschide setarile, la pagina `page` daca are nume.
pub fn open(page: &str) {
    unsafe { let _ = AllowSetForegroundWindow(ASFW_ANY); }
    let _ = apart().args(["--setari", page]).spawn();
}
/// Pagina cu programele instalate, direct la cel cu numele asta.
pub fn uninstall(name: &str) {
    unsafe { let _ = AllowSetForegroundWindow(ASFW_ANY); }
    let _ = apart().args(["--setari", "apps", name]).spawn();
}
pub fn main(a: &[String]) -> bool {
    if a.get(1).is_none_or(|x| x != "--setari") { return false }
    std::panic::set_hook(Box::new(|i| { screen::fall(); crate::log(&format!("setari, panica: {i}")) }));
    let page = a.get(2).and_then(|n| PAGES.iter().position(|p| p.2 == n));
    if let Err(e) = run(page, a.get(3)) { crate::log(&format!("setari: {e}")) }
    true
}
fn run(page: Option<usize>, find: Option<&String>) -> Result<()> {
    unsafe {
        // una singura ajunge: o aducem in fata pe cea deschisa, la pagina ceruta
        if let (Ok(h), false) = (FindWindowW(CLASS, None), crate::demo()) {
            if let Some(p) = page { let _ = PostMessageW(Some(h), A_GO, WPARAM(p), LPARAM(0)); }
            if let Some(f) = find { let d = COPYDATASTRUCT { dwData: 0, cbData: f.len() as u32, lpData: f.as_ptr() as _ }; SendMessageTimeoutW(h, WM_COPYDATA, WPARAM(0), LPARAM(&d as *const _ as isize), SMTO_ABORTIFHUNG, 2000, None); }
            if IsIconic(h).as_bool() { let _ = ShowWindowAsync(h, SW_RESTORE); }
            sys::front(h);
            return Ok(());
        }
        let _ = SetProcessDpiAwarenessContext(DPI_AWARENESS_CONTEXT_PER_MONITOR_AWARE_V2);
        let _ = CoInitializeEx(None, COINIT_APARTMENTTHREADED);
        opts::load();
        let id = sys::wide(AUMID);
        let _ = SetCurrentProcessExplicitAppUserModelID(PCWSTR(id.as_ptr()));
        let me: HINSTANCE = GetModuleHandleW(None)?.into();
        RegisterClassW(&WNDCLASSW { style: CS_DBLCLKS, lpfnWndProc: Some(proc), hInstance: me, lpszClassName: CLASS, hCursor: LoadCursorW(None, IDC_ARROW)?, ..Default::default() });
        RegisterClassW(&WNDCLASSW { lpfnWndProc: Some(plain), hInstance: me, lpszClassName: w!("AburUmbra"), ..Default::default() });
        let (m, s) = sys::primary();
        let (w, h) = (((900. * s) as i32).min((m.right - m.left) * 9 / 10), ((706. * s) as i32).min((m.bottom - m.top) * 82 / 100));
        let h = CreateWindowExW(WS_EX_NOREDIRECTIONBITMAP, CLASS, w!("Abur settings"), WS_OVERLAPPEDWINDOW, (m.left + m.right - w) / 2, (m.top + m.bottom - h) / 2, w, h, None, None, Some(me), None)?;
        WND.store(h.0 as isize, SeqCst);
        if let Ok(st) = PropertiesSystem::SHGetPropertyStoreForWindow::<PropertiesSystem::IPropertyStore>(h) { let _ = st.SetValue(&windows::Win32::Storage::EnhancedStorage::PKEY_AppUserModel_ID, &AUMID.into()); let _ = st.Commit(); }
        let _ = SetWindowPos(h, None, 0, 0, 0, 0, SWP_FRAMECHANGED | SWP_NOMOVE | SWP_NOSIZE | SWP_NOZORDER | SWP_NOACTIVATE);
        let (round, none) = (DWMWCP_DONOTROUND, 0xFFFF_FFFEu32);
        let _ = DwmSetWindowAttribute(h, DWMWA_WINDOW_CORNER_PREFERENCE, &round as *const _ as _, 4);
        let _ = DwmSetWindowAttribute(h, DWMWA_BORDER_COLOR, &none as *const _ as _, 4);
        let sh = CreateWindowExW(WS_EX_NOREDIRECTIONBITMAP | WS_EX_LAYERED | WS_EX_TRANSPARENT | WS_EX_NOACTIVATE | WS_EX_TOOLWINDOW, w!("AburUmbra"), w!(""), WS_POPUP, 0, 0, 1, 1, None, None, Some(me), None)?;
        let g = Gfx::new()?;
        let shade = Shade::new(&g, sh, s, RAD, 1.)?;
        let mut gl = Glass::new(&g, h, 900., 706., s, RAD)?;
        gl.veil = 0.58;
        gl.set_blur(sys::transparency());
        let mut me = Setup {
            g, h, gl, shade, page: page.unwrap_or(0) as u8, rows: vec![], tall: 0., ed: Field::default(), want: vec![], vals: vec![], loose: vec![], grab: None, roll: None,
            y: 0., to: 0., live: false, then: Instant::now(), turn: 1., at: (-1., -1.), inside: false, stale: true, foc: None, sure: false, news: News::Idle, beam: String::new(), asking: false, city: String::new(), hot: None, clear: true,
            voices: vec![], names: HashMap::new(), faces: HashMap::new(), hold: None, extra: vec![], asked: false, kept: String::new(), going: vec![], sure_of: None,
            sets: vec![], reading: false, again: false, sent: false, no: None, open: None, back: None, sights: vec![], chip: 0, tug: None, born: Instant::now(),
            progs: vec![], counting: false, recount: false, weighed: false, counted: None, busy: vec![], said: None, wish: find.cloned(),
        };
        me.look();
        me.vals = me.want.iter().map(|v| *v as f32).collect();
        APP.set(Some(Box::new(me)));
        with(|t| t.fit());
        let _ = ShowWindow(h, SW_SHOW);
        sys::front(h);
        with(|t| { t.fit(); t.watch(); t.seek_progs() });
        let mut m = MSG::default();
        loop {
            if with(|t| t.live) == Some(true) {
                if !PeekMessageW(&mut m, None, 0, 0, PM_REMOVE).as_bool() { with(|t| t.frame()); let _ = DwmFlush(); continue }
            } else if !PeekMessageW(&mut m, None, 0, 0, PM_REMOVE).as_bool() {
                with(|t| t.flush());
                if !GetMessageW(&mut m, None, 0, 0).as_bool() { break }
            }
            if m.message == WM_QUIT { break }
            let _ = TranslateMessage(&m);
            DispatchMessageW(&m);
        }
        menu::gone_all();
        APP.with(|a| { if let Ok(mut a) = a.try_borrow_mut() { a.take(); } });
        screen::leave();
        Ok(())
    }
}
/// Un raspuns la „Click again” e o apasare de sine statatoare: nu al doilea clic dintr-un dublu clic, nu o tasta tinuta.
fn meant(m: u32, l: isize) -> bool { m == WM_LBUTTONDOWN || m == WM_KEYDOWN && l >> 30 & 1 == 0 }
unsafe extern "system" fn plain(h: HWND, m: u32, w: WPARAM, l: LPARAM) -> LRESULT { DefWindowProcW(h, m, w, l) }
unsafe extern "system" fn proc(h: HWND, m: u32, w: WPARAM, l: LPARAM) -> LRESULT {
    if let Some(r) = crate::grow::on(h, m, w, &|f| { with(|t| f(&t.g, &t.gl)); }) { return r }
    match m {
        // toata fereastra e continut; rama o desenam noi
        WM_NCCALCSIZE if w.0 != 0 => {
            if IsZoomed(h).as_bool() {
                let p = &mut *(l.0 as *mut NCCALCSIZE_PARAMS);
                let mut i = MONITORINFO { cbSize: size_of::<MONITORINFO>() as u32, ..Default::default() };
                let _ = GetMonitorInfoW(MonitorFromRect(&p.rgrc[0], MONITOR_DEFAULTTONEAREST), &mut i);
                p.rgrc[0] = i.rcWork;
            }
            return LRESULT(0);
        }
        WM_GETMINMAXINFO => {
            let s = GetDpiForWindow(h).max(96) as f32 / 96.;
            (*(l.0 as *mut MINMAXINFO)).ptMinTrackSize = POINT { x: (760. * s) as i32, y: (480. * s) as i32 };
            return LRESULT(0);
        }
        WM_NCACTIVATE => return LRESULT(1),
        WM_NCPAINT => return LRESULT(0),
        WM_ERASEBKGND => return LRESULT(1),
        WM_PAINT => { let mut p = PAINTSTRUCT::default(); BeginPaint(h, &mut p); let _ = EndPaint(h, &p); return LRESULT(0) }
        WM_NCHITTEST => return LRESULT(with(|t| t.zone(l.0)).unwrap_or(HTCLIENT) as isize),
        WM_DESTROY => { PostQuitMessage(0); return LRESULT(0) }
        A_LIST => { offer(w.0); return LRESULT(0) }
        _ => {}
    }
    match with(|t| { let r = t.on(m, w, l); if m == WM_SIZE { t.flush() } r }) {
        Some(Some(r)) => return r,
        None if m == WM_SIZE || m == WM_WINDOWPOSCHANGED => { let _ = PostMessageW(Some(h), A_FIT, WPARAM(0), LPARAM(0)); }
        _ => {}
    }
    DefWindowProcW(h, m, w, l)
}
/// Raspunsurile unui rand, in meniul nostru. Ruleaza cu starea libera: fereastra numara mai departe sub el.
fn offer(i: usize) {
    let Some((own, at, v)) = with(|t| t.answers(i)).flatten() else { return };
    let g: menu::G = &|f| { with(|t| f(&t.g)); };
    let n = menu::run(g, menu::Ask { own, at, way: menu::Way::Down, late: None, sub: &|_| {} }, v);
    with(|t| { t.open = None; if let Some(n) = n { t.send(i, n) } });
}
fn xy(l: isize) -> POINT { POINT { x: (l as i16) as i32, y: ((l >> 16) as i16) as i32 } }
fn held(v: VIRTUAL_KEY) -> bool { unsafe { GetKeyState(v.0 as i32) < 0 } }

impl Setup {
    fn on(&mut self, m: u32, w: WPARAM, l: LPARAM) -> Option<LRESULT> {
        let ok = Some(LRESULT(0));
        let p = (xy(l.0).x as f32 / self.gl.s, xy(l.0).y as f32 / self.gl.s);
        unsafe {
            match m {
                _ if m == opts::msg() => { opts::load(); self.look(); ok }
                A_NEWS => { self.news = NEWS.lock().unwrap().clone(); self.draw(); ok }
                A_LEAN => { if let Some((v, no)) = FOUND.lock().unwrap().take() { self.found(v, no) } self.look(); self.lay(); ok }
                A_SEEN => { if let Some((v, d)) = SEEN.lock().unwrap().take() { self.seen(v, d) } ok }
                A_DIR => { self.asking = false; if let Some(p) = DIR.lock().unwrap().take() { opts::beam_dir_set(&p) } self.look(); ok }
                A_LIT => { self.lit(); self.lay(); self.draw(); ok }
                A_PROG => { let v = std::mem::take(&mut *TOLD.lock().unwrap()); for t in v { self.told(t) } ok }
                // cautat din Start, cand fereastra era deja deschisa
                WM_COPYDATA => {
                    let d = &*(l.0 as *const COPYDATASTRUCT);
                    if d.cbData > 1000 || d.lpData.is_null() { return None }
                    self.wish = Some(String::from_utf8_lossy(std::slice::from_raw_parts(d.lpData as *const u8, d.cbData as usize)).into_owned());
                    if self.page != PROG || !self.ed.s.is_empty() { self.go(PROG) }
                    self.read_progs();
                    Some(LRESULT(1))
                }
                A_OWN => { self.renew(); ok }
                A_FACE => { self.faces.extend(std::mem::take(&mut *FACES.lock().unwrap())); self.draw(); ok }
                A_FIT => { self.fit(); ok }
                A_GO => { self.go(w.0 as u8); ok }
                #[cfg(feature = "probe")]
                A_TEST => { self.test(w.0, l.0); ok }
                WM_SIZE => { if w.0 as u32 == SIZE_MINIMIZED { self.shade.show(&self.g, false); self.g.tidy() } else { self.fit() } ok }
                WM_WINDOWPOSCHANGED => { let p = &*(l.0 as *const WINDOWPOS); if p.flags.0 & SWP_HIDEWINDOW.0 != 0 { self.shade.show(&self.g, false) } else if !IsIconic(self.h).as_bool() { self.shade.fit(self.h) } None }
                WM_DPICHANGED => { let q = &*(l.0 as *const RECT); self.gl.s = (w.0 & 0xFFFF) as f32 / 96.; (self.gl.w, self.gl.h) = (0., 0.); let _ = SetWindowPos(self.h, None, q.left, q.top, q.right - q.left, q.bottom - q.top, SWP_NOZORDER | SWP_NOACTIVATE); self.fit(); ok }
                WM_SETTINGCHANGE => { self.look(); self.watch(); None }
                // pe un ecran mai mic fereastra ramane intreaga, cu butoane cu tot
                WM_DISPLAYCHANGE => { self.inside_screen(); self.watch(); None }
                WM_ACTIVATE => { if w.0 & 0xFFFF != 0 { self.look(); self.watch(); if self.page == PROG && self.counted.is_some_and(|t| t.elapsed().as_secs() > 1) { self.read_progs() } } None }
                WM_TIMER => { let _ = KillTimer(Some(self.h), w.0); if w.0 == T_TIDY { self.g.tidy() } else if w.0 == T_HEAR { self.hear() } else if w.0 == T_BACK { self.tick() } else if w.0 == T_GLOW { if self.glowing() { self.draw() } } else { (self.sure, self.sure_of) = (false, None); self.draw() } ok }
                // ce n-a apucat sa fie scris nu se pierde
                WM_CLOSE | WM_ENDSESSION => { self.settle(); self.back = None; if m == WM_CLOSE { let _ = ShowWindow(self.shade.hwnd, SW_HIDE); } None }
                WM_MOUSEMOVE => {
                    if !std::mem::replace(&mut self.inside, true) { let mut t = TRACKMOUSEEVENT { cbSize: size_of::<TRACKMOUSEEVENT>() as u32, dwFlags: TME_LEAVE, hwndTrack: self.h, dwHoverTime: 0 }; let _ = TrackMouseEvent(&mut t); }
                    self.at = p;
                    if let Some(i) = self.tug { self.tug_to(i) } else if let Some(i) = self.hold { self.loud(i) } else if let Some(i) = self.grab { self.pull(i) } else if let Some(k) = self.roll { let (a, b) = self.thumb(); self.to = ((p.1 - k - self.list().y) / (self.list().h - b.h).max(1.) * a).clamp(0., a); self.y = self.to; self.draw() } else { self.hover() }
                    ok
                }
                WM_MOUSELEAVE => { self.inside = false; self.at = (-1., -1.); self.hover(); ok }
                WM_NCMOUSEMOVE => {
                    self.at = if w.0 as u32 == HTMAXBUTTON { let mut t = TRACKMOUSEEVENT { cbSize: size_of::<TRACKMOUSEEVENT>() as u32, dwFlags: TME_LEAVE | TME_NONCLIENT, hwndTrack: self.h, dwHoverTime: 0 }; let _ = TrackMouseEvent(&mut t); self.to_client(xy(l.0)) } else { (-1., -1.) };
                    self.hover(); None
                }
                WM_NCMOUSELEAVE => { self.at = (-1., -1.); self.hover(); None }
                WM_NCLBUTTONDOWN if w.0 as u32 == HTMAXBUTTON => ok,
                WM_NCLBUTTONUP if w.0 as u32 == HTMAXBUTTON => { self.act(A::Max); ok }
                WM_LBUTTONDOWN | WM_LBUTTONDBLCLK => {
                    self.at = p; self.foc = None;
                    if let Some((_, Act::S(a))) = self.gl.at(p) { if a == A::Find && m == WM_LBUTTONDBLCLK { self.ed.all(); self.draw() } else if meant(m, l.0) || !matches!(a, A::Drop(_) | A::Gone(_)) { self.act(a) } }
                    self.draw(); ok
                }
                WM_LBUTTONUP | WM_CAPTURECHANGED => { if let Some(i) = self.tug.take() { let _ = ReleaseCapture(); self.settled(i) } if self.grab.take().is_some() | self.roll.take().is_some() | self.hold.take().is_some() { let _ = ReleaseCapture(); self.wake(); self.hover(); self.draw() } ok }
                WM_MOUSEWHEEL => { self.to = (self.to - (w.0 >> 16) as i16 as f32 / 120. * 90.).clamp(0., self.most()); self.wake(); ok }
                WM_KEYDOWN if !meant(m, l.0) && matches!(VIRTUAL_KEY(w.0 as u16), VK_RETURN | VK_SPACE) => ok,
                WM_KEYDOWN => self.key(VIRTUAL_KEY(w.0 as u16)).then_some(LRESULT(0)),
                WM_CHAR => { if !held(VK_CONTROL) && !(w.0 == 32 && self.ed.s.is_empty()) && self.ed.typed(w.0 as u16) { self.sought() } ok }
                _ => None,
            }
        }
    }
    fn to_client(&self, mut p: POINT) -> (f32, f32) { unsafe { let _ = ScreenToClient(self.h, &mut p); } (p.x as f32 / self.gl.s, p.y as f32 / self.gl.s) }
    /// Ce e sub mouse pentru Windows: margine de tras, bara de titlu sau continut.
    fn zone(&self, l: isize) -> u32 {
        let p = self.to_client(xy(l));
        let (w, h) = (self.gl.w, self.gl.h);
        if unsafe { !IsZoomed(self.h).as_bool() } {
            let side = |v: f32, n: f32, d: f32| if v < d { 0 } else if v >= n - d { 2 } else { 1 };
            let (x, y) = (side(p.0, w, 6.), side(p.1, h, 6.));
            if x != 1 || y != 1 { return [[HTTOPLEFT, HTTOP, HTTOPRIGHT], [HTLEFT, HTCLIENT, HTRIGHT], [HTBOTTOMLEFT, HTBOTTOM, HTBOTTOMRIGHT]][if x == 1 { y } else { side(p.1, h, 16.) }][if y == 1 { x } else { side(p.0, w, 16.) }] }
        }
        match self.gl.at(p) { Some((_, Act::S(A::Max))) => HTMAXBUTTON, None if p.1 < 58. => HTCAPTION, _ => HTCLIENT }
    }
    fn fit(&mut self) {
        unsafe {
            let mut c = RECT::default();
            let _ = GetClientRect(self.h, &mut c);
            if c.right < 50 || c.bottom < 50 || IsIconic(self.h).as_bool() { return }
            let (z, s) = (IsZoomed(self.h).as_bool(), self.gl.s);
            self.gl.round(if z { 0. } else { RAD });
            let _ = self.gl.size(c.right as f32 / s, c.bottom as f32 / s);
            self.lay();
            if IsWindowVisible(self.h).as_bool() { self.shade.fit(self.h); self.shade.show(&self.g, !z) }
        }
    }

    // ---------- valorile ----------
    /// Citeste tot ce se poate schimba si din alta parte. Ce tragi acum ramane la tine.
    fn look(&mut self) {
        let new: Vec<i32> = (0..opts::COUNT).map(|i| if self.loose.contains(&i) { self.want[i] } else { opts::n(opts::at(i)) }).chain(OWN.map(own)).collect();
        self.want = new;
        self.sights = stats::sights();
        self.city = crate::app::city();
        self.beam = opts::beam_dir().map_or(String::new(), |p| p.to_string_lossy().into_owned());
        self.hot = opts::dock().and_then(hot_now);
        self.clear = sys::transparency();
        self.gl.set_blur(self.clear);
        self.hear();
        self.wake(); self.draw();
    }

    // ---------- aplicatiile venite cu Windows ----------
    /// Le cauta o singura data, cand deschizi pagina sau cauti ceva.
    fn seek_extra(&mut self) {
        if self.asked || self.page != LEAN && self.ed.s.trim().is_empty() { return }
        self.asked = true;
        std::thread::spawn(|| { *FOUND.lock().unwrap() = Some((lean::apps(), String::new())); ring(A_LEAN) });
    }
    fn found(&mut self, v: Vec<lean::App>, kept: String) {
        (self.extra, self.kept, self.sure_of) = (v, kept, None);
        self.going.retain(|g| self.extra.iter().any(|a| a.full == *g) && *g != self.kept);
        self.foc = self.foc.filter(|f| *f < EXTRA);
        let ids = self.extra.iter().map(|a| a.id.clone()).filter(|i| !i.is_empty()).collect();
        self.ask_faces(ids);
    }
    /// Primul clic intreaba, al doilea o scoate.
    fn drop_app(&mut self, i: usize) {
        let Some(a) = self.extra.get(i).filter(|a| !self.going.contains(&a.full)) else { return };
        if self.sure_of.as_ref() != Some(&a.full) { self.sure_of = Some(a.full.clone()); unsafe { SetTimer(Some(self.h), T_SURE, 4000, None); } return self.draw() }
        let full = a.full.clone();
        self.sure_of = None;
        self.going.push(full.clone());
        std::thread::spawn(move || {
            let ok = lean::remove(&full);
            let left = lean::apps();
            *FOUND.lock().unwrap() = Some((left, if ok { String::new() } else { full }));
            ring(A_LEAN)
        });
        self.draw();
    }
    // ---------- programele instalate ----------
    /// Si ele se citesc abia cand deschizi pagina sau cauti ceva. Cat ocupa se masoara numai pentru pagina lor: inseamna
    /// de citit foldere intregi.
    fn seek_progs(&mut self) {
        let here = self.page == PROG;
        if !self.counting && if here { !self.weighed } else { self.counted.is_none() && !self.ed.s.trim().is_empty() } { self.read_progs() }
    }
    fn read_progs(&mut self) {
        if std::mem::replace(&mut self.counting, true) { self.recount = true; return }
        let old = self.progs.iter().filter(|p| p.size > 0).map(|p| (p.key.clone(), p.size)).collect();
        let say = |t| { TOLD.lock().unwrap().push(t); ring(A_PROG) };
        let deep = self.page == PROG;
        self.weighed |= deep;
        std::thread::spawn(move || { prog::read(old, deep, say); say(prog::Tell::Done) });
    }
    fn told(&mut self, t: prog::Tell) {
        match t {
            prog::Tell::List(v) => {
                self.counted = Some(Instant::now());
                self.busy.retain(|k| v.iter().any(|p| p.key == *k));
                if let Some(w) = self.wish.take() { if v.iter().any(|p| fits(&p.name, &w.to_lowercase())) { self.ed.clear(); self.ed.paste(&w); (self.to, self.y) = (0., 0.) } }
                if v != self.progs { self.foc = self.foc.filter(|f| *f < PROGS); self.progs = v }
                self.ask_faces(self.progs.iter().map(|p| p.icon.clone()).filter(|i| !i.is_empty()).collect());
                self.lay();
            }
            prog::Tell::Size(k, n) => { if let Some(p) = self.progs.iter_mut().find(|p| p.key == k) { p.size = n } if opts::n(S::AppsBy) == 1 { self.lay() } else { self.draw() } }
            prog::Tell::Done => { self.counting = false; if std::mem::take(&mut self.recount) { self.read_progs() } else { self.seek_progs() } }
            prog::Tell::End(k, why) => { self.busy.retain(|b| *b != k); if !why.is_empty() { self.said = Some((k, why)) } self.read_progs(); self.draw() }
        }
    }
    /// Primul clic intreaba, al doilea porneste dezinstalatorul programului.
    fn drop_prog(&mut self, i: usize) {
        let Some(p) = self.progs.get(i).filter(|p| !self.busy.contains(&p.key)).cloned() else { return };
        if self.sure_of.as_ref() != Some(&p.key) { self.sure_of = Some(p.key); unsafe { SetTimer(Some(self.h), T_SURE, 4000, None); } return self.draw() }
        (self.sure_of, self.said) = (None, None);
        self.busy.push(p.key.clone());
        let h = self.h.0 as isize;
        std::thread::spawn(move || prog::remove(p, h, |t| { TOLD.lock().unwrap().push(t); ring(A_PROG) }));
        self.draw();
    }
    fn ask_faces(&mut self, v: Vec<String>) {
        let miss: Vec<String> = v.into_iter().filter(|e| !self.faces.contains_key(e)).collect();
        if miss.is_empty() { return }
        for e in &miss { self.faces.insert(e.clone(), None); }
        let px = (28. * self.gl.s).ceil() as i32;
        // pe rand, cate putine: o linie de comanda nu poate fi oricat de lunga
        std::thread::spawn(move || for m in miss.chunks(40) { let v = apps::ask_icons(m.to_vec(), px); FACES.lock().unwrap().extend(v); ring(A_FACE) });
    }

    // ---------- ecranele si fundalul ----------
    fn watched(&self) -> bool { HOME.contains(&self.page) || !self.ed.s.trim().is_empty() }
    /// Citeste din nou ce e in Windows, cat se vede pagina.
    fn watch(&mut self) {
        if !self.watched() { return }
        if self.reading || self.sent { self.again = true; return }
        self.reading = true;
        std::thread::spawn(|| { let v = screen::read(); SEEN.lock().unwrap().get_or_insert_default().0 = v; ring(A_SEEN) });
    }
    fn seen(&mut self, v: Vec<screen::Set>, d: Option<screen::Done>) {
        self.reading = false;
        // cat tragi de o bara, randurile stau pe loc
        if self.tug.is_some() && d.is_none() { self.again = true; return }
        if let Some(d) = d {
            self.sent = false;
            match d {
                screen::Done::Ok => self.no = None,
                screen::Done::No => {}
                screen::Done::Wait(b) => {
                    (self.no, self.back) = (None, Some((b, Instant::now() + PATIENCE)));
                    // intrebarea trebuie sa fie pe ecran, orice ai fi cautat
                    if self.page != SCREEN || !self.ed.s.is_empty() { self.go(SCREEN) }
                    self.to = 0.;
                    self.wake();
                    unsafe { SetTimer(Some(self.h), T_BACK, 250, None); }
                    sys::front(self.h);
                }
            }
        }
        if v.len() != self.sets.len() { self.foc = self.foc.filter(|f| *f < SETS) }
        self.sets = v;
        self.lit();
        self.lay();
        if std::mem::take(&mut self.again) { self.watch() }
    }
    /// Luminozitatea fiecarui ecran, asa cum o stim acum.
    fn lit(&mut self) {
        if self.tug.is_some() { return }
        for s in self.sets.iter_mut().filter(|s| s.what == K::Glow) { if let Some(m) = screen::monitor(&s.dev) { (s.note, s.how) = screen::lit(m) } }
    }
    /// Cat asteptam un raspuns despre imagine, celelalte alegeri despre ecran stau.
    fn free(&self, s: &screen::Set) -> bool { s.on > 1 || s.what == K::Glow || !self.sent && (s.on == 1 || self.back.is_none()) }
    fn press_set(&mut self, i: usize) {
        let Some(s) = self.sets.get(i).filter(|s| self.free(s)) else { return };
        match &s.how {
            How::Flip(on) => { let n = !on as usize; self.send(i, n) }
            How::Photo(_) | How::Push(_, true) => self.send(i, 0),
            How::Bar { .. } | How::Tint(_) | How::Push(..) | How::Show | How::Word => {}
            // a doua apasare pe acelasi rand inchide lista, nu o deschide la loc
            How::List(v, _) => if v.len() > 1 && self.open != Some(i) { unsafe { let _ = PostMessageW(Some(self.h), A_LIST, WPARAM(i), LPARAM(0)); } }
        }
    }
    fn answers(&mut self, i: usize) -> Option<(HWND, POINT, Vec<menu::Row>)> {
        let s = self.sets.get(i).filter(|s| self.free(s))?;
        let How::List(v, at) = &s.how else { return None };
        let y = self.rows.iter().find(|x| matches!(x.0, What::Set(j, ..) if j == i)).map(|x| (x.1, x.2))?;
        let (x, w) = self.wide();
        let b = self.pill_of(s, r(x, self.list().y + y.0 - self.y, w, y.1));
        let mut p = POINT { x: ((b.x + b.w / 2.) * self.gl.s) as i32, y: ((b.y + b.h + 6.) * self.gl.s) as i32 };
        unsafe { let _ = ClientToScreen(self.h, &mut p); }
        let v = v.iter().enumerate().map(|(i, o)| menu::Row { on: i == *at, ..menu::row(i, &o.text, ' ', o.hint) }).collect();
        self.open = Some(i);
        Some((self.h, p, v))
    }
    /// Trimite alegerea; randul o arata pe loc, iar Windows o face pe alt fir.
    fn send(&mut self, i: usize, n: usize) {
        let Some(s) = self.sets.get(i).filter(|s| self.free(s)).cloned() else { return };
        match &mut self.sets[i].how { How::List(_, at) if *at == n => return, How::List(_, at) => *at = n, How::Flip(on) => *on = n != 0, _ => {} }
        if s.on > 1 { return self.settled(i) }
        self.no = Some((s.head.clone(), s.name));
        self.sent = true;
        let h = self.h.0 as isize;
        std::thread::spawn(move || { let d = screen::set(&s, n, HWND(h as _)); *SEEN.lock().unwrap() = Some((screen::read(), Some(d))); ring(A_SEEN) });
        self.draw();
    }
    // ---------- scrisul si luminile ----------
    /// Valoarea care se vede acum pe rand; la liste, cea din spatele raspunsului.
    fn held(s: &screen::Set) -> i32 { match &s.how { How::List(v, at) => v.get(*at).map_or(0, |o| o.is()), How::Flip(on) => *on as i32, How::Bar { val, .. } => *val, How::Tint(c) => *c as i32, _ => 0 } }
    /// Cum ar scrie Windows pe ecranul asta cu ce e acum pe pagina.
    fn print_of(&self, dev: &[u16; 32]) -> Print {
        let at = |t: text::T, own: bool| self.sets.iter().find(|s| s.what == K::Text(t) && (!own || s.dev == *dev)).map_or(0, Self::held);
        Print { gamma: at(text::T::Light, true) as f32 / 1000., dark: at(text::T::Dark, true) as f32 / 100., edge: at(text::T::Edge, false) as u8 }
    }
    fn fx(&self) -> ram::Fx {
        let mut f = ram::Fx::saved();
        for s in &self.sets { if let K::Ram(r) = s.what { ram::with(&mut f, r, Self::held(s)) } }
        f
    }
    /// Bara sau curcubeul, dupa mouse. Se scrie abia cand dai drumul, in afara de luminozitate, pe care o vezi pe loc.
    fn tug_to(&mut self, i: usize) {
        let b = self.track();
        let k = ((self.at.0 - b.0) / b.1).clamp(0., 1.);
        let was = self.sets.get(i).map(Self::held);
        match self.sets.get_mut(i).map(|s| &mut s.how) {
            Some(How::Bar { range: (lo, hi), step, val, .. }) => *val = (*lo + ((*hi - *lo) as f32 * k / *step as f32).round() as i32 * *step).clamp(*lo, *hi),
            Some(How::Tint(c)) => *c = ram::hue(k * RAINBOW),
            _ => {}
        }
        if let Some(s) = self.sets.get(i).filter(|s| s.what == K::Glow && Some(Self::held(s)) != was) { screen::glow(&s.dev, Self::held(s)) }
        self.draw();
    }
    /// Un pas din taste.
    fn nudge(&mut self, i: usize, d: i32) {
        match self.sets.get_mut(i).map(|s| &mut s.how) {
            Some(How::Bar { range: (lo, hi), step, val, .. }) => { let n = (*val + d * *step).clamp(*lo, *hi); if n == *val { return } *val = n }
            Some(How::Tint(c)) => *c = ram::hue((ram::place(*c).unwrap_or(0.) + d as f32 * 0.02).clamp(0., RAINBOW)),
            _ => return,
        }
        self.settled(i)
    }
    /// Valoarea de pe randul `i` e cea aleasa: o scriem.
    fn settled(&mut self, i: usize) {
        let Some(s) = self.sets.get(i).cloned() else { return };
        // la liste trimitem numarul raspunsului, in afara de directia luminii, care are numarul ei
        let v = match &s.how { How::List(_, at) if s.on == 2 => *at as i32, _ => Self::held(&s) };
        match s.what {
            K::Text(t) => {
                let all: Vec<[u16; 32]> = self.sets.iter().filter(|s| s.what == K::Text(text::T::Show)).map(|s| s.dev).collect();
                // ce spune Windows tuturor ferestrelor dureaza, deci nu pe firul asta
                std::thread::spawn(move || { text::set(t, &s.dev, v, &all); ring(A_OWN) });
            }
            K::Ram(r) => { ram::set(r, v, || ring(A_OWN)); self.renew() }
            K::Glow => screen::glow(&s.dev, v),
            _ => {}
        }
        if std::mem::take(&mut self.again) { self.watch() }
        self.draw();
    }
    /// Citeste din nou doar scrisul si luminile.
    fn renew(&mut self) {
        if self.tug.is_some() { self.again = true; return }
        let each: Vec<(String, [u16; 32])> = self.sets.iter().filter(|s| s.what == K::Text(text::T::Show)).map(|s| (s.head.clone(), s.dev)).collect();
        // abia deschisa, le aduce oricum citirea cea mare
        if each.is_empty() { return self.watch() }
        let n = self.sets.len();
        // randul pe care esti cu tastele ramane el, chiar daca deasupra lui au aparut altele
        let foc = self.foc.and_then(|f| f.checked_sub(SETS)).and_then(|f| self.sets.get(f)).map(|s| (s.what, s.dev));
        self.sets.retain(|s| s.on < 2);
        self.sets.extend(text::rows(&each));
        self.sets.extend(ram::rows());
        if let Some(k) = foc { self.foc = self.sets.iter().position(|s| (s.what, s.dev) == k).map(|i| SETS + i) } else if n != self.sets.len() { self.foc = self.foc.filter(|f| *f < SETS) }
        self.lay();
    }
    /// Se misca ceva pe pagina cu lumini?
    fn glowing(&self) -> bool {
        let on = self.page == LIGHTS && self.ed.s.trim().is_empty() && self.y < 150. && unsafe { !IsIconic(self.h).as_bool() } && self.fx().moves();
        if on { unsafe { SetTimer(Some(self.h), T_GLOW, 33, None); } }
        on
    }
    /// `keep`: se vede bine, ramane asa. Altfel, cum a fost.
    fn answer(&mut self, keep: bool) {
        let Some((b, _)) = self.back.take() else { return };
        self.sent = true;
        self.foc = self.foc.filter(|f| *f != ASK);
        std::thread::spawn(move || { if !keep || !screen::keep(&b) { screen::undo(&b) } *SEEN.lock().unwrap() = Some((screen::read(), Some(screen::Done::Ok))); ring(A_SEEN) });
        self.lay();
    }
    fn tick(&mut self) {
        let Some((_, end)) = self.back else { return };
        if Instant::now() >= end { return self.answer(false) }
        unsafe { SetTimer(Some(self.h), T_BACK, 250, None); }
        self.draw();
    }
    fn inside_screen(&self) {
        unsafe {
            if IsZoomed(self.h).as_bool() || IsIconic(self.h).as_bool() { return }
            let (mut w, mut i) = (RECT::default(), MONITORINFO { cbSize: size_of::<MONITORINFO>() as u32, ..Default::default() });
            if GetWindowRect(self.h, &mut w).is_err() || !GetMonitorInfoW(MonitorFromWindow(self.h, MONITOR_DEFAULTTONEAREST), &mut i).as_bool() { return }
            let (a, cx, cy) = (i.rcWork, (w.right - w.left).min(i.rcWork.right - i.rcWork.left), (w.bottom - w.top).min(i.rcWork.bottom - i.rcWork.top));
            let _ = SetWindowPos(self.h, None, w.left.min(a.right - cx).max(a.left), w.top.min(a.bottom - cy).max(a.top), cx, cy, SWP_NOZORDER | SWP_NOACTIVATE | SWP_ASYNCWINDOWPOS);
        }
    }

    // ---------- sunetul programelor ----------
    fn heard(&self) -> bool { self.page == SOUND || !self.ed.s.trim().is_empty() }
    /// Ce programe au sunet acum. Se intreaba din nou in fiecare secunda, cat se vede pagina.
    fn hear(&mut self) {
        if !self.heard() || unsafe { IsIconic(self.h).as_bool() } { return }
        // la o cautare, o data ajunge: abia daca se vad randurile lui il intrebam din nou
        if self.page == SOUND || self.rows.iter().any(|x| matches!(x.0, What::Voice(..))) { unsafe { SetTimer(Some(self.h), T_HEAR, 1000, None); } }
        if self.hold.is_some() { return }
        let names = &mut self.names;
        let v = sound::voices(|e| names.entry(e.to_string()).or_insert_with(|| task::title(e).unwrap_or_else(|| apps::exe_name(e))).clone());
        let look = |v: &[sound::Voice]| v.iter().map(|x| (x.exe.clone(), (x.vol * 100.).round() as i32, x.mute)).collect::<Vec<_>>();
        let (old, new) = (look(&self.voices), look(&v));
        self.voices = v;
        if old.iter().map(|x| &x.0).ne(new.iter().map(|x| &x.0)) { self.foc = self.foc.filter(|f| *f < VOICE); self.lay() } else if old != new { self.draw() }
        let v = self.voices.iter().map(|x| &x.exe).filter(|e| e.contains('\\')).cloned().collect();
        self.ask_faces(v);
    }
    /// Volumul programului `i`, dupa mouse.
    fn loud(&mut self, i: usize) {
        let b = self.track();
        let v = ((self.at.0 - b.0) / b.1).clamp(0., 1.);
        if let Some(x) = self.voices.get_mut(i) { x.set((v * 100.).round() / 100.) }
        self.draw();
    }
    fn hush(&mut self, i: usize) { if let Some(x) = self.voices.get_mut(i) { x.set_mute(!x.mute) } self.draw() }
    /// Scrie valorile ramase in drum.
    fn settle(&mut self) {
        let v: Vec<(S, i32)> = std::mem::take(&mut self.loose).into_iter().map(|i| (opts::at(i), self.want[i])).collect();
        if !v.is_empty() { opts::put(&v, false) }
    }
    /// Alege valoarea `v` pe randul `i`.
    /// Pana alegi, ramane folderul dinainte.
    fn ask_dir(&mut self) {
        if std::mem::replace(&mut self.asking, true) { return }
        let h = self.h.0 as isize;
        std::thread::spawn(move || { let p = screen::folder(HWND(h as _), w!("Where files from your devices go"), opts::beam_dir()); *DIR.lock().unwrap() = p; ring(A_DIR) });
    }
    fn choose(&mut self, i: usize, v: i32) {
        let k = line(i).kind;
        match k {
            Slide(s, step, _) => {
                let (lo, hi) = opts::range(s);
                let v = (lo + ((v - lo) as f32 / step as f32).round() as i32 * step).clamp(lo, hi);
                if self.want[s as usize] == v { return }
                // dockul merge lin spre ea; se scrie abia cand ajunge si ai dat drumul
                self.want[s as usize] = v;
                if !self.loose.contains(&(s as usize)) { self.loose.push(s as usize) }
            }
            Many(s) => { let (n, Some(a)) = (self.want[s as usize], self.sights.get(v as usize)) else { return }; let n = stats::flip(n, a.0, &self.sights); self.chip = v as usize; if n != self.want[s as usize] { self.want[s as usize] = n; opts::set(s, n) } }
            Own(o) | OwnPick(o, _) => { self.want[opts::COUNT + o as usize] = v; own_set(o, v != 0); self.want[opts::COUNT + o as usize] = own(o) }
            Pick(S::BeamTo, _) if v == 3 => self.ask_dir(),
            k => if let Some(s) = set_of(k) { self.want[s as usize] = v; opts::set(s, v); if matches!(s, S::Hot) { unsafe { SetTimer(Some(self.h), T_SURE, 200, None); } } if s == S::AppsBy { self.lay() } },
        }
        self.wake(); self.draw();
    }
    fn pull(&mut self, i: usize) {
        let Slide(s, ..) = line(i).kind else { return };
        let (lo, hi) = opts::range(s);
        let b = self.track();
        self.choose(i, (lo as f32 + (hi - lo) as f32 * ((self.at.0 - b.0) / b.1).clamp(0., 1.)).round() as i32);
    }
    fn press(&mut self, i: usize) {
        let x = line(i);
        if !live(x) { return }
        match x.kind {
            Flip(s) => self.choose(i, (self.want[s as usize] == 0) as i32),
            Own(o) => self.choose(i, (self.want[opts::COUNT + o as usize] == 0) as i32),
            Do(d) => self.go_do(d),
            Many(_) => self.choose(i, self.chip as i32),
            _ => {}
        }
    }
    fn go_do(&mut self, d: D) {
        match d {
            D::City => opts::tell(opts::CITY, 0),
            D::Places => opts::tell(opts::PLACES, 0),
            D::Windows => sys::open("ms-settings:"),
            D::Mixer => sys::open("ms-settings:apps-volume"),
            D::Screen => sys::open("ms-settings:display"),
            D::Theme => sys::open("ms-settings:personalization"),
            D::Apps => sys::open("ms-settings:appsfeatures"),
            D::Store => sys::open("ms-windows-store://home"),
            D::Page => sys::open(update::HOME),
            D::Tuner => sys::open("cttune.exe"),
            D::Rgb => sys::open("https://openrgb.org"),
            D::Quit => { self.settle(); opts::tell(opts::QUIT, 0); unsafe { let _ = PostMessageW(Some(self.h), WM_CLOSE, WPARAM(0), LPARAM(0)); } }
            D::Update => match self.news {
                News::Busy => {}
                // dockul descarca si porneste versiunea noua; fereastra asta e din cea veche
                News::Here(_) => { self.settle(); opts::tell(opts::UPDATE, 0); unsafe { let _ = PostMessageW(Some(self.h), WM_CLOSE, WPARAM(0), LPARAM(0)); } }
                _ => {
                    self.news = News::Busy;
                    std::thread::spawn(|| {
                        *NEWS.lock().unwrap() = match update::check() { Ok(Some(n)) => News::Here(n.ver), Ok(None) => News::Latest, Err(()) => News::Fail };
                        unsafe { let _ = PostMessageW(Some(HWND(WND.load(SeqCst) as _)), A_NEWS, WPARAM(0), LPARAM(0)); }
                    });
                }
            },
            D::All => if std::mem::replace(&mut self.sure, true) { self.sure = false; self.reset(None) } else { unsafe { SetTimer(Some(self.h), T_SURE, 4000, None); } },
        }
        self.draw();
    }
    /// Pagina `p` sau toate, ca la inceput. Marimile merg lin si ele.
    fn reset(&mut self, p: Option<u8>) {
        let mut v = vec![];
        for x in PARTS.iter().filter(|x| p.is_none_or(|p| x.page == p)).flat_map(|x| x.lines) {
            match x.kind {
                Slide(s, ..) => if self.want[s as usize] != opts::def(s) { self.want[s as usize] = opts::def(s); if !self.loose.contains(&(s as usize)) { self.loose.push(s as usize) } },
                Own(O::Same) => files::pref_set(0, true), Own(O::Info) => files::pref_set(2, true),
                k => if let Some(s) = set_of(k) { v.push((s, opts::def(s))) },
            }
        }
        opts::put(&v, false);
        self.look();
    }
    fn changed(&self, p: u8) -> bool { PARTS.iter().filter(|x| x.page == p).flat_map(|x| x.lines).any(|x| match x.kind { Own(o @ (O::Same | O::Info)) => self.want[opts::COUNT + o as usize] == 0, k => set_of(k).is_some_and(|s| self.want[s as usize] != opts::def(s)) }) }

    // ---------- comenzi ----------
    fn go(&mut self, p: u8) {
        if p as usize >= PAGES.len() { return }
        self.ed.clear();
        if self.page != p || self.turn < 1. { self.turn = 0. }
        (self.page, self.to, self.y, self.foc, self.sure, self.sure_of) = (p, 0., 0., None, false, None);
        self.hear(); self.seek_extra(); self.seek_progs(); self.watch(); self.lay(); self.wake();
    }
    fn act(&mut self, a: A) {
        unsafe {
            match a {
                A::Page(p) => self.go(p),
                A::Line(i) => match line(i as usize).kind { Slide(..) if live(line(i as usize)) => { self.grab = Some(i as usize); SetCapture(self.h); self.pull(i as usize) } _ => self.press(i as usize) },
                A::Part(i, v) => if live(line(i as usize)) { self.choose(i as usize, v as i32) },
                A::Vol(i) => { self.hold = Some(i as usize); SetCapture(self.h); self.loud(i as usize) }
                A::Mute(i) => self.hush(i as usize),
                A::Drop(i) => self.drop_app(i as usize),
                A::Gone(i) => self.drop_prog(i as usize),
                A::Set(i) => self.press_set(i as usize),
                A::Tug(i) => { self.tug = Some(i as usize); SetCapture(self.h); self.tug_to(i as usize) }
                A::White(i) => { if let Some(How::Tint(c)) = self.sets.get_mut(i as usize).map(|s| &mut s.how) { *c = 0xffffff } self.settled(i as usize) }
                A::Keep => self.answer(true),
                A::Back => self.answer(false),
                A::Reset => self.reset(Some(self.page)),
                A::Find => { let i = self.g.index(&self.ed.s, self.at.0 - self.find().x - 34., 13., 500); let i = self.ed.snap(i); self.ed.set(i, held(VK_SHIFT)) }
                A::Wipe => { self.ed.clear(); self.sought() }
                A::Roll => { let b = self.thumb().1; self.roll = Some(if b.has(self.at) { self.at.1 - b.y } else { b.h / 2. }); SetCapture(self.h); }
                A::Min => { let _ = ShowWindowAsync(self.h, SW_MINIMIZE); }
                A::Max => { let _ = ShowWindowAsync(self.h, if IsZoomed(self.h).as_bool() { SW_RESTORE } else { SW_MAXIMIZE }); }
                A::Close => { let _ = PostMessageW(Some(self.h), WM_CLOSE, WPARAM(0), LPARAM(0)); }
            }
        }
        self.draw();
    }
    fn sought(&mut self) { (self.to, self.y, self.foc) = (0., 0., None); self.hear(); self.seek_extra(); self.seek_progs(); if self.sets.is_empty() { self.watch() } self.lay() }
    fn key(&mut self, v: VIRTUAL_KEY) -> bool {
        let (c, s, text) = (held(VK_CONTROL), held(VK_SHIFT), !self.ed.s.is_empty());
        let go = |l, w| if c { w } else { l };
        // randurile care se pot schimba, in ordinea de pe ecran
        let lines: Vec<usize> = self.rows.iter().filter_map(|x| match x.0 { What::Line(i, ..) => live(line(i)).then_some(i), What::Voice(i, ..) => Some(VOICE + i), What::Extra(i, ..) => Some(EXTRA + i), What::Set(i, ..) => (!matches!(self.sets[i].how, How::Show | How::Word | How::Push(_, false))).then_some(SETS + i), What::Prog(i, ..) => Some(PROGS + i), What::Ask => Some(ASK), _ => None }).collect();
        match v {
            VK_TAB if c => { let n = PAGES.len() as u8; self.go((self.page + if s { n - 1 } else { 1 }) % n) }
            VK_TAB | VK_DOWN | VK_UP => {
                let back = v == VK_UP || v == VK_TAB && s;
                let at = self.foc.and_then(|f| lines.iter().position(|i| *i == f));
                let n = match at { None => if back { lines.len().checked_sub(1) } else { (!lines.is_empty()).then_some(0) }, Some(i) => if back { i.checked_sub(1) } else { (i + 1 < lines.len()).then_some(i + 1) } };
                if let Some(n) = n { self.foc = Some(lines[n]); self.reveal(lines[n]) } else if v == VK_TAB { self.foc = None }
                self.draw()
            }
            VK_ESCAPE if self.back.is_some() => self.answer(false),
            VK_SPACE | VK_RETURN | VK_LEFT | VK_RIGHT if self.foc == Some(ASK) => if v == VK_SPACE || v == VK_RETURN { self.answer(true) },
            VK_SPACE | VK_RETURN | VK_LEFT | VK_RIGHT if self.foc.is_some_and(|f| f >= PROGS) && !(text && v == VK_SPACE) => if v == VK_SPACE || v == VK_RETURN { self.drop_prog(self.foc.unwrap() - PROGS) },
            VK_SPACE | VK_RETURN | VK_LEFT | VK_RIGHT if self.foc.is_some_and(|f| f >= SETS) && !(text && v == VK_SPACE) => { let i = self.foc.unwrap() - SETS; if v == VK_SPACE || v == VK_RETURN { self.press_set(i) } else { self.nudge(i, if v == VK_RIGHT { 1 } else { -1 }) } }
            VK_SPACE | VK_RETURN | VK_LEFT | VK_RIGHT if self.foc.is_some_and(|f| f >= EXTRA) && !(text && v == VK_SPACE) => if v == VK_SPACE || v == VK_RETURN { self.drop_app(self.foc.unwrap() - EXTRA) },
            VK_SPACE | VK_RETURN | VK_LEFT | VK_RIGHT if self.foc.is_some_and(|f| f >= VOICE) && !(text && v == VK_SPACE) => {
                let i = self.foc.unwrap() - VOICE;
                let d = opts::n(S::VolStep) as f32 / 100.;
                if v == VK_SPACE || v == VK_RETURN { self.hush(i) } else if let Some(x) = self.voices.get_mut(i) { x.set(x.vol + if v == VK_RIGHT { d } else { -d }) }
                self.draw()
            }
            VK_SPACE | VK_RETURN if self.foc.is_some() && !(text && v == VK_SPACE) => {
                let i = self.foc.unwrap();
                if choices(line(i).kind) > 0 { self.turn_to(i, 1, true) } else { self.press(i) }
            }
            VK_LEFT | VK_RIGHT if self.foc.is_some() => { let i = self.foc.unwrap(); self.turn_to(i, if v == VK_RIGHT { 1 } else { -1 }, false) }
            VK_PRIOR | VK_NEXT => { self.to = (self.to + self.list().h * if v == VK_NEXT { 0.9 } else { -0.9 }).clamp(0., self.most()); self.wake() }
            VK_HOME | VK_END if !text => { self.to = if v == VK_HOME { 0. } else { self.most() }; self.wake() }
            VK_ESCAPE => if text { self.act(A::Wipe) } else if self.foc.take().is_some() { self.draw() } else { self.act(A::Close) },
            VK_LEFT => { self.ed.go(go(To::Left, To::WordLeft), s); self.draw() } VK_RIGHT => { self.ed.go(go(To::Right, To::WordRight), s); self.draw() }
            VK_HOME => { self.ed.go(To::Home, s); self.draw() } VK_END => { self.ed.go(To::End, s); self.draw() }
            VK_BACK => if self.ed.del(go(To::Left, To::WordLeft)) { self.sought() }, VK_DELETE => if self.ed.del(go(To::Right, To::WordRight)) { self.sought() },
            VK_A if c => { self.ed.all(); self.draw() }
            VK_V if c => if sys::clipboard().is_some_and(|t| self.ed.paste(&t)) { self.sought() },
            VK_Z if c => if self.ed.back(s) { self.sought() },
            _ => return false,
        }
        true
    }
    /// Din taste: raspunsul urmator sau de dinainte, un pas de bara, sau pornit si oprit.
    fn turn_to(&mut self, i: usize, d: i32, round: bool) {
        let k = line(i).kind;
        let Some(at) = slot(k) else { return };
        let (now, n) = (self.want[at], choices(k) as i32);
        match k {
            Slide(_, step, _) => self.choose(i, now + d * step),
            Many(_) => { self.chip = (self.chip as i32 + d).clamp(0, self.sights.len() as i32 - 1) as usize; self.draw() }
            Flip(_) | Own(_) => if (now != 0) != (d > 0) { self.press(i) },
            _ if n > 0 => { let v = if round { (now + d).rem_euclid(n) } else { (now + d).clamp(0, n - 1) }; if v != now { self.choose(i, v) } }
            _ => {}
        }
    }
    fn reveal(&mut self, i: usize) {
        let Some(x) = self.rows.iter().find(|x| matches!(x.0, What::Line(j, ..) if j == i) || matches!(x.0, What::Voice(j, ..) if VOICE + j == i) || matches!(x.0, What::Extra(j, ..) if EXTRA + j == i) || matches!(x.0, What::Set(j, ..) if SETS + j == i) || matches!(x.0, What::Prog(j, ..) if PROGS + j == i) || matches!(x.0, What::Ask) && i == ASK) else { return };
        let (y, h, all) = (x.1, x.2, self.list().h);
        self.to = self.to.clamp((y + h + 16. - all).max(0.).min(self.most()), (y - 40.).max(0.).min(self.most()).max((y + h + 16. - all).max(0.).min(self.most())));
        self.wake();
    }

    // ---------- asezare ----------
    fn list(&self) -> R { r(SIDE + 8., 62., self.gl.w - SIDE - 22., self.gl.h - 62. - 12.) }
    /// Latimea randurilor; pe o fereastra mare nu se intind la nesfarsit.
    fn wide(&self) -> (f32, f32) { let l = self.list(); let w = (l.w - 14.).min(760.); (l.x + ((l.w - 14. - w) / 2.).round(), w) }
    /// Bara de tras: de unde incepe si cat e de lunga.
    fn track(&self) -> (f32, f32) { let (x, w) = self.wide(); (x + w - 18. - 66. - 190., 190.) }
    fn width(&self, s: &str) -> f32 { (self.g.measure(s, 12.5, 600) + 26.).ceil().max(54.) }
    fn chips(&self) -> f32 { self.sights.iter().map(|s| self.width(&brief(&s.1)) + 6.).sum::<f32>() - 6. }
    /// Raspunsurile incap in dreapta numelui sau stau pe randul de sub el?
    fn beside(&self, x: &Line) -> bool {
        let v: &[&str] = match &x.kind { Pick(_, v) => v, OwnPick(_, v) => v, Many(_) => &[], _ => return true };
        let many = if let Many(_) = x.kind { self.chips() } else { 0. };
        many + v.iter().map(|s| self.width(s)).sum::<f32>() + self.g.measure(x.name, 13.5, 550).max(self.g.measure(x.note, 12., 400)) + 66. <= self.wide().1
    }
    fn height(&self, x: &Line) -> f32 {
        match x.kind { Side | Align => 132., Hue => 92., _ => (if x.note.is_empty() && !matches!(x.kind, Do(_)) { 46. } else { 58. }) + if self.beside(x) { 0. } else { 44. } }
    }
    fn lay(&mut self) {
        let q = self.ed.s.trim().to_lowercase();
        let (mut v, mut y, mut last) = (vec![], 2., None);
        let mut order: Vec<(usize, usize)> = PARTS.iter().enumerate().scan(0, |i, (n, p)| { let at = *i; *i += p.lines.len(); Some((n, at)) }).collect();
        // grupurile in care chiar scrie ce cauti stau inaintea celor care se potrivesc doar dupa numele paginii
        if !q.is_empty() { order.sort_by_key(|(n, _)| !PARTS[*n].lines.iter().any(|x| fits(&says(&PARTS[*n], x), &q))) }
        for (n, at) in order {
            let p = &PARTS[n];
            if q.is_empty() && p.page != self.page { continue }
            let page = PAGES[p.page as usize].1;
            // programele cu sunet stau inaintea celorlalte randuri de pe pagina lor
            if p.page == SOUND && PARTS[n - 1].page != SOUND {
                let on: Vec<usize> = (0..self.voices.len()).filter(|i| { let all = format!("{} volume mixer apps {page}", self.voices[*i].name).to_lowercase(); q.split_whitespace().all(|w| all.contains(w)) }).collect();
                if !q.is_empty() && !on.is_empty() { last = Some(SOUND); v.push((What::Page(SOUND), y, 40.)); y += 40. }
                let (top, rest): (Vec<usize>, Vec<usize>) = on.into_iter().partition(|i| self.voices[*i].exe == sound::ALL);
                for (head, g) in [("Volume", top), ("Apps", rest)] {
                    if g.is_empty() && (head != "Apps" || !q.is_empty()) { continue }
                    v.push((What::Head(head), y, 32.)); y += 32.;
                    if g.is_empty() { v.push((What::Quiet, y, 58.)); y += 58. }
                    for (k, i) in g.iter().enumerate() { v.push((What::Voice(*i, k == 0, k + 1 == g.len()), y, 54.)); y += 54. }
                    y += 14.;
                }
            }
            // si aplicatiile venite cu Windows, inaintea ultimului grup
            if p.page == LEAN && PARTS[n + 1].page != LEAN {
                let on: Vec<usize> = (0..self.extra.len()).filter(|i| { let a = &self.extra[*i]; let all = format!("{} {} remove uninstall debloat bloatware apps {page}", a.name, a.note).to_lowercase(); q.split_whitespace().all(|w| all.contains(w)) }).collect();
                if !q.is_empty() && !on.is_empty() && last.replace(LEAN) != Some(LEAN) { v.push((What::Page(LEAN), y, 40.)); y += 40. }
                if !on.is_empty() {
                    v.push((What::Head("Apps that came with Windows"), y, 32.)); y += 32.;
                    for (k, i) in on.iter().enumerate() { v.push((What::Extra(*i, k == 0, k + 1 == on.len()), y, 54.)); y += 54. }
                    y += 14.;
                }
            }
            // programele instalate, tot inaintea trimiterii la Windows; cele gasite deja mai sus nu se repeta
            if p.page == PROG && PARTS[n + 1].page != PROG {
                let mut on: Vec<usize> = (0..self.progs.len()).filter(|i| { let p = &self.progs[*i]; q.is_empty() || fits(&format!("{} {} uninstall", p.name, p.by), &q) && !self.extra.iter().any(|e| e.full == p.key) }).collect();
                match opts::n(S::AppsBy) { 1 => on.sort_by_key(|i| std::cmp::Reverse(self.progs[*i].size)), 2 => on.sort_by_key(|i| std::cmp::Reverse(self.progs[*i].day)), _ => {} }
                if !q.is_empty() && !on.is_empty() && last.replace(PROG) != Some(PROG) { v.push((What::Page(PROG), y, 40.)); y += 40. }
                if q.is_empty() && self.counted.is_none() { v.push((What::Wait, y, 58.)); y += 72. }
                let (parts, main): (Vec<usize>, Vec<usize>) = on.into_iter().partition(|i| self.progs[*i].part);
                for (part, g) in [(false, main), (true, parts)] {
                    if g.is_empty() { continue }
                    v.push((if q.is_empty() { What::Tally(part) } else { What::Head(GROUPS[part as usize]) }, y, 32.)); y += 32.;
                    for (k, i) in g.iter().enumerate() { v.push((What::Prog(*i, k == 0, k + 1 == g.len()), y, 54.)); y += 54. }
                    y += 14.;
                }
            }
            // ecranele si fundalul, grupate dupa titlu, inaintea trimiterii la Windows
            if HOME.contains(&p.page) && (n == 0 || PARTS[n - 1].page != p.page) {
                if q.is_empty() && p.page == SCREEN && self.back.is_some() { v.push((What::Ask, y, 64.)); y += 78. }
                let on: Vec<usize> = (0..self.sets.len()).filter(|i| { let s = &self.sets[*i]; let all = format!("{} {} {} {page} {}", s.name, s.note, s.head, WORDS[s.on as usize]).to_lowercase(); HOME[s.on as usize] == p.page && (q.is_empty() || !matches!(s.how, How::Show | How::Word)) && q.split_whitespace().all(|w| all.contains(w)) }).collect();
                if !q.is_empty() && !on.is_empty() { last = Some(p.page); v.push((What::Page(p.page), y, 40.)); y += 40. }
                for (k, i) in on.iter().enumerate() {
                    let same = |j: Option<&usize>| j.is_some_and(|j| self.sets[*j].head == self.sets[*i].head);
                    let (first, end) = (!same(k.checked_sub(1).and_then(|k| on.get(k))), !same(on.get(k + 1)));
                    if first { v.push((What::Group(*i), y, 32.)); y += 32. }
                    let h = match self.sets[*i].how { How::Photo(_) => 104., How::Show => 132., _ if self.sets[*i].note.is_empty() => 50., _ => 58. };
                    v.push((What::Set(*i, first, end), y, h)); y += h;
                    if end { y += 14. }
                }
            }
            // fiecare cuvant scris trebuie sa se regaseasca undeva pe rand
            let on: Vec<usize> = (0..p.lines.len()).filter(|n| fits(&format!("{} {page}", says(p, &p.lines[*n])), &q)).collect();
            if on.is_empty() { continue }
            if !q.is_empty() && last.replace(p.page) != Some(p.page) { v.push((What::Page(p.page), y, 40.)); y += 40. }
            v.push((What::Head(p.head), y, 32.)); y += 32.;
            for (k, n) in on.iter().enumerate() { let h = self.height(&p.lines[*n]); v.push((What::Line(at + n, k == 0, k + 1 == on.len()), y, h)); y += h }
            y += 14.;
        }
        if q.is_empty() && !matches!(self.page, PROG | LEAN) && !HOME.contains(&self.page) { v.push((What::Reset, y + 4., 36.)); y += 52. }
        self.rows = v;
        self.tall = y;
        self.glowing();
        self.to = self.to.clamp(0., self.most()); self.y = self.y.clamp(0., self.most());
        self.draw();
    }
    fn most(&self) -> f32 { (self.tall - self.list().h).max(0.) }
    fn thumb(&self) -> (f32, R) {
        let (l, m) = (self.list(), self.most());
        let h = (l.h * l.h / (l.h + m)).max(30.);
        (m, r(l.x + l.w - 6., l.y + if m > 0. { self.y / m * (l.h - h) } else { 0. }, 5., h))
    }

    // ---------- miscare ----------
    fn wake(&mut self) { if !self.live { self.live = true; self.then = Instant::now() } }
    fn frame(&mut self) {
        let dt = self.then.elapsed().as_secs_f32().min(0.05);
        self.then = Instant::now();
        // fara animatii totul ajunge la loc din primul cadru
        let dt = if opts::pace() > 0. { dt / opts::pace() } else { 10. };
        let k = |t: f32| 1. - (-dt / t).exp();
        self.turn = (self.turn + dt / 0.22).min(1.);
        let mut busy = self.turn < 1.;
        if (self.to - self.y).abs() < 0.4 { self.y = self.to } else { self.y += (self.to - self.y) * k(0.055); busy = true }
        for i in 0..self.want.len() {
            let (to, loose) = (self.want[i] as f32, self.loose.contains(&i));
            let d = to - self.vals[i];
            // ce arata widgetul e un sir de biti, nu o marime
            if i == S::See as usize { self.vals[i] = to } else if d != 0. {
                // pana intr-o jumatate de unitate nu se mai vede nimic
                let near = if loose { 0.5 } else { 0.01 };
                if d.abs() < near { self.vals[i] = to } else { self.vals[i] += d * k(if loose { 0.045 } else { 0.06 }); busy = true }
            }
            if loose { opts::show(opts::at(i), self.vals[i].round() as i32) }
        }
        let free = self.grab.and_then(|g| slot(line(g).kind));
        let done: Vec<usize> = self.loose.iter().copied().filter(|i| Some(*i) != free && self.vals[*i] == self.want[*i] as f32).collect();
        if !done.is_empty() {
            self.loose.retain(|i| !done.contains(i));
            opts::put(&done.iter().map(|i| (opts::at(*i), self.want[*i])).collect::<Vec<_>>(), false);
        }
        self.live = busy;
        self.draw();
        if !busy { self.hover(); unsafe { SetTimer(Some(self.h), T_TIDY, 1500, None); } }
        self.flush();
    }
    fn hover(&mut self) {
        let h = self.gl.at(self.at).map(|x| x.1);
        if h != self.gl.hover { self.gl.hover = h; self.draw() }
    }
    fn draw(&mut self) { self.stale = true }
    fn flush(&mut self) {
        if !std::mem::take(&mut self.stale) { return }
        // SAFETY: desenul citeste restul starii, nu sticla pe care o deseneaza.
        let gl = unsafe { &mut *(&mut self.gl as *mut Glass) };
        let me = &*self;
        gl.draw(&me.g, |c| me.view(c));
    }

    // ---------- desen ----------
    fn find(&self) -> R { r(14., 58., SIDE - 28., 34.) }
    fn view(&self, c: &Ctx) {
        let (w, h, act) = (self.gl.w, self.gl.h, |a| Act::S(a));
        c.text("Settings", r(26., 13., 150., 34.), 15., 650, WHITE, Al::L);
        let f = self.find();
        let hot = c.hit(f, act(A::Find));
        c.fill(f, 17., rgb(0xffffff, if hot { 0.13 } else { 0.09 }));
        c.icon('\u{E721}', r(f.x + 8., f.y, 20., f.h), 13., FAINT);
        let t = r(f.x + 34., f.y, f.w - 66., f.h);
        c.inside(r(t.x - 1., t.y, t.w + 2., t.h), || {
            let at = |i| t.x + self.g.caret(&self.ed.s, i, 13., 500);
            let (a, b) = self.ed.sel();
            if a != b { c.fill(r(at(a), t.y + 7., at(b) - at(a), 20.), 3., Col { a: 0.42, ..acc() }) }
            if self.ed.s.is_empty() { c.text(if self.page == PROG { "Find an app" } else { "Find a setting" }, t, 13., 400, FAINT, Al::L) } else { c.text(&self.ed.s, r(t.x, t.y, 9000., t.h), 13., 500, WHITE, Al::L); c.fill(r(at(self.ed.cur).round(), t.y + 8., 1.5, 18.), 0., acc()) }
        });
        let typed = !self.ed.s.trim().is_empty();
        if !self.ed.s.is_empty() { c.ibtn(r(f.x + f.w - 31., f.y + 4., 26., 26.), '\u{E711}', 10., act(A::Wipe), false) }
        // pe o fereastra scunda se strang, ca sa incapa toate
        let tall = ((h - 112.) / PAGES.len() as f32).min(38.);
        for (i, (ch, s, _)) in PAGES.iter().enumerate() {
            let b = r(14., 104. + i as f32 * tall, SIDE - 28., tall - 2.);
            let (on, h) = (i == self.page as usize && !typed, c.hit(b, act(A::Page(i as u8))));
            if on { c.fill(b, 12., rgb(0xffffff, 0.16)) } else if h { c.fill(b, 12., rgb(0xffffff, 0.08)) }
            c.icon(*ch, r(b.x + 10., b.y, 22., b.h), 15., if on { acc() } else { SOFT });
            c.text(s, r(b.x + 42., b.y, b.w - 48., b.h - 1.), 13.5, if on { 650 } else { 500 }, if on || h { WHITE } else { SOFT }, Al::L);
        }
        c.fill(r(SIDE, 58., 1., h - 58. - 14.), 0., rgb(0xffffff, 0.10));
        let (x, _) = self.wide();
        c.text(if typed { "Search results" } else { PAGES[self.page as usize].1 }, r(x + 2., 13., w - x - 150., 36.), 19., 650, WHITE, Al::L);
        let zoomed = unsafe { IsZoomed(self.h).as_bool() };
        for (i, (ch, a)) in [('\u{E921}', A::Min), (if zoomed { '\u{E923}' } else { '\u{E922}' }, A::Max), ('\u{E8BB}', A::Close)].into_iter().enumerate() {
            let b = r(w - 124. + i as f32 * 37., 13., 35., 34.);
            if c.hit(b, act(a)) { c.fill(b, 11., if a == A::Close { rgb(0xe5484d, 0.92) } else { rgb(0xffffff, 0.12) }) }
            c.icon(ch, b, 10., WHITE);
        }
        let l = self.list();
        let e = 1. - (1. - self.turn).powi(3);
        c.inside(l, || c.ghost(l, e, || self.v_rows(c, l, (1. - e) * 14.)));
        if self.most() > 0. {
            let h = c.hit(r(l.x + l.w - 11., l.y, 14., l.h), act(A::Roll)) || self.roll.is_some();
            c.fill(self.thumb().1, 2.5, rgb(0xffffff, if h { 0.5 } else { 0.25 }));
        }
    }
    fn v_rows(&self, c: &Ctx, l: R, dy: f32) {
        let (x, w) = self.wide();
        if self.rows.is_empty() { return c.text("Nothing found", r(l.x, l.y, l.w, 200.), 14., 500, FAINT, Al::C) }
        for (what, y, h) in &self.rows {
            let a = r(x, (l.y + y - self.y + dy).round(), w, *h);
            if a.y + a.h < l.y || a.y > l.y + l.h { continue }
            match *what {
                What::Page(p) => { c.icon(PAGES[p as usize].0, r(a.x + 2., a.y + 6., 22., 30.), 15., acc()); c.text(PAGES[p as usize].1, r(a.x + 32., a.y + 6., 400., 30.), 15., 650, WHITE, Al::L) }
                What::Head(s) => c.text(s, r(a.x + 4., a.y + 4., 400., 24.), 12.5, 600, FAINT, Al::L),
                What::Line(i, first, last) => self.v_line(c, l, i, a, first, last),
                What::Voice(i, first, last) => self.v_voice(c, l, i, a, first, last),
                What::Extra(i, first, last) => self.v_extra(c, l, i, a, first, last),
                What::Prog(i, first, last) => self.v_prog(c, l, i, a, first, last),
                What::Tally(part) => {
                    let (n, z) = self.progs.iter().filter(|p| p.part == part).fold((0, 0), |s, p| (s.0 + 1, s.1 + p.size));
                    c.text(GROUPS[part as usize], r(a.x + 4., a.y + 4., 400., 24.), 12.5, 600, FAINT, Al::L);
                    c.text(&format!("{n} · {}", files::bytes(z)), r(a.x + a.w - 304., a.y + 4., 300., 24.), 12.5, 600, FAINT, Al::R);
                }
                What::Wait => { self.plate(c, a, true, true); c.text("Looking for your apps…", r(a.x + 18., a.y, a.w - 36., a.h - 1.), 12.5, 400, FAINT, Al::L) }
                What::Group(i) => if let Some(s) = self.sets.get(i) { c.text(&s.head, r(a.x + 4., a.y + 4., a.w - 8., 24.), 12.5, 600, FAINT, Al::L) },
                What::Set(i, first, last) => self.v_set(c, l, i, a, first, last),
                What::Ask => self.v_ask(c, l, a),
                What::Quiet => { self.plate(c, a, true, true); c.text("No app has sound right now. Each one shows up here as soon as it plays something.", r(a.x + 18., a.y, a.w - 36., a.h - 1.), 12.5, 400, FAINT, Al::L) }
                What::Reset => {
                    let on = self.changed(self.page);
                    let b = r(a.x, a.y, 142., 32.);
                    if on { self.pill(c, l, b, "Reset this page", A::Reset, false) } else { c.ghost(b, 0.4, || { c.fill(b, 16., rgb(0xffffff, 0.08)); c.text("Reset this page", b, 12.5, 600, WHITE, Al::C) }) }
                }
            }
        }
    }
    /// Randul taiat la margine nu prinde clicuri peste antet.
    fn hit(&self, c: &Ctx, l: R, b: R, a: A) -> bool { let y = b.y.max(l.y); c.hit(r(b.x, y, b.w, (b.y + b.h).min(l.y + l.h) - y), Act::S(a)) }
    fn pill(&self, c: &Ctx, l: R, b: R, s: &str, a: A, strong: bool) {
        let h = self.hit(c, l, b, a);
        let (bg, fg) = if strong { (if h { lit() } else { acc() }, rgb(0x0d1a2b, 1.)) } else { (rgb(0xffffff, if h { 0.20 } else { 0.11 }), WHITE) };
        c.fill(b, b.h / 2., bg);
        c.text(s, r(b.x, b.y - 0.5, b.w, b.h), 12.5, 600, fg, Al::C);
    }
    /// Randurile aceluiasi grup sunt o singura placa de sticla, cu linii subtiri intre ele. Intoarce placa intreaga.
    fn plate(&self, c: &Ctx, a: R, first: bool, last: bool) -> R {
        let (top, end) = (if first { 0. } else { 20. }, if last { 0. } else { 20. });
        let all = r(a.x, a.y - top, a.w, a.h + top + end);
        c.inside(a, || c.fill(all, 16., rgb(0xffffff, 0.06)));
        if !first { c.fill(r(a.x + 18., a.y, a.w - 36., 1.), 0., rgb(0xffffff, 0.07)) }
        all
    }
    /// Bara si butonul ei, la `k` din lungime. `mark`: semnul valorii obisnuite.
    fn rail(&self, c: &Ctx, y: f32, k: f32, h: bool, mark: Option<f32>, col: Col) {
        let (bx, bw) = self.track();
        c.fill(r(bx, y - 2., bw, 4.), 2., rgb(0xffffff, 0.16));
        if let Some(d) = mark { c.fill(r((bx + bw * d - 1.).round(), y - 6., 2., 12.), 1., rgb(0xffffff, 0.22)) }
        c.fill(r(bx, y - 2., (bw * k).max(2.), 4.), 2., col);
        let n = if h { 9. } else { 8. };
        c.fill(r(bx + bw * k - n - 1., y - n, 2. * n + 2., 2. * n + 2.), n + 1., rgb(0x04060f, 0.25));
        c.fill(r(bx + bw * k - n, y - n, 2. * n, 2. * n), n, WHITE);
    }
    fn v_voice(&self, c: &Ctx, l: R, i: usize, a: R, first: bool, last: bool) {
        let Some(x) = self.voices.get(i) else { return };
        self.plate(c, a, first, last);
        if self.foc == Some(VOICE + i) { c.line(a.inset(4.), 12., 1.5, acc()) }
        let (bx, bw) = self.track();
        let ic = r(a.x + 16., a.y + (a.h - 28.) / 2., 28., 28.);
        match self.faces.get(&x.exe).and_then(|f| f.as_ref()) { Some(p) => c.image(p, ic, 0.), None => c.icon(if x.exe == sound::ALL { '\u{E7F5}' } else { '\u{E770}' }, ic, 17., SOFT) }
        c.text(&x.name, r(a.x + 56., a.y, bx - 58. - a.x - 56., a.h - 1.), 13.5, 550, WHITE, Al::L);
        let m = r(bx - 50., a.y + (a.h - 32.) / 2., 32., 32.);
        let h = self.hit(c, l, m, A::Mute(i as u16));
        if h || x.mute { c.fill(m, 16., rgb(0xffffff, if h { 0.18 } else { 0.11 })) }
        c.icon(if x.mute { '\u{E74F}' } else if x.vol < 0.01 { '\u{E992}' } else if x.vol < 0.34 { '\u{E993}' } else if x.vol < 0.67 { '\u{E994}' } else { '\u{E995}' }, m, 15., if h || x.mute { WHITE } else { SOFT });
        let h = self.hit(c, l, r(bx - 10., a.y + 6., bw + 20., a.h - 12.), A::Vol(i as u16)) || self.hold == Some(i);
        self.rail(c, a.y + a.h / 2., x.vol, h, None, if x.mute { SOFT } else { acc() });
        c.text(&if x.mute { "Muted".into() } else { format!("{:.0}%", x.vol * 100.) }, r(bx + bw + 12., a.y, a.x + a.w - 18. - bx - bw - 12., a.h - 1.), 12.5, 600, if x.mute { SOFT } else { WHITE }, Al::R);
    }
    fn v_extra(&self, c: &Ctx, l: R, i: usize, a: R, first: bool, last: bool) {
        let Some(x) = self.extra.get(i) else { return };
        self.plate(c, a, first, last);
        if self.foc == Some(EXTRA + i) { c.line(a.inset(4.), 12., 1.5, acc()) }
        let b = self.v_app(c, a, &x.id, x.name, if self.kept == x.full { "Windows didn't let it go." } else { x.note }, "");
        if self.going.contains(&x.full) { c.text("Removing…", b, 12.5, 600, SOFT, Al::C) } else { let sure = self.sure_of.as_ref() == Some(&x.full); self.pill(c, l, b, if sure { "Click again" } else { "Remove" }, A::Drop(i as u16), sure) }
    }
    fn v_prog(&self, c: &Ctx, l: R, i: usize, a: R, first: bool, last: bool) {
        let Some(x) = self.progs.get(i) else { return };
        self.plate(c, a, first, last);
        if self.foc == Some(PROGS + i) { c.line(a.inset(4.), 12., 1.5, acc()) }
        let note = match &self.said { Some((k, s)) if *k == x.key => s.to_string(), _ => [x.by.clone(), prog::date(x.day)].into_iter().filter(|s| !s.is_empty()).collect::<Vec<_>>().join("  ·  ") };
        let b = self.v_app(c, a, &x.icon, &x.name, &note, &if x.size > 0 { files::bytes(x.size) } else { String::new() });
        if self.busy.contains(&x.key) { c.text("Uninstalling…", b, 12.5, 600, SOFT, Al::C) } else { let sure = self.sure_of.as_ref() == Some(&x.key); self.pill(c, l, b, if sure { "Click again" } else { "Uninstall" }, A::Gone(i as u16), sure) }
    }
    /// Iconita, numele, ce e sub el si marimea. Intoarce locul butonului.
    fn v_app(&self, c: &Ctx, a: R, icon: &str, name: &str, note: &str, size: &str) -> R {
        let ic = r(a.x + 16., a.y + (a.h - 28.) / 2., 28., 28.);
        match self.faces.get(icon).and_then(|f| f.as_ref()) { Some(p) => c.image(p, ic, 0.), None => c.icon('\u{E71D}', ic, 17., SOFT) }
        let b = r(a.x + a.w - 130., a.y + (a.h - 32.) / 2., 112., 32.);
        let (tx, tw) = (a.x + 56., a.w - 56. - 142. - if size.is_empty() { 0. } else { 78. });
        if note.is_empty() { c.text(name, r(tx, a.y, tw, a.h - 1.), 13.5, 550, WHITE, Al::L) } else {
            c.text(name, r(tx, a.y + 8., tw, 20.), 13.5, 550, WHITE, Al::L);
            c.text(note, r(tx, a.y + 27., tw, 18.), 12., 400, FAINT, Al::L);
        }
        c.text(size, r(b.x - 88., a.y, 74., a.h - 1.), 12.5, 500, SOFT, Al::R);
        b
    }
    /// Butonul cu raspunsul de acum: in dreapta randului, cat ii trebuie.
    fn pill_of(&self, s: &screen::Set, a: R) -> R {
        let w = match &s.how { How::List(v, at) => self.g.measure(v.get(*at).map_or("", |o| &o.text), 12.5, 600).ceil() + 50., How::Push(s, _) => (self.g.measure(s, 12.5, 600).ceil() + 34.).max(112.), _ => 112. };
        r(a.x + a.w - 18. - w, a.y + (a.h - 32.) / 2., w, 32.)
    }
    fn v_set(&self, c: &Ctx, l: R, i: usize, a: R, first: bool, last: bool) {
        let Some(s) = self.sets.get(i) else { return };
        let all = self.plate(c, a, first, last);
        let (on, id) = (self.free(s), A::Set(i as u16));
        if matches!(s.how, How::Show) { return if let K::Ram(_) = s.what { self.v_lamps(c, a) } else { self.v_print(c, a, self.print_of(&s.dev)) } }
        if matches!(s.how, How::Flip(_)) && on && self.hit(c, l, a, id) { c.inside(a, || c.fill(all, 16., rgb(0xffffff, 0.05))) }
        if self.foc == Some(SETS + i) { c.line(a.inset(4.), 12., 1.5, acc()) }
        c.ghost(a, if on || self.sent { 1. } else { 0.38 }, || {
            let b = self.pill_of(s, a);
            let x = if let How::Photo(p) = &s.how {
                let f = r(a.x + 16., a.y + 16., 128., 72.);
                match p { Some(p) => c.image(p, f, 9.), None => { c.fill(f, 9., rgb(0xffffff, 0.08)); c.icon('\u{E91B}', f, 20., SOFT) } }
                f.x + f.w + 16.
            } else { a.x + 18. };
            let free = match s.how { How::Bar { .. } | How::Tint(_) => self.track().0 - x - 16., How::Word => a.x + a.w - 18. - x, _ => b.x - x - 16. };
            let refused = !self.sent && self.no.as_ref().is_some_and(|n| n.0 == s.head && n.1 == s.name);
            let note = if refused { "Windows didn't accept it." } else { &s.note };
            if note.is_empty() { c.text(s.name, r(x, a.y, free, a.h - 1.), 13.5, 550, WHITE, Al::L) } else {
                let y = a.y + (a.h - 40.) / 2.;
                c.text(s.name, r(x, y, free, 21.), 13.5, 550, WHITE, Al::L);
                c.text(note, r(x, y + 20., free, 18.), 12., 400, FAINT, Al::L);
            }
            match &s.how {
                How::Flip(v) => self.knob(c, a, *v as i32 as f32),
                How::Show | How::Word => {}
                How::Push(t, can) => if *can { self.pill(c, l, b, t, id, false) } else { c.ghost(b, 0.4, || { c.fill(b, 16., rgb(0xffffff, 0.11)); c.text(t, b, 12.5, 600, WHITE, Al::C) }) },
                How::Bar { range: (lo, hi), def, val, say, .. } => {
                    let ((bx, bw), k) = (self.track(), |v: i32| (v - lo) as f32 / (hi - lo) as f32);
                    let h = self.hit(c, l, r(bx - 10., a.y + 6., bw + 20., a.h - 12.), A::Tug(i as u16)) || self.tug == Some(i);
                    self.rail(c, a.y + a.h / 2., k(*val), h, def.map(k), acc());
                    c.text(&say(*val), r(bx + bw + 12., a.y, a.x + a.w - 18. - bx - bw - 12., a.h - 1.), 12.5, 600, WHITE, Al::R);
                }
                How::Tint(t) => {
                    let ((bx, bw), y) = (self.track(), a.y + a.h / 2.);
                    let h = self.hit(c, l, r(bx - 10., a.y + 6., bw + 20., a.h - 12.), A::Tug(i as u16)) || self.tug == Some(i);
                    // sase bucati, cate una intre doua culori pline
                    c.fill(r(bx - 3., y - 4., 8., 8.), 4., rgb(ram::hue(0.), 1.)); c.fill(r(bx + bw - 5., y - 4., 8., 8.), 4., rgb(ram::hue(RAINBOW), 1.));
                    let n = 12;
                    for j in 0..n { let k = |j: usize| j as f32 / n as f32; c.side(r((bx + bw * k(j)).round(), y - 4., (bw / n as f32).ceil(), 8.), 0., rgb(ram::hue(k(j) * RAINBOW), 1.), rgb(ram::hue(k(j + 1) * RAINBOW), 1.)) }
                    let w = r(a.x + a.w - 18. - 26., y - 13., 26., 26.);
                    let hw = self.hit(c, l, w.inset(-4.), A::White(i as u16));
                    c.fill(w.inset(if hw { 0. } else { 1.5 }), 13., WHITE);
                    match ram::place(*t) {
                        Some(k) => { let (x, n) = (bx + bw * (k / RAINBOW).min(1.), if h { 10. } else { 9. }); c.fill(r(x - n - 1., y - n, 2. * n + 2., 2. * n + 2.), n + 1., rgb(0x04060f, 0.25)); c.fill(r(x - n, y - n, 2. * n, 2. * n), n, WHITE); c.fill(r(x - n + 2.5, y - n + 2.5, 2. * n - 5., 2. * n - 5.), n - 2.5, rgb(*t, 1.)) }
                        None => c.line(w.inset(-3.5), 16.5, 2., rgb(0xffffff, 0.95)),
                    }
                }
                How::Photo(_) => if on { self.pill(c, l, b, "Choose", id, false) } else { c.fill(b, 16., rgb(0xffffff, 0.11)); c.text("Choose", b, 12.5, 600, WHITE, Al::C) },
                How::List(v, at) => {
                    let t = v.get(*at).map_or("", |o| &o.text);
                    if v.len() < 2 { return c.text(t, r(b.x, b.y - 0.5, b.w, b.h), 12.5, 600, SOFT, Al::R) }
                    c.fill(b, 16., rgb(0xffffff, if on && self.hit(c, l, b, id) { 0.20 } else { 0.11 }));
                    c.text(t, r(b.x + 15., b.y - 0.5, b.w - 40., b.h), 12.5, 600, WHITE, Al::L);
                    c.icon('\u{E70D}', r(b.x + b.w - 29., b.y, 18., b.h), 9., SOFT);
                }
            }
        });
    }
    /// Acelasi text pe o pagina inchisa si pe una deschisa, scris cum ar scrie Windows cu ce e ales.
    fn v_print(&self, c: &Ctx, a: R, p: Print) {
        let w = ((a.w - 36. - 12.) / 2.).floor();
        for (i, (page, ink)) in [(0x1b1b1d, 0xf4f4f4), (0xffffff, 0x111111)].into_iter().enumerate() {
            let b = r(a.x + 18. + i as f32 * (w + 12.), a.y + 16., w, a.h - 32.);
            c.fill(b, 12., rgb(page, 1.));
            let t = b.inset(6.);
            c.print(t, p, || for (y, size, s) in [(4., 12., "The quick brown fox jumps over the lazy dog"), (25., 14., "The quick brown fox jumps over the dog"), (51., 19., "Hamburg 0123456789")] { c.text(s, r(t.x + 9., t.y + y, t.w - 18., size + 10.), size, 400, rgb(ink, 1.), Al::L) });
        }
    }
    /// Betele de memorie, cu becurile lor cum s-ar misca acum.
    fn v_lamps(&self, c: &Ctx, a: R) {
        let (f, t, (m, n)) = (self.fx(), self.born.elapsed().as_secs_f32(), ram::sticks());
        let (w, gap) = (34., 26.);
        let x = a.x + (a.w - m as f32 * w - (m as f32 - 1.) * gap) / 2.;
        for k in 0..m {
            let b = r((x + k as f32 * (w + gap)).round(), a.y + 12., w, a.h - 24.);
            c.fill(b, 8., rgb(0x0b0d12, 0.85)); c.line(b.inset(0.5), 7.5, 1., rgb(0xffffff, 0.10));
            let (top, each) = (b.y + 6., (b.h - 12.) / n as f32);
            for i in 0..n {
                let q = ram::look(&f, t, (k, m), (i, n));
                let e = r(b.x + 7., top + i as f32 * each + 1., w - 14., each - 2.);
                // lumina se vede putin si in jurul becului
                let lit = q.r.max(q.g).max(q.b);
                c.fill(r(e.x - 4., e.y - 1., e.w + 8., e.h + 2.), 4., Col { a: 0.22 * lit, ..q });
                c.fill(e, 3., rgb(0xffffff, 0.05));
                c.fill(e, 3., Col { a: lit.min(1.), r: q.r / lit.max(0.01), g: q.g / lit.max(0.01), b: q.b / lit.max(0.01) });
            }
        }
    }
    /// „Se vede bine?”, cu secundele ramase.
    fn v_ask(&self, c: &Ctx, l: R, a: R) {
        let Some((_, end)) = self.back else { return };
        self.plate(c, a, true, true);
        c.line(a.inset(0.75), 15.5, 1.5, acc());
        let n = end.saturating_duration_since(Instant::now()).as_secs_f32().ceil();
        c.text("Keep it like this?", r(a.x + 18., a.y + 12., a.w - 270., 21.), 13.5, 550, WHITE, Al::L);
        c.text(&format!("It goes back by itself in {n} s."), r(a.x + 18., a.y + 32., a.w - 270., 18.), 12., 400, FAINT, Al::L);
        self.pill(c, l, r(a.x + a.w - 242., a.y + 16., 108., 32.), "Go back", A::Back, false);
        let k = r(a.x + a.w - 126., a.y + 16., 108., 32.);
        self.pill(c, l, k, "Keep", A::Keep, true);
        if self.foc == Some(ASK) { c.line(k.inset(-4.), 20., 1.5, acc()) }
    }
    /// Comutatorul din dreapta randului; `val` merge de la 0 la 1.
    fn knob(&self, c: &Ctx, a: R, val: f32) {
        let t = r(a.x + a.w - 58., a.y + (a.h - 22.) / 2., 40., 22.);
        c.fill(t, 11., rgb(0xffffff, 0.18));
        if val > 0.01 { c.fill(t, 11., Col { a: val.min(1.), ..acc() }) }
        c.fill(r(t.x + 3. + 18. * val, t.y + 3., 16., 16.), 8., if val > 0.5 { rgb(0x101218, 1.) } else { WHITE });
    }
    fn v_line(&self, c: &Ctx, l: R, i: usize, a: R, first: bool, last: bool) {
        let x = line(i);
        let all = self.plate(c, a, first, last);
        let on = live(x);
        let flips = matches!(x.kind, Flip(_) | Own(_));
        let hot = on && flips && self.hit(c, l, a, A::Line(i as u16));
        if hot { c.inside(a, || c.fill(all, 16., rgb(0xffffff, 0.05))) }
        if self.foc == Some(i) { c.line(a.inset(4.), 12., 1.5, acc()) }
        c.ghost(a, if on { 1. } else { 0.38 }, || self.v_inner(c, l, i, x, a, on));
    }
    fn v_inner(&self, c: &Ctx, l: R, i: usize, x: &Line, a: R, on: bool) {
        let wh = |k| rgb(0xffffff, k);
        let id = i as u16;
        let note = self.note(x);
        let val = slot(x.kind).map_or(0., |s| self.vals[s]);
        let want = slot(x.kind).map_or(0, |s| self.want[s]);
        let end = a.x + a.w - 18.;
        let head = match x.kind { Side | Align | Hue => 46., _ => if self.beside(x) { a.h } else { a.h - 44. } };
        let free = match x.kind {
            Slide(..) => self.track().0 - a.x - 34., Flip(_) | Own(_) => a.w - 96., Do(_) => a.w - 170.,
            Pick(_, v) if self.beside(x) => a.w - 54. - v.iter().map(|s| self.width(s)).sum::<f32>(),
            _ => a.w - 36.,
        };
        // dintr-o cale lunga conteaza discul si ultimele foldere
        let note = if matches!(x.kind, Pick(S::BeamTo, _)) && want == 3 { short_path(note, |s| self.g.measure(s, 12., 400) <= free) } else { note };
        if note.is_empty() { c.text(x.name, r(a.x + 18., a.y, free, head - 1.), 13.5, 550, WHITE, Al::L) } else {
            let y = a.y + (head - 40.) / 2.;
            c.text(x.name, r(a.x + 18., y, free, 21.), 13.5, 550, WHITE, Al::L);
            c.text(&note, r(a.x + 18., y + 20., free, 18.), 12., 400, FAINT, Al::L);
        }
        // apasarea ajunge la randuri doar cand au rost
        let hit = |b: R, k: A| on && self.hit(c, l, b, k);
        match x.kind {
            Flip(_) | Own(_) => self.knob(c, a, val),
            Slide(s, _, f) => {
                let ((bx, bw), (lo, hi)) = (self.track(), opts::range(s));
                let (k, y) = (((val - lo as f32) / (hi - lo) as f32).clamp(0., 1.), a.y + a.h / 2.);
                let h = hit(r(bx - 10., a.y + 6., bw + 20., a.h - 12.), A::Line(id)) || self.grab == Some(i);
                self.rail(c, y, k, h, Some((opts::def(s) - lo) as f32 / (hi - lo) as f32), acc());
                c.text(&f(want), r(bx + bw + 12., a.y, end - bx - bw - 12., a.h - 1.), 12.5, 600, WHITE, Al::R);
            }
            Pick(..) | OwnPick(..) => {
                let v: &[&str] = match &x.kind { Pick(_, v) => v, OwnPick(_, v) => v, _ => &[] };
                let ws: Vec<f32> = v.iter().map(|s| self.width(s)).collect();
                let all = ws.iter().sum::<f32>() + 6.;
                let b = if self.beside(x) { r(end - all, a.y + (a.h - 34.) / 2., all, 34.) } else { r(a.x + 16., a.y + a.h - 46., all.min(a.w - 32.), 34.) };
                c.fill(b, 17., wh(0.09));
                let at = |i: usize| b.x + 3. + ws[..i].iter().sum::<f32>();
                // lumina aluneca de la un raspuns la altul
                let (p, q) = ((val.max(0.).floor() as usize).min(v.len() - 1), (val.max(0.).ceil() as usize).min(v.len() - 1));
                let k = val.fract();
                let m = r(at(p) + (at(q) - at(p)) * k, b.y + 3., ws[p] + (ws[q] - ws[p]) * k, 28.);
                c.fill(m, 14., wh(0.92));
                for (j, s) in v.iter().enumerate() {
                    let o = r(at(j), b.y + 3., ws[j], 28.);
                    let (h, sel) = (hit(o, A::Part(id, j as u8)), want == j as i32);
                    if h && !sel { c.fill(o, 14., wh(0.10)) }
                    let over = 1. - (val - j as f32).abs().min(1.);
                    c.text(s, r(o.x, o.y - 0.5, o.w, o.h), 12.5, 600, if over > 0.5 { rgb(0x101218, 1.) } else { WHITE }, Al::C);
                }
            }
            Many(_) => {
                let (mut o, top) = if self.beside(x) { (end - self.chips(), a.y + (a.h - 34.) / 2.) } else { (a.x + 16., a.y + a.h - 46.) };
                for (j, (bit, s)) in self.sights.iter().enumerate() {
                    let s = brief(s);
                    let b = r(o, top, self.width(&s), 34.);
                    // cine are foarte multe discuri le gaseste pe toate in meniul widgetului
                    if b.x + b.w > end + 1. { break }
                    let (h, sel) = (hit(b, A::Part(id, j as u8)), want & bit != 0);
                    c.fill(b, 17., if sel { wh(if h { 1. } else { 0.92 }) } else { wh(if h { 0.19 } else { 0.09 }) });
                    c.text(&s, r(b.x, b.y - 0.5, b.w, b.h), 12.5, 600, if sel { rgb(0x101218, 1.) } else { WHITE }, Al::C);
                    if self.foc == Some(i) && self.chip == j { c.line(b.inset(-3.), 20., 1.5, acc()) }
                    o += b.w + 6.;
                }
            }
            Side | Align => {
                let (n, up) = (choices(x.kind), self.want[S::Side as usize] >= 2);
                let gap = 10.;
                let w = ((a.w - 36. - gap * (n as f32 - 1.)) / n as f32).min(132.);
                for j in 0..n {
                    let b = r(a.x + 18. + j as f32 * (w + gap), a.y + 42., w, 78.);
                    let h = hit(b, A::Part(id, j as u8));
                    let over = 1. - (val - j as f32).abs().min(1.);
                    c.fill(b, 13., wh(0.05 + if h { 0.06 } else { 0. } + 0.07 * over));
                    if over > 0.02 { c.line(b.inset(0.75), 12.5, 1.5, Col { a: over, ..acc() }) }
                    // un ecran mic, cu dockul acolo unde l-ai pune
                    let m = r(b.x + (b.w - 72.) / 2., b.y + 9., 72., 42.);
                    c.fill(m, 5., rgb(0x04060f, 0.34)); c.line(m.inset(0.5), 4.5, 1., wh(0.20));
                    let (side, at) = if matches!(x.kind, Side) { (j, 1) } else { (self.want[S::Side as usize] as usize, j) };
                    let long = if side >= 2 { 20. } else { 30. };
                    let (free, off) = if side >= 2 { (m.h, 3.) } else { (m.w, 3.) };
                    let p = match at { 0 => off, 1 => (free - long) / 2., _ => free - long - off };
                    let d = match side { 0 => r(m.x + p, m.y + m.h - 9., long, 6.), 1 => r(m.x + p, m.y + 3., long, 6.), 2 => r(m.x + 3., m.y + p, 6., long), _ => r(m.x + m.w - 9., m.y + p, 6., long) };
                    let whole = self.vals[S::Full as usize] > 0.5;
                    if whole { c.fill(match side { 0 => r(m.x + 1., m.y + m.h - 9., m.w - 2., 8.), 1 => r(m.x + 1., m.y + 1., m.w - 2., 8.), 2 => r(m.x + 1., m.y + 1., 8., m.h - 2.), _ => r(m.x + m.w - 9., m.y + 1., 8., m.h - 2.) }, 3., wh(0.22)) }
                    c.fill(if whole { d.inset(1.) } else { d }, if whole { 2. } else { 2.5 }, if over > 0.5 || h { acc() } else { wh(0.55) });
                    let s = if matches!(x.kind, Side) { ["Bottom", "Top", "Left", "Right"][j] } else if up { ["Top", "Center", "Bottom"][j] } else { ["Left", "Center", "Right"][j] };
                    c.text(s, r(b.x, b.y + 54., b.w, 19.), 12., if over > 0.5 { 650 } else { 500 }, if over > 0.5 || h { WHITE } else { SOFT }, Al::C);
                }
            }
            Hue => {
                for j in 0..=opts::HUES.len() {
                    let b = r(a.x + 18. + j as f32 * 42., a.y + 46., 30., 30.);
                    let (h, over) = (hit(b.inset(-5.), A::Part(id, j as u8)), 1. - (val - j as f32).abs().min(1.));
                    let col = rgb(opts::HUES.get(j).map_or_else(sys::accent, |h| h.1), 1.);
                    c.fill(b.inset(if h { 0. } else { 1.5 }), 15., col);
                    if over > 0.02 { c.line(b.inset(-3.5), 18.5, 2., wh(0.95 * over)) }
                    if j == opts::HUES.len() { for (p, q) in [(0., 0.), (1., 0.), (0., 1.), (1., 1.)] { c.fill(r(b.x + 9. + p * 6.5, b.y + 9. + q * 6.5, 5.5, 5.5), 1., rgb(0x0d1a2b, 0.9)) } }
                }
                let n = want as usize;
                c.text(opts::HUES.get(n).map_or("From Windows", |h| h.0), r(end - 160., a.y, 160., 46.), 12.5, 600, SOFT, Al::R);
            }
            Do(d) => {
                let (s, strong) = match d {
                    D::City => (if self.city.is_empty() { "Choose" } else { "Change" }, false), D::Places => ("Put back", false), D::Windows | D::Page | D::Tuner | D::Rgb | D::Mixer | D::Screen | D::Theme | D::Apps | D::Store => ("Open", false), D::Quit => ("Quit", false),
                    D::All => if self.sure { ("Click again", true) } else { ("Reset all", false) },
                    D::Update => match &self.news { News::Busy => ("Checking…", false), News::Here(_) => ("Update now", true), _ => ("Check now", false) },
                };
                let b = r(end - 112., a.y + (a.h - 32.) / 2., 112., 32.);
                if on { self.pill(c, l, b, s, A::Line(id), strong) } else { c.fill(b, 16., wh(0.11)); c.text(s, b, 12.5, 600, WHITE, Al::C) }
            }
        }
    }
    /// Randul mic de sub nume; unele spun ce e acum.
    fn note(&self, x: &Line) -> String {
        match x.kind {
            Do(D::City) => if self.city.is_empty() { "None yet".into() } else { self.city.clone() },
            Pick(S::BeamTo, _) if self.want[S::BeamTo as usize] == 3 && !self.beam.is_empty() => {
                // un disc scos se vede fara sa-l atingem; unul adormit ar tine fereastra pe loc
                let on = self.beam.bytes().next().filter(|_| self.beam[1..].starts_with(':')).is_none_or(|d| unsafe { windows::Win32::Storage::FileSystem::GetLogicalDrives() } >> (d.to_ascii_uppercase().wrapping_sub(b'A') & 31) & 1 != 0);
                if on { self.beam.clone() } else { format!("{} isn't connected. Using Downloads.", &self.beam[..2]) }
            }
            Do(D::Places) => "Each at the top of its side, on the main monitor.".into(),
            Do(D::Windows) => "Network, accounts and the rest.".into(),
            Do(D::Update) => { let v = update::ver(); match &self.news { News::Latest => format!("You have {v}, the latest one."), News::Here(n) => format!("You have {v}. Version {n} is ready."), News::Fail => format!("You have {v}. GitHub didn't answer, try again in a moment."), _ => format!("You have {v}.") } }
            Pick(S::Hot, v) => { let n = self.want[S::Hot as usize] as usize; match self.hot { Some(h) if n < 3 && v[n] != h => format!("Another app is using it, so {h} opens it for now."), _ => x.note.into() } }
            Flip(S::Blur) if !self.clear => "Turned off in Windows. Turn on Transparency on the Personalize page.".into(),
            _ => x.note.into(),
        }
    }
    /// 0 scrie in jurnal tot ce se poate apasa; 1 deseneaza intr-un fisier; 2 pagina; 3 derulare.
    #[cfg(feature = "probe")]
    fn test(&mut self, w: usize, l: isize) {
        match w {
            0 => {
                let mut s = format!("SETARI pagina={} sus={} cautat=[{}] focus={:?} in_drum={}\n", self.page, self.y, self.ed.s, self.foc, self.loose.len());
                for (b, a) in &self.gl.hits { if let Act::S(a) = a {
                    let n = match a { A::Line(i) | A::Part(i, _) => line(*i as usize).name.to_string(), A::Vol(i) | A::Mute(i) => self.voices.get(*i as usize).map_or(String::new(), |v| format!("{} {:.2} {}", v.name, v.vol, v.mute)), A::Drop(i) => self.extra.get(*i as usize).map_or(String::new(), |a| a.name.to_string()), A::Gone(i) => self.progs.get(*i as usize).map_or(String::new(), |a| a.name.clone()), A::Set(i) => self.sets.get(*i as usize).map_or(String::new(), |x| format!("{} {}", x.name, match &x.how { How::List(v, at) => v.iter().enumerate().map(|(i, o)| format!("{}{}{}", if i == *at { ">" } else { "" }, o.text, if o.hint.is_empty() { "" } else { "*" })).collect::<Vec<_>>().join(" | "), How::Flip(v) => v.to_string(), How::Photo(p) => p.is_some().to_string(), _ => Self::held(x).to_string() })), A::Tug(i) | A::White(i) => self.sets.get(*i as usize).map_or(String::new(), |x| format!("{} {}", x.name, Self::held(x))), _ => String::new() };
                    s += &format!("  {a:?} {},{} {n}\n", ((b.x + b.w / 2.) * self.gl.s) as i32, ((b.y + b.h / 2.) * self.gl.s) as i32)
                } }
                for i in 0..self.want.len() { let n = if i < opts::COUNT { format!("{:?}", opts::at(i)) } else { format!("O{}", i - opts::COUNT) }; s += &format!("VAL {n} {} {:.2}\n", self.want[i], self.vals[i]) }
                crate::log(&(s + "GATA"));
            }
            1 => { let p = format!("{}{l}", std::env::var("ABUR_POZA").unwrap_or_default()); self.flush(); let me = &*self; me.gl.dump(&me.g, &p, |c| me.view(c)); crate::log("POZA") }
            2 => self.go(l as u8),
            _ => { self.to = (l as f32).clamp(0., self.most()); self.wake() }
        }
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    #[test] fn only_a_second_press_says_yes() {
        assert!(meant(WM_LBUTTONDOWN, 0) && !meant(WM_LBUTTONDBLCLK, 0));
        assert!(meant(WM_KEYDOWN, 0x001C_0001) && !meant(WM_KEYDOWN, 0x401C_0001));
    }
    /// Fiecare setare are randul ei, si niciuna nu apare de doua ori.
    #[test] fn every_setting_is_here_once() {
        let v: Vec<usize> = PARTS.iter().flat_map(|p| p.lines).filter_map(|x| set_of(x.kind)).map(|s| s as usize).collect();
        // luminile isi fac singure randurile, dupa jocul ales
        for i in 0..opts::COUNT { let s = opts::at(i); assert_eq!(v.iter().filter(|x| **x == i).count(), !format!("{s:?}").starts_with("Ram") as usize, "{s:?}") }
        for p in PARTS { assert!((p.page as usize) < PAGES.len()) }
    }
    #[test] fn a_long_path_keeps_its_end() {
        let f = |s: &str, n| short_path(s.into(), |t| t.chars().count() <= n);
        assert_eq!(f("C:\\Unu\\Doi\\Trei", 20), "C:\\Unu\\Doi\\Trei");
        assert_eq!(f("C:\\Unu\\Doi\\Trei", 14), "C:\\…\\Doi\\Trei");
        assert_eq!(f("C:\\Unu\\Doi\\Trei", 11), "C:\\…\\Trei");
        assert_eq!(f("C:\\Unu\\Doi\\Trei", 3), "…\\Trei");
        assert_eq!(f("C:\\Telefon", 3), "C:\\Telefon");
    }
    #[test] fn answers_match_the_range() {
        for x in PARTS.iter().flat_map(|p| p.lines) {
            let Some(s) = set_of(x.kind) else { continue };
            let n = choices(x.kind) as i32;
            if n > 0 { assert_eq!(opts::range(s), (0, n - 1), "{}", x.name) }
            if let Flip(_) = x.kind { assert_eq!(opts::range(s), (0, 1), "{}", x.name) }
            // pasii ajung la valoarea obisnuita
            if let Slide(s, step, _) = x.kind { assert_eq!((opts::def(s) - opts::range(s).0) % step, 0, "{}", x.name) }
        }
    }
}
