# Build and test beta 10

Use Windows x64, PowerShell 7, Rust stable MSVC, Visual Studio with x86 and x64 C++ tools, a Windows SDK, curl.exe, tar.exe and DirectX 9 with d3dx9_25.dll.

## Client matrix

Supply your own legally obtained client libraries under target/clients. Each subdirectory must contain samp.dll. The repository and release archives exclude these libraries.

| Directory | Client | Fixture checks |
| --- | --- | --- |
| R1 | 0.3.7 R1 | 18 signatures, 11 callback sites |
| R3 | 0.3.7 R3-1 | 18 signatures, 11 callback sites |
| R5 | 0.3.7 R5-1 | 18 signatures, 11 callback sites |
| DL | 0.3.DL-1 | 18 signatures, 11 callback sites |

[Profiles](../crates/asi/src/profiles.rs) pin SHA-256 digests and client layouts based on [SAMP-API multiver](https://github.com/BlastHackNet/SAMP-API/tree/multiver). The R5-1 CFonts OnLostDevice signature agrees with the other clients at RVA 0x6B180, differing from the SDK entry.

The x86 build checks hashes, PE sections, data addresses and function signatures. Missing files, unknown hashes and ambiguous matches fail the build. A negative test substituted R3 for R1. At runtime an unknown client leaves the ASI inactive.

## PowerShell

    rustup target add i686-pc-windows-msvc x86_64-pc-windows-msvc
    $env:SAMP_CLIENTS = (Resolve-Path target/clients).Path
    ./build-preview.ps1

The first build downloads dependencies, verified CTranslate2 archives and Firefox test models. Tests load inert client images, simulate occupied callbacks and run a hidden Direct3D 9 fixture with --check. Set SAMP_GPU_TEST to an absolute path to a separate, existing test directory to run the hardware test. This can download about 3.55 GB and requires a compatible NVIDIA GPU. Without the variable the hardware test returns early.

The versioned player archive in dist contains SAMPTranslator.asi, PREVIEW.md and THIRD-PARTY.txt. The preview archive adds a test executable. The fixture writes BMP captures under dist/SAMPTranslator.

## Release gate

Run the [regression checklist](REGRESSION.md) on every client using a private local server. Record cold and warm starts, resolution, Unicode and IME, F7, dialogs, tables, bubbles, 3D labels, single delivery, scrolling, device reset, Alt+Tab, model switches, network loss, reconnect, shutdown and frame times. Repeat with another plugin moving the chat and handling right clicks. Fixture checks alone do not establish client support.
