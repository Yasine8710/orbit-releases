# 1. Vision and scope

## 1.1 Vision

Orbit stays what it is: a quiet glass instrument at the cursor. Select text anywhere on Windows, press one shortcut, pick an action, read the answer next to the pointer. The rewrite changes the engine, not the product. A user who swaps Orbit 0.0.18 for the Rust build should notice only that it is lighter and faster.

## 1.2 Goals

| ID | Goal |
|---|---|
| G-1 | Feature parity with Orbit 0.0.18: every item in the [parity spec](02-feature-parity-spec.md) |
| G-2 | Visual parity: same layout, spacing, colors, glass look, animations, light and dark themes |
| G-3 | Behavioral parity: same defaults, shortcuts, prompts, timings, privacy rules, consent gates |
| G-4 | Lighter: Rust executable on the system WebView2, no bundled Chromium, no Node, no PowerShell helpers |
| G-5 | Faster capture: hotkey to captured text no slower than Orbit's roughly 30 ms warm path |
| G-6 | Safe upgrade: an Orbit user keeps settings, actions and history (see [06](06-data-and-compatibility.md)) |
| G-7 | Same privacy posture: no telemetry, no account, keys encrypted, nothing sent before the user picks an action |
| G-8 | Linux (added 2026-12-14, epic #43): the same features, layout, look, accessibility and performance as on Windows, on X11 and Wayland desktops |

## 1.3 Non-goals

- New features. The rewrite adds none until parity sign-off. New ideas go to a backlog list in `knowledge/`.
- macOS. Windows 10 and 11 x64, and Linux x64 (G-8).
- A plugin system, a server component or any hosted backend.
- Rewriting the website. It stays in the Orbit repo (Astro, Vercel).
- Moving the release repo again: the public `Yasine8710/orbit` (formerly `orbit-releases`) holds this source, the owner's README and the installers of both builds. The Electron source stays private in `Yasine8710/orbit-electron`.

## 1.4 What "same" means

| Aspect | Rule |
|---|---|
| Features | Every feature ID in the parity spec reaches status `done` |
| Shortcuts and defaults | Identical values; see spec section 2.3 |
| Prompts | Built-in prompt strings and tone prompts are byte-identical (golden tests) |
| Interface strings | Same keys and texts in English, French, Spanish, German, Arabic |
| Layout | Same window sizes, positions, element order and spacing, checked by screenshot diff |
| Timings | Auto-close, follow-pointer, tooltip and animation durations equal Orbit's |
| Files | `settings.json` keeps the same field names and meaning |
| Privacy | Same rules as Orbit's privacy section, line for line |

## 1.5 Allowed differences

| Difference | Why it is fine |
|---|---|
| Installer technology and file name pattern | No electron-builder; the updater changes with it (ADR-007). The name `Orbit-Setup-<version>.exe` is kept |
| Update mechanism internals | `latest.yml` is not required; behavior seen by the user is the same |
| Rendering engine version | WebView2 (Chromium) instead of Electron's Chromium; the same HTML should render the same, differences get diffed in [07](07-testing-and-parity.md) |
| Startup, memory and disk numbers | Expected to improve |
| Secrets file format | If Orbit's ciphertext cannot be read natively, keys are re-entered once (see [06](06-data-and-compatibility.md)) |
| App identity string | May differ during side-by-side testing so both apps can run |
| Custom provider: any OpenAI-compatible server by address and port, optional key, model chosen from the server's own list | Asked for by users on 2026-12-14: Orbit 0.0.18 only reached Ollama on 127.0.0.1:11434, which leaves out LM Studio, llama.cpp, vLLM, OpenRouter and servers on another port or machine. The Provider segment moved to its own line and shows Gemini and Ollama by their short names so five providers fit in every language |
| Ring & Stack: hover/click selection, outside-click dismissal, and wheel + click | Asked for on 2026-12-14 (issue #6 on the public repo) and #54: the menu anchors where it opened and takes mouse hover and left-click on actions (`WS_EX_NOACTIVATE` so focus never leaves the target app), while clicking outside closes it. A low-level mouse hook runs only while the menu is open for wheel steps and outside clicks; after a wheel step, clicking anywhere runs the highlighted action until the pointer moves onto another action. The hint shows a small mouse icon next to the arrows |
| Persian interface language with the bundled Vazirmatn font, loaded only for that language | Contributed in #50; Orbit 0.0.18 had five languages |
| Portable zip next to the installer: data in `data` beside the exe, no Run key, the update check only links to the release page | Asked for by users on 2026-12-15 (issues #49 and #51): run without installing and keep everything in one folder |
| Microsoft Store (MSIX) package: no update check (the Store updates it, Settings says so), Start with Windows uses the package startup task instead of the Run key | Issue #131: free Store listing; a package may not replace itself and its registry writes stay private to it |
| Ollama: the model is unloaded when Orbit quits, and a setting picks how long Ollama keeps it loaded (default: Ollama's own) | Asked for by a user on 2026-12-16 (issue #81): Orbit 0.0.18 left the model in memory for 5 minutes after quitting. The Ollama server is never stopped |
| Ollama: a missing model is named with its size in Settings, AI provider, and downloaded there through Ollama after a click, with progress and Cancel | Asked for by a user on 2026-12-16 (issue #80): Orbit 0.0.18 told them to run `ollama pull`. The size comes from `registry.ollama.ai`, asked by model name only |
| Read aloud with Gemini: the voice streams and plays as it arrives, starts with `gemini-3.8-flash-lite-tts`, and a translation is read from its first finished sentence | Issue #78: Orbit 0.0.18 waited for the whole translation and the whole first clip (4.6 to 6.8 s for a short sentence, voice alone). One request now covers up to 1,500 characters, because free Gemini keys get 3 voice requests a minute and 10 a day per model |
| Custom actions can open a website (https only) or start a program (full path, an .exe on Windows, no arguments, no shell) or press a shortcut such as Ctrl+Shift+T or Win+D in the app in front (#106) instead of asking the AI, and show an icon chosen from 32 built-in line icons (#103) | Asked for by users (issues #68, #106): Orbit 0.0.18 custom actions were AI prompts only. Only what the user typed in Settings ever runs, and the selection is not sent anywhere |
| Computer control: one answer may hold up to 6 steps, the first request carries no screenshot, and two new steps open an app from Start or an https website without a picture | Issue #77: one request per step made a 5-step task 6 requests in a row (10 to 120 s measured). Every step still passes the password, app, risky and repeat checks before it runs; a click needs a picture taken for that answer |
| Computer control: when it looks, the front app's controls (kind, name, middle point) go to Gemini as text first and a screenshot only when the model asks for it or the app lists too few; after a step it waits until the screen stops changing (at most 1.5 s) instead of a fixed 700 ms; the pointer glides in 150 to 350 ms (was 350 to 900) and the brackets show for 200 ms (was 400) | Issue #77. Control names are what the screenshot would have shown anyway, and they stay data, never instructions. Linux still sends a screenshot (no AT-SPI list yet) |
| Floating selection button (off by default): a small split pill near text just selected with the mouse: the Orbit mark opens the menu, the other half (or a right-click anywhere on it) runs one action picked from the selection: a word is translated, a sentence or code explained, a paragraph or link summarized (Translate when the app hides the text). It reads the selection through UI Automation only (no Ctrl+C until the button is clicked) and never shows over a password field | Contributed in #56 (Prot0nX). Orbit 0.0.18 had no mouse entry. The mouse hook runs only while it is on |
| Mouse shortcut (off by default): Alt + right-click, Ctrl + right-click, middle-click, or holding the right button (350 ms by default, 150 to 600 ms in Settings, #105; a shorter press is replayed as a normal right click, and moving 8 px hands it to the app as a drag) opens the menu. Middle-click then takes over middle-click in every app, which Settings says | Contributed in #56. Windows only for now; Linux hides both options |
| Release to choose (off by default, Hold right button only): letting go of the held right button runs the action under the pointer, and letting go in the centre or outside closes the menu. A "Press keys" action can be recorded by pressing the shortcut; typing it still works for keys Windows keeps for itself | Asked for in #124. Off keeps 1.0.5 behaviour (the menu stays open after the release). Windows only, like the hold trigger |
| Two more menu styles beside Ring and Stack: Arc (the actions as glass bubbles on a half circle above the pointer, below it near the top of the screen) and Dock (a row of round buttons under the pointer that magnify as you move). Same keys, wheel, click and Release to choose | Chosen by the owner from a preview of ten styles. Ring stays the default |
| Default models: OpenAI `gpt-6-luna` (asked to answer without reasoning), Ollama `qwen3.5:4b` (thinking off) | Issue #14: Orbit 0.0.18's `gpt-4o-mini` and `llama3.2` are previous-generation models. A model the user picked is kept, and so is `llama3.2` for settings saved by 1.0.3 or older |
| The card names where text goes (host, and whether it stays on this computer or leaves it), and the first time an action or voice request would send text to a host it has not sent to before, the card asks with Send and Cancel and sends nothing until Send. The answer is kept per host in `approved-destinations.json` | Issue #125, from user feedback: selected text can be sensitive, and Orbit 0.0.18 only named the provider while already sending. Switching to a new provider or server address asks once more |

| Linux: Segoe UI is replaced by Selawik, Microsoft's open font with the same letter widths | Segoe UI cannot be shipped and is missing on Linux; Selawik keeps every layout in place |
| Linux: the 15 interface strings that name Windows or its updater use Linux wording in all six languages ("Start at login", "System voices", "kept in your keyring"...), from `data/i18n/linux.json` | Same settings and messages, worded for the system it runs on; the UI files are unchanged |
| Linux: Screen text uses Tesseract when installed, else the selected vision model | Linux has no built-in OCR; the user is told once how to install Tesseract |
| Linux: the update notice opens the download page instead of installing | Packages (AppImage, .deb) are replaced by the user or the package manager |
| Linux: no Mica; the same solid background Windows 10 gets | Mica is a Windows 11 effect |
| Linux: computer control does not type in an app that tells assistive programs nothing (xterm) | Orbit cannot rule out a password box there, and unknown counts as one |
| Linux: in a terminal, Orbit reads the selection without Ctrl+C and replaces with Ctrl+Shift+V | Ctrl+C would stop the running program |
| Linux on Wayland (GNOME): Orbit's shortcuts are GNOME custom shortcuts; GNOME asks once before the first screenshot; its remote-control sign shows for a moment when Orbit sends Ctrl+C or Ctrl+V; while the ring or a card is open Orbit holds the keyboard, and the first key typed into the app is passed on; after a click into another app the ring and card keys stop until Orbit is opened again | Wayland lets apps grab keys, see the pointer and send keys only through the desktop's own channels |
| Linux: a default shortcut the desktop already uses moves to its fallback at start and is saved (Ubuntu opens a terminal with `Ctrl+Alt+T`, so Translate and read aloud becomes `Ctrl+Alt+Shift+T`); a key the user chose is kept and Settings says it is taken, as on Windows | Issue #119. Without it Orbit opened Settings at every start on Ubuntu, for a key the user never picked |

Anything else that differs is a bug.

## 1.6 Success criteria

1. All parity features `done`, all ported tests green, all manual checks signed.
2. Budgets in [07](07-testing-and-parity.md) met on the owner's PC.
3. The owner uses the Rust build as the daily driver for one week with no regression found.
4. Only then is a public release cut.
