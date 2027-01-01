# SAMP Translator 2.5 · player guide

Translate SA-MP chat, dialog text, speech bubbles and 3D labels locally on Windows. The original stays visible while the translation runs.

For server-created signs, open **Ctrl + Alt + T** and enable **Object text**. This experimental option is off by default. Choose a provider with its gear. The original stays visible if the translation cannot fit or the font or Windows code page cannot display it. Text embedded in images stays unchanged.

[Support the project](https://godonate.ru/s/moreveal)

![Firefox Translations and connection settings](models.png)

## Install

1. Close GTA. Make sure only one copy of the translator loads at startup.
2. Place `SAMPTranslator.asi` next to `gta_sa.exe`.
3. Launch SA-MP and press **Ctrl + Alt + T**. Turn on **Enable translation**. You can also use `/translate` when the command is available.
4. Choose the server language and your language. The plugin detects the server encoding locally from incoming chat. It saves a stable result for each address and port. After reconnecting, it checks only that encoding unless several messages look garbled. ASCII alone cannot identify the encoding.

To use an API without a model download, select **Connections → Add service** before enabling translation. Save the service and model in the connection hub. In the main menu, use the gear beside each translation switch to select the saved connection and configure local fallback. New profiles start with fallback enabled. Draft previews run locally. A service may charge for final translations, chat context, retries and tests. [Check what goes to your provider](ONLINE.md#compatible-models). The refresh icon checks the network without sending player text. Choose **On CPU** for local translation.

The first download requires internet access. Installed models run locally without API keys, Python, MoonLoader, SAMPFUNCS or a server you need to start. The mod does not update itself. The archive excludes the game, ASI loader and model weights.

![Language pickers and the Connections button](setup.png)

## Offline translation

Choose **On CPU** to use Firefox Translations. The Russian-to-English pack uses about 31 MiB of disk space. Reply translation can require a second pack. Directions between two other languages use English as an intermediate step.

## In game

- Use the eye icon in the header to control whether hovering over a line shows its original text. The translator leaves chat history intact.
- Enable outgoing chat translation to preview a translation below the input. **Enter** sends the translation. **Right Shift + Enter** sends exactly what you typed.
- For slash commands, the draft and arrow include the original command word and the translated text together. The client handles bare commands and numeric-only arguments directly. A translated command must fit one message. Check server parameters before sending. The translator cannot know every server's private commands. Disable outgoing translation before entering sensitive information in chat.
- Click the up arrow to edit a completed translation in the input. Press Enter to send your edits without translating them again.
- Enable dialog replies separately. The preview sits outside the dialog so the buttons stay visible. Password fields are excluded. Use Enter if another plugin handles the confirmation button.
- Server limits still apply. Confirm each part of a long outgoing message separately. The mod avoids replacing unsupported characters with question marks.

![Editing a translated chat message](draft.png)

## Compatibility and support

The build checks SA-MP 0.3.7 R1, R2, R3-1, R4, R5-1 and 0.3.DL-1 client libraries. **Full in-game verification is pending.** An earlier development build rendered translated lines on R3-1. Retest hover, third-party context menus and the cursor after Alt+Tab in the current build. A custom renderer that bypasses the client's fonts may require a separate integration. Unicode coverage varies by surface. On R3-1, ordinary global and player TextDraws (fonts 0–3) can use translated text with fixed or proportional spacing and live key bindings. Use **On-screen text** to switch TextDraw text, timed GameText and classic menu fields together. This switch starts enabled for existing profiles. GameText and TextDraw retain the original when a line is too wide. The game controls menu scaling. These three paths keep the original for unsupported output glyphs. Sprites and model previews are untouched. The owner confirmed ordinary TextDraws. [In-game checks](R3-SESSION.md#native-displays-and-reconnect) for GameText and classic menus are pending.

## Models and settings

Press **Win + R** and open `%LOCALAPPDATA%\SAMPTranslator`. All game installations under your Windows account share these files.

| Location | Contents |
| --- | --- |
| `models\` | Firefox language packs |
| `v1\player` | Your language, menu language, translation and display preferences |
| `v1\servers\45.66.166.172_7777\settings` | Server language for `45.66.166.172:7777`. Each address and port gets its own folder. |
| `v1\servers\45.66.166.172_7777\encoding` | Stable automatic code page for this endpoint. The plugin ignores old manual choices. |

You can replace the game build without copying these files. On first use, the mod imports shared preferences from the old installation when available. Choose the server language once for each new address. If the client cannot supply an address, its server settings last for the current session.

When you request a language pair, the mod can reuse verified files from the current game’s old model folder. It leaves the old files in place. If shared model storage is unavailable, the mod uses the local model folder.

The plugin keeps checking even when translation is paused. With no saved result, it starts with an estimate based on the server language. A single foreign line will not change a confirmed page. The server still limits what you can send. A missing letter in a translation can also mean the chat font lacks that glyph.

## Diagnostics

Check the **Server code page** lines in the startup log. A provisional page is the initial estimate. A confirmed page has sustained support from incoming bytes. Monitoring means the detector checks only the saved page. It resumes comparing candidates if three of the last four informative messages look garbled.

On compatible replacement chats, **On-screen text** also controls room tab names, chat settings labels, list values and task rows. Unrecognized controls keep their original text. This integration still needs an in-game check.

When chat already requests all required characters, the translator leaves the font setup alone. The built-in chat font can use missing letters from an installed Windows font. If you choose a custom font, the translator requests additional characters from that font and keeps your choice. Pick one with the letters you need, such as Č, Ć, Đ, Š and Ž for Serbian Latin.

Look in `SAMPTranslator` beside the game for runtime files, `startup.log`. A read-only installation falls back to `%LOCALAPPDATA%\SAMPTranslator`. The startup log records client and rendering events without chat contents.

## Development

[Build and test](BUILD.md) · [Models](MODELS.md) · [GPU benchmarks](../bench/GPU.md) · [Regression checklist](REGRESSION.md) · [Third-party notices](../THIRD-PARTY.txt)

The ASI combines Rust, a narrow x86 client adapter and a Direct3D 9 ImGui interface.
