# Release naming

The patch number identifies a build. It never changes the visual identity. Use **SAMP Translator 2.5** for every release in the 2.5.x series. Change the displayed version only when the major or minor number changes.

| Surface | Version rule |
| --- | --- |
| Game UI, startup notices, settings, website, badges, guides, screenshots and GitHub release title | Show only major.minor. Keep the existing branding and artwork. |
| Player downloads | Always use `SAMPTranslator.asi` and `SAMPTranslator.zip`. Keep the same ASI name inside the archive. |
| Cargo manifest and lockfile, site metadata, diagnostic logs and version files | Record major.minor.patch so support can identify the exact build. |
| Git tag and pinned download URLs | Use `vMAJOR.MINOR.PATCH`. Keep the patch number out of visible link labels. |

## Release from a Windows checkout

Use the [build prerequisites](BUILD.md), Node.js 24, PowerShell 7.4 or later and GitHub CLI signed in with release access. Start from a clean branch containing the latest origin/main. Push any renderer commits to its main branch first. The client DLLs, GTA samples, models and interactive DX9 device stay on the build machine.

```powershell
./release.ps1 2.5.3 -Publish -Notes target/notes.md
```

Replace the example version with the intended higher version. Omit `-Notes` to link the previous release comparison. Omit `-Publish` for a local commit and verified files only. To publish that checkout later, run `./release.ps1 2.5.3 -Resume -Publish`. Keep the original dist files until publication succeeds.

The script updates Cargo, visible labels and localized links. It runs the Windows build, records the ZIP size and SHA-256 digests in site/release.json and builds all site languages. Only the two verified files are staged in a GitHub draft. The push must end with the exact subject `chore(release): vMAJOR.MINOR.PATCH` on main. That commit triggers publication. The job checks both digests, the current main commit, tag availability and version order before publishing at the commit SHA. It verifies the tag and latest assets, then runs Pages in the same workflow. Ordinary site pushes and manual Pages runs do not publish releases.

Check the [workflow](https://github.com/moreveal/samp-translator/actions/workflows/pages.yml) through deployment. Verify the public ZIP link and JSON-LD on the entry page and each locale. Run `node tests/release.mjs` to exercise patch, minor and major rollovers on copies under target.

## Recovery

- A failed build never pushes. Review the local changes and correct the failure before rebuilding.
- If upload or push fails after the commit, keep the same files. Use `-Resume -Publish` to retry missing uploads. A partially written or conflicting asset requires review. The script never overwrites an asset or tag.
- If the push succeeded, rerun the failed jobs for that commit. If only deployment failed, manually run Pages after verifying the published release. A newer main commit blocks publishing an older draft. Use a higher version for corrections to a published build.
