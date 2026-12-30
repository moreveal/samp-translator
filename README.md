<div align="center">

**English** · [Русский](README.ru.md) · [简体中文](README.zh-CN.md)

# SAMP Translator 2.3

**Read chat in your language. Preview your reply right below the chat box.**

Choose a translation service, connect your own OpenAI-compatible API<br>
or translate offline on your CPU.

<a href="https://github.com/moreveal/samp-translator/releases/download/v2.3.0/SAMPTranslator.zip"><img src="https://img.shields.io/badge/Download%202.3-7448D8?style=for-the-badge&amp;logo=github&amp;logoColor=white" alt="Download 2.3"></a>&nbsp; <a href="#getting-started"><img src="https://img.shields.io/badge/Quick%20start-34314B?style=for-the-badge&amp;logo=readthedocs&amp;logoColor=white" alt="Quick start"></a>&nbsp; <a href="https://godonate.ru/s/moreveal"><img src="https://img.shields.io/badge/Support-A63869?style=for-the-badge&amp;logo=githubsponsors&amp;logoColor=white" alt="Support"></a>

[Online & API](#online-and-api) · [Translation modes](#translation-modes) · [Controls](#controls) · [Compatibility](#compatibility)

<img src="docs/chat.webp" alt="Live chat translation and the original message on hover" width="960">

</div>

## Online and API

**For chat and roleplay, we recommend a language model (LLM) that can use chat history.** If you already have an OpenAI API key, choose **OpenAI**, paste the key and select a model. Choose **OpenAI Compatible** for another compatible endpoint. You can also run your own model with **Ollama** or **LM Studio**.

**Firefox Translations on CPU** is the built-in machine translator. Once you download the language pack, it works offline without a key or per-request fees. It translates each message without chat history.

<div align="center">
<table>
  <tr>
    <td align="center" width="25%"><picture><source media="(prefers-color-scheme: dark)" srcset="https://cdn.jsdelivr.net/npm/@lobehub/icons-static-png@2.13.0/dark/openai.png"><img src="https://cdn.jsdelivr.net/npm/@lobehub/icons-static-png@2.13.0/light/openai.png" width="34" height="34" alt=""></picture><br><strong>OpenAI</strong></td>
    <td align="center" width="25%"><picture><source media="(prefers-color-scheme: dark)" srcset="https://cdn.jsdelivr.net/npm/@lobehub/icons-static-png@2.13.0/dark/deepseek-color.png"><img src="https://cdn.jsdelivr.net/npm/@lobehub/icons-static-png@2.13.0/light/deepseek-color.png" width="34" height="34" alt=""></picture><br><strong>DeepSeek</strong></td>
    <td align="center" width="25%"><picture><source media="(prefers-color-scheme: dark)" srcset="https://cdn.jsdelivr.net/npm/@lobehub/icons-static-png@2.13.0/dark/gemini-color.png"><img src="https://cdn.jsdelivr.net/npm/@lobehub/icons-static-png@2.13.0/light/gemini-color.png" width="34" height="34" alt=""></picture><br><strong>Gemini</strong></td>
    <td align="center" width="25%"><picture><source media="(prefers-color-scheme: dark)" srcset="https://cdn.jsdelivr.net/npm/@lobehub/icons-static-png@2.13.0/dark/openrouter-color.png"><img src="https://cdn.jsdelivr.net/npm/@lobehub/icons-static-png@2.13.0/light/openrouter-color.png" width="34" height="34" alt=""></picture><br><strong>OpenRouter</strong></td>
  </tr>
  <tr>
    <td align="center" width="25%"><picture><source media="(prefers-color-scheme: dark)" srcset="https://cdn.jsdelivr.net/npm/@lobehub/icons-static-png@2.13.0/dark/groq.png"><img src="https://cdn.jsdelivr.net/npm/@lobehub/icons-static-png@2.13.0/light/groq.png" width="34" height="34" alt=""></picture><br><strong>Groq</strong></td>
    <td align="center" width="25%"><picture><source media="(prefers-color-scheme: dark)" srcset="https://cdn.jsdelivr.net/npm/@lobehub/icons-static-png@2.13.0/dark/qwen-color.png"><img src="https://cdn.jsdelivr.net/npm/@lobehub/icons-static-png@2.13.0/light/qwen-color.png" width="34" height="34" alt=""></picture><br><strong>Qwen</strong></td>
    <td align="center" width="25%"><picture><source media="(prefers-color-scheme: dark)" srcset="https://cdn.jsdelivr.net/npm/@lobehub/icons-static-png@2.13.0/dark/ollama.png"><img src="https://cdn.jsdelivr.net/npm/@lobehub/icons-static-png@2.13.0/light/ollama.png" width="34" height="34" alt=""></picture><br><strong>Ollama</strong></td>
    <td align="center" width="25%"><picture><source media="(prefers-color-scheme: dark)" srcset="https://cdn.jsdelivr.net/npm/@lobehub/icons-static-png@2.13.0/dark/lmstudio.png"><img src="https://cdn.jsdelivr.net/npm/@lobehub/icons-static-png@2.13.0/light/lmstudio.png" width="34" height="34" alt=""></picture><br><strong>LM Studio</strong></td>
  </tr>
  <tr>
    <td align="center" width="25%"><picture><source media="(prefers-color-scheme: dark)" srcset="https://cdn.jsdelivr.net/npm/@lobehub/icons-static-png@2.13.0/dark/deepl-color.png"><img src="https://cdn.jsdelivr.net/npm/@lobehub/icons-static-png@2.13.0/light/deepl-color.png" width="34" height="34" alt=""></picture><br><strong>DeepL</strong></td>
    <td align="center" width="25%"><picture><source media="(prefers-color-scheme: dark)" srcset="https://cdn.jsdelivr.net/npm/@lobehub/icons-static-png@2.13.0/dark/google-color.png"><img src="https://cdn.jsdelivr.net/npm/@lobehub/icons-static-png@2.13.0/light/google-color.png" width="34" height="34" alt=""></picture><br><strong>Google Translate</strong></td>
    <td align="center" width="25%"><picture><source media="(prefers-color-scheme: dark)" srcset="https://cdn.jsdelivr.net/npm/@lobehub/icons-static-png@2.13.0/dark/yandex.png"><img src="https://cdn.jsdelivr.net/npm/@lobehub/icons-static-png@2.13.0/light/yandex.png" width="34" height="34" alt=""></picture><br><strong>Yandex</strong></td>
    <td align="center" width="25%"><img src="https://raw.githubusercontent.com/LibreTranslate/LibreTranslate/main/libretranslate/static/icon.svg" width="34" height="34" alt=""><br><strong>LibreTranslate</strong></td>
  </tr>
</table>
</div>

**Want to start without a key?** Choose **YandexFree**. It needs neither a key nor a model ID. Availability depends on your network. You can also connect **Yandex Cloud**, **DeepL Free / Pro**, **Google Translate** or your own **LibreTranslate** server directly.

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
> Typing stays on your PC. An installed model previews your reply. With an online translator, **Enter** requests the final translation and sends it. **↑** requests it for editing. The wording may differ from the preview. Providers may charge for translations and connection tests.

## Translation modes

**Read chat with one translator and reply with another.** For example, keep incoming chat on the CPU, use an online model for your replies and leave dialog replies untranslated. The gear beside each switch lets you choose a translator and set local fallback for that item.

| Mode | When to use it | What you need |
| --- | --- | --- |
| **LLM · Chat Completions** | Slang and earlier messages matter | An API key or your own model server |
| **Machine translation service** | You already use a service such as DeepL | A service connection. No chat history is sent |
| **CPU · Firefox Translations** | You want offline translation without chat history | About 31 MiB for RU → EN. Replies may need a second language pack |

### How context changes the meaning

In our [CPU test](bench/chat_context.py), Firefox translated “I'm down” as **Я упал** (“I fell”). Try these two exchanges with your model. The last column shows the intended meaning. Actual results vary by model.

| Previous message | Your reply | Translation that fits |
| --- | --- | --- |
| Want to join the race? | I'm down | Я за. (Count me in.) |
| You took a hit. Are you still standing? | I'm down | Я на земле. (I'm on the ground.) |

<details>
<summary><strong>Why we leave the GPU model up to you</strong></summary>

On [60 Russian game messages translated into English](bench/GPU.md), Firefox conveyed the meaning in 46 cases and MADLAD-400 3B in 51. Those five extra successes came with 2,823 MiB of weights versus 31 MiB for Firefox. MADLAD used about 2.85 GiB of additional video memory on an RTX 5070. The other three GPU models scored below Firefox.

For example, Firefox read «команда» as **team** in a message about an unknown command. MADLAD got **command** right. Firefox did better when an engine stalled. We kept the lightweight built-in translator and let players connect their preferred model. This test did not cover hosted APIs. [CPU results](bench/RESULTS.md) · [CPU context experiment](bench/context-test.md)

</details>

Chat Completions services can receive a dialog in one request, including its title, buttons and list rows outside the visible area. Fields appear as their translations arrive. New chat takes priority and can start an extra request while older messages are still translating.

For incoming chat, outgoing chat and dialog replies, Chat Completions models can receive up to six recent original chat lines with any separate prefixes. The line being translated is excluded from that history. The outgoing model can receive history even if you translate incoming chat locally, use a different service or leave it untranslated. Dialog translations can include titles and column headings. This context can increase input costs.

With a Chat Completions service, the plugin keeps successful translations and retries only missing or invalid fragments. If the service limits requests, queued messages wait until the pause ends. Retries may count toward your API usage.

If the service is unavailable, local fallback tries an installed model. If translation fails, the original stays visible and your draft stays unsent.

## Getting started

1. [Download SAMPTranslator.zip](https://github.com/moreveal/samp-translator/releases/latest/download/SAMPTranslator.zip), close GTA and remove older copies of the translator.
2. Place `SAMPTranslator.asi` next to `gta_sa.exe`.
3. Launch the game and press **Ctrl + Alt + T**. Choose the server language and your language. The plugin remembers the encoding for each server once it has enough evidence. It resumes detection if messages start looking garbled. Open **Connections** to manage translation services. Turn on the main switch in the header.

The game, ASI loader and models are separate downloads. Local translation runs without an API key, Python, MoonLoader or SAMPFUNCS. [Model setup](INSTALL.md)

## Controls

| Action | How to do it |
| --- | --- |
| Open or close settings | Press **Ctrl + Alt + T** to open the menu. Release **Esc** to close it |
| Read the original | Hover over a chat line. The eye icon toggles this feature |
| Send the translation | Press **Enter**. If translation is still in progress, the plugin waits for the final result |
| Edit the translation | Click **↑** beside the completed draft, edit the text and press **Enter** |
| Send the field unchanged | Press **Alt + Enter** |

Chat, dialogs, speech bubbles and 3D labels translate in place. The original stays visible while you wait. You can enable dialog replies separately. Password fields are excluded.

With outgoing chat translation on, the draft shows the **full command**. The first word, including the slash, stays exactly as typed. The rest goes through normal translation. Check the draft before sending, especially if the server expects specific parameters. Use the arrow to edit it or **Alt + Enter** to send the original. Turn off outgoing translation before entering sensitive information in chat.

When the main switch is off, translation is paused for every feature. Individual switches keep their settings. Click a feature name or switch to change it. Hover a dimmed feature to see why it is unavailable.

On compatible replacement chats, **On-screen text** also translates settings labels, list options and task rows. If chat limits the character set, the translator requests extra letters from your chosen font. Only the built-in font can also borrow missing letters from Windows. In-game verification is pending.

Turn on **Object text** to translate signs that the server draws on objects. This experimental option starts disabled. Text baked into images stays unchanged. If the translation cannot fit or the font or Windows code page cannot display it, the original stays visible.

For four seconds after you send a message, the plugin shows your original wording when the sent text appears in chat, speech bubbles or other incoming translations. This works even if the server leaves out a command like `/ask` or a numeric ID. The surrounding text still gets translated. For edited or split messages, the plugin keeps the part you sent. Identical text from another player can also match during those four seconds.

[Player guide](docs/USAGE.md) · [Translation models](docs/MODELS.md)

## Compatibility

Targets **SA-MP 0.3.7 R1, R2, R3-1, R4, R5-1 and 0.3.DL-1**. All six have fixture checks; full in-game verification is still pending. Native text support varies by surface and server. CEF translation is experimental. The in-process adapter has fixture checks with CEF 140 and 150. External browser hosts require a compatible adapter. Compatibility varies between custom launchers, and full in-game verification is pending. See [CEF compatibility](docs/cef.md).

[Validation status](docs/VALIDATION.md) · [Report an issue](https://github.com/moreveal/samp-translator/issues)

<sub>[Build & test](docs/BUILD.md) · [Third-party notices](THIRD-PARTY.txt)</sub>

<sub>[Lobe Icons](https://github.com/lobehub/lobe-icons) · [LibreTranslate](https://github.com/LibreTranslate/LibreTranslate)</sub>
