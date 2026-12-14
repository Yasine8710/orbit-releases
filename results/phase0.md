# Phase 0 spike results

Machine: Windows 11, MSVC Build Tools 14.44, Rust 1.99.1, `windows` 0.62.2. Spike: `src/spikes/win-probe`.

| Spike | Result | Evidence |
|---|---|---|
| DPAPI (ADR-006) | pass | Round trip with fixed entropy equal, 256-byte cipher |
| Clipboard snapshot and restore (F-03) | pass | 2.4 ms, text format restored byte for byte (HGLOBAL formats; GDI formats need handling in the real build) |
| Windows OCR from Rust (F-61) | pass | `Windows.Media.Ocr` in-process, 30.7 ms, exact text, no child process |
| UI Automation selection read (F-03) | built, not yet run | Needs a live selection: `win-probe uia`, select text in an app within 4 s |
| Hotkey and hold detection (ADR-005) | pass | `src/spikes/hotkey`: `RegisterHotKey` WM_HOTKEY in 0.98 ms; release of a held chord seen by `GetAsyncKeyState` polling in 1.5 ms, no keyboard hook needed. Finding: Ctrl+Alt+Space is already registered while installed Orbit runs, so side-by-side testing needs a different ring shortcut |
| Electron safeStorage ciphertext import (ADR-006) | pass | `win-probe secrets`: `os_crypt.encrypted_key` (prefix DPAPI) unwrapped with `CryptUnprotectData`, then AES-256-GCM over `v10` + 12-byte nonce + ciphertext + tag. Both stored keys (gemini, openai) decrypted. Only lengths printed |
| Streaming (ADR-003) | pass | `src/spikes/stream`: reqwest + rustls against a local Gemini-style SSE mock, event split across chunks, Arabic text intact, first token 61 ms. Phase 1 must buffer raw bytes (not lossy UTF-8 per chunk) so multi-byte characters split across chunks survive |
| UI stack (ADR-004) | decided | WebView2 + Orbit HTML (owner, 2026-11-16) |
| WebView2 gate 1, 2, 5 (`src/spikes/webview-gate`) | pass | Orbit's unmodified `radial-menu/menu.html` renders in a `wry`/`tao` window: transparent, frameless, topmost, skip-taskbar, click-through, `WS_EX_NOACTIVATE`. Foreground window unchanged after show. Glass ring, droplet, key hints and dark theme render as in Orbit. Note: `tao` resets extended styles, so they are re-applied right before show |
| WebView2 gate 3, 4, 6 | deferred to Phase 1 | Pointer-follow smoothness, per-pixel diff against Electron and Arabic RTL are checked on the real ring/card windows, where they can be measured end to end. Same Chromium engine, so low risk |
