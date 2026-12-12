# Orbit Find benchmarks

Measured on the owner's PC (16 logical cores, Windows 11, release build), 2026-11-17, with `cargo run --release -p orbit-find --example bench -- <files> [--write]`. The corpus is the seeded synthetic one in `src/crates/orbit-find/src/corpus.rs` (seed 42: text, markdown and csv documents about twelve topics, plus planted answers). Numbers are from this hardware only; nothing here is a promise for another PC.

Two embedders are used, and the difference matters:

- **Hashing stand-in** (256 dimensions): hashes words into buckets. It is instant, understands no synonyms, and is used to measure the engine itself (database, keyword search, vector scan, ranking) at scale.
- **Real model** (multilingual-e5-small int8, 384 dimensions): used for the indexing cost and the memory a real index needs, on a smaller corpus because embedding is slow.

Warm latency repeats the same query 60 times, so the real-model rows include a cache hit for the query embedding; a first, uncached query adds about 7 ms (results/find-spike.md).

## Summary against the targets

| Target | 20,000 files | 100,000 files | Verdict |
|---|---|---|---|
| Exact filename under 100 ms | 1 ms | 1 ms (p95) | met |
| Hybrid search under 300 ms | 34 ms (p95) | 50 ms (p95) | **met** at both sizes (was missed at 100k) |
| Semantic search under 500 ms (models loaded) | 9 ms (p95) | 20 ms (p95) | met, with the stand-in; real model measured at 3,000 files only |

The numbers above are after the performance fix described below, from the second run of the benchmark on 2026-11-17. The first measurement missed the hybrid target at 100,000 files (p95 about 505 ms). The cause was the keyword stage: SQLite FTS5 BM25 ranked every chunk that contains any query word when no chunk contains all of them, and then spent a join and a snippet query per row on top. Exact filename search is fast because exact and prefix matches use an indexed range scan, and the typo-tolerant name scan only runs for short queries that matched nothing else.

### Before and after

Same machine, same corpus, same session for the "before" and "after" columns of the rerun (the PC was busy with other work, so absolute numbers are higher than a quiet run would give and indexing took longer than in the tables below; only the before and after comparison is meaningful). The first measurement (2026-11-17, quiet PC) is shown for reference.

| Measure | First measurement | Rerun before the fix | After the fix |
|---|---|---|---|
| Hybrid, 100,000 files, p50 / p95 | 450 / 506 ms | 200 / 211 ms | 48 / 50 ms |
| Semantic query, 100,000 files, p50 / p95 | 367 / 409 ms | 401 / 461 ms | 19 / 20 ms |
| Hybrid, 20,000 files, p50 / p95 | 109 / 129 ms | 49 / 55 ms | 20 / 34 ms |
| Semantic query, 20,000 files, p50 / p95 | 103 / 105 ms | 41 / 42 ms | 7 / 9 ms |
| Keyword stage, 100,000 files, hybrid query (single run) | 275 to 390 ms | 288 ms | 32 ms |
| Keyword stage, 100,000 files, semantic query (single run) | not recorded | 336 ms | 4 ms |

What changed in `keyword.rs` (the ranking and the results for the golden queries are unchanged; the end-to-end golden test and the ranking evaluation pass):

- The query is no longer widened to "any word" with every word. Words are counted first (a capped count of at most 2,000 chunks per word, about 1 ms for the most common word at 100,000 files). A word found nowhere is dropped without scanning anything, which also skips the all-words query. If no chunk has all the words, the most common word is dropped one at a time while two or more remain, and only then are chunks with any of the three rarest words ranked.
- BM25 now ranks inside the FTS query alone and the top rows are joined to the chunk and file tables afterwards. The old query joined both tables for every matching chunk before sorting (about 70 ms for 16,000 matches against 17 ms without the joins). With a filter (file type, date) the ranked list is made wider and the exact slow query only runs if that leaves too few files.
- Snippets are built with whole-word matching first. A prefix term was re-expanded for every hit (about 1.3 ms each, 66 ms for 50 hits); whole-word matching costs 0.16 ms each. Words matched only as a typed prefix fall back to the prefix form, so the marking in the snippet is unchanged for them.
- Prepared statements in `search.rs` are cached per connection.

What is still slow, so nobody is surprised: a single very common word still ranks every chunk that contains it (one word, no pruning possible), and the all-common-words case costs about 30 ms at 100,000 files. The vector scan is brute force (about 12 ms for 222,000 vectors of 256 dimensions) and grows linearly; at a million files it will need a look. Real-model latency adds the query embedding (about 7 ms uncached) and was only measured at 3,000 files.

Indexing with the real model is slow because embedding dominates: about 50 chunks per second on this CPU, 23 files per second, so 100,000 files would take over an hour. It runs at background priority and is incremental (a file is embedded once), but the first full index of a large folder is a long job. The model also holds about 560 MB (800 MB at peak) while indexing, and is unloaded after two idle minutes.

## 20,000 files (hashing stand-in)

### Indexing

| Measure | Value |
|---|---|
| Files indexed | 19999 |
| Indexing time (balanced profile, 2 workers) | 32.8 s |
| Throughput | 609 files/s |
| Chunks embedded | 44512 |
| Index folder size (database + vectors) | 56.2 MB |
| Memory after indexing (working set / peak) | 22 MB / 31 MB (before: 5 MB) |

### Search latency (warm, ms)

| Query | p50 | p95 | max | Target |
|---|---|---|---|---|
| Exact filename | 0.3 | 0.6 | 0.7 | met (p95 under 100 ms) |
| Hybrid (words + meaning) | 20.4 | 33.7 | 34.5 | met (p95 under 300 ms) |
| Semantic (specific topic query) | 6.5 | 9.3 | 9.5 | met (p95 under 500 ms) |

Cold start (open the database and vectors, answer the first query): 86 ms (30 results). Latency rows are after the keyword fix, see "Before and after".

## 100,000 files (hashing stand-in)

### Indexing

| Measure | Value |
|---|---|
| Files indexed | 99999 |
| Indexing time (balanced profile, 2 workers) | 180.1 s |
| Throughput | 555 files/s |
| Chunks embedded | 222052 |
| Index folder size (database + vectors) | 282.4 MB |
| Memory after indexing (working set / peak) | 74 MB / 86 MB (before: 5 MB) |

### Search latency (warm, ms)

| Query | p50 | p95 | max | Target |
|---|---|---|---|---|
| Exact filename | 0.9 | 1.0 | 2.3 | met (p95 under 100 ms) |
| Hybrid (words + meaning) | 47.8 | 49.5 | 51.4 | met (p95 under 300 ms) |
| Semantic (specific topic query) | 18.8 | 19.8 | 20.2 | met (p95 under 500 ms) |

Cold start (open the database and vectors, answer the first query): 258 ms (30 results). Latency rows are after the keyword fix, see "Before and after"; the first measurement was 3.0 / 450.4 / 367.1 ms p50 and a cold start of 846 ms.

## 3,000 files (real model, multilingual-e5-small int8)

### Indexing

| Measure | Value |
|---|---|
| Files indexed | 2999 |
| Indexing time (balanced profile, 2 workers) | 134.3 s |
| Throughput | 22 files/s |
| Chunks embedded | 6615 |
| Index folder size (database + vectors) | 8.5 MB |
| Memory after indexing (working set / peak) | 548 MB / 803 MB (before: 10 MB) |

### Search latency (warm, ms)

| Query | p50 | p95 | max | Target |
|---|---|---|---|---|
| Exact filename | 0.6 | 0.7 | 0.9 | met (p95 under 100 ms) |
| Hybrid (words + meaning) | 43.8 | 52.0 | 52.4 | met (p95 under 300 ms) |
| Semantic (specific topic query) | 33.3 | 45.9 | 47.7 | met (p95 under 500 ms) |

Cold start (open the database and vectors, answer the first query): 55 ms (30 results).

Stage timings behind the latency rows are printed by the benchmark on stderr (`breakdown` lines): names, keyword and semantic.

Cold start above does not include loading the model, which takes about 1.3 s on the first meaning search after the app starts or after an idle unload (results/find-spike.md). Name and text results do not wait for it.
