# SAMP Translator 2.2 site

From the repository root, use Node.js 24 and run

```sh
node site/build.mjs --serve
```

Open [the local preview](http://127.0.0.1:4173/samp-translator/). The page uses the browser locale and falls back to English. A manual selection sets `?lang=ru`, `?lang=en`, `?lang=es`, `?lang=de` or `?lang=fr` for that URL. Set `PORT` to change the loopback port. Rerun `node site/build.mjs` after edits, then refresh.

## Static build

- The only site source directory is `site/`. No package install, API key or application server is needed. The first build needs internet access to obtain the pinned browsermt worker and any missing Firefox files. Subsequent builds reuse hash-checked files in `target/site-engine/cache/`.
- [Publish GitHub Pages](../.github/workflows/pages.yml) runs on pushes to `main` that change the site, the workflow, the model manifest, the two settings screenshots or the third-party notices. To rebuild manually, run the workflow on `main` in Actions.
- The workflow caches verified translation assets on the runner and uploads only the generated `target/pages/` directory as a Pages artifact. The [public site](https://moreveal.github.io/samp-translator/) uses relative paths and loads WebAssembly over HTTPS. Keep build output and the model cache out of Git.
- The site uses the same Firefox records as the plugin in `crates/worker/models.txt`. The build verifies SHA-256, decompresses Zstandard with Node and stores gzip streams in hash-named `.bin` files. Serve those files as ordinary binary data. The browser handles the inner gzip stream. Worker and model sources, notices and font licenses ship in `engine/NOTICE.txt`.

## Browser translation

The static output is about 187 MB with all eight model directions. Keeping the packs with the site avoids a translation service, third-party browser requests and cross-origin model failures. Revisit this choice if Pages traffic or supported languages grow substantially. Adding another pack also requires a review of its files, license, cold start and memory use.

When the chat enters the viewport, a worker translates the incoming lines from the server language into the player's language. Original lines stay visible during loading or on failure. Hover, focus or tap a translated line to read its source. The incoming worker exits after the batch. Typing or choosing a sample reply starts an independent worker in the opposite direction. It stays warm while editing.

English and Russian use about 27–28 MB per direction on first use. Other pairs can require two packs with English as the intermediate language. Cache Storage can reuse verified files where available. Loading the entire page offline is not guaranteed.

The demo keeps the last three replies per server language in memory. Enter adds only the current result to this local history. Editing cancels pending submission. Alt + Enter and slash commands preserve the original text. A failed transfer leaves the draft available for retry. Keep user text out of URLs, logs and network requests.

## Media and verification

The WebP in the player guides and the video on the site show an English-speaking player on a Russian server. The Russian source lines come from public chat excerpts. The other sample conversations, names and times are illustrative. All interactive translations come from Bergamot at runtime. Do not copy raw player logs into the repository.

The comparison uses three pairs of native dialog crops from the December 26 Arizona RP recordings used in the trailer. The recorded plugin build is unknown. These examples do not establish server compatibility. The build rejects pairs with different pixel dimensions. When adding a pair, check the borders, text baselines, highlighted row and scroll position at both extremes of the slider. Set the initial divider to a gap between rows using the source image coordinates.

The hero mark comes from the trailer's 3D model. The illustrated chat backgrounds are separate from the recorded menu evidence. The two settings screenshots come from `docs/` during the build.

Before sharing a build, check these behaviors under the project subpath.

1. Change the UI language and resize to 320 px. Check the pickers, menu, chapter selection, video, text wrapping and keyboard controls.
2. Keep the chat outside the viewport and check that models load only when needed. Scroll to the chat, inspect an original, switch languages and type while incoming lines load. Try a route through English and confirm only static GET requests leave the page.
3. Press Enter while loading, edit immediately and confirm the old version never appears in history. Try editing the final result, canceling, disabling translation and sending unchanged.
4. Interrupt a pack download and retry. The draft must survive, and the download, source and support links must remain usable independently.
5. Verify the release asset name, file size, model notices and client status against the project README.
