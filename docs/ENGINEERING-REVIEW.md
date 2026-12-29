# CONFUstudio engineering review

Build around one playing test. Record a phrase, edit one occurrence while
it loops, mix it, undo, save, reopen and bounce. A good result keeps the
musician's intent, the downbeat and the previous take intact.

## Next session

Start with `cargo xtask status`, recent failed runs and
[the loop](../CONTRIBUTING.md#the-loop). The [ledger](../rewrite/ledger.json)
sets order and dependencies. [State](../rewrite/state.json) holds questions
for real devices. Development can proceed while those checks wait.

`proto.proposals` waits until a person has a screen to
[keep or discard](CONTROL-PROTOCOL.md#approval-and-listening) a change on.

**Regression checks**

- [File ownership and retries](../crates/confu-cli/tests/cli/stdio.rs)
  cover aliases, handover and lost replies. See [outside writers](CONTROL-PROTOCOL.md#revisions).
  A power loss between stem and mix renames remains open.
- [Audio quality](../crates/confu-render/tests/render/quality.rs) shares
  the recording fixture and port checks with `confu measure`.
- [Named hits](../crates/confu-cli/tests/cli/stdio/musical.rs) isolate
  the second verse. [Control tests](../crates/confu-control/tests/control/moves.rs)
  cover a 7/8 override with competing automation.
- [MCP tools](../crates/confu-cli/tests/cli/stdio/profiles.rs) check a named
  hit, audio, undo and grants. `cargo test -p confu-cli proto_mcp_profiles`.

For listener, device or provider checks, record the revision, fixture,
command, host and remaining risk.

## Engineering, beside the rows

- Keep song → patch → scheduled graph. Reuse typed commands and one
  session owner per open document. Keep view state, transport and live
  gestures transient. Move validation, edit and inverse together when
  extracting a command family from `Command::run`.
- Share render inputs across bounce, analysis, audition and playback.
  Pin recording identities for each snapshot. Measure graph conversion
  and media decoding separately before optimizing. Keep preparation,
  installation, processing, observation and reclamation distinct in traces.
- Preserve allocation and lock guards, bounded work, deterministic block
  sizes and native/web parity when changing `process_block`. Measure
  before splitting it. Keep the worklet import-free and weigh first load.
- Use [the project version](../crates/confu-song/src/project.rs) for the
  current saved shape. Retain the frozen browser baseline. A saved change
  needs a migration, stored journal command mapping in `confu_legacy`,
  round trips and old-file fixtures. Research newer and oversized files
  against [E1 and E2](ARCHITECTURE.md#e-files-and-assets).
- Split oversized files by responsibility on touch. Check boundaries
  before slicing user text. Treat unused public items as review prompts.

## Testing and CI

- Prove each risk at the lowest layer that can see it. Test a private
  rule beside its code and public behaviour in one suite per crate.
  Keep separate processes for allocation counters. Give every row an
  assertion that can fail independently. Add each new edit to a chain
  that saves, reopens and undoes.
- Run the documented CLI with real inputs. Exercise the actual stdio
  adapter as well as the dispatcher. Replay synthetic transcripts offline.
  Use the headless app for touch and painted state, host tests for page
  logic and browser journeys for storage, focus, loading and real audio.
- Keep [checks](../CONTRIBUTING.md#checks) fast. Use the existing light
  app builds, optimized audio tests, isolated timing runs and parallel
  sweeps. Advance download cleanup on a test clock. The local gate tests
  its fresh site once. Separate build folders keep different engine and
  interface flags from invalidating each other's compiled dependencies.
- Report each journey separately, including skips. Keep the first failed
  action, screenshot, audio status and timeline for a synthetic fixture.
  Show pending oracle differences and the last completed slow runs.
  Keep slow checks advisory or scheduled. A retry preserves the failure.
- Time each CI job and optimize the slowest. Separate compilation from
  suite time. Before adding runners, batch the ledger's web checks with
  a result per row. Reuse a tested site across jobs only with matching
  commit, profile, toolchain and digest. Keep an independent scheduled build.

## What should decide quality

| Risk | Evidence to collect |
| --- | --- |
| Harshness or aliasing | [DSP metrics](../crates/confu-render/tests/render/dsp_metrics.rs), [limits](../crates/confu-render/tests/render/golden.rs), affected frequencies and matched-level listening. Keep the existing 0.05 dB tolerance until an improvement is demonstrated. |
| Seek or bounce moves the beat | [Block-size matrix](../crates/confu-render/tests/render/determinism.rs), first differing frame, final release and tail. |
| Edit dropouts | [Real-time guards](../crates/confu-render/tests/render/realtime.rs) and [edit budget](../crates/confu-app/tests/budget.rs) plus the whole callback during graph swaps. |
| Late or missed touches | [Touch tests](TOUCH.md#tests), hit regions and actual touches on a narrow screen. Trace press, draw, queue and audible onset separately. |

The [callback stress test](../crates/confu-web/js/test/budget.test.js)
uploads a recording, rides its fader, changes routing and undoes the
change while playing. It records whole-callback and DSP p95, p99, worst
and over-budget counts on the test clock, with staging and telemetry
costs. Those counts measure computation time in the harness. Device
deadlines and audible delay need an actual audio device and loopback.
The browser journey reports whether slowdown reaches its audio thread.
Calibrate the provisional native slowdown factor of eight against a
floor device on battery in Auto before changing budgets.

## Delivery by milestone

What each milestone ships and its gate, then how to prove it.

| Milestone | Ships | Gate |
| --- | --- | --- |
| M0–M4, M7, M8 | Done: the frozen baseline, the core, engine, song, web host, renders and files | Every oracle render is exact, every legacy song loads, offline and live renders give the same bits, and the first version's library stays untouched |
| M5 Interface | `confu-widgets`, `confu-surface` (D2), `confu-app` with C12: device scene, transport, pads, SEQ; then in slices: first-load and edit-time measures, the mode contract (D4), side panels and drawers, knobs and step locks, tracks and keys, scenes, screen life, the web mirror (D6) | Ledger rows for those areas; owner plays a beat once panels, knobs and step locks land |
| M6 Modes | Playable slices in ledger order. Studio accessibility and views, MX-1 core and first blend, instruments, B5 and FX, B4 taps, mixer with R 128 and sidechains, settings (E4), time signatures, automation and scenes with A5, recording with A3, MIDI, Roll and press budgets | Each area's ledger rows |
| M9 Parity | GB-1 does what the first version does; PL-1 and MX-1 may be unfinished. Meet floor-device budgets, check screen readers, switch the root and verify rollback. Complete every row through M9 | The root serves the new app and `studio.oracle-rebase` passes |
| M10 Studio upgrades | Ready rows can proceed during development. Stems, PL-1's deck, media, jog, waves and key lock; MX-1's rack; the set on one clock, its takes, library and messages; MPE, more export formats, cue and inputs, treadle pedals, master multiband and mid/side, microtuning, pattern generators, stem separation after its research, final face art and the measured first-load pass | Each area's ledger rows |

### M6 · Controls, mixing and performance

**First blend.** The [bus tests](../crates/confu-engine/tests/engine/buses.rs)
and [resident blend](../crates/confu-song/tests/song/blend.rs) cover the
graph. The [native audition test](../crates/confu-cli/tests/cli/audition.rs)
checks sampled-kick playback, closed-fader isolation, cue trim, split
channels, the fade and missing recordings. In the browser operate cue,
play, fader and the outgoing track together. Monitor the incoming track
without recording it.

**GB-1.** Use shared controls on faces, pedalboard and mixer. Preserve the
always-on master limiter. Name the B4 taps before the sidechain key and
loudness read them. Exercise sidechain keys with a kick on unequal
latency paths. Verify the duck lands on the kick. Check the R 128 meters
against conformance signals before using their readings to judge a mix.
Measure the 30 ms mixer opening target with the real channel layout.

**Recording and MIDI.** Build A3 around heard events after repeat and
arpeggiation. Overdub must exclude sequencer playback. Test a chord,
a held arpeggio and punch-out against the target pattern and one undo.
Use the same clock for CAPTURE, MIDI clock, the metronome and song
position. Test tempo changes with program latency, a disconnected device
and a full queue with releases still owed. Keep device setup in Rust.

**Scenes, Roll and automation.** Follow the [touch rules](TOUCH.md).
Exercise two simultaneous hands, cancellation and release. Separate
saved scene assignments from the live fader. Check scene and step-lock
precedence at both ends and mid-fade. Reuse A5 for lanes, LFOs and
recorded paths. Removing modulation must restore the exact base value.
Keep time signatures, grid positions and MIDI song position consistent
through migration and reload.

**Playing test.** Repeat a phrase in uneven meter. Record a late hit,
change only the second occurrence, show the range before Copy or Clear
and identify what overrides an automated value. Keep transport and undo
reachable in a close view. Cancel a second touch while the first rides a
fader. Verify the audible result after undo and reload. Compare notes and
frames in the headless driver and the browser.

### M7 · Record, render and play on one clock

SHARE records from a B4 tap. For [B12](AUDIO-ARCHITECTURE.md), `confu render`
uses `Mixdown` on a saved song's first pattern, as the render and analyze
jobs do. Use `confu export` for the whole arrangement and its release
tail. `confu render` on a compiled patch retains engine latency for
worklet parity. The [native timing tests](../crates/confu-cli/tests/cli/render_origin.rs)
compare decoded samples at all supported job rates with an opening impulse,
unequal paths and a final release.

Use [analysis windows](CONTROL-PROTOCOL.md#jobs) for gain decisions.
Check the loudest section as well as the whole song, a mono fold, true
peaks and level-matched playback on small speakers before changing a mix.

### M8 · Trust the saved work

Cancel jobs within 100 ms. Preserve native sample rates and test lossless
PCM round trips. Pin audible pages during eviction. Recover the last durable edit
at every interrupted write, including a torn journal record. Test a full
disk, a schema upgrade and writer handover across tabs. Verify
that the first version's library is unchanged after the new app has saved.

Reopen a song, an exported track and a sampler WAV.
[Autosampling](SAMPLER.md#7-sampler-phases) reuses `confu_assets::take`.
Research the recorded instruments before extending it. Only key zones
need a saved change.

### M9 · Prove the switch is reversible

Check the Home Screen icon and the heaviest demo on actual devices.
Measure the bottleneck before changing voice layout. Without reported
output delay the browser can give only a lower bound.

Before changing the root, inspect every open row through M9. Only the
switch and subsequent rebase should remain. Resolve owner questions and
proposals. Get the owner's screen-reader check on the actual devices.
Verify both routes and rehearse the one-revert rollback. Keep the rebase in its own following commit.

### M10 · Complete the scheduled upgrades

**The set.** Capture stems in one
pass from frame zero with equal lengths. Sum the mix stems and subtract
the premaster signal. The residual must be below −120 dBFS.

Test deck jumps, slip return, jog and waveform position against engine
frames. Delay a page deliberately. The other deck must play on, the
missed page must be retriable and a seek must wait for ready audio.
Use the four-deck screen measurement before spending time on drawing
optimisations. Keep the set's messages and the agent command addressed
to the correct console.

Read a take's bar cues and tempo map back exactly. Load the same take on
a pad and a deck. Arm a ten-minute take, wait for ready pages and check
its start frame and beat jumps. Reload mixer settings and deck cues.

Check key lock with metrics and a level-matched listen. Test the effects
rack against the channel tempo. Compare standalone and default-set program
with matched latency and limiter settings.

**Then.** Follow ledger order for export formats and reports, input and cue
routing, MIDI out, clock, learn, per-note expression, extended WAV files,
pedals, master processing, tuning and pattern generators. Check for dropped
frames on long recordings. Keep new processors transparent at rest. Research separation quality,
licensing and phone cost before committing to a model. Finish face art,
caps and the first-load pass with measured size, start time and first
note. Project, Automation, group styling, fault light and the SHARE sheet
still need the owner's design review.

## Retiring the legacy oracle

The [G1 rules](ARCHITECTURE.md#g-quality-and-tooling) govern approval.
Rerun `cargo xtask oracle diff all` for current verdicts.

**Now.** Give each upgrade a direct test of the current contract. A changed
patch needs a structural comparison. A descriptor change needs version
and compatibility checks. A saved shape needs migration and round-trip
checks. For audio, compare timing, levels and the relevant signal property,
then listen at matched level. Preserve exact results where the contract
requires them. A digest alone cannot detect an improvement.

**Before cutover.** Keep the frozen manifest reproducible. Investigate
every unexpected difference. Show the owner what changed, why, the
affected fixtures and the evidence. Never carry a dated approval onto
a new hash. Recheck all verdicts before switching. The milestone command
can reject a proposal but cannot undo a deployment.

**After cutover, in `studio.oracle-rebase`.**

1. Reproduce the accepted outputs twice from the same clean revision and
   pinned toolchain. Check that every expected item is present and
   unchanged from the accepted result. Record the revision and toolchain.
2. Move the reference set to those outputs. Replace the two rebuild checks
   (`pattern.G1` and `m0.oracle-legacy`) with runnable coverage of the
   current references. Update `oracle.verdicts`, the diff checks, CLI help,
   CI cache and checkout assumptions, and the documentation together.
   Keep the history available in Git.
3. Clear old differences and retire the tagged rebuild. Prove a changed
   or missing reference fails and that an unapproved replacement cannot
   pass. Keep the owner's authority over later changes. Preserve import
   fixtures, DSP metrics and `tests/oracle/faces.json`, which still feeds
   interface tests.
4. Verify the replacement checks and all ledger partitions, including
   the phone journeys on their host. Run the full gate and milestone
   checks. A clean checkout must work without building the old CLI.
