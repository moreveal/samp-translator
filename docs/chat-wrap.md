# Incoming chat wrapping

## Evidence in 2.0.0-beta.11

The R3-1 storage fixture in `client::tests::chat_storage_boundaries` exercises the shared 252-byte record reader. The timestamp occupies bytes 0 through 3. The prefix occupies a separate 28-byte field. The reader copies the body from bytes 32 through 175 up to the first zero. With a full prefix, 143, 144 and 145 ASCII input bytes produce 143, 144 and 144 body bytes. In-band color tags consume storage. Missing bytes cannot be reconstructed.

This test measures the record parser. The final font observer in `native/chat.cpp` declines a nonterminated 144-byte source. Neither measurement establishes how the client decides visual line length or whether a prefix, a timestamp or a color tag counts toward 144. The R1, R3-1, R5 and DL client profiles have no verified visual counting rule. The DX9 preview reserves one fixed row per entry. It does not measure native scrolling, font changes or another renderer's ownership.

## Renderer contract

`samp_text::wrap::plan` takes one incoming display document, a count of rows reserved exclusively for that entry, and a monotone fit predicate. Use the same planner for original and translated text. Use the entry's observed body inset for all rows, draw its prefix and timestamp only when `first` is set and resolve `inherited` against its base color. Keep all row hit rectangles associated with that same original entry. Never write a continuation to history or feed this plan to the send path.

The predicate receives both the exact tagged slice and visible Unicode text. Supply the verified client counting rule and measured width for the active font. A calibrated limit of 144 admits 144 units inclusively. UTF-8 byte offsets in the planner only identify slices. Each break preserves extended grapheme clusters, even across a color change. Word breaks take priority when they fit the reserved rows. If they would occupy too many rows, a second pass tries hard grapheme boundaries.

Unknown measurements, no space, a cluster wider than a row or an unsupported multiline body yield no plan. Leave the existing draw untouched. Recompute after geometry changes and skip planning if another renderer has already wrapped the entry. The current callback does not expose a reliable reservation or grouping of these rows, so this library is intentionally disconnected from native draw and has no effect on the installed client.

## Reproduction

Run `cargo test --locked --release --target i686-pc-windows-msvc -p samp-text`. The five wrap tests cover 143/144/145 supplied grapheme units, CP1251, CP949 byte budgets, emoji, internal color changes, inherited styles, prefix costs, word boundaries, long words and insufficient space. They use synthetic measurements.

For integration, first capture native row ownership, first and continuation rectangles and counting behavior in the fixture. Vary only one of the prefix, timestamp, inline colors and encoding at a time. Compare an already truncated row with a short source that translates to more than 144 units. Only enable wrapping once the adapter can reserve every continuation before drawing.

For a subsequent private R3-1 check, compare translation off and on with Ctrl + Alt + T. Use one controlled incoming row per case. Toggle F7, change font size, scroll both directions and hover every continuation. Repeat alone and with the existing Chat++ installation. Expect one timestamp, one history entry, aligned continuations, uninterrupted styles, the same original on hover and no overlap or duplicate wrap. Capture the full chat area, font size, screen resolution and original bytes for any failure.
