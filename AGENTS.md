# AGENTS.md

How to work in this repository, for coding agents and people alike.

## Working on CONFUstudio

This repository builds GB-1, PL-1 and MX-1 in Rust with egui. Start with
`cargo xtask status`, read the [engineering handoff](docs/ENGINEERING-REVIEW.md#next-session)
and follow [the loop](CONTRIBUTING.md#the-loop).

See [Architecture](docs/ARCHITECTURE.md) for patterns, crates and
milestones and [Platform](docs/PLATFORM.md) for products and I/O.

Use `git show legacy-final:<path>` and `git log legacy-final` only for
behaviour still being ported (`keep` rows). Follow today's specs and
prove the result in the current app. Use the oracle to catch unintended
changes. Follow [G1](docs/ARCHITECTURE.md#g-quality-and-tooling) for
intentional differences and retirement of the legacy baseline.

## Commands

```bash
cargo xtask status                # the plan: open rows in order, what each waits for
cargo xtask check [--fast]        # the gate; --fast skips clippy and tests
cargo xtask check --strict        # lints, mutants and loom fail (nightly)
cargo xtask check --part render   # one of CI's parts: tests, app, render, lints
cargo test -p confu-engine NAME   # one crate, one test (test builds are optimised)
cargo test -p confu-app --test app NAME  # one interface test, no window needed
cargo xtask ledger pass <id>...   # run each distinct check once for these rows
cargo xtask ledger verify [release|browser|oracle|phone] [--since REV]  # rerun rows' checks
cargo xtask ledger fmt            # rewrite the ledger one row per line
cargo xtask web                   # build the browser WASM modules into target/site/next
cargo xtask web draft             # the same in seconds, to look at: never weighed or shipped
cargo xtask web test [ROW]        # the browser host's JS tests
cargo xtask web browser [phone]   # the journeys in CONFU_BROWSER, or the phone engine (macOS)
cargo xtask art PACKAGE [FACE]    # the faces' prints, from the owner's design package
cargo xtask oracle diff all       # compare current outputs with expected hashes
cargo xtask oracle legacy         # reproduce the frozen baseline until rebase
cargo xtask mutants               # after an engine-core change (slow)
cargo deny check                  # advisories, licences, sources (deny.toml)
cargo run -p confu-cli -- help    # render, measure, compile, serve, mcp, commands
```

`check` runs the web tests too, but neither `cargo deny`, the oracle nor
`ledger verify`; the workflows do ([Checks](CONTRIBUTING.md#checks)). Run
`oracle diff all` before pushing a change to sound, descriptors or saved
shape (including `factory-song`).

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
  size budget. A separate import-free module decodes WAV on demand.
  The JS glue lives in `crates/confu-web/js/`.
- A screen's look comes from data. `assets/boards/*.json` hold each
  face's paint list and `*-controls.json` its controls' styles, one look
  per state; `confu-widgets` parses and paints them (`board/`), with the
  colours and sizes of `assets/tokens.css`. `confu-app` puts the live
  controls on top (`faces.rs` for PL-1 and MX-1, `view/` for GB-1) and
  `zones.rs` says what grows in a tall window: move a control on a board
  and its zone moves too.
- Interface tests (`crates/confu-app/tests/app/`) drive the real app
  without a window: `Driver` sends touches, finds controls by their
  accessible names and reads what was painted.
- Each Cargo.toml states its layer (0–7), which `xtask/src/layers.rs`
  enforces; layers 0–5 must also build for wasm32. An approved external
  crate needs a reasoned entry in
  `ALLOWED_DEPENDENCIES` (`xtask/src/check.rs`).

## Products

- CONFUstudio is one studio of equal products, GB-1, PL-1 and MX-1,
  made by [one recipe](docs/PRODUCTS.md#the-recipe). Code names go in
  code, the ledger and docs; the CONFU names (CONFUgroover, CONFUplayer,
  CONFUmixer) are for people.
- Change a shared part once. One code draws the chassis for every
  product: tokens, textures, wordmark, gear, margins, the speaker and its
  LED show. A board names a token and never repeats its value.
- Name parts by what they do (`confu.deck`, `confu.clubmixer`, `faces`)
  and products by their code. A next model (PL-2) reuses its family's
  parts and documents only its difference.
- A product's rows sit in the shared milestones, in its code's area
  (`pl1`, `mx1`) or in `studio` when they span products.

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
- Park owner questions in `rewrite/state.json`. No other companies' brand
  names in tracked files, commits or pull requests.

## House rules

- No secrets or private paths in CI logs.
- `lab/` is gitignored and private: its contents never reach tracked files.
- New features plug into an existing contract and cost nothing unused.
- No dead code or duplicate docs; keep builds and tests quick.

## Shared rules

The same in every one of the owner's repositories; change them everywhere at once. They are
defaults: break one when it clearly costs more than it saves, and say why in your report. The owner
leads; their word beats these rules and any tool default.

- **Work.** One step at a time, each with a done-when test that passes before the step counts.
  Commit to `main` and push each green step, then go on: read CI once when the next step starts,
  never wait on it. No versions, tags or releases unless the owner asks. Work on through the plan
  alone; stop when a talk with the owner would serve better than a guess. Before you ask, do all
  that does not hang on the answer; then ask everything at once.
- **Context.** Compact or clear between steps, with the next step as the hand-off; split a step
  that outgrows that. Read by address (search, then the range). Keep output small: quiet checks
  (`-q`), counts before lists, several reads in one command.
- **Files.** A hand-written file stays under 1,000 lines and 40 KB (about 10k tokens), so an agent
  reads it whole in one go. Split one that has grown past that, by responsibility, when you next
  change it; data and generated files are exempt.
- **Tests.** Tests are the contract. A new test fails before its fix. A test you did not write
  changes only when the task says so, and the report names it. A golden-file update shows its
  diff. After a second red run in a row, find the cause before you run again.
- **Feedback.** In a test session, write the owner's comments down and fix only what stops the test.
  Then sort them: those about one place become one step, and its module is named before any code.
  Over a round, five numbers may not grow: files over 1,000 lines, functions over 100, the share of
  code in them, copied lines, uses against the module order. A round ends with one clean-up, only of
  files it touched. A comment made twice becomes a check.
- **CI.** Until a product ships, a red run means broken: format, build or tests failed. Lints,
  supply-chain checks and slow suites (mutation, model checking, browsers, phones, release builds)
  run as advice or nightly; fix what they find when you next touch that code.
- **Speed.** Measure before you tune; the numbers before and after go in the commit. Edit and
  test one crate; the full check runs once per step. What takes over 30 seconds runs in the
  background while you go on with the next part.
- **Numbers.** A number told to the owner comes from a saved result (a file, a commit, a CI run),
  never from memory; without one, say that it is an estimate.
- **Effort.** High for faults, design and what is costly to reverse. Medium is on trial for planned
  steps with a clear test (from 2027-01-02, ten steps). One level up only to retry a verified failure.
- **Thinking.** Research before a choice that is costly to reverse, reusing local notes first. A
  light critique when a design is set; the full loop for core decisions.
- **Helpers.** A precise spec and the cheapest model that can do it. Short answers come back
  inline, long results in files. Their worktrees stay git-ignored.
- **Own code.** We write our own. Copied code and new dependencies are rare exceptions that the
  owner approves first: name the need and what writing it ourselves would cost.
- **Safety.** No secrets, keys, personal data or private paths in tracked files or tests. Name the
  owner by role; their name appears only in licence notices.
- **Commits.** In the owner's name alone: no AI co-author line, no AI mention.
- **Words.** Plain English, short sentences; define a term on first use.
- **This file.** The one source for every agent tool; a tool's own file only imports it and adds
  tool-only lines. Keep it under 32 KiB, where some tools stop reading.
