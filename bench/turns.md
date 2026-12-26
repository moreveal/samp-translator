# SAMP-10 · Incoming dialogue

The client row contains a history slot, timestamp, prefix, body and colors. It provides no stable author generation or channel ID. The installed Firefox and MADLAD workers accept one current sentence per request. Neither accepts earlier turns as a separate model input. Both therefore use isolated translation. This also keeps the same request eligible for reuse in chat and speech bubbles.

## Replay

From the repository root, run `python -B bench/turns.py --gpu-root target/gpu-lab` with the release x64 worker and installed packages. Omit the argument for the CPU run alone. The fixture uses twelve authored English exchanges. The reviewer sees both lines. The offline worker receives each as a separate request. A warmup and a review pass precede five timed passes. Each timing starts at the current request and ends at its final reply. It excludes model load, queue delay and the client's display cache.

| English to Russian | Meaning | Explicit agreeing pronoun | Negation | Median | p95 |
| --- | ---: | ---: | ---: | ---: | ---: |
| Firefox CPU | 10/12 | 2/8 | 4/4 | 50.83 ms | 77.72 ms |
| MADLAD GPU | 10/12 | 2/8 | 4/4 | 134.95 ms | 195.22 ms |

This is a small single-reviewer check. A reply passes meaning when it preserves the action or answer and avoids a contradiction with the scenario. An omitted or neutral pronoun can pass meaning. A contradictory explicit gender fails. The stricter pronoun column requires the specific agreeing form. Both engines used masculine agreement after the feminine station and door questions. Both omitted the object in the instruction about the bag or key. The location, quantity and direction controls retained their intended meaning. Each repeated reply stayed identical across the two different preceding scenarios.

## Adjacent terms and window fields

Run `python -B bench/turns_groups.py` with the same x64 release worker and the installed Firefox Russian-to-English model. The replay has 31 fields in ten authored groups. It interleaves groups in a reference pass, then replays each group in order, either flushing each line after the preceding reply or writing all requests together. Every field has its own ID and a complete worker response. The eight-field window includes a title, description, two buttons, two headers and two account names. This is a text-only check. It excludes styling, input handling and rendering.

All 310 timed replies matched the interleaved reference by ID. The two timed paths each covered 50 warm groups in five passes, reversing the order of the paths between passes. Times start at the first write and exclude UI scheduling, model loading and caching. The worker processes one request at a time even when several arrive together.

| CPU submission | First field median / p95 | Full group median / p95 | Unnecessary term changes | Meaning errors |
| --- | ---: | ---: | ---: | ---: |
| Consecutive requests | 56.68 / 88.15 ms | 148.38 / 228.53 ms | 3/14 | 7/31 |
| One write, separate requests | 57.02 / 89.89 ms | 148.27 / 226.24 ms | 3/14 | 7/31 |
| Separate prior-turn model input | Unsupported | Unsupported | Unmeasured | Unmeasured |
| Shared context with one result per ID | Unsupported | Unsupported | Unmeasured | Unmeasured |

One reviewer compared consecutive occurrences of the same concept in each of the five three-line term groups and the five account fields of the window. Inflection and changes of grammatical form count as consistent. The three switches were rental to lease, money transfer to translation, and account to bill. The first is a terminology inconsistency only. Repeating the wrong term still counts as a meaning error on each affected line. The seven errors were the missing renewal action, two incorrect financial transfers, a match score rendered as an account, a natural spring rendered as a key, a balance rendered as “The rest” and a backup account rendered as “Spare bill”. The restaurant bill and linguistic translation controls were correct.

Sending several requests together did not fix any errors. Neither worker exposes separate context inputs or a joint decoder with per-field results. The replay never joins messages into one source or extracts substrings from a model response. A separate [CPU experiment](context-test.md) compares previous-turn and window context inside the encoder, bypassing the single-sentence worker protocol.

## Activation gate

The [history boundary](../crates/samp-text/src/conversation.rs) accepts authoritative metadata on arrival and scopes each reply by connection, route, participant generation, channel and prior revision. It retains up to three prior source turns and one current line per participant for 12 seconds, with a limit of 32 participants. A host must expire idle entries and clear the state on session and direction changes. The game adapter supplies an isolated turn and allocates no conversation history.

The [engine contract](../crates/asi/src/translation/pipeline.rs) lets a capable provider receive a separate history and return a single final reply. The test provider verifies cache isolation and stable redraws. Its scripted answers are excluded from model results. Keep context off until a client supplies trusted IDs and a backend demonstrates higher accuracy on new held-out dialogues with bounded p95. The tested encoder experiment remains outside the player build.
