# GTA font profiles

SAMP-20, SAMP-21 and SAMP-22 share [one decoder](../crates/samp-text/src/glyphs.rs). This is a standalone library test. No GTA text event, font replacement, menu selection or new game support is enabled by it.

## Selection and evidence

A font table describes how the server encoded display bytes. The [rustext converter](https://github.com/ziggi/rustext/blob/1a9b037bc704e6443d69ffdf883ca9bc5de44144/src/converter.cpp) uses the [same profile](https://github.com/ziggi/rustext/blob/1a9b037bc704e6443d69ffdf883ca9bc5de44144/src/hooks.cpp) for several display paths. This module has no server or packet integration. It uses two columns of the published table for offline comparison. No font assets are bundled.

1. Select the profile separately from the language of a label. For a Russian server, pass no confirmed profile on first sight, on a tie or when evidence is weak. This selects SanLtd. A confirmed profile, such as OneC, overrides the preference. A new connection needs fresh evidence. A caller that has confirmed ordinary text can skip table analysis entirely.
2. Keep the original bytes. Decode a single GameText message, a TextDraw string in styles 0–3 or one menu field. Retain the menu row, column, enabled state and geometry outside the decoder. Other TextDraw fonts pass through, including sprite and model identifiers. UTF-8 and Korean use their ordinary page. Tilde directives and key arguments stay protected.
3. For single-byte input the callback receives the original range, ordinary reading and a unique table candidate where one exists. A caller must supply independent evidence before selecting a table reading. For example, 97 can represent Latin a or Cyrillic а. SanLtd codes 69 and 101 each have two Cyrillic interpretations. An uncertain range remains visible in its original form as a literal, outside model input. The table retains the inverse alternatives for punctuation but does not rewrite punctuation. Confirmed adjacent text is parsed together. There are no phrase lists.
4. Include the session, source identity and revision, raw bytes, page, chosen profile and runs in any presentation cache key. Rebuild from the original bytes when evidence changes. Reject stale results on change, hide, expiry, reuse or reconnect. An adapter still needs to enforce those rules.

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
