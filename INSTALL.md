<div align="center">

**English** · [Русский](INSTALL.ru.md) · [简体中文](INSTALL.zh-CN.md)

</div>

# SAMP Translator 2.5

Translate SA-MP chat, dialog text, speech bubbles and 3D labels locally on Windows. The original stays visible while the translation runs.

The plugin downloads the [SAMP Unicode font archive](https://github.com/moreveal/samp-unicode/releases/tag/fonts-v1) once in the background. The shared file uses 54.09 MiB in `%LOCALAPPDATA%\SAMPUnicode\fonts\`. Chat keeps working during the download. No extra ASI or font installation is needed.

On compatible replacement chats, **On-screen text** also translates settings labels, list options and task rows. If chat limits the character set, the translator requests extra letters from your chosen font. Only the built-in font can also borrow missing letters from Windows. In-game verification is pending.

For server-created signs, open **Ctrl + Alt + T** and enable **Object text**. This experimental option is off by default. Choose a provider with its gear. The original stays visible if the translation cannot fit or the font or Windows code page cannot display it. Text embedded in images stays unchanged.


## Install

1. Close GTA. Make sure only one copy of the translator loads at startup.
2. Place `SAMPTranslator.asi` next to `gta_sa.exe`.
3. Launch SA-MP and press **Ctrl + Alt + T**. Turn on the main switch at the top of the menu. You can also use `/translate` when the command is available.
4. Choose your language. On new servers, leave **Server language** on **Automatic** to start with the first clear server message, player chat line, dialog prompt or other server text. Detection runs locally even when translation is paused. The first choice is temporary until more text confirms it. The plugin detects the server encoding locally from incoming chat. It saves a stable result for each address and port. After reconnecting, it checks only that encoding unless several messages look garbled. ASCII alone cannot identify the encoding.

To use an API without a model download, select **Connections → Add service** before enabling translation. Save the service and model in the connection hub, then select that connection for incoming or outgoing text. Use the gear beside a translation switch to override its default or change local fallback for that item. New profiles start with fallback enabled. Selected services receive text you request for translation and may charge for translations and connection tests. The refresh icon checks the network without sending player text. Choose **On this PC** for local translation.

The first download requires internet access. Installed models run locally without API keys, Python, MoonLoader, SAMPFUNCS or a server you need to start. The mod does not update itself. The archive excludes the game, ASI loader and translation model weights. The fastText language identification model is included.

## Offline translation

Choose **On this PC** to use Firefox Translations. The Russian-to-English pack uses about 31 MiB of disk space. Reply translation can require a second pack. Directions between two other languages use English as an intermediate step.

## In game

- Use the eye icon in the header to control whether hovering over a line shows its original text. The translator leaves chat history intact.
- With outgoing translation enabled, an installed local model previews your text as you type. If you use an online service, **Enter** requests the final translation and sends it. It may differ from the preview. **Right Shift + Enter** sends exactly what you typed.
- Check the full command draft before sending. The slash and first word stay unchanged. Following text can be translated, including server parameters. Use the arrow to edit the line. Turn off outgoing translation before entering sensitive information in chat.
- Click the up arrow to request the final translation for editing. Press **Enter** to send your edits without translating them again. Both actions work without a local preview.
- Enable dialog replies separately. Password fields are excluded. Use Enter if another plugin handles the confirmation button.
- Server limits still apply. Confirm each part of a long outgoing message separately. The mod avoids replacing unsupported characters with question marks.

## Translation cache

The plugin can reuse incoming translations from memory immediately. By default it also saves translations to disk per server after three appearances at least 10 seconds apart or a repeat in another game launch. Redrawing a line doesn't count. A line seen once per launch can use its saved answer on the third launch. Language model results require matching context.

Press **Ctrl + Alt + T** and select **Translation cache** under **Incoming translation** for saved counts, hits since connecting and disk usage. Turning off disk caching for this server keeps existing files and allows reuse in memory. To remove saved translations, choose **This server** or **All servers** under **Clear cache** and confirm.

Compressed, encrypted files live in `%LOCALAPPDATA%/SAMPTranslator/v1/servers/<ip_port>/cache`. The plugin keeps no separate source message log. Saved translations may contain personal information.

## Compatibility and support

The build checks SA-MP 0.3.7 R1, R2, R3-1, R4, R5-1 and 0.3.DL-1 client libraries. **Full in-game verification is pending.** An earlier development build rendered translated lines on R3-1. Retest hover, third-party context menus and the cursor after Alt+Tab in the current build. A custom renderer that bypasses the client's fonts may require a separate integration. Unicode coverage varies by surface. On R3-1, the On-screen text switch covers ordinary TextDraws, timed GameText and classic menu text. A player confirmed ordinary TextDraws on an earlier build. GameText and classic menus still need in-game checks. Unsupported glyphs keep the original text. Some highlights may be missing or misplaced.

Look in `SAMPTranslator` beside the game for models, runtime files, `startup.log`. A read-only installation falls back to `%LOCALAPPDATA%/SAMPTranslator`. Player preferences and server profiles live under `%LOCALAPPDATA%/SAMPTranslator/v1`. Check `status.txt` for the current startup stage. After detecting a supported client, the plugin waits for chat or connection data even if loading takes more than two minutes. The startup log records client and rendering events without chat contents.
