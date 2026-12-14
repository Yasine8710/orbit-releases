# Custom OpenAI-compatible provider Implementation Plan

> **For agentic workers:** REQUIRED SUB-SKILL: Use superpowers:subagent-driven-development (recommended) or superpowers:executing-plans to implement this plan task-by-task. Steps use checkbox (`- [ ]`) syntax for tracking.

**Goal:** Let Orbit talk to any OpenAI-compatible server (LM Studio, llama.cpp server, vLLM, Ollama's `/v1`, a box on the LAN): the user types the server address, optionally a key, loads the server's model list and picks one. Ships as Orbit 1.0.1.

**Architecture:** A fifth provider `custom` reuses the existing OpenAI adapter in a "compatible" mode (optional key, `max_tokens`, local-model timeout, base URL + `/chat/completions`). A new `list_models` call reads `GET {base}/models`. Settings gains one field, `customUrl`, validated and normalized in `orbit-core`. The Settings page shows an address row, a Load models button that fills a model picker, and a privacy note when the address is not on this PC.

**Tech Stack:** Rust workspace (`orbit-core`, `orbit-providers`, `orbit-app`), reqwest 0.12, serde_json, regex; Settings page is plain HTML/JS over WebView2 (`src/ui/settings/settings.html`, `src/ui/bridge.js`); i18n tables in `data/i18n/*.json`.

**Origin:** Reddit comment on the 1.0.0 post (2026-12-14): "Not everyone uses ollama, not everyone uses the same IP address and port... an 'OpenAI compatible' mode where you can enter the network address and port yourself, and the ability to select the model after a successful connection."

---

## Facts this plan relies on (checked on origin/main 81c9670)

- Providers are built in one place: `build_provider` in `src/crates/orbit-app/src/pipeline.rs:145`. Every action, chat, voice and test call goes through it (callers at lines 225, 312, 372, 438, 509, 554).
- Ollama is fixed to `http://127.0.0.1:11434` (`ollama.rs:9`) and refuses non-loopback addresses on purpose. Ollama stays unchanged.
- `OpenAi` (`orbit-providers/src/openai.rs`) already takes a URL (`with_url`), streams SSE, and maps HTTP errors. It requires a key, sends `max_completion_tokens` (older local servers expect `max_tokens`) and times out after 30 s (local models need longer; Ollama uses 120 s).
- Model names are limited to `^[A-Za-z0-9._:\-]{1,80}$` (`settings.rs:181`) and the same rule is hand-copied in `settings_ipc.rs:189-194`. Local servers use ids like `meta-llama/Llama-3.1-8B-Instruct` and `lmstudio-community/...`, so `/` must be allowed and the length raised.
- Keys are stored per provider id through `settings-key-set` (`settings_ipc.rs:166`), which accepts any id in `PROVIDERS`, so a `custom` key works with no new storage code. `Store::key("custom")` also reads `CUSTOM_API_KEY` in dev.
- The Settings page is translated by `bridge.js` walking the DOM against `data/i18n/<lang>.json` (exact strings). The test `every_language_loads_with_the_same_size_tables` (`orbit-core/src/i18n.rs`) pins 291 exact rows and 29 patterns.
- Commits: one line, past tense, no co-author trailer (repo CLAUDE.md). `cargo fmt`, `cargo clippy -- -D warnings`, `cargo test` must pass before each commit.

## Files

| File | Change |
|---|---|
| `src/crates/orbit-core/src/settings.rs` | `ProviderId::Custom`, 5th `PROVIDERS` entry, `custom_url` field, `normalize_custom_url`, `valid_model`, wider model rule |
| `src/crates/orbit-providers/src/openai.rs` | compatible mode, `list_models` |
| `src/crates/orbit-providers/src/testutil.rs` | `serve_capture` helper (records raw requests) |
| `src/crates/orbit-app/src/pipeline.rs` | `ProviderId::Custom` arm in `build_provider` |
| `src/crates/orbit-app/src/settings_ipc.rs` | `settings-models` channel, model check via `valid_model` |
| `src/ui/bridge.js` | `listModels` |
| `src/ui/settings/settings.html` | address row, Load models, model picker, notes, save/load of `customUrl` |
| `data/i18n/{fr,es,de,ar}.json` | 15 new strings each |
| `src/crates/orbit-core/src/i18n.rs` | table size 291 -> 306 |
| `scripts/mock_openai_server.py` | local OpenAI-compatible stand-in for the live check |
| `README.md`, `documentation/01-vision-and-scope.md` | feature line, intended difference |
| `src/crates/orbit-app/Cargo.toml`, `src/crates/orbit-setup/Cargo.toml` | 1.0.1 |

---

### Task 1: Settings: the custom provider, its address and wider model names

**Files:**
- Modify: `src/crates/orbit-core/src/settings.rs`

- [ ] **Step 1: Write the failing tests** (append inside the existing `#[cfg(test)] mod tests` in `settings.rs`)

```rust
    #[test]
    fn custom_provider_is_known_and_has_no_default_model() {
        assert!(provider_known("custom"));
        assert_eq!(default_model(ProviderId::Custom), "");
        let mut v = serde_json::to_value(Settings::default()).unwrap();
        v["provider"] = json!("custom");
        v["customUrl"] = json!("http://localhost:1234/v1/");
        let s = validate_settings(&v).unwrap();
        assert_eq!(s.provider, ProviderId::Custom);
        assert_eq!(s.custom_url, "http://localhost:1234/v1");
    }

    #[test]
    fn custom_url_is_normalized_or_refused() {
        for (raw, want) in [
            ("", ""),
            ("  http://localhost:1234/v1  ", "http://localhost:1234/v1"),
            ("http://192.168.1.5:8080/v1/", "http://192.168.1.5:8080/v1"),
            ("https://ai.example.com/v1/chat/completions", "https://ai.example.com/v1"),
            ("http://[::1]:11434/v1", "http://[::1]:11434/v1"),
            ("http://127.0.0.1:8000", "http://127.0.0.1:8000"),
        ] {
            assert_eq!(normalize_custom_url(raw).unwrap(), want, "{raw}");
        }
        for bad in ["localhost:1234", "ftp://x/v1", "http://a b/v1", "http://", "http://x/v1?key=1", "javascript:alert(1)"] {
            assert!(normalize_custom_url(bad).is_err(), "{bad}");
        }
        assert!(normalize_custom_url(&format!("http://x/{}", "a".repeat(300))).is_err());
    }

    #[test]
    fn model_names_allow_slashes_and_long_ids() {
        for ok in ["llama3.2", "qwen2.5:7b-instruct-q4_K_M", "meta-llama/Llama-3.1-8B-Instruct", "org/model@rev+1"] {
            assert!(valid_model(ok), "{ok}");
        }
        assert!(valid_model(&"a".repeat(200)));
        let too_long = "a".repeat(201);
        for bad in ["", "a b", "x\"y", too_long.as_str()] {
            assert!(!valid_model(bad), "{bad}");
        }
        let mut v = serde_json::to_value(Settings::default()).unwrap();
        v["model"] = json!("meta-llama/Llama-3.1-8B-Instruct");
        assert!(validate_settings(&v).is_ok());
    }
```

- [ ] **Step 2: Run them to see them fail**

Run: `cd src && cargo test -p orbit-core settings::tests::custom 2>&1 | tail -5`
Expected: compile errors (`ProviderId::Custom`, `normalize_custom_url`, `valid_model`, `custom_url` not found).

- [ ] **Step 3: Implement**

In the `ProviderId` enum add the variant after `Ollama`:

```rust
    Ollama,
    Custom,
```

Replace `pub const PROVIDERS: [ProviderInfo; 4] = [` with `pub const PROVIDERS: [ProviderInfo; 5] = [` and add as the last entry:

```rust
    ProviderInfo {
        id: "custom",
        label: "Custom",
        default_model: "",
        keyless: false,
    },
```

In `struct Settings`, after `pub model: String,` add:

```rust
    /// Base address of an OpenAI-compatible server for the Custom provider, for example `http://localhost:1234/v1`.
    pub custom_url: String,
```

In `impl Default for Settings`, after `model: String::new(),` add `custom_url: String::new(),`.

In `struct Re` add a field `custom_url: Regex,` and in `re()` change the model rule and add the address rule:

```rust
        model: Regex::new(r"^[A-Za-z0-9._:/@+\-]{1,200}$").unwrap(),
        custom_url: Regex::new(r"^https?://(?:\[[0-9A-Fa-f:.]+\]|[A-Za-z0-9](?:[A-Za-z0-9.\-]*[A-Za-z0-9])?)(?::\d{1,5})?(?:/[A-Za-z0-9._~%\-/]*)?$").unwrap(),
```

Add next to `validate_key`:

```rust
/// A model id as providers write them (`llama3.2`, `qwen2.5:7b`, `meta-llama/Llama-3.1-8B-Instruct`).
pub fn valid_model(m: &str) -> bool {
    re().model.is_match(m)
}

/// An OpenAI-compatible server address: http or https, a host, an optional port and path, no query. Returned without
/// a trailing slash or a pasted `/chat/completions`, so `{base}/chat/completions` and `{base}/models` are always right.
/// Empty stays empty (Custom not set up yet).
pub fn normalize_custom_url(s: &str) -> Result<String, String> {
    let s = s.trim();
    if s.is_empty() {
        return Ok(String::new());
    }
    if s.len() > 300 || !re().custom_url.is_match(s) {
        return Err("Server address must look like http://localhost:1234/v1.".into());
    }
    let s = s.trim_end_matches('/');
    let s = s.strip_suffix("/chat/completions").unwrap_or(s);
    Ok(s.trim_end_matches('/').to_string())
}
```

In `validate_settings`, replace

```rust
    if !model.is_empty() && !re().model.is_match(&model) {
```

with

```rust
    if !model.is_empty() && !valid_model(&model) {
```

and right after that `if` block add:

```rust
    let custom_url = normalize_custom_url(o.get("customUrl").and_then(Value::as_str).unwrap_or(""))?;
```

In the `Ok(Settings { ... })` literal at the end of `validate_settings`, after `model,` add `custom_url,`.

- [ ] **Step 4: Run the crate's tests**

Run: `cd src && cargo test -p orbit-core 2>&1 | grep -E "^test result|FAILED"`
Expected: `test result: ok.` (no FAILED lines).

- [ ] **Step 5: Commit**

```bash
cargo fmt --all && cargo clippy -p orbit-core --all-targets -- -D warnings
git add src/crates/orbit-core/src/settings.rs
git commit -m "Added: Custom provider setting with a validated server address (3 tests). Model names now allow slashes and 200 characters for local servers."
```

---

### Task 2: OpenAI adapter in compatible mode, and the model list

**Files:**
- Modify: `src/crates/orbit-providers/src/testutil.rs`
- Modify: `src/crates/orbit-providers/src/openai.rs`

- [ ] **Step 1: Add the capturing test server** (append to `testutil.rs`)

```rust
/// Like `serve`, and also keeps each raw request (head and body) so a test can check the path, headers and JSON sent.
pub async fn serve_capture(
    status: &'static str,
    body: Vec<u8>,
) -> (String, std::sync::Arc<std::sync::Mutex<Vec<String>>>) {
    use std::sync::{Arc, Mutex};
    let seen = Arc::new(Mutex::new(Vec::new()));
    let l = TcpListener::bind("127.0.0.1:0").await.unwrap();
    let addr = l.local_addr().unwrap();
    let log = seen.clone();
    tokio::spawn(async move {
        loop {
            let (mut s, _) = l.accept().await.unwrap();
            let (body, log) = (body.clone(), log.clone());
            tokio::spawn(async move {
                let mut raw = Vec::new();
                let mut b = [0u8; 4096];
                // Read until the head is complete and the body has its Content-Length.
                loop {
                    let n = s.read(&mut b).await.unwrap_or(0);
                    if n == 0 {
                        break;
                    }
                    raw.extend_from_slice(&b[..n]);
                    let text = String::from_utf8_lossy(&raw).to_string();
                    if let Some(end) = text.find("\r\n\r\n") {
                        let len = text[..end]
                            .lines()
                            .find_map(|l| l.to_ascii_lowercase().strip_prefix("content-length:").map(|v| v.trim().parse::<usize>().unwrap_or(0)))
                            .unwrap_or(0);
                        if raw.len() >= end + 4 + len {
                            break;
                        }
                    }
                }
                log.lock().unwrap().push(String::from_utf8_lossy(&raw).to_string());
                let head = format!("HTTP/1.1 {status}\r\ncontent-type: application/json\r\ncontent-length: {}\r\nconnection: close\r\n\r\n", body.len());
                s.write_all(head.as_bytes()).await.unwrap();
                s.write_all(&body).await.unwrap();
            });
        }
    });
    (format!("http://{addr}"), seen)
}
```

- [ ] **Step 2: Write the failing tests** (append inside `mod tests` in `openai.rs`; add `use crate::testutil::serve_capture;` next to the existing `use crate::testutil::serve;`)

```rust
    const SSE: &str = "data: {\"choices\":[{\"delta\":{\"content\":\"Hel\"}}]}\n\ndata: {\"choices\":[{\"delta\":{\"content\":\"lo\"}}]}\n\ndata: [DONE]\n\n";

    #[tokio::test]
    async fn compatible_needs_no_key_and_sends_max_tokens() {
        let (base, seen) = serve_capture("200 OK", SSE.as_bytes().to_vec()).await;
        let o = OpenAi::compatible(&format!("{base}/v1/"), None, "org/model");
        let mut cb = |_: &str| {};
        let out = complete(&o, &req(), &CancellationToken::new(), Some(&mut cb)).await.unwrap();
        assert_eq!(out, "Hello");
        assert_eq!(o.id(), "custom");
        let r = seen.lock().unwrap()[0].clone();
        assert!(r.starts_with("POST /v1/chat/completions "), "{r}");
        assert!(!r.to_ascii_lowercase().contains("authorization:"), "{r}");
        assert!(r.contains("\"max_tokens\":"), "{r}");
        assert!(!r.contains("max_completion_tokens"), "{r}");
        assert!(r.contains("\"model\":\"org/model\""), "{r}");
    }

    #[tokio::test]
    async fn compatible_sends_the_key_when_one_is_set() {
        let (base, seen) = serve_capture("200 OK", br#"{"choices":[{"message":{"content":"ok"}}]}"#.to_vec()).await;
        let o = OpenAi::compatible(&format!("{base}/v1"), Some("sk-local-123".into()), "m");
        o.complete(&req(), &CancellationToken::new(), None).await.unwrap();
        assert!(seen.lock().unwrap()[0].to_ascii_lowercase().contains("authorization: bearer sk-local-123"));
    }

    #[tokio::test]
    async fn openai_itself_still_needs_a_key() {
        let o = OpenAi::new(None, "m");
        let e = o.complete(&req(), &CancellationToken::new(), None).await.unwrap_err();
        assert_eq!(e.kind, ErrorKind::NoKey);
    }

    #[tokio::test]
    async fn unreachable_server_says_so() {
        let o = OpenAi::compatible("http://127.0.0.1:1/v1", None, "m");
        let e = o.complete(&req(), &CancellationToken::new(), None).await.unwrap_err();
        assert_eq!(e.kind, ErrorKind::Network);
        assert_eq!(e.message, "Could not reach the server at that address.");
    }

    #[tokio::test]
    async fn list_models_reads_sorted_unique_ids() {
        let (base, seen) = serve_capture("200 OK", br#"{"object":"list","data":[{"id":"b"},{"id":"a/x"},{"id":"b"}]}"#.to_vec()).await;
        let m = list_models(&format!("{base}/v1"), Some("k-123456")).await.unwrap();
        assert_eq!(m, vec!["a/x".to_string(), "b".to_string()]);
        let r = seen.lock().unwrap()[0].clone();
        assert!(r.starts_with("GET /v1/models "), "{r}");
        assert!(r.to_ascii_lowercase().contains("authorization: bearer k-123456"));
    }

    #[tokio::test]
    async fn list_models_errors_are_readable() {
        let (base, _) = serve_capture("401 Unauthorized", vec![]).await;
        assert_eq!(list_models(&base, None).await.unwrap_err().kind, ErrorKind::Auth);
        let (base, _) = serve_capture("200 OK", br#"{"x":1}"#.to_vec()).await;
        assert_eq!(list_models(&base, None).await.unwrap_err().message, "That server did not return a model list.");
        assert_eq!(list_models("http://127.0.0.1:1", None).await.unwrap_err().kind, ErrorKind::Network);
    }
```

- [ ] **Step 3: Run them to see them fail**

Run: `cd src && cargo test -p orbit-providers openai 2>&1 | tail -5`
Expected: compile errors (`compatible`, `list_models` not found).

- [ ] **Step 4: Implement in `openai.rs`**

Below `const TIMEOUT` add:

```rust
/// Local models can take a while, especially on first load (same limit as Ollama).
const COMPAT_TIMEOUT: Duration = Duration::from_secs(120);
```

Replace the struct and `impl OpenAi` header part (`pub struct OpenAi` through the end of `with_url`) with:

```rust
pub struct OpenAi {
    pub api_key: Option<String>,
    pub model: String,
    pub url: String,
    /// Any OpenAI-compatible server (Custom provider): key optional, `max_tokens`, long timeout.
    compat: bool,
    client: reqwest::Client,
}

impl OpenAi {
    pub fn new(api_key: Option<String>, model: &str) -> Self {
        Self::with_url(api_key, model, URL)
    }

    pub fn with_url(api_key: Option<String>, model: &str, url: &str) -> Self {
        OpenAi {
            api_key,
            model: model.into(),
            url: url.into(),
            compat: false,
            client: reqwest::Client::new(),
        }
    }

    /// A server that speaks OpenAI's chat completions (LM Studio, llama.cpp, vLLM, Ollama's `/v1`), at `base`
    /// such as `http://localhost:1234/v1`.
    pub fn compatible(base: &str, api_key: Option<String>, model: &str) -> Self {
        let url = format!("{}/chat/completions", base.trim_end_matches('/'));
        OpenAi {
            compat: true,
            ..Self::with_url(api_key, model, &url)
        }
    }
```

Change `run` to take an optional key and build the body by mode. Replace the start of `run` up to and including the `.map_err(|_| net_error())?;` line with:

```rust
    async fn run(
        &self,
        key: Option<&str>,
        req: &CompletionRequest,
        on_delta: Option<OnDelta<'_>>,
    ) -> Result<String, ProviderError> {
        // Older compatible servers only know `max_tokens`; OpenAI's newer models want `max_completion_tokens`.
        let limit_field = if self.compat { "max_tokens" } else { "max_completion_tokens" };
        let mut body = json!({
            "model": self.model,
            "messages": messages(req),
        });
        body[limit_field] = json!(crate::max_tokens(req));
        if on_delta.is_some() {
            body["stream"] = json!(true);
        }
        let mut call = self.client.post(&self.url).json(&body);
        if let Some(k) = key {
            call = call.bearer_auth(k);
        }
        let res = call
            .send()
            .await
            .map_err(|_| if self.compat { unreachable_server() } else { net_error() })?;
```

Add below `delta`:

```rust
fn unreachable_server() -> ProviderError {
    ProviderError::new(ErrorKind::Network, "Could not reach the server at that address.")
}

fn no_model_list() -> ProviderError {
    ProviderError::new(ErrorKind::Provider, "That server did not return a model list.")
}

/// The model ids a compatible server offers (`GET {base}/models`), sorted and unique, at most 1000 (OpenRouter alone lists several hundred).
pub async fn list_models(base: &str, api_key: Option<&str>) -> Result<Vec<String>, ProviderError> {
    let client = reqwest::Client::builder()
        .timeout(Duration::from_secs(10))
        .build()
        .map_err(|_| net_error())?;
    let mut call = client.get(format!("{}/models", base.trim_end_matches('/')));
    if let Some(k) = api_key.filter(|k| !k.is_empty()) {
        call = call.bearer_auth(k);
    }
    let res = call.send().await.map_err(|_| unreachable_server())?;
    if !res.status().is_success() {
        return Err(http_error(res.status().as_u16()));
    }
    let v: Value = res.json().await.map_err(|_| no_model_list())?;
    let mut ids: Vec<String> = v["data"]
        .as_array()
        .map(|a| a.iter().filter_map(|m| m["id"].as_str().map(str::to_string)).collect())
        .unwrap_or_default();
    ids.sort();
    ids.dedup();
    ids.truncate(1000);
    if ids.is_empty() {
        return Err(no_model_list());
    }
    Ok(ids)
}
```

Replace the body of the `Provider` impl with:

```rust
    fn id(&self) -> &str {
        if self.compat {
            "custom"
        } else {
            "openai"
        }
    }

    async fn complete(
        &self,
        req: &CompletionRequest,
        cancel: &CancellationToken,
        on_delta: Option<OnDelta<'_>>,
    ) -> Result<String, ProviderError> {
        let key = self.api_key.as_deref().filter(|k| !k.is_empty());
        if key.is_none() && !self.compat {
            return Err(no_key());
        }
        check_input(req)?;
        let limit = if self.compat { COMPAT_TIMEOUT } else { TIMEOUT };
        guarded(
            cancel,
            crate::timeout_for(req, limit),
            "The request timed out.",
            self.run(key, req, on_delta),
        )
        .await
    }
```

- [ ] **Step 5: Run the crate's tests**

Run: `cd src && cargo test -p orbit-providers 2>&1 | grep -E "^test result|FAILED"`
Expected: `test result: ok.` and no FAILED (the existing OpenAI tests still pass: `new`/`with_url` keep `compat: false`).

- [ ] **Step 6: Commit**

```bash
cargo fmt --all && cargo clippy -p orbit-providers --all-targets -- -D warnings
git add src/crates/orbit-providers/src/openai.rs src/crates/orbit-providers/src/testutil.rs
git commit -m "Added: OpenAI-compatible mode and model list in the OpenAI adapter (6 tests). Key optional, max_tokens, 120 s timeout, clear message when the server is unreachable."
```

---

### Task 3: Wire the provider into the app and the Settings channels

**Files:**
- Modify: `src/crates/orbit-app/src/pipeline.rs:145-161`
- Modify: `src/crates/orbit-app/src/settings_ipc.rs`
- Modify: `src/ui/bridge.js`

- [ ] **Step 1: `build_provider` gets the Custom arm.** In `pipeline.rs` replace the `Ok(match provider { ... })` block with:

```rust
    Ok(match provider {
        ProviderId::Gemini => Box::new(Gemini::new(store.key("gemini"), &model)),
        ProviderId::Openai => Box::new(OpenAi::new(store.key("openai"), &model)),
        ProviderId::Anthropic => Box::new(Anthropic::new(store.key("anthropic"), &model)),
        ProviderId::Ollama => Box::new(Ollama::new(&model)), // local, no key
        ProviderId::Custom => {
            let base = store.load_settings().custom_url;
            if base.is_empty() || model.is_empty() {
                // NoKey makes the error card offer its Settings button.
                return Err(ProviderError::new(
                    ErrorKind::NoKey,
                    "Set the server address and pick a model in Settings, AI provider.",
                ));
            }
            Box::new(OpenAi::compatible(&base, store.key("custom"), &model))
        }
    })
```

If `ErrorKind` is not yet imported in `pipeline.rs`, extend the existing `use orbit_providers::{...}` line with `ErrorKind`.

- [ ] **Step 2: Settings channels.** In `settings_ipc.rs`:

Change the import line to:

```rust
use orbit_core::settings::{
    normalize_custom_url, valid_model, validate_key, validate_settings, ProviderId, Settings, PROVIDERS,
};
```

Replace the hand-written model check in `"settings-test"`:

```rust
                if !model.is_empty()
                    && !model
                        .chars()
                        .all(|c| c.is_ascii_alphanumeric() || "._:-".contains(c))
                    || model.len() > 80
                {
```

with:

```rust
                if !model.is_empty() && !valid_model(&model) {
```

Add a new arm before `"settings-history-list"`:

```rust
            "settings-models" => {
                let url = match normalize_custom_url(a[0].as_str().unwrap_or("")) {
                    Ok(u) if !u.is_empty() => u,
                    Ok(_) => {
                        return self.settings_resolve(
                            id,
                            json!({"ok": false, "error": "Enter the server address first."}),
                        )
                    }
                    Err(e) => return self.settings_resolve(id, json!({"ok": false, "error": e})),
                };
                let key = self.shared.store.key("custom");
                let shared = self.shared.clone();
                self.rt.spawn(async move {
                    let r = match orbit_providers::openai::list_models(&url, key.as_deref()).await {
                        Ok(models) => json!({"ok": true, "models": models}),
                        Err(e) => json!({"ok": false, "error": e.message}),
                    };
                    let _ = shared.proxy.send_event(Ev::Resolve(id.unwrap_or(0), r));
                });
                return;
            }
```

- [ ] **Step 3: Bridge.** In `src/ui/bridge.js`, after the `testConnection` line add:

```js
    listModels: (u) => call("settings-models", u),
```

- [ ] **Step 4: Build and test the workspace**

Run: `cd src && cargo build -p orbit-app 2>&1 | tail -1 && cargo test --workspace 2>&1 | grep -E "^test result" | awk '{p+=$4; f+=$6} END {print "passed",p,"failed",f}'`
Expected: `Finished` and `failed 0`.

- [ ] **Step 5: Commit**

```bash
cargo fmt --all && cargo clippy --workspace --all-targets -- -D warnings
git add src/crates/orbit-app/src/pipeline.rs src/crates/orbit-app/src/settings_ipc.rs src/ui/bridge.js
git commit -m "Added: Custom provider in the app and a settings-models channel (workspace tests pass). Missing address or model opens Settings from the error card."
```

---

### Task 4: Settings page: address, Load models, model picker, privacy notes

**Files:**
- Modify: `src/ui/settings/settings.html`

- [ ] **Step 1: Markup.** In the AI provider section, insert after the Provider row (`<div class="row">` that holds `#provider`):

```html
        <div class="row" id="urlrow" hidden>
          <label class="name" for="curl">Server address<small>Any OpenAI-compatible server: LM Studio, llama.cpp, vLLM, Ollama</small></label>
          <div class="ctl"><input id="curl" maxlength="300" autocomplete="off" spellcheck="false" placeholder="http://localhost:1234/v1" /><button id="loadmodels" class="pill" type="button">Load models</button></div>
        </div>
```

Replace the Model row's control `<div class="ctl"><input id="model" maxlength="80" autocomplete="off" /></div>` with:

```html
          <div class="ctl"><select id="msel" data-notr hidden aria-label="Models on this server"></select><input id="model" maxlength="200" autocomplete="off" spellcheck="false" /></div>
```

After the `#localnote` paragraph add:

```html
      <p class="note" id="customnote" hidden>The key is optional. It is encrypted by Windows and sent only to this server. When you run an action, the selected text goes to the same server.</p>
      <p class="note" id="remotenote" hidden>This address is not on this PC: the selected text goes over the network to that machine. Use only a server you trust.</p>
```

- [ ] **Step 2: Script.** Replace `refreshKeyState` with:

```js
  function isLocalUrl(u) {
    try { const h = new URL(u.trim()).hostname; return h === "localhost" || h === "127.0.0.1" || h === "[::1]"; } catch { return false; }
  }

  function refreshKeyState() {
    const info = providers.find((x) => x.id === provider) || {};
    const custom = provider === "custom";
    $("provname").textContent = info.label || "";
    $("keystate").textContent = hasKey[provider] ? "Saved" : "Not set";
    $("keystate").className = "state" + (hasKey[provider] ? " ok" : "");
    $("model").placeholder = custom ? "Load models, or type a name" : (info.defaultModel || "");
    const local = !!info.keyless;
    $("keyrow").hidden = local;
    $("keynote").hidden = local || custom;
    $("localnote").hidden = !local;
    $("urlrow").hidden = !custom;
    $("customnote").hidden = !custom;
    $("remotenote").hidden = !custom || !$("curl").value.trim() || isLocalUrl($("curl").value);
    if (!custom) $("msel").hidden = true;
    $("clearkey").hidden = local;
    $("test").disabled = !local && !custom && !hasKey[provider];
    $("clearkey").disabled = !hasKey[provider];
  }
```

In `load()`, after `$("model").value = d.settings.model;` add:

```js
    $("curl").value = d.settings.customUrl || "";
```

In `save()`, after `model: $("model").value,` add:

```js
      customUrl: $("curl").value,
```

After `$("model").oninput = later;` add:

```js
  $("curl").oninput = () => { refreshKeyState(); later(); };
  $("msel").onchange = () => { $("model").value = $("msel").value; save(); };
  $("loadmodels").onclick = async () => {
    $("loadmodels").disabled = true;
    say("Loading models…", true);
    const r = await window.orbit.listModels($("curl").value);
    $("loadmodels").disabled = false;
    if (!r.ok) { say(r.error, false); return; }
    const sel = $("msel");
    sel.textContent = "";
    for (const m of r.models) sel.add(new Option(m, m));
    if (!r.models.includes($("model").value)) $("model").value = r.models[0];
    sel.value = $("model").value;
    sel.hidden = false;
    save();
    say("Models loaded", true);
  };
```

In the `$("test").onclick` handler, make the address and model reach the store before testing. Replace its first line `$("test").disabled = true;` with:

```js
    if (provider === "custom") await save();
    $("test").disabled = true;
```

- [ ] **Step 3: Check the page for layout problems in both themes.** Build and run (Task 6 Step 3 runs the live check); here only check nothing references a missing id:

Run: `grep -o 'id="[a-z]*"' src/ui/settings/settings.html | sort | uniq -d`
Expected: no output (no duplicate ids).

- [ ] **Step 4: Commit**

```bash
git add src/ui/settings/settings.html
git commit -m "Added: Custom provider settings (server address, Load models, model picker, privacy notes). Remote addresses get their own warning."
```

---

### Task 5: Translations for the 15 new strings

**Files:**
- Modify: `data/i18n/fr.json`, `es.json`, `de.json`, `ar.json`
- Modify: `src/crates/orbit-core/src/i18n.rs` (table size)

- [ ] **Step 1: Raise the pinned size first (failing test)**

In `i18n.rs`, `every_language_loads_with_the_same_size_tables`: change `291` to `306`.

Run: `cd src && cargo test -p orbit-core i18n 2>&1 | grep -E "FAILED|panicked" | head -2`
Expected: FAILED (left 291, right 306).

- [ ] **Step 2: Add the rows.** Save as `C:\Users\yessi\AppData\Local\Temp\claude\add_custom_i18n.py` (scratch, not committed) and run with `py -3.13 -I <path> data/i18n` from the repo root:

```python
import json, sys, pathlib
EN = ["Custom", "Server address", "Any OpenAI-compatible server: LM Studio, llama.cpp, vLLM, Ollama", "Load models",
      "Load models, or type a name", "Models on this server",
      "The key is optional. It is encrypted by Windows and sent only to this server. When you run an action, the selected text goes to the same server.",
      "This address is not on this PC: the selected text goes over the network to that machine. Use only a server you trust.",
      "Models loaded", "Loading models…", "Enter the server address first.", "Server address must look like http://localhost:1234/v1.",
      "That server did not return a model list.", "Could not reach the server at that address.",
      "Set the server address and pick a model in Settings, AI provider."]
T = {
 "fr": ["Personnalisé", "Adresse du serveur", "Tout serveur compatible OpenAI : LM Studio, llama.cpp, vLLM, Ollama", "Charger les modèles",
        "Chargez les modèles ou tapez un nom", "Modèles sur ce serveur",
        "La clé est facultative. Elle est chiffrée par Windows et envoyée uniquement à ce serveur. Lorsque vous lancez une action, le texte sélectionné est envoyé au même serveur.",
        "Cette adresse n'est pas sur ce PC : le texte sélectionné passe par le réseau jusqu'à cette machine. N'utilisez qu'un serveur de confiance.",
        "Modèles chargés", "Chargement des modèles…", "Saisissez d'abord l'adresse du serveur.", "L'adresse du serveur doit ressembler à http://localhost:1234/v1.",
        "Ce serveur n'a pas renvoyé de liste de modèles.", "Impossible de joindre le serveur à cette adresse.",
        "Indiquez l'adresse du serveur et choisissez un modèle dans Paramètres, Fournisseur d'IA."],
 "es": ["Personalizado", "Dirección del servidor", "Cualquier servidor compatible con OpenAI: LM Studio, llama.cpp, vLLM, Ollama", "Cargar modelos",
        "Carga los modelos o escribe un nombre", "Modelos en este servidor",
        "La clave es opcional. Windows la cifra y solo se envía a este servidor. Cuando ejecutas una acción, el texto seleccionado va al mismo servidor.",
        "Esta dirección no está en este PC: el texto seleccionado viaja por la red hasta esa máquina. Usa solo un servidor de confianza.",
        "Modelos cargados", "Cargando modelos…", "Primero introduce la dirección del servidor.", "La dirección del servidor debe parecerse a http://localhost:1234/v1.",
        "Ese servidor no devolvió una lista de modelos.", "No se pudo conectar con el servidor en esa dirección.",
        "Indica la dirección del servidor y elige un modelo en Ajustes, Proveedor de IA."],
 "de": ["Benutzerdefiniert", "Serveradresse", "Jeder OpenAI-kompatible Server: LM Studio, llama.cpp, vLLM, Ollama", "Modelle laden",
        "Modelle laden oder einen Namen eingeben", "Modelle auf diesem Server",
        "Der Schlüssel ist optional. Er wird von Windows verschlüsselt und nur an diesen Server gesendet. Wenn Sie eine Aktion ausführen, geht der markierte Text an denselben Server.",
        "Diese Adresse ist nicht auf diesem PC: Der markierte Text geht über das Netzwerk an diesen Rechner. Verwenden Sie nur einen Server, dem Sie vertrauen.",
        "Modelle geladen", "Modelle werden geladen…", "Geben Sie zuerst die Serveradresse ein.", "Die Serveradresse muss wie http://localhost:1234/v1 aussehen.",
        "Dieser Server hat keine Modellliste geliefert.", "Der Server unter dieser Adresse ist nicht erreichbar.",
        "Geben Sie unter Einstellungen, KI-Anbieter die Serveradresse an und wählen Sie ein Modell."],
 "ar": ["مخصص", "عنوان الخادم", "أي خادم متوافق مع OpenAI: LM Studio وllama.cpp وvLLM وOllama", "تحميل النماذج",
        "حمّل النماذج أو اكتب اسمًا", "النماذج على هذا الخادم",
        "المفتاح اختياري. يشفّره Windows ولا يُرسل إلا إلى هذا الخادم. عند تشغيل إجراء، يُرسل النص المحدد إلى الخادم نفسه.",
        "هذا العنوان ليس على هذا الحاسوب: يمر النص المحدد عبر الشبكة إلى ذلك الجهاز. لا تستخدم إلا خادمًا تثق به.",
        "تم تحميل النماذج", "جارٍ تحميل النماذج…", "أدخل عنوان الخادم أولًا.", "يجب أن يكون عنوان الخادم مثل http://localhost:1234/v1.",
        "لم يُرجع هذا الخادم قائمة نماذج.", "تعذّر الوصول إلى الخادم على هذا العنوان.",
        "أدخل عنوان الخادم واختر نموذجًا في الإعدادات، مزوّد الذكاء الاصطناعي."],
}
d = pathlib.Path(sys.argv[1])
for lang, rows in T.items():
    assert len(rows) == len(EN), lang
    p = d / f"{lang}.json"
    t = json.loads(p.read_text(encoding="utf-8"))
    have = {e[0] for e in t["exact"]}
    assert not have & set(EN), (lang, have & set(EN))
    t["exact"] += [[e, x] for e, x in zip(EN, rows)]
    p.write_text(json.dumps(t, ensure_ascii=False, separators=(",", ":")), encoding="utf-8")
    print(lang, len(t["exact"]), len(t["patterns"]))
```

Expected output: `fr 306 29`, `es 306 29`, `de 306 29`, `ar 306 29`.

- [ ] **Step 3: Run the i18n tests**

Run: `cd src && cargo test -p orbit-core i18n 2>&1 | grep -E "^test result|FAILED"`
Expected: `test result: ok.`

- [ ] **Step 4: Commit**

```bash
git add data/i18n/fr.json data/i18n/es.json data/i18n/de.json data/i18n/ar.json src/crates/orbit-core/src/i18n.rs
git commit -m "Added: Custom provider strings in French, Spanish, German and Arabic (15 each, tables 291 to 306)."
```

---

### Task 6: Mock server, live check, docs, version 1.0.1

**Files:**
- Create: `scripts/mock_openai_server.py`
- Modify: `README.md`, `documentation/01-vision-and-scope.md`
- Modify: `src/crates/orbit-app/Cargo.toml`, `src/crates/orbit-setup/Cargo.toml`, `src/Cargo.lock`

- [ ] **Step 1: Mock server** (`scripts/mock_openai_server.py`)

```python
"""Local stand-in for an OpenAI-compatible server (LM Studio, llama.cpp...), for checking Orbit's Custom provider.
usage: py -3.13 -I scripts/mock_openai_server.py [port]   then use http://127.0.0.1:<port>/v1 in Settings.
Logs only the path and whether a key was sent, never the text."""
import json, sys
from http.server import BaseHTTPRequestHandler, ThreadingHTTPServer

MODELS = ["mock/fast-model", "mock/smart-model"]

class H(BaseHTTPRequestHandler):
    def log_message(self, *a):
        pass

    def do_GET(self):
        if self.path.rstrip("/") != "/v1/models":
            self.send_error(404); return
        body = json.dumps({"object": "list", "data": [{"id": m, "object": "model"} for m in MODELS]}).encode()
        self.send_response(200); self.send_header("content-type", "application/json"); self.send_header("content-length", str(len(body)))
        self.end_headers(); self.wfile.write(body)
        print("GET models, key sent:", "authorization" in {k.lower() for k in self.headers.keys()}, flush=True)

    def do_POST(self):
        if self.path != "/v1/chat/completions":
            self.send_error(404); return
        req = json.loads(self.rfile.read(int(self.headers.get("content-length", 0))) or b"{}")
        print("POST chat, model:", req.get("model"), "stream:", bool(req.get("stream")), "max_tokens:", "max_tokens" in req, flush=True)
        words = ["Mock ", "server ", "says ", "OK."]
        if req.get("stream"):
            self.send_response(200); self.send_header("content-type", "text/event-stream"); self.end_headers()
            for w in words:
                self.wfile.write(f"data: {json.dumps({'choices': [{'delta': {'content': w}}]})}\n\n".encode()); self.wfile.flush()
            self.wfile.write(b"data: [DONE]\n\n")
        else:
            body = json.dumps({"choices": [{"message": {"content": "".join(words)}}]}).encode()
            self.send_response(200); self.send_header("content-type", "application/json"); self.send_header("content-length", str(len(body)))
            self.end_headers(); self.wfile.write(body)

port = int(sys.argv[1]) if len(sys.argv) > 1 else 18080
print(f"mock OpenAI-compatible server on http://127.0.0.1:{port}/v1", flush=True)
ThreadingHTTPServer(("127.0.0.1", port), H).serve_forever()
```

- [ ] **Step 2: Version.** Set `version = "1.0.1"` in `src/crates/orbit-app/Cargo.toml` and `src/crates/orbit-setup/Cargo.toml` (the `[package]` version line only).

- [ ] **Step 3: Full checks and release build** (app first, then setup: the installer embeds the app exe)

Run:
```bash
cd src && cargo fmt --all --check && cargo clippy --workspace --all-targets -- -D warnings 2>&1 | tail -1 \
 && cargo test --workspace 2>&1 | grep -E "^test result" | awk '{p+=$4; f+=$6} END {print "passed",p,"failed",f}' \
 && cargo build --release -p orbit-app 2>&1 | tail -1 && cargo build --release -p orbit-setup 2>&1 | tail -1 \
 && ls -l target/release/Orbit-RS-Setup.exe
```
Expected: clippy `Finished`, `failed 0`, both builds `Finished`, installer about 4.6-4.8 MB.

- [ ] **Step 4: Live check in an isolated profile** (Orbit's own windows only; the owner's settings untouched)

1. Start the mock: `py -3.13 -I scripts/mock_openai_server.py 18080` (background).
2. Quit the installed Orbit by its PID (filter by path `...\Programs\Orbit RS\orbit.exe`), then start `src/target/release/orbit.exe` with `APPDATA` pointed at a scratch folder, so it reads and writes its own settings there.
3. Start it a second time: the running instance opens Settings. Through UI Automation only (Invoke and Value patterns, no mouse or keys sent to other apps): AI provider tab, Custom, address `http://127.0.0.1:18080/v1`, Load models. Expect the picker to list `mock/fast-model` and `mock/smart-model`, the status to read "Models loaded", and the mock to log `GET models, key sent: False`.
4. Press Test. Expect "Connection works" and the mock to log `POST chat, model: mock/fast-model stream: False max_tokens: True`.
5. Type `http://192.168.1.50:1234/v1`: the "not on this PC" note appears. Set it back to the local address: the note hides.
6. Screenshot the AI provider tab in light and dark theme (window capture of Orbit's Settings only) and check that the five-provider segment fits the row. If "Ollama (local)" + "Custom" overflow, shorten the Ollama label to "Ollama" in `PROVIDERS` and re-run Step 3.
7. Quit the test build by PID, stop the mock, restart the installed Orbit.

- [ ] **Step 5: Docs.** In `README.md` under `## Progress` add the line:

```markdown
- [x] Custom provider: any OpenAI-compatible server (address, optional key, model picked from the server's list), 1.0.1
```

In `documentation/01-vision-and-scope.md`, in the intended-differences table (the one with the `Secrets file format` row) add:

```markdown
| Custom provider: any OpenAI-compatible server by address and port, optional key, model chosen from the server's own list | Asked for by a user on 2026-12-14: Orbit 0.0.18 only reached Ollama on 127.0.0.1:11434, which leaves out LM Studio, llama.cpp, vLLM and servers on another port or machine |
```

- [ ] **Step 6: Commit**

```bash
git add scripts/mock_openai_server.py README.md documentation/01-vision-and-scope.md src/crates/orbit-app/Cargo.toml src/crates/orbit-setup/Cargo.toml src/Cargo.lock
git status --short
git commit -m "Updated: version 1.0.1 with the Custom provider (all workspace tests pass, installer <size> bytes). Mock OpenAI-compatible server for live checks, docs and README."
```

(Replace `<size>` with the byte count printed in Step 3 before committing.)

---

### Task 7: Ship

- [ ] **Step 1: PR and merge** (own PR, checks shown above)

```bash
git push -u origin feat/providers-openai-compatible
gh pr create -R Yasine8710/orbit-rs --base main --title "Added: Custom OpenAI-compatible provider, version 1.0.1" --body "<what changed, test counts from Task 6 Step 3, live check results from Task 6 Step 4>"
gh pr merge -R Yasine8710/orbit-rs --squash
```

- [ ] **Step 2: Public repo.** In a clone of `Yasine8710/orbit`, replace the source with `git -C <orbit-rs> archive origin/main | tar -x --exclude=README.md`, then edit the public README:
  - intro: "you bring your own AI key (Anthropic, Google Gemini, OpenAI) or run a local Ollama model" -> add "or any OpenAI-compatible server (LM Studio, llama.cpp, vLLM)".
  - Get started, step 2, add: "Running LM Studio, llama.cpp or vLLM? Choose **Custom**, enter the server address (for example `http://localhost:1234/v1`), press **Load models** and pick one."
  - Privacy: after "With Ollama it never leaves your PC." add "With Custom it goes only to the server address you entered."
  Commit `Added: Custom OpenAI-compatible provider, Orbit 1.0.1 source (<n> files).` and push normally (no force).

- [ ] **Step 3: Release.** `gh release create rs-v1.0.1 -R Yasine8710/orbit --target main --title "Orbit 1.0.1 (Rust)" --latest` with `Orbit-RS-Setup-1.0.1.exe` (copy of `src/target/release/Orbit-RS-Setup.exe`). Notes: what Custom does, how to set it up, the privacy line, the SmartScreen line. Check: `gh release view rs-v1.0.1 --json assets` shows the exe with a sha256 digest; 1.0.0 offers the update (its check reads `rs-v` tags from this repo).

- [ ] **Step 4: Website** (`orbit-electron/site`, new worktree off origin/main): `src/data/release.json` to 1.0.1 (version, tag, url, size, publishedAt from the release), Recently shipped gets "Any OpenAI-compatible server: LM Studio, llama.cpp, vLLM", `npm run build`, PR, merge, then deploy from `site/` with the owner's go.

- [ ] **Step 5: Reply on Reddit** (owner posts): the feature is in 1.0.1, Settings, AI provider, Custom.

---

## Self-review

- Spec coverage: address + port (Task 1 `custom_url`, Task 4 row), optional key (Task 2 compat, Task 4 note), model chosen after connecting (Task 2 `list_models`, Task 3 channel, Task 4 picker), streaming (Task 2 reuses SSE path, tested), privacy for non-local servers (Task 4 `remotenote`), translations (Task 5), release (Tasks 6-7).
- OpenRouter (asked for in a second comment) is covered by Custom: `https://openrouter.ai/api/v1` plus its key; its catalog is why the list cap is 1000.
- Out of scope on purpose: changing the Ollama provider, per-action custom servers (custom actions can already choose the Custom provider; they share the one address), chat model picker changes.
- Names used across tasks: `ProviderId::Custom`, `custom_url` / `customUrl`, `normalize_custom_url`, `valid_model`, `OpenAi::compatible`, `list_models`, `settings-models`, `listModels`, ids `urlrow`, `curl`, `loadmodels`, `msel`, `customnote`, `remotenote`.
