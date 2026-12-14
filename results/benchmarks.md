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
