# One private R3-1 test session

SAMP-23 · SAMP Translator 2.0 development checkpoint · SA-MP 0.3.7 R3-1 · Windows x64

The reference ASI is `dist/SAMPTranslator.asi` from `dist/SAMPTranslator.zip`. Record the file hash before starting. For SAMP-32, capture the detected client profile in startup.log before checking any surface. The reference SHA-256 is `746FC0732E8E2041F48728C0844071ABBBAA9681D4E421D02FAFE86EB7578CC5`. Use the actual hash in reports if testing a newer build.

## Prepare the private server

In PowerShell 7 from the repository root, point ServerRoot at your local open.mp folder with qawno. Keep the terminal open. Press Enter there to stop the server when finished.

    Get-FileHash dist/SAMPTranslator.asi
    ./tests/loopback/run.ps1 -ServerRoot E:/GitHub/Pears-Samp -Port 17777 -Serve

For the profile check, run the same command in a second terminal with **17778**. The first server is A and the second is B. Use only **127.0.0.1**. The terminal prints the folder containing `log.txt`. Never use these commands or send test messages on a public server.

Use your own disposable R3-1 setup with an ASI loader and one copy of the test ASI. Start with standard chat. If you already have a separate setup with moved chat, repeat the chat and input checks there without changing the other plugin. A second local player is useful for observing bubbles. Mark unavailable setups as untested.

## At spawn

Open **Ctrl + Alt + T**. Enable translation, select Russian as the server language, English as your language and On CPU. Wait for several distinct Cyrillic messages and check the log for code page 1251. Enable chat, original on hover, dialogs, bubbles, 3D labels and On-screen text. Allow the language packs to finish downloading.

| Screen and tasks | Action and expected result | If it fails, capture |
| --- | --- | --- |
| Settings · SAMP-5, 28, 29 | Check the centered 2.0 badge, by moreveal credit and interface flags. Open each language list. Scroll both ways away from the ends without clicking. Rows move and the selection stays put. Close the list. Hover over the translated spawn line outside the panel. Chat stays visible and the original retains its colors. Repeat at a small resolution. | Video with the pointer, resolution and the wheel or hover entries in startup.log. |
| Replacement chat · SAMP-35 | With the room UI loaded before joining, receive a plain line, a repeated line and a colored line. Scroll back, change the target language, then disable translation. Check the same messages in place, hover and copy the originals and open a context menu. Confirm linked items remain clickable. Repeat the input checks below in the room editor with a second private player. | Record the host build and startup.log room capabilities, text drawn, translation drawn, editor active, edit applied and translated submit. Compare the recipient's text, channel and count against the draft. |
| Chat · SAMP-1, 4, 5, 15, 19 | Compare the colored disagreement at spawn with its original. Check whether highlighting follows the negation. Run `/burst`, scroll history, cycle F7 and return. Toggle translation off and on. Look for clipped, doubled or overlapping rows. Repeat hover, selection, copying and right click with moved chat. | Original and translated screenshots at the same scroll position, font size and chat position. |
| Load and bubbles · SAMP-12, 14 | Run `/burst` then `/say`. The latter posts the same sentence to chat and a short bubble. Have the other player watch within 40 units. Check both originals and the order of the messages. The bubble should expire after about 1.5 seconds without reappearing. Check that the language settings stayed put. | A short recording on the receiving side with the chat and speaker in view. |
| 3D labels · SAMP-6, 8, 9, 16 | Turn around, walk toward the 48 labels and watch the countdown for a minute. Check nearby labels first, changing digits and missing or stale text. Run `/reuse` once. The cash desk should become a pharmacy, with no old translation returning. | Before and after shots, approximate wait and the **Label replacement** log line. |

## Input and dialogs

Use harmless test text only. Turn on **My chat messages** and **Dialog replies** separately. Leave the password field empty.

| Screen and tasks | Action and expected result | If it fails, capture |
| --- | --- | --- |
| Chat input · SAMP-4, 5, 11, 14, 29, 30 | Type “Meet me at the station”, then change the destination before the draft settles. Toggle settings during typing. The draft stays visible and nothing sends. Wait for the final translation and press Enter once. Verify one translated message on the receiving side. Repeat with Right Shift + Enter for one unchanged message. Then use the up arrow, edit and send once. Repeat with moved chat. | Video of the field, draft, pressed key and received message count. |
| Dialogs · SAMP-2, 3, 4 | Open `/d0` for a message, `/d1` for input, `/d2` for a list, `/d3` for an empty password, `/d4` for columns and `/d5` for columns with a header. Compare on and off. Check the empty middle cell, prices, row selection and both buttons. Switch between INPUT and PASSWORD and verify that no draft carries over. | Screenshot and one **Dialog** log line with dialog ID, button and row per action. |
| Reply · SAMP-3, 5, 14 | In `/d1`, try a short reply with translation disabled, enabled and bypassed with Right Shift + Enter. Confirm once each. Cancel a fourth attempt. The log should show one response per action. In `/d3` no draft should appear. | Record the draft and response counts. The fixture does not log the reply text, so counts alone cannot prove its contents. |

### Player menu with commands

Open `/commands` (dialog 12, LIST) and `/commandtable` (dialog 14, TABLIST). Both send the same 36 rows without a header. The first 18 reproduce the visible rows in the reported menu. The remaining rows are synthetic scroll targets. Run each with translation off and then on. Compare each style against its own original.

1. Check the title, buttons and **row text** independently. The reported failure translated the title and buttons while leaving the entire list in Russian. Wait for the first visible rows to settle, scroll to the end and back, then reopen. Check that the orange and green entries and the gray command captions translate.
2. Check the SIM card and automatic vehicle locking rows. The green `[ On ]` and red `[ Off ]` indicators must stay on the correct rows. Check command spelling, brackets, colors, tab stops, long captions and the selection highlight. A row without a second field must not borrow a value from a neighbor.
3. Select `/stats`, `/skill` and the last row `/report` on separate visits. Expect one **Dialog** log entry per selection with button 1 and zero-based row 14, 15 or 35 respectively. The fixture only records the selection. It never executes a listed command. Reopen, cancel with button 0 and immediately open the other style. Check for late rows from the previous window.

Capture the top and bottom of both lists, the dialog IDs and response lines. Record any untranslated caption separately from any changed command or indicator.

## Object text

Restart the loopback fixture after updating the Pawn script. Check for **Object material ready** in the server log and **Object text adapter active** in the client's startup.log. Choose Russian → English on the Windows-1251 fixture. Face north at spawn and walk around the wall panels if their back faces are visible.

1. Look for the blue station panel with **24** on its own line. It already exists when the client joins. Run `/signs` to restore it and create a purple pharmacy panel for your player. A second player sees only the shared panel until they also run the command.
2. Enable **Object text** with **3D labels** off. Check both panels for one copy of each translation, centered text, unchanged colors and the original number. Disable **Object text** while facing the panels. The originals should return immediately without a new server command. Reverse the switches to check nearby labels independently.
3. Re-enable **Object text**. Run `/signs` followed quickly by `/signupdate` and `/signreuse`. Expect the public sign to change to the airport with **42** and the private sign to change to the hospital. Check the old and new object IDs in the server log. Record actual ID reuse separately. No late station or pharmacy translation should replace either sign.
4. Run `/signplain`. The shared wall now has a regular tinted material. It must stay free of text through a translation toggle. The private sign should keep working. Run `/signs` to restore both signs. Move out of drawing range and back, then change resolution and return. Check for missing textures, stale translations or changes to surrounding objects.

Record each client's profile, plugin hash, screenshots with translation off and on, and any adapter failure reason. DX9 case 50 uses simulated object slots and translation replies. It checks the texture cache and a device reset separately from the live client.

## Native displays and reconnect

Restart the local fixture after updating the Pawn source. An existing server keeps the old commands. No spectator mode is required by [ShowMenuForPlayer](https://open.mp/docs/scripting/functions/ShowMenuForPlayer). The [GameText style reference](https://open.mp/docs/scripting/resources/gametextstyles) lists suppression for style 0 and timing exceptions for 1 and 5. It does not guarantee simultaneous display of 3 and 4.

These native display checks establish a baseline. The [offline presentation tests](glyphs.md#fixture-coverage-and-integration-limits) exercise the decoder, model and late replies. For TextDraw, check startup.log for the active font bridge and bindings. Also record the GameText and classic menu activation lines. Check each screen with translation enabled and disabled.

| Screen and tasks | Action and expected result | If it fails, capture |
| --- | --- | --- |
| TextDraw · SAMP-20 | With RU→EN enabled, use `/draw` and click both fields. Reopen with `/draw`. Run `/glyph` and then `/bind`. Expect one red Tea per field at the original scale, with the current sprint binding after `/bind`. Check proportional spacing above and fixed spacing below. Verify that wider translations stay translated and record any overlap or clipping. Rebind sprint while visible and restore it afterwards. Toggle translation off and on. Run `/change`, then `/hide`. Check the sprint key, TAXI line break, personal OK, click targets and complete disappearance. | Before and after images and **Global click** or **Player click** IDs. |
| On-screen text | Turn off only this switch. Check the original TextDraw, GameText and menu fields. Chat, dialog text and 3D labels keep their previous settings. Turn it back on and reopen settings. | Capture the switch and both states. |
| Stock fonts | Run `/utf8` to emit twelve distinct UTF-8 chat samples before the Russian and Korean TextDraws. Check for confirmed page 65001. Check one source language at a time with English as target. Use `/latin` and EN→RU with a SanLtd-compatible font. Check Cyrillic rendering and line fit. EN→KO must retain the original English for unsupported Hangul. Run `/burst` with fresh Windows-1251 messages and return to RU→EN. Use a fresh session if the same burst has already been observed. | Capture the native and translated views, encoding and language pair. |
| GameText · SAMP-21 | Run `/game3` alone (red Tea, 5 s). After expiry run `/game4` alone (green Discount, 7 s). Compare to translation off. Then use `/gameglyph` and within 5 s run `/game`. The two-line replacement in style 3 lasts about 1.2 s. Check style 4 wherever the client keeps it visible. No replay or color mixing. | Record the GameText startup line, client build and video of each style, including expiry. |
| Classic menu · SAMP-22 | Spawn normally. After closing dialogs, run `/minimenu` for Test with One and Two. Exit and use `/market` or `/menu`. Expect a server receipt. Check both columns and 12 items. Item 2 is disabled and Item 3 has no price. Check the translations for tea and discount on row index 10. Select that row, reopen and exit. | Save the receipt and **Menu 1 request** or **Menu 2 request** and the startup.log display stages even if no window appears. Screenshots before and after translation, **Selected row** and **Menu exit** log entries. |
| Reset · SAMP-5, 27, 28, 29 | With chat and settings visible, Alt+Tab out and back. Change resolution and return. Reopen a language list and a dialog. Check the cursor, scrolling, text and one copy of each surface. | Resolution before and after, display mode, video and startup.log. |
| Reconnect · SAMP-7, 8, 19 | Leave A during a burst. Use a different encoding on server B. Choose its language, then change your language to a third language. Return to A. Its Russian language and provisional Windows-1251 decoder should return with the new player language. Check reconfirmation on fresh traffic. Check for late rows from B. Repeat after restarting if possible. | Port order, settings on A/B/A and any stale rows. |
| Exit · SAMP-5, 24 | Close GTA normally. Check that its translation workers exit. Stop the fixture terminals with Enter. | Time to exit and remaining runtime process names and paths. |

Send the build hash, task number, steps, expected and actual behavior, and the indicated evidence. Hide private data. Use `SAMPTranslator/startup.log` beside the game or under `%LOCALAPPDATA%/SAMPTranslator`.

## Evidence limits

The [fixture](../tests/loopback/translator.pwn) compiled, bound only to 127.0.0.1 on port 17777 and released that port. No player connected. The [automated checks](VALIDATION.md) measure fixture work. Actual frame times, physical input, device resets, network delivery and other plugins require the game. The stock fixture cannot prove all Unicode encodings or custom GTA font mappings. Do not join messages or bypass server limits to simulate these cases.

## Room adapter checks

On the private fixture only, type `/do Andrew was ...` and an arbitrary mixed-case command with a numeric argument and a sentence. Check the full line in the preview and after the edit arrow. Test Enter, Right Shift + Enter, a manual edit and a command name change while a result is pending. Check that the host receives the current line once with its original command word. Repeat with outgoing translation off. Leave password fields empty.

Run `/room` on the private fixture. Compare both copies of each colored line before and after a target language change. Check that the count is gold and the words after it are blue. Return to Russian server language and English player language. Type “Where is the airport?” for each attempt. Wait for the final draft and use Enter, then repeat with Right Shift + Enter. On the third attempt, transfer the translation to the field, edit it to “Где аэропорт 42?” and press Enter. Check the recipient and three numbered room receipts in the server log. Expect the model result, the unchanged English source and the edited text in order. The fixture recognizes “А где же аэропорт?” from the local CPU test. A different model may produce a different translation. Compare any “other” receipt against the actual preview at the recipient. Repeat with Enter during draft generation. No extra receipts should appear. Use only disposable test messages.

The adapter identifies UI operations through field access, call relationships and verified virtual method pairs. It does not need an API export, a particular filename, SAMPFUNCS or a launcher. A modified implementation can leave a single operation unavailable. See the adapter discovery rule in AGENTS.md.

To check font refresh, let the replacement chat finish loading before enabling translation. For a restricted character set look for RoomFontRefreshRequested and RoomFontRangesSubmitted in startup.log. On a version already covering the requested ranges, expect RoomFontNativeCoverage with no initial font hooks or refresh. Change to a script outside its ranges and back. Verify the original font and metrics after returning. Events are logged once per session, so use a fresh session to check native startup. Change the chat font while playing. Use a face that includes Čč Ćć Đđ Šš Žž, then one that lacks Č, and switch back. Verify the selected design, outline, icons, line widths, selection and copy action. Test changing the player language and resetting the DX9 device. With the built-in font expect RoomDefaultFontSupplement when a suitable Windows font is available. Verify the previously missing Čč, Ćć and Đđ alongside Šš and Žž. With a custom face the host keeps that choice even if a glyph is missing. A request or a submitted range list alone does not demonstrate a successful texture upload.

Turn **On-screen text** off and on with the room settings open. Check the font dropdown preview and options, the captions next to numeric fields, buttons, sliders and checkboxes. Compare the task row including its icon, number and progress. Check the tabs flag in startup.log. Open multiple rooms, including one with a long title and an unread count. Check that the selected and inactive titles resize, numbers and icons stay intact, and clicking both ends of each label or pressing Tab selects the correct room. Toggle **On-screen text** with the input open and verify the draft stays unchanged. Watch RoomControlObserved and RoomControlDrawn. Verify that edits, selected indices, IDs, clicks, chat text and unrelated draws remain independent. Check long labels at both font sizes. Collect the startup line reporting list values, status rows and field captions separately.

The chat room capabilities line in startup.log combines five values. Add 1 for plain message drawing, 2 for draft preview, 4 for transferring a draft to the editor, 8 for translated submit and 16 for inline text in composite rows. A value of 0x1f means all five paths were installed. Confirm the corresponding events and visual behavior separately. Hover currently assumes an 18-pixel row. Check small and large fonts. Oversize translated drafts stay in the editor without automatic splitting.

On the private fixture, compare a plain row and a row containing an icon, text and a clickable control. Test shorter and longer translations, then turn translation off. Check the icon, timestamp, original on hover, selection and click target after each change. The parent owns the timestamp and positions each child using the previous child's returned width. The font call alone loses that ownership and advance. Translate only verified text children during their own parent draw. Leave all controls on their native path. If either inline method is unavailable, the composite row stays original and plain rows still work.

Check the world text adapter separately. In startup.log, 0x4 means bubbles, 0x8 means labels and 0xc means both. These bits describe the replacement renderer only. Native client paths can also provide either feature. On the replacement renderer, look for WorldBubbleDrawn and WorldLabelDrawn after the first translated draws. Check plain and boxed lines, centering, line spacing and unrelated player information. Turn each switch off separately and compare the originals.

The [optional adapter tests](BUILD.md) check callback creation and removal, missing exports, changed virtual methods, shifted code, ambiguous renderers and individual owner failures. The activation test attaches callbacks in a disposable process without executing host code. The DX9 check uses fixture callbacks, local models and a mock recipient. Neither test establishes live compatibility.


### Recorded room evidence

At the tab checkpoint, the screenshot from the earlier adapter showed a translated task and untranslated room titles. The two offline images E5D6C9F6 and D135A5CD both use direct font measurement for those titles. The isolated attachment test checks the newer image. The offline RU to EN fixture uses three titles. Live sizing and clicks still need a private-client check.

At the room UI checkpoint, the mapped E5D6C9F6 image and the D135A5CD plugin used different compiler layouts. E5D6C9F6 inlined the ID splitter, short text draw and atlas reset. D135A5CD factored them out. Both exposed the verified UI and font paths in offline tests. In the earlier 7CC94820 session, font range submission alone could not supply glyphs absent from the embedded font. Inspection of both D135A5CD embedded faces confirmed missing Čč, Ćć and Đđ. No live in-game result is claimed for the supplement or UI paths.

At the font range checkpoint, inert attachment on D135A5CD found four text registrations for regular and outlined faces, including custom fonts. On a private copy, changing the range header or the instruction clearing the refresh request disabled font extension discovery while all nine room methods remained available. A separate ImGui fixture built atlases with the default face, Segoe UI and the default face again. Segoe UI supplied 22 tested Serbian letters. The default face still lacked Č and no extra face was added. Neither test runs the host's live renderer.

On R3 with DD1FF2AF and room D135A5CD, a player log recorded room 0x1f, world 0xc and room text drawn. The saved profile had translation paused with both world switches off. There was no translated draw event. TextDraw separately reported a layout mismatch.

Build C62F00C9 passed isolated activation on D135A5CD with room 0x1f and world 0xc, plus layout checks on E5D6C9F6. On DX9, clicking the header action and both world controls resumed chat translation from the paused profile. The offline RU to EN test translated two connection notices, a bubble and a label through the UTF-8 callbacks with a Windows-1251 server profile. Modified TextDraw fixtures passed on all four stock clients and 2F67BBEB. Verify the actual TextDraw status and translated draw events in a private game before claiming live coverage.

The DD1FF2AF build verified all nine room methods and both world sources on the E5D6C9F6 mapped image and the D135A5CD plugin. Isolated activation on D135A5CD reported room 0x1f and world 0xc. The previous renderer used separate paths. The newer renderer used one shared owner for bubbles and labels. Object material discovery also passed on client 2F67BBEB and the four stock client images. The DX9 fixture captured both unavailable controls with their tooltips. These checks cover discovery, attachment and fixture behavior. In-game drawing and submission on D135A5CD still require a private session.

With Translator 516916EA and room E5D6C9F6, two untranslated rows in the running client each contained a text child and a separate phone control. The previous adapter skipped any nonempty child list. This observation establishes the original failure only. Repeat the composite checks above in a client with the updated adapter.

The owner confirmed manual testing and in-place translations on R3 at 2560×1440 with Translator A168A925 and room build E5D6C9F6 (SHA-256 prefixes). The log independently recorded room translation drawing, an active room editor, the preview alongside settings, translated submit and an original at EndScene. All available room binaries had the same digest. This observation covers one distinct room build.

The later E7352F68 package passed the isolated DX9 dispatch cases for translation, original, edited text, commands and an expired edit revision. The offline worker translated the same Russian source to English, Korean and English again. Repeated presentation requests used the current result. The recipient counts in these checks came from the fixture, not a connected game client.
