<p align="center">
  <img src="media/readme/banner.png" width="100%" alt="Orbit. Your AI, on any text you select in Windows. Beside it, Orbit's ring of actions is open at the pointer.">
</p>

<p align="center">
  <a href="../../releases/latest"><img src="media/readme/download-button.svg" width="340" alt="Download Orbit for Windows"></a>
</p>

<p align="center">
  <a href="../../releases/latest"><img height="32" src="https://img.shields.io/badge/dynamic/regex?url=https%3A%2F%2Fgithub.com%2FYasine8710%2Forbit%2Freleases%2Flatest&search=Release%20Orbit%20(%5B0-9.%5D%2B)&replace=%241&label=version&labelColor=12151c&color=2a62d0&style=for-the-badge" alt="Current version"></a>
  <a href="../../releases"><img height="32" src="https://img.shields.io/github/downloads/Yasine8710/orbit/total?label=downloads&labelColor=12151c&color=2a62d0&style=for-the-badge" alt="Total downloads"></a>
  <a href="../../stargazers"><img height="32" src="https://img.shields.io/github/stars/Yasine8710/orbit?label=stars&labelColor=12151c&color=2a62d0&style=for-the-badge" alt="GitHub stars"></a>
  <a href="https://orbit-sandy-two-36.vercel.app"><img height="32" src="https://img.shields.io/badge/website-visit-2a62d0?labelColor=12151c&style=for-the-badge" alt="Orbit website"></a>
</p>

Orbit is a small Windows app that puts AI at your cursor. Select some text in any app, press **Ctrl + Alt + Space**, and choose what to do with it. The answer shows up next to your pointer, so you never switch windows.

It is free and open source, and it needs no account.

<p align="center">
  <a href="https://orbit-sandy-two-36.vercel.app/#tour"><img src="media/orbit-demo.gif" width="100%" alt="Orbit in use: text is selected, the ring opens, and the answer appears beside it"></a>
  <br>
  <a href="https://orbit-sandy-two-36.vercel.app/#tour"><b>Watch the full video</b></a> (2 minutes, with sound)
</p>

## What you can use it for

<table>
  <tr>
    <td width="36%"><b>Read another language</b><br><br>Translate any text into one of 111 languages.</td>
    <td><img src="media/screenshots/translate-arabic.webp" alt="An English paragraph translated into Arabic in Orbit's answer card"></td>
  </tr>
  <tr>
    <td><b>Understand something hard</b><br><br>Get a plain explanation, a summary or a few examples.</td>
    <td><img src="media/screenshots/step-answer.webp" alt="Orbit explaining a technical sentence in simple words"></td>
  </tr>
  <tr>
    <td><b>Clean up your writing</b><br><br>Fix mistakes or rewrite a sentence. Press <b>Ctrl + Alt + V</b> to put the new text in place of the old.</td>
    <td><img src="media/screenshots/fix-before.webp" alt="Orbit correcting the spelling of a selected sentence"></td>
  </tr>
  <tr>
    <td><b>Grab text you can't select</b><br><br>Drag over an image or a video and Orbit reads the words in it.</td>
    <td><img src="media/screenshots/ocr-drag.webp" alt="Dragging a box over text on the screen"></td>
  </tr>
  <tr>
    <td><b>Just ask</b><br><br>Press <b>Alt + Q</b> for a normal chat window.</td>
    <td><img src="media/screenshots/chat.webp" alt="Orbit's chat window"></td>
  </tr>
</table>

You can also add your own actions, talk to Orbit, and have answers read aloud.

## Get started

1. [Download Orbit](../../releases/latest) and open the installer. It is under 5 MB and works on Windows 10 and 11 (64-bit).
2. Double-click the Orbit icon next to the clock, go to **AI provider**, and connect your AI.
3. Select some text and press **Ctrl + Alt + Space**.

> [!NOTE]
> Windows may say it "protected your PC", because the installer is not signed yet. Click **More info**, then **Run anyway**.

## Choose your AI

Orbit is free, but it needs an AI to talk to. You have two options:

| | What you need | Where your text goes |
|---|---|---|
| **Online** | An API key from Google Gemini, OpenAI or Anthropic. They may charge you for use. | Only to the one you chose |
| **On your PC** | [Ollama](https://ollama.com), free and without a key | Nowhere, it stays on your PC |

Using LM Studio, OpenRouter or another OpenAI-compatible server? Choose **Custom** and enter its address.

## Shortcuts

| Keys | What they do |
|---|---|
| **Ctrl + Alt + Space** | Open Orbit on the selected text |
| **Ctrl + Alt + C** | Copy the answer |
| **Ctrl + Alt + V** | Replace your text with the answer |
| **Ctrl + Alt + F** | Ask a follow-up question |
| **Ctrl + Alt + T** | Translate and read it aloud |
| **Ctrl + Alt + R** | Read the selected text aloud |
| **Alt + Q** | Open the chat |
| **Esc** | Close |

You can change the shortcuts in Settings.

## Privacy

- Your text is sent only when you choose an action, and only to the AI you picked.
- Your API key is encrypted on your PC.
- There is no account and no tracking.

<details>
<summary>All the privacy details</summary>

- **Clipboard:** Orbit briefly copies your selection to read it, then puts your clipboard back. A clipboard manager may record that copy.
- **Screen text and screenshots:** these look at your screen only when you pick them, and the picture is never sent anywhere.
- **Voice:** off until you turn it on. The microphone is open only while you hold the shortcut. The audio goes to Google Gemini to become text, and Orbit does not store it. Online read-aloud voices send the spoken text to Google or OpenAI.
- **Computer control:** experimental and off by default. It sends a picture of your screen to Google Gemini at every step. Password fields are refused.
- **History:** off by default. If you turn it on, results stay on your PC for 7 days.
- **Updates:** Orbit checks this repository once a day for a new version. It sends nothing about you, and you can turn it off in Settings.

</details>

## Questions

<details>
<summary>Nothing happens when I press the shortcut</summary>
<br>
Select some text first. Orbit also can't read text in apps that run as administrator.
</details>

<details>
<summary>Which languages is Orbit itself in?</summary>
<br>
English, French, Spanish, German and Arabic. Persian comes with the next release.
</details>

<details>
<summary>Is there a version without an installer?</summary>
<br>
Yes, starting with the next release: a portable zip you unzip and run.
</details>

<details>
<summary>How do I update from 0.0.18?</summary>
<br>
That version can't update to this one by itself. Uninstall it in Windows' <b>Apps &amp; features</b>, then install the new one. Later versions tell you when an update is ready.
</details>

<details>
<summary>How do I build it from source?</summary>
<br>

You need Windows 10 or 11 and Rust (MSVC).

```
cd src
cargo test --workspace
cargo build --release -p orbit-app
cargo build --release -p orbit-setup
```

The installer lands in `src/target/release/Orbit-RS-Setup.exe`. For the portable zip, run `python scripts/portable_zip.py` from the repository root after building `orbit-app`. See the [documentation](documentation/) for how it works inside.

</details>

Found a bug or have an idea? [Open an issue](../../issues). If you like Orbit, a star helps other people find it.

<sub>[Website](https://orbit-sandy-two-36.vercel.app) · [MIT license](LICENSE)</sub>
