# 9. Risks

| ID | Risk | Likelihood | Impact | Mitigation |
|---|---|---|---|---|
| R-1 | No Rust UI option reaches visual parity (glass, transparency, non-activating windows) | Medium | High | Phase 0 gate with must-have criteria; option D hybrid; Tauri as an owner-approved fallback |
| R-2 | Arabic shaping and bidi break in a Rust UI toolkit | Medium | High | Must-have in the gate; DirectWrite for text in overlays if a toolkit fails; Arabic and mixed-direction fixtures in every UI test |
| R-3 | Text input, IME and selection in Chat and Settings are costly to build | High | Medium | Prefer a toolkit for those windows; scope Chat to what Orbit ships |
| R-4 | Orbit's encrypted keys cannot be imported | High | Low | Planned fallback: re-enter keys once ([06](06-data-and-compatibility.md)) |
| R-5 | Hold-to-talk key-up cannot be detected cleanly without a keyboard hook, and hooks trip antivirus heuristics | Medium | Medium | Poll `GetAsyncKeyState` while the chord is down; hook scoped to two chords; document it |
| R-6 | UI Automation capture differs across apps in ways PowerShell hid | Medium | Medium | Same fallback chain as Orbit; run the ported compatibility checklist early (Phase 1) |
| R-7 | `unsafe` and COM bugs corrupt the clipboard or hang the UI thread | Medium | High | Confine to `orbit-win`; dedicated capture thread; timeouts on every external call; clipboard restore tests |
| R-8 | The agent mis-clicks or types into the wrong place | Low | High | Port Orbit's safety rules unchanged; password refusal; Esc kills the loop at the next step; no relaxation before sign-off |
| R-9 | Unsigned binary triggers SmartScreen and antivirus false positives more than Electron did | Medium | Medium | Same disclosure text as Orbit; avoid hooks where possible; code signing decision left to the owner |
| R-10 | The updater replaces the running exe incorrectly and bricks installs | Low | High | Installer does the replacement; checksum check before run; test update path from every released version |
| R-11 | Orbit keeps changing while the rewrite is underway, so the baseline drifts | High | Medium | Baseline pinned to `2b5060d`; later Orbit changes are logged in `knowledge/` and ported deliberately |
| R-12 | Scope: the rewrite is large (Orbit has dozens of modules and a 27-step tutorial) | High | Medium | Phases with exit criteria; no new features; parity spec as the single checklist |
| R-13 | Provider APIs change (models, streaming formats) | Medium | Low | Fixtures plus a manual live check per release; default models in one table |
| R-14 | Token or time budget runs out mid-phase | Medium | Low | Phases are small and independently shippable to the private repo; progress lives in the parity spec status column and README |

## Added during the build

| ID | Risk | Status |
|---|---|---|
| R-15 | A second WebView2 environment doubles the process tree and the memory | Hit and fixed: one shared environment |
| R-16 | Orbit-RS releases in `orbit` (formerly `orbit-releases`) could be offered to Electron Orbit users | Mitigated: tags are `rs-v<version>`, which the Electron updater rejects, assets are `Orbit-RS-Setup-<version>.exe`; the updater here ignores `v<version>` tags. Electron 0.0.18 users get no update prompt and move by hand |
| R-17 | Voice, speaker, computer control and the updater were built but not exercised live | Open: listed in 02 section 2.7; needs the owner's microphone, speakers and a supervised agent run |
| R-18 | Editing source with PowerShell 5.1 `Set-Content` corrupted non-ASCII text and added byte-order marks | Hit and fixed; edit files with a tool that writes UTF-8 |

## Linux

| ID | Risk | Likelihood | Impact | Mitigation |
|---|---|---|---|---|
| R-19 | Wayland blocks global shortcuts, the global cursor position, reading other apps' selections and sending keys | Certain | High | X11 first; then portals (GlobalShortcuts, Screenshot, RemoteDesktop), AT-SPI, a GNOME Shell extension and a KWin script; `orbit --ask` for a system shortcut. What is left goes in the README (#35 to #37) |
| R-20 | WebKitGTK renders, focuses or performs differently from WebView2 (transparency, fonts, microphone, speech, memory) | Medium | High | Side-by-side pictures against #24, the microphone permission handled in code, numbers within 10% (#40) |
| R-21 | GNOME hides tray icons without the AppIndicator extension (on in Ubuntu, off in Fedora) | High | Medium | README steps; Settings also opens from a second launch and `orbit --ask` |
| R-22 | Linux changes break Windows | Medium | High | `cfg` switch only, Windows tests and live check on every Linux PR |
