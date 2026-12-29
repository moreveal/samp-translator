# SAMP-10 · Separate encoder context on Firefox CPU

Keep the experiment out of the release. Both nonzero weights corrected one bank-account reading among 24 replies and one field among 26 window fields. Neither helped explicit pronouns. The p95 time to compute the first field rose from 36 ms to about 100 ms. These small authored sets do not establish a general quality improvement.

## What ran

The [ignored worker test](../crates/worker/src/cpu/context_test.rs) runs entirely in process on the local Windows x64 release test binary. It opens the verified Firefox packages in `target/models` in offline mode. It uses no game messages. The public worker protocol and player settings remain unchanged.

Each of 12 groups has two distinct scopes. The last line is identical across the two scopes, but each has a different preceding line. The group number, scope and turn identify each field. Encoder inputs remain separate. Only the current reply is decoded, with fresh recurrent state. For each current source token, the test finds the nearest encoder vector from its own preceding line by cosine similarity, excluding EOS on both sides. At similarity 0.30 or higher it moves the current vector 10% or 20% toward that neighbor. The current length and token positions stay fixed. No term list, output editing or decoder prefix is used.

Zero weight reproduced the production greedy result byte for byte for all 24 cases in all three passes. The three weights rotate through the timing order. Repeated results were identical within each scope and weight. Each nonzero weight mixed 72 token positions for Russian sources and 35 for English, counting one pass.

## Results

| Weight | Correct English sense | Both senses correct in a pair | Explicit Russian agreement | Preserved negation | RU → EN median / p95 | EN → RU median / p95 |
| ---: | ---: | ---: | ---: | ---: | ---: | ---: |
| 0 | 8/16 | 0/8 | 3/8 | 8/8 | 33.61 / 53.71 ms | 30.91 / 42.41 ms |
| 0.10 | 9/16 | 1/8 | 3/8 | 8/8 | 33.46 / 54.13 ms | 30.55 / 42.52 ms |
| 0.20 | 9/16 | 1/8 | 3/8 | 8/8 | 33.53 / 53.36 ms | 32.08 / 43.52 ms |

One reviewer scored the intended noun sense for each Russian source. The eight contrasts were transfer/translation, score/account, key/spring, card/map, lock/castle, onion/bow, scythe/braid and pen/handle. Only the second pair was resolved. “Счёт изменился.” became “The account has changed.” after a banking instruction and retained “The score has changed.” after a match report. Other output differences affected articles, word order or a neutral object. For English sources the strict agreement check requires an explicit pronoun agreeing with the intended Russian referent in the boat/truck, suitcase/box, car/van and key/card pairs. Omitted or neutral objects receive no agreement credit. Negation was reviewed separately across both routes.

Times cover current tokenization, encoding, optional mixing, greedy decoding and detokenization with the prior already encoded. The nearest-rank p95 uses 48 RU → EN and 24 EN → RU samples per weight. Preparing the separate prior took an additional median / p95 of 12.73 / 15.68 ms for RU → EN and 8.93 / 11.55 ms for EN → RU when uncached. These are warm model measurements. They exclude IPC, queuing and rendering. The fixture supplies known scopes directly. It does not establish client identity, a shared group decoder, styled alignment or live frame cost.

## Reproduce

From the repository root in PowerShell with the local dependencies, model packages and bridge already present, run

```powershell
$env:SAMP_BRIDGE = (Resolve-Path target/gpu-cache/bridge.dll).Path
$env:RUSTFLAGS = '-C target-feature=+crt-static'
$env:CARGO_NET_OFFLINE = 'true'
cargo test --release --locked --target x86_64-pc-windows-msvc -p samp-worker --bin samp-worker context_test:: -- --ignored --nocapture --test-threads=1 *> target/goal-context-replay.log
```

The command runs only the two ignored context tests sequentially. The log prints each fixture ID and the outputs in the order shown in the tables. Review meaning on independent held-out examples before considering this technique for a provider with trusted scope metadata.

## Fields of one window

The second ignored test compares independent greedy translation with a single `encode_batch` call per window at weights 0, 0.10 and 0.20. The fixtures cover a connection error, an account table, a money transfer and a text translation. Two windows share identical ambiguous fields with different intended meanings. The four windows contain 26 source IDs in total, counted separately per window.

Each decoder receives its own unpadded source vectors. The nearest-vector search considers every other field in the same window and excludes the field's own ID. Repeated captions in different cells keep separate IDs. Each reply is tagged with a window and revision. The test reverses delivery, restores the original order by field ID and checks that the entire response is rejected for a missing ID, a duplicate ID, another window or a stale revision. A player implementation would need to recheck the active window before independently translating any still-current fields.

Five passes rotate the four modes. First-field latency ends when the first reply is computed. Full-window latency includes restoring the field order and validating the group. A caller waiting for the whole group could only display it at the latter time. The fixture measures no wait to assemble a group. It has no client input, colors or native renderer.

| RU → EN mode | Meaning errors | Unnecessary term changes | First field median / p95 | Full window median / p95 |
| --- | ---: | ---: | ---: | ---: |
| Independent | 7/26 | 2/13 | 21.42 / 35.83 ms | 128.79 / 215.09 ms |
| Group, 0 | 7/26 | 2/13 | 66.22 / 99.43 ms | 135.19 / 228.93 ms |
| Group, 0.10 | 6/26 | 1/13 | 66.59 / 101.12 ms | 136.57 / 231.31 ms |
| Group, 0.20 | 6/26 | 1/13 | 65.68 / 100.29 ms | 137.52 / 240.94 ms |

Each timing row covers 20 windows. The zero-weight group reproduced all independent outputs byte for byte. Both nonzero weights mixed 86 token positions per pass. The field order and all four rejection checks passed in every mode.

One reviewer compared consecutive occurrences within four concepts, counting three transitions for connection, four for account, three for money transfer and three for language translation. Grammatical changes such as “Connecting” to “Connection” were accepted. Both weights corrected “Spare bill” to “Backup account” or “Back-up account”. The unwanted switch from money transfer to translation remained. All four modes mistranslated the balance header, two financial action cells and three fields in the money transfer window. The network window stayed identical across modes. Repeating an incorrect sense counts as another field error but adds no terminology switch.
