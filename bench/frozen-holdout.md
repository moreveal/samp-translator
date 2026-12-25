# Independent Firefox holdout

SAMP-1, offline CPU lab. The [32 new player lines](frozen-holdout.jsonl) share no source sentence with the [diagnostic set](frozen-pairs.jsonl). Each direction has eight lines. Source marks were set before capture. The actual plain Firefox results were annotated before running any aligner on these lines. No model parameters or thresholds were fitted on the holdout. This is a small single-annotator study.

The [diagnostic scoring rules](frozen-results.md) apply. Links are scored before rendering. There are 60 marks with 64 target items. Apostrophes inside negative contractions count as separate items in the full marked contraction. In “Мне нужно 5 минут.” the two source marks both correspond to “5분이”. Both links can be right while their colors conflict. A renderer still has to abstain on ambiguous styles. Even exact links do not demonstrate safe markup transfer.

| CPU aligner | Precision | Recall | Exact | Extra | Empty | Exact RU→EN / EN→RU / RU→KO / KO→RU |
|---|---:|---:|---:|---:|---:|---|
| SimAlign | 56/64 | 56/64 | 23/32 | 8 | 1/60 | 5 / 8 / 6 / 4 |
| Awesome | 57/64 | 57/64 | 23/32 | 7 | 2/60 | 6 / 8 / 7 / 2 |
| Compact INT8 | 56/72 | 56/64 | 19/32 | 16 | 2/60 | 4 / 8 / 6 / 1 |
| Packed Q4 | 57/64 | 57/64 | 23/32 | 7 | 2/60 | 6 / 8 / 7 / 2 |

Q4 alone would still miss the Korean negation in “차를 팔지 마세요.” → “Не продавайте автомобиль.” It links “마세요” to “продавайте”. Separate translation defects include “за больницей” → “for the hospital”, a bus that “вылетел” and “3개를” → “три” with the digit lost. The benchmark scores semantic associations and never authorizes replacing a protected value.

## Resource measurements

Intel Core i7-14700KF, Torch CPU with four threads, separate processes and one warmup. Each pair was aligned three times. Reported latencies are nearest-rank percentiles across 96 calls per method. Startup measures loading and any conversion after imports. Baseline Python working set was 352 MiB. The machine was shared and these timings are illustrative.

| Aligner | Load ms | Alignment p50 / p95 ms | Final / peak working set MiB |
|---|---:|---:|---:|
| SimAlign | 1014 | 27.49 / 42.80 | 731 / 731 |
| Awesome | 1338 | 25.34 / 43.91 | 1427 / 1449 |
| Compact INT8 | 1603 | 23.04 / 44.22 | 1757 / 1781 |
| Packed Q4 | 1201 | 17.00 / 27.08 | 963 / 1007 |

Firefox startup to READY took 130 / 68 / 177 / 150 ms in the direction order above. Worker translation alone took 64.48 / 135.29 ms p50 / p95 across 160 requests after dropping the first call per line. The plain UTF-8 offline worker SHA256 was `6d395f8f9c17e310b055272d2254aa5b15c858f6e1db601b78d998a5ef14a441`.

The [Q4 experiment](frozen_q4.py) retains eight encoder layers of the same Awesome checkpoint. It packs pairs of signed values from −7 to 7 with one FP16 scale per 64 weights. Single-dimensional parameters remain FP32. Weights occupy 79,411,872 bytes, vocabulary 995,526 bytes and configuration files 900 bytes, or **80,408,298 bytes total**. The scorer loads only these files and expands them to FP32 in RAM. Q4 also scored 6/10 on the saved MADLAD translations and 5/10 on the saved Firefox diagnostics. No GPU ran for this experiment.

**Decision.** Keep all candidates in the lab. Q4 reduces the weight payload but still misses nine lines, including critical negations. A next experiment could test a compact cross-lingual model with explicit uncertainty on merged or missing links and evaluate it on a fresh holdout. Obtain agreement before shipping a size or quality compromise.

The test added no files to the ASI or player installation. The measured Q4 files exclude runtime libraries and packaging. No incremental network or installed-size claim follows from the file sizes. A clean client comparison of startup, first single-color and multicolor messages, ASI size, complete download and installed footprint, RAM, VRAM, queue delays and frame time on CPU and GPU remains open. No low-end machine or live game was tested.

## Reproduce

Use the [diagnostic environment and model revisions](frozen-results.md#reproduction). Recording requires the worker and offline model cache. Scoring uses only the frozen pairs and local alignment checkpoints.

```powershell
$env:HF_HUB_OFFLINE = '1'
$python = 'target/audit2/align/Scripts/python.exe'
& $python -X utf8 bench/frozen_capture.py --holdout
if ($LASTEXITCODE) { throw 'Capture failed' }
& $python -X utf8 bench/score_attention.py verify --holdout
if ($LASTEXITCODE) { throw 'Review changed translations before scoring' }
& $python -X utf8 bench/frozen_q4.py
if ($LASTEXITCODE) { throw 'Packing failed' }
foreach ($method in 'simalign','awesome','compact','q4') {
    & $python -X utf8 bench/score_attention.py $method --holdout
    if ($LASTEXITCODE) { throw $method }
}
```
