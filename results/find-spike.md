# Orbit Find spike (issue #1)

Measured on the owner's PC (16 logical cores, Windows 11), release build, 2026-11-17. Spike code: `src/spikes/find-embed`.

## Embedding runtime

- `fastembed` 5 (ONNX Runtime through `ort`) builds in this workspace. ONNX Runtime is linked statically: the spike exe is 28 MB and no DLL is needed.
- Default `MultilingualE5Small` in fastembed is the fp32 model: 470 MB download, load 1.65 s, query 8 ms, 32 passages 105 ms, peak RSS 984 MB. Too heavy.
- Quantized `Xenova/multilingual-e5-small` `model_quantized.onnx`, loaded through `UserDefinedEmbeddingModel`: 118 MB download (+17 MB tokenizer), load 1.3 s, query 6 to 8 ms, 32 passages 97 ms, dimension 384.
- Memory with the quantized model: peak 761 MB while loading and batching, steady 464 MB working set after use. Orbit idles at 48 MB, so the model must load lazily and unload after an idle period; indexing is the only time it stays resident.

## Cosine is not a probability

Query "rapport sur la cybersécurité" against a French security passage scored 0.840 and against a cake recipe 0.789. The Arabic query against the French passage scored 0.808. E5 scores sit in a narrow band, so a fixed percentage or a naive threshold would be wrong. The no-result rule (issue #15) must be calibrated on the corpus (issue #23), not guessed.

## Vector storage: brute force is enough

Top-10 scan, one thread, 384 dimensions:

| Vectors | int8 | f32 |
|---|---|---|
| 10,000 | 0.9 ms (3 MB) | 2.8 ms (15 MB) |
| 100,000 | 10.3 ms (38 MB) | 30.0 ms (153 MB) |
| 1,000,000 | 103 ms (384 MB) | not run |

Decision: int8 brute force in a memory-mapped file for Milestone 1. No ANN library (`usearch`, `sqlite-vec`) until a real index passes about 1M vectors. This removes a dependency and keeps incremental add and remove trivial. int8 quantisation costs recall; issue #11 measures it against f32 on the synthetic corpus.

## Not measured yet

CLIP ViT-B/32 (Milestone 2): sizes and speed. Installer size with the embedding runtime: the runtime is in the exe, so the app binary grows by about 20 MB or more; to be measured when the crate is wired in.
