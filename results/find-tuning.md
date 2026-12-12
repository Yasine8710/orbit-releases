# Orbit Find ranking evaluation and tuning

Run with `ORBIT_FIND_WRITE_TUNING=1 cargo test --release -p orbit-find --test ranking_eval -- --nocapture` (test `ranking_eval.rs`). Corpus: 800 synthetic files per seed, seeds [42, 7, 11], hashing embedder with 256 dimensions. Queries per seed: 12 content (the topic words plus one rare word), 38 name (14 from the corpus golden list: exact file names, 2 unicode or accent-folded; plus 24 added here: each topic's handbook name with one letter missing, and with the word "final" left out), 2 nonsense. Totals add the 3 seeds: 36 content, 114 name and 6 nonsense queries.

What the metrics mean: name @1 and @5 are the share of exact-name queries whose file is first, or within the first five, content @1 and @5 the same for queries that describe the text (the file name says nothing), nothing the nonsense queries that correctly return no result. Total counts name @1 + content @5 + nothing.

## What this can and cannot tell us

The hashing embedder is not a language model. It hashes words into buckets, so "similar" means "shares words", there are no synonyms and no paraphrase, and its cosine values sit in a different range from the real model. The conclusions below are valid for the ranking mechanics (rank fusion constants, name tiers, keyword against semantic weight). They say nothing about the real-model cosine floor (0.82 for text, 0.25 for pictures) or the margins that depend on it; those must be tuned on real-model scores and are left unchanged. The corpus also has no age signal (every file was just written), so `recent_boost` cannot be evaluated here and stays as it is. The query set is small and comes from three corpora of one structure, so only a large effect should be believed.

## Defaults

| Setting | name @1 | name @5 | content @1 | content @5 | nothing | total |
|---|---|---|---|---|---|---|
| shipped defaults | 111/114 | 111/114 | 36/36 | 36/36 | 6/6 | 153/156 |

Queries the defaults miss (same in every seed unless listed twice):

- `lw handbook final` expects ["law-handbook-final.md"], got []

## One setting at a time around the defaults

| Setting | name @1 | name @5 | content @1 | content @5 | nothing | total |
|---|---|---|---|---|---|---|
| k = 10 | 111/114 | 111/114 | 36/36 | 36/36 | 6/6 | 153/156 |
| k = 30 | 111/114 | 111/114 | 36/36 | 36/36 | 6/6 | 153/156 |
| k = 60 | 111/114 | 111/114 | 36/36 | 36/36 | 6/6 | 153/156 |
| k = 100 | 111/114 | 111/114 | 36/36 | 36/36 | 6/6 | 153/156 |
| k = 200 | 111/114 | 111/114 | 36/36 | 36/36 | 6/6 | 153/156 |
| keyword = 0 | 111/114 | 111/114 | 36/36 | 36/36 | 6/6 | 153/156 |
| semantic = 0 | 111/114 | 111/114 | 36/36 | 36/36 | 6/6 | 153/156 |
| keyword = 0.5 | 111/114 | 111/114 | 36/36 | 36/36 | 6/6 | 153/156 |
| semantic = 0.5 | 111/114 | 111/114 | 36/36 | 36/36 | 6/6 | 153/156 |
| keyword = 1 | 111/114 | 111/114 | 36/36 | 36/36 | 6/6 | 153/156 |
| semantic = 1 | 111/114 | 111/114 | 36/36 | 36/36 | 6/6 | 153/156 |
| keyword = 2 | 111/114 | 111/114 | 36/36 | 36/36 | 6/6 | 153/156 |
| semantic = 2 | 111/114 | 111/114 | 36/36 | 36/36 | 6/6 | 153/156 |
| keyword = 4 | 111/114 | 111/114 | 36/36 | 36/36 | 6/6 | 153/156 |
| semantic = 4 | 111/114 | 111/114 | 36/36 | 36/36 | 6/6 | 153/156 |
| name weights 10 / 3 / 2 / 1 (default) | 111/114 | 111/114 | 36/36 | 36/36 | 6/6 | 153/156 |
| name weights 5 / 3 / 2 / 1 | 111/114 | 111/114 | 36/36 | 36/36 | 6/6 | 153/156 |
| name weights 20 / 5 / 2 / 0.5 | 111/114 | 111/114 | 36/36 | 36/36 | 6/6 | 153/156 |
| name weights 10 / 6 / 4 / 2 | 111/114 | 111/114 | 36/36 | 36/36 | 6/6 | 153/156 |
| name weights 10 / 3 / 1 / 0.5 | 111/114 | 111/114 | 36/36 | 36/36 | 6/6 | 153/156 |
| name weights 3 / 2 / 1 / 0.5 | 111/114 | 111/114 | 36/36 | 36/36 | 6/6 | 153/156 |
| semantic_floor = 0 | 81/114 | 111/114 | 15/36 | 36/36 | 0/6 | 117/156 |
| semantic_floor = 0.5 | 111/114 | 111/114 | 29/36 | 36/36 | 6/6 | 153/156 |
| semantic_floor = 0.7 | 111/114 | 111/114 | 36/36 | 36/36 | 6/6 | 153/156 |
| semantic_floor = 0.82 | 111/114 | 111/114 | 36/36 | 36/36 | 6/6 | 153/156 |
| semantic_floor = 0.9 | 111/114 | 111/114 | 36/36 | 36/36 | 6/6 | 153/156 |
| semantic_margin = 0 | 111/114 | 111/114 | 36/36 | 36/36 | 6/6 | 153/156 |
| semantic_margin = 0.02 | 111/114 | 111/114 | 36/36 | 36/36 | 6/6 | 153/156 |
| semantic_margin = 0.05 | 111/114 | 111/114 | 36/36 | 36/36 | 6/6 | 153/156 |
| semantic_margin = 0.1 | 111/114 | 111/114 | 36/36 | 36/36 | 6/6 | 153/156 |
| semantic_margin = 0.3 | 111/114 | 111/114 | 36/36 | 36/36 | 6/6 | 153/156 |
| recent_boost = 0 | 111/114 | 111/114 | 36/36 | 36/36 | 6/6 | 153/156 |
| recent_boost = 0.15 | 111/114 | 111/114 | 36/36 | 36/36 | 6/6 | 153/156 |
| recent_boost = 0.5 | 111/114 | 111/114 | 36/36 | 36/36 | 6/6 | 153/156 |

## Grid

972 combinations: k in 30/60/120, keyword weight 0.5/1/2, semantic_floor 0.6/0.75/0.82/0.9, semantic_margin 0.02/0.05/0.1, recent_boost 0/0.15/0.3, name weights (exact/prefix/words/fuzzy) 10/3/2/1, 5/3/2/1 or 20/5/2/0.5. Semantic weight stays 1 (keyword weight is the ratio).

Best total in the grid: 153 of 156. Combinations at that total: 972 of 972. The shipped defaults score 153 and are in that set.

Every combination reaches the same total: this query set cannot tell the settings apart, so there is nothing to tune on it.
