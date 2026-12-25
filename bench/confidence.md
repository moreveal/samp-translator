# SAMP-18 advisory abstention audit

**Keep the ordinary original tooltip.** The current worker protocol gives no supported semantic confidence value. The following counts describe the effect of abstaining on every message. They cannot establish the quality of a detector.

## Before the control run

Kaneo SAMP-18 comment `a4u79h060m6wx1mo9d8ne4h7` recorded the gate before the new challenge translations were generated. Use the [existing thresholds](../docs/REGRESSION.md) separately per model revision and direction. Require at least 90% precision and 70% recall of serious mistakes, with at most 2% false alerts on other reviewed lines. Undefined metrics, changed versions, missing or unsupported confidence and missing independent review disqualify an advisory. Abstention on a serious error counts as a miss. Ambiguous labels are excluded from all rate denominators.

A serious mistake materially changes a requested action, object, location, negation, quantity or deal condition. For example, the new KO→RU translation of a conditional discount drops the purchase condition and turns won into dollars. Awkward phrasing alone does not qualify. These are provisional single-reviewer judgments. The earlier alignment sets had already been seen. The new lines are separate from those sets. No detector, heuristic or threshold was fitted.

## Signals and limits

- [Firefox](../crates/worker/src/main.rs) can rank candidate hypotheses and return alignment runs. Internal token scores and source token weights are unavailable as calibrated semantic risk. Plain offline replies contain only the final text.
- [MADLAD](../crates/worker/gpu/bridge.cpp) exposes tokens and optionally preview text. Experimental attention in the probe build describes token associations. It does not evaluate whether the translation preserved meaning. This audit reused saved final strings and did not run a GPU.
- There is no independent semantic reference signal in the player protocol. A missing signal must not be interpreted as a low error probability. No reverse translation, text changes, delivery changes or extra UI were introduced.

## Counts

Each cell gives **missed serious errors / other lines / ambiguous lines**. All serious errors were missed. False alerts were zero out of the middle count in every cell because there were no alerts at all. Precision is undefined everywhere. Recall is zero where serious errors were present and undefined elsewhere. Do not pool the revisions or interpret zero alerts as evidence of reliability.

| Frozen series | RU→EN | EN→RU | RU→KO | KO→RU |
|---|---:|---:|---:|---:|
| [Firefox probe](frozen-results.md), worker 446f2fc6 | 1 / 5 / 0 | 0 / 2 / 0 | 0 / 1 / 0 | 0 / 1 / 0 |
| [MADLAD probe](frozen-results.md), CUDA diagnostic archive | 0 / 6 / 0 | 0 / 2 / 0 | 0 / 1 / 0 | 0 / 1 / 0 |
| [Firefox holdout](frozen-holdout.md), worker 6d395f8f | 1 / 6 / 1 | 1 / 6 / 1 | 1 / 6 / 1 | 0 / 8 / 0 |
| [Firefox challenge](confidence-challenge.jsonl), worker a36688d9 | 4 / 2 / 0 | 0 / 5 / 1 | 1 / 3 / 2 | 2 / 3 / 1 |

The challenge includes slang, disambiguation, amounts, negation and conditional offers. Plain worker input intentionally bypasses document protection. Results describe the engine in isolation. No client display or outgoing message was tested.

## Reproduction and follow-up

Worker `5c8864a8c1191d5feb3c68794c1a211a79e69bc3216d2ca7cbd328aab5a21e1b` also reproduced every challenge translation exactly across all four directions. The original labels and abstention counts apply to this replay. It adds no independent samples.

From the repository root, run `python -X utf8 bench/confidence.py` with the Python standard library. The script checks the hashes of all three data files, applies the recorded labels and prints separate counts for all 16 combinations. Add `--check-worker` to replay the challenge on the exact x64 worker with cached CPU models under `target/models`. Replay passed on SHA256 `a36688d97a8f8f834a9d21b41df953f2841ce16ce264d5da84c09f427dba47ad`. A changed binary or translation requires new review.

Before enabling any advisory, obtain independent bilingual severity judgments and a candidate signal bound to the exact model and final output. Freeze a decision rule on development data, then evaluate it on a fresh unseen set per route with enough serious and nonserious examples. Record coverage and abstention separately. Keep the existing tooltip on missing evidence or a failed gate.
