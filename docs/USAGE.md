# SAMP Translator 2.0 · player guide

Translate SA-MP chat, dialog text, speech bubbles and 3D labels locally on Windows. The original stays visible while the translation runs.

[Support the project](https://godonate.ru/s/moreveal)

![Language settings and translation models](models.png)

## Install

1. Close GTA. Make sure only one copy of the translator loads at startup.
2. Copy **SAMPTranslator.asi** to the folder your ASI loader uses, usually beside gta_sa.exe or in scripts. Install just one copy.
3. Launch SA-MP and press **Ctrl + Alt + T**. Turn on **Enable translation**. You can also use `/translate` when the command is available.
4. Choose the server language and your language. Open the server encoding list to compare the same chat message in each encoding. Many Russian servers use Windows-1251. Changes apply immediately.

To use an API without a model download, select **Translation mode → Add service** before enabling translation. Save the service and model in the connection hub, then select that connection for incoming or outgoing text. Use the gear beside a translation switch to override its default or change local fallback for that item. New profiles start with fallback enabled. Selected services receive text and may charge you for drafts, messages and test translations. The refresh icon checks the network without sending player text. Choose **On this PC** for local translation.

The first download requires internet access. Installed models run locally without API keys, Python, MoonLoader, SAMPFUNCS or a server you need to start. The mod does not update itself. The archive excludes the game, ASI loader and model weights.

## Choose a model

| Mode | Recommended use | Download |
| --- | --- | --- |
| **CPU translation** | Default for most PCs. Firefox Translations runs on the CPU. | About 31 MiB for Russian to English. Outgoing translation can require an additional language pack. |
| **NVIDIA GPU** | MADLAD-400 3B on a compatible NVIDIA GPU. | About 3.55 GB including runtime libraries. Allow 5 GB of free disk space and at least 4 GiB of VRAM. |

Open **Translation mode**. The NVIDIA card checks the driver and GPU before offering the download. You can close settings while it runs, pause it or switch back to the CPU. The mod leaves your driver and system CUDA installation alone.

If the download fails, open **Trouble installing automatically?** and click **Copy PowerShell command**. Close the game, paste the command into PowerShell and press Enter. It uses curl.exe to download the seven files into the model folder and checks each SHA-256 digest. Restart the game and choose **NVIDIA GPU** to finish setup. Manual downloads cannot fix an unsupported GPU or driver.

In a small Russian-to-English test, one reviewer accepted 51 of 60 MADLAD translations and 46 of 60 Firefox translations. These figures apply only to that sample. The menu shows a dash until the first local timing is available.

## In game

- Use the eye icon in the header to control whether hovering over a line shows its original text. The translator leaves chat history intact.
- Enable outgoing chat translation to preview a translation below the input. **Enter** sends the translation. **Alt + Enter** sends exactly what you typed. Slash commands pass through unchanged.
- Click the up arrow to edit a completed translation in the input. Press Enter to send your edits without translating them again.
- Enable dialog replies separately. Password fields are excluded. Use Enter if another plugin handles the confirmation button.
- Server limits still apply. Confirm each part of a long outgoing message separately. The mod avoids replacing unsupported characters with question marks.

![Editing a translated chat message](draft.png)

## Compatibility and support

The build checks SA-MP 0.3.7 R1, R3-1, R5-1 and 0.3.DL-1 client libraries. **Full in-game verification is pending.** An earlier development build rendered translated lines on R3-1. Retest hover, third-party context menus and the cursor after Alt+Tab in the current build. A custom renderer that bypasses the client's fonts may require a separate integration. Unicode coverage varies by surface. On R3-1, ordinary global and player TextDraws (fonts 0–3) can use translated text with fixed or proportional spacing and live key bindings. Use **On-screen text** to switch TextDraw text, timed GameText and classic menu fields together. This switch starts enabled for existing profiles. GameText and TextDraw retain the original when a line is too wide. The game controls menu scaling. These three paths keep the original for unsupported output glyphs. Sprites and model previews are untouched. The owner confirmed ordinary TextDraws. [In-game checks](R3-SESSION.md#native-displays-and-reconnect) for GameText and classic menus are pending.

## Models and settings

Press **Win + R** and open `%LOCALAPPDATA%\SAMPTranslator`. All game installations under your Windows account share these files.

| Location | Contents |
| --- | --- |
| `models\` | CPU language packs and optional GPU packages |
| `v1\player` | Your language, menu language, translation and display preferences |
| `v1\model` | Your model choice |
| `v1\servers\45.66.166.172_7777\settings` | Server language and encoding for `45.66.166.172:7777`. Each address and port gets its own folder. |

You can replace the game build without copying these files. On first use, the mod imports shared preferences from the old installation when available. Choose the server language and encoding once for each new address. If the client cannot supply an address, its server settings last for the current session.

When you request a language pair or GPU package, the mod can reuse verified files from the current game’s old model folder. It leaves the old files in place. If shared model storage is unavailable, the mod uses the local model folder.

## Diagnostics

Look in `SAMPTranslator` beside the game for runtime files, `startup.log` and GPU diagnostics. A read-only installation falls back to `%LOCALAPPDATA%\SAMPTranslator`. The startup log records client and rendering events without chat contents.

## Development

[Build and test](BUILD.md) · [Models](MODELS.md) · [GPU benchmarks](../bench/GPU.md) · [Regression checklist](REGRESSION.md) · [Third-party notices](../THIRD-PARTY.txt)

The ASI combines Rust, a narrow x86 client adapter and a Direct3D 9 ImGui interface.
