# Translator 2.0 validation checkpoint

This is a beta 11 development build on Windows x64, with an x86 ASI and an embedded x64 worker for CPU and optional GPU translation. No live client was run. No server packet or installed client was modified. Do not treat this checkpoint as release approval.

## Player test build

Run `build-preview.ps1` with `SAMP_GPU_TEST` set to the absolute path of a separate test directory containing the MADLAD installation. The local RTX 5070 test exercised bidirectional CUDA requests, a final draft, reuse of a plain translation by four styled subscribers and disabling the accelerator. CPU and CUDA tests share a fixture lock because changing devices resets pending surfaces. An actual in-game device transition remains unverified.

- A new alignment contract renders disjoint target ranges, merged spans, missing links and reordered styles. Conflicting colors resolve to the native base. A style boundary inside a grapheme rejects the mapping. A supplied independent provider can handle final text without attention. The shipped CPU decoder still provides experimental links. On CUDA a plain sentence with several colors uses the base color. See the [frozen comparison](../bench/frozen-results.md) for the unresolved semantic errors.
- The pool stress test submits 40 labels and 20 chat messages, checks first visible delivery and warm redraw, then resets subscriptions. This does not establish distance order on a real camera.
- Transient route failures have a retry deadline per direction. Replaying a bubble cannot extend the deadline indefinitely. Profile corruption pauses translation. Cancelled editor revisions cannot become current again by entering the same text.
- The hidden DX9 fixture checks table bounds and six dialog styles with a simulated confirmation handler. None of the checks send messages to a server.

## Ownership and invalidation

- The client adapter supplies copied bytes. Chat decoding, routing, original hover runs and translation share one document. An alternate decoder can supply UTF-8 while retaining raw source bytes through `Document::decode_with`. No GTA glyph table has been approved.
- `pipeline::Engine` handles pending, preview, failure and final states. Only final results are eligible for delivery. Chat formats typed spans and the other surfaces serialize tagged runs using the draw call's own base color. Whole-phrase alignment currently requires compatible text and color spans and a supporting engine. Isolated integers can enter an aligned sentence with exact binding checks. Formatted amounts, clocks and controls remain protected.
- An engine instance scopes the model, direction, mode and connection. The cache holds up to 1024 requests per service. Plain text and segmented alignment have distinct keys. A decoder reset drains outstanding work before accepting another response. Session and model transitions invalidate presentations, drafts and subscriptions. A trusted conversation context would require a new key dimension before activation.
- The display queue holds 32 visible requests and 256 ready entries keyed by source and bytes within a configured page and epoch. Draw-only subscriptions expire after 750 ms. Work waiting two seconds receives priority. The engine is shared across compatible callers. UI history and selection stay with the client.
- Only the R3-1 profile samples the existing label draw callback. Its packed SDK layout is 2048 slots with a 29-byte record and separate occupancy flags. Sixteen slots per callback yield one sweep in 128 callbacks. Each text has a shared allocation and a subscription count. Replacing the last subscriber invalidates the allocation identity. One in eight available turns goes to the pool before visible work, with spare turns after chat. Visibility affects scheduling only. There is no verified distance source. A delete and recreate between observations can be indistinguishable from an unchanged object.
- The observer retains at most 64 patterns for 90 seconds of independent evidence. A repeated value does not count as another change. Two independent changes can request alignment. No template can authorize skipping translation. The only persisted settings are separate from observations. Unknown endpoints start paused until configured.
- The fallback is the current original. Disable label translation to stop the pool scan. Remove the ASI after closing the client to roll back. No additional runtime dependency was introduced.

## Reproduction and limits

Use [the build instructions](BUILD.md) and the existing four legally supplied client images. The model fixtures serialize access to the chosen test root and can fetch missing CPU models. Warm the model files before comparing latency. The GPU test returns early without SAMP_GPU_TEST. Avoid counting it as hardware evidence.

After building, use the same environment variables and target as build-preview.ps1. Run measurements separately from other tests.

    cargo test --locked --release --target i686-pc-windows-msvc -p samp-asi announcement_burst -- --ignored --nocapture
    cargo test --locked --release --target i686-pc-windows-msvc -p samp-asi populated_pool_cost -- --ignored --nocapture
    cargo test --locked --release --target i686-pc-windows-msvc -p samp-asi repeated_draw_cost -- --ignored --nocapture
    cargo test --locked --release --target i686-pc-windows-msvc -p samp-asi compare_layout_candidates -- --ignored --nocapture

The isolated burst used 30 lines from bench/rp.tsv, installed RU→EN and EN→RU workers and a 16 ms sleep between polls. The control explicitly delays admission until all 30 entries finish. It does not measure a previous shipped version. One run gave the following times in milliseconds.

| Admission | First draft result | Final | Dialog | Bubble | Chat p95 | Original fallbacks |
| --- | ---: | ---: | ---: | ---: | ---: | ---: |
| After the backlog | 1837 | 1854 | 1837 | 1903 | 1722 | 0 |
| Immediate | 32 | 49 | 32 | 131 | 1786 | 0 |

Cold readiness took 113 and 112 ms respectively. The chat latency trade-off needs a longer live run. In a separate concurrent run the priority result was 50 ms for first text and 66 ms for final text. Queue observation p95 was 2.1 µs before migration and varied from 1.4 to 3.1 µs afterwards for 32 repetitions. Sixteen occupied synthetic R3 slot reads took 11.8–16.8 µs p95. These are CPU measurements of specific functions. No frame-time guarantee follows from them.

Hidden DX9 generated twelve captures. The menu, scrolled language list and draft were inspected. The language wheel test now checks for seven complete rows. The table fixture measures increasing column stops for text, colors, empty cells and CRLF. A sampled preview reached 107.2 MiB working set and its two workers reached 109.7 MiB combined. Sampling was approximately every 125 ms and can miss peaks. No matching worker remained 500 ms after exit.

The language detector made ten correct decisions and abstained on thirty of the forty RU/EN strings in bench/unseen.tsv. Abstention keeps the configured route. The structural comparator preserved all six expected decisions for exact shape equality. Allowing one insertion or deletion through bounded subsequence matching accepted three changed layouts. Keep exact shape checks. Neither small fixture estimates accuracy on other servers.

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

The current chat snapshot reserves 144 bytes for the body and 28 for the prefix. A 145-byte fixture cannot recover the extra byte. The font observer rejects unterminated full-width buffers. Do not infer native line wrapping units or allocate a second visual row until final row geometry is verified. Trusted speaker and channel metadata, confidence calibration, GTA glyph licensing and the single-draw presentation paths for TextDraw, GameText and legacy menus remain open.
