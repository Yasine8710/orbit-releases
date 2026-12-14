# 7. Testing and parity

Parity is a claim, so it needs evidence. Three layers: ported unit tests, recorded fixtures, and visual and behavioral diffs against the real Orbit 0.0.18.

## 7.1 Unit tests

Orbit has 29 unit test files with 304 passing tests at 0.0.18. Each is ported to Rust beside the module it covers. The port keeps test names and inputs; only syntax changes. A test that cannot be ported is listed in `results/test-port.md` with the reason, never silently dropped.

| Area | Orbit tests (examples) | Rust location |
|---|---|---|
| Actions, prompts, tones, overrides | `builtin-actions`, `custom-actions`, `action-route` | `orbit-core` |
| Settings validation, accelerators, migration | settings tests | `orbit-core::settings` |
| Selection kind, ring ordering | selection-kind tests | `orbit-core::kind` |
| Chat, files | `chat`, `chat-files`, `followup` | `orbit-core::chat` |
| Agent parsing and loop | `agent`, `agent-loop` | `orbit-agent` |
| History, update, region, voice, speech text | `*-core` tests | `orbit-core` |

## 7.2 Golden files

`data/golden/` holds machine-checked sources of truth:

- `prompts/`: every built-in and tone prompt, byte-identical to Orbit.
- `i18n/`: all string keys in five languages.
- `settings/`: sample `settings.json` files (old, partial, clashing shortcuts, BOM) with the expected migrated result produced by Orbit's own `migrateSettings`.
- `languages.json`: the 111 target languages.

A script in `scripts/` regenerates the expected values from the Orbit repo so drift is detected, not assumed.

## 7.3 Provider fixtures

`data/fixtures/<provider>/` holds recorded streaming responses (text, long text, error, rate limit, cancelled). Adapter tests replay them through a local mock server. Live calls are never part of CI and never use the owner's keys.

## 7.4 Visual parity

1. Capture each window state in Orbit 0.0.18 with the existing UI screenshot script and in the Rust build with an equivalent script. Same Windows version, scale, theme and font.
2. Compare with a perceptual diff. Tolerance: layout positions equal within 1 px at 100 percent scale; per-pixel difference allowed only in anti-aliasing and shadow falloff.
3. Reports go to `results/visual/` with side-by-side images. A window passes when its diff report is signed off by the owner.

## 7.5 Behavioral parity

Manual checklist ported from `tests/manual/compatibility.md`, run on the apps Orbit already targets (browsers, PDF reader, editor, chat apps, a terminal). Each row records capture method (UIA or Ctrl+C), clipboard restored, focus kept. Scripted checks from Orbit's `scripts/` (clipboard round trip, popup keys, voice flow, tutorial) are rewritten as Rust integration tests or `scripts/` tools.

## 7.6 Budgets

Measured figures are in [results/benchmarks.md](../results/benchmarks.md): installer 9.0 MB against 115.9 MB, idle memory 48 MB
against 99 MB, installed 8.7 MB against 360 MB. Hotkey latency and cold start are not measured yet. A target missed is reported,
not hidden: memory is about 2 times lower, not 3.

## 7.7 CI

GitHub Actions on `windows-latest`: fmt, clippy, tests, build. Workflows run only when the account billing allows (the Orbit account was locked for billing at last check); until then the same commands run locally via `scripts/check.ps1`.
