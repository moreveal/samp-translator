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

## Local worker recovery

A translation has no fixed completion deadline on CPU or GPU. The [worker supervisor](../crates/asi/src/runtime/service/recovery.rs) watches a pending request only after dispatch. The ASI enables progress reports on its local worker pipe. A bare tab on a line marks an inference step and carries no text. Reports are rate limited to one per second across CPU lanes. The reader consumes these markers before interpreting the response format. Preview frames and individual batch results also count. Both directions of a shared GPU process see the same progress.

A closed pipe signals failure immediately. For an open pipe the supervisor requires 60 observed seconds without progress. A long gap between polls counts for at most a second to avoid treating system sleep as a stall. This is a heuristic. A single opaque encoder, alignment or device call that emits nothing for a full minute can still look stalled. Revisit the instrumentation if that occurs on supported hardware. A timer thread sending unconditional heartbeats would hide a blocked decoder. Startup, installation and online provider deadlines are separate.

A previously ready CPU worker restarts from installed files with its original language pair and decoding settings. Both directions use the same policy. Retries wait one second, then double up to 30 seconds and continue while the route is needed. A CPU restart keeps completed answers and independent provider paths. It drops the failed pipe and in-flight work. Only current subscribers can request the translation again. A new process must finish a request before the retry delay resets. A missing optional model that never loaded does not start a retry loop.

If a running GPU process fails, the manager releases both directions, uses CPU fallback and retries the installed model while GPU translation is selected. There is no automatic installation or driver change. Switching models or disconnecting retires the previous session. Worker recovery never sends chat, submits a dialog or replays an API request.

## Incoming chat

1. The session snapshots client rows. Each row still holds the original bytes.
2. The session decodes the body into a document. The view requests its translated parts through the pipeline. It uses the original parts while the answer is pending.
3. The service admits work when capacity is available. The next available result updates the service revision. The session sees that change and rebuilds the chat view from the cached answer.
4. The chat frame publishes temporary buffers to C++. The C++ consumer copies them during the call. The native renderer still checks that a prepared row belongs to the current draw.

### Online delivery

For incoming chat and dialogs, the worker requests server-sent events from Chat Completions. The [event reader](../crates/worker/src/online/batch/stream.rs) locates closed translation entries across deltas and passes each through the normal JSON decoder. Rows containing commands retain the complete original as context. Each editable field uses an ordinary translation ID. The [document plan](../crates/worker/src/online/batch/prose.rs) requires every field of a row before composing that row with its original commands and styles.

The worker publishes a complete row with its batch ID and source index. The session checks ownership and content before updating the display cache. The final report reconciles duplicate or missing IDs, accounts for usage and releases the request slot. A reset discards late messages. Outgoing drafts always wait for the final reply.

With learning enabled, the model sees the current server's category names only when the request includes new commands. Both the prompt and schema put translations before vocabulary. A connection that declines streaming uses buffered replies and queues dictionary work separately behind visible translations. This fallback costs an extra request. Revisit it if a provider offers independent delivery of structured fields.

### Server identity on reconnect

The [endpoint resolver](../crates/asi/src/game/client/endpoint.rs) keys saved language and encoding by canonical IP and port. Some clients replace the IP with a hostname on reconnect. A stable snapshot of the connection owner, host and port identifies each connection. Changing any of them invalidates pending work even when the new address resolves to the same profile.

Numeric addresses are available immediately. For a qualified hostname, a background thread asks the Windows resolver for the address. Only one lookup can be outstanding. A failed system lookup gets one retry after two seconds. The session ignores stale replies and keeps the result for this connection. The OS may contact its configured DNS server. No translation service receives the hostname.

Only one distinct usable IPv4 address can select a profile. Pending, failed or ambiguous lookups keep the unknown-server default of paused translation. Never infer the profile from a matching port or the previous connection. DNS can differ from the actual peer if records rotate. Revisit this fallback if the client exposes a reliable connected address across transport wrappers.

### Automatic server encoding

The [detector](../crates/samp-text/src/detection.rs) runs on the session thread before translation scheduling. It compares retained rows without their moving slot and consumes only new chat bodies from the native history or its SDK producers. A reconnect drops accumulated evidence and skips any retained tail. No votes come from prefixes, drafts, model output, the demo, or the UTF-8 room and world callbacks. On a renderer-only connection there may be no evidence. The player language never selects the input page.

The candidate set is Windows-1250 through 1258, 874, 932, 936, 949, 950 and UTF-8. On Windows the [codec boundary](../crates/windows-codec/src/lib.rs) uses explicit Windows page numbers, rejects invalid sequences and disables best-fit output. Encoded text must decode back exactly. UTF-8 uses strict Rust conversion. Portable builds use encoding_rs for legacy pages. Its WHATWG GBK accepts GB18030 four-byte sequences and Big5 includes HKSCS mappings, so those decoders cannot define the Windows wire contract. The Windows tests compare representative mappings and exercise both differences.

The last 128 normalized byte keys suppress repeats, including changing counters and color tags. Only the duplicate check uses those keys. The detector scores original bytes under each candidate using script consistency, character frequencies, case, combining marks, punctuation and repetition. Identical decoded strings receive equal support. Pure ASCII adds nothing. If every score is below six, a zero row ages the 12-observation window. A server language hint contributes two points once to the total. Before confirmation, use the saved automatic page or the language fallback.

Initial confirmation requires three strong readings among the last four, a five-point lead and at least two wins against each rival. A change requires five of six, a ten-point lead and four wins per rival. A separate 100-row window controls persistence. At least 90 rows must strongly support the same winner, with at least 60 outright wins and a cumulative lead of 200 points against each alternative. Three of the last four rows must still be plausible. This test excludes the language hint. A page change resets the long window. The detector needs no model, network or GPU.

An endpoint's encoding file contains a stable marker followed by the Windows ID. Previous numeric estimates and manual choices cannot activate monitoring. In monitoring mode, including immediately after reconnect, the detector decodes only the saved page. It skips neutral short fragments, shared punctuation and weak single UTF-8 accents. Three suspect observations in the last four remove the saved result, replay the suspect bytes once through the full scorer and restore normal switching hysteresis. A plausible but incorrect reading can go undetected if the byte repertoires overlap. Deleting the encoding file while disconnected restarts detection. Revisit these limits if independent mixed streams fail to converge.

A change rebuilds the visible history from original bytes, invalidates the surface and draft generations, and resets both directions without requesting a new model.

Western accents and inverted punctuation compete with Baltic and Central European letters at the same byte values. While a confirmed Latin page is still untrusted, a translated send can use the server language's Latin fallback if the active page cannot encode it and the fallback round-trips the entire body. At least three of the last four observations must give the fallback a top score of eight or more, and none may favor the active page over it. This decision applies to one submission. It leaves incoming decoding and persistence unchanged. Non-ASCII command prefixes, manual edits and unchanged sends cannot take this route. Revisit the threshold if independent mixed-language samples show incorrect sends.

### Unicode output and font coverage

The server page controls native input and outgoing wire bytes. The stock chat can reuse a local narrow draw only after exact conversion, with UTF-16 runs available for wide rendering. The room adapter passes UTF-8 directly to the host. A correct Unicode string can still encounter a missing glyph.

The main D135A5CD atlas omits Latin Extended-A. Its two embedded fonts contain Šš and Žž but lack Čč, Ćć and Đđ. Requesting a wider range alone can recover Š, while Č still requires glyph data. The translator's own menu atlas is independent.

### Overlay fonts and DX9 recovery

Chat provides the last observed row and input geometry. Build the ImGui frame there and submit the overlay once at the visible EndScene so later SA-MP dialogs stay behind it. The device can end several scenes, including a cached texture the size of the screen. Check the active render target against the primary back buffer before submitting. Skip intermediate surfaces without consuming the pending frame. Release both surface references immediately. The hidden dictionary fixture specifies its capture surface explicitly.

If the callback is unavailable or missed, draw directly on the back buffer until the visible callback resumes. A new frame or device reset discards pending draw data. This keeps the existing render callbacks and avoids writing to a texture that can outlive a drag or a closed menu. Revisit the boundary if a client presents a different swap chain or draws its controls after EndScene. Use the cursor for both chat tooltips and the bottom edge of each native field for draft previews.

The [overlay atlas](../crates/asi/native/menu/fonts.inl) serves settings, drafts and originals on hover. It includes the selected language pair, menu script, shared Latin text, punctuation and icons. The larger title face needs only the product name. Mixed text can add another script for the current draw. Outside a Chinese or Korean route, only the Chinese and Korean characters in the visible text and menu are requested. A change in coverage replaces the atlas. Keeping full coverage on an active East Asian route avoids rebuilding it as each new draft arrives.

Keep the alpha mask for device resets and release the font files after rasterization. The overlay owns the DX9 font texture. It expands the mask directly into locked texture rows with white RGB and the original eight-bit alpha. This avoids allocating a second full image in the 32-bit game, even temporarily. The pinned ImGui DX9 backend's new-frame step only creates its default font texture, so the overlay skips that step and uses the backend for draw submission and geometry buffers. Recheck this contract when upgrading ImGui or adding colored glyphs. Keep the packed rectangles needed for the software cursor.

Skip the overlay while the device is lost. Publish a texture ID only after a successful unlock. Release incomplete textures and skip the failed frame, including when the original would normally draw at EndScene. Clear the ID and release the texture before resetting the device or replacing the atlas. A failed full Chinese or Korean upload switches to visible glyphs until the selected scripts change or the device resets. This trades extra work on changing text for a smaller texture.

### Replacement chat fonts

The [font adapter](../crates/asi/native/display/room_fonts.inl) expands text and outline ranges for both the built-in and the selected custom face. The host still controls font selection, merge order, texture invalidation and upload. An already built atlas can be refreshed without depending on plugin load order.

[Instruction analysis](../crates/asi/src/display/room_layout.rs) follows the deferred branch through the selected and default rebuilds to repeated face registrations. It accepts both an inline reset and a separate reset routine. Both must invalidate device resources and clear the same byte tested by the branch. [PE checks](../crates/asi/native/display/room_font_layout.inl) require a committed writable flag and a sorted, terminated, read-only table of 32-bit Unicode ranges. Only verified calls that pass this table to the range argument can substitute the union.

For each target script, subtract the host's sorted intervals from the requested union. A split or coalesced table with the same coverage needs no change. When the difference is empty at startup, leave the original pointers in place, skip both font hooks, skip opening system fonts and do not request an atlas refresh. Install the callbacks only on the first uncovered script. Returning to native coverage restores the original ranges with a single deferred refresh. Existing callbacks then pass through. The coverage test uses the host's declared ranges. A font file may still lack individual glyphs.

The host receives the union for its own text and outline registrations, including the player's custom file. Its font builder filters unavailable characters and keeps existing glyphs first. Avoid parsing player font files a second time. Only the borrowed Windows face gets the difference, which excludes all code points already requested by the host. Require the data and length arguments for both merge registrations to come from the verified optional font slot.

The optional supplement uses the host's own missing-glyph merge slot. Require the built-in selection, an empty non-null slot, a shared text and outline loader, borrowed font data and a matching ownership check at cleanup. A mapped Windows face (Arial Bold or Segoe UI Semibold, with script-specific choices for East Asian text) stays alive across device resets. An absent face or incompatible ownership contract leaves range expansion available. Custom selections never receive this supplement, including when a selected file fails to load.

An immutable, sorted union retains the original ranges and adds extended Latin, Cyrillic and combining marks. Greek, Hebrew, Arabic, Korean, Chinese and Japanese ranges depend on the target code. Greek and Japanese have no selectable translation route yet. The host can register eight faces including outlines. To limit texture growth, use the common ImGui Han sets and the 2,350 KS X 1001 syllables instead of whole CJK blocks. This leaves rare characters outside those sets. Shaping and bidirectional layout remain host responsibilities. Revisit the range budget after measuring large fonts and device resets in a private client.

### Missing letters in room translations

The [display fallback](../crates/asi/native/display/room_fallback.inl) runs after the host has built its font atlas. It follows the font and adjacent pixel size read by the host text measurement routine. Tabs provide the face directly. The adapter checks the live 32-bit glyph index, stride and reference letters before substituting anything. An unknown layout leaves the original UTF-8 intact. Coverage is checked again on every draw so selecting a different face takes effect without a stale substitution.

Only missing runs of letters in translated rows and controls are candidates. Windows ICU applies Any-Latin and Latin-ASCII with no plugin dictionary. The small per-thread cache holds conversions only. The entire result must fit the temporary buffer and its letters and separators must exist in the current atlas. Unsupported conversions, missing ICU, icons and markup pass through. The same display buffer supplies both width and drawing. The translation cache, hover source, drafts and wire bytes are unchanged.

Romanization is lossy and can be language dependent. For example, the system converts Đ to D. A generic Han reading may differ from the intended pronunciation. Prefer actual glyphs whenever possible. Revisit this fallback if the host introduces its own per-glyph font substitution.

### Detector verification on Windows

At the automatic encoding checkpoint, an x86 release probe tried every byte separately with each decoder. Windows-1250, 1251, 1252, 1254, 1256 and 1258 each accepted all 256 values. A policy of permanently locking the only remaining strict decoder cannot distinguish even those six pages.

For an independent check, feed the bubble, skills, market and chat fixtures from crates/samp-text/tests/fixtures with a Korean hint, once per source encoding in a fresh detector. Both CP1251 checkout bytes and UTF-8 Git bytes confirmed their respective pages. A separate x86 release probe compared 5,000 variants per encoding under both modes, resetting every 80 rows so that the full scorer could not enter monitoring. Median times on the same host were 35.9 versus 5.7 microseconds for CP1251 and 43.3 versus 4.6 microseconds for UTF-8. These are session-thread observation times, excluding rendering and translation.

A synthetic replay fed 180 unique variants of the international test rows per page, then repeated the stream on a fresh detector with the saved result. All 15 retained the correct page in monitoring mode.

A second replay restored a trusted Windows-1251 result, then supplied the first 12 Russian source rows from bench/rp.tsv as UTF-8 and the first 30 as Windows-1251. With Russian, Korean and English hints, the fifth UTF-8 message switched the page and the eighth legacy message switched it back. The private server fixture can emit these streams with /utf8 and /burst. Its startup check covered compilation and binding to loopback only.

## Documents and pending work

A verified DXUT draw copies the static list body before observing controls. The session waits for that draw to finish, then orders the caption, headings and buttons ahead of data. A tab stop remains a native column even if an earlier column is empty. Duplicate strings can share inference. The display checks the live subscription again when publishing. Changing the dialog ID, style or table header discards its online context. An unverified list still uses independently owned native draws. The original prompt, selection and hit testing stay in the client.

The common renderer offers every missing independent field before yielding. Colors within a phrase use source links when supported. Authored list markers remain outside the request. The source supplies numeric values and their formatting for each presentation. An integer with linguistic material on both sides can require contextual alignment. Failed links, unrecognized fields or changed controls must never authorize positional edits to a previous translation.

The CPU service sends the first miss immediately. While it runs, subsequent misses accumulate in a bounded queue. Each parallel wave carries a sequence number and returns indexed answers independently. The worker shares one model across lanes. A reset discards the queued keys and drains the old sequence. A draft keeps its own revision and pipe. See [measurements and limits](../bench/documents.md) and [online protocols](ONLINE.md).

## Replacement chat and world text

The [compatibility layer](../crates/asi/src/game/compat.rs) combines independently verified native and replacement capabilities. The same selection supplies the settings frame, workers, screen text and browser adapter. A paused session retains selected switches. A missing renderer retains the saved display choice but cannot admit work. The startup log records availability separately from enabled features. Browser documents can appear later, so their opt-out stays accessible.

The [native image reader](../crates/asi/native/compat.h) checks PE sections for the replacement renderers and object text. Room and world discovery share one module snapshot before either attaches callbacks. Each keeps its own candidate and rejects ambiguous ownership. Stock client layouts share checked memory reads and relative call checks. TextDraw can verify a covered field read through its constructor, setter and scratch copy. Both callback sites must remain intact. Missing key expansion affects fields that require it.

The [room adapter](../crates/asi/native/display/chat_layout.inl) searches readable code for related operations on rows, children and the editor. It accepts both inline and split implementations. If one virtual method changes, its verified sibling can identify a candidate in the same table. The candidate must still use the expected text fields, calling convention and font operation. A missing child leaves plain rows available.

The [room UI adapter](../crates/asi/native/display/room_controls.inl) shares the existing On-screen text switch, menu queue and translation route. It uses UTF-8 independently of the server code page. A bounded cache holds up to 128 labels. Labels use a read-only source offset or a dynamic content key, with the original bytes checked before reuse.

Discovery decodes the owner's x86 calls at attachment. The hidden-ID delimiter loop may be inline or shared. Measurement and both plain and clipped renderers must agree on the label path and draw ABI. The draw list alone has lost the widget identity. A per-thread measurement links an exact visible span to one draw in the same frame and translation epoch. The widget keeps the original ID. An optional combo getter distinguishes preview text from selectable items. The explicit caption span beside a numeric editor follows the wrapped text path. Status rows require their own measurement followed by the background and progress rectangles and the short text draw inside a loop. The short overload may delegate or share the underlying font renderer. Room tab titles bypass widget measurement and arrive at the draw list as dynamic, NUL-terminated strings. Their font wrapper must call the same text metrics operation as the widget path. Both the measurement and draw of the unread badge branch on the same field. Only the title sites are eligible. Require matching font, pointer, bytes and epoch in the same frame. The host uses the translated advance for the background, badge and click target. Arbitrary strings on that font, input buffers and unrelated draws remain native.

Ambiguous paths stay disabled independently. The adapter uses no UI phrases or binary version keys. Recheck the calling convention, argument ownership and lifetime before admitting a new renderer. The native layout still limits long translations and may clip them.

The [world adapter](../crates/asi/src/display/world.rs) checks that measurement and drawing are used together, then traces callers through centered lines to a label pool or timed bubbles. The font also draws unrelated player information. The [native bridge](../crates/asi/native/display/world_text.inl) checks the calling site and scopes ownership to one invocation when both sources share a renderer. Older direct label draws and separate bubble styles remain independent.

Discovery costs a startup scan. It avoids per-frame searches and does not require an image name, export, digest or function alignment. Changed field layouts, stack conventions or inlined owners may require new evidence. If a route is missing or ambiguous, keep its original draw and saved preference. Revisit detection with an inert image and a private client trace before accepting another layout.

## Outgoing text

For outgoing chat, the editor separates the literal slash word and its surrounding spaces from the text. A draft revision covers the entire original line. Only the body goes to the ordinary translation path. Both live previews and final results include the original prefix. The arrow transfers the complete line. The editor checks the prefix again against the current input before submission. The client handles routing through its own command dispatcher. Only a retry receives the code page and the byte budget remaining after the literal prefix. The standard client has a 129-byte input buffer including the terminator. Oversized commands stay visible without splitting. The room editor owns its text storage and encoding. It receives the complete draft and must return the same text before submission.

The same validated boundary supplies the authored and sent bodies to the four-second echo window. Ordinary messages start at byte zero. Keep the complete pair for reordered sentences and index each nonempty `Text` span separately so a server can omit surrounding fields. If the protected structure differs, a partial match keeps the sent span. Resolve overlapping matches against the unmodified incoming document before restoring any text. This keeps repeated fragments independent and prevents a restored phrase from triggering another replacement.

The adapter has no argument schema for custom commands. It excludes password dialogs and checks common authentication verbs before copying chat arguments. Other free-form command text may include server parameters. Check the preview and use the original when a parameter must stay literal. Never rely on a command name to identify every server's private fields.

1. The C++ editor observes the active field and queues a preview or a final request. Online generation is reserved for an explicit send or edit action.
2. The ASI captures the request revision together with the text, path and outgoing epoch. The reverse service runs the text through the pipeline.
3. Before publishing, the ASI checks that the revision, epoch and text still match. The editor displays partial results and uses a current final result for a translated submit. Right Shift + Enter uses the current field.
4. The native editor retains control over the field and the submit route. The Rust encoding boundary checks whether the result fits the target format.

Keep the preview and final answer in Unicode until submission. An explicit online request can outlast the local preview grace period. Changing the draft, losing focus or opening settings cancels the queued send. If encoding fails in the editor, retain the text and show the reason so the player can edit it.

## Unicode text

The [Unicode integration](UNICODE.md) shares layout, glyph selection and rasterization across the existing CFont, client font and object material adapters. The host resolves owners and keeps native interaction, geometry and timing. Each adapter supplies a validated, single-use presentation to the library. Unknown fields retain their original draw. Legacy atlas encodings remain an input concern. A Unicode presentation does not need to be re-encoded in the server's byte alphabet to reach the screen.

## Object material text

The [material adapter](../crates/asi/native/display/material_text.inl) follows the client's object pool to the native texture factory. At the font level the owner is missing. At the device level the source, layout and slot are missing. The client's texture selection function still has the current object and background key. The adapter requires a unique, initialized text slot and copies the source and style for that draw. Ordinary textures and ambiguous matches go through the original function.

The [worker bridge](../crates/asi/src/display/surfaces/materials.rs) shares final translations by source bytes within a language and provider generation. A fresh draw must still match the full sign including its style. No object pointer crosses into asynchronous work. The native cache retains only its own textures. After a successful DX9 presentation on the material device, it polls up to eight visible requests and creates at most one texture outside the game scene. This lets a stationary sign receive its translation when the client only constructs materials during streaming. The construction callback still drives the cache if no presentation has been observed recently. The cache is bounded by 96 entries and 8 MiB of pixel data.

The original texture stays with the client. A trusted code page and strictly reversible non-ASCII source can supply a readable managed texture at the first bind, even while the translation queue is locked. The render thread only replaces it after the final text fits and its texture is ready. This synchronous first bind uses no scene or render-target switch. ASCII, untrusted or unsupported sources retain the stock texture until a valid result is available. Device loss releases both kinds of cached texture. Incoming route index 8 uses mask 256, independent of player setting 4096. Old online profiles retain their eight existing paths. Disable **Object text** before rolling back to a build that accepts only 12 setting bits.

## Maintenance boundary

The ASI module names remain stable even where source files live in subdirectories. Keep regression test names used by the gate in sync with any future module renames. Retain the C ABI, pipe protocol, settings masks, lock boundaries and scheduler order when reorganizing code.

Use [Build and test](BUILD.md) and the [regression checklist](REGRESSION.md) for acceptance. The local DX9 fixture and private client checks provide different evidence. Record both before claiming compatibility.
