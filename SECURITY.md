# Security Policy

CONFUstudio is in early development. Only the latest commit on `main` is
supported.

The current codebase is a Rust audio engine, a command line tool and a WASM
module. It has no network service and no AI provider integration. When the web
app (M3) and any hosted service (M8) arrive, their threat models will be added
here. The prototype's provider-egress, browser-boundary and abuse-control
policies are preserved at the `prototype-final` tag under `docs/security/` as
the starting point for that work.

## Reporting a vulnerability

Do not open a public issue. Open a private GitHub security advisory:

https://github.com/IrgenSlj/Confustudio/security/advisories/new

Include a description, the likely impact, and the smallest reproduction you can
share. Do not include private audio, project data or credentials.
