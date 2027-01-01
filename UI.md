# SAMP Translator interface guide

Use this guide when adding or changing settings, dialogs, lists, drafts, tooltips and in-game overlays. Players should be able to finish the task quickly and return to the game with the same input, focus and chat position.

## Start with the existing screens

| Reference | What to reuse |
| --- | --- |
| [Connections](docs/models.png) and [configured services](docs/connections.png) | Compact panel, back button, heading, aligned controls, paired choices and spacing |
| [Service editor](docs/connection.png) and [setup](docs/setup.png) | Field labels, grouping, feedback and action placement |
| [Draft](docs/draft.png) | Position under native input, emphasis, shortcut hints and edit arrow |
| [Dictionary](crates/asi/native/menu/dictionary.inl) and [shared drawing helpers](crates/asi/native/menu/dictionary_style.inl) | Search, category headers, list rows, action icons, tooltips, empty states and confirmations |
| [Main menu](crates/asi/native/menu/ui.cpp) and [fonts](crates/asi/native/menu/fonts.inl) | Language pickers, switches, navigation, icon glyphs, fonts and input ownership |

Check feature coverage against [regression scenarios](docs/REGRESSION.md) and the [historical menu](https://www.blast.hk/attachments/148318/). For historical wording, inspect `385da1a:languages/Russian.lang` and `385da1a:samp-translator.lua`. Current terminology comes from [AGENTS.md](AGENTS.md).

Before coding, identify the player's main action, the nearest existing screen and the smallest viewport it must fit. Sketch the populated state with real-length localized labels. Decide what stays fixed, what scrolls, what happens on a click and how to get back. Check the hardest case first.

## Layout and visual style

- Keep the compact dark purple ImGui design. Use the existing antialiased semibold font, glyphs, rounded corners, dark surfaces and subtle borders. Reuse shared helpers and palette values. Keep patch releases visually consistent.
- Use a clear reading order. Place navigation and title at the top, the primary task immediately below, and secondary information near the control it explains. Keep storage statistics and diagnostics subordinate to player actions.
- Align the left edges of labels, the right edges of switches and the centers of icons. Measure text in the actual font. Reserve space for counts, scrollbars, translated labels and action buttons before laying out content.
- Give the main action the strongest emphasis. Use lavender for selection and navigation, subdued text for supporting details and red for destructive actions or errors. Pair color with text or a recognizable symbol.
- Match nearby controls in height, padding and corner radius. Avoid oversized buttons, repeated headings, decorative cards around every row and large unused areas. Keep hit regions large enough to click without touching a neighboring action.
- Fit the available viewport. Only lists scroll. Keep navigation, search, progress and the active confirmation reachable. Move secondary tasks into a separate view when space runs out. Keep popups and tooltips on screen near every edge.
- Keep the master switch visible on the main screen. Place server and player language pickers side by side with a swap arrow. Preserve separate controls for incoming text, outgoing chat and dialog replies.

## Choose the right control

| Player intent | Control and behavior |
| --- | --- |
| Turn a feature on or off | Labeled switch. Apply immediately and show the actual state. |
| Select one persistent value | Picker showing the selected value. Scrolling and hovering preserve the selection. |
| Open another screen | Navigation row with a short title, recognizable icon and right arrow. Provide a visible way back. |
| Search, compare or manage many items | Dedicated list with fixed search, clear search, useful row labels and separate actions. |
| Run an operation | Verb or familiar icon with a localized tooltip. Show progress, success or a recoverable error. |
| Delete a record or clear a collection | Identify the item and scope. Require deliberate confirmation. Keep Cancel where a repeated click would land. |

Do not hide an operation such as **Translate again** behind a value picker. In a translation list, show the original and translation together when available. Distinguish recent, saved and unavailable data. Keep inspection local. A click to inspect or scroll must never send a request, edit a message or spend tokens.

### Lists and editors

- Keep search and filters available while scrolling. Preserve the query and scroll position when returning from an item. Reset the offset for a new search. Distinguish loading, an empty collection, no matches and failure.
- Use a stable record identity for selection and confirmation. A refresh, reorder, reconnect or server switch must never redirect an action to another record. Cancel a stale action safely.
- Give each row action its own hit area. Editing, retrying or deleting must never also activate the row. Keep destructive controls visually separate. Offer full text on hover or in details for long content. Never clip a control label or silently lose meaningful text.
- Display player text literally, including percent signs and ImGui ID markers. Use unformatted text and independent widget IDs. Keep long, mixed-script text legible. Include visible glyphs in the atlas.
- Keep saved manual edits intact. Explain the scope before applying a bulk operation. Cancellation and failure preserve the last working data. A late reply cannot restore a deleted record or overwrite a newer edit.

## Interaction and feedback

- Keep **Ctrl + Alt + T** as the only settings shortcut. Make every setting reachable with the mouse. Back and Escape cancel the innermost confirmation or return one level. Keep the parent view intact.
- Route typing, clicks and wheel input to the active control only. Keep the game and other plugins from receiving a duplicate action. Use the existing wheel path. Language lists move three rows per notch away from their bounds.
- Make hover, focus, selection, pressed and disabled states distinguishable. Use localized tooltips for icons and explain unavailable actions. Remove inert controls. Show the consequence of extra downloads, storage, network use or token costs before opt-in.
- Show progress while work continues. Do disk, network and model work off the render thread. Bound list data and background work. Keep the main translation usable while optional work finishes or fails.
- State what failed and how to recover. Keep working controls usable when a separate capability fails. Report success only when the operation has actually been accepted or saved.

## Chat, drafts and overlays

- Keep chat in place. Use ImGui for settings, drafts and original text on hover. Respect final native geometry, including moved chat, replacement fonts and other plugins' selection, copying and context menus. Support the translator running alone. Never identify peers by name or modify Chat++.
- Keep the chat draft directly below the native field. Place dialog drafts outside the panel, below the buttons or above the title when space is tight. The arrow places the final translation in the field for editing. **Enter** sends the translation. **Right Shift + Enter** sends the current field unchanged. Never use the clipboard.
- Only the final answer for the current input revision may be sent. A preview may change anywhere. Opening settings, switching services, losing focus or receiving a stale reply must never submit a message. Never read passwords.
- Show original text on hover without taking focus. Follow the pointer, flip near screen edges and dismiss on scroll. Keep visible drafts and original text available with settings open.
- Preserve authored case, punctuation, styles, colors, commands, names, numbers, tabs, line breaks and navigation keys. Keep the original accessible when layout or ownership is uncertain. Draw each owned element once. Keep unrelated native draws untouched.

## Wording and localization

Use short, natural verbs and concrete nouns. Write for the player. Keep internal identifiers, model protocol terms and raw errors out of labels. Preserve tone, negation and form of address. Keep interface localization separate from machine translation.

| English | Russian |
| --- | --- |
| Server language | Язык сервера |
| Your language | Ваш язык |
| Server encoding | Кодировка сервера |
| Dialog replies | Ответы в диалоги |

Provide Russian, English, Ukrainian and Chinese strings through the existing localization path. Check long labels, fallback glyphs and mixed scripts. Public documentation and menu screenshots use English. Keep both player READMEs aligned. Preserve fixture languages. Display only major.minor in the interface and public visuals.

## Before calling a screen finished

- [ ] Compare native captures against the references at normal and small sizes. Inspect populated, empty, long-text, loading, error and confirmation states where applicable. Open every new popup and picker.
- [ ] Exercise mouse, keyboard, wheel, Back, Escape, cancellation and repeated clicks. Check that adjacent controls cannot fire together. Verify immediate changes, persistence, reconnect and server isolation.
- [ ] Check the supported UI languages, mixed glyphs, long content, disabled features and translation on and off. Check overlays with native input, chat and dialogs.
- [ ] Add or update the relevant [DX9 cases](docs/REGRESSION.md). Run the fixture under `target/preview/` and inspect actual rendered pixels. Keep intermediate captures and logs under `target/`. Never run it in `dist/`.
- [ ] Test reset, lost focus, Alt+Tab, moved chat and competing overlays where affected. Preserve rendering on the final screen and avoid drawing settings into cached game textures.
- [ ] Report fixture results separately from game measurements. Name the build, scenarios, limits and unverified behavior. Use private client runs for compatibility claims. Never send test messages to public servers.
