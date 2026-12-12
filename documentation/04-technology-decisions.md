# 4. Technology decisions

Each record has a status: `accepted`, `proposed` (default until its spike passes) or `open` (the owner must choose). Version numbers are pinned in `Cargo.toml` at Phase 0 after checking crates.io; this document names crates, not versions.

## ADR-001 Language and workspace (accepted)

Rust stable, 2021 edition or newer, one Cargo workspace with the crates in [03](03-architecture.md). Windows x64 only. `orbit-core` stays free of OS and UI code so its tests run anywhere.

## ADR-002 Windows API access (proposed)

Use the official `windows` crate (windows-rs) for UI Automation, `SendInput`, clipboard, DPAPI, WinRT OCR, WinRT speech synthesis, shell notification and window management. Reason: it covers every API Orbit reaches through PowerShell today, with no child process. Gate: Phase 0 spike proves UIA text capture, clipboard snapshot and restore, DPAPI round trip and `Windows.Media.Ocr` from Rust.

## ADR-003 Async and HTTP (proposed)

`tokio` runtime, `reqwest` with `rustls` for HTTPS, server-sent events parsed in `orbit-providers::stream`, `serde` and `serde_json` for payloads. Streaming works for all four providers as in Orbit. Ollama uses its line-delimited JSON stream. Gate: streaming test against each provider's recorded fixture in `data/fixtures/`.

## ADR-004 UI stack (accepted 2026-11-16)

Decision: Rust core with the system WebView2 runtime for the UI. Orbit's existing HTML, CSS and client scripts for the 12 windows are reused, so the output is pixel-identical to Orbit 0.0.18 by construction, and Arabic right-to-left, text shaping, IME and selection come from the browser engine. Everything else is Rust: windows, hotkeys, capture, providers, secrets, audio, OCR, agent, updater, files.

Why: the owner requires output "exactly similar" to Orbit. Orbit's look is CSS glass in Chromium; no Rust toolkit reproduces that exactly, and Arabic shaping and non-activating transparent windows are the largest risks of a pure Rust UI. Rejected: pure Rust UI (iced, slint, Direct2D), hybrid. They stay documented as fallbacks only if WebView2 fails a gate.

Consequences:
- Not a pure Rust UI. UI code is HTML, CSS and a thin JS layer; no JS framework, no Node, no bundler at runtime.
- No bundled Chromium. The installer checks for the WebView2 runtime (present on Windows 11 and most Windows 10) and installs the evergreen bootstrapper if missing.
- Crates: `wry` and `tao` (the pieces under Tauri) or the `webview2-com` crate directly; choose in the Phase 0 spike by which one gives non-activating, transparent, click-through windows. Full Tauri is not required.
- The renderer-to-Rust bridge replaces Electron's preload: a narrow `window.orbit` object with the same method names as Orbit's preload, so the HTML ports with minimal change. Windows can load only bundled local assets; navigation and permissions are locked as in Orbit's hardening.
- Memory per window is higher than a native UI; windows are created on first use and reused, as in Orbit. Budgets in [07](07-testing-and-parity.md) are re-measured with this stack; the install size and process count targets are relaxed (WebView2 runs as separate processes).

Gate, Phase 0 spike (must pass, else fall back):

| # | Criterion |
|---|---|
| 1 | A WebView2 window stays non-activating: Notepad keeps keyboard focus while it is shown |
| 2 | Per-pixel transparency with rounded glass, shadow, and backdrop blur as Orbit renders it |
| 3 | Pointer-follow at display refresh rate without stutter |
| 4 | Click-through windows where Orbit uses them |
| 5 | Orbit's `radial-menu/menu.html` renders in it identical to the Electron capture (screenshot diff) |
| 6 | Arabic renders joined and right to left |

## ADR-005 Hotkeys and key state (proposed)

`RegisterHotKey` for the ring, read-aloud, translate, chat. Hold-to-talk needs key-up, which `RegisterHotKey` does not report: use a low-level keyboard hook (`WH_KEYBOARD_LL`) scoped to the voice and agent chords, or poll `GetAsyncKeyState` while the chord is down, as Orbit's key helper does. The menu's temporary keys (digits, arrows, Enter, Esc) are registered only while the menu is open. Gate: spike proves hold and release timing within 20 ms and no keys swallowed after the menu closes.

## ADR-006 Secrets (proposed)

Per-user DPAPI (`CryptProtectData`, current-user scope) with fixed entropy, one entry per provider in `secrets.json`, same file name as Orbit. Whether Orbit's existing ciphertext can be read is decided in [06](06-data-and-compatibility.md). Keys are held in a zeroizing buffer and dropped after each request.

## ADR-007 Installer and updater (proposed)

Installer: a per-user installer (no admin), output `Orbit-Setup-<version>.exe`. Candidates: Inno Setup, WiX, NSIS or `cargo-packager`; pick the one that gives per-user install, start menu entry, uninstall that keeps user data (as `deleteAppDataOnUninstall: false` today) and a silent mode the updater can call. Updater: query the releases API of `Yasine8710/orbit-releases`, compare versions with the ported `is_newer`, download the installer in the background, verify its SHA-512 against the value published in `latest.yml`, ask restart now or later. The public repo rule stands: it holds only installers and the owner's README.

## ADR-008 Audio (proposed)

`cpal` (WASAPI) for microphone capture, own WAV encoder (port of `voice-wav.ts`), RMS level for the meter. Playback of TTS audio through `rodio` or the WinRT media player. Gate: capture 16 kHz mono and a Gemini transcription round trip.

## ADR-009 Testing (accepted)

Pure logic in `orbit-core` gets unit tests ported from Orbit's `tests/unit/*.test.js` (29 files, 304 tests at 0.0.18). Provider adapters are tested against recorded fixtures. UI is tested by screenshot diff against Orbit captures plus a manual checklist ported from `tests/manual`. Details in [07](07-testing-and-parity.md).

## ADR-010 Lint and safety (accepted)

`cargo fmt`, `cargo clippy -D warnings`, `cargo test` required before commit. `unsafe` only in `orbit-win` and the UI crates, each block commented. `cargo deny` for licenses and advisories once code exists.
