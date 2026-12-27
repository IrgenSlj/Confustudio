# The rewrite: state files, loop and milestone gates

The legacy app is frozen at the tag `legacy-final`,
and stays live at the site root until the new app reaches parity. The new
app deploys to `/next`. The ledger orders work on all three products. The
[engineering review](ENGINEERING-REVIEW.md) explains the choices and
risks behind that order.

**State files.** Git is the log; these hold only current truth.
- `rewrite/ledger.json` lists every behaviour as `{id, area, behaviour,
  source, decision: keep|change|drop|new, spec, check, milestone, needs,
  passes}`. Only `cargo xtask ledger pass <id>...` sets `passes` after
  a successful check. Several rows can share a step and retain separate
  proofs. CI reruns the checks.
- The ledger is the plan: rows go in milestone order and, within one, in
  the order they are worked. `needs` lists the rows that must pass
  first; `status` shows the rows ready now and what the rest wait on.
  Every product's rows sit in these milestones: a row only one product
  has is in the area named by its code (`pl1`, `mx1`), a row across
  products in `studio` ([Products](PRODUCTS.md#the-recipe)).
- `rewrite/state.json` records `{milestone, blocked: [{row,
  question}]}`. It is overwritten, never appended.
- G1 governs changes to `tests/oracle/`. For a `keep` row, use
  `git log legacy-final` to investigate the original behaviour.

**Session loop.** Follow [the loop](../CONTRIBUTING.md#the-loop) for
selection, batching, checks and handoff. Start each step with the first ready
row. Keep unrelated work and independent risks separate.

At a milestone's end, a fresh reviewer compares the diff to the cited
pattern ids.

**Milestone gates**

- Every row through the milestone passes.
- Every reference has an expected G1 verdict, with no proposals by cutover.
  Where a null test is specified, the residual also meets its limit.
- `cargo xtask check` is green.
- No test was removed.
- The milestone gate below holds.

| Milestone | Ships | Gate |
| --- | --- | --- |
| M0 Freeze | tag `legacy-final`; legacy site at root; oracle; ledger; xtask | Oracle hashes reproduce on the legacy build |
| M1 Core | Workspace by layer, xtask, CI; `confu-dsp`, `confu-json`, B9 primitives, `confu-sdk` with A1 clock and A2 events | DSP goldens and metrics equal the oracle |
| M2 Engine | `confu-modules` via `module!` (B3), `confu-engine` with B1, B2, B7, B8, B10, B11, H2; `confu-render` with H3, `confu-cli` | Every oracle render bit-exact; block-size matrix green |
| M3 Song | `confu-song`, `confu-legacy`, `confu-session`, `confu-control`: C1–C11, D1; MCP over stdio (H4) | Every legacy song loads, validates and renders equal to the oracle; undo property tests |
| M4 Web host | Worklet shim, engine WASM with SIMD (B13), B9 browser side, F5, F6, D8, B6 | The demo plays at `/next`; touch-to-sound measured |
| M5 Interface | `confu-widgets`, `confu-surface` (D2), `confu-app` with C12: device scene, transport, pads, SEQ; then in slices: first-load and edit-time measures, the mode contract (D4), side panels and drawers, knobs and step locks, tracks and keys, scenes, screen life, the web mirror (D6) | Ledger rows for those areas; owner plays a beat once panels, knobs and step locks land |
| M6 Modes | Playable slices in ledger order. Studio accessibility and views, MX-1 core and first blend, instruments, B5 and FX, B4 taps, mixer with R 128 and sidechains, settings (E4), time signatures, automation and scenes with A5, recording with A3, MIDI, Roll and press budgets | Each area's ledger rows |
| M7 Renders | Offline renders (B12), SHARE's recording in bars | Offline and live renders give the same bits |
| M8 Files | E1–E3, C10 journal, relink | Kill-and-recover; the first version's library untouched |
| M9 Parity | GB-1 does what the first version does; PL-1 and MX-1 may be unfinished. Meet floor-device budgets, check screen readers, switch the root and verify rollback. Complete every row through M9 | The root serves the new app and `studio.oracle-rebase` passes |
| M10 Studio upgrades | Ready rows can proceed during development. Follow the [engineering handoff](ENGINEERING-REVIEW.md#next-session) for file safety, render timing, analysis and headless control. Stems, PL-1's deck, media, jog, waves and key lock; MX-1's rack; the set on one clock, its takes, library and messages; MPE, more export formats, cue and inputs, treadle pedals, master multiband and mid/side, microtuning, pattern generators, stem separation after its research, final face art and the measured first-load pass | Each area's ledger rows |
