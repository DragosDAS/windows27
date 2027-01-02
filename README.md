<div align="center">

# windows27

**Windows 11, but prettier, calmer and faster to use. In one 3 MB file.**

The app inside is called **Abur**, Romanian for *steam*. It gives you a glass dock, a new Start menu,
widgets and a better file window, and it barely touches your PC's memory.

**[⬇ Download Abur.exe](https://github.com/DragosDAS/windows27/releases/latest)**

<img src="docs/desktop.jpg" alt="Clock, PC stats and music widgets above the Abur dock" width="100%">

</div>

## Try it in a minute

1. You need Windows 11, 64-bit.
2. [Download Abur.exe](https://github.com/DragosDAS/windows27/releases/latest), put it in a folder of its own and open it.
3. Right-click an empty part of the dock to find the settings, or to quit.

Don't like it? Quit Abur and your normal taskbar is back. There is no installer: to remove it, turn off **Start with Windows**, quit and delete the folder.

> [!NOTE]
> Abur isn't signed and listens for a few keys, like <kbd>Win</kbd> and <kbd>Alt</kbd>+<kbd>Tab</kbd>, so Microsoft Defender may mistake it for malware. All the code is here if you want to check it first.

## What you get

**Every day**

- **Dock**: live previews of your windows, unread badges, download progress and music buttons. Drag a shortcut onto it to keep an app there, or a tray icon next to the clock. On any edge, in any size, on every monitor.
- **Start and search**: just type. It finds apps, files and Windows settings, and does the math too. Start can show all your apps, only the pinned ones, or both.
- **Alt+Tab** with live previews.
- **Sound, tray and calendar** in the same glass as everything else.
- **Widgets**: clock, weather, PC stats and music, anywhere on the desktop. You pick which stats and drives show.

**Files**

- **File window**: tabs that are still there tomorrow, big previews with <kbd>Space</kbd>, folder sizes, renaming many files at once, and undo.
- **Safer copying and deleting**: see both files before you replace one, pause a copy, and find out which program keeps a file open.
- **Recycle Bin** for all your drives in one place.

**Handy tools**

- **Screenshots**: draw on them, hide private parts, copy the text out of them and open QR codes.
- **Clipboard history**: the last 50 things you copied. Pin the ones you use often.
- **Video downloads**: paste a YouTube, TikTok or Instagram link and save it in the highest quality, or only the sound. Needs [yt-dlp](https://github.com/yt-dlp/yt-dlp).
- **Calculator** with units, currencies, dates and a programmer mode.
- **Task Manager** with a page for your CPU, GPU, every memory stick, every disk and the network.
- **Music** with lyrics that follow the song, in a panel hidden at the top of the screen.

**Make it yours**

- **Settings** for nearly everything above, and each change shows right away.
- **Brightness** for each monitor, without reaching for its buttons.
- **Clearer text**, made for OLED screens too, without touching your fonts.
- **Lights** for Corsair memory on AMD motherboards. Needs [PawnIO](https://pawnio.eu).
- **Windows Debloat**: turn off ads, tracking and apps you never asked for. Nothing changes until you click.

<img src="docs/dock.jpg" alt="Live previews above the dock, and the dock on the left edge with the weather open" width="100%">

<img src="docs/files.jpg" alt="The file window showing a folder with photos and videos" width="100%">

<details>
<summary><b>More pictures</b></summary>
<br>

**Settings**
<img src="docs/settings.jpg" alt="The settings window on its Dock page and on its Icons and previews page" width="100%">

**Keeping an app in the dock**
<img src="docs/pin.jpg" alt="An app dragged onto the dock, which opens a free spot for it under the words Keep in dock" width="100%">

**Start, with only the pinned apps**
<img src="docs/start.jpg" alt="The Start page of the settings, next to a small Start menu with twelve pinned apps" width="100%">

**Choosing what PC stats shows**
<img src="docs/stats.jpg" alt="The Desktop page of the settings, next to three versions of the PC stats widget" width="100%">

**Brightness**
<img src="docs/display.jpg" alt="The Display page with a brightness slider for each of two monitors" width="80%">

**Two monitors, each with its own dock**
<img src="docs/monitors.jpg" alt="Two monitors, each with its own dock; the top panel is open on the left one" width="100%">

**The full-size dock**
<img src="docs/wide.jpg" alt="The full-size dock, from one end of the screen to the other" width="100%">

**Unread badges**
<img src="docs/badges.jpg" alt="The dock with a red 3 on the Discord icon" width="100%">

**Saving a video**
<img src="docs/create.jpg" alt="The Create tab downloading a video, with the choices Highest quality, 1080p, Audio only and Thumbnail" width="100%">

**Progress on icons, virtual desktops, keyboard language and battery**
<img src="docs/corner.jpg" alt="The dock with three desktops, a download bar on the browser icon, the keyboard language and the battery" width="100%">

**Lights and text**
<img src="docs/lights.jpg" alt="The Lights page with four memory sticks in rainbow colors, and the Text page with samples for two monitors" width="100%">

**The top panel**
<img src="docs/panel.jpg" alt="The Music and PC tabs of the top panel" width="100%">

**Desktop menu and clipboard history**
<img src="docs/desk.jpg" alt="The glass menu of the desktop, and the clipboard history with a text, a link, a picture and two files" width="100%">

**Previews with Space**
<img src="docs/peek.jpg" alt="A picture opened big with Space over the file window" width="100%">

**Replacing a file**
<img src="docs/replace.jpg" alt="Abur asking which of two files with the same name to keep" width="100%">

**Recycle Bin, and choosing a file for another program**
<img src="docs/choose.jpg" alt="The Recycle Bin, and Abur's window choosing a picture for another program" width="100%">

**Screenshots**
<img src="docs/shot.png" alt="A screenshot with a marked line, an arrow and a hidden door code, and the tools below it" width="80%">

**Calculator**
<img src="docs/calculator.jpg" alt="Three calculators: standard with its history, programmer with the bits, and a unit converter" width="100%">

**Task Manager**
<img src="docs/tasks.jpg" alt="The CPU page with a graph for each core, and the RAM page with every stick in its slot" width="100%">

**Windows Debloat**
<img src="docs/debloat.jpg" alt="The Windows Debloat page, with switches for background work, privacy and ads" width="70%">

<sub>The pictures use made-up music, files and numbers, and most are Abur's own drawing over a sample background.</sub>

</details>

## Is it really that light?

| | |
|---|---|
| Dock, panel, widgets, Start and Alt+Tab | about 25 MB of memory |
| A file window or the settings | 15 to 30 MB, only while open |
| Processor when idle | under 0.2% of one core |

<sub>Measured on one PC in January 2027. Yours will differ a little.</sub>

It's written in Rust, with no browser hidden inside.

## Shortcuts

| | |
|---|---|
| <kbd>Win</kbd> | Start |
| <kbd>Win</kbd>+<kbd>E</kbd> | Files |
| <kbd>Win</kbd>+<kbd>V</kbd> | What you copied |
| <kbd>Win</kbd>+<kbd>Shift</kbd>+<kbd>S</kbd> | Screenshot |
| <kbd>Ctrl</kbd>+<kbd>Shift</kbd>+<kbd>Esc</kbd> | Task Manager |
| <kbd>Win</kbd>+<kbd>1</kbd> … <kbd>9</kbd> | The app in that place in the dock |

Prefer the Windows version of any of these? Turn Abur's off on the **Keyboard** page of the settings.

<details>
<summary><b>Shortcuts in the file window</b></summary>
<br>

| | |
|---|---|
| <kbd>Space</kbd> | Preview |
| <kbd>Ctrl</kbd>+<kbd>T</kbd> / <kbd>Ctrl</kbd>+<kbd>W</kbd> | New tab / close tab |
| <kbd>Ctrl</kbd>+<kbd>Shift</kbd>+<kbd>T</kbd> | Reopen the tab you closed |
| <kbd>Ctrl</kbd>+<kbd>PgUp</kbd> / <kbd>Ctrl</kbd>+<kbd>PgDn</kbd> | Previous / next tab |
| <kbd>Ctrl</kbd>+<kbd>F</kbd> / <kbd>Ctrl</kbd>+<kbd>L</kbd> | Search / type a path |
| <kbd>Ctrl</kbd>+<kbd>1</kbd> / <kbd>Ctrl</kbd>+<kbd>2</kbd> | Icons / list |
| <kbd>Ctrl</kbd>+<kbd>Shift</kbd>+<kbd>N</kbd> | New folder |
| <kbd>Ctrl</kbd>+<kbd>Shift</kbd>+<kbd>C</kbd> | Copy path |
| <kbd>F2</kbd> / <kbd>Del</kbd> / <kbd>Ctrl</kbd>+<kbd>Z</kbd> | Rename (one or several) / delete / undo |

</details>

## Your data stays with you

No account, no tracking, no ads. What you copy is gone when you quit, except what you pin, and that is encrypted. Abur goes online only for:

- **lyrics**: the song's title, artist and length go to [lrclib.net](https://lrclib.net)
- **weather**: your city goes to [open-meteo.com](https://open-meteo.com)
- **currency rates**: from [frankfurter.dev](https://frankfurter.dev), without the amount you convert
- **updates**: it asks GitHub for the newest version, and installs it only when you click
- **videos** you choose to download

## Good to know

- For the glass look, turn on **Transparency effects** in the Windows settings, under **Personalization › Colors**.
- If you changed something on the **Text** or **Windows Debloat** page, put it back before you delete Abur. Those changes live in Windows.
- This is a young personal project, built for one PC and shared as it grows. Found a bug? [Tell me about it](https://github.com/DragosDAS/windows27/issues).

<details>
<summary><b>Build it yourself</b></summary>
<br>

You need [Rust](https://rustup.rs) and the Visual Studio C++ build tools. The comments in the code are in Romanian.

```powershell
git clone https://github.com/DragosDAS/windows27
cd windows27
cargo build --release
.\target\release\abur.exe
```

</details>

## Thank you

[MrTuNNe](https://github.com/MrTuNNe), for screenshots, clipboard history, the desktop menu and much more. [OpenRGB](https://openrgb.org), for working out how memory lights talk, and [PawnIO](https://pawnio.eu), for the way to reach them. [yt-dlp](https://github.com/yt-dlp/yt-dlp), for the downloads.
