# 10. Orbit Find

Status: built on Windows Search. The first design (an own SQLite index, text and picture models, vectors, a watcher) was removed because it cost 900 MB of disk on the owner's PC (165 MB index and 710 MB models) and about 40 MB of the installer. Orbit now keeps no index at all.

## 10.1 The idea

Find files and folders by describing them in natural language, typed or spoken: "the PDF about cybersecurity I downloaded last month", "my latest presentation", "open report-final.pdf". Searches never upload file contents and work offline.

## 10.2 How it works

1. `orbit-find::query` reads the words (English and French, no network, no model): action (search, open, reveal), kind (file or folder), type, dates, sort, folder hints, topic.
2. `orbit-find::winsearch::sql` turns that reading into a Windows Search query over `SystemIndex`: file name `LIKE` or full-text `CONTAINS` per topic word, type (`System.Kind` or extension), modified range, newest or oldest sort. Words are cut to letters, digits, `-` and `.`, so nothing from the user can leave the SQL string.
3. `winsearch::run` sends it through ADODB (`Search.CollatorDSO`) in a hidden PowerShell and reads one JSON array back. The query text travels in an environment variable, so no quoting reaches the shell. It is killed when a newer search starts or after 12 s.
4. `winsearch::hits` drops browser history items, network-style paths and sensitive folders (`AppData`, `.ssh`, `node_modules`, `.git`, recycle bin), puts name matches before text matches, and keeps the 50 best. The text snippet is the one Windows kept (`System.Search.AutoSummary`).
5. When the Windows Search service does not answer, `winsearch::walk` matches file names only, in Desktop, Documents, Downloads, Pictures, Videos and Music, within 4 s and 150,000 entries, and the Find window says so.

Opening, revealing, thumbnails and previews are unchanged in rules: result rows carry short ids, the page never sends a path, and `open::validate` refuses links, network paths and `..`; programs and scripts ask first. Roots for that check are the PC's fixed drives. Thumbnails and previews come from the Shell, Windows PDF rendering and Media Foundation; Orbit caches none of them.

## 10.3 What was given up

Search by meaning, search of pictures by what they show, video frames, OCR of scans, project detection by language and the follow-up model downloads. Windows Search covers names, dates, types and the text of indexed documents. To search another folder, add it in Windows Settings, Search, Searching Windows.

## 10.4 Settings

`%APPDATA%\orbit-rs\find.json`: `enabled`, `shortcut` (default Ctrl+Alt+Q), `speakResults`, `llmFallback` (off; only the user's own words go to the chosen provider, for requests the parser cannot read). Keys from older versions are ignored. The first start after the update deletes `%APPDATA%\orbit-rs\find\`.

## 10.5 Size

`orbit.exe` 4.9 MB (release profile: size optimisation, fat LTO, one codegen unit, abort on panic, stripped; no ONNX Runtime, no SQLite, no PDF or office readers). `Orbit-RS-Setup.exe` 5.1 MB. Installed: `orbit.exe` plus `uninstall.exe` (a copy of the installer), 9.5 MB.

## 10.6 Test

`cd src && cargo test -p orbit-find`. The unit tests cover the SQL (injection, type, date), ranking and privacy filtering. One test queries the real index and passes when the service is not running. Live check on this PC: the Find window answered "find the pdf about report" with three PDFs and their text snippets.

Not verified: latency on a very large index, and the French or Arabic query paths against the real index.

## 10.7 Audio and video transcription (proposal, issue #38)

Measured on this PC (8 cores, 16 threads), 2026-11-23, with faster-whisper 1.2.1 (CTranslate2, int8, CPU, greedy, VAD on) as a stand-in for a local model in Rust. Clip: 75 s of clean English speech made with edge-tts, so word error rate (WER) here is a best case; real recordings with noise and accents will be worse.

| Model | Disk | Extra RAM | 4 threads | 1 thread | WER |
|---|---|---|---|---|---|
| tiny | 75 MB | 200 MB | 3.5 s (0.05 x real time) | 7.2 s (0.10 x) | 1.3 % |
| base | 142 MB | 190 MB | 5.4 s (0.07 x) | 12.9 s (0.17 x) | 5.2 % |
| small | 464 MB | 430 MB | 15.5 s (0.21 x) | 39.0 s (0.52 x) | 3.9 % |

Load from disk takes 1 to 3 s. The first download took 41 s for tiny and 5 minutes for small on this connection.

What it would cost Orbit:
- Disk: 75 MB for tiny, which is 15 times the whole installed Orbit (9.5 MB). The removed design was dropped for 900 MB; tiny is a twelfth of that, but it brings back a model download.
- Storage: Windows Search does not index speech, so transcripts need their own store (text beside a hash of the file). That brings back the own index that 10.3 gave up.
- Time: one hour of recordings takes about 6 minutes of one core with tiny, or 31 minutes with small. A Videos folder with 50 hours would need about 5 core-hours with tiny.
- Code: the Rust side needs a speech runtime (whisper.cpp through `whisper-rs`, or ONNX Runtime through `ort`) and audio decoding through Media Foundation. Neither was measured in Rust here.

Recommendation: do not index audio in the background. If it is wanted, offer it on demand: a "Transcribe" action on one audio or video result, tiny model downloaded only on first use after a prompt, transcript kept in `%APPDATA%\orbit-rs\transcripts\` (not under `find\`, which the update in 10.4 deletes) and searched by name and text like other results, deleted with the rest of Find's data. This keeps the default install at 9.5 MB and costs nothing for people who never use it.
