# Orbit (Rust) - agent rules

- **Do not write implementation code until the owner says go.** The repo is in documentation phase. Docs, decisions and spikes only on request.
- Read documentation/02-feature-parity-spec.md and 08-roadmap.md before coding. One phase at a time. Do not start a phase before the previous exit criteria pass.
- Reference app: Orbit 0.0.18, `C:\Users\yessi\projects\ai-desktop-companion`, branch `origin/main` (the local checkout is stale and dirty; read with `git show origin/main:<path>`). Never edit that repo from here.
- Parity beats taste. Same features, shortcuts, defaults, prompts, strings, layout and timings. Any intended difference goes in documentation/01-vision-and-scope.md first.
- Stack: Rust workspace. Windows APIs through the `windows` crate. UI is WebView2 reusing Orbit's HTML/CSS (ADR-004, accepted). Output must be identical to Orbit 0.0.18: do not restyle; copy the UI files and change only the bridge.
- Pure logic lives in crates with no Windows or UI dependency (`orbit-core`), so it can be tested on any machine. Same rule Orbit followed with `*-core.ts`.
- Never commit API keys. Secrets go to Windows DPAPI.
- Never log selected text, transcripts, screenshots or keys.
- Replace-in-place only on an explicit user action (`Ctrl+Alt+V`). The card has no Replace button.
- Every overlay window must be non-activating. The source app keeps focus.
- No `unsafe` outside `orbit-win` and `orbit-ui-*` crates, and every `unsafe` block carries a one-line safety comment.
- `cargo fmt`, `cargo clippy -- -D warnings` and `cargo test` must pass before any commit.
- Layout: src/ knowledge/ data/ tests/ results/ METADATA/ scripts/ documentation/. No extra report files.
- Commits: one line, past tense, no co-author trailer: `<Action>: <What> (<Metrics>). <Details>.`
- Update README progress checkboxes and the status column in the parity spec when a feature lands.
- Never put placeholders or "to fill in" notes in docs.
- Code questions: `graphify query` first (graph in graphify-out/, gitignored). After code changes run `graphify update .` to refresh it.
