# Orbit on Linux: plan (2026-12-14)

## Verdict

Possible. About 70% of the code already runs on Linux unchanged:

- `orbit-core`, `orbit-providers`, `orbit-agent`: no Windows code.
- `orbit-app` uses `tao`, `wry`, `tray-icon`, `global-hotkey`: all have Linux backends (GTK + WebKitGTK).
- The UI is HTML/CSS: `wry` shows it in WebKitGTK instead of WebView2.

The Windows part is one crate, `orbit-win` (18 files, about 2,100 lines), plus Windows calls in
`overlay.rs`, `chat_win.rs`, `settings_win.rs`. That is what gets a Linux twin.

## The hard part: Wayland

Linux has two display systems. X11 (old) lets an app do what Orbit does on Windows. Wayland (default on
Ubuntu, Fedora, and GNOME 49 has no X11 session at all) blocks it on purpose:

| Orbit needs | X11 | Wayland |
|---|---|---|
| Global shortcut | `global-hotkey` works | `global-hotkey` is X11 only. Use the GlobalShortcuts portal (GNOME 48+, KDE), else the user binds `orbit --ask` as a system shortcut |
| Cursor position (ring placement) | `XQueryPointer` | No API. KDE/wlroots: layer-shell surface gets the pointer on enter. GNOME: ring opens at screen centre |
| Selected text | PRIMARY selection (no Ctrl+C needed) | `wl-paste --primary` (KDE, wlroots), else AT-SPI |
| Screenshot | direct | Screenshot portal (GNOME asks once) |
| Ring wheel / click | XInput2 | Ring window takes input itself while open (no global hook) |
| Agent clicks / typing | XTest | RemoteDesktop portal (asks permission); phase 4 |
| Non-activating overlay | GTK `accept_focus(false)` | same, compositor may ignore |

Decision (owner, 2026-12-14): X11 first (full parity), Wayland second (best effort, limits listed in the README).
Test rig approved: WSL2 Ubuntu 24.04 + VirtualBox Ubuntu 24.04 desktop VM (`C:\Users\yessi\VMs`).

## Architecture (smallest change)

- New crate `orbit-linux` with the same public functions as `orbit-win` (`cursor`, `capture_selection`,
  `capture_all`, `set_text`, `Secrets`, `autostart::set`, ...). No new trait.
- `orbit-app`: `#[cfg(windows)] use orbit_win as sys;` / `#[cfg(target_os = "linux")] use orbit_linux as sys;`,
  then `orbit_win::` becomes `sys::` (42 call sites). Windows-only lines in `overlay.rs`, `chat_win.rs`,
  `settings_win.rs` go behind `cfg`.
- Linux equivalents:

| orbit-win | orbit-linux |
|---|---|
| secrets (DPAPI) | `keyring` crate (Secret Service: GNOME Keyring / KWallet) |
| clipboard | `arboard` (X11 + Wayland) |
| screen, shots | `xcap` (X11 + Wayland portal) |
| ocr (Windows.Media.Ocr) | `tesseract` CLI if installed, else send the image to the model |
| input, keys | `enigo` (X11 XTest) |
| uia | AT-SPI (`atspi` crate), only for password-field check and Wayland fallback |
| instance | Unix socket in `$XDG_RUNTIME_DIR`; `orbit --ask` reuses it |
| autostart | `~/.config/autostart/orbit.desktop` |
| theme | portal `color-scheme`; Mica is a no-op |
| dialog | `rfd` |
| shell open_url | `xdg-open` |
| paths, locale, time | `dirs`, `LANG`, `std` |

- WebKitGTK: microphone needs `enable-media-stream` and a `permission-request` handler that allows audio
  (wry does not do it for us). Text to speech (`speechSynthesis`) must be checked live; fallback `spd-say`.
- Updater: show the notice with a download link. No self-replace on Linux.

## Packaging

AppImage (any distro) and `.deb` (`cargo-deb`). Built on GitHub Actions `ubuntu-22.04` (public repo).
Runtime deps: `libwebkit2gtk-4.1`, `libgtk-3`, `libayatana-appindicator3` (tray).

## Testing without owning Linux

1. WSL2 Ubuntu on this PC: build, `cargo test`, `cargo clippy` for the Linux target. WSLg can even open the
   windows (rough check only, it is not a real desktop).
2. VirtualBox (already installed): Ubuntu 24.04 VM, two sessions (GNOME Wayland, Xorg). Live checks driven
   from here with `VBoxManage` screenshots. Later a Fedora KDE VM for the KDE Wayland path.
3. Beta testers: the people who asked. A pinned issue with a checklist per desktop.

## Phase 0 result (WSL2 Ubuntu 24.04.5, rustc 1.100.1, WebKitGTK 2.52.6)

- `cargo test -p orbit-core -p orbit-providers -p orbit-agent`: 173 passed, 0 failed (115 + 42 + 16).
- `cargo check --workspace`: only `windows-future` fails (pulled in by the `windows` crate), which blocks
  `orbit-win` and `orbit-app`. Every other error comes after the `sys` switch, not before.
- Check script: copy `src/` and `data/` into WSL (`data/i18n` is embedded by `orbit-core`), build there, not on `/mnt/c`.

## Phases (each ends with tests + a live check in the VM)

Tracked in epic #43 (label `linux`, milestone Linux 1.0, titles start with `[Linux]`).

- P0 Setup: #23 test rig + CI, #24 Windows baseline (screenshots + numbers), #25 repo rules + docs.
- P1 Runs on Linux: #26 `orbit-linux` + `sys` switch, #27 tray, single instance, overlays, #28 same look (Selawik font for Segoe UI metrics, theme, scaling, RTL), #29 Secret Service, paths, autostart, update notice.
- P2 Every feature on X11: #30 shortcut + ring + wheel, #31 selection + replace, #32 screenshot + OCR, #33 voice + read aloud, #34 full parity-spec pass.
- P3 Wayland: #35 shortcut (portal, `orbit --ask`), #36 ring at cursor (GNOME Shell extension, KWin script, layer-shell), #37 selection, clipboard, replace, screenshots.
- P4 Agent: #38.
- P5 Parity check and release: #39 accessibility, #40 performance (within 10% of Windows), #41 AppImage + .deb, #42 release.

## Risks

- Wayland limits are by design: some features stay weaker there. Say so in the README, do not hide it.
- Tray icons: GNOME hides them without the AppIndicator extension (on by default in Ubuntu, not Fedora).
- WebKitGTK transparency and focus behave differently per compositor; only live tests tell.
- GitHub Actions: check the account billing lock before relying on CI.
- Repo rules to change first: CLAUDE.md allows `unsafe` only in `orbit-win` (add `orbit-linux`) and says
  secrets go to DPAPI (add Secret Service on Linux).
