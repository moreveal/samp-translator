# SAMP Translator project instructions

## Public language

Write all public repository material in English. This includes the main README, documentation, release notes, screenshots of the menu, build instructions, contributor guidance, comments, diagnostic output and commit messages. README.ru.md is the Russian counterpart of README.md; keep both player-facing READMEs aligned and link them in the header. Keep translations, test inputs, player dialogue, benchmark evidence and original third-party material in their source languages. Never translate fixtures to satisfy a language check. Answer the user in their language.

## Release naming

Patch releases never change the visual identity. Show only major.minor in the game, menus, notices, badges, screenshots, website, guides and release titles. Every 2.4.x release is SAMP Translator 2.4. Keep SAMPTranslator.asi and SAMPTranslator.zip unchanged as filenames. Use the full major.minor.patch for package metadata, Git tags, download URLs and diagnostic records. See [release policy](docs/RELEASING.md). Identify historical test evidence by build hash or development checkpoint rather than numbered prerelease labels. Do not equate release naming with passing the remaining compatibility checks.

## Build outputs

Keep only the latest verified player files in `dist/` under stable names `SAMPTranslator.asi` and `SAMPTranslator.zip`. Run the DX9 fixture under `target/preview/`. Keep historical builds, test executables, checksums, models, captures, logs and intermediate files under `target/`. Never run the fixture in `dist/`, publish a failed build or clean unrelated files.

## Design and maintenance

- Spend most effort on design. Treat 90% as a heuristic. Compare compatibility, setup, resource usage on low-end PCs, latency, failures and rollback before introducing dependencies. Record the decision, trade-offs, acceptance criteria and reasons to revisit it. Test the riskiest assumption first.
- Minimize long-term maintenance. Prefer stable interfaces, isolated client profiles and no hosted services. Expect failed downloads, damaged files, missing hardware and competing plugins. Preserve a working fallback and test recovery.
- Benchmark GPU improvements on the same samples as CPU. Check cold start, VRAM, downloads and licensing. Keep GPU optional. Never install a system driver or change CUDA globally.
- Separate game evidence from fixture results. Name the build, limits and reproduction steps. Require actual client runs before claiming support. Never send test messages to public servers.

## Player experience

- Before changing a player-facing screen, control, overlay or interaction, read [UI.md](UI.md). Follow its design and verification checklist for the affected states.
- Use natural, specific language. Match the player's intent, tone, form of address and negation. Prefer “Can you pick me up at the station?” over formal or theatrical dialogue. Avoid slogans, canned praise, forced drama, fragmented prose and AI marketing. Give controls clear verbs and errors a reason and recovery action.
- Check feature coverage against docs/REGRESSION.md and the [reference menu](https://www.blast.hk/attachments/148318/). For historical menu wording and Russian labels, consult Git revision `385da1a`. Distinguish incoming text from outgoing chat and dialog replies. Use “Язык сервера”, “Ваш язык”, “Кодировка сервера” and “Ответы в диалоги”.
- Use docs/models.png and docs/draft.png as visual references. Keep the compact dark purple layout, antialiased semibold type, master switch, side-by-side language pickers and swap arrow. Apply changes immediately. Keep progress visible. Avoid clipped labels, oversized buttons and inert controls. Only lists should scroll.
- Keep one settings shortcut, Ctrl + Alt + T. Make every setting accessible by mouse. Keep chat in place. Use ImGui for settings, draft preview and the original on hover.
- Show a live draft under the native input. The arrow moves the final translation into the input for editing. Enter sends the translation, Right Shift + Enter sends the current field unchanged. Never use the clipboard. Only final results for the current revision can be sent. A backend can revise any part of a preview.
- Preserve other plugins' selection, copying, right-click menus and moved chat positions. Observe final geometry. Do not detect peers by name, disable features because of their presence, change, rebuild or distribute Chat++. The translator must also work alone.

## Adapter discovery

- Prefer the lowest shared rendering interface that still exposes the text, its owner and the layout needed for a safe replacement. Trace where several surfaces converge before adding a hook. A new surface using that path should inherit translation without a separate renderer.
- Use higher-level callbacks only for missing evidence such as source encoding, object lifetime, selection or password exclusion. Keep this metadata scoped to the original draw. Preserve the native call when ownership is ambiguous. Never translate unrelated draws on a shared font or draw the same text twice.
- Test each shared path with multiple sources, translation on and off, and an unrelated draw that must pass through unchanged. Document which information a lower layer loses before adding a surface-specific exception.
- Gate each capability only on interfaces and layout invariants it actually uses. Never require an unrelated export, filename, launcher, version string or reference digest as a discovery shortcut. A missing optional interface must leave independent capabilities available. Cover the missing optional signal in regression tests.
- Reject ambiguous or incompatible matches for the affected operation. Record which essential check failed without logging player text.

## Native text and translation

- Treat repairs to generated text as an architectural defect. No phrase dictionaries, server-specific rules, regex fixes, placeholder repair or inserting markup by position. Keep UI localization separate from translation. Only the chosen model translates natural language. Keep benchmark examples out of production logic. Require measured improvements on independent data.
- Preserve original bytes, server encoding and document structure. Represent colors, tabs, line breaks, commands, names, numbers and navigation keys as typed elements. Transfer styles with model alignment. Keep the original accessible when a result cannot be represented safely.
- Carry authored case and terminal punctuation in the shared presentation layer. Address other unwanted tokens in the decoder. Test both authored and invented leading dashes. Never infer command arguments or read passwords. Respect server constraints and network behavior.
- Check Pears Git UTF-8 bytes separately from CP1251 checkout bytes. Use crates/samp-text/tests/fixtures for regression cases. Validate each setting and surface with translation on and off.

## Structural analysis

- Analyze document boundaries and changes without game-specific entity types. Never infer identity, authorship, channel, recipient or intent from a name, case, underscore, color, position, pattern or player list. Only trusted client metadata can establish conversation context.
- Track variability separately from translation behavior. A constant can require translation. A changing value can span several words. Treat each unseen value as unknown. Use model alignment to establish correspondences across reorderings. Preserve the full translation path when independence or grammar is uncertain.
- Keep observations bounded, local and session-scoped. Never let a hypothesis change input, delivery, global language settings or trigger a download.
