# Unicode integration in SAMP Translator 2.5

The Unicode development branch links [SAMP Unicode](https://github.com/moreveal/samp-unicode) into one 32-bit `SAMPTranslator.asi`. A confirmed game session starts its own font worker without waiting for a model, a settings change or a chat message. The usual shortcuts, model choices and per-surface switches still control translation. Rendering does not change any network bytes.

## Components and startup

* Translator identifies the text owner, preserves source bytes, resolves verified server encodings and legacy character slots, tracks revisions and requests translations. It keeps the original client timing, draw order, font selections, selection geometry and fallback calls.
* The linked [text engine](../third_party/samp-unicode-renderer/README.md) decides whether an existing D3DX font can cover the text, measures runs including trailing spaces, chooses glyphs, shapes bidirectional runs and draws through the supplied sprite. The renderer knows nothing about launchers, client discovery or server models.
* For custom interfaces, Translator verifies the actual ImGui layout, supplies coverage and registration callbacks and chooses the safe point for a refresh. The [atlas helpers](../third_party/samp-unicode-renderer/native/atlas.h) compute missing intervals, preserve a custom face and build a separate composite on demand. The existing compatibility adapter retains its host-specific ranges and optional Windows supplement. The application's own menu atlas is independent.
* The renderer uses [one immutable download](https://github.com/moreveal/samp-unicode/releases/tag/fonts-v1) for the Unicode outlines. The 56,718,992-byte archive goes in `%LOCALAPPDATA%\SAMPUnicode\fonts\fonts-v1.sur`. A valid local file makes no network request. Parallel plugins share the cache. An interrupted download resumes from verified blocks. A new copy must pass length and SHA-256 checks before it can replace the installed file. No font request contains user text.
* The game thread never waits for the archive. Without it, the normal font path and unrelated capabilities remain active. A previously unsupported character can still be unavailable until the worker succeeds. A successful activation requests a chat redraw and lets pending object slots rebind on a fresh observation. The worker records status in `unicode-fonts.log` under the normal Translator runtime directory. A failed transfer retries with a delay, capped at five minutes. See [format and memory limits](../third_party/samp-unicode-renderer/docs/FORMAT.md).

## Local build

Use the [normal toolchain and client matrix](BUILD.md). The published submodule pin contains the renderer source only. The local GTA samples are checked separately and built into the host. Preserve the game's own files. The offline preview needs a verified copy of the archive.

```powershell
$renderer = 'third_party/samp-unicode-renderer'
git submodule update --init --recursive
python -m pip install fonttools==4.66.1 numpy==2.4.1 zstandard==0.25.0 Pillow==12.1.1
python -B "$renderer/tools/prepare.py" "$OriginalGtaFonts" --stock-only
$env:RUSTFLAGS = '-C target-feature=+crt-static'
cargo run --locked --release --target i686-pc-windows-msvc --manifest-path "$renderer/Cargo.toml" --example prepare
$env:SAMP_CLIENTS = (Resolve-Path target/clients).Path
./build-preview.ps1 -PreviewOnly
```

The local folder must contain the audited DAT/TXD pair. To rebuild both resources from prepared source files, replace the two preparation commands with `python -B "$renderer/tools/prepare.py" "$OriginalGtaFonts" --cache "$FontSourceCache" --offline`. For the preview, the build script verifies `target/assets/fonts.bin` in the submodule or the shared AppData copy, then passes that path only to the fixture. The player session never uses a test override. The preview switch leaves `dist` unchanged.

To include the original TextDrawLab layer replay in the host tests, generate the following file before the build. Supply the TextDrawLab distribution and the lab-compatible game tree. This step reads scene data offline.

```powershell
python -B "$renderer/tests/game/layers.py" $Lab $Game target/preview/layers.bin
$env:SAMP_UNICODE_LAYERS = (Resolve-Path target/preview/layers.bin).Path
```

## Where substitution is allowed

| Draw owner | What the adapter preserves | Unicode handoff |
| --- | --- | --- |
| Global and player TextDraw | Verified live field, font, expanded text, active color, geometry, box, owner lifetime and original bytes | [GTA resolver](../crates/asi/src/display/gta.rs) supplies one complete UTF-8 field for the current draw. The stock font handles unrelated text. Styles 4 and 5 retain native sprite and model behavior. |
| GameText | CMessages and CHud own the active slot, timing, position, fade, alignment and cancellation | [HUD](../crates/asi/src/display/hud.rs) checks the source, epoch and clock. After a successful Unicode draw, animation continuation requires the same visible field and adjacent frames. |
| Classic menu | The client owns input, disabled rows, navigation, columns and layout | [Menu bridge](../crates/asi/src/settings/menu_bridge.rs) resolves headings, headers and row copies within the active menu draw. Text scales to the measured column budget. |
| Client font, chat and DXUT | Existing ownership checks, original history, batch, geometry, clip, draw order and shadow pass | [The existing font adapter](../crates/asi/native/display/chat.cpp) tries the live wide font first when it can represent a simple run. Joined, bidirectional and missing glyphs can use the cached faces. Color changes do not force a new shaping run. |
| Text on an object material | Unique object slot, source and style snapshot, exact texture size, alpha, color and alignment | [Material selection](../crates/asi/native/display/material_text.inl) can supply a readable source texture on the first bind. The worker's final answer replaces it only after successful creation. |

A server can send an atlas remapping such as SanLtd on a GTA surface and a Windows code page on a client surface. Preserve this distinction on input. A translated destination has no requirement to fit that atlas. For example, the R5 test decodes “Вокзал” and displays “车站” without sending either representation back to the server. No localizer or server name is used as a renderer selector. Uncertain input cannot be recovered by guessing a glyph mapping. Outgoing text must still meet the server's byte and length constraints.

The shared [text adapter](../crates/asi/native/display/unicode.inl) uses native CFont state and a client sprite. For a boxed replacement CFont consumes an ink-free string with the measured line count. This keeps the original box and draw order. Do not create a duplicate rectangle. The host rejects unsupported states such as slant, justification, negative scale and controller symbols for this path. It leaves unsupported fields to the original code. The text image cache is limited to 192 entries and 12 MiB of retained texture data. Device loss clears the corresponding resources. The material cache has a separate 8 MiB limit.

The material source and language evidence are published together with a revision. Translator can decode a trusted, round-tripping source while the worker is busy. ASCII, invalid input, a provisional page, an inactive setting or an ambiguous slot falls through. A pending sample never consumes the final answer slot. Reused objects are checked again on every bind. A failed replacement retains the previous readable image. These checks do not reinterpret a model preview as material text.

## What was measured

The current local checkpoint `8a48c9dd1b9f2539c649d35fc2525806ec7a93495fc1042d36364469dd796d26` uses public library commit `e5cf29a41da990108abab7e26ccb0ac1fed9e3ab`. Its PE32 ASI is 6,534,144 bytes, including one exact 120,218-byte stock sample, with a 7,262,208-byte image. Inspection found the expected SHA-256 pin, no embedded Unicode archive and no external renderer, compression or shaping DLL. The worker uses Windows WinHTTP.

The older `ae861c33` client build embedded 133,909,286 bytes of uncompressed fonts. Its local captures are separate from the current archive build. For the storage migration, the 32-bit Direct3D readbacks for `gpu-unicode.bmp` and `gpu-first-sign.bmp` matched the earlier known-good fixture files byte for byte. The original game data and workers continue to have their own lifetimes.

* The published `fonts-v1` resource has SHA-256 `c9f8f1015aff687795ba67caa41604c04f5a8d91cad6d0ce22c6cdca2a3a6669`. An anonymous clone without game files reproduced it using only pinned offline font inputs. The separate renderer checks cover cache recovery, the client-only build, all 172,638 audited scalars and the exact stock geometry oracle. See the [verification record](../third_party/samp-unicode-renderer/docs/VERIFICATION.md).
* The public server returned a valid byte range. The real 32-bit downloader installed one file in 90.46 seconds on this connection and verified the next offline open in 39 ms. Two concurrent processes sharing a separate directory with a damaged destination and a truncated partial recovered a single verified copy. No download is needed for a valid file.
* The packaged ASI was also loaded in a disposable non-game process. While the worker recovered an interrupted transfer, 157 original GTA text rasters remained identical, followed by mixed-script GTA text, client text and material output in the same process. Repeat with `./tests/check-unicode-cache.ps1` in an x86 Visual Studio developer shell. The default tests a local copy. Add `-Resume` to use a deliberately damaged destination under `target/preview` and request the last part from the public release.
* During an independent full census with 172,638 isolated scalars the 32-bit test process reached a sampled private memory maximum of 34,720 KiB and a peak working set of 44,004 KiB. That includes the test and its input, excludes the game and is separate from Direct3D memory.
* The build log records 65 worker tests and 381 x86 tests including the existing 371 checks, the 46 named regression checks, 62 fresh preview captures, the editor scenario and 100 frame samples. The optional hardware model test requires its own environment and was not enabled. The source and final sign textures were read back on the actual DX9 device before and after Reset.
* The independent Dear ImGui 1.92.3 fixture verified history, the selected face, icon source, language changes and restoration. An initial run supplied a generic chat extension in the room image slot. Both control and candidate rejected it. With the expected room and flow fixtures, both builds passed all five additional checks with three unrelated UI images mapped. The room and world capability masks were `0x1f` and `0xc`, and the flow mask was `0x11`. The client and UI images were mapped without initialization. No third-party plugin was modified or rebuilt.
* The four preview passes ran in control, candidate, candidate, control order. The final pair matched in 63 of 68 captures. Across 23,701,770 pixels, 1,783 differed in the changing draft preview or progress indicator in `compact-menu.bmp`, `download.bmp`, `languages.bmp`, `menu-draft.bmp` and `your-language.bmp`. Repeats of the unchanged control also varied in those five regions. The first pair matched exactly in `menu-draft.bmp`. No exclusion mask was applied. Control hash starts with `f0501276`. Local reports are in `target/preview/parity-lossless`.
* With 200 submissions per build, the control measured 9.499 ms median and 17.108 ms p95. The candidate measured 9.342 ms median and 9.837 ms p95. The second control pass was slower than the first. These times include Present and UI work and cannot establish a change in game frame rate.
* R5 was exercised over loopback. Other client images were checked offline. The live object test confirmed the decoded-source and translated binds, with part of the sign occluded in the picture. See the [limitations and exact hashes](../third_party/samp-unicode-renderer/docs/VERIFICATION.md). Stock graphics, unowned draws, menus of third-party plugins and independent ImGui atlases retain their original dependencies. No claim is made for every server, every user font, every text surface or every possible character sequence.

For rollback, close the game and restore the previous ASI. Other plugins can still use the shared font file. Removing it causes a fresh download the next time a compatible host needs it. Keep the original game font files installed. No settings conversion, second plugin or system font cleanup is required.
