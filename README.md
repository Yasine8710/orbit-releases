<p align="center">
  <a href="../../releases/latest"><img src="media/readme/banner.png" width="100%" alt="Orbit: an AI helper that lives at your cursor. Text is selected in an article and Orbit's ring of actions is open at the pointer, with Translate chosen."></a>
</p>

<p align="center">
  <a href="../../releases/latest"><img src="media/readme/download-button.svg" width="380" alt="Download Orbit for Windows"></a>
</p>

<p align="center">
  Download <b>Orbit-RS-Setup</b> from the latest release, open it, done.<br>
  <sub>No account. No tracking. Bring your own AI, or run one offline.</sub>
</p>

<p align="center">
  <a href="../../releases"><img width="257" src="https://img.shields.io/github/downloads/Yasine8710/orbit/total?label=downloads&color=2a62d0&style=for-the-badge" alt="Total downloads, all versions"></a>
  &nbsp;
  <a href="../../stargazers"><img width="205" src="https://img.shields.io/github/stars/Yasine8710/orbit?label=stars&color=f5b301&style=for-the-badge&logo=github&logoColor=white" alt="GitHub stars"></a>
  <br>
  <sub>Join everyone who already uses Orbit. A ⭐ helps other people find it.</sub>
</p>

<p align="center">
  <a href="../../releases/latest"><img src="https://img.shields.io/github/v/release/Yasine8710/orbit?label=version&color=1F44D6&style=flat-square" alt="Latest version"></a>
  <img src="https://img.shields.io/badge/Windows-10%20%2F%2011-0C1430?style=flat-square" alt="Windows 10 and 11">
  <img src="https://img.shields.io/badge/price-free-0C1430?style=flat-square" alt="Free">
  <img src="https://img.shields.io/badge/license-MIT-0C1430?style=flat-square" alt="MIT license">
</p>

<p align="center">
  <a href="#-what-is-orbit">What is it</a> ·
  <a href="media/orbit-explainer.mp4">2-min video</a> ·
  <a href="#-what-it-can-do">Features</a> ·
  <a href="#-your-ai-your-choice">AI providers</a> ·
  <a href="#-shortcuts">Shortcuts</a> ·
  <a href="#-install">Install</a> ·
  <a href="#-privacy">Privacy</a> ·
  <a href="#-questions">FAQ</a> ·
  <a href="https://orbit-sandy-two-36.vercel.app">Website</a>
</p>

<p align="center">
  <a href="media/orbit-explainer.mp4"><img src="media/orbit-demo.gif" width="760" alt="Orbit in action: select text, open the ring, get the answer, fix in place, chat, voice, screen text"></a>
</p>

<p align="center"><a href="media/orbit-explainer.mp4"><b>▶ Watch the 2-minute tour</b></a>: every feature, narrated.</p>

---

## 💡 What is Orbit?

You're reading an email in French. A stack trace you don't get. A sentence you wrote that sounds off. Normally you copy it, open a browser tab, paste it into a chatbot, wait, copy the answer, switch back.

**Orbit skips all of that.** Select the text where it already is, press **Ctrl+Alt+Space**, and a ring of actions opens right at your pointer: translate, explain, rewrite, fix, summarize and more. The answer streams into a small card beside it. Copy it, put it in place of your selection, or ask a follow-up. You never leave the app you were in.

> [!TIP]
> **Now built in Rust.** Orbit 1.0 is a full rewrite: one small native exe whose windows are drawn by the WebView2 already in Windows. No bundled Chromium, no Node. The installer went from **122 MB to 4.6 MB**, with the same features, shortcuts and settings.

## ✨ What it can do

<table>
  <tr>
    <td width="50%" valign="top"><img src="media/screenshots/step-ring.webp" alt="The ring of actions opens at the pointer"></td>
    <td width="50%" valign="top"><img src="media/screenshots/step-answer.webp" alt="The answer streams in beside the pointer"></td>
  </tr>
  <tr>
    <td valign="top"><b>A ring at your pointer</b><br>Eight built-in actions: Translate, Explain, Examples, Synonyms, Rewrite, Summarize, Fix, Simplify. The best ones come first, depending on whether you picked a word, a sentence, code or a link. Pick by hovering and clicking, or with <code>1</code>–<code>9</code>, the arrows, or the mouse wheel.</td>
    <td valign="top"><b>Answers right where you look</b><br>The reply streams into a card next to your pointer. Copy it with <code>Ctrl+Alt+C</code>, or ask a follow-up with <code>Ctrl+Alt+F</code>.</td>
  </tr>
  <tr>
    <td width="50%" valign="top"><img src="media/screenshots/fix-before.webp" alt="Fix suggests the corrected sentence"></td>
    <td width="50%" valign="top"><img src="media/screenshots/translate-arabic.webp" alt="Translate into 111 languages, right to left included"></td>
  </tr>
  <tr>
    <td valign="top"><b>Fix it in place</b><br>Fix a typo-filled sentence, then press <code>Ctrl+Alt+V</code> to swap it in for your selection. Orbit only replaces text when you press it.</td>
    <td valign="top"><b>111 languages</b><br>Translate anything, right to left included. <code>Ctrl+Alt+T</code> translates into your language and reads it aloud.</td>
  </tr>
  <tr>
    <td width="50%" valign="top"><img src="media/screenshots/chat.webp" alt="The chat window"></td>
    <td width="50%" valign="top"><img src="media/screenshots/ocr-drag.webp" alt="Screen text: drag over any text on screen"></td>
  </tr>
  <tr>
    <td valign="top"><b>A chat when you need more</b><br><code>Alt+Q</code> opens a full chat with the provider you already set. It keeps nothing on disk.</td>
    <td valign="top"><b>Text you can't select</b><br><i>Screen text</i> reads any area you drag over, with the OCR built into Windows, then opens the ring on it. <i>Screenshot</i> copies the area to the clipboard.</td>
  </tr>
</table>

**Also inside:**

- 🛠️ **Your own actions.** Rename, edit or delete any default, and add up to 4 of your own in plain words, like *"Reply politely and keep it under 50 words"*. Each action can use its own provider and model.
- 🎙️ **Voice (optional).** Hold `Ctrl+Alt+M` and say what you need. Answers can be read aloud with Gemini, OpenAI or the offline Windows voices.
- 🖱️ **Computer control (experimental, off by default).** Hold `Ctrl+Alt+A`, say *"open Notepad and type hello"*, approve the plan, and Orbit drives your mouse and keyboard. `Esc` stops it at any time.
- 🎯 **Two menu looks.** **Ring** around your pointer, or **Stack**, a list beside it.
- 🌗 **Light and dark themes** that follow Windows. Menus in English, French, Spanish, German, Arabic and Persian.
- 🕓 **History (optional, off by default).** Keeps recent results on your PC for 7 days, then deletes them.

<details>
<summary><b>More screenshots</b></summary>
<br>
<table>
<tr><td width="50%" valign="top"><img src="media/screenshots/followup.webp" alt="Follow up on the answer"><br><sub><code>Ctrl+Alt+F</code>: a follow-up on the answer</sub></td><td width="50%" valign="top"><img src="media/screenshots/voice-chip.webp" alt="Voice commands: Listening while the shortcut is held"><br><sub>Voice commands, only while you hold the keys</sub></td></tr>
<tr><td width="50%" valign="top"><img src="media/screenshots/screen-text-ring.webp" alt="The ring with all 10 entries"><br><sub>The ring with all 10 entries</sub></td><td width="50%" valign="top"><img src="media/screenshots/computer-control-plan.webp" alt="Computer control, experimental: the plan to approve"><br><sub>Computer control (experimental): approve the plan with Enter</sub></td></tr>
<tr><td width="50%" valign="top"><img src="media/screenshots/settings-ai.webp" alt="AI provider settings"><br><sub>AI provider settings</sub></td><td width="50%" valign="top"><img src="media/screenshots/settings-general.webp" alt="General settings"><br><sub>General settings</sub></td></tr>
</table>
</details>

## 🧠 Your AI, your choice

Orbit is free. It talks to the AI you pick, with your own key, or to a model on your own PC.

| Provider | What you need | Leaves your PC? |
|---|---|---|
| **Anthropic**, **Google Gemini**, **OpenAI** | Your API key | Yes, to that provider only |
| **Ollama** | A local model, no key | No |
| **Custom** (LM Studio, llama.cpp, vLLM, OpenRouter, any OpenAI-compatible server) | The server address, key optional | Only to the address you entered |

Settings → **AI provider** → pick one → **Test connection**. For Custom, enter the address (for example `http://localhost:1234/v1`, or `https://openrouter.ai/api/v1` with your OpenRouter key), press **Load models** and pick one.

## ⚡ Shortcuts

| What | Keys |
|---|---|
| Open the ring for the selected text | **Ctrl + Alt + Space** |
| Pick an action | Hover + **click**, **1** to **9**, arrows + **Enter**, or mouse wheel + click |
| Follow up on the answer | **Ctrl + Alt + F** |
| Copy the answer | **Ctrl + Alt + C** |
| Replace your selection with the answer | **Ctrl + Alt + V** |
| Close the answer | **Ctrl + Alt + D** or **Esc** |
| Read the selection aloud (again or **Esc** to stop) | **Ctrl + Alt + R** |
| Translate into your language, then read it aloud | **Ctrl + Alt + T** |
| Open the chat | **Alt + Q** |
| Voice commands (optional, off by default) | hold **Ctrl + Alt + M** |
| Computer control (experimental, off by default) | hold **Ctrl + Alt + A** |

Every shortcut can be changed in Settings.

## 📥 Install

1. **[Download the latest installer](../../releases/latest)**: `Orbit-RS-Setup-<version>.exe`, under 5 MB.
2. Open it. Add `/S` to install silently.
3. Orbit lives in the system tray, bottom right next to the clock. The first launch shows a short tour; replay it any time from the tray menu or Settings, About.
4. Open Settings from the tray icon, add your AI (see [above](#-your-ai-your-choice)), select some text and press **Ctrl+Alt+Space**.

> [!NOTE]
> **Windows says "Windows protected your PC"?** The installer isn't code-signed yet. Click **More info**, then **Run anyway**.

**Prefer no installer?** Download `Orbit-Portable-<version>.zip` from the [same page](../../releases/latest), unzip it anywhere and run `orbit.exe`. Settings, history and keys stay in its `data` folder. Keys are encrypted for your Windows account, so enter them again on another PC. *Start with Windows* is off in this version, and it needs the WebView2 runtime (already in Windows 11 and most Windows 10).

**Works on:** Windows 10 and 11, 64-bit.

**Updating:** Orbit tells you when a new version is out, downloads it in the background, then asks whether to restart now or later. Later installs when you quit Orbit. The portable version only links to the new release: quit Orbit and replace `orbit.exe`. Turn off *Check for updates* in Settings to stop all update traffic.

**Coming from Orbit 0.0.18?** That build doesn't offer this update. Uninstall it in *Apps & features*, then install the new one. Same shortcuts.

**Uninstall:** *Apps & features* → Orbit → Uninstall. Your settings are kept in case you come back. Portable: quit Orbit and delete its folder.

## 🔒 Privacy

- **Nothing is sent until you pick an action.** The text goes only to the provider you chose. With Ollama it never leaves your PC; with Custom, only to the address you entered.
- **Your API key is encrypted** on your PC with Windows data protection, and sent only to the provider you picked.
- **No account, no tracking.** Orbit's logs never contain your text.
- **Clipboard:** Orbit briefly copies your selection to read it, then restores your clipboard. A clipboard manager may record that copy.
- **Screen tools** look at the screen only when you pick them. The picture is never sent anywhere.
- **Voice** is off until you turn it on. The mic is open only while you hold the shortcut; that audio goes to Google Gemini to become text and is never recorded or stored. Cloud read-aloud voices send the spoken text to Google or OpenAI.
- **Computer control** sends a screenshot of your screen to Google Gemini at every step, so use it only when you're comfortable with that. Password fields are refused.
- **Update check:** once a day Orbit asks this repository for the latest release number. It sends nothing about you, and you can turn it off in Settings, General.

## ❓ Questions

<details>
<summary><b>Is it really free?</b></summary>
<br>
Yes, and MIT-licensed. Anthropic, Gemini and OpenAI may charge for API use on your own key. Ollama and other local models cost nothing.
</details>

<details>
<summary><b>Can it work fully offline?</b></summary>
<br>
Yes. Choose <b>Ollama</b>, or <b>Custom</b> with a local server such as LM Studio or llama.cpp. Screen text uses the OCR built into Windows, and the Windows voices read aloud offline.
</details>

<details>
<summary><b>Will it change my text without asking?</b></summary>
<br>
No. Orbit only replaces your selection when you press <b>Ctrl + Alt + V</b>. The answer card has no Replace button on purpose.
</details>

<details>
<summary><b>It does nothing in one app. Why?</b></summary>
<br>
Orbit can't read text inside windows running as administrator. Everywhere else, select some text first, then press <b>Ctrl + Alt + Space</b>.
</details>

<details>
<summary><b>Which version do I have?</b></summary>
<br>
Settings → About. Mention it when you open an <a href="../../issues">issue</a>.
</details>

<details>
<summary><b>Is everything translated?</b></summary>
<br>
Menus are in English, French, Spanish, German, Arabic and Persian. Some error messages and screen-reader labels stay in English.
</details>

## 🛠️ Build from source

This repository holds Orbit's Rust source. You need Windows 10 or 11 and a Rust toolchain (MSVC).

```
cd src
cargo test --workspace
cargo build --release -p orbit-app
cargo build --release -p orbit-setup
```

The installer lands in `src/target/release/Orbit-RS-Setup.exe`. For the portable zip, run `python scripts/portable_zip.py` from the repository root after building `orbit-app`. Engineering docs are in [documentation/](documentation/README.md), rules for contributors in [CLAUDE.md](CLAUDE.md).

## 💬 Help and feedback

Something not working, or an idea for a new action? Open an [issue](../../issues) and say which Orbit version you have (Settings, About). A ⭐ helps other people find Orbit.

---

<p align="center">
  <a href="https://orbit-sandy-two-36.vercel.app"><img src="media/readme/footer.svg" width="640" alt="Orbit: your text, your AI, right at your cursor."></a>
</p>

<p align="center"><sub>MIT license · made for Windows · <a href="https://orbit-sandy-two-36.vercel.app">orbit website</a></sub></p>
