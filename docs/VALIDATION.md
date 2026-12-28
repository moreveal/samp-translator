# Translator 2.0 validation checkpoint

This checkpoint covers an earlier 2.0 development build on Windows x64, with an x86 ASI and an embedded x64 worker for CPU and optional GPU translation. The owner opened an R3-1 menu in an existing client running the earlier 90FFA7DD build. No new ASI was installed in that client. No server packet or installed client was modified. Do not treat this checkpoint as release approval.

## Colored player list on R3-1

On PepeLand the owner reported translated buttons and caption with 18 untranslated labels. The active dialog was style 4 (TABLIST). The visible DXUT list had 18 entries, a 410-pixel text area, a 276-pixel first column, 18-pixel rows and Arial at height 18 and weight 700. All 18 first-column strings began with a six-digit color tag. Nine second-column entries were nonempty. Neither column contained embedded tabs. Both normal and selected elements used DT_EXPANDTABS (0x40). The previous colored renderer declined that flag before drawing.

The player later reported a separate failure on B1EA6E9E. The private server recorded dialog 12, row 10, matching the LIST command. On the screenshot, Russian captions remained beside the status and command fields. Unlike a TABLIST cell, a LIST draw can contain embedded tabs. The old painter rejected all such draws. The updated path measures the complete inline row, including empty cells, before drawing any pixels. TABLIST still uses native stops for separate cells. Neither path writes to the item array or changes the selection.

The offline check takes all 36 rows from the [private server fixture](../tests/loopback/translator.pwn), round-trips the inputs through CP1251 and renders RU→EN model output on a hidden DX9 device. It checks every right field against the original. See the top and bottom captures in `target/preview/player-inline*.bmp` and `target/preview/player-list*.bmp`. The real callback and selection still need the [private client check](R3-SESSION.md#player-menu-with-commands).

## Player test build

Run `build-preview.ps1` with `SAMP_GPU_TEST` set to the absolute path of a separate test directory containing the MADLAD installation. The local RTX 5070 test exercised bidirectional CUDA requests, a final draft, reuse of a plain translation by four styled subscribers and disabling the accelerator. CPU and CUDA tests share a fixture lock because changing devices resets pending surfaces. An actual in-game device transition remains unverified.

- The alignment contract renders disjoint target ranges, merged spans, missing links and reordered styles. Conflicting colors resolve to the native base. A style boundary inside a grapheme rejects the mapping. Firefox uses decoder links or fixed-target scores, depending on its decoding mode. MADLAD [scores the final pair](../bench/gpu-colors.md) for mixed-color incoming phrases. The hardware test writes `target/preview/gpu-original.bmp` and `target/preview/gpu-chat.bmp` using the DX9 chat renderer. The [96-case worker matrix](../bench/color_links.md) measures link presence and timing. The [manual reference scoring](../bench/color_score.md) checks highlight accuracy separately.
- The pool stress test submits 40 labels and 20 chat messages, checks first visible delivery and warm redraw, then resets subscriptions. This does not establish distance order on a real camera.
- Transient route failures have a retry deadline per direction. Replaying a bubble cannot extend the deadline indefinitely. Profile corruption pauses translation. Cancelled editor revisions cannot become current again by entering the same text.
- The hidden DX9 fixture checks table bounds and six dialog styles with a simulated confirmation handler. None of the checks send messages to a server.

## Timers and active display fields

Development ASI 746FC073 passed 143 automated tests and 33 mandatory cases. The hidden DX9 preview measured 6.609 ms median, 7.013 ms p95 and 7.735 ms maximum over 100 submissions including Present. The on-screen text switch uses one column. The original-on-hover switch retains the full row.

In the private R3-1 run with 1472E49F both standard HUD print methods activated. The log recorded an owned message, translation and a successful fit. The classic menu reached field replacement and hide. The server recorded Market twice, selection of row 0 and a menu exit. The events contain no message text and do not establish which individual styles or menu items appeared correctly.

Development ASI 1472E49F passed 143 automated tests including 33 mandatory regression cases. The hidden DX9 preview measured 6.390 ms median, 6.741 ms p95 and 7.561 ms maximum across 100 submissions including Present. The local fixture captured 18 tooltip states. The three On-screen text descriptions fit in the 754 × 461 preview. See `target/preview/SAMPTranslator/tip-ru-screen.bmp` and its English and Ukrainian counterparts.

The owner confirmed that 3CA8DFED cleared the countdown flash and the untranslated LIST captions. Its startup log reported an unavailable GameText font processor. Two Market requests succeeded on the server with no visible menu on the client. The new print fallback and first-observation display diagnostics require a fresh game check. No fixture result proves that the client displayed the menu.

The stock TextDraw handoff used real offline RU→EN, KO→EN, EN→RU and EN→KO outputs. Both ASCII translations passed the encoding check. The two unsupported outputs left the caller's buffer unchanged. Actual placement and glyph appearance remain client checks.

Development ASI 3CA8DFED passed 136 automated tests including the 30 mandatory regression cases. Its hidden DX9 chat and settings checks measured 16.658 and 9.077 ms p95 over 100 submissions each including Present. The [fixed-target experiment](../bench/gpu-score.md) now covers all 84 pairs including protected numeric fields.

On B1EA6E9E the player confirmed the combined workload and TextDraw checks. Both click callbacks were recorded on the local server. The player saw the original countdown flash between seconds. The new label cache replays completed queries against current bytes before the first draw. In 1,770 warm first draws the original never flashed on the fixture (1.6 µs p95). The client reported a GameText layout mismatch on startup. The new adapter validates ownership against the live slot and reports individual capability failures. The previous menu did not open for the player. The updated loopback server registered an enabled two-column menu with 12 rows per column and disabled row index 2. Repeat the countdown, GameText, menu and LIST checks in the client.

Development ASI C1E67E7B passed 133 automated tests including the 27 mandatory regression cases. Its hidden DX9 preview measured 9.004 ms median, 9.914 ms p95 and 10.248 ms maximum for 100 submissions including Present. The countdown replay repeated 0 warm requests versus 60 with a cleared cache. The [fixed-target experiment](../bench/gpu-score.md) replays 72 pairs through ASI presentation without enabling the experimental scorer in the game. Beam search declines greedy links before decoding. The normal player path uses greedy decoding.

The earlier development build with ASI prefix `B1EA6E9E` passed 131 automated tests. The R3-1 library was mapped without initialization for layout checks. The HUD slot tests use synthetic timing and identity. The offline RU→EN model produced one answer shared across a global TextDraw, a personal TextDraw, a menu cell and a timed message. The native menu tests exercised 27 separate buffers. The [private server fixture](../tests/loopback/translator.pwn) compiled and reached loopback readiness. The [in-game scenarios](R3-SESSION.md#native-displays-and-reconnect) remain pending.

The CPU timer fixture replays identical documents with the decoder cache warm and cleared before each update. Each event changes a countdown, score and colored price. Both passes keep the model loaded. Request counts refer to completed inference. A control submission returns the pending state first.

| Measurement over 60 updates | Warm | Cache cleared |
| --- | ---: | ---: |
| New requests | 0 | 60 |
| First processing pass p95 | 4.0 µs | 10.5 µs |
| Time to final text p95 | 4.0 µs | 23.30 ms |
| Peak stored key, value and consistency stamp | 41 bytes | 41 bytes |

All 60 results matched. The payload excludes allocator overhead, the eviction queue and model memory. After deliberate corruption, lookup rejected the altered record and one fresh request restored the expected result. The test also changes the wording during a pending request and checks agreement-sensitive counts 1, 2, 5 and 21. A separate 30-label replay produced 1,800 updates with zero new requests, including ID reuse. The worker processed them in 240 passes at 17.8 µs p95 per pass.

The observer alone took 110.1 µs p95 per batch of 30 clocks with 35,164 bytes retained. The disabled control took 0.2 µs with 20 bytes retained. The hidden DX9 run measured 9.043 ms p95 over 100 chat and settings submissions including Present. Three runs of the preceding 7B479B38 build ranged from 8.743 to 15.023 ms. These timings do not measure the in-game cost of the clocks.

## Admission under load

The [scheduler](../crates/asi/src/translation/scheduler.rs) offers the first opportunity for each incoming model request to the visible queue, chat history, GTA displays or background labels. Their shares over eight consecutive starts under full load are 3, 2, 2 and 1. Any unused turn is available immediately. Every adapter still polls its own subscribers once per cycle. A cache hit or a busy worker alone never advances the rotation. The reverse worker handles drafts independently. Revisit these weights if short-lived HUD messages expire or foreground latency grows on real clients.

The test `shared_admission_preserves_revisions_and_reuses_one_decoded_request` submits UTF-8 chat, CP1251 history, a bubble, a label, a dialog and SanLtd TextDraw bytes with the same decoded content. All six share one model completion. A concurrent outgoing draft uses one reverse-direction completion. Session invalidation removes every incoming result. The saturation fixture repeats 80 admissions with 40 busy polls between starts, checking each owner and a single busy source separately.

| Offline replay | Before, D7D1AF80 | After, B1EA6E9E |
| --- | ---: | ---: |
| 40 labels and 20 chat messages, completed requests | 60 | 60 |
| First visible label | 109 ms | 101 ms |
| Nearest label | 261 ms | 202 ms |
| Last label | 3,791 ms | 3,830 ms |
| Chat service p95 | 145.7 ms | 144.2 ms |
| Worker loop p95 | 29 µs | 31 µs |
| Hidden DX9 preview p95 including Present | 9.939 ms | 9.043 ms |

Each column represents one run on the same fixtures. GPU and system load varied. These measurements do not establish an in-game speedup. The actual R3-1 check uses the [private server scenarios](R3-SESSION.md). R1, R5-1 and DL have library layout checks only.

## Ownership and invalidation

- The client adapter supplies copied bytes. Chat decoding, routing, original hover runs and translation share one document. An alternate decoder can supply UTF-8 while retaining raw source bytes through `Document::decode_with`. SanLtd is a tentative source profile for Russian GTA text. No target font has been verified for non-ASCII replacement.
- `pipeline::Engine` handles pending, preview, failure and final states. Only final results are eligible for delivery. Chat formats typed spans and the other surfaces serialize tagged runs using the draw call's own base color. Whole-phrase alignment currently requires compatible text and color spans and a supporting engine. Isolated integers can enter an aligned sentence with exact binding checks. Formatted amounts, clocks and controls remain protected.
- An engine instance scopes the model, direction, mode and connection. The cache holds up to 1024 requests per service. Plain text and segmented alignment have distinct keys. A decoder reset drains outstanding work before accepting another response. Session and model transitions invalidate presentations, drafts and subscriptions. A trusted conversation context would require a new key dimension before activation.
- Chat history keeps up to 100 completed bodies per service in RAM, with an 8 KiB limit per body for text, spans and parts. This lets a history refresh finish when its fragments exceed the shared cache. Reuse requires identical decoded text and typed spans. The current row supplies the prefix and base color. A decoder reset clears both caches. Revisit the key before adding conversation context.
- In the x86 mock worker test, 100 rows of 11 distinct cells triggered a duplicate after 1025 unique requests before the fix. The same workload must now finish in 1100 requests. A single table with more than 1024 distinct independent plain cells stays original before the first request. Repeated cells count once. These checks measure worker submissions without contacting a provider.
- The display queue holds 32 visible requests and 256 ready entries keyed by source and bytes within a configured page and epoch. Draw-only subscriptions expire after 750 ms. Work waiting two seconds receives priority. The engine is shared across compatible callers. UI history and selection stay with the client.
- Each profile samples the label pool when its draw callback is available. Its packed SDK layout is 2048 slots with a 29-byte record and separate occupancy flags. Sixteen slots per callback yield one sweep in 128 callbacks. Each text has a shared allocation and a subscription count. Replacing the last subscriber invalidates the allocation identity. Background labels get first priority on one of every eight admissions. Within that queue, every eighth available pass gives the pool a turn before visible labels. Visibility affects scheduling only. Static positions use squared distance to a camera derived from the D3D9 view matrix. The scheduler requires a perspective projection, a rigid view and a sample less than 250 ms old. Each slot is ranked on its next visit. Every fourth pick uses FIFO, as do all picks without a usable camera. Attached labels have no inferred world position. Camera availability in R3-1 still needs verification. A delete and recreate between observations can be indistinguishable from an unchanged object.
- The observer retains at most 64 patterns for 90 seconds of independent evidence. A repeated value does not count as another change. Two independent changes can request alignment. No template can authorize skipping translation. The only persisted settings are separate from observations. Unknown endpoints start paused until configured.
- The fallback is the current original. Disable label translation to stop the pool scan. Remove the ASI after closing the client to roll back. No additional runtime dependency was introduced.

## Reproduction and limits

Use [the build instructions](BUILD.md) and the existing four legally supplied client images. The model fixtures serialize access to the chosen test root and can fetch missing CPU models. Warm the model files before comparing latency. The GPU test returns early without SAMP_GPU_TEST. Avoid counting it as hardware evidence.

After building, use the same environment variables and target as build-preview.ps1. Run measurements separately from other tests.

    cargo test --locked --release --target i686-pc-windows-msvc -p samp-asi announcement_burst -- --ignored --nocapture
    cargo test --locked --release --target i686-pc-windows-msvc -p samp-asi populated_pool_cost -- --ignored --nocapture
    cargo test --locked --release --target i686-pc-windows-msvc -p samp-asi repeated_draw_cost -- --ignored --nocapture
    cargo test --locked --release --target i686-pc-windows-msvc -p samp-asi structure::tests:: -- --include-ignored --nocapture

The saturation tests fill 32 pending slots, age the queue past two seconds and submit a dialog and speech. A second test changes 30 labels for 60 ticks. The tests check admission and progress without classifying personal messages from their content.

Each queued subscription now retains one shared immutable byte buffer. An expired or evicted request cannot complete a later subscription with the same bytes. The [document scheduler](../bench/documents.md) visits visible label subscriptions within a 250 µs admission budget. Each missing key can join the next worker group. The 30-clock replay checks 1,800 label updates, including slot reuse and distinct color runs. The earlier single-admission run used 240 worker passes and no further model completions after warmup. This timing excludes the game renderer.

The isolated burst used 30 lines from bench/rp.tsv, installed RU→EN and EN→RU workers and a 16 ms sleep between polls. The control explicitly delays admission until all 30 entries finish. It does not measure a previous shipped version. One run gave the following times in milliseconds.

| Admission | First draft result | Final | Dialog | Bubble | Chat p95 | Original fallbacks |
| --- | ---: | ---: | ---: | ---: | ---: | ---: |
| After the backlog | 1837 | 1854 | 1837 | 1903 | 1722 | 0 |
| Immediate | 32 | 49 | 32 | 131 | 1786 | 0 |

Cold readiness took 113 and 112 ms respectively. The chat latency trade-off needs a longer live run. In a separate concurrent run the priority result was 50 ms for first text and 66 ms for final text. Queue observation p95 was 2.1 µs before migration and varied from 1.4 to 3.1 µs afterwards for 32 repetitions. Sixteen occupied synthetic R3 slot reads took 11.8–16.8 µs p95. These are CPU measurements of specific functions. No frame-time guarantee follows from them.

In the DX9 panel fixture, a tagged Unicode cell needs 24 by 14 pixels with the deterministic font. A one-pixel shortfall on either axis leaves the native row untouched. A complete grid has shared column stops. A standalone tabbed row without shared stops stays native.

Hidden DX9 generated twelve captures. The menu, scrolled language list and draft were inspected. The language wheel test now checks for seven complete rows. The table fixture measures increasing column stops for text, colors, empty cells and CRLF. A sampled preview reached 107.2 MiB working set and its two workers reached 109.7 MiB combined. Sampling was approximately every 125 ms and can miss peaks. No matching worker remained 500 ms after exit.

The x86 release detector replay used 152 lines from `bench/rp.tsv`, `bench/unseen.tsv` and `bench/language.tsv`. It abstained on 109 lines and incorrectly skipped 0 of 432 eligible source and target combinations. Abstention keeps the configured route, including ordinary Latin text. Across 100 passes per line, detection took 0.5 µs at the median and 2.7 µs at p95 after decoding. This sample measures the risk of skipping a translation. It does not measure success on every language pair.

With EN→RU selected, the offline CPU fixture translated a Korean line, retained a Russian line, translated an English line and replayed the Korean line from cache. The first Korean result took 282 ms including worker startup. English took 42 ms and the Korean cache hit took 1.8 µs. Ukrainian took 194 ms after the test advanced the secondary worker cooldown. A live switch between two extra directions can wait up to 30 seconds. With EN→KO selected, Korean lines before and after the English request stayed original. The missing-model test used an empty directory and found no downloaded packages.

The structural comparator preserved all six expected decisions for exact shape equality. Allowing one insertion or deletion through bounded subsequence matching accepted three changed layouts. Keep exact shape checks.

The x86 fixture replayed 2,880 observations over 72 layouts. The last 64 entries held 32 observations each. Retained capacity occupied 97,172 bytes including string and vector capacity, excluding allocator metadata and input documents. The p95 observation took 6.7 µs. A fresh observer requested no split on the first replay. On 19 independent chat cases the enabled and disabled runs each completed 22 model requests and returned identical display strings. Only the previously translated fragment with a changing amount reused its cached text. A new natural-language value after unchanged names still reached the model. Alignment requests require two independent changes. No server text is persisted by this observer. The [context experiment](../bench/context-test.md) supplies isolated synthetic scopes and measures the time to the first reply and the whole window. The release keeps independent translation.

The seven-row threshold test includes two identical frames, a replay and an initially misleading shared prefix. One change admitted two premature splits. Two changes admitted zero premature and two useful splits. Three changes admitted only one useful split. Keep the two-change threshold for requesting alignment. It never authorizes reuse of an untranslated value.

The same six-row menu replay produced identical results on a clean profile, a second endpoint, a return to the first, damaged settings, a failed write and a disabled observer. Each pass included two layout changes and a return to the prior layout. Missing or damaged settings paused automatic translation. The fixture then exercised the decoder independently. The observer has no separate disk state.

Pears-Samp revision efb85309 was checked separately as Git UTF-8 and CP1251 checkout bytes. The sample markers matched in gamemodes/pears.pwn and gamemodes/source/ability.pwn. Repository fixtures compare both forms. The timer test observes zero new completions over 60 warm changes. This is fragment reuse and does not establish grammatical independence.

## Private server

Use PowerShell 7 and an existing stock Windows open.mp directory. Supply the compiler path separately if qawno is elsewhere.

    ./tests/loopback/run.ps1 -ServerRoot C:/openmp
    ./tests/loopback/run.ps1 -ServerRoot C:/openmp -Compiler C:/qawno/pawncc.exe -Serve

The first command compiles a CP1251 copy of the UTF-8 source, starts an isolated server in target/loopback, checks readiness and the UDP binding, and stops it. The second keeps it running until Enter. Use only a disposable private client at 127.0.0.1:17777. The fixture disables announcements, queries and RCON. It imports no production configuration, plugins or game database. The smoke check passed with Pawn 3.10.11 and open.mp 1.4.0.2783. It did not connect a player.

| Action | Check in the private client |
| --- | --- |
| Spawn and turn around | Watch the countdown and 48 labels. Compare near and distant latency. Repeat with translation toggled mid-session. |
| /reuse | Compare replacement IDs in the log. Only the current text may appear. |
| /d0 through /d5 | Compare style, title, buttons, selected row, empty cells and native behavior. Leave the password field empty. Test INPUT separately with replies enabled and disabled. |
| /menu | Verify two columns, twelve rows, disabled row 2, empty price row 3, exit and logged selection. |
| /draw, /change, /hide | Compare selectable global and personal text before and after updates. Check click IDs, hide and device reset. |
| /game | Observe the short-lived message. Never restart it for a late translation. |
| /burst, /say | Use a second private player for the bubble. Compare the same message in chat, order, expiry and hover. Restart before measuring cold inference because labels reuse the benchmark corpus. |

## Remaining release gates

Run the [client checklist](REGRESSION.md), beginning with R3-1. Compare a clean disposable baseline with the ASI and then an independently installed chat renderer. Measure actual frame p95, resets, reconnects, native controls, supported locales and shutdown. Test two ports with the same host. Preserve server and peer behavior.

The current chat snapshot reserves 144 bytes for the body and 28 for the prefix. A 145-byte fixture cannot recover the extra byte. The font observer rejects unterminated full-width buffers. SAMP-15 was declined. The client owns line wrapping. Trusted speaker and channel metadata, confidence calibration, GTA glyph licensing, and in-game checks for TextDraw, GameText and classic menus remain open. See [native display limits](glyphs.md#fixture-coverage-and-integration-limits).
