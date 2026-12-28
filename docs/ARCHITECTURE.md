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

## Documents and pending work

A verified DXUT draw copies the static list body before observing controls. The session waits for that draw to finish, then orders the caption, headings and buttons ahead of data. A tab stop remains a native column even if an earlier column is empty. Duplicate strings can share inference. The display checks the live subscription again when publishing. Changing the dialog ID, style or table header discards its online context. An unverified list still uses independently owned native draws. The original prompt, selection and hit testing stay in the client.

The common renderer offers every missing independent field before yielding. Colors within a phrase use source links when supported. Authored list markers remain outside the request. The source supplies numeric values and their formatting for each presentation. An integer with linguistic material on both sides can require contextual alignment. Failed links, unrecognized fields or changed controls must never authorize positional edits to a previous translation.

The CPU service sends the first miss immediately. While it runs, subsequent misses accumulate in a bounded queue. Each parallel wave carries a sequence number and returns indexed answers independently. The worker shares one model across lanes. A reset discards the queued keys and drains the old sequence. A draft keeps its own revision and pipe. See [measurements and limits](../bench/documents.md) and [online protocols](ONLINE.md).

## Replacement chat and world text

The [compatibility layer](../crates/asi/src/game/compat.rs) combines independently verified native and replacement capabilities. The same selection supplies the settings frame, workers, screen text and browser adapter. A paused session retains selected switches. A missing renderer retains the saved display choice but cannot admit work. The startup log records availability separately from enabled features. Browser documents can appear later, so their opt-out stays accessible.

The [native image reader](../crates/asi/native/compat.h) checks PE sections for the replacement renderers and object text. Room and world discovery share one module snapshot before either attaches callbacks. Each keeps its own candidate and rejects ambiguous ownership. Stock client layouts share checked memory reads and relative call checks. TextDraw can verify a covered field read through its constructor, setter and scratch copy. Both callback sites must remain intact. Missing key expansion affects fields that require it.

The [room adapter](../crates/asi/native/display/chat_layout.inl) searches readable code for related operations on rows, children and the editor. It accepts both inline and split implementations. If one virtual method changes, its verified sibling can identify a candidate in the same table. The candidate must still use the expected text fields, calling convention and font operation. A missing child leaves plain rows available.

The [world adapter](../crates/asi/src/display/world.rs) checks that measurement and drawing are used together, then traces callers through centered lines to a label pool or timed bubbles. The font also draws unrelated player information. The [native bridge](../crates/asi/native/display/world_text.inl) checks the calling site and scopes ownership to one invocation when both sources share a renderer. Older direct label draws and separate bubble styles remain independent.

Discovery costs a startup scan. It avoids per-frame searches and does not require an image name, export, digest or function alignment. Changed field layouts, stack conventions or inlined owners may require new evidence. If a route is missing or ambiguous, keep its original draw and saved preference. Revisit detection with an inert image and a private client trace before accepting another layout.

## Outgoing text

For outgoing chat, the editor separates the literal slash word and its surrounding spaces from the text. A draft revision covers the entire original line. Only the body goes to the ordinary translation path. Both live previews and final results include the original prefix. The arrow transfers the complete line. The editor checks the prefix again against the current input before submission. The client handles routing through its own command dispatcher. A translated command that exceeds 128 encoded bytes stays in the editor without splitting.

The same validated boundary supplies the authored and sent bodies to the four-second echo window. Ordinary messages start at byte zero. Keep the complete pair for reordered sentences and index each nonempty `Text` span separately so a server can omit surrounding fields. If the protected structure differs, a partial match keeps the sent span. Resolve overlapping matches against the unmodified incoming document before restoring any text. This keeps repeated fragments independent and prevents a restored phrase from triggering another replacement.

The adapter has no argument schema for custom commands. It excludes password dialogs and checks common authentication verbs before copying chat arguments. Other free-form command text may include server parameters. Check the preview and use the original when a parameter must stay literal. Never rely on a command name to identify every server's private fields.

1. The C++ editor observes the active field and queues a preview or a final request. Online generation is reserved for an explicit send or edit action.
2. The ASI captures the request revision together with the text, path and outgoing epoch. The reverse service runs the text through the pipeline.
3. Before publishing, the ASI checks that the revision, epoch and text still match. The editor displays partial results and uses a current final result for a translated submit. Alt + Enter uses the current field.
4. The native editor retains control over the field and the submit route. The Rust encoding boundary checks whether the result fits the target format.

## Object material text

The [material adapter](../crates/asi/native/display/material_text.inl) follows the client's object pool to the native texture factory. At the font level the owner is missing. At the device level the source, layout and slot are missing. The client's texture selection function still has the current object and background key. The adapter requires a unique, initialized text slot and copies the source and style for that draw. Ordinary textures and ambiguous matches go through the original function.

The [worker bridge](../crates/asi/src/display/surfaces/materials.rs) shares final translations by source bytes within a language and provider generation. A fresh draw must still match the full sign including its style. No object pointer crosses into asynchronous work. The native cache retains only its own textures. After a successful DX9 presentation on the material device, it polls up to eight visible requests and creates at most one texture outside the game scene. This lets a stationary sign receive its translation when the client only constructs materials during streaming. The construction callback still drives the cache if no presentation has been observed recently. The cache is bounded by 96 entries and 8 MiB of pixel data.

The original texture stays with the client. A disabled switch, missing glyph, unsupported code page, stale request or failed fit leaves it visible. Device loss releases the translated textures. Incoming route index 8 uses mask 256, independent of player setting 4096. Old online profiles retain their eight existing paths. Disable **Object text** before rolling back to a build that accepts only 12 setting bits.

## Maintenance boundary

The ASI module names remain stable even where source files live in subdirectories. Keep regression test names used by the gate in sync with any future module renames. Retain the C ABI, pipe protocol, settings masks, lock boundaries and scheduler order when reorganizing code.

Use [Build and test](BUILD.md) and the [regression checklist](REGRESSION.md) for acceptance. The local DX9 fixture and private client checks provide different evidence. Record both before claiming compatibility.
