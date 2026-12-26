# Online translation in SAMP Translator 2.0

Open **Ctrl + Alt + T → Translation mode**. To avoid a local download, choose the online routes before enabling translation.

The connection hub contains one local model choice and saved API connections. Provider and model names remain the same in every UI language.

1. Choose **CPU translation** (Firefox Translations) or **NVIDIA GPU** (MADLAD). The GPU card shows the remaining download before you start. Allow 5 GB of free disk space and 4 GB of VRAM. You can pause and resume the download in the same card. The plugin releases the previous engine before selecting the other.
2. Add a connection, choose a provider, enter its key and model when required, then save. YandexFree needs neither. Open a saved model connection and click **Duplicate** to use another model with the same service.
3. Choose Incoming and Outgoing defaults in Connections. In the main menu, click the gear beside any of the eight translation switches. Choose **Default** to follow the corresponding direction, **On this PC** to pin local translation or a saved connection. A highlighted gear marks a custom setting. Changes apply immediately and leave the switch alone.
4. When a service is selected, enable **Local fallback** in the same popup to use the chosen local model after an API failure. Without a usable fallback the original remains visible and the draft stays unsent.
5. The refresh icon performs a keyless HEAD request against the server root. Any HTTP response establishes reachability, including an authorization error. It sends no player text and does not check model access. The model arrow separately loads a catalog with the configured credential. **Test translation** sends a separate request that may incur a charge.

The original 1.9 request parameters were tested against Yandex in both directions. The language endpoint and production worker also succeeded from the development machine. Other networks and long-term availability remain unverified.

## Compatible models

The worker calls Chat Completions without streaming. In the connection form, set the output budget between 32 and 4096 tokens (default 256). Enable **Use the newer OpenAI token limit** for `max_completion_tokens` or turn it off for `max_tokens`. A limit bounds generation and can include reasoning tokens. Input tokens and the number of translations are separate costs.

**JSON Schema** requests a strict object with one required string named `translation`. **JSON Object** asks for JSON and applies the same local validation. **Text** accepts a plain completion. Incomplete, refused or malformed results fail. There is no automatic paid retry with a weaker format. If the provider rejects a setting, choose a supported format and model before retrying.

## Privacy and availability

The online profiles are shared across game connections for the current Windows user. The plugin encrypts them with user-scoped DPAPI in `%LOCALAPPDATA%/SAMPTranslator/v1/online-v1.dpapi`. No Windows prompt is requested. Other software running as that user may also access these secrets. Clear a saved key in its profile. Model results and counters are session data. The plugin does not use a hosted relay.

Opening the provider list with online routing active checks stale entries, up to three at a time. **Check all** refreshes manually. A check can expose the player's IP and sends the configured chat API credential to its endpoint. The status shows network time, mean translation time, age and reported token usage. These figures are indicative and do not replace the provider's billing statement. Service availability depends on the player's network and account.

## Implementation and verification

Saving a profile or changing live preview keeps cached translations and pending work for each unchanged direction. Routing uses the effective selections after path overrides. Changing a selected profile or its local fallback resets the direction that uses it. A shared profile can affect both directions. Reconnecting or changing the language pair starts a new session for both.

Separate worker processes isolate the two directions and status probes. Each pipe has a single in-flight translation and its own session, route, cache and lifetime. Replacing the route drops its worker job. This avoids blocking the render thread or sharing API keys across endpoints at the cost of extra processes during probes. The worker reuses the existing ureq stack. Redirects and automatic system proxy discovery are disabled. Revisit the process count if profiling on low-memory machines shows excessive overhead.

Run `./tests/check-online.ps1` with the cached dependencies, client fixtures and English/Russian test models from [the build guide](BUILD.md). The contract tests substitute a loopback listener after building the provider request. The x86 tests also launch the embedded worker against temporary local endpoints. No provider account is required. Inspect `target/preview/SAMPTranslator/online.bmp` and `routing.bmp` after the DX9 regression run.

These tests verify request formats, parsing and recovery. They cannot establish account access, model support, translation quality, live region availability or compatibility inside a running client. YandexFree uses the original static iOS client parameters from 1.9 and requires no key or model. Live checks in both directions and the language list succeeded from the development machine. Availability in other networks remains unverified.

### Contract references

- Translation APIs include [Yandex Cloud](https://aistudio.yandex.ru/ru/docs/translate/operations/translate), [DeepL](https://developers.deepl.com/api-reference/translate), [Google Cloud Translation Basic](https://cloud.google.com/translate/docs/reference/rest/v2/translate) and [LibreTranslate](https://docs.libretranslate.com/api/operations/translate/).
- Compatible endpoints include [OpenAI](https://platform.openai.com/docs/api-reference/chat/create), [DeepSeek](https://api-docs.deepseek.com/), [OpenRouter](https://openrouter.ai/docs/api/reference/overview), [Gemini](https://ai.google.dev/gemini-api/docs/openai), [Groq](https://console.groq.com/docs/openai), [Qwen](https://www.alibabacloud.com/help/en/model-studio/compatibility-of-openai-with-dashscope), [Ollama](https://docs.ollama.com/api/openai-compatibility) and [LM Studio](https://lmstudio.ai/docs/developer/openai-compat). Verify the exact model's [structured output support](https://developers.openai.com/api/docs/guides/structured-outputs/) before using strict mode.
