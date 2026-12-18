# Benchmarks

Measured on the owner's PC (Windows 11, 2026-11-16) against Orbit 0.0.18 as installed. Idle means the tray app after 12 seconds,
nothing open. Memory is the private working set summed over every process of the app, including its WebView2 or Chromium children.

| Metric | Orbit 0.0.18 (Electron) | Orbit-RS 0.1.0 | Result |
|---|---|---|---|
| Installer | 115.9 MB | 9.0 MB | 12.9 times smaller |
| Installed app | 360 MB | 8.7 MB, plus the shared Microsoft WebView2 runtime (already on this PC) | far smaller |
| Idle memory | 99 MB in 5 processes | 48 MB in 6 processes | about half |
| Idle processes | 5 | 6 (the app and one WebView2 tree) | no helper processes of its own |
| Hotkey to captured text | about 30 ms warm (PowerShell helper) | not measured; capture is in process | not measured |
| Cold start to tray | not measured | not measured | not measured |

Findings worth keeping:

- The first build used a second WebView2 environment for the microphone page. That duplicated the whole browser process tree and
  the idle memory came out at 158 MB, worse than Orbit. One shared environment brought it to 48 MB. Do not add a second environment.
- The earlier target of "at least 5 times smaller installed and 3 times lower memory" is met for size and not for memory (2 times).
  The WebView2 renderers are the floor: each window is a renderer process.

## Windows baseline for the Linux version (#24)

Measured 2026-12-14 on the owner's PC (Windows 11 build 26300, AMD Ryzen 7 7735HS, 32 GB, 1920x1080 at 100%, WebView2 158.0.4370.61)
with a release build of main (1.0.1). Script: `scripts/parity/baseline_win.py`; raw values in `results/linux-parity/windows/numbers.json`.
Orbit runs with a scratch data folder and a local mock OpenAI-compatible server (the network is not measured); key presses are real.
Linux (#40) is measured the same way and must land within 10% of each number.

| Metric | How | Windows |
|---|---|---|
| Installer | `Orbit-RS-Setup-1.0.1.exe` | 4.65 MiB (4,875,776 bytes) |
| Installed app | install folder | 9.1 MiB (9,511,424 bytes), plus the shared WebView2 runtime |
| Idle memory | private working set of Orbit and its WebView2 children, 13 s after launch, untouched | 92.3 MB in 8 processes |
| Memory after first use | same, after 10 rings and 5 answers | 145.0 MB in 8 processes |
| Cold start | launch until the shortcut first opens the ring (shortcut pressed every 100 ms) | 622 ms |
| Shortcut to ring | key press until the ring window is shown, median of 10 | 1.4 ms (window shown; the paint is not timed) |
| Action to request | action key until the request reaches the server, median of 5 (includes selection capture) | 98.6 ms |

The idle figure is higher than the 48 MB of Orbit-RS 0.1.0 above. 1.0.1 builds the windows the first shortcut press needs, hidden,
at start, which adds renderer processes (8 against 6); the cause of the rest was not investigated here. Both Linux and Windows are
measured with this script, so the comparison holds either way.

Reference pictures: `results/linux-parity/windows/<theme>-<language>/` for light and dark, English and Arabic: ring, stack, card,
no-selection ring, paste box, chat, the six Settings tabs; in light English also the first-run tour and the Screenshot region picker;
`light-en-text150/` repeats ring, stack, card, chat and Settings at 150% Windows text size. The voice chip and the agent's plan and
visuals need a real Gemini key and microphone: their Windows pictures are taken with #33 and #38. Each picture is the window
rectangle over a fixed striped backdrop, so the glass looks the same in every run.

## Linux on X11 against Windows (#40)

Measured 2026-12-15 on the same PC: Ubuntu 24.04 in WSL2, GNOME 46 on X11 at 1920x1080, software drawing, WebKitGTK 2.52.6.
Script: `scripts/parity/baseline_linux.py`; raw values in `results/linux-parity/linux/numbers.json`.

| Metric | Windows | Linux X11 | Within 10% |
|---|---|---|---|
| Idle memory | 92.3 MB in 8 processes | 93.6 MB in 4 processes | yes |
| Memory after first use | 145.0 MB | 102.9 MB | yes, lower |
| Cold start | 622 ms | 393 ms | yes, faster |
| Shortcut to ring | 1.4 ms | 11.8 ms (15.7 ms in a second run) | no, but under one frame at 60 Hz (16.7 ms) |
| Action to request | 98.6 ms | 110.2 ms | no, 12% slower |

Not measured on a real machine with a graphics card. The `orbit` program alone is 6.1 MB.

Why "Action to request" is 12% slower (checked 2026-12-18 on main 5978274 and the 1.0.3 package, same rig: 109.3 and
108.0 ms, so it did not change since): the clock starts before the script presses the key. On Windows the press is one
in-process `SendInput`. On Linux it is a foreground check that runs `xdotool` two or three times, then one more `xdotool` for
the key: 31.8 ms in all until it returns (median of 20; the `xdotool key` call alone is 18.9 ms). The key reaches Orbit
somewhere inside that time, so at least the 11.6 ms difference is the script's, not Orbit's. Both systems wait the same
fixed 80 ms for the menu to close before the selection is read.

The same rig now takes 20 s from launch to the first working shortcut, for main and for the 1.0.3 package alike (393 ms
on 2026-12-15), so the WSL setup changed, not Orbit. Cold start is not re-measured until the rig is fixed.

Download sizes of release rs-v1.0.4 (same source on both systems):

| File | Size |
|---|---|
| Windows installer `Orbit-RS-Setup-1.0.4.exe` | 5.14 MiB (5,384,704 bytes) |
| Windows portable `Orbit-Portable-1.0.4.zip` | 2.33 MiB (2,441,863 bytes) |
| Linux `orbit-rs_1.0.4_amd64.deb` | 2.17 MiB (2,279,104 bytes) |
| Linux `orbit-rs-1.0.4-1.x86_64.rpm` | 2.79 MiB (2,929,030 bytes) |
| Linux `orbit-rs-1.0.4-x86_64.tar.gz` | 2.80 MiB (2,934,417 bytes) |
| Linux `Orbit-1.0.4-x86_64.AppImage` | 3.49 MiB (3,656,184 bytes) |

Every Linux package is smaller than the Windows installer. Like WebView2 on Windows, WebKitGTK comes from the system and is not counted.

Pictures: `results/linux-parity/linux/`, the same set and names as on Windows.

## Linux on GNOME Wayland against Windows (#40)

Measured 2026-12-18 on the same PC: Ubuntu 24.04 in WSL2, headless GNOME Shell 46 on Wayland at 1920x1080, Orbit main
5978274. Script: `scripts/parity/baseline_wayland.py` (the X11 script with windows, keys, pointer and screenshots through
GNOME Shell instead of xdotool, so a key press is one call from the script, like `SendInput`); raw values of the first run in
`results/linux-parity/linux-wayland/numbers.json`. Two runs:

| Metric | Windows | Linux Wayland | Within 10% |
|---|---|---|---|
| Idle memory | 92.3 MB in 8 processes | 97.7 MB in 4 processes | yes (+5.9%) |
| Memory after first use | 145.0 MB | 107.5 MB | yes, lower |
| Cold start | 622 ms | 414 ms, 463 ms | yes, faster |
| Shortcut to ring | 1.4 ms | 60.2 ms, 90.4 ms (53 to 139) | no |
| Action to request | 98.6 ms | 92.4 ms, 93.0 ms | yes, faster |

Why the ring is slower: on Wayland an app cannot grab keys, so Orbit's shortcuts are GNOME custom shortcuts (#72), and
GNOME starts a new `orbit --key <id>` process for each press, which hands the press to the running Orbit. Starting that
process is the time. Closing the gap needs a way to get the press without a new process (the GlobalShortcuts portal, or a
GNOME Shell extension).

Two things the script must do on Wayland, both written in it: keep the desktop's own `XDG_CONFIG_HOME` (GNOME reads the
shortcuts from the settings database under it), and move Translate and read aloud off `Ctrl+Alt+T`, which Ubuntu uses for
its terminal: Orbit then fails to bind it and opens Settings at start (#119), and the numbers would time that window.
