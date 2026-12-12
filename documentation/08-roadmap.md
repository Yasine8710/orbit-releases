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

## 8.1 Backlog rules

- Features beyond parity go to `knowledge/backlog.md`. None are built before Phase 6 sign-off.
- Bugs found in Orbit 0.0.18 while porting are reported to the owner. Default: reproduce the bug for parity only if the owner says so; otherwise fix it and record the difference in `knowledge/`.

## 8.2 Definition of done for a feature

1. Code merged on a feature branch through a PR.
2. Ported tests pass; clippy and fmt clean.
3. Parity row set to `done`, then `verified` after the visual or behavioral check.
4. README progress updated when a phase completes.
