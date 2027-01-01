# Release naming

The patch number identifies a build. It never changes the visual identity. Use **SAMP Translator 2.5** for every release in the 2.5.x series. Change the displayed version only when the major or minor number changes.

| Surface | Version rule |
| --- | --- |
| Game UI, startup notices, settings, website, badges, guides, screenshots and GitHub release title | Show only major.minor. Keep the existing branding and artwork. |
| Player downloads | Always use `SAMPTranslator.asi` and `SAMPTranslator.zip`. Keep the same ASI name inside the archive. |
| Cargo manifest and lockfile, site metadata, diagnostic logs and version files | Record major.minor.patch so support can identify the exact build. |
| Git tag and pinned download URLs | Use `vMAJOR.MINOR.PATCH`. Keep the patch number out of visible link labels. |

## Patch checklist

1. Update the ASI package, lockfile, site release snapshot and pinned links in all languages. Check the visible labels separately.
2. Run `node site/build.mjs` and `./build-preview.ps1`. Publish only the verified files in `dist/`. Record fixture results separately from game testing.
3. Tag the tested commit and publish both assets under the existing display name. Verify the latest release, asset names and SHA-256 digests. Deploy the site after publication so Pages reads the new metadata.
