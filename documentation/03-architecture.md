# 3. Architecture

Orbit has no server. It talks to the provider and voice engine the user chose, and to GitHub for updates. The Rust build keeps that and removes the process zoo: no Electron main process, no Chromium renderers, no PowerShell helpers.

## 3.1 Drivers

| Driver | Consequence |
|---|---|
| The source app keeps keyboard focus | Every overlay (a WebView2 host window) is a non-activating, tool-window, topmost window (`WS_EX_NOACTIVATE`, `WS_EX_TOOLWINDOW`, `WS_EX_TOPMOST`). Menu keys are temporary global hotkeys, as in Orbit |
| Capture must be fast and clipboard-safe | Native UI Automation first, `SendInput` Ctrl+C fallback, full clipboard snapshot and restore in `orbit-win` |
| Keys and content never reach UI code that does not need them | Secrets live in one crate; UI crates get a `has_key` boolean, never the key |
| Provider freedom | One `Provider` trait, one adapter per provider |
| Testable without Windows | All rules live in `orbit-core` with no Windows or UI dependency |
| Consent for consequential actions | Replace, agent steps, voice and history each sit behind an explicit gesture or opt-in setting |

## 3.2 Workspace

```
src/
  Cargo.toml                workspace
  crates/
    orbit-core/             pure logic, no OS, no UI
    orbit-providers/        Provider trait, Anthropic, Gemini, OpenAI, Ollama, SSE streaming
    orbit-win/              Windows layer: hotkeys, UIA, SendInput, clipboard, DPAPI, OCR, TTS, capture
    orbit-audio/            microphone capture, WAV encoding, level meter
    orbit-agent/            computer-control loop (pure) and vision client
    orbit-ui/               WebView2 windows (wry/tao), the window.orbit bridge, window manager (ADR-004)
    ui/                     Orbit HTML, CSS and JS for the 12 windows, copied from Orbit 0.0.18
    orbit-app/              binary: wiring, tray, lifecycle, single instance
```

Dependencies point downward: `orbit-app` uses everything; `orbit-ui` uses `orbit-core`; `orbit-providers` and `orbit-agent` use `orbit-core`; `orbit-win` and `orbit-audio` use `orbit-core`; `orbit-core` uses nothing but `serde` and the standard library.

## 3.2.1 Linux

`orbit-linux` is the Linux twin of `orbit-win`: the same public functions and types, so `orbit-app` changes only its import.

```rust
#[cfg(windows)]
use orbit_win as sys;
#[cfg(target_os = "linux")]
use orbit_linux as sys;
```

No trait sits between them. `tao`, `wry`, `tray-icon` and `global-hotkey` already have Linux backends (GTK, WebKitGTK, AppIndicator, X11); the UI files are shared unchanged. `orbit-core`, `orbit-providers` and `orbit-agent` build and test on Linux as they are (173 tests pass on Ubuntu 24.04).

| orbit-win | orbit-linux |
|---|---|
| UI Automation capture, `SendInput` Ctrl+C | X11 PRIMARY selection, XTest Ctrl+C; Wayland primary selection or AT-SPI |
| Low-level mouse hook (ring wheel) | XInput2 while the ring is open; on Wayland the ring takes input itself |
| DPAPI | Secret Service |
| `Windows.Media.Ocr` | Tesseract, else the vision model |
| Named mutex and event (single instance) | Unix socket in `$XDG_RUNTIME_DIR`, also used by `orbit --ask` |
| Registry Run key | `~/.config/autostart/orbit.desktop` |
| `WS_EX_NOACTIVATE` overlays | GTK `accept_focus(false)`, `focus_on_map(false)`, utility hint, keep above |

## 3.3 Threads

| Thread | Owns | Notes |
|---|---|---|
| UI thread | Win32 message loop, all windows, tray, hotkeys | Never blocks. `RegisterHotKey` messages arrive here |
| Async runtime | HTTP streaming, update check, TTS fetch, agent loop | `tokio`; results go back to the UI thread over a channel and a posted window message |
| Capture worker | UIA and clipboard work | UIA needs a COM apartment; keep it on one dedicated thread, warmed at start (replaces the persistent PowerShell key helper) |
| Audio thread | Microphone stream | Exists only while the voice keys are held |

## 3.4 Core flow

```mermaid
sequenceDiagram
    participant U as User
    participant H as Hotkey (UI thread)
    participant C as Capture worker
    participant M as Ring menu
    participant P as Provider (async)
    participant K as Result card
    U->>H: Ctrl+Alt+Space
    H->>C: capture selection
    C-->>H: text and kind (UIA, else Ctrl+C)
    H->>M: show at pointer, ordered by kind
    U->>M: digit or Enter
    M->>P: prompt and tagged text
    P-->>K: stream chunks
    K-->>U: card beside pointer
```

## 3.5 Module map

| Orbit (TypeScript) | Rust |
|---|---|
| `actions.ts`, `prompts.ts`, `selection-kind.ts`, `engine.ts` | `orbit-core::{actions, prompts, kind, engine}` |
| `settings-schema.ts` | `orbit-core::settings` (struct, defaults, validation, migration, accelerator grammar) |
| `settings.ts` | `orbit-win::store` (files) and `orbit-win::secrets` (DPAPI) |
| `history-core.ts`, `history.ts` | `orbit-core::history` and `orbit-win::store` |
| `i18n.ts`, `languages.ts` | `orbit-core::i18n`, `orbit-core::languages` (strings as data files in `data/i18n/`) |
| `update-core.ts`, `update-check.ts` | `orbit-core::update` and `orbit-win::updater` |
| `chat-core.ts`, `chat.ts`, `chat/` | `orbit-core::chat`, `orbit-ui::chat` |
| `providers/*` | `orbit-providers::{anthropic, gemini, openai, ollama, stream, attachments}` |
| `selection.ts`, `key-helper-core.ts`, PowerShell helper | `orbit-win::{capture, clipboard, keys}` |
| `ocr.ts`, `ocr-core.ts` | `orbit-win::ocr` (`Windows.Media.Ocr`) |
| `speech.ts`, `speech-text.ts`, `tts-*.ts` | `orbit-win::tts_system`, `orbit-providers::tts`, `orbit-ui::speech_chip` |
| `voice.ts`, `voice-core.ts`, `voice-wav.ts`, `recorder.ts`, `stt-gemini.ts` | `orbit-audio`, `orbit-providers::stt`, `orbit-core::voice` |
| `agent/*` | `orbit-agent::{core, loop, vision}`, `orbit-win::input`, `orbit-ui::agent_chip` |
| `region-core.ts`, `region-select.ts` | `orbit-core::region`, `orbit-ui::region_picker` |
| `menu.ts`, `menu-layout.ts`, `popup-place.ts`, `radial-menu/` | `orbit-core::layout`, `orbit-ui::{ring, stack}` |
| `result-popup.ts`, `manual-input.ts`, `settings-window.ts`, `tutorial*.ts`, `pointer-flash.ts` | `orbit-ui::{card, paste_box, settings, tutorial, flash}` |
| `escape-key.ts`, `hardening.ts`, `first-run.ts`, `main.ts` | `orbit-app` and `orbit-win::esc` |

## 3.6 Where Electron features go

| Electron feature | Rust replacement |
|---|---|
| `globalShortcut` | `RegisterHotKey` for chords; low-level keyboard hook only for hold-to-talk release detection and the shared Esc stack, if `RegisterHotKey` cannot report key-up (see ADR-005) |
| `safeStorage` | `CryptProtectData` / `CryptUnprotectData` with fixed app entropy |
| `Tray` | A tray crate or raw `Shell_NotifyIconW` |
| `autoUpdater` / electron-updater | Own updater against the GitHub releases API (ADR-007) |
| Renderer `speechSynthesis` for system voices | `Windows.Media.SpeechSynthesis` |
| Renderer `getUserMedia` | WASAPI capture in `orbit-audio` |
| Preload bridge and `hardening.ts` | Not needed for web content; the equivalent rule is that UI crates cannot reach network or disk (enforced by crate dependencies) |
| Windows OCR through PowerShell | Direct WinRT call, no child process |
