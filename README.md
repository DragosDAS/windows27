<div align="center">

# windows27

**A better UI & UX for Windows 11, in a 1.6 MB program.**

The app inside is called **Abur** (Romanian for *steam*): a glass dock, Start menu, Alt+Tab,
widgets and file window, written in Rust and made to use as little of your PC as possible.

<img src="docs/desktop.jpg" alt="Clock, PC stats and music widgets above the Abur dock" width="100%">

</div>

## What's inside

| | |
|---|---|
| **Dock** | Replaces the taskbar while Abur runs. Drag icons to reorder them, pin apps, pick one of several open windows. It hides behind maximized and full-screen apps and comes back when you reach for it, or stays visible if you prefer. Click the clock for a small calendar. |
| **Several monitors** | Every monitor gets its own dock and top panel. Plug one in or take it out and Abur follows. |
| **Start menu** | All your apps, the pinned ones, your folders and the power buttons in one view. Just start typing to search apps and files. |
| **Alt+Tab** | Live previews of your windows, in the order you last used them. |
| **File window** | Tabs, clickable path, search, icons or a list (the same in every folder, or chosen one by one), video lengths on thumbnails, a details panel, undo, and its own windows for copying, replacing and deleting. |
| **Top panel** | Hidden until you touch the top of the screen: music with synced lyrics, PC stats, tools for creators, and the settings. |
| **Widgets** | Clock and weather, PC stats, music. Move them anywhere on the desktop, or hide them. |
| **Sound and tray** | Volume, output devices and tray icons open in the same glass, not in the Windows flyouts. |
| **Updates** | Abur tells you when a new version is out and installs it with one click. |

### On every monitor

<img src="docs/monitors.jpg" alt="Two monitors, each with its own dock; the top panel is open on the left one" width="100%">

Start, search, sound and the top panel open on the monitor you are using. A minimized window goes to the dock of the monitor it was on.

### The file window

<img src="docs/files.jpg" alt="The file window showing a folder with photos and videos" width="100%">

It opens from the dock, the Start menu or <kbd>Win</kbd>+<kbd>E</kbd>. Deleting goes to the Recycle Bin,
<kbd>Ctrl</kbd>+<kbd>Z</kbd> takes back the last change, and you can drag files to and from other programs.
The right-click menu is drawn by Abur too, and still lists the options your own programs add.

- **Servers and cloud folders**: type an address such as `\\server` to see what it shares. OneDrive, Google Drive and other cloud folders sit in the sidebar, and a small mark shows which files are only online.
- **Folders opened by other programs**, like "Show in folder" in a browser, open here too.
- **Choosing files for other programs**: when one asks you to open or save a file, you get this window instead of the old Windows one. If anything goes wrong, the Windows one comes back.

The last two share one switch in the settings, **Abur file windows**.

<img src="docs/menu.jpg" alt="The glass right-click menu over a video file" width="70%">

### Copying, replacing and deleting

<img src="docs/replace.jpg" alt="Abur asking which of two files with the same name to keep" width="100%">

When a name is already taken you see both files side by side, with the newer and the larger one marked. The one you replace goes to the Recycle Bin.

<img src="docs/dialogs.png" alt="The delete question, a file that could not be deleted, and the copy progress card" width="100%">

- Copies show their speed and time left, and you can **pause** them.
- If something can't be deleted, Abur names the program that keeps it open.
- Windows deletes files for good when they don't fit in the Recycle Bin. Abur checks first and **asks before anything is lost**.

### The Recycle Bin

<img src="docs/choose.jpg" alt="The Recycle Bin, and Abur's window choosing a picture for another program" width="100%">

The Recycle Bin opens in the same window: from its icon on the desktop, the sidebar, or search. It lists what you deleted on every drive, newest first,
with where each file came from. **Restore** puts it back, even if the folder is gone, and asks when the name is taken. You can also
drag a file straight to another folder, delete it forever, or empty the whole bin. Abur borrows the desktop icon only while it runs; when you quit,
it opens the Windows one again.

### The Task Manager

Right-click an empty part of the dock and pick **Task Manager**. It lists every program with its CPU, GPU, I/O and
memory, apps with a window first, finds one as you type, marks the ones that stopped responding, and ends them. Right-click one for efficiency
mode, its file location or its properties. The Startup page turns off programs that start with Windows (the ones from
the Store stay in Windows Settings). It runs on its own, so it still works if the dock hangs. The one from Windows is one click away, and <kbd>Ctrl</kbd>+<kbd>Shift</kbd>+<kbd>Esc</kbd> still opens it.

Click a tile at the top to open its page:

<img src="docs/tasks.jpg" alt="The CPU page with a graph for each core, and the RAM page with every stick in its slot" width="100%">

- **CPU**: every core with its own graph, speed and threads, then cache, socket, motherboard and BIOS.
- **GPU** and **VRAM**: memory, each engine (3D, video, copy), clocks, temperature, fan and driver. NVIDIA cards also show watts, CUDA cores and the PCI Express link.
- **RAM**: every stick in its slot, with size, speed, voltage, maker and part number, empty slots too, and what the memory holds right now.
- **Disk**: every disk by itself, with its drives and free space, active time, read and write speed, response time and temperature where the disk reports it.
- **Network**: every adapter, with what it receives and sends.

CPU temperature is missing on purpose: Windows gives it only to drivers, and Abur installs none.

### The top panel

<img src="docs/panel.jpg" alt="The Music and PC tabs of the top panel" width="100%">

- **Music** controls whatever is playing and follows the lyrics line by line.
- **PC** shows CPU, GPU, RAM and VRAM, switches to the high performance power plan, and clears temporary files older than two days.
- **Create** downloads a video or just its audio from a link (needs [yt-dlp](https://github.com/yt-dlp/yt-dlp)) and takes screenshots.
- **Settings** has the widgets, your city, the dock, how dark the glass is, updates, and **Start with Windows**.

<img src="docs/settings.jpg" alt="The Settings tab, the card that announces a new version, and the calendar above the dock" width="100%">

## How light is it?

| | |
|---|---|
| Program size | 1.6 MB, one file |
| Memory: dock, panel, widgets, Start, Alt+Tab | about 22 MB |
| Memory: one file window | about 27 MB, only while it is open |
| Memory: the Task Manager | about 25 MB, up to 46 MB on the GPU page |
| CPU when idle | about 0.2% of one core |
| CPU with the Task Manager open | about 1% of one core |
| Scrolling a folder with 264 videos | 4.2 ms per frame |

<sub>Private memory, measured on one PC with the release build on 2 January 2027. Yours will differ a little.</sub>

There is no browser engine or UI framework inside. Abur draws with Direct2D and lets Windows do the
blur and the animations.

## Try it

You need Windows 11 (64-bit).

**[Download Abur.exe](https://github.com/DragosDAS/windows27/releases/latest)**, put it in a folder of its own and open it.
From then on it updates itself when you say so (version 0.2.0 and older can't yet: download the new one by hand once).

Or build it yourself, with [Rust](https://rustup.rs) and the Visual Studio C++ build tools:

```powershell
git clone https://github.com/DragosDAS/windows27
cd windows27
cargo build --release
.\target\release\abur.exe
```

Right-click an empty part of the dock for widgets, **Start with Windows**, **Settings** and **Quit Abur**.

- Nothing in Windows is replaced for good. While Abur runs, the Windows taskbar is set to hide itself. It comes back when you quit, and a tiny helper process brings it back even if Abur crashes.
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
- **new versions**, by asking GitHub twice a day which one is the latest. It downloads only after you click **Update**, checks the file before using it, and you can turn the asking off in the settings;
- **weather**, by sending the city you typed, then its coordinates, to [open-meteo.com](https://open-meteo.com);
- **downloads** you start yourself, through yt-dlp.

## How it evolved

Every stage is a commit, so you can [follow it from the start](https://github.com/DragosDAS/windows27/commits/main).

1. **The desktop**: dock, top panel, widgets, tray, sound, Start menu and Alt+Tab.
2. **The file window**, with its own glass right-click menus.
3. **Everything in English**, plus smoother scrolling and lower memory use.
4. **Icons or a list for every folder at once**, and the first release.
5. **Several monitors**, Abur's own copy and delete windows, and the first contributions: a calendar, a settings page and important fixes, from [MrTuNNe](https://github.com/MrTuNNe).
6. **A Recycle Bin and a Task Manager of its own**, with a page for every part of the PC.
7. **Servers, cloud folders and choosing files for other programs**, also from MrTuNNe, much lower CPU use, and updates with one click.

## Good to know

This is a young personal project, built for one PC and shared as it grows.

- Some windows are still the Windows ones, such as file Properties and the administrator prompt.
- There is no installer: it is one file you can delete when you no longer want it. After an update, the old version stays next to it as `Abur.old` for a few minutes, in case the new one doesn't start.
- Folders opened by other programs still start Windows Explorer behind the scenes, so they take about half a second longer. You can turn this off in the settings.
- The comments in the code are in Romanian.

<sub>The pictures use made-up music, files, PC parts and numbers. The pictures of widgets, panels, monitors, the Recycle Bin and the Task Manager are Abur's own drawing placed over a sample background.</sub>
