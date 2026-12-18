# Contributing to CONFUstudio

Start with `cargo xtask status` and [Architecture](./docs/ARCHITECTURE.md).
Participation is governed by [`CODE_OF_CONDUCT.md`](./CODE_OF_CONDUCT.md).

## The loop

1. `cargo xtask status` names the milestone and the rows ready next, in
   plan order; take the first.
2. Port or build what a row describes, with its test. A port's reference is
   `git show legacy-final:<path>`; new work follows the docs.
3. Set the row's `check` to the cargo command that proves it, then
   `cargo xtask ledger pass <id>`. Never set `passes` by hand.
4. `cargo xtask check` is green: commit and push to `main`.
5. When every row of the milestone passes, `cargo xtask mutants --all`,
   then `cargo xtask milestone M<n>`.

A question only the owner can answer goes in `rewrite/state.json` under
`blocked`, with its row; work continues on rows it does not affect.

## Checks

`cargo xtask check` is the gate: format, layers, ledger shape,
the manual, dependency and font licences, no ignored tests, a brand-name
scan, clippy with warnings denied and the test suite. `--fast` skips clippy
and tests. CI also runs `cargo deny check` (`deny.toml`), the web host's
JS tests (`cargo xtask web test`) and `cargo xtask ledger verify`, which
reruns passing rows' checks, the oracle diffs and the browser journeys
included: on a push only the rows its change reaches (`--since`), every
row nightly and on a hand-started run. The journeys run the browser that `CONFU_BROWSER`
names, with any extra flags in `CONFU_BROWSER_FLAGS`; CI takes both from
repository variables.

## Rules

- Tests come with the change. A bug fix starts with a failing test.
  A change to the engine core runs `cargo xtask mutants`, which tests
  the functions that changed.
- `process` never allocates, locks, blocks or does I/O; the real-time
  guards check every module.
- All transcendental math goes through `confu_dsp::math` (`libm`), so
  renders are bit-identical on every target.
- A crate depends only on its own layer or lower ones
  ([crate layers](./docs/PLATFORM.md#crate-layers)). A new crate states a
  `description` and, under `[package.metadata.agora]`, its `layer` and
  `kind` in its Cargo.toml, and joins the workspace member list.
- An approved new dependency must be permissively licensed. Engine crates
  aim for `libm` and nothing else.
- Changing a param (not its smoothing) or a port of a module bumps its
  descriptor `version`.
  Changing the saved shape adds a song migration.
- A different render goes in `tests/oracle/approved.json` with its
  reason, proposed; the owner approves it, by date, before parity (M9).
- No brand or product names of other companies in tracked files, commits
  or pull requests: describe the principle instead.
- Commit subjects are imperative and at most 72 characters.

## Knob design challenge

Design, test and share a cap for the GB-1 knob library. Follow the
[knob design guide](./docs/KNOB-DESIGN.md).
