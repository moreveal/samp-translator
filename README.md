<div align="center">

**English** · [Русский](README.ru.md) · [简体中文](README.zh-CN.md)

# <img src="site/assets/logo.svg" width="44" alt=""> SAMP Translator 2.5

Read chat and dialogs in your language. Preview your reply in the server’s language before you send it.

**Translate locally without an API key or connect a model that follows the conversation.**

<a href="https://github.com/moreveal/samp-translator/releases/download/v2.5.3/SAMPTranslator.zip"><img src="https://img.shields.io/badge/Download%202.5-7448D8?style=for-the-badge&amp;logo=github&amp;logoColor=white" alt="Download 2.5"></a>&nbsp; <a href="https://moreveal.github.io/samp-translator/en.html#demo"><img src="https://img.shields.io/badge/Try%20the%20demo-34314B?style=for-the-badge" alt="Try the demo"></a>&nbsp; <a href="https://godonate.ru/s/moreveal"><img src="https://img.shields.io/badge/Support-A63869?style=for-the-badge&amp;logo=githubsponsors&amp;logoColor=white" alt="Support"></a>

[Quick start](#getting-started) · [How context works](#how-context-works) · [Translation modes](#translation-modes) · [Connect an API](#online-and-api) · [Controls](#controls) · [Compatibility](#compatibility)

<img src="docs/chat.webp" alt="SA-MP chat translated from Russian into English, with a live reply preview and the original on hover" width="960">

<kbd>Ctrl + Alt + T</kbd> Settings &nbsp; · &nbsp; <kbd>Enter</kbd> Send translation &nbsp; · &nbsp; <kbd>Right Shift + Enter</kbd> Send original

</div>

## Getting started

1. Close GTA San Andreas. [Download SAMPTranslator.zip](https://github.com/moreveal/samp-translator/releases/download/v2.5.3/SAMPTranslator.zip) and remove any older copy of the plugin.
2. Place `SAMPTranslator.asi` next to `gta_sa.exe`. You need an ASI loader on Windows. The game and loader are separate.
3. Open SA-MP and press **Ctrl + Alt + T**. Choose **Your language** and turn on translation at the top. **Server language** defaults to **Automatic** on new servers. The plugin detects and remembers the server encoding separately.

Automatic mode uses the bundled fastText classifier on your PC. It listens for original server chat, player messages, dialogs and other server text even while translation is off. Local SA-MP chat notices have no vote. Short replies such as “ok” do not count. **English (auto)** can appear after one clear sentence. Translation can start immediately. The plugin keeps checking and saves the language for this address and port only after several distinct texts agree. Choose **English** to pin it manually or **Automatic** to start over. While waiting, you can select a language to translate immediately.

The plugin downloads the [SAMP Unicode font archive](https://github.com/moreveal/samp-unicode/releases/tag/fonts-v1) once in the background. The shared file uses 54.09 MiB in `%LOCALAPPDATA%\SAMPUnicode\fonts\`. Chat keeps working during the download. No extra ASI or font installation is needed.

**Firefox Translations is the default offline translator.** The plugin downloads each language pack on first use. The Russian → English pack takes about 31 MiB on disk. Replies may need a second pack.

You stay connected to the game server as usual. With **On CPU** selected, the plugin translates text on your PC without sending it to a translation service. You don’t need an API key, GPU acceleration, Python, MoonLoader or SAMPFUNCS.

[Installation guide](INSTALL.md) · [Try Firefox in your browser](https://moreveal.github.io/samp-translator/en.html#demo) (the demo runs the base translator without the plugin’s game context or chat history)

## How context works

**“I'm down” can mean two very different things in multiplayer.** A model connected through Chat Completions can see the original chat history that fits in the request when translating a message or your reply.

| Previous message | Your reply | What you mean in Russian |
| --- | --- | --- |
| Want to join the race? | I'm down | Я за. (Count me in.) |
| You took a hit. Are you still standing? | I'm down | Я на земле. (I'm on the ground.) |

[Firefox translated the line on its own](bench/chat_context.py) as “Я упал” (“I fell”). The table shows two possible readings you can try with your model. Results vary by model.

**The built-in translator recognizes game terms without chat history.** For English ↔ Russian, a small model checks the source and the finished translation together. Here’s what it changed in an [offline test](docs/CONTEXT.md#game-terms-in-the-readme).

| Original | Firefox Translations | With the plugin’s game context |
| --- | --- | --- |
| i was driving to spawn | Я ехал на нерест (fish spawning) | Я ехал на спавн (the spawn point) |
| how much is a truck skin? | Сколько стоит кожа грузовика? (hide) | Сколько стоит скин грузовика? (cosmetic skin) |

## Translation modes

**Choose a translator for each part of the game.** For example, use offline translation for incoming chat, a language model for your roleplay replies, and leave dialog replies unchanged. Click the gear beside each switch to pick a connection and set its local fallback.

| What you want | Choose | How it works |
| --- | --- | --- |
| Translate without a key or per-message fees | **On CPU** | Firefox translates one message at a time. Short lines and slang can trip it up. |
| Follow a conversation | **OpenAI** or **OpenAI Compatible** | Use a hosted model or run your own through **Ollama** or **LM Studio**. The model can use chat history and dialog headings. |
| Use a translation service | <img src="docs/providers/deepl-color.svg" width="18" height="18" alt="">&nbsp;**DeepL Free / Pro**, <img src="docs/providers/google-color.svg" width="18" height="18" alt="">&nbsp;**Google Translate**, <picture><source media="(prefers-color-scheme: dark)" srcset="docs/providers/yandex-dark.png"><img src="docs/providers/yandex-light.png" width="18" height="18" alt=""></picture>&nbsp;**Yandex Cloud**, **YandexFree** or **LibreTranslate** | No extra chat history. YandexFree works without a key when the service is reachable. |

<details>
<summary><strong>How a 31 MiB model beat three larger ones in our test</strong></summary>

On [60 Russian → English game lines](bench/GPU.md), Firefox preserved the intended meaning in **46 of 60**. It beat OPUS, M2M100 and NLLB on this sample, with model files ranging from 150 to 601 MiB for those three. MADLAD-400 3B got **51 of 60** with 2,823 MiB of weights.

One reviewer scored this development benchmark. It covers one language pair and no online services. [CPU results](bench/RESULTS.md) · [How we evaluated the game context model](docs/CONTEXT.md#offline-evaluation)

</details>

## Online and API

| Connection | Examples |
| --- | --- |
| Cloud models | <picture><source media="(prefers-color-scheme: dark)" srcset="docs/providers/openai-dark.png"><img src="docs/providers/openai-light.png" width="18" height="18" alt=""></picture>&nbsp;OpenAI &nbsp; <img src="docs/providers/deepseek-color.svg" width="18" height="18" alt="">&nbsp;DeepSeek &nbsp; <img src="docs/providers/gemini-color.svg" width="18" height="18" alt="">&nbsp;Gemini &nbsp; <img src="docs/providers/openrouter-color.svg" width="18" height="18" alt="">&nbsp;OpenRouter &nbsp; <picture><source media="(prefers-color-scheme: dark)" srcset="docs/providers/groq-dark.png"><img src="docs/providers/groq-light.png" width="18" height="18" alt=""></picture>&nbsp;Groq &nbsp; <img src="docs/providers/qwen-color.svg" width="18" height="18" alt="">&nbsp;Qwen |
| Local models | <picture><source media="(prefers-color-scheme: dark)" srcset="docs/providers/ollama-dark.png"><img src="docs/providers/ollama-light.png" width="18" height="18" alt=""></picture>&nbsp;Ollama &nbsp; <picture><source media="(prefers-color-scheme: dark)" srcset="docs/providers/lmstudio-dark.png"><img src="docs/providers/lmstudio-light.png" width="18" height="18" alt=""></picture>&nbsp;LM&nbsp;Studio |

Choose **OpenAI** for its preset. For other models, select **OpenAI Compatible** and supply a base URL that supports **Chat Completions**. Check your model with **Test translation**.

### Connect your own API

1. Press **Ctrl + Alt + T** and open **Connections → + Add service**. For online-only use, set up your service before enabling translation.
2. Pick a preset or **OpenAI Compatible**. For a custom server, enter the base URL, such as `https://api.example.com/v1`. The plugin appends `/chat/completions` for you.
3. Enter a key if required. Pick a model from the list or type its ID. Click **Test translation**, then **Add connection**.
4. Return to the main menu. Click the gear beside the item you want to translate and choose the saved connection. Changes apply immediately.

<p align="center"><img src="docs/connections.png" width="600" alt="Saved connections with copy and remove buttons"></p>

<details>
<summary><strong>Connection screen, local server URLs and model checks</strong></summary>

<p align="center"><img src="docs/connection.png" width="600" alt="OpenAI Compatible connection settings in the translation menu"></p>

| Server | Base URL |
| --- | --- |
| OpenAI | `https://api.openai.com/v1` |
| Ollama on your PC | `http://127.0.0.1:11434/v1` |
| LM Studio on your PC | `http://127.0.0.1:1234/v1` |

Remote endpoints require HTTPS. The refresh icon checks whether the server responds. Run a test translation to check the key and selected model. For a second model, click the overlapping squares beside the connection, change the model and click **Add connection**. The original connection keeps its settings.

[Response formats, limits and troubleshooting](docs/ONLINE.md)

</details>

> [!IMPORTANT]
> **While you type, your draft stays on your PC.** Only an installed local model can preview it. With an online service, **Enter** requests the final translation and sends it. **↑** loads the final text for editing. It can differ from the preview.
>
> A model translating your replies can receive recent chat even if incoming translation is off or runs locally. The provider may charge for context, tests and retries. [What gets sent](docs/ONLINE.md#compatible-models)

<details>
<summary><strong>How chat history, dialogs and fallback work</strong></summary>

Chat Completions services receive the dialog title, buttons, body and list rows together when they fit in one request. This can include rows outside the visible area. The plugin shows the translated fields together and keeps the original wherever translation failed.

For language models, the plugin groups incoming chat lines for 50 to 300 ms depending on chat activity. A full batch leaves immediately. Pressing Enter skips this wait. The plugin requests up to 16,384 output tokens automatically. If a translated command exceeds the client’s 128-byte input buffer, the plugin can request a shorter translation once. This extra request may incur a charge.

For incoming chat, outgoing chat and dialog replies, Chat Completions models can receive the available original chat history with any separate prefixes. The plugin reserves space for the reply. If space runs out, it keeps recent messages and relevant older passages with neighboring lines. For dialog replies the window prompt takes priority. The line being translated is excluded from that history. The outgoing model can receive history even if you translate incoming chat locally, use a different service or leave it untranslated. Dialog translations can include titles and column headings. This context can increase input costs.

When Chat Completions supports streaming, each complete incoming line can appear while the service is still translating other lines or filling the dictionary. The plugin keeps successful translations and retries only missing or invalid fragments. If the service limits requests, queued messages wait until the pause ends. Retries may count toward your API usage.

If the service is unavailable, local fallback tries an installed model. If translation fails, the original stays visible and your draft stays unsent.

</details>

## Controls

| Action | How to do it |
| --- | --- |
| Open or close settings | Press **Ctrl + Alt + T** to open the menu. Release **Esc** to close it |
| Read the original | Hover over a chat line. The eye icon toggles this feature |
| Send the translation | Press **Enter**. If translation is still in progress, the plugin waits for the final result |
| Edit the translation | Click **↑** next to the chat box, edit the text and press **Enter** |
| Send the field unchanged | Press **Right Shift + Enter** |

Chat, dialogs, speech bubbles and 3D labels translate in place. The original stays visible while you wait. You can enable dialog replies separately. The preview sits below the buttons or above the window when space is tight. Password fields are excluded.

With outgoing chat translation on, the draft shows the **full command**. The first word, including the slash, stays exactly as typed. The rest goes through normal translation. Check the draft before sending, especially if the server expects specific parameters. Use the arrow to edit it or **Right Shift + Enter** to send the original. Turn off outgoing translation before entering sensitive information in chat.

<details>
<summary><strong>Chat settings, signs and your own messages</strong></summary>

When the main switch is off, translation is paused for every feature. Individual switches keep their settings. Click a feature name or switch to change it. Hover a dimmed feature to see why it is unavailable.

On compatible replacement chats, **On-screen text** also translates settings labels, list options and task rows. If chat limits the character set, the translator requests extra letters from your chosen font. Only the built-in font can also borrow missing letters from Windows. In-game verification is pending.

Turn on **Object text** to translate signs that the server draws on objects. This experimental option starts disabled. Text baked into images stays unchanged. If the translation cannot fit or the font or Windows code page cannot display it, the original stays visible.

For four seconds after you send a message, the plugin shows your original wording when the sent text appears in chat, speech bubbles or other incoming translations. This works even if the server leaves out a command like `/ask` or a numeric ID. The surrounding text still gets translated. For edited or split messages, the plugin keeps the part you sent. Identical text from another player can also match during those four seconds.

</details>

[Player guide](docs/USAGE.md) · [Translation models](docs/MODELS.md)

**Translation cache** · Disk caching is on by default for incoming text. Press **Ctrl + Alt + T** and select **Translation cache** under **Incoming translation** to see saved translations, hits since connecting and disk usage. You can turn it off for this server without erasing saved entries or disabling reuse in memory. To delete saved translations, choose **This server** or **All servers** under **Clear cache** and confirm.

<details>
<summary>When translations are saved and what stays on disk</summary>

The plugin reuses a final answer immediately and queues it for saving. After a successful write, the next launch can reuse the translation. A new entry lasts seven days. A matching model response can extend that to thirty days. Reads alone do not renew it. Compatible models share saved answers. The cache never schedules separate API checks. Open **Cache entries** to search recent and saved translations. Use the curved arrow to **Translate again** for a recent entry, even after it leaves the screen. The plugin reuses the original query with the context currently available. Online requests may incur charges. The trash icon removes one entry after confirmation. A visible message can be translated again on its next draw. The **Saved** tab shows the original above the translation and searches both. Older entries without an original are marked until a matching cache hit supplies it. A crash can lose recent changes. Language model results also require matching context, such as recent chat or dialog headings.

**Model assistance** is off by default. When enabled for a server, it can send one similar example, including chat, to the same model with a translation you already need. Examples can be saved with the encrypted cache. The plugin budgets up to 40% extra tokens by estimate. This is a safeguard, not a spending target or billing guarantee. Clearing the cache also removes saved examples.

The files in `%LOCALAPPDATA%/SAMPTranslator/v1/servers/<ip_port>/cache` are compressed and encrypted. When saving is on, the cache stores original incoming text alongside each translation, including chat, even with model assistance off. Both may contain personal information. The plugin keeps no separate message log.

</details>

**Command dictionary** · Hover over **Dictionary** to see how many commands are saved for this server. Search by command, category or description. Click a row to open chat and fill the empty input. Add any arguments and press Enter to send. The pencil edits an entry and the bin asks before deleting it. To revisit an old description, click **Refresh from help** and reopen the server help for that command with auto-collect enabled. The old description stays visible until the model supplies a new one. Use **Add** to create an entry. Pick a category or type a new one and click its icon to change it. The pencil in a category header changes its name and icon for every command in that category, including entries outside the search results.

**Auto-collect** is off by default for each server. It looks for new commands in chat, dialogs, speech bubbles, 3D labels, screen text, browser interfaces and object text. The LLM can describe commands in the same request as the translation. A separate dictionary model can collect them even when translation is local or off. The provider can receive the full batch with headings, nearby text and the server's category names. Drafts and password fields are excluded. The model is asked to reuse matching categories. New categories start with a capital letter. Renaming a category preserves your spelling. Services without streaming may receive a separate dictionary request. Charges may apply. Saved entries take priority over suggestions. Chat keeps the original command spelling. The dictionary lists compact alternatives separately. For example, `/(open)(close)door` gives `/opendoor` and `/closedoor`. The model uses the surrounding text to decide which commands to describe, including names in parentheses or quotes. It can skip any or all candidates when the meaning is unclear or the server rejects them. A later help message can supply new context.

Open dictionary settings with the gear icon to collapse or expand categories, allow deleted commands again or clear the current server’s dictionary. Clearing removes all entries and exclusions after confirmation and preserves the learning settings.

## Compatibility

SAMP Translator targets **SA-MP 0.3.7 R1, R2, R3-1, R4, R5-1 and 0.3.DL-1** on Windows. We have [fixture checks for all six](docs/BUILD.md). **Full in-game verification is still pending.** Text coverage varies by client, server and launcher.

CEF translation is experimental. The in-process adapter has fixture checks with CEF 140, 150 and 154. Separate browser processes require a compatible adapter. [CEF details](docs/cef.md)

[Validation status](docs/VALIDATION.md) · [Report an issue](https://github.com/moreveal/samp-translator/issues)

<sub>[Build & test](docs/BUILD.md) · [Third-party notices](THIRD-PARTY.txt)</sub>
