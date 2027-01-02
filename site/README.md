# SAMP Translator 2.5 site

From the repository root, use Node.js 24 and run

```sh
node site/build.mjs --serve
```

Open [the local preview](http://127.0.0.1:4173/samp-translator/). Set `PORT` to change the loopback port. Rerun `node site/build.mjs` after edits, then refresh.

## Language links and search

The root uses the browser locale with an English fallback. Existing links such as `?lang=ru#demo` continue to work. Use `en.html`, `ru.html`, `es.html`, `de.html` or `fr.html` to share a specific language. The language picker and footer links update the address in place so a player can keep an unfinished reply. The Chinese links open the player guides on GitHub.

Each HTML file includes the translated copy, title, description, social preview and links to all language versions. The root serves as the `x-default` entry, with the English file as its static canonical. The [sitemap](https://moreveal.github.io/samp-translator/sitemap.xml) lists the five canonical pages. Keeping them beside the root file lets every language share the same model cache and media.

Every page includes `SoftwareApplication` JSON-LD in its initial HTML. Changing languages updates the description, language and canonical URL in the structured data. The local preview reads [release.json](release.json). Each deployment verifies the published assets against the release snapshot. The page title and download labels use major.minor, and the localized ZIP size comes from the actual byte count. The version comes from the tag and the modification date comes from the ZIP asset's last update in UTC. If the ZIP is missing, the build stops and the previous site stays live. Use the [release command](../docs/RELEASING.md) to publish a new build and deploy Pages together.

The [domain robots.txt](https://moreveal.github.io/robots.txt) allows OAI-SearchBot and lists the project sitemap. Maintain it in [moreveal.github.io](https://github.com/moreveal/moreveal.github.io/blob/main/robots.txt), which serves the domain root.

## Static build

- The only site source directory is `site/`. No package install, API key or application server is needed. The first build needs internet access to obtain the pinned browsermt worker and any missing Firefox files. Subsequent builds reuse hash-checked files in `target/site-engine/cache/`.
- [Publish GitHub Pages](../.github/workflows/pages.yml) runs on pushes to `main` that change the site, the workflow, the model manifest, the two settings screenshots or the third-party notices. To rebuild manually, run the workflow on `main` in Actions.
- The workflow caches verified translation assets on the runner and uploads only the generated `target/pages/` directory as a Pages artifact. The [public site](https://moreveal.github.io/samp-translator/) uses relative paths and loads WebAssembly over HTTPS. Keep build output and the model cache out of Git.
- The site uses the same Firefox records as the plugin in `crates/worker/models.txt`. The build verifies SHA-256, decompresses Zstandard with Node and stores gzip streams in hash-named `.bin` files. Serve those files as ordinary binary data. The browser handles the inner gzip stream. Worker and model sources, notices and font licenses ship in `engine/NOTICE.txt`.

## Browser translation

The static output is about 187 MB with all eight model directions. Keeping the packs with the site avoids a translation service, third-party browser requests and cross-origin model failures. Revisit this choice if Pages traffic or supported languages grow substantially. Adding another pack also requires a review of its files, license, cold start and memory use.

The build translates the three incoming lines for each of the 20 language pairs. It runs the pinned Bergamot worker with the same packs as the browser and stops if a result is missing. The originals and translations ship in `engine/packs.js`. Browsing the examples and switching languages with an empty draft requires no model download. Hover, focus or tap a translated line to read its source.

Typing or choosing a sample reply starts a worker in the browser. It loads the runtime, vocabulary and model in that order. This adds a round trip on fast connections but prevents a large model transfer from blocking worker startup on slow ones. The worker translates from the player's language into the server language and stays warm while editing. English and Russian use about 27–28 MB per direction on first use. Other pairs can require two packs with English as the intermediate language. Cache Storage can reuse verified files where available. Uncached assets require an internet connection.

The demo keeps the last three replies per server language in memory. Enter adds only the current result to this local history. Editing cancels pending submission. Right Shift + Enter and slash commands preserve the original text. A failed transfer leaves the draft available for retry. Keep user text out of URLs, logs and network requests.

## Media and verification

The WebP in the player guides and the video on the site show an English-speaking player on a Russian server. The Russian source lines come from public chat excerpts. The other sample conversations, names and times are illustrative. Do not copy raw player logs into the repository.

The comparison uses three pairs of native dialog crops from the December 26 Arizona RP recordings used in the trailer. The recorded plugin build is unknown. These examples do not establish server compatibility. The build rejects pairs with different pixel dimensions. When adding a pair, check the borders, text baselines, highlighted row and scroll position at both extremes of the slider. Set the initial divider to a gap between rows using the source image coordinates.

The hero mark comes from the trailer's 3D model. The illustrated chat backgrounds are separate from the recorded menu evidence. The two settings screenshots come from `docs/` during the build. The page starts downloading the first comparison pair, video poster and screenshots as their sections approach the viewport. The build gives the stylesheet and JavaScript modules a shared content revision so a new page picks up the matching copy and demo.

Before sharing a build, check these behaviors under the project subpath.

1. Change the UI language and resize to 320 px. Check the pickers, menu, chapter selection, video, text wrapping and keyboard controls.
2. With a cold cache, scroll to the chat, inspect an original and switch languages. Check that the browser requests no WASM or model files until you start a reply. Try a route through English and confirm only static GET requests leave the page.
3. Press Enter while loading, edit immediately and confirm the old version never appears in history. Try editing the final result, canceling, disabling translation and sending unchanged.
4. Interrupt a pack download and retry. The draft must survive, and the download, source and support links must remain usable independently.
5. Verify the release asset name, file size, model notices and client status against the project README.
6. Open each language URL with JavaScript disabled and verify its text, canonical URL, alternate links and download. With JavaScript enabled, switch languages during a draft, check the address and metadata, then reload the selected URL in a browser with a different locale.
7. Open all three previews at full size and switch between the comparison tabs. Block a settings screenshot, confirm the retry button appears, unblock it and retry without reloading the page.
8. Parse the JSON-LD on the entry page and each language page with JavaScript disabled. Compare the download link and date with the published ZIP. Switch languages with JavaScript enabled and check that the description and URL agree with the page metadata.
