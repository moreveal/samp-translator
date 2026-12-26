# SAMP-1 · GPU color transfer

ASI `88CAF9E2`, worker `DEF50881`, RTX 5070, MADLAD-400 3B INT8/FP16. This checkpoint covers the offline worker and the hidden DX9 fixture. An actual SA-MP session remains outstanding.

## What changed

The shared GPU service used to decline every alignment request. A phrase containing several styles therefore inherited the draw's base color. Protected numbers and adjacent single-color phrases could still look correct.

The worker now decodes each mixed-color phrase as one plain sentence. It can also score a previously cached final answer. The ASI checks the visible bytes against that answer, validates grapheme boundaries and reuses the result for other surfaces and palettes. Color-only requests leave numbers, commands, navigation keys, tabs and line breaks in the document. Plain requests and draft previews skip scoring.

The [scorer](../crates/worker/src/gpu/links.rs) uses the existing [CTranslate2 bridge](../crates/worker/gpu/bridge.cpp). For each source word it measures how omitting a translated word affects the log probability of the source word. A unique peak above 0.1 nominates that target. Punctuation competes only with identical punctuation. When each target has one source field, scoring stops. Otherwise a forward pass checks competing fields and extra target words. A merge uses the strongest unique product of positive gains. An extra word requires both directions to select the same field. An isolated word also needs a reverse margin above ln 2. Missing links use the base color. This is model evidence and can still be wrong.

Scoring is bounded to 24 lexical items and 192 characters per side, 64 packed tokens per sequence, 256 target positions per batch and 512 per scoring direction. The last bound protects the shared draft queue. A 24-word synthetic cached pair took 1.47 s to score before that bound. The worker now returns it unstyled in 26 ms. The hardware regression checks that the worker keeps its complete plain translation and accepts a short request afterwards.

A word crossing a source style boundary is unlinked. Unsupported normalization, over-budget input, unavailable scoring or a scoring failure leaves the plain translation in the base color. Invalid replies never replace a cached final. Rejected alignments and successful fallbacks travel together through the bounded label cache so a new counter can reuse the phrase immediately.

The alternative of translating each color separately loses sentence context. Raw decoder attention was unreliable in the [frozen probe](frozen-results.md). Reusing the loaded model costs inference time and adds no new weights, downloads, library, driver change or license. Firefox remains independent. Revisit the scorer if mixed chat delays drafts on slower cards, if the 4 GiB device floor proves insufficient, or if an independent sample shows style spill. Disabling color support for the shared service restores the previous base-color fallback.

## Reproduce

1. Follow [BUILD.md](../docs/BUILD.md) and set `SAMP_GPU_TEST` to the absolute path of `target/gpu-lab` containing the verified `models/madlad-v1` installation. Run `./build-preview.ps1`. The hardware test returns early without this variable. Check the four tagged MADLAD lines in `target/preview/regression.log`.
2. Compare `target/preview/gpu-original.bmp` and `target/preview/gpu-chat.bmp`. These CP1251 fixtures reconstruct the two headings from player screenshots. The screenshots did not contain original server bytes. The English results preserve orange “Tutorial”, blue “Hours in Game”, gold “Today” and the current 0 and 17. Separate controls highlight “disagree” and both parts of “Turn it off” without highlighting “it”.
3. With the worker stopped, run `python -B -X utf8 bench/colored_chat.py` with psutil, nvidia-smi and the installed CPU models in `target/models`. Run [color_links.py](color_links.py) separately for the six-route diagnostic. Only one process can own a given MADLAD directory. Raw TSV results go under `target/`.

## Measurements

The 780 × 146 DX9 captures use synthetic timestamps. On the second row, solid blue pixels ran from x=124 to 225 in Russian and x=124 to 239 in English. Gold began at x=233 and x=246 respectively. On the first row, orange ended at x=205 and x=184. The first solid white text pixels followed at x=213 and x=192. These measurements exclude the antialiased edges and the clock. They establish the fixture's geometry only.

The [24 development lines](colored-chat.tsv) include status headings, reordered words, repeated words and negation. An initial run matched 19 GPU lines exactly. Grouping supporting words from the same field improved the replay to 22. The [16 additional lines](colored-chat-holdout.tsv) were marked against each model's plain outputs before predicting their colors, after the rule was fixed. Each set has equal numbers of RU→EN and EN→RU inputs. One annotator marked source fields with pipes and target ranges with bracketed source indices. The shift countdown only scores the heading because Firefox omitted the second field.

Exact requires every marked non-space character to belong to the correct field, with no extras. Counts exclude unmarked fields. Each styled reply must reproduce the plain translation. A refused alignment earns no highlights. Model wording can differ across engines. These small sets measure color transfer only.

| Set | Worker | Exact lines | Correct / expected characters | Extra | Plain p50 / p95 ms | Styled p50 / p95 ms |
|---|---|---:|---:|---:|---:|---:|
| Development | Firefox greedy | 20/24 | 377/379 | 8 | 55 / 81 | 55 / 81 |
| Development | MADLAD | 22/24 | 350/369 | 0 | 116 / 191 | 238 / 356 |
| Holdout | Firefox greedy | 14/16 | 273/273 | 6 | 52 / 71 | 52 / 71 |
| Holdout | MADLAD | 14/16 | 265/275 | 0 | 125 / 172 | 261 / 352 |

These are warm pipe timings for separate requests, including generation. They exclude queueing and drawing. Process start through READY took 4.68–4.72 s for CUDA and 69–70 ms per Firefox route with local files. Peak process working set was 3,123 MiB on CUDA and 68 MiB on CPU. Device-wide usage before, warm and after inference was 3,498 / 6,576 / 6,468 MiB on the holdout, including other applications. No minimum-spec GPU was tested.

The local release suite passed 162 tests including 37 named regression cases. The separate hidden chat and menu fixture captured 34 images and timed 100 submissions including Present. Median was 6.219 ms, p95 was 6.568 ms and the maximum was 6.932 ms. This measures rendering independently of model inference.

The GPU missed part of a multiword “vehicle” translation and attributed “Не” to “Do” in the garage example. The development replay missed two words in the belt instruction and assigned repeated “box” nouns to surrounding fields. The six-route diagnostic also shows incomplete coverage for Korean words split by color tags. Keep SAMP-1 open for these errors and [private client checks](../docs/R3-SESSION.md).
