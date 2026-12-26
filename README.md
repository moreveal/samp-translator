<div align="center">

**English** · [Русский](README.ru.md)

# SAMP Translator 2.0

Translate chat and dialogs in place. Preview messages before sending.<br>Download a model once, then translate offline without an API key.

<a href="https://github.com/moreveal/samp-translator/releases/download/v2.0.0/SAMPTranslator.zip"><img src="https://img.shields.io/badge/Download%202.0-7448D8?style=for-the-badge&amp;logo=github&amp;logoColor=white" alt="Download 2.0"></a>&nbsp; <a href="#getting-started"><img src="https://img.shields.io/badge/Quick%20start-34314B?style=for-the-badge&amp;logo=readthedocs&amp;logoColor=white" alt="Quick start"></a>&nbsp; <a href="https://godonate.ru/s/moreveal"><img src="https://img.shields.io/badge/Support-A63869?style=for-the-badge&amp;logo=githubsponsors&amp;logoColor=white" alt="Support"></a>

Open settings &nbsp; <kbd>Ctrl</kbd> + <kbd>Alt</kbd> + <kbd>T</kbd> &nbsp; · &nbsp; Close settings &nbsp; <kbd>Esc</kbd>

<img src="docs/chat.webp" alt="Live chat translation and the original message on hover" width="960">

</div>

## What it does

- Translates chat, dialogs, speech bubbles and 3D text in place, preserving supported color tags and layout.
- Shows the original while a translation is loading. Hover over a chat line to read the original again.
- Previews outgoing translations before sending, so you can edit the result or send your own text unchanged.
- Improves text display across encodings. Translation can be disabled independently.

Fast and Quality run locally without API keys, Python, MoonLoader or SAMPFUNCS. Online is optional and may cost money.

## Choose your translation mode

| Fast | Quality |
| :--- | :--- |
| Firefox Translations on CPU | MADLAD-400 3B on NVIDIA GPU |
| Lightweight, intended for most PCs | Optional model for better translation quality |
| RU → EN pack: ~31 MiB | ~3.55 GB download; allow 5 GB storage and 4 GiB VRAM |

If the NVIDIA download fails, open **Trouble installing automatically?** in **Translation mode**. Copy the PowerShell command, close the game and run it in PowerShell. Restart the game and choose **NVIDIA GPU**.

**Online · API** uses a provider or your own compatible server without downloading a model. Choose a service and enter its key and model ID as needed. Set incoming and outgoing defaults in **Translation mode**. Use the gear beside each switch to choose a translator and local fallback for that item. The eye icon in the header controls original text on hover. Selected external services receive the text and may bill you. [Setup and local test coverage](docs/ONLINE.md).

Switch modes in the game. [Model details and benchmarks](docs/MODELS.md)

## Getting started

1. Close GTA and remove duplicate copies of the translator.
2. Copy `SAMPTranslator.asi` from the 2.0 release package into the directory used by your existing ASI loader.
3. Launch the game, press **Ctrl + Alt + T**, choose both languages and the server encoding, then enable translation.

Internet is needed for model downloads and remote services. The game, ASI loader and model weights are not bundled. See the [build guide](docs/BUILD.md) for the 2.0 build.

**Enter** sends the translated draft; **Alt + Enter** sends the original. The arrow beside a completed draft lets you edit it. [Full player guide](docs/USAGE.md)

## Compatibility

Targets **SA-MP 0.3.7 R1, R3-1, R5-1 and 0.3.DL-1**. All four have fixture checks; full in-game verification is still pending. Native text support varies by surface and server. CEF translation is experimental. The in-process adapter has fixture checks with CEF 140 and 150. External browser hosts require a compatible adapter. Compatibility varies between custom launchers, and full in-game verification is pending. See [CEF compatibility](docs/cef.md).

[Validation status](docs/VALIDATION.md) · [Report an issue](https://github.com/moreveal/samp-translator/issues)

<sub>[Build & test](docs/BUILD.md) · [Benchmarks](bench/GPU.md) · [Third-party notices](THIRD-PARTY.txt)</sub>
