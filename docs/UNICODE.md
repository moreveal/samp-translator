# Unicode integration in SAMP Translator 2.5

The branch `feat/unicode-renderer` embeds [samp-unicode-renderer](../third_party/samp-unicode-renderer/README.md) in `SAMPTranslator.asi`. Keep the existing worker, encoding setting, shortcuts and per-surface switches. No additional ASI, font installation, on-screen layer, hotkey, font service or network protocol is required. The source library has no autonomous loader. See its [audit](../third_party/samp-unicode-renderer/docs/AUDIT.md) and [verification record](../third_party/samp-unicode-renderer/docs/VERIFICATION.md).

## Local build

Use the [normal toolchain and client matrix](BUILD.md). The submodule URL is relative to the Translator remote. The local renderer repository must be available until the pinned revision is published. With a sibling checkout, configure this clone only.

```powershell
$renderer = 'third_party/samp-unicode-renderer'
$localRenderer = (Resolve-Path ../samp-unicode-renderer).Path
git config submodule.third_party/samp-unicode-renderer.url "$localRenderer"
git -c protocol.file.allow=always submodule update --init -- $renderer
python -m pip install fonttools==4.66.1 numpy==2.4.1 Pillow==12.1.1
python -B "$renderer/tools/prepare.py" 'D:\Downloads\original-gta-fonts' --personal
$env:SAMP_CLIENTS = (Resolve-Path target/clients).Path
./build-preview.ps1 -PreviewOnly
```

The private build used the audited pair from that directory. The script verifies those inputs and the downloaded face files. Existing local caches can be reused with `--cache <folder>`. Build the pack in the **submodule** before invoking Cargo. A sibling library's target folder is separate. Omit `--personal` for the 178-face inventory. The additional face in the personal profile covers 9,761 more assigned graphics in the audited Unicode 18 data. The personal profile includes [Seal Sans under AGPL-3.0](../third_party/samp-unicode-renderer/assets/personal.json). Both profiles include data derived from the supplied local game assets. Keep these builds private pending a distribution review. `-PreviewOnly` runs the build and verification and leaves `dist` untouched. The personal profile also forces this behavior.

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
| Client font, chat and DXUT | Existing ownership checks, original history, batch, geometry, clip, draw order and shadow pass | [The existing font adapter](../crates/asi/native/display/chat.cpp) tries the live wide font first when it can represent a simple run. Joined, bidirectional and missing glyphs can use the bundled faces. Color changes do not force a new shaping run. |
| Text on an object material | Unique object slot, source and style snapshot, exact texture size, alpha, color and alignment | [Material selection](../crates/asi/native/display/material_text.inl) can supply a readable source texture on the first bind. The worker's final answer replaces it only after successful creation. |

A server can send an atlas remapping such as SanLtd on a GTA surface and a Windows code page on a client surface. Preserve this distinction on input. A translated destination has no requirement to fit that atlas. For example, the R5 test decodes “Вокзал” and displays “车站” without sending either representation back to the server. No localizer or server name is used as a renderer selector. Uncertain input cannot be recovered by guessing a glyph mapping. Outgoing text must still meet the server's byte and length constraints.

The shared [text adapter](../crates/asi/native/display/unicode.inl) uses native CFont state and a client sprite. For a boxed replacement CFont consumes an ink-free string with the measured line count. This keeps the original box and draw order. Do not create a duplicate rectangle. The host rejects unsupported states such as slant, justification, negative scale and controller symbols for this path. It leaves unsupported fields to the original code. The text image cache is limited to 192 entries and 12 MiB of retained texture data. Device loss clears the corresponding resources. The material cache has a separate 8 MiB limit.

The material source and language evidence are published together with a revision. The renderer can decode a trusted, round-tripping source while the worker is busy. ASCII, invalid input, a provisional page, an inactive setting or an ambiguous slot falls through. A pending sample never consumes the final answer slot. Reused objects are checked again on every bind. A failed replacement retains the previous readable image. These checks do not reinterpret a model preview as material text.

## What was measured

The local `ae861c33` preview is a 139,955,200-byte PE32 ASI. It contains the 133,909,286-byte personal pack once. The existing x64 worker still runs separately when used. There is no separate renderer DLL dependency. The large mapped image and runtime rasterization cost need further checks on low-memory 32-bit games with other mods.

* The build log records 65 worker tests and 381 x86 tests including the existing 371 checks, the 46 named regression checks, 62 fresh preview captures, the editor scenario and 100 frame samples. The optional hardware model test requires its own environment and was not enabled. The source and final sign textures were read back on the actual DX9 device before and after Reset.
* The independent Dear ImGui 1.92.3 fixture verified history, the selected face, icon source, language changes and restoration. An initial run supplied a generic chat extension in the room image slot. Both control and candidate rejected it. With the expected room and flow fixtures, both builds passed all five additional checks with three unrelated UI images mapped. The room and world capability masks were `0x1f` and `0xc`, and the flow mask was `0x11`. The client and UI images were mapped without initialization. No third-party plugin was modified or rebuilt.
* In an additional control, candidate, candidate, control preview sequence, 65 of 68 final pairs had identical RGB pixels. Across 23,701,770 pixels, 528 differed in the animated draft progress area of `compact-menu.bmp`, `download.bmp` and `languages.bmp`. Independent repeats of the control varied in the same area. No exclusion mask was applied. The ASI control hash starts with `f0501276`. The comparison and both repeat reports are local under `target/preview/parity-material`.
* With 200 submissions per build, the control measured 9.863 ms median and 13.042 ms p95. The candidate measured 10.535 ms median and 13.444 ms p95. The preview includes Present and other UI work. It is not a game FPS benchmark.
* R5 was exercised over loopback. Other client images were checked offline. The live object test confirmed the decoded-source and translated binds, with part of the sign occluded in the picture. See the [limitations and exact hashes](../third_party/samp-unicode-renderer/docs/VERIFICATION.md). Stock graphics, unowned draws, menus of third-party plugins and independent ImGui atlases retain their original dependencies. No claim is made for every server, every user font, every text surface or every possible character sequence.

For rollback, close the game and restore the previous ASI. Keep the original game font files installed. No settings conversion, second plugin or system font cleanup is required.
