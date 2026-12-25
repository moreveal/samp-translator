# Roadmap

## Text coverage across servers

- [ ] **CEF and custom interfaces.** Add translation for supported CEF-based in-game UI, where an authorized integration is available. Preserve the existing native game experience.
  - Different servers implement custom interfaces differently; there is no verified universal integration for every server.
  - Arizona's modified rendering scenarios already have adapters. Treat these as specific compatibility work, not proof of server-wide CEF coverage.
  - Prefer reusable, supported integration boundaries over maintaining a separate implementation for every server. Record remaining server-specific gaps rather than claiming universal compatibility.
  - Acceptance: test representative authorized CEF UI examples in a controlled environment, with translation on and off, preserving formatting and original text. Unrecognized or unsupported surfaces remain unchanged. No server or launcher restrictions are bypassed.
