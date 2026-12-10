<div align="center">

# usbDctl — USB Digital Control

**One small Windows app that drives the digital screens of DeepCool and Thermalright cases and coolers, and puts the same stats on your desktop as an overlay.**

No vendor software, no admin rights for the basics, no background bloat.

🎮 **And it shows your in-game FPS on these screens, which the vendor apps can't do.**

[![Release](https://img.shields.io/github/v/release/danwlew/usbDctl?label=download&color=2ea043)](https://github.com/danwlew/usbDctl/releases/latest)
![Windows 10/11](https://img.shields.io/badge/Windows-10%20%7C%2011-0078D6?logo=windows)
![Rust](https://img.shields.io/badge/made%20with-Rust-dea584?logo=rust)
[![License: MIT](https://img.shields.io/badge/license-MIT-blue.svg)](LICENSE)

[English](README.md) · [Polski](README.pl.md)

<img src="docs/img/preset-gauges.png" alt="Gauges preset on a 9.16-inch Thermalright Trofeo Vision panel" width="100%">

</div>

---

## Why

The vendor tools for these screens are heavy, closed, and each one wants the screen for itself. **usbDctl replaces them with one app:**

- 🖥️ **Two kinds of screens at once.** It drives a Thermalright LCD panel and a DeepCool segment display side by side. Sensors are read once and shared.
- 🎨 **A real layout editor** for the LCD: tiles, gauges, graphs, clocks, images and GIFs, with snapping, alignment and undo.
- 🎮 **Game FPS on hardware that never had it.** FPS, 1% low, frame time and GPU Busy from PresentMon, on the Thermalright panel, the overlay and even the DeepCool segment display. Neither TRCC nor DeepCool's app shows frame rate at all.
- 🪟 **Desktop overlay (OSD).** Any page can float over your games, click-through, toggled with a hotkey.
- 🔌 **Plug and play.** If a screen is missing, usbDctl skips it and picks it up when you plug it in.
- 🪶 **Light.** Native Rust, a few MB, sits in the tray. Most readings come straight from Windows, like Task Manager.

## Supported screens

| Screen | USB ID | Windows driver | Replaces |
|---|---|---|---|
| **Thermalright Trofeo Vision 6.86"** · 1280×480 | `0416:5302` (HID) | built in | TRCC |
| **Thermalright Trofeo Vision 9.16"** · 1920×462 | `0416:5408` / `0416:5409` (bulk) | WinUSB via [Zadig](https://zadig.akeo.ie/) | TRCC |
| **DeepCool CH270 / CH170 / CH690 DIGITAL** | `3633:0016` / `0013` / `001b` (HID) | built in | DeepCool DIGITAL |

### Beta functionalities

These screens are supported **from public protocol documentation** and have not been tested on real hardware yet. The app marks them *beta*. If you own one, please [open an issue](https://github.com/danwlew/usbDctl/issues) and say whether it works.

| Screen | USB ID | Notes |
|---|---|---|
| **DeepCool AK400 / AK500 / AK500S / AK620 DIGITAL** (+ SE) | `3633:0001`–`0004` | one 3-digit value with °C/°F or % symbol, usage bar, alarm |
| **DeepCool AG400 / AG620 DIGITAL** | `3633:0008` | 2 digits |
| **DeepCool LS520 SE / LS720 SE DIGITAL** | `3633:0006` | temperature or power |
| **DeepCool CH360 / CH560 / CH650 DIGITAL, MORPHEUS** | `3633:0015` / `0005` / `0007` | CPU and GPU at once |
| **DeepCool LD240 / LD360, AK400 / AK500 / AK620 DIGITAL PRO** | `3633:000A` / `0010`–`0012` | W, °C, %, MHz; the display cycles them itself |
| **DeepCool LQ240 / LQ360, ASSASSIN IV VC VISION, AK400 / AK500 / AK620 G2 and AK700 DIGITAL NYX** | `3633:000D` / `000F` / `001F` / `0029`–`002C` | as above |
| **DeepCool LP240 / LP360** | `3633:000C` | 14×14 dot matrix, two values |
| **DeepCool CH510 MESH DIGITAL** | `34D3:1100` | usage bar and temperature |
| **Thermalright LCDs on 0416:5302** other than the 6.86" (Frozen Warframe SE, Assassin Spirit 120 Vision, ...) | `0416:5302` | resolution and pixel format from the panel's model byte |
| **Thermalright "ChiZhu" LCDs**: Grand Vision 360, Mjolnir / Hyper / Peerless Vision 360, Wonder Vision Pro, Frozen Warframe Pro, Phantom Spirit 120 Vision EVO, Levita Vision, AI HydroNous R1 | `87AD:70DB` (bulk) | WinUSB via Zadig |
| **Thermalright F5 LCDs**: Elite Vision 360, Frozen Warframe 360 Pro, LC1/LC2/LC3/LC5 | `0416:5406`, `0418:5303`, `0418:5304` (bulk) | WinUSB via Zadig, 320×240 / 320×320 |

The game step works on the beta DeepCool displays too: the single-number displays show your FPS (with the % symbol), and the others show the game fields you choose.

Not yet: Thermalright LED "DIGITAL" coolers (`0416:8001`, e.g. Peerless Assassin / Phantom Spirit 120 DIGITAL) and Thermalright screens that work as USB storage (`87CD:70DB`, `0402:3922`).

> [!IMPORTANT]
> Close **TRCC**, **`USBLCDNEW.exe`** and the **DeepCool** app first. Two programs fighting over one screen won't end well.

## Screenshots

<table>
<tr>
<td width="50%"><img src="docs/img/preset-task-manager.png" alt="Task Manager preset"><br><sub><b>Task Manager</b>: CPU threads (P-cores and E-cores), memory, disks, network, GPU</sub></td>
<td width="50%"><img src="docs/img/preset-gaming.png" alt="Gaming preset"><br><sub><b>Gaming</b>: FPS, 1% low, frame time graph, CPU and GPU</sub></td>
</tr>
<tr>
<td colspan="2"><img src="docs/img/preset-instruments.png" alt="Instruments preset"><br><sub><b>Instruments</b>: free-form gauges and an analog clock</sub></td>
</tr>
</table>

<table>
<tr>
<td width="50%"><img src="docs/img/app-trofeo.png" alt="The app: Thermalright panel tab"><br><sub>Panel editor with live preview</sub></td>
<td width="50%"><img src="docs/img/app-deepcool.png" alt="The app: DeepCool tab"><br><sub>DeepCool mode rotation and game fields</sub></td>
</tr>
</table>

## Getting started

1. Download **`usbdctl-setup-<version>.exe`** from [Releases](https://github.com/danwlew/usbDctl/releases/latest).
2. Run it. No admin rights needed. Pick **Install** (into `C:\usbdctl`, with a Start menu shortcut, an Apps list entry and optional autostart) or **Portable** (just files in a folder). An older install under `%LOCALAPPDATA%\Programs\usbdctl` moves to `C:\usbdctl` with its settings.
3. 9.16" panel only: install the **WinUSB** driver with [Zadig](https://zadig.akeo.ie/) (*Options → List All Devices → USBDISPLAY*).
4. Optional, for CPU temperature and power, fan speeds and any other sensor: point the app at [LibreHardwareMonitor](https://github.com/LibreHardwareMonitor/LibreHardwareMonitor). One click sets up its web server and an elevated autostart.

> [!NOTE]
> The files are not code-signed. If SmartScreen complains: *More info → Run anyway*.

Coming from the older **trofeo** or **deepctl** apps? The installer finds them, carries your settings over, and offers to uninstall them.

## Features

### Thermalright LCD panel

- **Live preview editor.** Click to select, drag to move, drag the corner to resize, Delete to remove.
- **Tiles:** CPU (with per-thread bars, P-/E-core aware), GPU (dedicated/shared memory), memory, disks, network, frequency, clock, hostname/uptime, FPS, and any LHM sensor.
- **Free elements:** circular and bar gauges, graphs, analog and digital clocks, text, rectangles (gradients, frosted glass), images and animated GIFs. Any reading, any installed font.
- **Editing like a design tool:** multi-select, align and distribute, snapping guides, symmetry, grid, undo/redo, copy/paste, nudging.
- **Pages** with their own grid, background and display time, rotated in turn. A page can go to the panel, the overlay, or both.
- **Presets** with thumbnails. Import from JSON, including Thermal-Engine themes. Export your own.
- **Skins:** Modern, Classic, Light, Midnight, Neon, Retro, Brass, Antique, and new: **Pip-Boy** (green phosphor terminal with scanlines), **Vegas** (marquee bulbs and gold), **Material Design**, **Windows 2000** and **KDE Plasma**. Smooth animation up to the panel's limit (~12 fps on the 9.16").

| | |
|---|---|
| ![Pip-Boy](docs/img/skin-pipboy.png) | ![Vegas](docs/img/skin-vegas.png) |
| ![Material Design](docs/img/skin-material.png) | ![Windows 2000](docs/img/skin-win2000.png) |
| ![KDE Plasma](docs/img/skin-plasma.png) | |

**Your own skins.** Next to the skin list there are **Export…**, **Import…** and **Folder** buttons:
- *Export* writes the selected skin to a TOML file with every setting (colours, font, textures, bezel, bulbs, phosphor, ...). Edit it in any text editor and change `name`.
- *Import* checks the file, copies it into the `skins` folder next to the program and selects it. Your skins are marked ★ in the list. Share the `.toml` file with others the same way.
- Only the fields you want to change are needed. The rest comes from `based_on`:

```toml
name = "Amber Terminal"
based_on = "pipboy"
phosphor = "#ffb000"
```

From the command line: `usbdctl skin list`, `usbdctl skin export my.toml --skin vegas`, `usbdctl skin import my.toml --select`.


### DeepCool segment display

The DeepCool screen shows numbers in fixed modes. usbDctl rotates through them on your schedule.

> [!TIP]
> **FPS on a DeepCool display.** The display has no FPS mode; the DeepCool app only shows CPU and GPU. usbDctl borrows the display's PSU section and puts your game's FPS, 1% low, frame time and GPU Busy there, while the game runs.

| Mode | Shows |
|---|---|
| `cpu` | CPU temperature, power, load, clock |
| `cpu_fan` | CPU temperature, power, load, fan speed |
| `gpu` | GPU temperature, power, load, clock |
| `fps` | **game stats in the PSU section**: you pick what each field shows |
| `test` | all segments |

- **Smart rotation.** Any order, any duration. Steps can depend on load, e.g. show the GPU only above 20% GPU usage, and go straight back to the CPU when it drops.
- **Game step.** Shown only while a game runs. Each of the four PSU fields (°C, W, %, RPM — top to bottom, as on the display) can show FPS, 1% low, frame time, GPU Busy (ms or % of frame time), the current time or nothing. A field set to the current time shows it as HHMM (21:34 → 2134) on every step, not only in games: a clock in the PSU row.
- **Preview** of the next minute of rotation, from live or simulated load, and the exact values the display gets right now.
- Choose the CPU fan sensor, °C or °F, and the refresh rate.

### Desktop overlay (OSD)

A transparent, always-on-top window that shows any page over your desktop or games. It can be click-through, is toggled by a global hotkey, and keeps running while the settings window sits in the tray.

### Readings

| Source | What | Needs |
|---|---|---|
| **Windows** (like Task Manager) | load, threads, memory, disks, network, GPU load/temp/clock/memory | nothing |
| **[LibreHardwareMonitor](https://github.com/LibreHardwareMonitor/LibreHardwareMonitor)** | CPU temp and power, GPU power, fans, any sensor | LHM running (set up in one click) |
| **[PresentMon](https://github.com/GameTechDev/PresentMon)** | FPS, 1% low, frame time | PresentMon (installed, or next to the app) |
| **Administrator helper** | CPU temp and power via [PawnIO](https://pawnio.eu/) without LHM, and GPU Busy in games | one UAC prompt to set up |

**Multiple GPUs and sensor choice.** By default the screens show the graphics card with the most dedicated memory (a discrete card before an integrated GPU). You can pick another GPU, or pick which LibreHardwareMonitor sensor gives CPU/GPU temperature, power and clock (*Graphics card and sensors* in the app, `[sensors]` in `config.toml`). A DeepCool `gpu` step can name its own GPU, so several steps make a multi-GPU sequence. If the driver gives Windows no GPU temperature, it is taken from LibreHardwareMonitor.

The helper (`usbdctl-sensors.exe`) runs elevated through a Task Scheduler task and answers only on `127.0.0.1`. It supports Intel and AMD Ryzen 1000–9000 CPUs.

## Configuration

Everything is set in the app. Behind the scenes it's a plain **`config.toml`** next to the program, reloaded automatically when you edit it by hand:

```toml
[deepcool]
enabled = true
interval_ms = 1000

[deepcool.game]           # PSU fields in the fps step
power = "fps"             # none | fps | low1 | frametime | gpu_busy | gpu_busy_pct
temp = "low1"
usage = "gpu_busy"
fan = "frametime"

[[deepcool.step]]
mode = "cpu"
seconds = 10

[[deepcool.step]]
mode = "gpu"
seconds = 10
min_usage = 20            # only while the GPU is busy
gpu = "RTX"               # optional: part of the GPU name (multi-GPU sequence)

[[deepcool.step]]
mode = "fps"              # only while a game runs
seconds = 10
```

## Command line

`usbdctl.exe` is the console version, handy for scripting and debugging:

```
usbdctl run                     # drive all screens from config.toml, no window
usbdctl list                    # detected panels and DeepCool displays
usbdctl deepcool [mode] -s 10   # DeepCool readings, or show one mode
usbdctl preview out.png --demo  # render a panel page to PNG
usbdctl sensors [--lhm]         # readings / LHM sensor ids
usbdctl show image.gif          # an image or animation on the panel
usbdctl import theme.json       # import a page or Thermal-Engine theme
usbdctl bench                   # how many frames/s the panel takes
usbdctl migrate                 # settings from the old trofeo / deepctl
```

Only one process drives the screens at a time. `usbdctl run` waits while the app is open.

## Troubleshooting

| Symptom | Fix |
|---|---|
| DeepCool: *not plugged in* | Check the case's USB cable is on a USB 2.0 header. `usbdctl list` should see it. |
| DeepCool: *cannot open the DeepCool display* | The DeepCool app holds it. Close it, tray included. |
| 9.16" panel: *cannot open USB 0416:5408* | Install WinUSB with Zadig and close TRCC. |
| No CPU temperature or power | Run LibreHardwareMonitor, or enable the administrator helper with PawnIO. |
| No fan speeds | Only LHM reports them. Pick the sensor in the DeepCool tab. |
| GPU Busy stays empty | Enable the administrator helper; PresentMon tracks the GPU only when elevated. |

## Building

```powershell
cargo build --release                                  # the programs
powershell -ExecutionPolicy Bypass -File package.ps1   # dist\usbdctl-setup-<ver>.exe and a portable zip
```

Requires a recent stable Rust (edition 2024) on Windows.

## Credits

- **Thermalright protocol:** from [thermalright-trcc-linux](https://github.com/Lexonight1/thermalright-trcc-linux), cross-checked with [thermalright-lcd-control](https://github.com/rejeb/thermalright-lcd-control).
- **DeepCool protocol:** report layout after [deepcool-digital-linux](https://github.com/Nortank12/deepcool-digital-linux); the code is written from scratch.
- **PawnIO:** IntelMSR and AMDFamily17 modules from PawnIO.Modules (LGPL-2.1, see `assets/pawnio/COPYING`).
- Game stats by Intel's [PresentMon](https://github.com/GameTechDev/PresentMon). Sensors by [LibreHardwareMonitor](https://github.com/LibreHardwareMonitor/LibreHardwareMonitor).

usbDctl merges two earlier projects, **trofeo** (Thermalright) and **deepctl** (DeepCool); both histories live in this repository.

Not affiliated with Thermalright or DeepCool. Product names are trademarks of their owners.

## License

[MIT](LICENSE)
