# Build and test SAMP Translator 2.5

See the [source map](ARCHITECTURE.md) for the plugin and worker entry points.

Use Windows x64, PowerShell 7, Rust stable MSVC, Visual Studio with x86 and x64 C++ tools, a Windows SDK, curl.exe, tar.exe and DirectX 9 with d3dx9_25.dll.

## Source checkout

    git clone https://github.com/moreveal/samp-translator.git
    cd samp-translator
    git submodule update --init --depth 1 third_party/imgui

On the Unicode development branch, [initialize the renderer and prepare the local GTA samples and shared fonts](UNICODE.md#local-build) before running Cargo. Repeat the submodule updates after changing either pin. GitHub source archives omit submodule contents. Player installations need no Git checkout.

The [Dear ImGui](https://github.com/ocornut/imgui/tree/cb16be3a3fc1f9cd146ae24d52b615f8a05fa93d) submodule pins v1.90.9. Its core and DirectX 9 backend match the previously bundled sources. Keep the pin and MIT notice in THIRD-PARTY.txt in sync when upgrading. Run the DX9 fixture after changing the pin. The [rustext mapping](../crates/samp-text/src/glyphs/rustext/rows.rs) stays in the text crate because it adapts upstream C++ data to Rust. Only this table is marked as vendored.

## Client matrix

Supply your own legally obtained client libraries under target/clients. Each subdirectory must contain samp.dll. The repository and release archives exclude these libraries. See [client fixture sources and R2/R4 validation](CLIENTS.md) for provenance, installer checksums and extraction steps.

| Directory | Client | Fixture checks |
| --- | --- | --- |
| R1 | 0.3.7 R1 | 20 signatures, 13 callback sites |
| R2 | 0.3.7 R2 | 20 signatures, 13 callback sites |
| R3 | 0.3.7 R3-1 | 20 signatures, 13 callback sites |
| R4 | 0.3.7 R4 | 20 signatures, 13 callback sites |
| R5 | 0.3.7 R5-1 | 20 signatures, 13 callback sites |
| DL | 0.3.DL-1 | 20 signatures, 13 callback sites |

Every client in this matrix must pass the same `client_layout` test. It checks all native feature flags on a clean image, the dialog renderer, outgoing RPC, TextDraws and key expansion, classic menus and the GameText source. The build checks code and data sections for the configured addresses. Keep layout differences in the profile and verify the required instructions before activating each adapter. A failed check on a modified client must leave independent adapters usable.

[Profiles](../crates/asi/src/game/profiles.rs) pin SHA-256 digests and client layouts based on [SAMP-API multiver](https://github.com/BlastHackNet/SAMP-API/tree/multiver). The R5-1 CFonts OnLostDevice signature agrees with the other clients at RVA 0x6B180, differing from the SDK entry.

The x86 build checks hashes, PE sections, data addresses and function signatures. Missing files, unknown hashes and ambiguous matches fail the build. A negative test substituted R3 for R1. Only development fixtures are pinned. At runtime the translator reads the installed PE layout and uses the entry point to order candidates. Shared method signatures and writable data locations determine the compatible layout. A missing optional method disables its own path. Missing core interfaces, ambiguous layouts and malformed section bounds keep the ASI inactive. The file hash and server name are not runtime selection criteria. A match does not establish in-game compatibility.

## PowerShell

    rustup target add i686-pc-windows-msvc x86_64-pc-windows-msvc
    $env:SAMP_CLIENTS = (Resolve-Path target/clients).Path
    ./build-preview.ps1 -PreviewOnly

`-PreviewOnly` keeps the ASI and verification files in `target/preview`. The offline fixture verifies the external Unicode archive before the first draw. Keep the private GTA samples out of the public font release.

The first build downloads dependencies, verified CTranslate2 archives and Firefox test models. Tests load inert client images, simulate occupied callbacks and run a hidden Direct3D 9 fixture with --check. Set SAMP_GPU_TEST to an absolute path to a separate, existing test directory to run the hardware test. This can download about 3.55 GB and requires a compatible NVIDIA GPU. Without the variable the hardware test returns early.

For additional adapter checks, set absolute paths before running the build. Each variable is optional. Leave it unset to skip that image.

| Variable | Local file |
| --- | --- |
| SAMP_TEST_ROOM | An x86 room plugin with chat, editor, bubbles and labels. A disposable process attaches callbacks without initializing the plugin. |
| SAMP_TEST_FLOW | An x86 plugin with a standard ImGui draw list, settings panel and texture-managed font atlas. This uses the same isolated attachment check. |
| SAMP_TEST_IMGUI_PEERS | Optional semicolon-separated absolute paths to unrelated UI images. The disposable attachment tests map them before either main image. |
| SAMP_TEST_ROOM_MAPPED | A previous room image in virtual address order with PE headers and sections at their RVAs. Used only for layout checks. |
| SAMP_TEST_MATERIAL_CLIENT | An additional supported client DLL for object material discovery. |

For a distribution build without `-PreviewOnly`, after validation `dist/` contains the current loose `SAMPTranslator.asi` and `SAMPTranslator.zip`. The archive contains the same ASI, INSTALL.md and THIRD-PARTY.txt. Rebuilds reuse these names. Keep the fixture executable, preview archive and SHA-256 files in `target/preview/`. The fixture writes captures and local runtime data to `target/preview/SAMPTranslator/`.

If the hidden DX9 device cannot start, check `target/preview/SAMPTranslator/status.txt` for the HRESULT. A fullscreen application can hold the adapter. Retry once it is available. The build does not close other applications or replace the published package after a failed fixture.

The hidden DX9 check times 100 chat and menu frames after the screenshot checks. `frame-times-us.txt` lists elapsed microseconds in submission order. `frame-times.txt` reports median, p95 and maximum. The interval includes Present and excludes screenshot readback, file writes and font preflight. Compare runs at the same resolution on the same adapter. Game frame times require a separate client run.

The DX9 fixture selects ZH while using an English-to-Russian translation route. It saves the choice to `test-zh-settings.txt` and starts a fresh process to check that the menu restores it. The menu loads only the Chinese characters used by the interface. A Chinese translation route still loads the full atlas. The fixture also simulates unavailable Chinese fonts and checks that the English interface remains readable with the ZH preference selected. Use Windows with the standard Simplified Chinese fonts installed to run all three checks. Inspect the `menu-zh-*.bmp` captures for each state.

For the optional texture-managed [chat check](IMGUI-CHAT.md), run
`./tests/check-imgui-dynamic.ps1 -ImGui <checkout>` in an x86 Visual Studio developer PowerShell.
Supply a separate Dear ImGui checkout containing `imgui.cpp` and its siblings.
The fixture was checked against upstream v1.92.3 with Arial Bold, Segoe UI Symbol,
Malgun Gothic Bold and Microsoft YaHei Bold installed. It exercises the same
history fixture as the bundled renderer, followed by selected font, icon and
language changes on an actual texture-managed atlas. Output stays under
`target/imgui-dynamic/`. No game or network access is required.

## Release gate

Run the [regression checklist](REGRESSION.md) on every client using a private local server. Record cold and warm starts, resolution, Unicode and IME, F7, dialogs, tables, bubbles, 3D labels, single delivery, scrolling, device reset, Alt+Tab, model switches, network loss, reconnect, shutdown and frame times. Repeat with another plugin moving the chat and handling right clicks. Fixture checks alone do not establish client support.
