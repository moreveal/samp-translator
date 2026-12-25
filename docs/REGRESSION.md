# Regression checklist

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
| 1.6–1.9 | Update labels in place, expire bubbles, invalidate stale translations on language change and display Korean on a Cyrillic system. | b6bcaf9, e6ff504, ae14ca5. Run visible_work_and_eviction, settings_round_trip and korean_and_outgoing_limits. |

## Translation decisions

- SAMP-1, 2, 3, 4 and 15 require measured glyph positions and verified source-to-target relationships. Check all six dialog styles, adjacent empty cells, Korean grapheme clusters, 143/144/145 boundaries, one timestamp and a single history entry. Password fields must never enter the translator.
- SAMP-5, 6, 9, 13, 14, 16 and 17 use a shared per-route cache. The Firefox fixture changes time, price and score, then reuses a roleplay message across surfaces. Check that the model revision stays unchanged. Never infer identity from a prefix alone.
- The surface queue prioritizes dialogs over bubbles and labels. Entries unseen for 750 ms expire. Test low frame rates and rapid ID reuse. Cache limits are 256 surface results and 1024 fragments per service. Check p95, frame cost and session invalidation separately.
- SAMP-7, 8, 10 and 12 require server and author isolation. Test two ports on the same host, an unknown endpoint, malformed storage and a read-only directory. An incoming message must never trigger a model download. Test mixed scripts and short replies without changing the configured direction.
- SAMP-11. The client adapter exposes command text without trusted argument schemas. Pass all commands through unchanged, even if they look familiar. Never send test commands to public servers.
- SAMP-18. A decoder score alone cannot verify meaning. Before exposing any advisory require at least 90% precision and 70% recall of serious mistakes, with at most 2% false alerts on correct messages per route and model. No validated confidence signal is available. Keep the ordinary original tooltip.

## Plugin compatibility

Prefer the input frame callback so other plugins can attach to both chat functions. This assumes the client font still receives the text. If the input callback is occupied, use an available chat draw callback. Check both loading orders, F7, shifted rows, hover, selection, right-click menus and Alt+Tab with the settings open. Avoid dependencies on specific plugin names.
