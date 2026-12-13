# AGENTS.md

How to work in this repository, for coding agents and people alike.

## Working on CONFUstudio

This branch is the rewrite of GB-1 in Rust, interface in egui. Start with
`cargo xtask status`, then follow [the loop](CONTRIBUTING.md#the-loop).
The patterns, crates and milestones are in
[Architecture](docs/ARCHITECTURE.md); the product and its I/O in
[Platform](docs/PLATFORM.md).

The first version is the reference: `git show legacy-final:<path>`, and
`git log legacy-final` for why things are as they are. Its renders are
the oracle (`tests/oracle/`). Port behaviour, not code shape: each port
lands with the pattern its ledger row names.

## Commands

```bash
cargo xtask status                # milestone, next failing rows, parked questions
cargo xtask check [--fast]        # the gate; --fast skips clippy and tests
cargo test -p confu-engine NAME   # one crate, one test (test builds are optimised)
cargo xtask ledger pass <id>      # run a row's check and mark it passing
cargo xtask web                   # build both WASM modules into target/site/next
cargo xtask web test [ROW]        # the browser host's JS tests
cargo xtask web browser           # the journeys in a real browser (CONFU_BROWSER)
cargo xtask oracle diff all       # compare current renders with the legacy hashes
cargo xtask mutants               # after an engine-core change (slow)
cargo deny check                  # advisories, licences, sources (deny.toml)
cargo run -p confu-cli -- help    # render, measure, compile, serve, mcp, commands
```

`check` runs neither `cargo deny`, the oracle nor `ledger verify`; CI
does. Run `oracle diff all` before pushing a saved-shape change (it moves
the `factory-song` hash), run `web test` when `crates/confu-web/js/`
changes, and read `gh run list` after each push.

## How the pieces connect

- A project (`confu-song`) compiles to an engine `Patch`, which
  `confu-engine` installs as a graph of `confu-modules` built on the
  `confu-sdk` contract. `confu-render` runs the same `process` offline,
  so renders are deterministic and hashed against `tests/oracle/`.
- `confu-session` owns the document: revisions, exact-inverse undo,
  migrations. The device interface edits it directly; every other caller
  (CLI, tests, agents over MCP) goes through the `confu-control`
  dispatcher. `confu commands schema|docs` generates
  `tests/protocol/commands.schema.json` and `docs/COMMANDS.md`; a test
  fails when they drift.
- In the browser, `confu-web` is the engine in the AudioWorklet and
  `confu-app` (egui, with `confu-widgets` and `confu-surface`) is the
  interface plus the session, each one import-free WASM module with a
  size budget. The JS glue lives in `crates/confu-web/js/`.
- Layers 0–7 are enforced by `xtask/src/layers.rs`; layers 0–5 must also
  build for wasm32. External crates need a reasoned entry in
  `ALLOWED_DEPENDENCIES` (`xtask/src/check.rs`).

## Boundaries that changes must preserve

- Keep allocation, locks, I/O and unbounded work out of `process`. Use
  `confu_dsp::math` for transcendental math and snap decaying state
  before it becomes subnormal.
- Unsafe code is denied: a module that needs it allows it with a reason
  and a `// SAFETY:` note per block; every other crate root forbids it.
- Convert time through the one engine clock. Keep transport, meters,
  selection and live gestures out of saved song data. Scene capture is
  an undoable edit.
- Keep the worklet WASM import-free. Keep protocol changes synchronized
  with their fixtures. Bump a descriptor version when params or ports
  change; add a migration when the saved shape changes.
- Follow the [touch rules](docs/TOUCH.md): every finger independent, one
  owner per finger.
- Push each green step to `main`. Park owner questions in
  `rewrite/state.json`. No other companies' brand names in tracked files,
  commits or pull requests.

## House rules

- No secrets, personal data or private paths in tracked files or CI logs.
- `lab/` is gitignored and private: its contents never reach tracked files.
- No copied code unless its licence allows it; keep its notice.
- New features plug into an existing contract and cost nothing unused.
- Measure, then change: prove each claim with a command.
- No dead code or duplicate docs; keep builds and tests quick.
