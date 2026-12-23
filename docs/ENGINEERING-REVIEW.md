# CONFUstudio engineering review

**Recommendation.** Bring GB-1 to everything the first version does, switch
the site root to it, then finish PL-1 and MX-1 and the set. Make a song,
mix it, save, reopen and play it again: use that sequence to find
integration failures while the individual ledger rows are still small
enough to fix. Keep the same engine clock, signal path and document edits
across live playback, automation, export and recovery.

## Next session

Start with `cargo xtask status` and [the loop](../CONTRIBUTING.md#the-loop).
[The ledger](../rewrite/ledger.json) owns the scope and order;
[state](../rewrite/state.json) owns the unanswered questions.

The ledger's rows are in working order, grouped by the code they change,
so each part of the code is opened, changed and checked once. A batch
sets the order; a **slice** of it is one step: two to four rows that share
a test setup and end in something to play at `/next`.

1. **Look first.** Read the nightly runs (`gh run list --status failure
   -L 5`) and the owner's latest word. A broken journey or a changed mind
   goes before the next slice, not after the batch.
2. **Proof first.** Write one named test per row, sharing one setup. Run
   them against today's app and build only what fails. Break the
   behaviour once to see a test that passed at once go red.
3. **Check once.** While editing, run the one crate's tests and look at
   screens in a draft build (`cargo xtask web draft`). Then `ledger pass`
   on the slice's ids, one full gate and one push. The gate holds
   everything a push can fail on but the oracle and the journeys.
4. **Plan near, not far.** Cut only the next batch into slices, when it
   starts. A slice whose gate fails twice is cut again.

The owner designs the Project and Automation modes: rows that draw them
wait for that, and what those rows need underneath goes ahead.

The batches to the switch:

6. **Movement and scenes:** the lane and LFO, then the scenes. A pattern
   holds notes, a step lock changes one step, a lane or LFO moves a knob
   during a pattern, a scene is a whole mix to hold or fade to. The
   owner designs the Automation screen; its edits and undo come first.
7. **Recording and MIDI in:** one recorder (A3) for notes, chords, CAPTURE,
   knobs and what the strip holds. In order: the record key's table and its
   test, notes, then held effects as lanes, then MIDI devices and input.
   MIDI out, clock, learn, expression and the variation page follow the
   switch (M10).
8. **Groups and the screen:** groups, HOME, the fault light and the band
   party. The document edits behind groups exist. Looks come from the
   first version and the last design handover; a missing screen is drafted
   from today's tokens and parts, and the owner fine-tunes it later. Only
   the icon waits for the owner's drawing.
9. **Timing:** the press, page and mixer budgets, the floor device and
   sliced wave analysis, measured together on an idle machine.
10. **Export:** offline renders (B12) and jobs (E3), then WAV and SHARE.
11. **Saving:** the archive, the store, the journal and one writer.
12. **The switch:** the owner's checks in one sitting, then the root.

**One open song format.** The browser app writes no songs until batch 11,
so every change to the saved shape before then goes into one next format
version with one migration, and batch 11 freezes it. Until then a file
saved by the command line may not open in a later build: keep only
throwaway songs in it. Songs in released formats must always open.

When saving lands, prove the three passing rows that say "through reload"
in a real browser: the melodic step's chord, the acid bass and the saved
sound preset.

## Where time goes

`cargo xtask status` counts the rows.

- **Building, not testing.** Over two days of work (to 2026-12-22) test
  commands took 198 minutes, 24 of them running tests. So the crate edited
  most, `confu-app`, builds lightly for tests and drafts: an edit reaches
  its test in 6 s, not 40, and a picture in 3 s, not 50. Keep every other
  crate at full optimisation: the tests that render or time need it, and
  the document crates gain nothing.
- **The gate** runs test programs two at a time, the timed ones alone at
  the end, and builds the web modules beside them. Four of the five red CI
  runs of 2026-12-22 were the first download over its budget, which
  the gate now weighs.
- **Deploy.** Only CI gates `/next`: the gate's three parts and the JS
  tests, side by side ([Checks](../CONTRIBUTING.md#checks)). In one job
  they took 470 s on 2026-12-22, 126 s of it the render tests.
- **Render tests** share their long lists out over the cores
  (`support::on_every_core`). A new sweep over every module does the same,
  or one slow module holds up the whole run.
- **Release rows** build in the `ledger` profile, without link-time
  optimisation: 436 s to 229 s locally for the same 76 rows, every CPU
  budget still met.
- **Each package set builds its own engine.** `confu-render`'s
  dev-dependency turns on `heap-guard`, so a test run that leaves
  `confu-render` out builds `confu-engine` again. Locally this costs
  about 5 s after an engine edit; leave it.
- **Commits are cheap; gates are not.** A commit and push take seconds and
  CI runs while the next step starts. What one step costs is the local full
  gate and the context reload, so a step carries a slice, not one row.
  A larger step risks a late failure that is harder to find.
- **Push once per slice.** CI on `main` never cancels a run, so a second
  push waits behind the first. A run took 14 minutes on 2026-12-21 and
  5 on 2026-12-22, so a slice no longer waits for its batch.
- **Keep risks separate.** A passing meter display cannot establish
  loudness accuracy; a passing mixer interface cannot establish phase
  alignment. Merge rows into one test file, never into one assertion.
- **Measure progress by what plays.** A handoff gives the last green
  commit, what now works, any measured regression and the first remaining
  risk.

## What should decide quality

Start with the failure a player would notice. The repository already has
several ways to isolate it. Use the smallest relevant one while editing.

| Risk | Existing evidence | What to check on the change |
| --- | --- | --- |
| Harshness or aliasing | [DSP measurements](../crates/confu-render/tests/render/dsp_metrics.rs) and [metric limits](../crates/confu-render/tests/render/golden.rs) | Compare the affected frequencies, drive settings and level-matched sound. Keep the existing 0.05 dB test tolerance. Tighten the baseline only for a demonstrated improvement. |
| Timing changes after a seek | [Block-size matrix](../crates/confu-render/tests/render/determinism.rs) | Compare the same input and location across host and prepared block sizes. Check the first differing frame. |
| Dropouts while editing | [Real-time guards](../crates/confu-render/tests/render/realtime.rs) and [edit budget](../crates/confu-app/tests/budget.rs) | Separate the cost of preparing an edit from installing it and processing audio. Measure on the stress song in release mode. |
| A control feels late | [Platform budgets](PLATFORM.md) and [touch tests](TOUCH.md#tests) | Trace one press through frame draw, queue arrival and output. Record steady load separately from peaks and missed deadlines. |

The edit budget uses a provisional slowdown factor of eight. Get the
steady load requested in state before calibrating it. A native edit
benchmark cannot establish the oldest device's audio headroom.

## Delivery by milestone

### M6 · Controls, mixing and performance

**First blend.** Build on the [bus tests](../crates/confu-engine/tests/engine/buses.rs)
and [resident blend](../crates/confu-song/tests/song/blend.rs). They exercise a
common frame clock, live cue removal and a closed incoming fader. Prove a
flat MX-1 channel passes its input bit for bit. Check the gain curves,
isolator, filter, talk over and phones. Then operate play, cue, fader and
the outgoing track together in the browser. Solo the incoming cue in
split monitoring and verify the captured stereo program stays clean.

**GB-1.** Finish the instrument faces, pedalboard and mixer using the
shared controls. Put an undo test beside each document edit. Preserve the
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

### M7 · Record, render and play on one clock

SHARE records from a B4 tap. Compare offline and live output
at different block sizes. Keep bus summation order fixed. B12 calls for helper threads only if the stress export
falls below ten times real time on a phone-class core.

### M8 · Trust the saved work

Build storage and job contracts before their consumers. Cancel jobs
within 100 ms. Preserve native sample rates and test lossless PCM round
trips. Pin audible pages during eviction. Recover the last durable edit
at every interrupted write, including a torn journal record. Test a full
disk, a schema upgrade and writer handover across tabs. Keep the old
library read-only and verify it is unchanged after importing and saving.

Reopen a song, an exported track and a sampler WAV.

### M9 · Prove the switch is reversible

Run the heaviest demo on the floor device and measure the actual
bottleneck before changing voice layout. Keep press-to-frame, press-to-queue and audible latency separate.
A browser that omits output latency can only give a lower bound.

Before changing the root, inspect every open row through M9. Only the
switch and subsequent rebase should remain. Resolve owner questions and
proposals. Get the owner's library playback and screen-reader checks on
the actual devices. Verify both routes and rehearse the one-revert
rollback. Keep the rebase in its own following commit.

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

**Then.** Follow ledger order for export formats and reports, input and cue routing,
per-note expression, extended WAV files, pedals, master processing, tuning
and pattern generators. Test long input capture for dropped frames and
keep the new processors transparent at rest. Research separation quality,
licensing and phone cost before committing to a model. Finish face art,
caps and the first-load pass with measured size, start time and first
note. Keep unplanned product ideas outside this sequence.

## Retiring the legacy oracle

The [G1 rules](ARCHITECTURE.md#g-quality-and-tooling) govern approval.
At the review commit, `cargo xtask oracle diff all` produced 20 expected
results. Six matched the frozen version and ten matched approved changes.
The four proposals were `patch/gb1-demo`, `patch/gb1-stress`, `descriptors`
and `factory-song`. There were no unexpected results. Rerun the command
before acting on this snapshot.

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

## Boundaries for every step

Keep allocation, locks, I/O and unbounded work out of `process`. Prepare
graph and media changes off the audio thread. Verify deterministic block
sizes, continuity across graph swaps, native and web agreement, and the
real-time guards when those paths change. Preserve descriptor versions,
migrations, command fixtures, import-free worklet builds and size budgets.
Use the [architecture](ARCHITECTURE.md), [platform](PLATFORM.md) and
[product recipe](PRODUCTS.md#the-recipe) for the detailed contracts.
