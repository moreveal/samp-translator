# Incoming chat on embedded ImGui

The translator never asks a chat plugin for its private rows, timestamps, containers or scrolling state. It compares the final ImGui draws with the SA-MP documents the translator already owns. The same renderer handles both tested text calling conventions.

## Data and ownership

1. Read the bounded SA-MP history. A hidden viewport with a zero page size can supply a typed, stable history. If the window has no usable rows, use deliveries from the existing SDK chat publishers. Hidden and publisher histories need a confirmed draw before they request translations. Reset deliveries and visibility on reconnect.
2. Publish the exact UTF-8 document, the visible runs with their source colors and the existing model-aligned presentation. If the SDK supplies a prefix, accept the entire prefixed span as another presentation and keep the prefix out of translation. A new snapshot also advances the ImGui reader if the stock chat draw has stopped. No text from an unknown draw enters the worker.
3. Discover each local ImGui copy through a unique text measurement and draw path sharing a UTF-8 decoder. Check the argument layout and recover the draw command stride and element count field from the glyph writer. Each copy keeps its own callbacks and evidence. A missing optional menu or atlas leaves the text path available.
4. Match contiguous fragments in one list and clip region. Keep separate timestamps native. A space can be consumed at an observed soft wrap. An outline must repeat the same source fragment near the foreground. Prefer an unambiguous complete document. Equivalent deliveries can share one presentation if the translation, all colors and original on hover are identical. For conflicting results, require complete source colors and exactly one matching delivery. Leave incomplete, ambiguous or interleaved rows alone.
5. Confirm two different complete documents on separate baselines through one draw site and horizontal viewport, with a matching measurement or an outline. Each row can have a different vertical clip. Within a row the clip must remain stable. Cached layout without either signal needs a third distinct document. Evidence expires after idle frames. An isolated caption on the same font is insufficient.
6. Measure the ready presentation with the host. Preserve the observed line starts, clip, alpha, outlines and aligned foreground colors. Fit within the existing number of lines. If the translation needs more height, retain the native message. Never change host strings, hit targets, scroll state, text input or network delivery.

The native call runs first. Before submission the adapter verifies the public command, 16-bit index window and every glyph quad, emits the translation with the host text call and retires only the covered original triangles by making their area zero. An unexpected command split retires the attempted replacement instead. The visible result has one foreground. Both vertex ranges remain allocated for the frame. This trades additional geometry for preserving the host's buffers, selection and layout. Revisit this approach if measured frame times or index capacity become a problem on long logs.

## When local history has no matching document

An ImGui drawing helper can still carry the position, color, UTF-8 data and explicit length of a complete message. Discover a unique helper through its outline and foreground paths, including the variant with a separate font selector. Check the argument contract and accept only callers supplying an explicit length and color from the same owner. No private message layout, method index, network event, timestamp string or history file is required.

The helper forwards its original arguments. Its temporary scope authorizes only the matching final ImGui calls with the same byte span, renderer and position. A missing document then uses the existing UTF-8 chat presentation queue. Both passes see one immutable answer. They keep the selected font, origin and renderer flags, including native handling of inline colors. No original text needs to be removed from a draw list on this path. An unrelated call, computed prefix, unverified wrapper or missing translation leaves the native bytes intact.

Test a cold start with timestamps disabled and an empty SDK history, then toggle timestamps, translation and the menu. Check a separate draw of the same words, a nested widget, a shifted position and both outline modes. The scope is optional. Losing it on an update must leave ordinary history matching available.

## Fonts and menu labels

Legacy atlases retain the existing deferred range refresh and default-face supplement. A texture-managed atlas requires a verified current face, texture updates, registration, glyph coverage and removal. At the first missing glyph, request a composite for a later font push. The host builds it from copies of the chosen face's sources, including icons, and a Windows font for the target script. Release the owned composite on a face or script change. Keep the originals available to other windows. Missing capabilities do not authorize a guessed atlas layout.

Settings have their own narrow scope. Pair a visible caption measurement with its exact draw. Keep the native widget ID, user values, font names and selection. Existing tabs, editor and world capabilities remain separate. The settings path never supplies incoming messages or positions.

## Validation

The owner confirmed incoming chat translation in both Arizona and Advance
with build B69FFD816FE8. That run does not establish coverage for all font
changes, timestamp settings or future client builds.

Use the optional images and the texture-managed [fixture](BUILD.md) and follow the [private client checks](R3-SESSION.md). The offline activation check maps an image without initializing the game. It proves callback attachment only. The draw fixture uses actual ImGui buffers, synthetic history and prepared answers. Neither is evidence of a live client translation.

Check the following one-time events in `SAMPTranslator/startup.log`. They record milestones for the session, without message text or identifiers.

| Event | Interpretation |
| --- | --- |
| `RoomFlowNoHistory`, `RoomFlowHasHistory` | ImGui drew while the available chat history was empty or populated. Both events can occur during startup. |
| `RoomEmitterReady`, `RoomCountedDraw` | The optional text emitter attached or an ImGui draw matched its scoped arguments. |
| `RoomDeliveryRequested`, `RoomDeliveryDrawn` | A body absent from history reached the chat queue or its translated foreground was emitted. |
| `RoomFlowCandidate`, `RoomFlowComplete` | A fragment matched, then a complete delivery became unique. |
| `RoomFlowObserved`, `RoomFlowTranslated` | A draw path was confirmed, then a replacement was emitted. Check the final pixels separately. |
| `RoomFlowMultipleRuns`, `RoomFlowWrapped` | A confirmed message had multiple chunks or baselines. |
| `RoomFlowAmbiguous`, `RoomFlowRejectedLayout` | More than one delivery qualified or the fragments did not form one safe layout. |
| `RoomFlowUnsupportedMesh`, `RoomFlowRejectedMesh` | The command layout could not be established or a draw failed buffer validation. |
| `RoomFlowOverflow` | The complete replacement could not fit. |
| `RoomGlyphMissing`, `RoomCompositeCreated` | A host face lacked a character and a supplemental face was requested or registered. Check glyphs and icons after a font change. |
| `RoomControlObserved`, `RoomControlDrawn` | A settings label reached the presentation service or was drawn. |

Recheck the shared path when a client stops publishing to both local sources, renders only pre-baked textures, combines timestamps with unrecognizable content or changes its ImGui calling convention. A matched font or a successful native SA-MP translation alone cannot establish that the replacement chat displayed anything.
