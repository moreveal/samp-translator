# Document translation on CPU

Development checkpoint based on `d82bbcf` with ASI SHA-256 prefix `8FAAE0DCC12B` and worker prefix `55AED230A413`. Windows x64 release worker, 28 logical processors, installed Firefox PT to EN package, greedy decoding. The 12 authored fields in [document_cpu_comparison](../crates/worker/src/cpu.rs) include headings, actions, short labels and a question. Measurements exclude the server. They do not establish translation quality or client compatibility.

## Choosing the decoder

One warm-up and 20 measured windows per mode. Times are milliseconds. The test reports the lower middle sample and nearest-rank p95. Each independent run used the same weights and identical source fields.

| Mode | First field p50 / p95 | Complete p50 / p95 | Fields identical to serial |
| --- | ---: | ---: | ---: |
| Serial | 15.54 / 16.00 | 231.46 / 237.09 | 12 |
| Two lanes | 15.62 / 17.18 | 144.17 / 146.95 | 12 |
| Up to 14 lanes | 12.23 / 13.31 | 43.51 / 49.61 | 12 |
| fxtranslate greedy_batch | Whole response | 229.84 / 232.44 | 12 |
| [Neighbor context](context-test.md) at 0.10 | 122.79 / 124.98 | 267.20 / 270.47 | 12 |
| Joined with newlines | No separate fields | 311.58 / 313.93 | One output line |

The neighbor experiment encoded the whole window and mixed corresponding source positions before decoding each field. No field changed on this sample. The joined result lost the boundaries needed to paint a native list. Retain the production decoder, alignment, byte handling and independent results. Revisit shared context when it can keep field identity and improve independent examples without delaying the first usable field.

## Worker pipe

A second run used the release executable and Windows process affinity. Each window sent the first field immediately and submitted the remaining fields in waves. The harness read the sequence and index of each reply and compared all fields with the serial run. These figures include the pipe. They exclude client polling and presentation. One warm-up, 20 measured windows. CPU time is the sum of user and kernel time per window. Peak working set includes model loading.

| Logical processors allowed | First p50 / p95 ms | Complete p50 / p95 ms | CPU ms | Peak MiB |
| ---: | ---: | ---: | ---: | ---: |
| 2 | 16.45 / 17.35 | 245.50 / 248.64 | 229.69 | 66.63 |
| 4 | 15.78 / 16.25 | 161.02 / 167.78 | 228.12 | 67.34 |
| 28 | 15.91 / 16.22 | 61.88 / 73.13 | 234.38 | 71.23 |

Affinity changes the available execution slots on the same machine. A low-end PC still needs a separate frame and draft latency check.

## Budgets and fallback

- The first CPU request can run immediately. Additional concurrent lanes share a process-wide allowance of half the available logical processors rounded up, less the initial lane. This leaves scheduling room for the client and the separate reply worker. One and two logical processors use serial decoding. Each additional 128 bytes of source consumes another chat-sized unit in the wave estimate. Beam search charges three units per input unit. These are conservative scheduling heuristics. Revisit them with long prompts, sustained frame measurements and memory pressure. A failed thread allocation uses the serial path.
- Queued work does not start the existing four-second local decode watchdog. In-flight wave entries have separate indices and share a sequence. The service bounds pending keys by its 1,024 answer slots. The answer cache also enforces 1 MiB. Visible draws retain the existing working set for 30 changing labels plus a dialog and speech. An observed dialog adds room for all distinct fields inside its native 4,096-byte body. The GTA and label passes stop taking new work after their 250 microsecond scheduling budget. This is a soft budget checked between jobs.
- A warm draw reuses verified answers and runs the structured renderer on current bytes. The fast path covers documents up to 1 KiB on the shared native routes and keeps one eighth of the service slots per route. Larger documents still use the worker cache. Native GTA fields additionally recheck the document shape, controls, font encoding and expiry. No translated output string is edited in place.
- [Online limits](../docs/ONLINE.md) follow the adapter contract, configured response budget and shared connection capacity. Loopback measures request counts and validates mapping. Real token costs, service latency, high-ping presentation and compatibility with replacement dialogs need private client measurements. Never use public chat for the replay.

## Staged checks

The x86 suite passed 197 cases with the hardware GPU test excluded. The PT to EN delivery replay changed values in bursts and after pauses across three native routes. The separate 30-clock test showed current values on all 1,770 warm first draws with zero original fallbacks and zero new worker requests. Warm first-draw p95 was 2.9 microseconds. The GTA replay also required a new observation after a native color directive changed.

With 30 announcements, the existing serial-admission control measured 379 ms to the first draft result and 396 ms to the final draft. Prioritized admission measured 33 and 50 ms respectively. Chat p95 increased from 265 to 314 ms in that comparison. The control explicitly delays other work until the announcements finish. It does not represent a previous release. The hidden DX9 fixture measured 100 submissions including Present with median 8.867 ms and p95 9.152 ms on this machine.

The loopback Chat Completions test returned three items out of order in one request, including a reordered two-color phrase. A separate queue test submitted a fresh key during two active history requests. Its result arrived first. Positional adapter tests checked missing entries and unsafe siblings. The tests never sent player text to an external provider.

## Reproduce

Set `SAMP_TEST_ROOT` to the absolute target directory with installed packages under `models`. Use the release environment in the [build guide](../docs/BUILD.md).

```powershell
cargo test --locked --release --target x86_64-pc-windows-msvc -p samp-worker --bin samp-worker document_cpu_comparison -- --ignored --nocapture
./tests/check-online.ps1
```

Run the [document regression cases](../docs/REGRESSION.md#document-translation) against the staged ASI. Retain the original when a field, link or owner cannot be verified.
