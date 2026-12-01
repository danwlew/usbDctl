# deepctl

**English** | [Polski](README.pl.md)

Alternative software for the **DeepCool CH270 DIGITAL** case display (USB `3633:0016`) on Windows.
It also supports **CH170 DIGITAL** and **CH690 DIGITAL**, which use the same protocol.
The program is written in Rust and ships as a few standalone `.exe` files that need no .NET and no extra libraries.

> **The display itself needs no driver.** It is a standard USB HID device, so Windows handles it with its built-in
> driver as soon as the cable is plugged in. DeepCool software is not needed (close it, see [Troubleshooting](#troubleshooting)).

> **A sensor driver is required.** Windows exposes CPU temperature, CPU power and fan speeds
> only through a driver. There are two ways to get them (see [Sensors](#sensors)):
> - **LibreHardwareMonitor (LHM)** is recommended and gives all readings. Extract it into the program folder,
>   and the app sets it up and keeps it running in the background.
> - **Fallback mode** uses just the [PawnIO](https://pawnio.eu/) driver. It gives CPU temperature and power, but no fan speeds.

This project is not affiliated with DeepCool. "DeepCool" is a trademark of its owner.

## Contents

- [Features](#features)
- [Installation](#installation)
- [First run](#first-run)
- [The app](#the-app-deepctl-appexe)
- [Sensors](#sensors)
- [Configuration](#configuration)
- [Command line](#command-line)
- [Program files](#program-files)
- [Troubleshooting](#troubleshooting)
- [How it works](#how-it-works)
- [Building](#building)
- [Limitations](#limitations)
- [License](#license)

## Features

- **Custom mode rotation**: any order of modes (CPU, CPU with fan, GPU, test) and a separate duration for each step.
- **Load-dependent steps**: a step can show only while CPU or GPU usage is above a threshold.
  For example, GPU shows only while you play, and the display returns to CPU as soon as the load drops.
- **Graphical configurator** with a cycle preview on a timeline, based on live readings or on simulated load.
- **System tray**: the window hides to the tray, and the tray can hold extra icons with CPU and GPU temperature in °C, each in a color you choose.
- **Start with Windows**, without administrator rights.
- **Choice of a specific fan sensor**: the pump, a motherboard fan or a graphics card fan.
- **Automatic LibreHardwareMonitor setup**: just drop LHM into the program folder.
- **Fallback mode without LHM**: CPU temperature and power through the PawnIO driver.
- **Live reload**: saved settings apply immediately, without a restart.
- **Resilience**: after a USB unplug or sleep, the program reconnects by itself.
- **English and Polish**, switchable on the fly.
- **Installer with a portable mode**, no administrator rights needed.

## Installation

Download one of these files from [Releases](https://github.com/danwlew/deepctl/releases):

- **`deepctl-setup-<version>.exe`**: an installer with two modes, chosen in its window:
  - **Install**: files go to `%LOCALAPPDATA%\Programs\deepctl` by default. The installer adds a Start menu shortcut
    and an entry in *Settings → Apps → Installed apps*, where you can uninstall the program.
    It can also add a desktop shortcut and start with Windows. Running the installer again updates the program and keeps your settings.
  - **Portable**: writes only the files into a folder you choose, for example a USB stick. It creates no shortcuts
    and registers nothing, so to remove the program you just delete the folder.
- **`deepctl-<version>-portable.zip`**: the same files to extract by hand.

The installer needs no administrator rights. The files are not code-signed, so on first run SmartScreen may show
"Windows protected your PC". Choose *More info → Run anyway*.

**Uninstalling** (from "Installed apps", or `uninstall.exe` in the program folder) closes the running program
and removes its files, shortcuts, autostart entry, the "Installed apps" entry and the background tasks (LHM and CPU reading).
Settings (`config.toml`, `gui.toml`) stay unless you tick the option to remove them. LibreHardwareMonitor files also stay.

**Upgrading from 0.5 (named "deepcool-ctl")**: the 0.6 installer detects the old version and asks you to uninstall it first.
A button in the window starts the old uninstaller. You can carry your settings over by copying `config.toml` and `gui.toml`.

### Unattended install (scripts)

```powershell
.\deepctl-setup-0.6.0.exe --silent --dir C:\Tools\deepctl --desktop --autostart --launch
```

| switch | meaning |
|---|---|
| `--silent` | no window; exit code 0 = success, 1 = error |
| `--dir <folder>` | target folder (default `%LOCALAPPDATA%\Programs\deepctl`) |
| `--portable` | files only, no shortcuts and nothing registered |
| `--desktop` | desktop shortcut |
| `--autostart` | start with Windows (hidden in the tray) |
| `--launch` | start the app after installing |
| `--uninstall` | uninstall (no window with `--silent`) |
| `--remove-settings` | when uninstalling, also remove `config.toml` and `gui.toml` |

## First run

1. **Close DeepCool Setup / DeepCool DIGITAL.** Two programs sending data to the same display overwrite each other.
2. Start **deepctl** from the Start menu, or run `deepctl-app.exe`.
3. The indicator in the top-right corner of the window should turn green ("Display connected"). If it stays orange, see [Troubleshooting](#troubleshooting).
4. Provide sensor readings: LHM or PawnIO. The bar at the top of the window tells you what is missing and has download buttons.
5. Set up the rotation and click **Save**.

## The app (`deepctl-app.exe`)

- **Rotation**: a list of steps. Each step has:
  - **Show**: CPU (temperature, power, usage, clock), CPU with fan (temperature, power, usage, fan speed), GPU (temperature, power, usage, clock), or the segment test;
  - **For**: the duration in seconds;
  - **When**: always, or "only when CPU/GPU usage ≥ X %". Such a step is skipped when the load is too low and cut short when the load drops.

  Steps can be moved, added and removed. **Save** applies changes right away, and **Undo changes** and **Defaults** restore earlier settings.
- **Cycle preview**: a colored timeline shows what will be on the display, and when. It uses live readings
  or sliders that simulate CPU and GPU load. Hovering over a segment shows its details.
- **Current readings**: the values being sent to the display, and their source.
- **Display status** in the top-right corner:
  - green: connected;
  - orange: waiting for the display;
  - red: display control stopped, with a "Start again" button.
- **Tray**: closing or minimizing hides the window, and display control keeps running. Clicking the icon or "Show window" brings the window back.
  "Quit" in the icon menu exits the app. Starting the exe again shows the running window instead of starting a second copy.
- **Temperatures in the tray**: two separate icons with CPU and GPU temperature in °C, each in a color you choose.
  Either one can be turned off. Windows hides new icons under the ^ arrow on the taskbar, so drag them onto the taskbar
  to keep them visible. Without a reading, an icon shows "--".
- **Autostart**: the "Start with Windows" checkbox adds an entry under `HKCU\Software\Microsoft\Windows\CurrentVersion\Run`
  (current user only). The app then starts hidden in the tray (`--tray`).
  If you move the exe, tick the checkbox again.
- **General settings**: display refresh rate, temperature unit, sensor source, LHM address, graphics card selection,
  fan selection, and the status of the background tasks (LHM, CPU reading through PawnIO), with buttons to turn them off.
- **Fan**: a list of all fan sensors from LHM (motherboard, pump, graphics card) with their current speeds.
  The selected sensor is used by the "CPU with fan" mode. "Automatic" takes the first fan whose name matches.
- **Language**: English or Polish. Switching updates the window, the tray menu and messages at once.

## Sensors

| source | what it gives |
|---|---|
| **LibreHardwareMonitor** (recommended) | everything: CPU temperature, power, usage and clock, fans, GPU data (NVIDIA, AMD, Intel) |
| **fallback with PawnIO** | CPU temperature and power (Intel, AMD Ryzen) through the PawnIO driver; CPU usage and clock from Windows; NVIDIA GPU through `nvidia-smi`. **No fan speeds** |
| fallback without PawnIO | only CPU usage and clock, plus NVIDIA GPU |

In *automatic* mode (the default) the app uses LHM while it runs, and switches to the fallback when it doesn't.
After LHM fails, the app tries it again every 30 s.

### LibreHardwareMonitor

Download `LibreHardwareMonitor.zip` from its [releases page](https://github.com/LibreHardwareMonitor/LibreHardwareMonitor/releases/latest)
and extract it into the program folder, either directly or in a subfolder such as `deepctl\LibreHardwareMonitor\`.
The next time you open the window, the app:

1. configures LHM in `LibreHardwareMonitor.config`:
   - web server on this computer only (`127.0.0.1`, port taken from `lhm_url`), no password;
   - start minimized to the tray, and closing hides it to the tray;
   - all other LHM settings stay as they were;
2. asks for administrator approval (UAC) once and creates a *"deepctl LibreHardwareMonitor"* task in Task Scheduler,
   which starts LHM with administrator rights at logon;
3. starts LHM right away. After that it starts LHM without asking whenever it is not running.

On first start, a recent LHM may ask to install the **PawnIO** driver. Accept it, because CPU readings need it.
If you decline the administrator prompt, the app stops asking on its own and leaves a "Set up and start LHM" button in the window.
"Stop LHM in background" in *General settings* removes the task.

You can also run LHM yourself: as administrator, with *Options → Remote Web Server → Run* enabled (port 8085).
In that case the app leaves it alone.

### Fallback mode with PawnIO (no LHM)

1. Install the [PawnIO](https://pawnio.eu/) driver. If you have run a recent LHM before, it may already be installed.
2. With the window open, the app detects PawnIO, asks for administrator approval once and creates the
   *"deepctl czujniki CPU"* task. The task starts `deepctl-sensors.exe` with administrator rights at logon.
   If LHM is in the folder, the app sets up LHM instead, and you can turn on fallback mode with the "Turn on CPU reading" button.
3. The helper reads the CPU package temperature and power, and serves them to the app on this computer only (`127.0.0.1:8086`).
   The sensor source shown in the window changes to "sysinfo + nvidia-smi + PawnIO".

Supported CPUs:

- **Intel**: package temperature (TjMax minus the sensor reading) and package power (RAPL energy counters);
- **AMD Ryzen 1000–9000** (families 17h–1Ah): Tctl temperature and package power (RAPL energy counters).
  On some older models (e.g. Ryzen 7 2700X) Tctl is deliberately 10–20 °C higher than the real temperature.

"Stop CPU reading in background" in *General settings* removes the task.

## Configuration

### `config.toml`: display settings

The file sits next to the exe. If it is missing, the program creates it with default values.
Changes saved by hand apply immediately, because the program reloads the file by itself.

| option | default | meaning |
|---|---|---|
| `interval_ms` | `1000` | display refresh interval, 200–10000 ms |
| `fahrenheit` | `false` | temperatures in °F instead of °C |
| `source` | `"auto"` | sensor source: `auto`, `lhm` (LHM only) or `fallback` (fallback only) |
| `lhm_url` | `"http://127.0.0.1:8085/data.json"` | address of the LHM web server |
| `gpu_match` | `""` | part of the graphics card name, when there are several; empty = dedicated card before integrated |
| `cpu_fan_match` | `"cpu"` | part of the fan name, used when no specific sensor is chosen |
| `cpu_fan_sensor` | `""` | ID of a specific fan sensor from LHM (list: `deepctl.exe sensors`); empty = use `cpu_fan_match` |
| `[[rotation]]` | CPU 10 s, GPU 10 s when ≥ 20 % | rotation steps, in order |

Each `[[rotation]]` step has:

| field | meaning |
|---|---|
| `mode` | `cpu`, `cpu_fan`, `gpu` or `test` |
| `seconds` | how long to show the step (default 10) |
| `min_usage` | optional: show the step only while CPU usage (GPU usage for `gpu`) is at or above this percentage |

Example:

```toml
interval_ms = 1000
source = "auto"

[[rotation]]
mode = "cpu"
seconds = 15

[[rotation]]
mode = "gpu"
seconds = 8
min_usage = 20    # GPU only under load (gaming, rendering)

[[rotation]]
mode = "cpu_fan"
seconds = 5
```

### `gui.toml`: app settings

The app writes this file as soon as you change a setting.

| option | default | meaning |
|---|---|---|
| `language` | `"pl"` | `pl` or `en` |
| `close_to_tray` | `true` | closing and minimizing hide the window to the tray |
| `tray_cpu` / `tray_gpu` | `show = true`, a color | tray temperature icon: `show` and `color = [r, g, b]` |
| `lhm_auto` | `true` | set up LHM or the fallback automatically; turns off when you decline the UAC prompt |

## Command line

`deepctl.exe` is the console version, for diagnostics and for running without a window.

| command | what it does |
|---|---|
| `deepctl.exe list` | looks for DeepCool displays (VID `3633`) |
| `deepctl.exe sensors` | shows current readings and their source; with LHM it also lists every fan with its ID for `cpu_fan_sensor` |
| `deepctl.exe show <mode> -s <seconds>` | shows one mode (`cpu`, `cpu_fan`, `gpu`, `test`) for the given time |
| `deepctl.exe run` | the display control loop with rotation, as in the app |
| `deepctl.exe run --dry-run` | prints packets instead of sending them to the display |
| `-c <file.toml>` | use another settings file (global switch) |

`deepctl-app.exe [--tray] [path\config.toml]`: `--tray` starts the app hidden in the tray. Autostart uses this.

`deepctl-bg.exe` is just the control loop, with no window and no icon. To start it at logon with Task Scheduler:

```powershell
schtasks /Create /TN deepctl /SC ONLOGON /RL LIMITED /TR "C:\Tools\deepctl\deepctl-bg.exe" /F
```

To stop it: `taskkill /IM deepctl-bg.exe`.

Only one copy can control the display at a time: the app, `deepctl-bg.exe` or `deepctl.exe run`. Any further copy reports that the display is busy.

## Program files

| file | purpose |
|---|---|
| `deepctl-app.exe` | **main app**: controls the display and has the settings window, tray and autostart |
| `deepctl.exe` | console version: commands, preview, diagnostics |
| `deepctl-bg.exe` | control loop only, no window |
| `deepctl-sensors.exe` | fallback helper: CPU temperature and power through PawnIO, started with administrator rights by a task |
| `uninstall.exe` | uninstaller (installed mode only, not in portable) |
| `config.toml` | display and rotation settings |
| `gui.toml` | app settings |
| `deepctl.log`, `deepctl-sensors.log` | logs; a file over 1 MB starts over |
| `deepctl.lock` | "one copy at a time" lock |

Task Scheduler tasks, created only with your UAC approval:

- *deepctl LibreHardwareMonitor*;
- *deepctl czujniki CPU*.

## Troubleshooting

| symptom | what to do |
|---|---|
| "Waiting for the display" / "DeepCool display not found" | check that the case USB cable is connected to a USB 2.0 header on the motherboard; `deepctl.exe list` should show the display |
| "cannot open the display" | another program holds the display, usually DeepCool Setup / DeepCool DIGITAL. Close it, including from the tray |
| no CPU temperature or power on the display | no sensor driver; see [Sensors](#sensors) and the bar at the top of the window |
| no fan speed | fan speeds come only from LHM; pick the right sensor in *General settings → Fan* |
| LHM runs but the app doesn't see it | in LHM, enable *Options → Remote Web Server → Run* and check the port in `lhm_url`; LHM must run as administrator |
| no temperature icons in the tray | Windows hides new icons under the ^ arrow; drag them onto the taskbar |
| SmartScreen blocks the program | *More info → Run anyway* (the files are not code-signed) |
| odd AMD temperature in fallback mode | it is Tctl, which some older Ryzens report 10–20 °C high. Details are in `deepctl-sensors.log` |

## How it works

- **The display** is a USB HID device (VID `0x3633`; PID `0x0016` for CH270, `0x0013` for CH170, `0x001B` for CH690).
  Every `interval_ms`, the program sends it a 64-byte packet with the mode and the values: temperature (`f32`), power, usage, clock and fan speed.
  The packet ends with a checksum.
  Windows drives it with its built-in HID class driver (`hidusb.sys`), so no extra driver and no administrator rights are needed
  to write to the display; the app talks to it through `hidapi`.
- **Rotation** picks the step by time and load. A step with a condition is skipped or cut short when the load drops.
- **Readings** come from the LibreHardwareMonitor web server (`data.json`) or from the fallback.
  In the fallback, CPU usage and clock come from Windows through `sysinfo`, NVIDIA GPU data comes from `nvidia-smi`,
  and CPU temperature and power come from the `deepctl-sensors.exe` helper. The helper uses two official, signed PawnIO modules:
  - `IntelMSR`: MSRs `0x1B1`, `0x1A2`, `0x606` and `0x611`;
  - `AMDFamily17`: SMN register `0x59800` and MSRs `0xC0010299` and `0xC001029B`.
- **Privileges**: the app runs without administrator rights. Only LHM and the PawnIO helper need them,
  so Task Scheduler tasks start them. You approve those tasks once with UAC.
  Both serve data on `127.0.0.1` only.

## Building

Requires Rust (MSVC toolchain) and Visual Studio Build Tools.

```powershell
cargo build --release
```

The exe files appear in `target\release`. Run the tests with `cargo test`.

To build a release with the installer and the zip, run:

```powershell
powershell -ExecutionPolicy Bypass -File package.ps1
```

The script runs the program and installer tests and writes the output to `dist\`.
The installer is a separate project in `installer\`; the script embeds the built exe files into it (through the `DEEPCTL_PAYLOAD` variable).
The version in `installer\Cargo.toml` must match the one in `Cargo.toml`.

Code layout:

| path | contents |
|---|---|
| `src/protocol.rs` | packet layout and display modes |
| `src/device.rs` | finding the display and HID writes with reconnection |
| `src/rotation.rs` | step rotation and timeline simulation |
| `src/sensors.rs` | sensor sources: LHM, fallback, automatic |
| `src/lhm.rs` | finding and configuring LibreHardwareMonitor |
| `src/pawnio.rs`, `src/helper.rs` | CPU reading through PawnIO and the `127.0.0.1:8086` helper |
| `src/task.rs` | Task Scheduler tasks with UAC |
| `src/bin/deepctl-app/` | the windowed app (egui): configurator, tray, temperature icons, languages |
| `installer/` | installer and portable mode |

## Limitations

- PSU modes and turning the display off are not supported. Their bytes have not been identified yet.
- Windows only. On Linux, use [deepcool-digital-linux](https://github.com/Nortank12/deepcool-digital-linux).
- The files are not code-signed.

## License

The project's code is licensed under **MIT** (see [LICENSE](LICENSE)).

Third-party components:

- **PawnIO modules**: `deepctl-sensors.exe` embeds the unmodified, signed modules `IntelMSR.bin` and `AMDFamily17.bin`
  from [PawnIO.Modules](https://github.com/namazso/PawnIO.Modules) version 0.2.12. They are licensed under LGPL-2.1, and the license text is
  in [assets/pawnio/COPYING](assets/pawnio/COPYING). Their source code is in that repository.
  The [PawnIO](https://pawnio.eu/) driver itself is installed separately.
- **LibreHardwareMonitor** (MPL-2.0) is not included. You download it yourself.
- **Display protocol**: the packet layout comes from the "CH Series 2nd Generation" description in
  [deepcool-digital-linux](https://github.com/Nortank12/deepcool-digital-linux) (GPL-3.0).
  The code here was written from scratch based on that documentation.
- Rust libraries (egui/eframe, hidapi, tray-icon, serde, toml, sysinfo, clap and others) have their own licenses,
  mostly MIT or Apache-2.0. The full list is in `Cargo.lock`.
