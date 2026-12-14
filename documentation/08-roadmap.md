# 8. Roadmap

One phase at a time. A phase starts when the owner says go and the previous phase's exit criteria pass. Sizes are relative (S, M, L), not dates.

| Phase | Scope | Size | Exit criteria |
|---|---|---|---|
| 0 Spikes | Prove the risky parts in throwaway code under `src/spikes/`: UIA capture and clipboard restore, `RegisterHotKey` plus hold detection, DPAPI and the Orbit secrets importer, WinRT OCR, WebView2 window gate for ADR-004, streaming from one provider | M | Spike report in `results/phase0.md`; ADR-002, 004 gate, 005, 006 resolved |
| 1 Core flow | Workspace, tray, single instance, ring hotkey, capture, ring and card on the chosen UI stack, Gemini provider, settings file read and write, light and dark | L | Select text in Notepad, Chrome and a PDF reader, run Translate, see the streamed answer, copy it. Focus never leaves the source app |
| 2 Providers, actions, settings | Anthropic, OpenAI, Ollama, all 8 actions, edit and custom actions, per-action model, rewrite tone, 111 languages, Settings window with General, AI provider, Actions tabs, follow-up, replace, Stack menu, pointer highlight, key storage | L | Parity rows F-04 to F-36 `verified`; ported tests for those modules green |
| 3 Chat, history, tutorial, i18n | Chat window with attachments, History tab, 27-step tutorial, five interface languages with Arabic RTL, About tab, start with Windows | L | Rows F-40 to F-42, F-81 to F-85 `verified`; screenshot diffs signed for each window |
| 4 Voice and screen | Read aloud, translate and read, all three TTS engines, voice commands with Gemini transcription, mic chip, Screenshot, Screen text, region picker on multi-monitor | L | Rows F-50 to F-61 `verified`; mic opens only while held |
| 5 Computer control | Agent loop, plan approval, SendInput, password-field refusal, vision requests, chips and brackets | M | Rows F-70 to F-75 `verified`; Esc stops within one step; safety tests green |
| 6 Release | Installer, updater, update dialog and tray states, migration from Orbit, budgets measured, full parity checklist, one-week daily use by the owner | M | All rows `verified`, budgets reported, owner signs off, then a release `v0.1.0` |

## Linux

Tracked in epic #43 (label `linux`, milestone Linux 1.0). Same rule: one phase at a time, each issue on its own branch and PR. Plan: `knowledge/plans/2026-12-14-linux-port.md`.

| Phase | Issues | Exit criteria |
|---|---|---|
| L0 Setup | #23 #24 #25 | Linux build and tests green in WSL and CI; Windows reference pictures and numbers recorded; this documentation |
| L1 Runs on Linux | #26 to #29 | Workspace builds on Linux; tray, single instance, overlays that never take focus; side-by-side pictures match; keys in the Secret Service |
| L2 Every feature on X11 | #30 to #34 | Every row of 2.8 `done` on X11 |
| L3 Wayland | #35 to #37 | Shortcut, ring at the cursor, selection and screenshots on GNOME and KDE Wayland |
| L4 Agent | #38 | Same three scripted tasks as Windows, on X11 and Wayland |
| L5 Parity check and release | #39 to #42 | Accessibility checks, numbers within 10% of Windows, AppImage and .deb, release |

## 8.1 Backlog rules

- Features beyond parity go to `knowledge/backlog.md`. None are built before Phase 6 sign-off.
- Bugs found in Orbit 0.0.18 while porting are reported to the owner. Default: reproduce the bug for parity only if the owner says so; otherwise fix it and record the difference in `knowledge/`.

## 8.2 Definition of done for a feature

1. Code merged on a feature branch through a PR.
2. Ported tests pass; clippy and fmt clean.
3. Parity row set to `done`, then `verified` after the visual or behavioral check.
4. README progress updated when a phase completes.
