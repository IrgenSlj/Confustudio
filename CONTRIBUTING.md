# Contributing to CONFUstudio

Start with `cargo xtask status` and [Architecture](./docs/ARCHITECTURE.md).
Participation is governed by [`CODE_OF_CONDUCT.md`](./CODE_OF_CONDUCT.md).

## The loop

1. Run `cargo xtask status`, check the working tree and run
   `cargo xtask check --fast`. Resolve a failing baseline first. The
   [engineering handoff](docs/ENGINEERING-REVIEW.md#next-session) explains
   where to look. The ledger sets the order.
2. Take the first ready row. Include nearby ready rows in the same milestone
   when one change and test setup cover them and one revert makes sense.
   Read each row's `needs`, spec and check. Leave independent risks separate.
   A prerequisite must pass before you start its dependent row.
3. Write the tests with the change. Use `git show legacy-final:<path>` only
   for a `keep` row's behaviour. Follow the current design for implementation.
   Run focused tests as you work. Give every case in a merged row an assertion
   that can fail on its own.
4. Replace each finished row's `check` with the cargo command that proves all
   its cases. Keep the criteria visible in the behaviour and named tests.
   Run `cargo xtask ledger pass <id>...` with the finished IDs separated by
   spaces. Identical commands run once, and compatible test commands for
   the same targets share a run. Every row still needs its own passing
   test. Check the test names and the diff. Successful checks save their
   rows even if a later check fails.
   Fix the failure and rerun before committing. Never edit `passes` by hand.
5. Run the applicable checks below and `cargo xtask check` once for the
   whole step. Commit the green step to `main`, push, read `gh run list`
   once and continue from fresh status. Keep unrelated work out of the commit.
6. When the milestone and all earlier ones are complete, review the
   [milestone gates](docs/REWRITE.md), run
   `cargo xtask mutants --all`, then `cargo xtask milestone M<n>`.

A question only the owner can answer goes in `rewrite/state.json` under
`blocked`, with its row; work continues on rows it does not affect.

## Checks

`cargo xtask check` is the gate: format, layers, ledger shape,
the manual, dependency and font licences, no ignored tests, a brand-name
scan, clippy with warnings denied, the test suite and the web host's
tests, which hold the first download to its budget. `--fast` skips clippy
and tests. Clippy, the mutants record and loom only advise until the
product ships; `--strict`, run nightly, makes them fail and looks for
documentation tests.

The workflows:

- **CI** runs the gate in three parts (`--part tests`, `render`, `lints`)
  and the web host's JS tests (`cargo xtask web test`), side by side.
  Only CI gates the deploy to `/next`, and what is deployed is the very
  site that the web job tested.
- **Ledger**, **Release** and **Phone** rerun passing rows' checks
  (`cargo xtask ledger verify debug|release|phone`), the oracle diffs and
  browser journeys included. Release also runs `cargo deny check` and
  builds in the `ledger` profile (release without link-time optimisation).
  On a push, Ledger runs only the browser journeys and Release only the
  oracle, for what the change touches (`--since`): CI ran the rest.
  Nightly and hand-started runs cover every row. A failure shows red and
  never holds back a deploy.
- **nightly** runs Miri, an interpreter that finds undefined behaviour,
  over the crates with unsafe code, one job for each. A test that plays
  for long opts out with `#[cfg_attr(miri, ignore = "why")]`.
- **repeat**, started by hand, runs every test and journey many times to
  find the flaky ones.

The journeys run the browser that `CONFU_BROWSER` names, with any extra
flags in `CONFU_BROWSER_FLAGS`; CI takes both from repository variables.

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
- For changes to sound, descriptors or saved shape, run
  `cargo xtask oracle diff all` before pushing. Investigate every unexpected
  output. Follow [G1](docs/ARCHITECTURE.md#g-quality-and-tooling) for
  proposals, owner approval and the switch to current references.
- Run `cargo xtask web test` when the browser glue changes. Exercise affected
  journeys with `cargo xtask web browser` and the phone engine where applicable.
- No brand or product names of other companies in tracked files, commits
  or pull requests: describe the principle instead.
- Commit subjects are imperative and at most 72 characters.

## Knob design challenge

Design, test and share a cap for the GB-1 knob library. Follow the
[knob design guide](./docs/INSTRUMENTS.md#your-own-knob).
