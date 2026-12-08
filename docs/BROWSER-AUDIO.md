# Browser audio release plan

[PLAN](PLAN.md#9-implementation-sequence) owns release order. This document
records the implementation and acceptance checks for review items 21–23.
Worker preparation, bounded controls and scoped telemetry are on main.
Physical touch-device playback and live editing remain the release gate.
Instrument expansion follows that gate. The acoustic calibration of the
current instruments is tracked separately. [Instrument acoustics](INSTRUMENT-ACOUSTICS.md)

## Performance recording clock

Web Audio's output timestamp maps pointer, key and MIDI event time to an
AudioContext sample. While the output clock is starting, the host uses
current time, the reported base and output latencies, and the event's age.
The worklet translates that sample to an engine frame and asks the lane for
its rendered pattern and step. Rust keeps up to 64 grid transitions per lane,
and the worklet accepts at most the last two seconds. Seek, transport restart
and graph identity changes guard against stale writes. An event without a
valid target can still be auditioned. The recording grid uses nominal step
boundaries, with swing and microtiming applied at playback. Display throttling
and the animation frame do not enter the calculation.
[Web Audio output timestamps](https://www.w3.org/TR/webaudio/#dom-audiocontext-getoutputtimestamp)

MIDI note-on velocity follows the source's existing response. Settings opens
the input ports without SysEx. Note releases follow the originating port and
channel, with overlapping input sources sharing one held pitch on a block.
The selected drum lane responds as a one-shot. Physical MIDI, wireless output
latency, and low-latency device changes still need measurement.

## Baseline and acceptance

- At 128 frames the interval is 2.90 ms at 44.1 kHz and 2.67 ms at 48 kHz.
  The ARM64 Node harness measured 2.08–2.58 ms p95 on whole WASM stress
  blocks publishing 13 analyzers, and 1.44–1.47 ms without analyzers. The
  difference is about 0.6–1.1 ms. The harness covers Rust DSP and display
  work and excludes worklet messaging, browser scheduling and audio routing.
- Use the existing demo and stress songs. Record commit, OS, browser,
  sample rate, route and thermal state. Play the demo in full and stress for
  20 minutes while switching drawers, sweeping controls, inserting and
  moving pedals, releasing held notes during edits and using Keep. Check
  background/foreground and disconnect/reconnect independently. Run first
  on the iPhone 11 and older Surface, then add a physical iPad and Android
  device before expanding supported-device claims.
- For gap detection use a wired or external capture of a continuous test
  tone through the same worklet and edit sequence. Keep detected gaps,
  deliberate transport silence, OS interruptions and Bluetooth route
  changes as separate counts. Keep timing percentiles in the deterministic
  Node harness. Record peak queue depth, rejection and deferred-block
  counts, engine event loss and skipped display packets in local diagnostics.
- The release gate is zero confirmed dropouts in the agreed demo and stress
  runs, correct transport after a route recovery and no stuck notes. Before
  setting numeric proxy budgets, record repeated warm Node runs and link
  them to that gate. The current build is about 200 kB engine WASM and
  277 kB document WASM gzip. CI reports both compressed sizes and allows
  215 KiB for the engine and 295 KiB for the document module. Review
  changes to those budgets with the measured size and release impact. Preserve native/WASM parity and
  the Rust allocation test.

### Physical capture procedure

1. Build the instrumented app with the same WASM used for the production
   build. Serve the QA directory on a separate trusted HTTPS origin the
   device can reach. The browser tab is marked `[Audio QA]`.

   ```sh
   cd app
   npm run engine
   npx vite build --mode audio-qa --outDir ../target/app-audio-qa --emptyOutDir
   ```

2. Connect a stereo wired route to an external recorder. Keep left and
   right discrete, use a fixed input gain and disable automatic gain or
   noise suppression. The diagnostic build sends the left program channel
   and a 3 kHz pilot at −18 dBFS peak on the right. The worklet writes the
   pilot after processing the quantum, including while transport is
   stopped. DSP, graph edits, telemetry and Keep still process both song
   channels. Use the normal build for the separate stereo listening pass.
3. Record stereo 16-bit PCM WAV. After starting audio, leave one clean
   second for calibration, then run the demo and stress sequences above.
   Record timestamps of any intentional interruptions or route changes.
   Choose capture timestamps inside the active route, excluding recorder
   lead-in and teardown. Run the analyzer from the repository root.

   ```sh
   python3 scripts/check-audio-capture.py target/qa-capture.wav --start 2 --end 1205 > target/qa-capture.json
   ```

   A report with no gaps exits 0. Exit 1 means the detector found one or
   more candidates. Exit 2 means the capture or calibration is invalid.
   Review each candidate against the recording and interruption log. The
   detector measures pilot amplitude in approximately 1 ms windows and
   marks windows more than 9 dB below the calibrated tone. Synthetic
   tests cover a 128-frame mute at 48 kHz recorded at 44.1, 48 and 96 kHz.
   This checks for missing pilot energy through the callback and output
   route. Use the program channel and stereo listening pass to check
   clicks, repeated buffers, phase errors and graph errors with a
   continuous pilot. Save the JSON report with the device details and
   record the confirmed dropout and interruption counts separately.

## 1. Bound controls and recover while playing

The host and worklet send ordered transactions. The worklet processes up
to 16 batches or 12 KiB per block with an exception for the first atomic
batch. It accepts a backlog limit of 128 batches and 256 KiB, with one
oversized atomic transaction allowed alone. The host waits for the old
graph's credits before sending a live load.

1. Make malformed batches recoverable and observable. Validate the entire
   byte stream before mutating the engine, continue rendering and surface a
   warning and rejection count. Confirm valid commands that arrive afterward
   apply without a transport gesture. Keep actual processor exceptions on a
   separate rebuild path.
2. Coalesce only host-authored continuous previews with a matching graph
   generation, slot and parameter. Flush at note, timed control, persistent
   document command, transport and topology barriers. Keep releases and
   momentary punch stop records ordered. Never evict arbitrary older
   transactions, which may contain a release or committed edit.
3. Add a bounded ordered lane for committed controls and topology with
   explicit worklet credit or acknowledgement. Apply queued controls at
   the block budget even when a load is waiting. Preserve graph generation
   in queued control addresses. An overload may drop replaceable previews.
   Surface overflow on the ordered lane and reconcile canonical state before
   sending controls for a generation the worklet has not accepted. Test a
   stalled main thread, a large atomic edit, rapid note pairs, punch release
   and graph swaps under load. Retire the oversized first-batch exception
   only after document updates have a bounded atomic staging path.

Landed so far. The WASM entry checks the full batch before applying any
records. Malformed batches increment a counter and leave the worklet running.
If a Rust event queue is already full of releases, a distinct overflow
note-off turns into All Notes Off at that sample. This releases the affected
instrument's held voices early during overload and prevents a dropped
release from leaving a voice sounding indefinitely. Losses stay visible in
the dropped-event count. A duplicate release at the same offset remains
redundant.
In-progress knob updates share the ordered lane with an explicit replacement
key. Adjacent previews for the same target coalesce and previews leave 16
batch slots and 12 KiB available for ordered work. The queue tracks coalesced
and rejected previews separately. The host now uses a window of eight
in-flight batches and 192 KiB, with an oversized transaction traveling
alone. A live graph load waits for prior credits, and new-slot commands
wait for the load and its initial controls to be acknowledged. The audio
thread drains old controls only under its normal block budget. The main
thread retains up to 32 waiting document updates and 256 KiB measured
at the Rust exchange boundary. Document records wait for send credit
before the workspace forwards the next edit. On overflow, the workspace
replaces waiting updates with one full graph from the latest document.
A same-song rebuild preserves the engine transport. A queued song switch
still loads fresh. Momentary controls use the separate host path. The
host caps the waiting lane at 64 messages and 256 KiB, with a single
oversized atomic message allowed alone. Replaceable previews can be
dropped at the preview limit. Ordered overflow disconnects the old
processor and uses the same canonical recovery as a processor fault.
The worklet warns and continues rendering if its own queue rejects a batch.

Place the backlog bound at both producers. `BlocksWorkspace.send` can
retain document updates behind a load acknowledgement even while the
`EngineHost` queue is short. Count waiting records and bytes before
retaining them. When a workspace connection exceeds the budget, stop
admitting deltas for that connection and use a single fresh graph from
the current Rust document after the outstanding transaction settles.
During the fresh load, fold later edits into the next snapshot by
revision. Keep the worklet acknowledgement as the boundary for new slot
addresses and preserve a separate path for releases.

Exercise recovery by holding acknowledgements while editing an effect,
triggering and releasing a note and a punch, and changing the graph.
Compare the recovered graph and values with a clean load of the final
document. Repeat with a processor exception, a song switch during
recovery and a deliberately paused transport. Restore the last reported
playhead and the user's play or pause intent. Momentary controls from
the failed connection must be released. A context that needs a browser
gesture uses the existing tap-to-resume state.

On a processor exception, a rejected graph load, a transport-post
failure or five seconds without acknowledgement while the context is
running, the app replaces the node inside the existing AudioContext.
It loads the current Rust document, restores runtime sequencer settings
and resumes from the last reported tick if the song is still the same.
A different song starts with a stopped playhead at the beginning.
Restarts are spaced at least five
seconds apart to avoid repeatedly starting a failing graph. The rendered
tail and held voices disappear with the failed processor. The app restores
transport intent, including pause. A Chromium browser test injects an
exception into the real render callback and observes a replacement node
on the same context in both states.
Rebuilt sequencer lanes initialize at the current loop, so an overflow
late in a session does not expand the callback's work with the age of the
playhead. The engine regression compares the rebuilt lane with a fresh
seek 10,000 bars into a song.

Live graph transactions include the current pattern, arrangement mode,
mute and fill controls for newly constructed sequencers. The worklet
applies them before the first render. Carried sequencers retain their
state and scheduled controls. A workspace overflow rebuilds against the
latest document with momentary fill released. The worklet rejects an
entire graph acknowledgement when the graph's initialization records
fail validation. The browser test corrupts those records on a song
switch and verifies recovery at the start of the new song.

### Keep bar cues

Keep writes stereo PCM16 with cues for the engine bar lines inside the
captured audio. The bar clock uses the same sample conversion as timed
controls, including tempo changes during playback. The worklet keeps a
fixed-size cue history alongside the bounded audio ring. The WAV cue
offsets are relative to the stored PCM and the copy still runs in
32 KiB chunks. Keep is a rolling capture sized from the current tempo.
Whole-bar sampler extraction is tracked under [SAMPLER](SAMPLER.md).
[Microsoft and IBM RIFF cue-point specification](https://tactilemedia.com/info/MCI_Control_Info.html)

## 2. Keep telemetry out of the callback budget

1. Give waveform and spectrum subscriptions separate flags. A waveform
   needs the short scope display only. Frequency analysis belongs to visible
   EQ graphs. Keep each active EQ at its current display cadence and spread
   analysis across the blocks within that interval. Profile zero, one,
   actual visible-chain and synthetic maximum analyzer counts.
2. Pack metrics, scopes, note events and module values into bounded reusable
   buffers. Label frames with the audio clock and graph generation. Decode
   on the main thread. Recycle a small fixed bank and discard stale visual
   frames when the UI falls behind. Test maximum taps, generation changes,
   transport transitions, variable render quanta and a starved receiver.
   Note-on flashes can degrade gracefully. Musical events stay in the engine.
3. If the measured callback still misses the device gate, pass bounded audio
   windows to a worker and move FFT and peak hold there. Check analysis age,
   response at low frequencies and stale frames after a tap changes. Retain
   the easy-to-measure native path for offline renders and tests.

Landed so far. The GB-1 sends independent waveform and spectrum flags. The
instrument scope skips the FFT. Visible EQs and the mixer spectrum sample
at staggered times and publish at 30 Hz. In one sequential ARM64 Node
comparison on 3,000 stress blocks with 13 analyzers, p95 on publishing
blocks fell from 2.064 to 1.510 ms and all-block p99 from 2.046 to 1.617 ms.
The no-analyzer comparison was 1.454 and 1.450 ms on publishing blocks.
These are whole WASM blocks. Worklet telemetry now writes into a bank of
four transferable packets. The UI decodes and returns each buffer, and
discards frames from an older graph generation. If the receiver stalls,
audio continues while visual packets are skipped and counted. WAV capture
and note events keep their existing engine paths. Buffer-return handlers
rebind views on the audio thread, and physical-device dropout and browser
packaging timing still need measurement.

Rust spectrum analysis now groups non-peak FFT bins by linear power before
converting the band maxima to dB. Bin interpolation and the band display
floor are unchanged. Tone and noise fixtures at 44.1, 48 and 96 kHz match
the previous spectra exactly. In ARM64 Node, 13 taps on the same oscillator
averaged 50.0 → 38.2 µs per render block across 8,192 blocks. On the full
stress graph the 13-analyzer all-block p99 was 1.565 → 1.544 ms in one
paired run, and the publishing-block p95 was about 1.49 ms in both builds.

## 3. Prepare the graph off the audio thread

Startup compiles engine WASM asynchronously before constructing the
worklet, with a byte fallback if the browser cannot pass the compiled module.
The AudioContext resume request stays inside the user gesture.

The host hands live patches to a dedicated compiler worker. It uses the
same engine build and compiles the JSON patch to `CFP1`, a versioned
little-endian runtime format with resolved descriptor and port indices,
parameter and automation data, carry pairs, and execution order. The
worklet checks counts, occupied slots, port references and order before
committing. The existing credit barrier keeps edits and note releases
ordered by graph generation. The app can fall back to JSON if the worker
is unavailable. Saved songs, exported patches and offline WAV export still
use their existing paths.

Slot construction, live state moves, decoded-record allocation and disposal
still run in the live WASM instance. A pointer from the worker's isolated
instance cannot reference the live instance's heap. Use device dropout
results to decide whether to stage constructors and retirement in reusable
live slots. Measure those phases independently if a device misses the gate.
Keep carry state, tails, bypass fades and scheduled events sample-exact
through churn. Avoid deployment changes for shared memory until a measured
failure warrants that design.

The prepared decoder now reserves list storage once after checking the
count against the packet and format limits. In a warmed ARM64 Node probe
that repeatedly loaded the same prepared 61-slot carry graph, load-call
p95 fell from roughly 31 to 17 µs over 3,000 measured swaps per run.
This isolates the load call from rendering, worklet messaging and UI work.

### Live swap baseline

After compiling the stress song as in [PLAN](PLAN.md#browser-playback-fixtures),
run the churn benchmark against the release WASM.

```sh
node scripts/measure-wasm-swaps.mjs target/wasm32-unknown-unknown/release/confu_web.wasm target/gb1-stress.patch.json
```

The ARM64 Node run checked 160 carried-graph swaps and 160 live
insert/remove operations for a long stereo reverb in front of the limiter,
per format. All preserved transport. No WASM memory growth occurred after
initial load during these runs.

| Stress edit | JSON load p95 | Prepared load p95 | JSON load plus next block p95 | Prepared load plus next block p95 |
| --- | ---: | ---: | ---: | ---: |
| Carry existing graph | 0.330 ms | 0.070 ms | 1.728 ms | 1.486 ms |
| Insert/remove long reverb | 0.359 ms | 0.068 ms | 1.806 ms | 1.507 ms |

Worker-side compilation took 0.318–0.417 ms p95 in the same Node proxy.
The figures include the WASM call and input copy. Browser messaging and
physical output gaps require separate measurement. The worklet ports and
transport were verified in Chromium desktop and phone emulation. CI
compares prepared and JSON loads with the native instrument, demo and
stress renders. A held piano carries and releases sample for sample
through a slot move in the prepared graph test.

## Signal-path timing baseline

The current engine sums track and return paths at their rendered sample
positions. The master limiter adds 216 samples to both channels at 44.1 and
48 kHz and 408 at 96 kHz (two 2 ms smoothing stages plus 24 samples of
detector slack). Its output nulls against the delayed pre-limiter bus
below threshold. The oscillator has 16 samples of fixed DSP latency.
The 2× and 4× oversamplers have 23 and 34.5 samples of round-trip delay
respectively. The full pedal can add frequency-dependent phase shift.

The table gives samples from a fresh C4 note at velocity 0.8 to the
pre-limiter master bus. Each onset is the first sample at or above
−120 dBFS peak in either channel. The number in parentheses is the first
sample to reach 10% of the peak in the first 20 ms. The mixer is flat,
the master gain is −18 dB, and the sources use default settings except
AcidLove uses Circuit voicing. The shared oscillator starts with the
graph and serves as a timing reference.

| Source | 44.1 kHz | 48 kHz | 96 kHz |
| --- | ---: | ---: | ---: |
| Shared oscillator | 16 (16) | 16 (16) | 16 (16) |
| AcidLove | 40 (45) | 40 (46) | 41 (53) |
| MonoCeros | 40 (50) | 40 (52) | 43 (71) |
| PolyPragmon | 16 (24) | 16 (25) | 18 (53) |
| Piano | 1 (3) | 1 (3) | 1 (6) |

These are cold-start measurements of a single pitch. Envelopes, oscillator
phase, patch settings and hammer excitation affect the result. The onset
values stay as measurements. The fixed delays belong to their specific
DSP stages.

With default controls and a small impulse, the overdrive peaked at
samples 36/36/37 and the distortion at 35/35/35 across the three rates.
A fully cut insert passes dry at its original sample position. Its
bypass crossfade overlaps that dry signal with the delayed effect.
Changing Trails during a cut fade or a ringing tail now blends the
two bypass policies over 10 ms. Turning Trails off on a ringing pedal
keeps its input closed while the tail fades, then returns to exact dry.
The regression exercises the prepared graph swap used by the pedalboard
and checks the result at different host block sizes.
The wet-only digital delay return keeps the direct path at unity while
its left and right repeats arrive at 250 ms and 500 ms in the tested
120 BPM patch.

The odd branch of each half-band decimator is a single delayed center
tap. It now stores 12 samples per stage instead of using the 48-sample
mirrored FIR history. The even FIR and the delay are unchanged. In a
48 kHz ARM64 Node probe with 16 stereo distortion pedals, p95 fell
from 1.46–1.47 to 1.45 ms for 128-frame blocks, with identical output.

Preserve current song timing. Prioritize a phase-aligned transition
prototype for oversampled inserts before changing bus sums. Measure a
coherent parallel null and the bypass transition at low and high
frequencies, and retain the tempo-synced return timing. Check live
carry, automation and the real-device budget before introducing delay
state into routing.

The steady-tone midpoint probe runs the actual pedal DSP at 48 kHz. It
matches the dry and wet fundamental magnitudes to isolate cancellation.
With default pedal controls at 660 Hz, the current midpoint lost 13.33 dB
on overdrive and 28.92 dB on distortion. Delaying the dry branch by 34.5
samples reduced the losses to 0.08 and 0.01 dB respectively. Overdrive
still has frequency-dependent phase. At 8 kHz the delayed candidate lost
3.46 dB, versus 0.01 dB with the current fade. A transition that inserts and
removes the delay also changes the timing of the dry waveform. Keep the
current bypass until a full switch in both directions can be auditioned
on notes and drums, including rapid re-toggles and the return to exact dry.

```sh
cargo test --release --locked -p confu-render --test bypass measure -- --ignored --nocapture
```

The full-switch audition compares the current 10 ms linear fade, a 30 ms
dry-delay ramp followed by a 10 ms wet fade, and a 4 ms smooth fade at
the current timing. It runs both directions and reverses the switch twice
mid-transition. Every version is bit-exact when bypassed and stays on
the existing sample timeline at rest. The files use one gain per source
and pedal across the three versions.

At 660 Hz, the lowest 5 ms RMS during a switch fell about 6.7–8.7 dB
below the quieter endpoint with the current fade, 0.2–0.3 dB with the
aligned prototype and 1.5–2.3 dB with the short fade. The dry-delay
ramp can shift pitch by approximately 63 cents during the ramp itself.
It also increased distortion's first 10 ms drum attack on engagement
by about 2.9 dB in this fixture. The short fade kept the original dry
timing and produced a roughly 1.6 dB larger drum attack when switching
distortion off. Keep the existing fade pending a listening comparison
of these trade-offs.

```sh
cargo test --release --locked -p confu-render --test bypass_audition -- --ignored --nocapture
```

Compare the aligned, short and current WAVs in `target/bypass-review/`.
Listen for the sustained 660 Hz dip, pitch motion during the return to
dry and changes to the first snare or kick transient after each switch.

```sh
cargo test -p confu-render --test latency --locked -- --nocapture
cargo test -p confu-dsp four_x_identity --locked
```

## Storage and document wiring

- Song and preset transactions share one IndexedDB connection per tab.
  The connection closes on a schema change. Failed writes leave the dirty
  revision available for retry, with separate status for storage quota.
  The browser regression injects a quota failure during a save, retries
  on the same connection and verifies that another connection can upgrade
  the schema. The two-tab recovery test still covers concurrent edits.
- Scene capture is an undoable song edit. Moving the scene crossfader is
  live performance state. Same-session audio recovery restores its blend.
  Reload, song interchange and arrangement WAV use the saved base sound
  and scenes. Keep captures the performed blend. The workspace shares one
  parsed snapshot per Rust revision across view, save and export, so a
  crossfade or storage status change reuses the current snapshot.
  A warm ARM64 Node probe of 1,000 reads measured 0.29 ms p95 for the
  19.6 kB demo snapshot and 0.73 ms p95 for the 53.3 kB stress snapshot,
  including decoding, parsing and padding the patterns. These measurements
  cover the document exchange.

### Browser interaction profile

Run against the production preview from `app/`. Use the same Chrome
build and CPU setting for both revisions. The script runs the demo and
stress fixtures with the Pixel 7 viewport and touch input. Raw Chrome
traces go in `target/browser-profile/`.

```sh
npm run build
npm run preview
# In a second terminal in app/
node scripts/profile-browser.mjs http://localhost:5291/ baseline 4
```

The desktop ARM64 measurements use 4× renderer throttling. The browser
reports first contentful paint, and the runner records when the pads
become available. Event Timing reports observed interactions in 8 ms
increments with a 16 ms reporting threshold. Use the trace for continuous
drag, layout, paint and long tasks. These measurements cover the browser
renderer. Use the wired capture procedure for audio dropout evidence.
[W3C Event Timing](https://www.w3.org/TR/event-timing/)

The drawer trace found repeated size reads and style writes during effect
mount. Only Marsattacks and Punch position a knob on the print. Observe
those two faces and reuse the dimensions from the observer callback.
Three comparison runs reduced the largest drawer task from 64–73 ms
to 51–56 ms for the demo and from 75–85 ms to 63–74 ms for stress.
The observed interaction latency varied more across runs. Opening the
mixer still has a layout and component-mount cost and merits its own
trace before another change.

Tempo edits now update the Rust transport state and return the validated
tempo with the revision. The workspace shares the rest of the snapshot.
The isolated stress edit fell from 324 µs to 4 µs p95 across 1,000
changes in ARM64 Node. In one production-browser run, p95 animation
callback cost during the stress tempo sweep fell from 6.6–6.9 ms to
2.9 ms. The mixer EQ preview computes a set of coefficients once per
curve. Its 48-point shaped response fell from 23 µs to 14 µs p95,
with identical responses for flat settings and three shaped curves.

## After the playback gate

- Compare the [oversampled bypass auditions](#signal-path-timing-baseline)
  before choosing a transition. Validate sends, automation and live edits
  before altering saved mix timing.
- Build song links on the existing validated import with an explicit
  open-a-copy action, format limits and version checks. Use first-party
  face art for social preview. Preserve local editing and file interchange.
  Start R4 activation with the curated demo and touch-first editing.
- Prioritize adjustable swing, MIDI input, stems and an agreed loudness
  target before more instruments. Keep local measurements first. Any
  product analytics need a separately agreed event list and data policy.

### Render-graph event storage

The engine reuses two preallocated event queues for incoming events and
rebased render pieces. Outgoing and host queues still belong to each slot.
This removes two queue allocations per slot created during a graph edit and
keeps the existing event limit and drop counters. On ARM64 Node at 48 kHz
and 128 frames, the WASM linear memory size immediately after a cold JSON
load fell from 14,144 to 13,888 KiB for the 61-slot stress project and from
8,640 to 6,592 KiB for a synthetic graph of 256 disconnected oscillators.
These are committed WASM pages, which include allocator overhead.

The renderer walks sorted parameter events and consumes each piece's event
range once. It carries the most recent note-on's tick across the host block
boundary, so a note-retriggered LFO sees it at the next 32-frame update.
The regression schedules notes between updates and at block ends, then
compares the audio bit-for-bit across host block sizes.

In a synthetic ARM64 Node probe at 48 kHz, a single 128-frame oscillator
block with 256 queued parameter events took 203 → 77 µs at p95. With 32
events it took 5.0 → 3.5 µs. An empty control block took roughly 1.7 µs
in both versions. The probe schedules alternating frequency and level
changes at two records per frame, measures the render call alone and
checks the final block against the previous engine byte-for-byte.

Graph compilation walks each source's outgoing cables and uses the lowest
ready slot to preserve the established order. Cycles still fall back to
slot order. Live swaps index carry pairs by destination. Scheduled
parameter changes follow their original slot only when that module is
actually reused. A pending frequency edit can no longer land on a
replacement instrument's unrelated parameter. The prepared stress swap
still measured about 0.06 ms at p95 in the local ARM64 Node harness.

Pending timed controls stay in tick order. If a seek or sample rounding
puts several changes to one parameter on the same frame, the latest
musical tick takes effect. The renderer visits only the due prefix of the
queue and retains events it cannot deliver. Frame conversion saturates
for ticks beyond the representable frame range.
