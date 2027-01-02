<div align="center">

# windows27

**A better UI & UX for Windows 11, in a 2.6 MB program.**

The app inside is called **Abur** (Romanian for *steam*): a glass dock, Start menu, Alt+Tab,
widgets and file window, written in Rust and made to use as little of your PC as possible.

<img src="docs/desktop.jpg" alt="Clock, PC stats and music widgets above the Abur dock" width="100%">

</div>

## What's inside

| | |
|---|---|
| **Dock** | Replaces the taskbar while Abur runs. Drag icons to reorder them and pin apps. Rest the mouse on an icon to see its windows live, then pick one or close it from there. Unread counts from apps like Discord show on their icons, and an icon turns amber when its app wants your attention. It hides behind maximized and full-screen apps and comes back when you reach for it, or stays visible if you prefer. Put it on any edge of the screen, in any size. Click the clock for a small calendar. |
| **Several monitors** | Every monitor gets its own dock and top panel. Plug one in or take it out and Abur follows. |
| **Start menu** | All your apps, the pinned ones, your folders, your Windows account picture and the power buttons in one view. Just start typing to search apps and files, or type a calculation like `150 + 20%`. |
| **Alt+Tab** | Live previews of your windows, in the order you last used them. |
| **File window** | Tabs that are still there next time, a big preview with <kbd>Space</kbd>, clickable path, search, icons or a list (the same in every folder, or chosen one by one), video lengths on thumbnails, a details panel, undo, and its own windows for copying, replacing and deleting. |
| **Top panel** | Hidden until you touch the top of the screen: music with synced lyrics, PC stats and tools for creators. |
| **Widgets** | Clock and weather, PC stats, music. Click the weather for the next hours and the week ahead. Move them anywhere on the desktop, or hide them. |
| **Desktop menu** | Right-click the desktop or an icon on it and you get the same glass menu as in the file window, with what your other programs add to it. Hold <kbd>Shift</kbd> for the Windows one. |
| **Clipboard history** | <kbd>Win</kbd>+<kbd>V</kbd> shows the last 50 texts, pictures and files you copied, right where you type. Search them, pin the ones you need often, and press <kbd>Enter</kbd> to paste. |
| **Screenshots** | <kbd>Win</kbd>+<kbd>Shift</kbd>+<kbd>S</kbd> or <kbd>Print Screen</kbd>: pick an area or click a window, draw on it, hide what others shouldn't see, then copy or save. QR codes on the screen are found by themselves: one click opens the link or copies the text. |
| **Calculator** | Standard, scientific and programmer modes, units and currencies, and dates. Type a whole line like `250 + 20%` and see the answer as you go. |
| **Sound and tray** | Volume, output devices and tray icons open in the same glass, not in the Windows flyouts. |
| **Settings** | A window of its own for all of it: where the dock sits, how big it is, previews, shortcuts, colors and much more. The screen (resolution, scale, refresh rate) and the desktop background are there too. |
| **Updates** | Abur tells you when a new version is out and installs it with one click. |

### The dock

<img src="docs/dock.jpg" alt="Live previews above the dock, and the dock on the left edge with the weather open" width="100%">

**See before you click.** Rest the mouse on an icon and every window of that app shows up live. Click one to bring it forward, or close it from there.

<img src="docs/badges.jpg" alt="The dock with a red 3 on the Discord icon" width="100%">

**Unread at a glance.** When an app puts a number on its taskbar button, like Discord does for new messages, you see it on its icon here, even with the app closed to the tray. Top corner, bottom corner or off in the settings.

**Any edge, any size.** The dock can sit at the bottom, at the top, on the left or on the right, and Start, the calendar and the other panels open next to it.

**Or the whole edge.** Turn on **Full-size dock** in the settings and it runs from one end of the screen to the other, like the Windows taskbar, and maximized windows stop at it.

<img src="docs/wide.jpg" alt="The full-size dock, from one end of the screen to the other" width="100%">

**Drop files on it.** Drag a file to the edge of the screen and the dock comes out. Drop it on an icon to open it with that app, or hold it there
a moment and the app's window comes to the front, so you can drop it exactly where you want.

### On every monitor

<img src="docs/monitors.jpg" alt="Two monitors, each with its own dock; the top panel is open on the left one" width="100%">

Start, search, sound and the top panel open on the monitor you are using. A minimized window goes to the dock of the monitor it was on.

### The file window

<img src="docs/files.jpg" alt="The file window showing a folder with photos and videos" width="100%">

It opens from the dock, the Start menu or <kbd>Win</kbd>+<kbd>E</kbd>. Deleting goes to the Recycle Bin,
<kbd>Ctrl</kbd>+<kbd>Z</kbd> takes back the last change, and you can drag files to and from other programs.
The right-click menu is drawn by Abur too, and still lists the options your own programs add.

- **Rename several at once**: select them, press <kbd>F2</kbd> and type one name. Each gets its own number and keeps its extension, and one <kbd>Ctrl</kbd>+<kbd>Z</kbd> takes it all back.
- **Folder sizes**: select a folder and the details panel adds up everything inside.
- **Paste a picture** you copied, and it becomes a PNG file in the folder.
- **Servers and cloud folders**: type an address such as `\\server` to see what it shares. OneDrive, Google Drive and other cloud folders sit in the sidebar, and a small mark shows which files are only online.
- **Folders opened by other programs**, like "Show in folder" in a browser, open here too.
- **Choosing files for other programs**: when one asks you to open or save a file, you get this window instead of the old Windows one. If anything goes wrong, the Windows one comes back.

You can turn each of the last two off on the **Files** page of the settings.

<img src="docs/menu.jpg" alt="The glass right-click menu over a video file" width="70%">

### Previews with Space

<img src="docs/peek.jpg" alt="A picture opened big with Space over the file window" width="100%">

Press <kbd>Space</kbd> on a file and it opens big, right there: pictures, videos, music, text and PDF pages. The arrow keys move on to the next file, and <kbd>Space</kbd> or <kbd>Esc</kbd> closes it.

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

### The desktop menu and what you copied

<img src="docs/desk.jpg" alt="The glass menu of the desktop, and the clipboard history with a text, a link, a picture and two files" width="100%">

**Right-click the desktop** and the menu is the same glass as everywhere else. What your other programs add to it is there too, and a right-click on an icon works the same way.

**<kbd>Win</kbd>+<kbd>V</kbd> shows what you copied**, next to where you type: the last 50 texts, links, pictures and files. Type to search them, press <kbd>Enter</kbd> to paste, and pin the ones you need every day.

### Screenshots

Press <kbd>Win</kbd>+<kbd>Shift</kbd>+<kbd>S</kbd> or <kbd>Print Screen</kbd>, then drag over an area or click a window. Draw on it with a pen, a marker, an arrow or a box.
The crossed-out eye hides what others shouldn't see: it puts a fog there that borrows only the color of its edge, so nobody can work out what was under it.

<img src="docs/shot.png" alt="A screenshot with a marked line, an arrow and a hidden door code, and the tools below it" width="80%">

QR codes on the screen get a frame by themselves. Click one to see what it says; a link opens only when you click **Open link**.

<img src="docs/qr.png" alt="A QR code found on the screen, with its link and the buttons Open link and Copy" width="100%">

### The Task Manager

Press <kbd>Ctrl</kbd>+<kbd>Shift</kbd>+<kbd>Esc</kbd>, or right-click an empty part of the dock and pick **Task Manager**. It lists every program with its CPU, GPU, I/O and
memory, apps with a window first, finds one as you type, marks the ones that stopped responding, and ends them. Right-click one for efficiency
mode, its file location or its properties. The Startup page turns off programs that start with Windows (the ones from
the Store stay in Windows Settings). It runs on its own, so it still works if the dock hangs. The one from Windows is one click away.

Click a tile at the top to open its page:

<img src="docs/tasks.jpg" alt="The CPU page with a graph for each core, and the RAM page with every stick in its slot" width="100%">

- **CPU**: every core with its own graph, speed and threads, then cache, socket, motherboard and BIOS.
- **GPU** and **VRAM**: memory, each engine (3D, video, copy), clocks, temperature, fan and driver. NVIDIA cards also show watts, CUDA cores and the PCI Express link.
- **RAM**: every stick in its slot, with size, speed, voltage, maker and part number, empty slots too, and what the memory holds right now.
- **Disk**: every disk by itself, with its drives and free space, active time, read and write speed, response time and temperature where the disk reports it.
- **Network**: every adapter, with what it receives and sends.

CPU temperature is missing on purpose: Windows gives it only to drivers, and Abur installs none.

### The calculator

<img src="docs/calculator.jpg" alt="Three calculators: standard with its history, programmer with the bits, and a unit converter" width="100%">

It opens with the calculator key, from Start, from search or from the dock, in place of the Windows one.

- **Write the whole line**: `(20 - 4) / 2 + 2^10`, with the answer already there before you press <kbd>Enter</kbd>.
- **History** stays next to it when the window is wide enough. Click a line to go on from there.
- **Programmer**: the same number in four bases, and its bits, which you can click.
- **Convert**: length, weight, temperature and more, and currencies at the day's rate.
- **Dates**: how long between two days, or which day it will be.

Prefer the Windows one? Turn **Use Abur's calculator** off on the **Start and search** page of the settings.

### The top panel

<img src="docs/panel.jpg" alt="The Music and PC tabs of the top panel" width="100%">

- **Music** controls whatever is playing and follows the lyrics line by line.
- **PC** shows CPU, GPU, RAM and VRAM, switches to the high performance power plan, and clears temporary files older than two days.
- **Create** downloads a video or just its audio from a link (needs [yt-dlp](https://github.com/yt-dlp/yt-dlp)) and takes screenshots.

### The settings

<img src="docs/settings.jpg" alt="The settings window on its Dock page and on its Icons and previews page" width="100%">

Right-click the dock and pick **Abur settings**, use the button in the Start menu or in the top panel, or just open `Abur.exe` again while it runs.
Everything changes as you move it, with no restart and no Save button. Type in **Find a setting** when you don't know where to look.

- **Dock**: bottom, top, left or right, at the start, middle or end of that edge, on every monitor or only the main one. Its size, spacing, distance from the edge and corners, and when it hides.
- **Icons and previews**: names, the mark under open apps, what a middle click does, live previews with their size and delay, and which buttons stay in the dock.
- **Start and search**: the Windows key, the search shortcut, what it looks through and which search engine it uses.
- **Desktop**: which widgets you see, how big they are, a lock so they don't move by mistake, and whether the right-click menu is Abur's or the Windows one.
- **Clock and weather**: 24 or 12 hours, the first day of the week, your city, Celsius or Fahrenheit.
- **Hidden panel**: on or off, how long you wait for it and the tab it opens on.
- **Keyboard**: Alt+Tab and every shortcut Abur takes over. Turn one off and the Windows one is back.
- **Sound**: the volume of each app that plays something, who shows the volume keys, and how much each step changes.
- **Files**: what opens in Abur instead of File Explorer, and how the file window looks.
- **Look**: accent color, blur, darkness of the glass, and faster or no animations.
- **Installed apps**: every program on the PC with its size, by name, size or date, and a button to uninstall it. Uninstall in the Start menu brings you straight to that app.
- **Windows Debloat**: stop the search index, the diagnostic data service, ads and suggestions, and remove the apps that came with Windows. Nothing changes until you click, and every switch can go back.
- **General**: updates, **Start with Windows**, and a reset for everything. Each page has its own reset too.

<img src="docs/apps.png" alt="The Installed apps page, with made-up programs sorted by size" width="70%">

<img src="docs/debloat.jpg" alt="The Windows Debloat page, with switches for background work, privacy and ads" width="70%">

## How light is it?

| | |
|---|---|
| Program size | 2.6 MB, one file |
| Memory: dock, panel, widgets, Start, Alt+Tab | about 27 MB |
| Memory: the settings window | about 15 MB, only while it is open |
| Memory: one file window | about 28 MB, only while it is open |
| Memory: the same window playing a video in the preview | about 125 MB, given back when you close the preview |
| Memory: the Task Manager | about 25 MB, up to 46 MB on the GPU page |
| CPU when idle | about 0.15% of one core |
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

Right-click an empty part of the dock for **Abur settings**, the Task Manager, the widgets and **Quit Abur**.

- Nothing in Windows is replaced for good. While Abur runs, the Windows taskbar is set to hide itself. It comes back when you quit, and a tiny helper process brings it back even if Abur crashes.
- For the glass look, turn on **Settings › Personalization › Colors › Transparency effects**.
- Abur listens for a few keys (below) and is not signed, so Microsoft Defender may mistake it for malware and quarantine it. All the code is here if you want to check it first.

## Shortcuts

| Anywhere | |
|---|---|
| <kbd>Win</kbd> | Start menu |
| <kbd>Alt</kbd>+<kbd>Tab</kbd> | Switch windows, <kbd>Del</kbd> closes the selected one |
| <kbd>Win</kbd>+<kbd>E</kbd> | File window |
| <kbd>Win</kbd>+<kbd>V</kbd> | Clipboard history: <kbd>Enter</kbd> pastes, <kbd>Shift</kbd>+<kbd>Enter</kbd> pastes only the text, <kbd>Del</kbd> forgets it |
| <kbd>Win</kbd>+<kbd>Shift</kbd>+<kbd>S</kbd>, <kbd>Print Screen</kbd> | Screenshot: <kbd>Enter</kbd> copies, <kbd>Ctrl</kbd>+<kbd>S</kbd> saves, <kbd>Ctrl</kbd>+<kbd>Z</kbd> takes back the last drawing |
| <kbd>Win</kbd>+<kbd>1</kbd> … <kbd>9</kbd> | The app in that place in the dock, with <kbd>Shift</kbd> a new window of it |
| <kbd>Ctrl</kbd>+<kbd>Shift</kbd>+<kbd>Esc</kbd> | Task Manager |

| In the file window | |
|---|---|
| <kbd>Ctrl</kbd>+<kbd>T</kbd> / <kbd>Ctrl</kbd>+<kbd>W</kbd> | New tab / close tab |
| <kbd>Ctrl</kbd>+<kbd>Shift</kbd>+<kbd>T</kbd> | Reopen the tab you closed |
| <kbd>Space</kbd> | Preview |
| <kbd>Ctrl</kbd>+<kbd>PgUp</kbd> / <kbd>Ctrl</kbd>+<kbd>PgDn</kbd> | Previous / next tab |
| <kbd>Ctrl</kbd>+<kbd>F</kbd> / <kbd>Ctrl</kbd>+<kbd>L</kbd> | Search / type a path |
| <kbd>Ctrl</kbd>+<kbd>1</kbd> / <kbd>Ctrl</kbd>+<kbd>2</kbd> | Icons / list |
| <kbd>Ctrl</kbd>+<kbd>Shift</kbd>+<kbd>N</kbd> | New folder |
| <kbd>Ctrl</kbd>+<kbd>Shift</kbd>+<kbd>C</kbd> | Copy path |
| <kbd>F2</kbd> / <kbd>Del</kbd> / <kbd>Ctrl</kbd>+<kbd>Z</kbd> | Rename (one or several) / delete / undo |

## Your data stays with you

No account, no tracking, no ads. Settings, your last calculations and the unread badges are saved in small files next to the program.
What you copy stays in memory and is gone when you quit; only what you pin is saved, encrypted for your Windows account. What password managers
mark as private is never kept. Abur goes online only for:

- **lyrics**, by sending the song's title, artist and length to [lrclib.net](https://lrclib.net);
- **new versions**, by asking GitHub twice a day which one is the latest. It downloads only after you click **Update**, checks the file before using it, and you can turn the asking off in the settings;
- **weather**, by sending the city you typed, then its coordinates, to [open-meteo.com](https://open-meteo.com);
- **currency rates**, from [frankfurter.dev](https://frankfurter.dev), when you convert money. Nothing about you or the amount is sent, and you can turn it off in the settings;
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
8. **Live window previews in the dock**, files dragged onto it, previews with Space, the weather ahead, and a smarter search.
9. **A settings window**, with the dock on any edge of the screen.
10. **Screenshots, clipboard history, a desktop menu and a full-size dock**, with pages for the screen, sound, installed apps and Windows Debloat, all from MrTuNNe; plus a calculator and unread badges in the dock.

## Good to know

This is a young personal project, built for one PC and shared as it grows.

- Some windows are still the Windows ones, such as file Properties and the administrator prompt.
- There is no installer: it is one file you can delete when you no longer want it. After an update, the old version stays next to it as `Abur.old` for a few minutes, in case the new one doesn't start.
- Folders opened by other programs still start Windows Explorer behind the scenes, so they take about half a second longer. You can turn this off in the settings.
- The comments in the code are in Romanian.

<sub>The pictures use made-up music, files, PC parts and numbers. The pictures of widgets, panels, menus, monitors, settings, the clipboard history, the Recycle Bin and the Task Manager are Abur's own drawing placed over a sample background.</sub>
