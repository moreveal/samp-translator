# GTA font profiles

SAMP-20, SAMP-21 and SAMP-22 share [one decoder](../crates/samp-text/src/glyphs.rs) and [display state](../crates/samp-text/src/presentation.rs). The x86 offline test runs all three through the CPU translation pipeline. The owner confirmed ordinary global and personal TextDraws on R3-1 build B1EA6E9E, including proportional text and expanded keys. GameText and classic menus still require an in-game retest.

The **On-screen text** switch covers all three paths. Turning it off drops pending display results and keeps the original font calls. The client can read UTF-8 input separately from the font used for output. With no confirmed output table, the adapter accepts representable ASCII only. A translation requiring Cyrillic or Hangul keeps the original on the stock path. This does not repair missing glyphs in the original itself.

## Selection and evidence

A font table describes how the server encoded display bytes. The [rustext converter](https://github.com/ziggi/rustext/blob/1a9b037bc704e6443d69ffdf883ca9bc5de44144/src/converter.cpp) uses the [same profile](https://github.com/ziggi/rustext/blob/1a9b037bc704e6443d69ffdf883ca9bc5de44144/src/hooks.cpp) for several display paths. This module has no server or packet integration. It uses two columns of the published table for offline comparison. No font assets are bundled.

1. Select the profile separately from the language of a label. For a Russian server, pass no confirmed profile on first sight, on a tie or when evidence is weak. This selects SanLtd. A confirmed profile, such as OneC, overrides the preference. A new connection needs fresh evidence. A caller that has confirmed ordinary text can skip table analysis entirely.
2. Keep the original bytes. Decode a single GameText message, a TextDraw string in styles 0–3 or one menu field. Retain the menu row, column, enabled state and geometry outside the decoder. Other TextDraw fonts pass through, including sprite and model identifiers. UTF-8 and Korean use their ordinary page. Tilde directives and key arguments stay protected.
3. For single-byte input the callback receives the original range, ordinary reading and a unique table candidate where one exists. A caller must supply independent evidence before selecting a table reading. For example, 97 can represent Latin a or Cyrillic а. SanLtd codes 69 and 101 each have two Cyrillic interpretations. An uncertain range remains visible in its original form as a literal, outside model input. The table retains the inverse alternatives for punctuation but does not rewrite punctuation. Confirmed adjacent text is parsed together. There are no phrase lists.
   For Russian single-byte fixtures, the conservative reading requires a unique Cyrillic interpretation, two distinct unusual characters in the ordinary reading and at least one ASCII letter or non-letter. This filters short Latin lookalikes. It cannot identify a font by itself. A wrong profile can still give a plausible reading. The model fixture uses the same decision for all four fields.
4. Give each connection and model configuration its own display state. Clear it on reconnect or route change. Replace a field on show, update or changed evidence, including reuse of identical bytes. Each immutable request owns its document. Completion requires the same allocation to be current. Hiding an entry or closing a menu removes its subscription. GameText requires the original absolute expiry time. A late translation never renews it.
5. At draw time, check the current bounds and glyph coverage. Pass a fitting replacement to the same draw operation or delegate the full operation to the original renderer. The state owns only the text. Geometry, disabled rows, hit regions, highlighting, selection, the original animation and the timer belong to the client.

## Fixture coverage and integration limits

The display tests distinguish global and personal IDs, replace styles 0–3 with sprite and model fields, reuse the same slot with identical bytes, expire a reply at the deadline and complete one- and two-column menus in reverse order. The menu cases cover the title, headers, 12 rows, a blank price, a rejected fit and close. A translated control sequence must match the original in order and content.

The x86 test `gta_fields_reuse_the_worker_and_reject_obsolete_readings` replays the same bytes across four fields. With a selected SanLtd profile it preserves the key and color directives, completes one offline RU→EN request and rejects a superseded profile. An uncertain all-Latin field causes no extra inference. The test supplies the source event and fit decision.

The R3-1 [font bridge](../crates/asi/native/gta.inl) matches the draw buffer to its active global or player slot during pool rendering. The [worker](../crates/asi/src/gta.rs) sees the source before key expansion. A binding change needs no new translation. The bridge resolves each protected key through the client on a private copy and checks the current expansion against the observed draw. It measures each explicit line with the active [GTA font](https://github.com/DK22Pac/plugin-sdk/blob/master/plugin_sa/game_sa/CFont.cpp). Fixed spacing can fall back to counting visible glyphs. Missing proportional metrics, mismatched expansions, wider lines and unsupported output glyphs keep the original draw. New output is limited to ASCII until a target font is confirmed.

The native fixture uses simulated advances and two different bindings. The offline RU→EN test translates a SanLtd word with and without a key using one model request. Neither test establishes actual on-screen bounds, automatic wrapping or selection. The shared worker test covers the same decoded word in global and personal TextDraws, a timed message and a menu cell. It rejects a one-byte buffer shortfall and a stale timed result.

The [GameText adapter](../crates/asi/src/hud.rs) records an R3-1 display call only when the [active GTA message](https://github.com/gta-reversed/gta-reversed/blob/master/source/game_sa/Messages.cpp#L529-L547) points to the client's source with the requested duration. It checks the style, original start time, game clock, source bytes and exact [HUD buffer](https://github.com/DK22Pac/plugin-sdk/blob/master/plugin_sa/game_sa/CHud.cpp#L7) on lookup. Only the matching font call receives a private copy. The same check applies to line measurement and drawing. The engine owns timers and animation. The message start must fall inside the display call. The R3 scratch pointer is shared across styles. Compare the owned snapshot with the displayed slot even if another style has since reused the pointer. Centered styles 3, 4 and 6 can expand within a conservative half-screen budget using current character advances and the original line count. A mismatched expansion or a message without a terminator in 128 bytes keeps the native text. A style rendered from a different buffer will also stay native.

When another renderer already owns the processor, the adapter checks the standard direct and bottom-aligned font methods separately. The direct path covers styles 3, 5 and 6. The bottom-aligned path handles styles 1, 2 and 4 before measuring. Style 0 stays native on this fallback. The adapter leaves an occupied entry untouched. Check the activation message and the first observed display stages in startup.log. They contain no player text.

The [classic menu adapter](../crates/asi/src/menu_bridge.rs) resolves the current pool ID, the native field key and the returned pointer together. It gives each of 27 fields its own 32-byte buffer, including the terminator. Show and hide invalidate pending results even for identical text. The [standard menu renderer](https://github.com/gta-reversed/gta-reversed/blob/master/source/game_sa/MenuSystem.cpp#L292-L333) requests column headings and rows during display and scales item text to the column. Check title refresh, header fit and selection in-game. No adapter changes an input event, row index or network payload.

## Reproduce

    cargo test --locked --release --target i686-pc-windows-msvc -p samp-text
    cargo clippy --locked --release --target i686-pc-windows-msvc -p samp-text --all-targets -- -D warnings

The tests supply synthetic byte sequences and explicit evidence. The SanLtd sample [141, 97, 157] and OneC sample [130, 97, 158] each decode to «Чай» under their own profile. Test coverage includes native English labels, plain CP1251, mixed text, key directives, case collisions, timers, empty cells, invalid bytes and unknown fonts. These are table-derived fixtures. They do not verify a specific installed font, automatic language detection or translation quality.

Before activation, collect paired original bytes and known visible strings for R3-1, calibrate independent per-range evidence on held-out English, Cyrillic and mixed labels, and verify one native draw with correct timing and input. Preserve the native display when these conditions are absent. See the [private baseline](R3-SESSION.md). Include the following notice with any distributed build containing the table data.

## Table attribution

The SanLtd and OneC data are adapted from [ziggi/rustext](https://github.com/ziggi/rustext/tree/1a9b037bc704e6443d69ffdf883ca9bc5de44144), revision 1a9b037bc704e6443d69ffdf883ca9bc5de44144. The upstream source credits Fro1sha for SanLtd symbol codes. The [upstream license](https://github.com/ziggi/rustext/blob/1a9b037bc704e6443d69ffdf883ca9bc5de44144/LICENSE) follows.

MIT License

Copyright (c) 2016 Sergei Marochkin

Permission is hereby granted, free of charge, to any person obtaining a copy
of this software and associated documentation files (the "Software"), to deal
in the Software without restriction, including without limitation the rights
to use, copy, modify, merge, publish, distribute, sublicense, and/or sell
copies of the Software, and to permit persons to whom the Software is
furnished to do so, subject to the following conditions:

The above copyright notice and this permission notice shall be included in all
copies or substantial portions of the Software.

THE SOFTWARE IS PROVIDED "AS IS", WITHOUT WARRANTY OF ANY KIND, EXPRESS OR
IMPLIED, INCLUDING BUT NOT LIMITED TO THE WARRANTIES OF MERCHANTABILITY,
FITNESS FOR A PARTICULAR PURPOSE AND NONINFRINGEMENT. IN NO EVENT SHALL THE
AUTHORS OR COPYRIGHT HOLDERS BE LIABLE FOR ANY CLAIM, DAMAGES OR OTHER
LIABILITY, WHETHER IN AN ACTION OF CONTRACT, TORT OR OTHERWISE, ARISING FROM,
OUT OF OR IN CONNECTION WITH THE SOFTWARE OR THE USE OR OTHER DEALINGS IN THE
SOFTWARE.
