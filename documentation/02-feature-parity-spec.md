# 2. Feature parity spec

Baseline: Orbit 0.0.18. Status values: `todo`, `wip`, `done`, `verified` (done and passing its parity check). Every row starts at `todo`.

## 2.1 Features

### Core flow

| ID | Feature | Behavior to match | Status |
|---|---|---|---|
| F-01 | Tray app, single instance | Tray icon (planet with a ring, white or black glyph to match the taskbar). A second launch opens Settings in the running instance. Tray menu has Quit, Settings, tutorial, restart-to-update when ready | done |
| F-02 | Global ring shortcut | `Ctrl+Alt+Space` default. Rebindable. Registered on start, released on quit | done |
| F-03 | Selection capture | Windows UI Automation first, simulated `Ctrl+C` fallback. Clipboard restored byte for byte. Warm capture around 30 ms | done |
| F-04 | Ring menu | 8 actions then Screenshot and Screen text (10 entries). Opens at the pointer and follows it. Non-activating. Keys 1-9, arrows, Enter, Esc | done |
| F-05 | Stack menu | Vertical list beside the pointer, chosen in Settings, General | done |
| F-06 | Action ordering | Actions ordered by what was selected: word, sentence, paragraph, code, URL (selection-kind rules) | done |
| F-07 | Result card | Streams for every provider. Fixed size, Show full answer and Show less, Follow up and Copy buttons with shortcuts printed on them | done |
| F-08 | Popup follow and auto-close | Follows the pointer until text exceeds the box. Auto-close after N seconds (default 10, 0 = never, max 120) | done |
| F-09 | Follow-up | `Ctrl+Alt+F`. Question plus previous answer sent as context. Reply replaces the old one. Esc closes only the input | done |
| F-10 | Copy | `Ctrl+Alt+C` copies and closes | done |
| F-11 | Replace in place | `Ctrl+Alt+V` only. Never offered for Screen text results. No Replace button | done |
| F-12 | Close | `Ctrl+Alt+D` or Esc. Shared Esc stack across windows | done |
| F-13 | Paste box | Fallback text input when no selection can be read | done |
| F-14 | Pointer highlight | Four corner brackets flash around the pointer when a shortcut fires; optional | done |

### Actions

| ID | Feature | Behavior to match | Status |
|---|---|---|---|
| F-20 | Built-in actions | Translate, Explain, Examples, Synonyms, Rewrite, Summarize, Fix, Simplify with the exact prompts in section 2.5 | done |
| F-21 | Edit built-ins | Rename, edit prompt, hide (delete) and restore, reset. Only differences from default are stored | done |
| F-22 | Custom actions | Up to 4, name plus prompt. `{language}` placeholder. Also open a website or start a program (#68), or press a shortcut in the app in front (#106). Each shows an icon picked in Settings, or the icon of its type (#103) | done |
| F-23 | Per-action provider and model | Empty falls back to the global choice | done |
| F-24 | Rewrite tone | Default, Formal, Casual, Short. A user-edited Rewrite prompt always wins | done |
| F-25 | Translate target | 111 languages, searchable list, right to left included | done |

### Providers

| ID | Feature | Behavior to match | Status |
|---|---|---|---|
| F-30 | Anthropic | Streaming, default model `claude-haiku-5-5`. Text and attachments | done |
| F-31 | Google Gemini | Streaming, default model `gemini-flash-lite-latest` | done |
| F-32 | OpenAI | Streaming, default model `gpt-6-luna` (reasoning off) | done |
| F-33 | Ollama | Loopback `127.0.0.1:11434`, default `qwen3.5:4b` (thinking off), no key | done |
| F-34 | Test connection | Settings, AI provider button | done |
| F-35 | Key storage | Encrypted with Windows DPAPI, separate from settings, never logged, never sent to the UI | done |
| F-36 | Dev key fallback | `ORBIT_API_KEY`, `GEMINI_API_KEY`, `OPENAI_API_KEY`, `ANTHROPIC_API_KEY`, never persisted | done |

### Chat

| ID | Feature | Behavior to match | Status |
|---|---|---|---|
| F-40 | Chat window | `Alt+Q` default (a single F-key allowed, never a bare letter). Opens centered on the active screen | done |
| F-41 | Chat behavior | Streams, whole conversation sent each time, Enter sends, Shift+Enter newline, Stop, New chat, Copy under each answer, file attachments | done |
| F-42 | Chat persistence | Kept only until New chat or quit. Never written to disk | done |

### Voice and audio

| ID | Feature | Behavior to match | Status |
|---|---|---|---|
| F-50 | Read aloud | `Ctrl+Alt+R`; again or Esc to stop. Speech chip follows the pointer | done |
| F-51 | Translate and read | `Ctrl+Alt+T` | done |
| F-52 | TTS engines | Gemini, OpenAI, Windows system voices. Voice id, speed 0.5-2, preview | done |
| F-53 | Voice commands | Off by default. Hold `Ctrl+Alt+M`, speak, release. Gemini speech to text with the Gemini key. Selection read only if the request refers to it (English, French, Spanish, German, Arabic phrasing) | done |
| F-54 | Mic chip and recorder | Level meter chip. Mic open only while keys are held. Audio never recorded or stored | done |
| F-55 | Read voice answers aloud | Off by default. All of a short answer, else first paragraphs up to about 800 characters | done |
| F-56 | Voice-first Esc | Esc stops voice first, a second Esc closes the card | done |

### Screen tools

| ID | Feature | Behavior to match | Status |
|---|---|---|---|
| F-60 | Screenshot | Drag a rectangle on any monitor, Esc or right click cancels. Copies to clipboard. Optional save to Pictures\Orbit (off by default) | done |
| F-61 | Screen text | Drag a rectangle, Windows OCR (installed OCR languages), then the ring opens on the text. No cloud call for the picture | done |

### Computer control (experimental)

| ID | Feature | Behavior to match | Status |
|---|---|---|---|
| F-70 | Trigger | Hold `Ctrl+Alt+A`, or a voice command that opens with computer, agent, orbit do, take control | done |
| F-71 | Plan and approval | Plan shown, approved once with Enter. Max 12 plan steps | done |
| F-72 | Execution loop | Real mouse and keyboard through SendInput. Max 25 steps, stops on 3 identical repeats, type text max 500 chars, model coordinates on a 0-1000 grid | done |
| F-73 | Safety | Risky steps ask again. Esc stops at any time. Password fields refused. Only Win and Win+D allowed as Windows-key combos | done |
| F-74 | Gemini vision | When the model needs to look, the front app's control names go to Gemini, or a screenshot when they are not enough (not for opening an app or a website, #77); disclosed in Settings | done |
| F-75 | Visuals | Brackets glide to each target, working chip | done |

### Setup and upkeep

| ID | Feature | Behavior to match | Status |
|---|---|---|---|
| F-80 | Settings window | Tabs General, AI provider, Voice, Actions, History, About. The only window that edits configuration | done |
| F-81 | History | Off by default. Entries deleted after 7 days. Search, copy, delete | done |
| F-82 | First-run tutorial | Pointer tutorial, 27 steps, replay from Settings, About or tray | done |
| F-83 | Interface languages | English, French, Spanish, German, Arabic, Persian, Turkish, Simplified Chinese (#104). `system` follows Windows. RTL layout for Arabic and Persian | done |
| F-84 | Themes | System, Light (pearl glass, blue accent), Dark (strict black and white) | done |
| F-85 | Start with Windows | Opt-in | done |
| F-86 | Update check | Startup and daily, background download, restart now or later dialog at most once a day, tray tooltip, restart from tray and About. Off means no request | done |
| F-87 | Navigation and permission lock | No window can navigate away or ask for permissions (hardening) | done |
| F-88 | Logs | Never contain user text or keys | done |

## 2.2 Windows

| Window | Focusable | Purpose |
|---|---|---|
| Ring / Stack menu | No | Action picker; takes no mouse input |
| Result card | Only while the follow-up input is open | Loading, streamed answer, error, notice |
| Paste box | Yes | Manual input |
| Settings | Yes | Six tabs |
| Chat | Yes | Conversation |
| Speech chip | No | Follows the pointer, plays audio |
| Recorder | No, hidden | Microphone only |
| Tutorial overlay | No (clicks work) | First-run tour |
| Pointer brackets | No | Flash on shortcut |
| Region picker | No (gets the mouse) | One per display |
| Agent chip | No | Plan, confirm, working |
| Update dialog owner | Hidden 1x1 | Keeps the restart dialog in front |

## 2.3 Shortcuts and defaults

| Shortcut | Setting | Default |
|---|---|---|
| Open ring | `shortcut` | `Control+Alt+Space` |
| Read aloud | `speakShortcut` | `Control+Alt+R` |
| Translate and read | `translateShortcut` | `Control+Alt+T` |
| Chat | `chatShortcut` | `Alt+Q` |
| Voice commands (hold) | `voiceShortcut` | `Control+Alt+M` |
| Computer control (hold) | `agentShortcut` | `Control+Alt+A` |
| Follow up / Copy / Replace / Close | fixed, popup-owned | `Ctrl+Alt+F` / `C` / `V` / `D` |

Clash rules: popup chords `Ctrl+Alt+C/D/F/S/V` are reserved. Settings migration swaps in fallbacks (`Control+Alt+Shift+R/T/M/A`, `Alt+Shift+Q`) rather than resetting the file. The accelerator grammar (key set, one strong modifier required, no duplicates) is ported exactly.

Other defaults: target language English, UI language system, provider gemini, model empty (provider default), TTS gemini, speed 1, history off, theme system, popup follows pointer on, auto-close 10 s, menu ring, highlight on, save screenshots off, rewrite tone default, check updates on, voice commands off, read voice answers off, computer control off, start with Windows off.

## 2.4 Settings fields

The Rust `Settings` struct serializes to the same JSON field names as Orbit: `language`, `uiLanguage`, `shortcut`, `provider`, `model`, `autoStart`, `speakShortcut`, `translateShortcut`, `ttsProvider`, `voice`, `rate`, `history`, `customActions`, `builtinOverrides`, `theme`, `popupFollowPointer`, `popupAutoCloseSeconds`, `menuStyle`, `checkUpdates`, `rewriteTone`, `highlightPointer`, `saveScreenshots`, `voiceCommands`, `voiceShortcut`, `chatShortcut`, `voiceReadAnswer`, `agentShortcut`, `agentControl`. Unknown fields are preserved on write. A BOM at the start of the file is tolerated on read.

## 2.5 Prompts

Ported verbatim into golden files under `data/golden/prompts/`. They come from `src/actions.ts` (`DEFAULT_PROMPTS`, `TONE_PROMPTS`). Any edit needs the owner's approval, because it changes answers.

## 2.6 Privacy rules (must hold in Rust)

1. Nothing is sent until the user picks an action.
2. Selected text goes only to the chosen provider; never off the PC with Ollama.
3. Keys encrypted, never in plain files or logs. Logs never hold user text.
4. Clipboard used briefly to read the selection, then restored.
5. No account, no telemetry. History off unless turned on.
6. Screenshot and Screen text look at the screen only after the user drags an area. The picture is never sent anywhere.
7. Chat sends only on Send and keeps nothing on disk.
8. Microphone open only while the voice keys are held. Audio never recorded, stored or logged.
9. Computer control off by default; never types into password fields.

## 2.7 Status notes (after Phase 6)

`done` means implemented and exercised on the owner's PC or by tests; it does not mean `verified`. Nothing is `verified` yet:
that needs the screenshot diffs and the manual checklist of [07](07-testing-and-parity.md) against the running Orbit 0.0.18.

Exercised by driving the real app (keyboard and mouse sent to a test window): ring, capture, streamed answer, replace in place,
clipboard restore, paste box, chat with streaming, Screenshot (clipboard and save), Settings in English and Arabic, the tutorial,
second launch opening Settings, and the installer, uninstaller and memory figures in `results/benchmarks.md`.

Built and covered by tests but **not exercised live** (they need a microphone, a speaker, real keys or an action on the PC that
should not be automated): hold-to-talk voice commands and chat dictation (F-53 to F-56), the three voice engines (F-50 to F-52),
Screen text on a real display (F-61: the OCR call was proven in Phase 0 and the picker with Screenshot), computer control
(F-70 to F-75: loop, guards and parsing are covered by 26 tests; the real mouse and keyboard were not let loose), and the
updater against a real release (F-86).

- F-05: live-checked in Stack with the mouse wheel change (#8) and at 150 and 200% Windows text size (#9).
- F-87: navigation and new windows are refused. Every permission request is denied, except the microphone on the hidden recorder
  page, which is granted without a prompt (live-checked: recording works in the app; with the same handler a test page gets the microphone and is refused the camera).
- F-83: six languages with Arabic and Persian right to left. Tables come from Orbit's `i18n.ts`, except `fa.json`, which was added by hand (#50).
- Differences from Orbit that remain: the privacy notice and the update question are plain Windows message boxes (Yes means restart
  now, No means later) instead of Orbit's styled dialogs; the installer is Orbit-RS's own (`Orbit-RS-Setup-<version>.exe`).

## 2.8 Linux status

Linux target (G-8): every row the same as on Windows, on X11 and on Wayland. The Windows status above is not changed by Linux work.
Status values as above. A Wayland cell that cannot reach `done` because the desktop gives no channel says `limited` and is listed in the README.

| ID | Feature | X11 | Wayland | Issues |
|---|---|---|---|---|
| F-01 | Tray app, single instance | done | done | #27 |
| F-02 | Global ring shortcut | done | done | #30, #35 |
| F-03 | Selection capture | done | done | #31, #37 |
| F-04 | Ring menu | done | done | #30, #36 |
| F-05 | Stack menu | done | done | #30, #36 |
| F-06 | Action ordering | done | done | #30 |
| F-07 | Result card | done | done | #34 |
| F-08 | Popup follow and auto-close | done | done | #34 |
| F-09 | Follow-up | done | done | #34 |
| F-10 | Copy | done | done | #31, #37 |
| F-11 | Replace in place | done | done | #31, #37 |
| F-12 | Close | done | done | #34 |
| F-13 | Paste box | done | done | #31 |
| F-14 | Pointer highlight | done | done | #30 |
| F-20 | Built-in actions | done | done | #34 |
| F-21 | Edit built-ins | done | done | #34 |
| F-22 | Custom actions | done | done | #34 |
| F-23 | Per-action provider and model | done | done | #34 |
| F-24 | Rewrite tone | done | done | #34 |
| F-25 | Translate target | done | done | #34 |
| F-30 | Anthropic | done | done | #34 |
| F-31 | Google Gemini | done | done | #34 |
| F-32 | OpenAI | done | done | #34 |
| F-33 | Ollama | done | done | #34 |
| F-34 | Test connection | done | done | #34 |
| F-35 | Key storage | done | done | #29 |
| F-36 | Dev key fallback | done | done | #34 |
| F-40 | Chat window | done | done | #34 |
| F-41 | Chat behavior | done | done | #34 |
| F-42 | Chat persistence | done | done | #34 |
| F-50 | Read aloud | done | done | #33 |
| F-51 | Translate and read | done | done | #33 |
| F-52 | TTS engines | done | done | #33 |
| F-53 | Voice commands | done | done | #33 |
| F-54 | Mic chip and recorder | done | done | #33 |
| F-55 | Read voice answers aloud | done | done | #33 |
| F-56 | Voice-first Esc | done | done | #33 |
| F-60 | Screenshot | done | done | #32, #37 |
| F-61 | Screen text | done | done | #32, #37 |
| F-70 | Trigger | done | todo | #38 |
| F-71 | Plan and approval | done | todo | #38 |
| F-72 | Execution loop | done | todo | #38 |
| F-73 | Safety | done | todo | #38 |
| F-74 | Gemini vision | done | todo | #38 |
| F-75 | Visuals | done | todo | #38 |
| F-80 | Settings window | done | done | #34 |
| F-81 | History | done | done | #34 |
| F-82 | First-run tutorial | done | done | #34 |
| F-83 | Interface languages | done | done | #34 |
| F-84 | Themes | done | done | #28 |
| F-85 | Start with Windows | done | done | #29 |
| F-86 | Update check | done | done | #29 |
| F-87 | Navigation and permission lock | done | done | #33 |
| F-88 | Logs | done | done | #29 |

Notes on the X11 column (Ubuntu 24.04, GNOME 46 on X11, live runs on 2026-12-15):

- Driven with real keys and clicks: ring, capture and focus in GNOME Text Editor, gedit, LibreOffice Writer, Firefox, Chrome, GNOME Terminal and xterm;
  replace in place in the first five; everything in F-01 to F-14, F-20 to F-24, F-36, F-40, F-41, F-60, F-61, F-80 to F-86.
- Voice, dictation, read aloud (F-50 to F-54) and computer control (F-70 to F-75) ran end to end with a virtual microphone, recorded
  sound output and a local stand-in for Gemini. Not run against the real Gemini, Anthropic or OpenAI services: that code is the same on both systems.
- Covered by tests only: F-25 beyond French, F-30 to F-32, the Gemini and OpenAI voices of F-52, F-55, the 7-day cleanup of F-81.
- Not checked: more than one monitor, KDE on X11, a real graphics card (the test desktop draws in software).
- F-03: a selected password is not read in Firefox or Chrome. Chrome and Electron apps publish it to every X11 program, so Orbit
  reads those only with Ctrl+C, which they refuse in a password box.
- F-73: Orbit refuses to type where it cannot tell what has the focus. xterm describes nothing to assistive programs, so computer
  control does not type there. In Firefox a page that had the focus before the run counts as protected if it holds a password box.
- F-35 without a keyring service: keys are not saved and Settings says so; a key from the environment (F-36) still works.

Notes on the Wayland column (Ubuntu 24.04, GNOME 46 on Wayland, live runs on 2026-12-16):

- Orbit's own windows run on XWayland, so they are placed, sized and drawn as on X11; the rest of each row is the X11 code.
- What Wayland changes, and how Orbit gets it: the global shortcuts become GNOME custom shortcuts that run `orbit --key <id>`
  (Settings, Keyboard lists them as "Orbit"); a see-through window gives the pointer's position and the ring's wheel and
  clicks; a 1-pixel window holds the keyboard while the ring, a card or Esc is active; Ctrl+C and Ctrl+V reach Wayland apps
  through GNOME's remote input; screenshots come from the Screenshot portal.
- Driven with real keys and clicks in gedit, GNOME Terminal and Chrome (native Wayland): ring at the pointer, wheel, keys, Esc,
  click away, capture, answer card, replace in place, typing while a card is open, paste box, chat, read aloud with the
  system voice, push to talk, Screenshot (F-60). A password box in Chrome gives the paste box, as on Windows.
- F-70 to F-75 (computer control) are `todo`: its mouse and keys use XTest, which reaches X11 apps only.
- Not checked: KDE and other Wayland desktops, Screen text (F-61) OCR on Wayland, fractional scaling, more than one monitor.
