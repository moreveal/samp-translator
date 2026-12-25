# SAMP-1 · Fixed-target contrast on Firefox CPU

Keep the method in the lab. Even the more precise mutual rule missed four of 16 lines, including both English negative contractions. The warm p95 cost was 318 ms per sentence pair before rendering or IPC. The experiment adds no release dependency or player setting.

## Method

The [ignored worker test](../crates/worker/src/contrast_test.rs) uses only the 16 direct RU ↔ EN pairs in the [frozen holdout](frozen-holdout.jsonl). It reads the saved Firefox target verbatim and never generates a translation. Both sides must round-trip through the shared vocabulary. The test verifies source IDs against the engine, then encodes the complete source once.

At each target position the decoder receives the previous **saved** token, starting with the model's EOS seed. The test computes the log probability of the actual next token using a full vocabulary projection and log-softmax. It repeats this teacher-forced pass with fresh decoder state for every source item, excluding only the encoder rows overlapping that item. The other rows and source EOS stay in order. The score for a source and target item is the mean decrease in the target pieces' log probabilities relative to the complete source.

The [scorer](contrast.py) verifies the texts and dimensions against the frozen JSONL. It applies the [existing lexical and scoring rules](frozen-results.md), including separate punctuation and the union of links for a multi-item source mark. The **target** rule picks the unique largest positive decrease in each target column. The **mutual** rule also requires the same target to be the unique best in the source row. Both use the same matrix. Neither rule sees the gold marks before scoring.

## Results

| Route | Selection | Precision | Recall | Exact lines | Extra items | Empty marks |
| --- | --- | ---: | ---: | ---: | ---: | ---: |
| RU → EN | Target | 18/29 | 18/18 | 2/8 | 11 | 0/14 |
| RU → EN | Mutual | 12/14 | 12/18 | 5/8 | 2 | 0/14 |
| EN → RU | Target | 15/15 | 15/16 | 7/8 | 0 | 1/16 |
| EN → RU | Mutual | 15/15 | 15/16 | 7/8 | 0 | 1/16 |
| Combined | Target | 33/44 | 33/34 | 9/16 | 11 | 1/30 |
| Combined | Mutual | 27/29 | 27/34 | 12/16 | 2 | 1/30 |

With the mutual rule, both occurrences of “деньги” pointed to the article before “money”. “Не” covered only the first item of “Don't”. “нельзя” pointed only to the apostrophe in “can't”. Both rules left “unlock” without its expected “открыть” link. The [previous Q4 probe](frozen-holdout.md) reported 14/16 exact on these two directions. Its published latency spans four directions and a different runtime.

| Route | Calls | p50 | p95 |
| --- | ---: | ---: | ---: |
| RU → EN | 24 | 203.95 ms | 319.14 ms |
| EN → RU | 24 | 218.97 ms | 306.73 ms |
| Combined | 48 | 218.97 ms | 318.30 ms |

The Windows x64 release test warmed up on the first pair of each route and ran each pair three times. The three matrices per pair matched exactly. Timings use nearest-rank percentiles and include tokenization, the source encoder, all forced decoder passes and matrix assembly. Loading, logging and Python link selection are excluded.

## Limits

Each pair costs one full decoder pass plus another per source item, including punctuation. Context from the omitted item can survive in the other encoder rows. Removing rows also changes attention normalization. A score therefore measures sensitivity to an omission and cannot establish semantic correspondence by itself. A piece spanning multiple lexical items contributes to each overlapping item. The mutual rule inherently loses one-to-many links. Neither rule validates output styles, complex Unicode, pivot routes, GPU models or live performance. No threshold was fitted on this small, previously examined holdout.

## Reproduce

From the repository root in PowerShell 7 with the existing local packages, bridge and Cargo cache, run

```powershell
$env:SAMP_BRIDGE = (Resolve-Path target/gpu-cache/bridge.dll).Path
$env:RUSTFLAGS = '-C target-feature=+crt-static'
$env:CARGO_NET_OFFLINE = 'true'
cargo test --release --locked --target x86_64-pc-windows-msvc -p samp-worker --bin samp-worker contrast_test:: -- --ignored --nocapture *> target/goal-contrast.log
if ($LASTEXITCODE) { throw 'Contrast test failed' }
python -B bench/contrast.py
```

The scorer uses the Python standard library. The fixture reader expects the current JSONL field spelling and unescaped text. Any fixture change requires verifying the parsed texts and the lexical item boundaries again.

## Word boundary check

After generating both the contrast log and the [GPU links](gpu-score.md), run `python -B bench/word_boundaries.py` with the lab's Python regex module (2026.12.23). This uses Unicode word boundaries to pool saved CPU score columns before selecting links. Original annotations and token indices stay unchanged. Exact CPU results went from 12 to 13 of 16, but false highlights rose from two to three. Projecting already selected GPU links onto complete words only when a group has a single source increased reverse exact matches from 24 to 25 on Firefox and 27 to 28 on MADLAD, both out of 32. Mutual exact matches stayed at 18 and 22. Keep this experiment outside the player. Grouping alone does not recover the missing links.
