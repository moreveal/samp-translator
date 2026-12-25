# Color links in the release worker

Historical measurements below used the previous beam implementation. Beam search now declines decoder links before inference and returns the ordinary translation in the base color. Greedy decoding is unchanged.

Run `python -B bench/color_links.py` from the repository root with Python 3, psutil,
nvidia-smi, the release x64 worker and installed test packages. The script uses
`offline` and `offline-beam3` for the CPU passes and rejects links whose
text differs from the selected final translation. No game is involved.
The 96-row matrix is in `target/color-links.tsv`. Each row includes the mode,
direction, source segments, zero-based highlight indices, plain translation,
aligned runs with source indices, timings and transport status. Pipes denote
segment boundaries in the file. The worker receives its normal binary control
characters on CPU and plain sentences on CUDA.

Worker SHA-256 `D7FDC9609210D839D676ECFB4BB31D66B56A8B6058E1D30DBFBF5199040C303E`.
Firefox RU↔EN and KO→EN 3.1, EN→KO 3.0 from the worker manifest.
RU↔KO uses English as a pivot on CPU. MADLAD-400 3B v1 uses direct
CUDA INT8/FP16 translation on an NVIDIA GeForce RTX 5070. The bridge
explicitly selects CUDA and completes its inference probe before READY.
Device-wide used memory went from 3839 to 6810 MiB during the GPU run.
Other applications share this counter.

One warm replay per mode, 32 timed sentences each, measured at the worker
pipe. The plain request precedes the aligned request. Startup, the warmup
sentence and rendering are excluded. Peak working set is per process across
both request types.

| Mode | Plain p50 / p95 ms | Aligned p50 / p95 ms | Peak MiB | All highlights linked | Partial or missing | Empty |
| --- | ---: | ---: | ---: | ---: | ---: | ---: |
| Firefox greedy | 57.00 / 143.15 | 59.31 / 142.36 | 55–141 | 24 | 6 | 2 |
| Firefox beam 3 | 140.20 / 346.97 | 187.60 / 494.89 | 55–141 | 21 | 5 | 6 |
| MADLAD CUDA | 138.42 / 391.07 | unavailable | 3123 | unavailable | unavailable | unavailable |

CUDA produced 32 translations. Its current protocol carries no target links.
The previous beam worker returned links for a different final sentence in
three cases. The new worker checks each pivot leg against beam decoding.
It refused those three and one RU→KO pivot with a changed intermediate
sentence. All 96 plain translations stayed identical. The extra decode
increases latency on beam requests. The default greedy path is unchanged.

| Direction | Samples per mode | Greedy missing / empty | Beam 3 missing / empty |
| --- | ---: | ---: | ---: |
| RU→EN | 7 | 0 / 0 | 0 / 1 |
| RU→KO | 7 | 0 / 0 | 0 / 1 |
| EN→RU | 5 | 2 / 0 | 1 / 1 |
| EN→KO | 5 | 1 / 2 | 1 / 2 |
| KO→RU | 4 | 2 / 0 | 2 / 1 |
| KO→EN | 4 | 1 / 0 | 1 / 0 |

## Review of the four RU→EN controls

- Firefox assigned the article “The” and the preposition “by” to Alexei in
  “The red car was bought by Alexei.” The adjective and name moved correctly
  but color spread to unrelated words. CUDA returned “Alexey bought the red car.”
- Firefox linked “not allowed” together but translated “команду” as “team”.
  CUDA retained “command”.
- Firefox linked “disagree” to the negation and preserved the full word.
- Firefox linked “Turn” and “off” separately, excluding “it”. On the reverse
  EN→RU route at least one source highlight lacked a link.

All-highlights-linked counts only the presence of each source index. It does
not measure semantic correctness. In the independent two-brother example
both engines made the cars the buyers. Both empty greedy replies were EN→KO
on the blue car and north gate samples. The worker-only fixture bypasses ASI
validation and drawing. The actual client refusal rate, native surfaces, frame
time, automatic GPU failure recovery and remaining language pairs still
require separate evidence. Keep SAMP-1 open.
