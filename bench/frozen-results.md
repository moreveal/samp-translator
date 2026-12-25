# Frozen translation alignment probe

Historical measurements below predate the correction of diagnostic row 7. The target verb follows a comma, so its zero-based index is 2. See the [fixed-target scoring replay](gpu-score.md) for updated CUDA measurements.

See the [independent Firefox holdout](frozen-holdout.md) for a separate 32-line test and measured 4-bit checkpoint size.

SAMP-1, offline lab only. Ten source lines per translator cover RU ↔ EN, RU ↔ KO, negation, repeated words, reordering and a discontinuous target. This small diagnostic set includes acceptance examples and is unsuitable for tuning or making release claims.

[Frozen pairs](frozen-pairs.jsonl) contain the exact final strings and manual labels. Each mark is a distinct style. Indices start at zero and count punctuation as separate items under `lexical` in [score_attention.py](score_attention.py). Aligners receive only source and target words. For each mark the predicted target set is the union of links from its source words. Precision and recall count marked target items. Exact requires every mark on a line to match. Extra counts wrongly highlighted items. Empty counts marks with no predicted link. Each translator has 12 marks covering 14 items.

| Translator | Aligner | Precision | Recall | Exact | Extra | Empty | Alignment p50 / p95 ms |
|---|---|---:|---:|---:|---:|---:|---:|
| MADLAD CUDA | SimAlign | 8/10 | 8/14 | 4/10 | 2 | 3/12 | 22.87 / 25.79 |
| Firefox CPU | SimAlign | 8/10 | 8/14 | 4/10 | 2 | 2/12 | 22.82 / 26.29 |
| MADLAD CUDA | Awesome | 10/11 | 10/14 | 6/10 | 1 | 1/12 | 21.61 / 27.80 |
| Firefox CPU | Awesome | 10/12 | 10/14 | 5/10 | 2 | 1/12 | 23.46 / 35.21 |
| MADLAD CUDA | Compact | 9/11 | 9/14 | 5/10 | 2 | 1/12 | 9.63 / 11.43 |
| Firefox CPU | Compact | 9/11 | 9/14 | 4/10 | 2 | 2/12 | 10.05 / 12.70 |

All three miss the negation mark in “Я не согласен.” → “I disagree.” Firefox renders “команду” as “team” in the prohibition. This translation error falls outside the scored prohibition mark. MADLAD writes “two” for “2”. A semantic match here cannot authorize changing a protected number. The raw MADLAD attention maximum lands on the leading SentencePiece space token in every captured row. No attention data enters these three independent methods.

## Cost and decision

Intel Core i7-14700KF, RTX 5070. All aligners ran on CPU in separate Python processes, four Torch threads, one warmup, three calls per pair, 30 samples per row, nearest-rank percentiles. Model initialization excludes Python imports and includes in-memory conversion. Working set includes Python and loaded libraries, with a 352 MiB baseline. Weight sizes exclude tokenizers.

| Method | Load ms | Final / peak working set MiB | Original weights bytes |
|---|---:|---:|---:|
| SimAlign | 759 | 727 / 727 | 714290682 |
| Awesome | 764 | 1425 / 1448 | 1086292375 |
| Compact | 1315 | 1755 / 1780 | 1086292375 |

SimAlign uses BPE intersection at layer 8. Awesome implements the layer 8 mutual softmax threshold 0.001 from Awesome-Align with BERT word-piece mappings. Compact discards the last four layers, dynamically quantizes linear layers to signed INT8 and uses 8-bit weight-only embedding quantization. It consumes the same full checkpoint before conversion. Its faster calls cost accuracy and higher peak memory. Keep all three out of the player package. Next test an independently annotated holdout with a smaller prepacked model and explicit abstention on conflicting styles.

Translation-only p50 / p95 were 47.79 / 85.54 ms for Firefox via worker IPC and 97.32 / 121.85 ms for MADLAD via the probe DLL. MADLAD with attention took 103.28 / 121.67 ms. Each uses five timed calls per line after dropping the first. These are separate measurements with different boundaries. They do not measure display latency, frame time, queue contention, VRAM, low-end PCs or live clients.

## Reproduction

Run from the repository root in an isolated Python 3.11 lab with Torch 2.8.0, Transformers 4.53.3, SimAlign 0.4 and psutil. Python is only a benchmark dependency. The installed SimAlign license is MIT and Awesome-Align is BSD-3-Clause. Local model directories under `target/audit2` use the following model-card licenses and revisions.

- [bert-base-multilingual-cased](https://huggingface.co/google-bert/bert-base-multilingual-cased/tree/3f076fdb1ab68d5b2880cb87a0886f315b8146f8), Apache-2.0.
- [awesome-align-with-co](https://huggingface.co/aneuraz/awesome-align-with-co/tree/777756717e1fa9556e304d4d5db173ee386b9c16), BSD-3-Clause.

```powershell
$env:HF_HUB_OFFLINE = '1'
$python = 'target/audit2/align/Scripts/python.exe'
foreach ($method in 'simalign','awesome','compact') {
    & $python -X utf8 bench/score_attention.py $method
    if ($LASTEXITCODE) { throw $method }
}
```

To audit translator outputs separately, first generate `target/audit2/attention.jsonl` with [the MADLAD probe](attention.py). With [the worker models](../crates/worker/models.txt) already cached under `target/models`, run `bench/frozen_capture.py` and then `bench/score_attention.py verify`. The latter checks both captures against the frozen labels. Firefox runs in offline mode with plain UTF-8 input after READY. The x64 release worker SHA256 was `446f2fc6befcb4db5918e67077f370fed9577bed8c948f3a483ce6f76f171159`. If translations change, review the target marks before rescoring.


## Optional CUDA attention probe

The diagnostic build of [bridge.cpp](../crates/worker/gpu/bridge.cpp) uses the final boolean argument to request attention instead of streaming. Never package this bridge. The normal worker continues to use the streaming ABI. Compile only after the normal GPU build has prepared its headers and import library. From an x64 MSVC developer shell, with a separate lab Python containing SentencePiece 0.2.1 and psutil, run the following.

```powershell
New-Item -ItemType Directory -Force target/audit2 | Out-Null
Push-Location target/audit2
try {
    cl /nologo /utf-8 /MD /EHsc /std:c++17 /O2 /LD /DST_ATTENTION_PROBE /I ../gpu-cache/CTranslate2-4.9.5/include ../../crates/worker/gpu/bridge.cpp ../gpu-cache/ct.lib /link /OUT:probe.dll
    if ($LASTEXITCODE) { throw 'Probe compilation failed' }
} finally { Pop-Location }
python -X utf8 bench/attention.py
```

The test root is `target/gpu-lab/models/madlad-v1`. On the RTX 5070, CTranslate2 4.9.5 returned identical final translations with and without attention for all ten pairs. Each matrix had one row per final piece, with source columns including the leading whitespace piece, language prefix and EOS. Every maximum landed on the initial whitespace piece. Raw maxima are unsuitable as links. Callback compatibility with simultaneous attention was not tested. No matrix is saved by the player build.
