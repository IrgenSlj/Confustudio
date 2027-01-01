# Contributing to CONFUstudio

Start with `cargo xtask status` and [Architecture](./docs/ARCHITECTURE.md).
Participation is governed by [`CODE_OF_CONDUCT.md`](./CODE_OF_CONDUCT.md).

## The loop

1. Run `cargo xtask status`, check the working tree and run
   `cargo xtask check --fast`. Resolve a failing baseline first. The
   [engineering handoff](docs/ENGINEERING-REVIEW.md#next-session) explains
   where to look. The ledger sets the order.
2. Take the first row of the plan that waits for nothing. Include nearby ones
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
6. When the milestone and all earlier ones are complete, have a fresh
   reviewer compare the diff to the cited pattern ids, run
   `cargo xtask mutants --all`, then `cargo xtask milestone M<n>`. Its
   [own gate](docs/ENGINEERING-REVIEW.md#delivery-by-milestone) must hold, no
   test may be gone, and every reference has its expected
   [G1](docs/ARCHITECTURE.md#g-quality-and-tooling) verdict, with no proposals
   by cutover.

A question only the owner can answer goes in `rewrite/state.json` under
`blocked`, with its row; work continues on rows it does not affect.

`rewrite/ledger.json` is the plan: one row per behaviour, the finished ones by
milestone, then the open ones in the order they are worked. A row is a `keep`,
`change`, `drop` or `new` against the first version, which is frozen at the
tag `legacy-final` and stays at the site's root until the new app, at `/next`,
takes over. Both files hold only what is true now; Git is the log.

## Checks

`cargo xtask check` is the gate: format, layers, ledger shape,
the manual, dependency and font licences, no ignored tests, a brand-name
scan, clippy with warnings denied, the test suite and the web host's
tests, which hold the first download to its budget. `--fast` skips clippy
and tests. Clippy, the mutants record and loom only advise until the
product ships; `--strict`, run nightly, makes them fail and looks for
documentation tests.

What each kind of test catches:

| Kind | The mistake it catches | Where |
| --- | --- | --- |
| Unit | A rule that decides wrongly | beside the code |
| Render | Sound that changed, clicks, aliases or falls silent: golden renders and measured limits | `confu-render/tests/render` |
| Old songs | A saved song that opens differently, each file written by its own build | `confu-legacy/tests/legacy`, `tests/legacy/songs` |
| Random edits | An order of edits, undo, save and reopen that nobody thought of; the seed replays it | `confu-session/tests/session` |
| Real time | An allocation, a lock or a block that takes too long | `realtime.rs`, `confu-web/tests`, the `budget.rs` programs |
| Interface | What a press, a drag or a narrow screen does, drawn without a window | `confu-app/tests/app` |
| Page | The page, the worker and the built site, in Node | `confu-web/js/test` |
| Journey | The parts together in a real browser; few, for each is slow | `cargo xtask web browser` |
| Planted mistakes | A test that passes whatever the code does | `cargo xtask mutants` |

Look for the lowest row that can show the fault. The local gate runs all but
the last two; one slow test sets the length of a run, so give it the cores
(`on_every_core`, a thread per case).

The workflows:

- **CI** runs the gate in four parts (`--part tests`, `app`, `render`,
  `lints`) and the web host's JS tests (`cargo xtask web test`), side by
  side. Each saves its results in `target/gate`; the last job, `rows`, holds
  every ledger row's named tests against them and counts the tests
  (`cargo xtask ledger judge`). The whole gate does the same on your machine,
  so a renamed test shows at once. Only CI gates the deploy to `/next`, and
  what is deployed is the very site that the web job tested.
- **Ledger** runs the browser journeys, **Release** the rows built in
  release, **Phone** the journeys in the phone engine
  (`cargo xtask ledger verify browser|release|phone`). Release builds in the
  `ledger` profile (release without link-time optimisation).
  On a push, Release runs only the oracle, and both run only what the change
  touches (`--since`); nightly and hand-started runs cover every row. A
  failure shows red and never holds back a deploy.
- **advice** runs `cargo deny check` on every push.
- **nightly** runs Miri, an interpreter that finds undefined behaviour,
  over the crates with unsafe code, one job for each. A test that plays
  for long opts out with `#[cfg_attr(miri, ignore = "why")]`.
- **repeat**, started by hand, runs every test and journey many times to
  find the flaky ones.

A journey that fails leaves a folder in `target/journeys`: the first
failed action with those before it, how the page sounded, a picture, and
every journey's result. GitHub keeps it with the run for a week, and no
later run writes over it.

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
