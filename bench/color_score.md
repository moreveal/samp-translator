# Color transfer on hand-marked translations

Historical measurements below used the previous beam implementation. Beam search now declines decoder links before inference and returns the ordinary translation in the base color. Greedy decoding is unchanged.

Run `python -B bench/color_score.py` after the [release worker replay](color_links.md).
An optional argument selects another TSV file. The scorer uses the standard
library and reads the saved matrix without starting a model or modifying a
translation.

The annotation set covers 25 of the 32 distinct source and direction pairs.
Each reference fixes the exact plain target wording and marks its intended
highlight ranges by hand, independently of the source indices emitted by
the worker. The references are specific to this sample. There was no second
annotator or held-out evaluation. A change of wording needs a new review.

| Worker mode | Exact on comparable outputs | Correct / predicted | Correct / expected | Empty | Different final text in marked subset |
| --- | ---: | ---: | ---: | ---: | ---: |
| Firefox greedy | 10/23 (43.5%) | 142/170 (83.5%) | 142/162 (87.7%) | 2 | 0 |
| Firefox beam 3 | 10/21 (47.6%) | 137/163 (84.0%) | 137/155 (88.4%) | 4 | 0 |
| MADLAD CUDA | unavailable | unavailable | unavailable | — | — |

Both CPU modes delivered the exact intended highlights on 10/25 marked
inputs (40%) when empty and incompatible outputs count as unsuccessful.
Beam 3 refused two extra marked cases with changed final text. Its higher
conditional rate comes from this smaller denominator. Two further refusals
in the [raw audit](color_links.md) were outside the reference set. CUDA supplied no links on all 32
requests, so its plain translations cannot establish color accuracy.

## Scoring rules

- An exact match requires the correct source highlight identity on every
  non-whitespace Unicode code point. Punctuation counts. Swapping the two
  colors fails even if the same characters are highlighted. Precision and
  recall pool all comparable code points, so longer highlights weigh more.
- A single source can have disjoint targets, as in “Turn … off”. For the
  reverse direction both parts carry the same authored highlight, so either
  source part can identify the single target word “Выключите”. Different
  source colors would need a separate conflict test.
- The linked text must exactly reproduce the final plain translation.
  Empty payloads, different final text and new unreviewed wording have
  separate counters. Partial and missing highlights on matching text are
  scored as supplied. No links are inferred from word positions.
- Seven cases lack a unique reference under this rubric. Both translations
  of the two-brother example reverse the buyer roles. Four RU→KO cases
  involve ambiguous negation, modality, repeated nouns or possession.
  One EN→KO case combines negation and politeness.

Three of the four RU→EN control highlights matched exactly. The article
“The” and the preposition “by” inherited Alexei’s color in the other case.
The prohibition highlighted “not allowed” correctly despite mistranslating
the command as “team”. Sentence meaning needs a separate review.
It covers raw worker responses before ASI validation, native rendering or
fallback. It cannot establish player-visible accuracy or GPU support.

## Attention groups on unseen sentences

Run `python -B bench/attention_groups.py` with the installed Firefox packages.
It replays all 32 sentences in [frozen-holdout.jsonl](frozen-holdout.jsonl)
twice, alternating order, with the same full input. In the first pass each
adjacent region with the same authored source marks contributes one total
attention weight. In the second, each lexical item contributes independently,
then inherits its authored source marks. The worker never sees the expected
target labels. A partial target word counts as an extra link. A changed
sentence or missing answer cannot earn credit. The raw comparison stays in
`target/attention-groups.json`.

| CPU greedy | Exact lines | Correct target items | Extra | Missed | Empty | p95 |
| --- | ---: | ---: | ---: | ---: | ---: | ---: |
| Authored regions | 13/32 | 56 | 22 | 8 | 2 | 143.77 ms |
| Lexical items | 12/32 | 56 | 23 | 8 | 2 | 143.68 ms |

Keep the existing grouping. Splitting regions introduced an additional
incorrect link without recovering a missed one. This is a separate
word-level test. The 25-line benchmark above scores character ranges.
