<div align="center">

**English** · [Русский](README.ru.md)

# SAMP Translator 2.0

Talk to players on foreign-language servers without leaving the game.

![Version 2.0](https://img.shields.io/badge/Version%202.0-6853A6?style=for-the-badge) ![Offline](https://img.shields.io/badge/Offline-343B52?style=for-the-badge) ![Windows](https://img.shields.io/badge/Windows-243F64?style=for-the-badge) ![Rust](https://img.shields.io/badge/Rust-35333D?style=for-the-badge&logo=rust&logoColor=white)

[Getting started](#getting-started) · [Support the project](https://godonate.ru/s/moreveal)

<img src="docs/models.png" alt="SAMP Translator language settings and model selection" width="640">

</div>

## What it does

- Translates chat, dialogs, speech bubbles and 3D text in place, preserving supported color tags and layout.
- Shows the original while a translation is loading. Hover over a chat line to read the original again.
- Previews outgoing translations before sending, so you can edit the result or send your own text unchanged.
- Improves text display across encodings. Translation can be disabled independently.

Free to use, with no API keys, Python, MoonLoader, SAMPFUNCS or manually launched server. Models run on your PC after the initial download.

## Choose your translation mode

| Fast | Quality |
| :--- | :--- |
| Firefox Translations on CPU | MADLAD-400 3B on NVIDIA GPU |
| Lightweight, intended for most PCs | Optional model for better translation quality |
| RU → EN pack: ~31 MiB | ~3.55 GB download; allow 5 GB storage and 4 GiB VRAM |

Switch modes in the game. [Model details and benchmarks](docs/MODELS.md)

<img src="docs/draft.png" alt="Live outgoing translation preview in the SA-MP chat" width="520">

## Getting started

1. Close GTA and remove duplicate copies of the translator.
2. Copy `SAMPTranslator.asi` from the 2.0 release package into the directory used by your existing ASI loader.
3. Launch the game, press **Ctrl + Alt + T**, choose both languages and the server encoding, then enable translation.

Internet is needed for model downloads. The game, ASI loader and model weights are not bundled. See the [build guide](docs/BUILD.md) for the 2.0 build.

**Enter** sends the translated draft; **Alt + Enter** sends the original. The arrow beside a completed draft lets you edit it. [Full player guide](docs/USAGE.md)

## Compatibility

Targets **SA-MP 0.3.7 R1, R3-1, R5-1 and 0.3.DL-1**. All four have fixture checks; full in-game verification is still pending. Native text support varies by surface and server. Custom interfaces may need additional adapters; CEF support is planned.

[Validation status](docs/VALIDATION.md) · [Roadmap](TODO.md) · [Report an issue](https://github.com/moreveal/samp-translator/issues)

<sub>[Build & test](docs/BUILD.md) · [Benchmarks](bench/GPU.md) · [Third-party notices](THIRD-PARTY.txt)</sub>
