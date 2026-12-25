# Reciprocal Q4 links with abstention

## Protocol fixed before scoring

Use the local eight-layer Q4 model once per pair. Derive both masks from the
same logits and lexical IDs. Baseline requires both directional WordPiece
softmax values above 0.001. The candidate requires reciprocal top choices
and at least 0.80 probability in **each** direction. This requires at least
four times as much mass on the chosen token as on all alternatives combined.
Attention probabilities are uncalibrated. No threshold search is allowed.

Project subword links onto lexical items, then gather the target set of each
marked source span. For both methods withhold the entire line if any mark
has no link or two distinct marks claim the same target item. Keep the
baseline collision veto for the stricter candidate too, since dropping one
edge cannot establish that a merged word should have only one color. Score
all raw links separately to check agreement with the previous baseline.
Gold annotations never enter the choice to abstain.

On the 32-line Firefox holdout, prefer the candidate only if it retains at
least 80% of all lines, loses no fully correct presented line count relative
to the gated baseline, strictly reduces incorrect presented lines and
presents no annotated conflicting merge. Otherwise keep it experimental.
Count omissions against overall recall even on withheld lines. The published
baseline is known. This is a fixed follow-up on an existing holdout, not a
blind replication. No additional tuning after reading the results.

## Findings

Reject the change. The stricter method withheld six additional lines, all
correct under the baseline (holdout rows 1, 2, 5, 12, 15 and 28). It still
allowed six incorrect lines through. Coverage fell from 87.5% to 68.8%.
The proportion of fully correct lines among those accepted fell from
78.6% to 72.7%. Neither method accepted the annotated color conflict.

The two diagnostic sets use identical sources with different frozen
translations. Every score below uses CPU alignment. No translation engine,
GPU, client or renderer ran during this test.

| Frozen translations | Rule | Accepted / total | Exact / accepted | Wrong accepted | Precision | Recall over all gold items |
| --- | --- | ---: | ---: | ---: | ---: | ---: |
| MADLAD diagnostics | Both rules | 9/10 | 6/9 | 3 | 10/11 | 10/14 |
| Firefox diagnostics | Both rules | 9/10 | 5/9 | 4 | 10/12 | 10/14 |
| Firefox holdout | Baseline | 28/32 | 22/28 | 6 | 51/55 | 51/64 |
| Firefox holdout | Reciprocal | 22/32 | 16/22 | 6 | 40/44 | 40/64 |

### Before withholding lines

Both methods left one mark empty out of twelve in each diagnostic set.
Neither found any diagnostic collisions. Raw diagnostic precision and recall
matched the table above. The baseline reproduces the [prior scores](frozen-holdout.md).

| Firefox holdout | Exact / total | Precision | Recall | Empty marks | Predicted conflict lines |
| --- | ---: | ---: | ---: | ---: | ---: |
| Baseline | 23/32 | 57/64 | 57/64 | 2/60 | 2 |
| Reciprocal | 17/32 | 50/57 | 50/64 | 9/60 | 1 |

On holdout row 22 both masks correctly linked two distinct styles to
“5분이” in “5분이 필요합니다.” This is one lexical item, so there is no
unique color. On row 30 the baseline incorrectly linked both marks to
“яблока”. The stricter mask dropped the first mark and retained the extra
link from the second. Its empty-mark and collision vetoes thus overlap on
one line. The final gate withholds both examples for both methods.

## Reproduction

Use the [local Q4 environment](frozen-holdout.md#reproduce) with the existing
packed weights and frozen pairs. One inference pass supplies both choices.
The log contains one-based row numbers and zero-based lexical indices.

```powershell
$env:HF_HUB_OFFLINE = '1'
$env:PYTHONUTF8 = '1'
& target/audit2/align/Scripts/python.exe -X utf8 -B bench/align_abstain.py *> target/align_abstain.log
if ($LASTEXITCODE) { throw 'Alignment audit failed' }
Select-String -Path target/align_abstain.log -Pattern '^summary|^holdout'
```
