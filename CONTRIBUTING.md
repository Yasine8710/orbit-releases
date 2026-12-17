# Contributing to Orbit

Thanks for helping. Bug reports, translations, docs and code are all welcome, and you don't need to know Rust for the first three.

## Report a bug or suggest an idea

[Open an issue](../../issues). For a bug, include:

- your Orbit version, and your Windows version or Linux distro (on Linux, also X11 or Wayland)
- the app you were using and the AI provider you chose
- what you did, what you expected and what happened

Remove API keys and private text from screenshots first.

## Pick something to work on

Look for [`good first issue`](../../labels/good%20first%20issue) or [`help wanted`](../../labels/help%20wanted), and comment on the issue so nobody does the same work twice. For a new feature or a change to how Orbit looks, open an issue and wait for a reply before you write code. Small fixes can go straight to a pull request.

## Improve a translation

The menus are in `data/i18n/`, one file per language. Each entry is a pair: the English text, then the translation. Change only the second part, and keep placeholders such as `{key}` or `{version}` as they are. Linux-only wording is in `data/i18n/linux.json`.

For a new language, open an issue first: it also needs a few lines of code in `src/crates/orbit-core/src/i18n.rs`.

## Set up

Install [Rust](https://rustup.rs) (stable).

- **Windows 10 or 11:** use the MSVC toolchain.
- **Ubuntu or Debian:**

  ```
  sudo apt-get install build-essential pkg-config libwebkit2gtk-4.1-dev libgtk-3-dev libayatana-appindicator3-dev libxdo-dev
  ```

Fork the repository, clone your fork, then quit Orbit if it is already running and start your build:

```
cd src
cargo run -p orbit-app
```

Your build uses the same settings as an installed Orbit. To keep them apart, set the `ORBIT_RS_DATA` environment variable to an empty folder.

## Find your way around

| Folder | What is in it |
|---|---|
| `src/crates/orbit-core` | Logic with no system or UI code: actions, prompts, settings, languages |
| `src/crates/orbit-providers` | Gemini, OpenAI, Anthropic, Ollama and custom servers |
| `src/crates/orbit-win`, `orbit-linux` | Clipboard, keys and text selection on each system |
| `src/crates/orbit-app` | The app: windows, tray and shortcuts |
| `src/crates/orbit-agent` | Computer control |
| `src/crates/orbit-setup` | The Windows installer |
| `src/ui` | The ring, the chat and the other windows, in HTML, CSS and JavaScript |

The [architecture page](documentation/03-architecture.md) explains how they fit together.

## Rules that protect users

- Never commit an API key, and never log keys, selected text, transcripts or screenshots.
- Orbit replaces someone's text only when they ask for it.
- Orbit's overlay windows must not take focus from the app the person is using.
- A Linux change must not change how Windows behaves.
- Use `unsafe` only for system calls, with a one-line comment saying why it is safe.

## Send a pull request

1. Make a branch from `main`, with one change per pull request.
2. Add a test when you change logic. For a bug, add one that fails without your fix.
3. Run these from `src/`. All three must pass:

   ```
   cargo fmt --all -- --check
   cargo clippy --workspace --all-targets -- -D warnings
   cargo test --workspace
   ```

   Checks don't run automatically on pull requests yet, so say in the description that you ran them, and on which system.
4. Say what changed and how you tested it. Add a screenshot if it is visible, and link the issue.

By contributing, you agree that your work is released under the [MIT license](LICENSE).
