# CONFUstudio engineering review

**Recommendation.** Finish the playable path through all three products.
Make a song on GB-1, record a take, cue it on PL-1 and mix it into the
running song on MX-1. Save, reopen and play it again. Use that sequence
to find integration failures while the individual ledger rows are still
small enough to fix. Keep the same engine clock, signal path and document
edits across live playback, automation, export and recovery.

## Next session

Start with `cargo xtask status` and [the loop](../CONTRIBUTING.md#the-loop).
This review records the plan at `c58ce51`. Follow live status when it moves
on. [The ledger](../rewrite/ledger.json) owns the scope and order.
[State](../rewrite/state.json) owns the unanswered questions.

The browser blend shares the native two-source graph and adds the prepared
WAV import and split monitor. Its browser journey checks the outgoing
song, incoming deck and mixer together. The native blend test checks
capture at the program tap. Keep those proofs with the respective signal
paths as the set grows.

The GB-1 Acid scenarios cover the live arrangement swap and step locks
independently. The swap test checks the first block at the running playhead.
The face test checks cutoff and waveform locks, reload and Accent Note.
The Piano scenario checks audition with the transport stopped and saves a
step's pedal position separately from the base sound. The lower-left GB-1
tab switches the track pads between selection and playing each track's
root or drum voice. Its test checks two fingers and a release across a mode
change. The landscape drawer test checks PolyPragmon’s Release fader
at tablet width. The browser journey uses a touch swipe and closes the
dialog by touch. The synth face test scrolls through every section on both
instruments and checks that End edits Bend and Undo restores it.
PolyPragmon draws both chorus delays from its DSP model. The resize test
counts board builds across compact, intermediate and full-height MX-1
layouts and moves a fader after resizing. Next, slice long-sample waveform
analysis so progress can reach the interface during the scan.

Run the focused crate tests while editing. For a browser assertion change,
rerun the journey script against the assembled site. Rebuild when its
production inputs change. Use `ledger pass` for the final evidence and one
full gate for the green step. The home-screen icon, scale and chord choices,
and the oldest test machine's steady load remain owner decisions.

## Where time goes

The ledger review combined 24 open rows into 11. It kept the 216 passing
rows intact and left 138 open across M5–M10. One local full gate took
8 minutes 11 seconds. Timing varies with the machine and build cache. The best
immediate saving is to avoid paying for a full suite, commit, push and
context reload for every variant of one behaviour.

- **Share fixtures.** One parameterised pedal test should identify which
  of three faces lost which binding. One simulated press can time both
  the frame and the engine queue, with each budget failing independently.
  Keep separate cases for mobile layouts, gestures and undo.
- **Separate risks.** A passing meter display cannot establish loudness
  accuracy. A passing mixer interface cannot establish phase alignment.
  Keep conformance signals, audio comparisons and device journeys
  independently diagnosable. A failing case keeps the row open.
- **Keep the feedback loop short.** Run the focused check on each edit.
  Use multi-ID `ledger pass` for one coherent step, then the full gate.
  The command groups identical checks and can save partial success.
  Review the diff before committing. CI already batches compatible tests
  and checks that filters actually ran. Preserve nightly coverage.
- **Measure progress by what plays.** In a handoff give the last green
  commit, the test or journey that now works, any measured regression and
  the first remaining risk. Recompute the queue from status. Avoid a
  second backlog or a running diary.

## What should decide quality

Start with the failure a player would notice. The repository already has
several ways to isolate it. Use the smallest relevant one while editing.

| Risk | Existing evidence | What to check on the change |
| --- | --- | --- |
| Harshness or aliasing | [DSP measurements](../crates/confu-render/tests/dsp_metrics.rs) and [metric limits](../crates/confu-render/tests/golden.rs) | Compare the affected frequencies, drive settings and level-matched sound. Keep the existing 0.05 dB test tolerance. Tighten the baseline only for a demonstrated improvement. |
| Timing changes after a seek | [Block-size matrix](../crates/confu-render/tests/determinism.rs) | Compare the same input and location across host and prepared block sizes. Check the first differing frame. |
| Dropouts while editing | [Real-time guards](../crates/confu-render/tests/realtime.rs) and [edit budget](../crates/confu-app/tests/budget.rs) | Separate the cost of preparing an edit from installing it and processing audio. Measure on the stress song in release mode. |
| A control feels late | [Platform budgets](PLATFORM.md) and [touch tests](TOUCH.md#tests) | Trace one press through frame draw, queue arrival and output. Record steady load separately from peaks and missed deadlines. |

The edit budget uses a provisional slowdown factor of eight. Get the
steady load requested in state before calibrating it. A native edit
benchmark cannot establish the oldest device's audio headroom.

## Delivery by milestone

### M6 · Controls, mixing and performance

**First blend.** Build on the [bus tests](../crates/confu-engine/tests/buses.rs)
and [resident blend](../crates/confu-song/tests/blend.rs). They exercise a
common frame clock, live cue removal and a closed incoming fader. Prove a
flat MX-1 channel passes its input bit for bit. Check the gain curves,
isolator, filter, talk over and phones. Then operate play, cue, fader and
the outgoing track together in the browser. Solo the incoming cue in
split monitoring and verify the captured stereo program stays clean.

**GB-1.** Finish the instrument faces, pedalboard and mixer using the
shared controls. Put an undo test beside each document edit. Preserve the
always-on master limiter. Exercise sidechain keys with a kick on unequal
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

Name the B4 taps before building stems or SHARE. Capture stems in one
pass from frame zero with equal lengths. Sum the mix stems and subtract
the premaster signal. The residual must be below −120 dBFS. Compare
offline and live output at different block sizes. Keep bus summation
order fixed. B12 calls for helper threads only if the stress export
falls below ten times real time on a phone-class core.

Test deck jumps, slip return, jog and waveform position against engine
frames. Delay a page deliberately. The other deck must play on, the
missed page must be retriable and a seek must wait for ready audio.
Use the four-deck screen measurement before spending time on drawing
optimisations. Keep the set's messages and the agent command addressed
to the correct console.

### M8 · Trust the saved work

Build storage and job contracts before their consumers. Cancel jobs
within 100 ms. Preserve native sample rates and test lossless PCM round
trips. Pin audible pages during eviction. Recover the last durable edit
at every interrupted write, including a torn journal record. Test a full
disk, a schema upgrade and writer handover across tabs. Keep the old
library read-only and verify it is unchanged after importing and saving.

Reopen a song, an exported track and a sampler WAV. Read a take's bar
cues and tempo map back exactly. Load the same take on a pad and a deck.
Arm a ten-minute take, wait for ready pages and check its start frame and
beat jumps. Reload mixer settings and deck cues.

### M9 · Prove the switch is reversible

Check key lock with metrics and a level-matched listen. Test the effects
rack against the channel tempo. Compare standalone and default-set program
with matched latency and limiter settings. Run the heaviest demo on the
floor device and measure the actual bottleneck before changing voice
layout. Keep press-to-frame, press-to-queue and audible latency separate.
A browser that omits output latency can only give a lower bound.

Before changing the root, inspect every open row through M9. Only the
switch and subsequent rebase should remain. Resolve owner questions and
proposals. Get the owner's library playback and screen-reader checks on
the actual devices. Verify both routes and rehearse the one-revert
rollback. Keep the rebase in its own following commit.

### M10 · Complete the scheduled upgrades

Follow ledger order for export formats and reports, input and cue routing,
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
