# SAMP Translator 2.0

Translate SA-MP chat, dialog text, speech bubbles and 3D labels locally on Windows. The original stays visible while the translation runs.


## Install

1. Close GTA. Make sure only one copy of the translator loads at startup.
2. Copy **SAMPTranslator.asi** to the folder your ASI loader uses, usually beside gta_sa.exe or in scripts. Install just one copy.
3. Launch SA-MP and press **Ctrl + Alt + T**. Turn on **Enable translation**. You can also use `/translate` when the command is available.
4. Choose the server language and your language. Open the server encoding list to compare the same chat message in each encoding. Many Russian servers use Windows-1251. Changes apply immediately.

To use an API without a model download, select **Translation mode → Add service** before enabling translation. Save the service and model in the connection hub, then select that connection for incoming or outgoing text. Use the gear beside a translation switch to override its default or change local fallback for that item. New profiles start with fallback enabled. Selected services receive text you request for translation and may charge for translations and connection tests. The refresh icon checks the network without sending player text. Choose **On this PC** for local translation.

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
- With outgoing translation enabled, an installed local model previews your text as you type. If you use an online service, **Enter** requests the final translation and sends it. It may differ from the preview. **Alt + Enter** sends exactly what you typed. Slash commands pass through unchanged.
- Click the up arrow to request the final translation for editing. Press **Enter** to send your edits without translating them again. Both actions work without a local preview.
- Enable dialog replies separately. Password fields are excluded. Use Enter if another plugin handles the confirmation button.
- Server limits still apply. Confirm each part of a long outgoing message separately. The mod avoids replacing unsupported characters with question marks.


## Compatibility and support

The build checks SA-MP 0.3.7 R1, R3-1, R5-1 and 0.3.DL-1 client libraries. **Full in-game verification is pending.** An earlier development build rendered translated lines on R3-1. Retest hover, third-party context menus and the cursor after Alt+Tab in the current build. A custom renderer that bypasses the client's fonts may require a separate integration. Unicode coverage varies by surface. On R3-1, the On-screen text switch covers ordinary TextDraws, timed GameText and classic menu text. A player confirmed ordinary TextDraws on an earlier build. GameText and classic menus still need in-game checks. Unsupported glyphs keep the original text. Some highlights may be missing or misplaced. Quality mode can show a whole translated sentence in the native base color.

Look in `SAMPTranslator` beside the game for models, runtime files, `startup.log` and GPU diagnostics. A read-only installation falls back to `%LOCALAPPDATA%/SAMPTranslator`. Player preferences and server profiles live under `%LOCALAPPDATA%/SAMPTranslator/v1`. The startup log records client and rendering events without chat contents.
