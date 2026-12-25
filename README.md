# SAMP Translator 2.0 · beta 11

Translate SA-MP chat, dialog text, speech bubbles and 3D labels locally on Windows. The original stays visible while the translation runs.

![Language settings and translation models](docs/models.png)

## Install

1. Close GTA. Make sure only one copy of the translator loads at startup.
2. Copy **SAMPTranslator.asi** to the folder your ASI loader uses, usually beside gta_sa.exe or in scripts. Install just one copy.
3. Launch SA-MP and press **Ctrl + Alt + T**. You can also use `/translate` when the command is available.
4. Choose the server language and your language. Open the server encoding list to compare the same chat message in each encoding. Many Russian servers use Windows-1251. Changes apply immediately.

The first download requires internet access. Installed models run locally without API keys, Python, MoonLoader, SAMPFUNCS or a server you need to start. The mod does not update itself. The archive excludes the game, ASI loader and model weights.

## Choose a model

| Mode | Recommended use | Download |
| --- | --- | --- |
| **Fast** | Default for most PCs. Firefox Translations runs on the CPU. | About 31 MiB for Russian to English. Outgoing translation can require an additional language pack. |
| **Quality** | MADLAD-400 3B on a compatible NVIDIA GPU. | About 3.55 GB including runtime libraries. Allow 5 GB of free disk space and at least 4 GiB of VRAM. |

Open **Translation mode** and click the **Quality** card. You can close settings while the download runs. Select **Fast** to switch back. The mod leaves your driver and system CUDA installation alone.

In a small Russian-to-English test, one reviewer accepted 51 of 60 MADLAD translations and 46 of 60 Firefox translations. These figures apply only to that sample. The initial speed estimate comes from an RTX 5070.

## In game

- Hover over a line with the SA-MP cursor to see its original text. The translator leaves chat history intact.
- Enable outgoing chat translation to preview a translation below the input. **Enter** sends the translation. **Alt + Enter** sends exactly what you typed. Slash commands pass through unchanged.
- Click the up arrow to edit a completed translation in the input. Press Enter to send your edits without translating them again.
- Enable dialog replies separately. Password fields are excluded. Use Enter if another plugin handles the confirmation button.
- Server limits still apply. Confirm each part of a long outgoing message separately. The mod avoids replacing unsupported characters with question marks.

![Editing a translated chat message](docs/draft.png)

## Compatibility and support

The build checks SA-MP 0.3.7 R1, R3-1, R5-1 and 0.3.DL-1 client libraries. **Full in-game verification is pending.** Beta 8 rendered translated lines on R3-1. Retest hover, third-party context menus and the cursor after Alt+Tab in beta 11. A custom renderer that bypasses the client's fonts may require a separate integration. Unicode coverage varies by surface. TextDraw translation is unavailable.

All game installations for the same Windows account share CPU models and optional GPU packages in `%LOCALAPPDATA%/SAMPTranslator/models`. When a language pair or GPU package is requested, verified files from the current game’s old model folder can be imported without downloading them again. Existing game folders are left intact. If shared storage is unavailable, the mod uses the local model folder.

Look in `SAMPTranslator` beside the game for runtime files, `startup.log` and GPU diagnostics. A read-only installation falls back to `%LOCALAPPDATA%/SAMPTranslator`. Player preferences and server profiles live under `%LOCALAPPDATA%/SAMPTranslator/v1`. The startup log records client and rendering events without chat contents.

## Development

[Build and test](docs/BUILD.md) · [Models](docs/MODELS.md) · [GPU benchmarks](bench/GPU.md) · [Regression checklist](docs/REGRESSION.md) · [Third-party notices](THIRD-PARTY.txt)

The ASI combines Rust, a narrow x86 client adapter and a Direct3D 9 ImGui interface.
