# 6. Data and compatibility

## 6.1 Files

Orbit keeps its data in `%APPDATA%\orbit` (Electron `userData`). The Rust build reads the same shapes.

| File | Content | Rust rule |
|---|---|---|
| `settings.json` | The settings object, pretty-printed UTF-8 | Same field names ([02](02-feature-parity-spec.md) 2.4). Defaults fill missing fields. Shortcut clashes get the fallback shortcut, never a full reset. Tolerate a BOM on read, write without one. Preserve unknown fields |
| `secrets.json` | One base64 ciphertext per provider | See 6.2 |
| `history.json` | Local log of results, only when history is on | Same shape; entries older than 7 days dropped |
| markers | First-run and tutorial markers | Same names, so the tutorial does not replay after migration |

A corrupt or missing file never crashes the app: it reads as empty and defaults apply, as in Orbit.

## 6.2 Secrets: the open compatibility question

Resolved by Phase 0 (`results/phase0.md`): the importer works. Orbit encrypts keys with Electron's `safeStorage`. On Windows that is not a bare DPAPI blob: Chromium's OS crypt layer encrypts with a symmetric key that is itself protected by DPAPI and stored in the profile's `Local State`. A plain `CryptUnprotectData` on the Orbit ciphertext will therefore fail. Electron 45's async API may use a different format again. Phase 0 settles it:

1. Spike: read an Orbit `secrets.json` from Rust using the documented layout (DPAPI-protected AES key from `Local State`, AES-256-GCM, version prefix).
2. If the spike reads the ciphertext reliably, `orbit-win::secrets` includes a one-way importer and then re-encrypts with plain DPAPI.
3. If not, the first run shows a short notice and the user re-enters keys once. Keys are never copied in plain text, never logged.

Either way, the Rust build writes its own format: per-user DPAPI with fixed entropy, and never reads keys from a source other than its own file, the importer, or the dev environment variables.

## 6.3 Coexistence and migration

| Case | Behavior |
|---|---|
| Fresh install | Normal first run and tutorial |
| Orbit already installed | On first start, offer to import settings, custom actions, overrides and (if 6.2 allows) keys from `%APPDATA%\orbit`. Orbit's files are never modified or deleted |
| Both running | Allowed during testing. The Rust build uses a different single-instance name and a different default ring shortcut is not needed: if the hotkey is taken, registration fails with a clear notice, and settings migration offers the fallback |
| Rust replaces Orbit | Same data folder name is adopted only after the owner decides at sign-off. Until then the Rust build reads Orbit's folder and writes to `%APPDATA%\orbit-rs` |

## 6.4 Install and update

- Per-user install under `%LOCALAPPDATA%\Programs`, no admin, uninstall keeps user data.
- Release flow unchanged in spirit: build, create a release tagged `rs-v<version>` in the public `Yasine8710/orbit` (formerly `orbit-releases`) with `Orbit-RS-Setup-<version>.exe`; GitHub publishes its SHA-256. That repo also holds this source.
- Portable copy: `Orbit-Portable-<version>.zip` holds `orbit.exe` and `portable.txt`. That marker file next to the exe moves settings, keys, history, `crash.log` and the WebView2 profile to `data` beside it. `%APPDATA%\orbit` and `%APPDATA%\orbit-rs` are not read, the Run key is not touched, and updates only link to the release page. Keys stay DPAPI-encrypted, so they do not move to another account or PC. `scripts/portable_zip.py` builds the zip; attach it to the same release as the installer.
- Version scheme stays `x.y.z`. The Rust build starts its own line (`0.1.0`) and the update check watches the releases repo for a higher version of the correct product. To stop Orbit 0.0.x users from being offered the Rust installer by accident, release assets for the Rust build carry a distinct file prefix and the Electron updater's `latest.yml` is never touched by the Rust release flow.
- The installer is unsigned like Orbit's, so SmartScreen may warn. Code signing is a separate owner decision.

## 6.5 Data the Rust build adds

One file: `crash.log`. No telemetry, no crash upload. A panic writes one line (time, code location, message) to `crash.log` in the data folder; it follows the same rule as Orbit's logs: never user text, never keys.
