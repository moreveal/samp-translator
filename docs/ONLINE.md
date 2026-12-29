# Online translation in SAMP Translator 2.3

Open **Ctrl + Alt + T → Translation mode**. To avoid a local download, choose the online routes before enabling translation.

The connection hub shows Firefox Translations and saved API connections. Provider and model names remain the same in every UI language.

1. Choose **On this PC** to use Firefox Translations offline.
2. Click **Add**, choose a provider, enter its key and model when required, then click **Add connection**. YandexFree needs neither. To use a second model, click the overlapping squares beside a saved connection, change the model and click **Add connection**. The copy keeps the key and settings. Going back before saving discards the copy. Clicking the connection name edits the existing connection.
3. Choose Incoming and Outgoing defaults in Connections. In the main menu, click the gear beside any translation switch. Choose **Default** to follow the corresponding direction, **On this PC** to pin local translation or a saved connection. Hover over a gear to see the effective translator. Changes apply immediately and leave the switch alone.
4. **Local fallback** starts enabled for all nine paths in new profiles. Existing choices are preserved. Turn it off for individual paths in the same popup. Without a usable fallback the original remains visible and the draft stays unsent.
5. **Object text** follows the incoming default unless you choose another translator. It starts off. Turning it on with an online service sends visible object material text to that service. The existing **3D labels** switch is independent.
6. The refresh icon performs a keyless HEAD request against the server root. Any HTTP response establishes reachability, including an authorization error. It sends no player text and does not check model access. The model arrow requests a fresh catalog with the configured credential, regardless of the ID in the field. **Test translation** sends a separate request that may incur a charge.

The original 1.9 request parameters were tested against Yandex in both directions. The language endpoint and production worker also succeeded from the development machine. Other networks and long-term availability remain unverified.

## Compatible models

OpenAI and OpenAI Compatible use the same Chat Completions requests and share format preferences for the same base URL, key and model. OpenAI has a fixed base URL. Compatible accepts a custom base URL and supports keyless local servers. Both new presets use `max_completion_tokens`. Saved token settings stay unchanged.

The user message separates `target` from `context`. Only the target needs translation. The worker omits null and empty properties while preserving zero indices and the positions of styled runs. A split dialog can reuse up to six titles and column headings of at most 256 UTF-8 bytes each. References add input tokens without creating extra requests.

Incoming chat, outgoing chat and dialog replies use the original client rows captured before the display pass. The plugin draws translations separately. If a replacement renderer leaves the client array empty, the plugin can use copies captured at the chat callbacks. Neither the editor nor the translation cache supplies history. Text changed by another plugin before capture cannot be recovered.

The plugin scans from newest to oldest and sends six eligible rows in chronological order when available. For incoming requests it skips one exact match per target. It removes color tags, replaces control characters with spaces and looks further back for each undecodable or empty row. Numbers, prices, times and server hints beginning with a slash stay in context. A client row can be part of a longer message. The outgoing provider can receive chat even when incoming translation is off or uses a different provider. Local translation and native translation APIs receive no additional history.

Static inspection of R1, R3 and R5 in IDA shows that `CChat::AddMessage` passes type 4 and a null prefix. `AddChatMessage` uses type 2. `AddEntry` clears the first prefix byte on continuation rows, and `Render` checks the prefix length. Only a nonempty separate prefix appears in chat references. A name embedded in the body stays there. For example, Pears-Samp at `efb85309` formats the ordinary speech line inside `OnPlayerText`, sends it via `ProxDetector` and `SendClientLongMessage` to `SendClientMessage`, then returns 0. This source and database inspection does not establish live client compatibility.

The worker calls Chat Completions without streaming. In the connection form, set the output budget between 32 and 4096 tokens (default 256). Enable **Use the newer OpenAI token limit** for `max_completion_tokens` or turn it off for `max_tokens`. A limit bounds generation and can include reasoning tokens. Input tokens and the number of translations are separate costs.

Incoming messages on the same path share the next scheduling pass. The worker receives the compatible misses together, including the available history when chat first opens. A dialog can include its caption, buttons, column headings and list cells, including rows outside the visible scroll area. Never include a password or an editor buffer. The prompt groups related fields by document and treats unlinked messages independently. A large window can span several requests. Fields become visible when the corresponding response passes validation.

The completion budget covers the whole response. The queue estimates 16 tokens for a JSON entry, another 16 per styled run and one token per two source characters, rounded up. This is a packing estimate. A different tokenizer, longer translation or reasoning tokens can still exhaust the budget. The maximum row count follows the largest configurable budget divided by the minimum entry estimate. The queue adds no collection timer.

Connections with the same endpoint and key share four concurrent translation requests. Two background requests can run alongside fresh chat and a final editor submission. A new message can start an extra paid request while history is in flight. A repeated key already in flight shares the result.

[DeepL](https://developers.deepl.com/api-reference/translate), [Yandex Cloud](https://yandex.cloud/en/docs/translate/api-ref/Translation/translate), [Google Translation v2](https://cloud.google.com/translate/docs/reference/rest/v2/translate) and [LibreTranslate](https://docs.libretranslate.com/api/operations/translate/) use their native arrays. The worker checks the array length before assigning results by position. A missing entry makes the mapping ambiguous. The worker reserves space in its 64 KiB response buffer for escaped 1 KiB fields and their wrappers. Yandex Cloud also limits the combined source to 10,000 characters. The legacy YandexFree adapter issues concurrent single-text requests. Its current form contract has no verified mapping for multiple texts.

While typing in chat or a dialog, only an installed local model can preview the text. A pause never starts a provider request. Without a local model, the editor still accepts **Enter** to translate and send or **↑** to translate for editing. An explicit dialog submission also requests the final translation. **Alt+Enter** sends the current field unchanged. Local fallback controls delivery after a service failure independently of preview availability. The provider can phrase the final translation differently. Editing the source invalidates any pending action.

All Chat Completions models start with `reasoning_effort` set to `none`. If an HTTP 400 or 422 error explicitly rejects the field or value, the worker retries once without it, letting the provider choose its default. This applies to single translations and batches. Some servers silently ignore the setting. See [Chat Completions](https://developers.openai.com/api/reference/resources/chat/subresources/completions/methods/create).

The first request uses **JSON Schema**. Single translations require a string named `translation`. A batch uses a `translations` array with one ID and translation per fragment. In a styled batch each translation contains ordered runs with source indices. The player supplies the original colors. The worker ignores unknown IDs and returns every unambiguous valid translation immediately. A slash between letters is allowed in text such as `km/h`. A generated command such as `/pay` is rejected.

The plugin accepts labels such as `{E}` and `{ALT}` only when the reply preserves the exact labels from that fragment in order. The plugin handles existing numeric spans in the translation target locally. Chat references retain those values. A translation can introduce digits, including fractions and expressions such as `24/7`. New color tags, refusals and tool calls are rejected. Empty refusal strings and empty tool call arrays are allowed.

The incoming queue retries each missing, duplicate or invalid fragment once on its own. A malformed response can require a separate request for every fragment in the batch. After a rate limit, connection failure or server error, the queue keeps unsent work and retries only the affected fragments together after the pause. A rate limit applies to all paths sharing the connection. Completed translations stay cached. Editor submissions are never replayed from this queue. Each retry can incur a charge.

Only an HTTP 400 or 422 that explicitly rejects the response format allows a retry with **JSON Object**, then **Text**. In Text mode the batch prompt still requests JSON and the worker validates every entry. A refusal, truncated response, malformed output, rate limit or authentication failure ends the attempt. See [Structured Outputs](https://developers.openai.com/api/docs/guides/structured-outputs) and [API errors](https://developers.openai.com/api/docs/guides/error-codes).

After a validated response the worker stores the format and whether to omit `reasoning_effort` in one byte in `%LOCALAPPDATA%/SAMPTranslator/v1/formats`. Its filename is a SHA-256 digest of the provider, endpoint, model ID and API key. Both language directions and all game servers share the choice for that Windows user. No key or player text is written to the format cache.

## Privacy and availability

The online profiles are shared across game connections for the current Windows user. The plugin encrypts them with user-scoped DPAPI in `%LOCALAPPDATA%/SAMPTranslator/v1/online-v1.dpapi`. No Windows prompt is requested. Other software running as that user may also access these secrets. Clear a saved key in its profile. Model results and counters are session data. The plugin does not use a hosted relay.

Opening the provider list with online routing active checks stale entries, up to three at a time. **Check all** refreshes manually. A check can expose the player's IP and sends no credentials. The status shows network time, mean translation time, age and reported token usage. These figures are indicative and do not replace the provider's billing statement. Service availability depends on the player's network and account.

## Implementation and verification

Changing a primary translator invalidates only paths using that translator. Other paths keep completed translations and pending requests. Fallback changes apply on failure and preserve successful results. Reconnecting or changing the language pair starts a new session.

Separate worker processes isolate the two directions and status probes. Each pipe has its own session, route, cache and lifetime. Online requests can finish out of order. The session matches each response to its original job and schedules retries under the same concurrency limit. Replacing the route drops its worker job. This avoids blocking the render thread or sharing API keys across endpoints at the cost of extra processes during probes. The worker reuses the existing ureq stack. Redirects and automatic system proxy discovery are disabled. Revisit the process count if profiling on low-memory machines shows excessive overhead.

Run `./tests/check-online.ps1` with the cached dependencies, client fixtures and English/Russian test models from [the build guide](BUILD.md). The contract tests substitute a loopback listener after building the provider request. The x86 tests also launch the embedded worker against temporary local endpoints. No provider account is required. Inspect `target/preview/SAMPTranslator/online.bmp` and `routing.bmp` after the DX9 regression run.

These tests verify request formats, parsing and recovery. They cannot establish account access, model support, translation quality, live region availability or compatibility inside a running client. YandexFree uses the original static iOS client parameters from 1.9 and requires no key or model. Live checks in both directions and the language list succeeded from the development machine. Availability in other networks remains unverified.

### Contract references

- Translation APIs include [Yandex Cloud](https://aistudio.yandex.ru/ru/docs/translate/operations/translate), [DeepL](https://developers.deepl.com/api-reference/translate), [Google Cloud Translation Basic](https://cloud.google.com/translate/docs/reference/rest/v2/translate) and [LibreTranslate](https://docs.libretranslate.com/api/operations/translate/).
- Compatible endpoints include [OpenAI](https://platform.openai.com/docs/api-reference/chat/create), [DeepSeek](https://api-docs.deepseek.com/), [OpenRouter](https://openrouter.ai/docs/api/reference/overview), [Gemini](https://ai.google.dev/gemini-api/docs/openai), [Groq](https://console.groq.com/docs/openai), [Qwen](https://www.alibabacloud.com/help/en/model-studio/compatibility-of-openai-with-dashscope), [Ollama](https://docs.ollama.com/api/openai-compatibility) and [LM Studio](https://lmstudio.ai/docs/developer/openai-compat). Verify the exact model's [structured output support](https://developers.openai.com/api/docs/guides/structured-outputs/) before using strict mode.
