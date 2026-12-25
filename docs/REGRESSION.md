# Regression checklist

Start with the [one-session R3-1 player checklist](R3-SESSION.md). It groups the private server commands, expected behavior and evidence by screen.

The author supplied the surviving notes for 1.1–1.5. Later examples come from Git history. The original 1.0 and complete 1.6–1.9 change lists are unavailable. Record fixture and live results separately.

| Release | Expected behavior | Evidence or test |
| --- | --- | --- |
| 1.1 | Typing invalidates an older draft. Enter sends one translation and Alt+Enter sends the original. | opt_in_and_input_validation, st_check_editor. Check delivery on a private server. |
| 1.1 | Empty responses, control bytes, unexpected commands and generated tags cannot replace the original. | lexical_digits_do_not_authorize_unrelated_numbers. Interrupt the worker during typing. |
| 1.1 | Romanian works in both directions with English. | offline_routes_and_exit checks an airport question. |
| 1.2 | Keep commands unchanged including leading spaces and different argument orders. Preserve commands inside prose. | opt_in_and_input_validation, offline_routes_and_exit and the DX9 /shop case. |
| 1.3 | Automatic script updates were retired at the author's request. | Commit 385da1a. Model downloads must leave the ASI untouched. |
| 1.4 | Local inference supersedes HTTP redirects. | Test an offline cold start with installed models. |
| 1.4 | Show tooltips on hover for the master switch, language swap and model controls. | Check all three UI languages manually. |
| 1.5 | A managed worker replaces the external server. | offline_routes_and_exit and shutdown with the game. |
| 1.5 | Timer and price changes preserve colors, tabs, line breaks and fresh numbers. | offline_routes_and_exit and pears_preserves_all_bytes_and_fields. Check pixel geometry in game. |
| 1.6 | Preserve language choices and handle missing localization files. | Git b7cfdd1. The native menu has compiled labels. Run settings_round_trip and separate_profiles. |
| 1.7 | Skip whitespace and numeric fields, keep commands and parameters intact, and gate dialog replies on INPUT. | Git df9b4ad. Run protected_commands_do_not_reach_the_engine, opt_in_and_input_validation and st_check_editor. |
| 1.8 | Retain INPUT gating and handle translation service failure without changing the original. | Git 60d5623. External API discovery was retired. Test interrupted_worker_extraction and stop the worker while typing in a private fixture. |
| 1.9 | Preserve tabs, commands, colors, navigation keys, Korean and edited drafts. | Git 385da1a and ae14ca5. Run offline_routes_and_exit, korean_and_outgoing_limits, menu_key_is_literal and DX9 --check. |
| 1.9 | Handle label replacement, expiring bubbles, language changes and shared translations. | Git b6bcaf9 and e6ff504. Run background_share_reuse_and_cancellation, subscribers_expire_independently, separate_profiles and the private /reuse and /say cases. |

The oldest surviving Lua revision e99dbb1 identifies itself as 1.1. These scenarios reconstruct observable behavior from source revisions. A complete author changelog is still needed to claim exhaustive coverage. See [fixture evidence and the loopback procedure](VALIDATION.md).

## Translation decisions

- SAMP-1, 2, 3, 4 and 15 require measured glyph positions and verified source-to-target relationships. Check all six dialog styles, adjacent empty cells, Korean grapheme clusters, 143/144/145 boundaries, one timestamp and a single history entry. Password fields must never enter the translator.
- SAMP-5, 6, 9, 13, 14, 16 and 17 use a shared per-route cache. The Firefox fixture changes time, price and score, then reuses a roleplay message across surfaces. Check that the model revision stays unchanged. Never infer identity from a prefix alone.
- The surface queue prioritizes dialogs over bubbles and labels. Draw-only entries unseen for 750 ms expire. R3-1 pool subscriptions last until removal, replacement or reset. Test low frame rates and rapid ID reuse. Cache limits are 256 surface results and 1024 fragments per service. Check p95, frame cost and session invalidation separately.
- SAMP-7, 8, 10 and 12 require server and author isolation. Test two ports on the same host, an unknown endpoint, malformed storage and a read-only directory. An incoming message must never trigger a model download. Test mixed scripts and short replies without changing the configured direction.
- SAMP-11. The client adapter exposes command text without trusted argument schemas. Pass all commands through unchanged, even if they look familiar. Never send test commands to public servers.
- SAMP-18. A decoder score alone cannot verify meaning. Before exposing any advisory require at least 90% precision and 70% recall of serious mistakes, with at most 2% false alerts on correct messages per route and model. No validated confidence signal is available. Keep the ordinary original tooltip.

## Plugin compatibility

Prefer the input frame callback so other plugins can attach to both chat functions. This assumes the client font still receives the text. If the input callback is occupied, use an available chat draw callback. Check both loading orders, F7, shifted rows, hover, selection, right-click menus and Alt+Tab with the settings open. Avoid dependencies on specific plugin names.

## Settings over gameplay

Use a private R3-1 session. Keep a chat row visible outside the panel. Enable original hover, move over that row with settings open and compare the colors. Open each language picker and scroll down and up without selecting a new language. One notch moves three rows away from the bounds. Confirm neither selection changes. With an active outgoing draft, toggle the menu. Verify the draft remains visible, the menu receives clicks and no queued send takes place. Repeat at a small resolution and after Alt+Tab.

The hidden DX9 run saves languages.bmp, your-language.bmp, menu-original.bmp and menu-draft.bmp in target/preview/SAMPTranslator. It simulates messages and checks the actual scroll offset. Physical wheel delivery in a game remains a separate check. For diagnosis inspect startup.log for the first wheel, scroll, draft and original alongside settings events. These markers contain no message text.
