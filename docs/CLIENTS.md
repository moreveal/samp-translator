# Client fixture sources and compatibility

## Fixture provenance

Client libraries are local test inputs under `target/clients/<profile>/samp.dll`. They are excluded from Git and player packages. Installer hashes identify test inputs; runtime discovery uses the interfaces and layout invariants described in [BUILD.md](BUILD.md).

The original fixture collection used these sources:

| Profile | Source |
| --- | --- |
| R1 | `sa-mp-0.3.7-install.exe` from the local downloads directory |
| R3 | `samp.dll` copied from the existing local PepeLand RP Game installation |
| R5 | [ksenonadv/sa-mp-files installer archive](https://github.com/ksenonadv/sa-mp-files/blob/master/archives/sa-mp-0.3.7-R5-1-install.exe) |
| DL | `sa-mp-0.3.DL-R1-install.exe` from the local downloads directory |

R2 and R4 were downloaded from the [Struptos mirror](https://github.com/Struptos/sa-mp-archive). Their Git blob identities match the files in the original ksenonadv archive. R2 also matches the existing local installer byte for byte.

| Profile | Installer | Bytes | Installer SHA-256 |
| --- | --- | ---: | --- |
| R2 | [sa-mp-0.3.7-R2-install.exe](https://github.com/ksenonadv/sa-mp-files/blob/master/archives/sa-mp-0.3.7-R2-install.exe) | 16290668 | `8f37cc4e7b4e1201c52b981e4ddf70d30937e5ad1f699ec6fc43ed006fe9fd58` |
| R4 | [sa-mp-0.3.7-R4-install.exe](https://github.com/ksenonadv/sa-mp-files/blob/master/archives/sa-mp-0.3.7-R4-install.exe) | 15532062 | `fd62cc3328adf177202ff283bcb3c40ab78ca06c5b4f3d8df129c5eff7185455` |

Save installers under `target/client-r2-r4/`, check their hashes with `Get-FileHash`, and extract only the DLL with 7-Zip. Do not execute the installers or replace an installed client for these tests:

```powershell
& 'C:/Program Files/7-Zip/7z.exe' e target/client-r2-r4/sa-mp-0.3.7-R2-install.exe samp.dll -otarget/clients/R2 -y
& 'C:/Program Files/7-Zip/7z.exe' e target/client-r2-r4/sa-mp-0.3.7-R4-install.exe samp.dll -otarget/clients/R4 -y
```

The extracted DLL hashes are pinned in [profiles.rs](../crates/asi/src/game/profiles.rs):

| Profile | DLL SHA-256 |
| --- | --- |
| R2 | `de07a850590a43d83a40f9251741c07d3d0d74a217d5a09cb498a32982e8315b` |
| R4 | `15db80c5c9e02e011f16509d081d1ce7c8526238200814ebc16ba1f4f9ff12ab` |

## R2 and R4 adapter decision

At development checkpoint `55af7a8`, both DLLs failed the existing interface discovery test. All 20 method anchors were uniquely located using the signatures shared by R1, R3-1, R5-1 and DL. Separate profiles retain the same adapters and add no dependencies, downloads during play, renderer or hosted service.

| Invariant | R2 | R4 |
| --- | ---: | ---: |
| CNetGame global RVA | `0x21a100` | `0x26ea0c` |
| RakClient pointer offset | 24 | 44 |
| Host address offset | 28 | 48 |
| Port offset | 545 | 565 |
| Classic menu field bytes, including terminator | 32 | 33 |

The native dialog send verifies the RakClient owner independently of the RPC method signature. Native connect instructions establish the host and port offsets. R2 has separated basic blocks at RVAs `0x230e41` and `0x230e5a`; R4 uses `0x8952` and `0x8959`. The fixture checks these instructions against the profile fields. Reusing R1's network layout for R2 would read the wrong owner and server address. Reusing R3's menu stride for R4 would address the wrong fields.

Acceptance requires all six pinned images to pass build-time section and signature uniqueness checks, `interfaces::tests::client_capabilities` and `native::tests::client_layout`. The latter checks all 13 callback sites, DXUT dialogs, outgoing RPC, TextDraws and key expansion, classic menu ownership and rollback, GameText, object material construction, texture binding and device loss. It also checks occupied callback fallbacks. Capability tests damage optional methods and core methods independently, change the entry point, duplicate or remove the RPC match, and truncate the file.

Fixture results use DLLs mapped without initialization. No client entry point, game session or public server is used. Full in-game compatibility remains pending on R2 and R4. Run the [private client checklist](REGRESSION.md) for both before claiming game support, including translation on/off, another chat renderer, reconnect and device reset. Revisit these profiles when a different image fails an essential layout check or an actual client run exposes an ABI difference. Preserve the existing per-capability fallback on missing or ambiguous interfaces.

## Verified fixture result

On 2026-12-28, `build-preview.ps1` completed for ASI checkpoint `507cf2e6a012d051`. All six DLLs passed signature uniqueness, native layouts and capability degradation checks. The x86 ASI suite passed 188 tests; the text suites passed 29 unit tests and six integration tests. Worker tests and the 38-case release regression gate passed. The hidden DX9 fixture verified 45 fresh captures, editor completion, settings restart, device reset and 100 frame samples, with no remaining preview worker. These are fixture results; no R2 or R4 game session was run.

The verified stable files in `dist/` have these SHA-256 values:

| File | SHA-256 |
| --- | --- |
| SAMPTranslator.asi | `507cf2e6a012d051e8f3449c5a1d1cd998d69610214026d4de214469d0006f43` |
| SAMPTranslator.zip | `b88b3981c3201fed80d493e5d231c27651fd32856311769388bbb7e9a62543ac` |

## Reproduce

With all six DLLs present, run `build-preview.ps1` as described in [BUILD.md](BUILD.md). The build runs the Rust regressions and hidden DX9 fixture before replacing the stable player files in `dist/`. Keep local baseline failures, download metadata and static inspection output under `target/client-r2-r4/`; the build's regression and DX9 results are under `target/preview/`.
