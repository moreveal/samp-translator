# SAMP-1 · Fixed-target scoring with MADLAD

This historical experiment scores frozen targets from two different translators. The [player implementation](gpu-colors.md) now uses the same scoring bridge on MADLAD's own output only. Firefox never starts CUDA for color transfer.

## Reproduce

Run `./bench/score_gpu.ps1` from PowerShell with the local release CTranslate2 SDK in `target/gpu-cache`, MADLAD in `target/gpu-lab/models/madlad-v1`, MSVC x64, Python with SentencePiece and psutil, and nvidia-smi. The script loads the same CUDA bridge as the player in a separate process. Run `python -B bench/export_replay.py` to regenerate the ASI replay from `target/gpu-word-links.json`. Review changes to the committed replay before accepting a new runtime. Run `cargo test --locked --release --target i686-pc-windows-msvc -p samp-asi --lib exact_pair_byte_links_replay` without any model for presentation only.

The fixed [Firefox](frozen-holdout.jsonl) and [MADLAD](frozen-madlad.jsonl) pairs cover the same 32 inputs across RU ↔ EN and RU ↔ KO. MADLAD targets came from offline x64 worker D7FDC960 and were marked before scoring. The MADLAD targets omit the second bag in row 20 and the station in row 24. Both have an empty second reference. Row 22 maps two marks to one Korean word. Counts evaluate semantic links before handling color conflicts.

For each pair the model scores the supplied target with the full source and with each source item omitted in turn. There is no generation or decoder attention input. Each target item gets its unique largest mean token log probability drop above 0.1. Reverse swaps languages and inputs, then transposes links. Mutual keeps only links selected in both directions. The offline lexical indices count punctuation. Production code receives no word patterns. Target token identity and finite scores are mandatory.

| Frozen target | Rule | Correct / predicted | Correct / expected | All marks exact | Empty predictions |
| --- | --- | ---: | ---: | ---: | ---: |
| Firefox | Reverse | 53/58 | 53/64 | 24/32 | 2 |
| Firefox | Mutual | 46/46 | 46/64 | 18/32 | 14 |
| MADLAD | Reverse | 56/59 | 56/63 | 27/32 | 1 |
| MADLAD | Mutual | 49/49 | 49/63 | 22/32 | 11 |

On the separate ten diagnostic lines mutual recovered 8/14 items on Firefox and 9/14 on MADLAD with zero extras. Both missed the negative in “I disagree.” Reverse recovered 12/14 on each with zero extras. These results use the corrected punctuation index for “выключите” in diagnostic row 7. The old label pointed to the comma. Only the label changed. The same saved links were rescored.

On RTX 5070 with CTranslate2 4.9.5 INT8_FLOAT16, initialization took 2.97 s. Total device memory before/warm/after was 4344/7065/7078 MiB including other applications. Peak process working set was 3140 MiB. Both directions together took 109.10/125.45 ms p50/p95 for Firefox targets and 103.97/149.51 ms for MADLAD targets. An earlier Firefox pass measured 57.13/61.88 ms. These are isolated scoring times, excluding translation, IPC and game frames.

The [replay](score-replay.tsv) stores the case ID, exact source and target, marked input, expected rendering of the predicted links and UTF-8 byte edges. The ASI test checks every visible character and color across 84 pairs, four source IDs and two palettes with a nonwhite base. The first 72 nonnumeric cases and seven isolated integer cases use one whole plain request. A number may span several graphemes but must map exclusively to the exact original digits in one contiguous range. Duplicate, missing, merged and invented numbers invalidate the proposed mapping.

In three more cases the model spells out a digit or binds it to a whole Korean word. The pipeline rejects the candidate and protects the number while requesting surrounding phrases separately. Two Korean sources contain a counter attached to the digit. These bypass the full request from the start. The fallback fixture echoes each requested fragment without additional links. It tests digit identity, color boundaries and fallback routing. It does not evaluate the quality of translated fragments. The actual player service still uses its existing validated decoder protocol for contextual integers. The independent provider runs in the replay only. Presentation correctness does not establish semantic accuracy or in-game behavior.
