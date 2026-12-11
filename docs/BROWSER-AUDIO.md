# Browser audio

[PLAN](PLAN.md#9-implementation-sequence) owns release order. This document
specifies how the browser host keeps playback reliable (review items
21–23), how to measure it, and the open checks. Physical touch-device
playback and live editing are the release gate. Instrument calibration is
in [instrument acoustics](INSTRUMENT-ACOUSTICS.md).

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

MIDI note-on velocity follows the source's response. Settings opens the
input ports without SysEx. Note releases follow the originating port and
channel; overlapping sources share one held pitch on a block. The selected
drum lane responds as a one-shot. Open: physical MIDI, wireless output
latency and low-latency device changes.

## Baseline and acceptance

- At 128 frames the callback interval is 2.90 ms at 44.1 kHz and 2.67 ms at
  48 kHz. The ARM64 Node harness measures whole WASM stress blocks at about
  1.5 ms p95 when publishing 13 analyzers and 1.45 ms without. It covers
  Rust DSP and display work, not worklet messaging, browser scheduling or
  routing.
- Use the demo and stress songs. Record commit, OS, browser, sample rate,
  route and thermal state. Play the demo in full and stress for 20 minutes
  while switching drawers, sweeping controls, inserting and moving pedals,
  releasing held notes during edits and using Keep. Check
  background/foreground and disconnect/reconnect independently. Run first
  on the iPhone 11 and older Surface, then a physical iPad and Android
  device before expanding supported-device claims.
- Gap detection uses a wired or external capture of a continuous pilot tone
  through the same worklet and edit sequence. Keep detected gaps,
  deliberate transport silence, OS interruptions and Bluetooth route
  changes as separate counts. Local diagnostics record peak queue depth,
  rejection and deferred-block counts, engine event loss and skipped
  display packets.
- **Release gate:** zero confirmed dropouts in the agreed demo and stress
  runs, correct transport after a route recovery and no stuck notes. Set
  numeric proxy budgets only after linking repeated warm Node runs to that
  gate.
- CI reports compressed WASM sizes: budgets 215 KiB for the engine and
  295 KiB for the document module (about 200 and 277 kB today). Review
  budget changes with the measured size and release impact.

### Physical capture procedure

1. Build the instrumented app with the production WASM. Serve the QA
   directory on a separate trusted HTTPS origin the device can reach. The
   tab is marked `[Audio QA]`.

   ```sh
   cd app
   npm run engine
   npx vite build --mode audio-qa --outDir ../target/app-audio-qa --emptyOutDir
   ```

2. Connect a stereo wired route to an external recorder: left and right
   discrete, fixed input gain, no automatic gain or noise suppression. The
   diagnostic build sends the left program channel and a 3 kHz pilot at
   −18 dBFS peak on the right, written after each quantum even while
   stopped. Use the normal build for the stereo listening pass.
3. Record stereo 16-bit PCM WAV. Leave one clean second for calibration,
   then run the demo and stress sequences. Log intentional interruptions
   and route changes. Choose capture times inside the active route and run
   the analyzer from the repository root:

   ```sh
   python3 scripts/check-audio-capture.py target/qa-capture.wav --start 2 --end 1205 > target/qa-capture.json
   ```

   Exit 0: no gaps. Exit 1: candidates found. Exit 2: invalid capture or
   calibration. The detector measures pilot amplitude in ~1 ms windows and
   marks windows more than 9 dB below the calibrated tone (synthetic tests
   cover a 128-frame mute at 48 kHz recorded at 44.1, 48 and 96 kHz).
   Review each candidate against the recording and log; use the program
   channel for clicks, repeated buffers and phase errors. Save the JSON
   with the device details.

## 1. Bounded controls and recovery

**Limits.** The worklet processes up to 16 batches or 12 KiB per block,
except a first atomic batch. Its backlog limit is 128 batches and 256 KiB,
with one oversized atomic transaction allowed alone. The host keeps eight
batches and 192 KiB in flight, caps its waiting lane at 64 messages and
256 KiB, and the workspace retains up to 32 document updates and 256 KiB
measured at the Rust exchange boundary.

**Validation.** The WASM entry validates a whole batch before applying any
record. A malformed batch increments a counter, warns and leaves the
worklet rendering; later valid commands apply without a transport gesture.
Processor exceptions take a separate rebuild path.

**Ordering.** Knob previews share the ordered lane with a replacement key:
adjacent previews for the same graph generation, slot and parameter
coalesce, and previews leave 16 batch slots and 12 KiB for ordered work.
Notes, timed controls, document commands, transport and topology are
barriers; releases and momentary punch records stay ordered and are never
evicted. Coalesced and rejected previews are counted separately. A live
graph load waits for prior credits; new-slot commands wait for the load and
its initial controls to be acknowledged. Document records wait for send
credit before the workspace forwards the next edit. Momentary controls use
a separate host path.

**Overload.** If a Rust event queue is full of releases, an overflowing
note-off becomes All Notes Off at that sample, so no voice hangs; losses
stay in the dropped-event count. Replaceable previews may be dropped at the
preview limit. On workspace overflow, waiting updates are replaced by one
full graph from the latest document; later edits fold into the next
snapshot by revision. Ordered host overflow disconnects the processor and
takes the canonical recovery below.

**Recovery.** On a processor exception, a rejected graph load, a
transport-post failure or five seconds without acknowledgement while
running, the app replaces the node inside the same AudioContext (at most
once per five seconds). It loads the current Rust document, restores
runtime sequencer settings and the user's play or pause intent, and resumes
from the last reported tick if the song is unchanged; a different song
starts stopped at the beginning. A same-song rebuild preserves transport; a
queued song switch loads fresh. Tails and held voices of the failed
processor are lost and its momentary controls released. A context that
needs a gesture uses tap-to-resume. Rebuilt sequencer lanes initialize at
the current loop, so recovery cost does not grow with playhead age.

Live graph transactions carry the current pattern, arrangement mode, mute
and fill controls for new sequencers, applied before the first render;
carried sequencers keep their state and scheduled controls. The worklet
rejects a whole graph acknowledgement whose initialization records fail
validation.

**Tests:** a Chromium test injects an exception into the render callback
and sees a replacement node on the same context, playing and paused;
another corrupts initialization records on a song switch; the engine
compares a rebuilt lane with a fresh seek 10,000 bars in.

**Open:** retire the oversized first-batch exception once document updates
have a bounded atomic staging path. Exercise recovery while holding
acknowledgements during an effect edit, a note and punch release and a
graph change, and compare with a clean load of the final document.

## 2. Telemetry outside the callback budget

Waveform and spectrum subscriptions have separate flags; the instrument
scope skips the FFT. Visible EQs and the mixer spectrum analyse at
staggered blocks and publish at 30 Hz. Rust groups non-peak FFT bins by
linear power before converting band maxima to dB. Telemetry travels in a
bank of four transferable packets labelled with the audio clock and graph
generation; the UI decodes and returns each one and discards frames from an
older generation. If the receiver stalls, audio continues and skipped
packets are counted. WAV capture and note events stay on engine paths.
Under reported underruns (`AudioContext.playbackStats`), the host pauses
spectrum and track scopes for 15 s; master meters keep running.

## 3. Graph preparation off the audio thread

Startup compiles engine WASM asynchronously before constructing the
worklet, with a byte fallback; the AudioContext resume stays inside the
user gesture. A compiler worker running the same engine build turns live
JSON patches into `CFP1`, a versioned little-endian format with resolved
descriptor and port indices, parameter and automation data, carry pairs
and execution order. The worklet checks counts, occupied slots, port
references and order before committing, and falls back to JSON if the
worker is unavailable. Saved songs, exported patches and offline WAV export
use their own paths.

Slot construction, live state moves and disposal run in the live WASM
instance (a worker pointer cannot reach its heap). Graph compilation walks
outgoing cables and takes the lowest ready slot; cycles fall back to slot
order. Carry pairs are indexed by destination, and scheduled parameter
changes follow their slot only when that module is reused. Pending timed
controls stay in tick order; the latest musical tick wins on a shared
frame. Two preallocated event queues serve incoming events and rebased
render pieces.

**Open:** use device dropout results to decide whether to stage
constructors and retirement in reusable live slots. Avoid shared-memory
deployment changes until a measured failure warrants them.

### Live edit acceptance

Use the existing wired capture and stress fixture. Attach one edit ID to
pointer input, prepare request/reply, worklet install, sample commit and
the first scheduled audible hit. Record install and retirement cost and
time the following render separately. Keep UI acknowledgement, render time
and touch-to-output timing as separate measurements. Label route changes,
processor recovery and deliberate silence in the capture.

A contended development run measured 2.681 ms p95 for a prepared carry
swap plus its following render at 48 kHz / 128 frames, against 1.486 ms in
the earlier run below. The newer run used existing build artifacts while
the Rust suite ran. Repeat on rebuilt artifacts with alternating case
order, cold and warm starts and idle and loaded CPU. Report p99, maximum,
over-budget count and longest consecutive run. Use the physical capture
to identify audible gaps before changing ownership. If installation dominates,
try reusable slot/routing scratch first. Stage costly constructors or
retirement within a measured budget; verify carried tails and releases.

Force a compiler timeout during playback. Count fallback loads, retry the
worker outside the rendering thread, and verify ordered edits survive
recovery. Exercise the largest legal transaction while notes and automation
run. Stage oversized batches into inactive storage and publish atomically;
cancel midway and compare output and final state against an uninterrupted
run. Keep queue credit and note-release ordering intact.

### Live swap baseline

After compiling the stress song as in [PLAN](PLAN.md#browser-playback-fixtures):

```sh
node scripts/measure-wasm-swaps.mjs target/wasm32-unknown-unknown/release/confu_web.wasm target/gb1-stress.patch.json
```

| Stress edit (ARM64 Node, p95) | JSON load | Prepared load | JSON + next block | Prepared + next block |
| --- | ---: | ---: | ---: | ---: |
| Carry existing graph | 0.330 ms | 0.070 ms | 1.728 ms | 1.486 ms |
| Insert/remove long reverb | 0.359 ms | 0.068 ms | 1.806 ms | 1.507 ms |

Worker compilation takes 0.32–0.42 ms p95. No WASM memory grows after the
initial load. CI compares prepared and JSON loads with native renders.

## Signal-path timing baseline

Track and return paths sum at their rendered sample positions. Fixed
latencies: the master limiter 216 samples at 44.1/48 kHz and 408 at 96 kHz
(two 2 ms smoothing stages plus 24 samples of detector slack; it nulls
against the delayed bus below threshold); the oscillator 16 samples; the 2×
and 4× oversamplers 23 and 28.5 samples round trip.

Samples from a fresh C4 note (velocity 0.8) to the pre-limiter bus: first
sample ≥ −120 dBFS, and in parentheses the first to reach 10% of the peak
within 20 ms. Flat mixer, master −18 dB, default sources (AcidLove in
Circuit voicing).

| Source | 44.1 kHz | 48 kHz | 96 kHz |
| --- | ---: | ---: | ---: |
| Shared oscillator | 16 (16) | 16 (16) | 16 (16) |
| AcidLove | 40 (45) | 40 (46) | 41 (53) |
| MonoCeros | 40 (50) | 40 (52) | 43 (71) |
| PolyPragmon | 16 (24) | 16 (25) | 18 (53) |
| Piano | 1 (3) | 1 (3) | 1 (6) |

**Insert bypass.** A cut insert passes dry at its original sample position;
the 10 ms linear bypass fade overlaps it with the delayed effect. Changing
Trails during a fade or tail blends the two policies over 10 ms. Because
the oversampled wet path is late, the fade midpoint cancels: at 660 Hz it
loses 13.3 dB on overdrive and 28.9 dB on distortion, and delaying the dry
branch by the oversampler latency cuts that to under 0.1 dB (overdrive
still loses 3.5 dB at 8 kHz from its own phase).

The audition compares the current fade, a 30 ms dry-delay ramp then a
10 ms wet fade, and a 4 ms fade at current timing, both directions with
reversals. Lowest 5 ms RMS during a 660 Hz switch, below the quieter
endpoint: 6.7–8.7 dB (current), 0.2–0.3 dB (aligned), 1.5–2.3 dB (short).
The aligned ramp bends pitch ~63 cents and adds ~2.9 dB to distortion's
first drum attack; the short fade adds ~1.6 dB switching off. **Open:** the
owner's listening choice; keep the current fade and saved mix timing until
then.

```sh
cargo test --release --locked -p confu-render --test bypass measure -- --ignored --nocapture
cargo test --release --locked -p confu-render --test bypass_audition -- --ignored --nocapture   # WAVs in target/bypass-review/
cargo test -p confu-render --test latency --locked -- --nocapture
cargo test -p confu-dsp four_x_identity --locked
```

## Storage and document wiring

- Song and preset transactions share one IndexedDB connection per tab,
  closed on a schema change. A failed write keeps the dirty revision for
  retry, with separate status for storage quota. Tests inject a quota
  failure, retry on the same connection, upgrade from another connection,
  and cover two-tab concurrent edits.
- Scene capture is an undoable song edit; the scene crossfader is live
  performance state. Same-session recovery restores its blend. Reload, song
  interchange and arrangement WAV use the saved base sound and scenes; Keep
  captures the performed blend.
- The workspace shares one parsed snapshot per Rust revision across view,
  save and export (0.29 ms p95 for the demo, 0.73 ms for stress). Tempo
  edits update Rust transport state and return the validated tempo with
  the revision.
- Keep takes are 24-bit WAV with a cue at every engine bar line, using the
  same sample conversion as timed controls; the worklet streams chunks the
  page lends and returns.
  [RIFF cue points](https://tactilemedia.com/info/MCI_Control_Info.html)

### Browser interaction profile

Run against the production preview from `app/`, with the same Chrome build
and CPU setting for both revisions. The script plays the demo and stress
fixtures with the Pixel 7 viewport and touch input; raw traces go in
`target/browser-profile/`.

```sh
npm run build
npm run preview
# In a second terminal in app/
node scripts/profile-browser.mjs http://localhost:5291/ baseline 4
```

Desktop ARM64 runs use 4× renderer throttling. Event Timing reports
interactions in 8 ms steps above 16 ms; use the trace for drags, layout,
paint and long tasks, and the wired capture for audio dropouts.
[W3C Event Timing](https://www.w3.org/TR/event-timing/) Current figures and
the next step for the mixer opening are in the [plan](PLAN.md#open-scope-by-area).

## After the playback gate

- Choose the insert bypass transition from the auditions above, then
  validate sends, automation and live edits before altering saved mix
  timing.
- Song links on the validated import with an explicit open-a-copy action,
  format limits, version checks and first-party face art for previews.
- Adjustable swing, MIDI input, stems and an agreed loudness target before
  more instruments. Product analytics need an agreed event list and data
  policy.
