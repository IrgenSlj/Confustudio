# Security Policy

CONFUstudio is in early development. Only the latest commit on `main`
and the published site are supported.

The browser instrument is published as a static site. Song and preset
autosaves use IndexedDB. Imported songs and presets cross a validation
boundary before the engine applies them. Include the relevant entry point,
browser and build when reporting a problem with input handling, local
storage or the WASM boundary.

## Reporting a vulnerability

Do not open a public issue. Open a private GitHub security advisory:

https://github.com/IrgenSlj/Confustudio/security/advisories/new

Include a description, the likely impact, and the smallest reproduction you can
share. Do not include private audio, project data or credentials.
