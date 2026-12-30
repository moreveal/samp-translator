# Bilingual context model

The shared pipeline runs one bounded classification pass on completed RU → EN and EN → RU results. A service supplies its language pair, including the reversed pair on shared workers. Providers using that service inherit the pass. A separate Engine implementation must supply the pair through languages(). An unknown or conflicting pair disables the pass. Other directions, partial previews, failed answers and the engine cache are unchanged.

The pass runs after alignment and before authoring style. Each prediction replaces a range inside a single text run. The classifier cannot join separate styles or rewrite a typed name, number, command or color. It compares protected markers as multisets so reordered numbers are allowed. A disputed marker, ambiguous span or unsupported structure leaves the affected result alone. The code does not reconstruct missing values. Amounts, units or recipients already mistranslated by the provider may still be wrong.

## Data and decision

The embedded context.json contains 44 output classes, sparse source and target evidence, and a separate signed intent model. The forward labels are distilled from a conservative offline experiment on chat messages. The reverse labels use reviewed noun senses and inflections from English translations of separate training messages. No player logs are needed at runtime.

For each feature and output class, the evidence weight is round(100 × ln(1 + c² / (n + 0.5))), where c counts training observations of the feature with that class and n counts its observations across candidate classes. Rare and ambiguous features were pruned. A prediction needs both a source feature and a matching target span of one to four words. Their scores must sum to at least 125. Context and agreement checks may veto it. At most four disjoint spans can change. Overlapping spans prefer the longest supported match. Competing classes for the same span cancel the edits.

The team/command model uses separate quantized linear weights for case, local stems, signed offsets and syntactic cues. It can change one unambiguous noun. Human groups and instruction syntax supply negative controls. The native implementation favors abstention and differs from the original Python prototype. It adds no downloads, runtime dependencies, service calls or GPU requirements. To roll back the feature, omit the context pass in Output::finish. Authoring style and the original provider responses remain independent.

## Game terms in the README

On revision `fca890b`, the English → Russian Firefox worker (SHA-256 `c88917ef2b2f94bb6ce8f4a034635ddcaa9e8f166449938584a7688123ba1f3a`) translated two lines from the held-out English set in offline mode. We parsed each source and reply as UTF-8 documents and ran the [context pass](../crates/asi/src/translation/pipeline/context.rs) on the completed text spans before applying the author's case and punctuation.

| Input | Worker | After the context pass |
| --- | --- | --- |
| i was driving to spawn | Я ехал на нерест | Я ехал на спавн |
| how much is a truck skin? | Сколько стоит кожа грузовика? | Сколько стоит скин грузовика? |

These are selected examples from a local replay. No game client or chat history was involved. The browser demo runs Firefox alone. The separate conversation examples in the READMEs illustrate intended meanings for a model that receives recent chat. [Replay the isolated lines](../bench/chat_context.py) to compare the raw worker output.

## Offline evaluation

The native pass was applied to frozen Firefox answers, with typed spans parsed locally. The two evaluation sets were excluded from the respective fitting inputs. Russian inputs came from 1,000 additional chat messages with nonempty answers, stratified across five topics and a residual sample. English inputs came from 1,000 held-out translations of Russian messages. They are a proxy for English chat. A single reviewer compared every changed pair in randomized order before the key was revealed.

| Direction | Preferred edit | No clear preference | Preferred provider | Unchanged |
| --- | ---: | ---: | ---: | ---: |
| RU → EN | 33 | 2 | 0 | 965 |
| EN → RU | 15 | 0 | 0 | 985 |

These counts measure preferences on edited lines. They do not measure total translation accuracy. The unchanged lines were not graded. The sample of changes is small, repetitive messages may share templates, and no live client or other provider was evaluated for translation quality. A separate preservation check kept all 15,000 reference translations unchanged. Those references include development data.

On a Core i7-14700KF, an optimized i686 replay of 1,000 earlier RU → EN messages averaged about 0.006 ms for the context pass, with a 95th percentile of 0.015 ms. This excludes the translation worker and document parsing. Recheck regressions on fresh messages when changing weights, thresholds, or providers. Reject a broader setting if it introduces confirmed meaning regressions.

Run the shared pipeline tests with the normal client fixtures and worker configured.

~~~powershell
cargo test --locked --target i686-pc-windows-msvc -p samp-asi --lib pipeline::
~~~
