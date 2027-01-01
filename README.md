<div align="center">

# windows27

**A better UI & UX for Windows 11, in a 1.1 MB program.**

The app inside is called **Abur** (Romanian for *steam*): a glass dock, Start menu, Alt+Tab,
widgets and file window, written in Rust and made to use as little of your PC as possible.

<img src="docs/desktop.jpg" alt="Clock, PC stats and music widgets above the Abur dock" width="100%">

</div>

## What's inside

| | |
|---|---|
| **Dock** | Replaces the taskbar while Abur runs. Drag icons to reorder them, pin apps, pick one of several open windows. It hides behind maximized and full-screen apps and comes back when you reach for it. |
| **Start menu** | All your apps, the pinned ones, your folders and the power buttons in one view. Just start typing to search apps and files. |
| **Alt+Tab** | Live previews of your windows, in the order you last used them. |
| **File window** | Tabs, clickable path, search, icons or a list (the same in every folder, or chosen one by one), video lengths on thumbnails, a details panel, undo. |
| **Top panel** | Hidden until you touch the top of the screen: music with synced lyrics, PC stats, and tools for creators. |
| **Widgets** | Clock and weather, PC stats, music. Move them anywhere on the desktop, or hide them. |
| **Sound and tray** | Volume, output devices and tray icons open in the same glass, not in the Windows flyouts. |

### The file window

<img src="docs/files.jpg" alt="The file window showing a folder with photos and videos" width="100%">

It opens from the dock, the Start menu or <kbd>Win</kbd>+<kbd>E</kbd>. Deleting goes to the Recycle Bin,
<kbd>Ctrl</kbd>+<kbd>Z</kbd> takes back the last change, and you can drag files to and from other programs.
The right-click menu is drawn by Abur too, and still lists the options your own programs add.

<img src="docs/menu.jpg" alt="The glass right-click menu over a video file" width="70%">

### The top panel

<img src="docs/panel.jpg" alt="The Music and PC tabs of the top panel" width="100%">

- **Music** controls whatever is playing and follows the lyrics line by line.
- **PC** shows CPU, GPU, RAM and VRAM, switches to the high performance power plan, and clears temporary files older than two days.
- **Create** downloads a video or just its audio from a link (needs [yt-dlp](https://github.com/yt-dlp/yt-dlp)) and takes screenshots.

## How light is it?

| | |
|---|---|
| Program size | 1.1 MB, one file |
| Memory: dock, panel, widgets, Start, Alt+Tab | about 33 MB |
| Memory: one file window | about 30 MB, only while it is open |
| CPU when idle | about 0.5% of one core |
| Scrolling a folder with 264 videos | 4.2 ms per frame |

<sub>Private memory, measured on one PC with the release build on 1 January 2027. Yours will differ a little.</sub>

There is no browser engine or UI framework inside. Abur draws with Direct2D and lets Windows do the
blur and the animations.

## Try it

You need Windows 11 (64-bit).

**[Download Abur.exe](https://github.com/DragosDAS/windows27/releases/latest)**, put it in a folder of its own and open it.

Or build it yourself, with [Rust](https://rustup.rs) and the Visual Studio C++ build tools:

```powershell
git clone https://github.com/DragosDAS/windows27
cd windows27
cargo build --release
.\target\release\abur.exe
```

Right-click an empty part of the dock for widgets, **Start with Windows**, **Settings** and **Quit Abur**.

- Nothing in Windows is replaced for good. The taskbar comes back when you quit, and a tiny helper process brings it back even if Abur crashes.
- For the glass look, turn on **Settings › Personalization › Colors › Transparency effects**.
- Abur listens for a few keys (below) and is not signed, so Microsoft Defender may mistake it for malware and quarantine it. All the code is here if you want to check it first.

## Shortcuts

| Anywhere | |
|---|---|
| <kbd>Win</kbd> | Start menu |
| <kbd>Alt</kbd>+<kbd>Tab</kbd> | Switch windows, <kbd>Del</kbd> closes the selected one |
| <kbd>Win</kbd>+<kbd>E</kbd> | File window |

| In the file window | |
|---|---|
| <kbd>Ctrl</kbd>+<kbd>T</kbd> / <kbd>Ctrl</kbd>+<kbd>W</kbd> | New tab / close tab |
| <kbd>Ctrl</kbd>+<kbd>PgUp</kbd> / <kbd>Ctrl</kbd>+<kbd>PgDn</kbd> | Previous / next tab |
| <kbd>Ctrl</kbd>+<kbd>F</kbd> / <kbd>Ctrl</kbd>+<kbd>L</kbd> | Search / type a path |
| <kbd>Ctrl</kbd>+<kbd>1</kbd> / <kbd>Ctrl</kbd>+<kbd>2</kbd> | Icons / list |
| <kbd>Ctrl</kbd>+<kbd>Shift</kbd>+<kbd>N</kbd> | New folder |
| <kbd>Ctrl</kbd>+<kbd>Shift</kbd>+<kbd>C</kbd> | Copy path |
| <kbd>F2</kbd> / <kbd>Del</kbd> / <kbd>Ctrl</kbd>+<kbd>Z</kbd> | Rename / delete / undo |

## Your data stays with you

No account, no tracking, no ads. Settings are saved in two small files next to the program. Abur goes online only for:

- **lyrics**, by sending the song's title, artist and length to [lrclib.net](https://lrclib.net);
- **weather**, by sending the city you typed, then its coordinates, to [open-meteo.com](https://open-meteo.com);
- **downloads** you start yourself, through yt-dlp.

## How it evolved

Every stage is a commit, so you can [follow it from the start](https://github.com/DragosDAS/windows27/commits/main).

1. **The desktop**: dock, top panel, widgets, tray, sound, Start menu and Alt+Tab.
2. **The file window**, with its own glass right-click menus.
3. **Everything in English**, plus smoother scrolling and lower memory use.
4. **Icons or a list for every folder at once**, and the first release.

## Good to know

This is a young personal project, built for one PC and shared as it grows.

- There is no installer: it is one file you can delete when you no longer want it.
- Folders opened by other programs still open in Windows Explorer.
- The comments in the code are in Romanian.

<sub>The pictures use made-up music, files and numbers. The widget and panel pictures are Abur's own drawing placed over a sample background.</sub>
