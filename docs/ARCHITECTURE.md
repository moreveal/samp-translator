# Source map

SAMP Translator runs in two processes. The x86 ASI owns the game integration, settings and presentation. The x64 worker runs translation backends. The ASI communicates with the worker through child-process pipes.

| Area | Entry point | Responsibility |
| --- | --- | --- |
| ASI startup | [lib.rs](../crates/asi/src/lib.rs) | Wait for the client and start the session. |
| Game integration | [game/](../crates/asi/src/game/) | Discover interfaces, read client snapshots and install callbacks. |
| Session | [session.rs](../crates/asi/src/game/native/session.rs) | Apply connection and settings changes, advance backends, schedule text work and publish chat. |
| Text representation | [samp-text](../crates/samp-text/src/) | Decode server bytes, record typed spans and encode results. |
| Translation | [translation/](../crates/asi/src/translation/) | Route requests, schedule text sources, translate documents and verify text alignment. |
| Runtime | [runtime/](../crates/asi/src/runtime/) | Manage backends, worker processes, requests and answers. |
| Incoming text | [display/](../crates/asi/src/display/) and [cef/](../crates/asi/src/cef/) | Observe text sources and decide whether a result still belongs to the visible object. |
| Outgoing text | [outgoing.rs](../crates/asi/src/display/surfaces/outgoing.rs) and [editor/](../crates/asi/native/editor/) | Track drafts, check revisions and encode the text the editor can submit. |
| Native UI | [native/](../crates/asi/native/) | Draw chat and ImGui, handle editor input, and run the standalone fixture. |
| Worker entry | [main.rs](../crates/worker/src/main.rs) | Select the mode and handle the local CPU pipe protocol. |
| CPU backend | [cpu.rs](../crates/worker/src/cpu.rs) | Open offline packages, decode text and produce optional alignment. |

The session hands backend selection and ownership changes to [translators.rs](../crates/asi/src/game/native/session/translators.rs). The worker service keeps the pipe exchange and request lifecycle together. [cache.rs](../crates/asi/src/runtime/service/cache.rs) owns the answer limits, eviction and cache-entry checks. The native editor keeps its standalone checks in [fixture.inl](../crates/asi/native/editor/fixture.inl).

## Incoming chat

1. The session snapshots client rows. Each row still holds the original bytes.
2. The session decodes the body into a document. The view requests its translated parts through the pipeline. It uses the original parts while the answer is pending.
3. The service admits work when capacity is available. The next available result updates the service revision. The session sees that change and rebuilds the chat view from the cached answer.
4. The chat frame publishes temporary buffers to C++. The C++ consumer copies them during the call. The native renderer still checks that a prepared row belongs to the current draw.

## Outgoing text

1. The C++ editor observes the active field and queues a preview or a final request. Online generation is reserved for an explicit send or edit action.
2. The ASI captures the request revision together with the text, path and outgoing epoch. The reverse service runs the text through the pipeline.
3. Before publishing, the ASI checks that the revision, epoch and text still match. The editor displays partial results and uses a current final result for a translated submit. Alt + Enter uses the current field.
4. The native editor retains control over the field and the submit route. The Rust encoding boundary checks whether the result fits the target format.

## Maintenance boundary

The ASI module names remain stable even where source files live in subdirectories. Keep regression test names used by the gate in sync with any future module renames. Retain the C ABI, pipe protocol, settings masks, lock boundaries and scheduler order when reorganizing code.

Use [Build and test](BUILD.md) and the [regression checklist](REGRESSION.md) for acceptance. The local DX9 fixture and private client checks provide different evidence. Record both before claiming compatibility.
