# Audio architecture

## A. Time and events

**A1 One clock.** The engine's output frame is the only time.
- `Frame(u64)` counts output frames. Musical position is `f64` ticks (960
  per beat), derived from a segment anchor in closed form, never
  accumulated: constant tempo as before (so ported renders stay
  bit-exact), or a ramp linear in ticks via `expm1`/`ln1p`. The engine
  starts a segment at each tempo change and splits the block there.
- `tick_at` and `frame_of` are the only converters. Input timestamps become
  frames once at the host edge (browser: `getOutputTimestamp`, re-sampled
  often; MIDI shares the same time base). Telemetry carries frames.
- MIDI clock out, sync and schedules derive from the same counter; the wall
  clock drives animation only.
- Check: frame → tick → frame within one frame, monotonic and identical at
  every block size; a lint refuses wall-clock reads outside animation.

**A2 One event stream.** Every note and parameter change is an event.
- `Event { offset: u32, kind, flags }`, sorted per block with a total
  order at equal offsets (releases, gesture start, params, gesture end,
  note-on, expression); the order is also the priority in a full queue.
  Kinds: `NoteOn { id, pitch, velocity }` (pitch in octaves from C4
  carries tuning), `NoteOff { id, pitch }`, `NoteChoke`, `NoteExpr { id,
  pitch | pressure | timbre | pan | gain, value }` with absolute values,
  `Set`/`Lock`/`Unlock { param }`, `GestureBegin/End`, `AllNotesOff`.
  Flags: `LIVE`, `DONT_RECORD`. Voices report `NoteEnd` back. No transport
  event: a block is split where the transport changes.
- Note ids are minted at the host edge; MIDI 1, MPE and MIDI 2.0 per-note
  addressing map onto them.
- Producers (pads, keys, roll, MIDI in, `ui.pointer`, assistant) write
  frame-stamped events into their own SPSC ring; the engine merges them with
  sequencer, repeat and arpeggiator output. Capacity is per frame (the block
  size is not fixed); overflow and late events are counted, never allocated,
  and note-offs are never dropped. A live note lasts at least one frame:
  releases sort first, so a release due on its start's frame moves one
  frame later.
- Check: a recorded input log renders the same hash every run; soak ends
  with overflow and late counters at zero.

**A3 Record what was heard.** Recording taps the event stream after repeat
and arpeggiator, where sequencer playback never passes, so overdubs never
double. The session writes notes as they are played, so the next loop
sounds them, and a take is one undo step. Pads are quantized per the
owner setting; notes a repeat or arpeggio made keep their own time. Those
are already on the engine clock, so only presses are moved earlier by the
program latency. An always-on ring of the last 4096 events
lets CAPTURE keep what was played before record. Audio is recorded from B4
taps.
- Check: pads with repeat while recording → document notes equal the events
  heard.

**A4 Parameters.** Each param declares smoothing: none, linear,
exponential or multiplicative (ms; multiplicative for Hz, times and
ratios), oversampling-aware. One `Smoother` in `confu-dsp`; settled, it
returns its target exactly. A module may update costly coefficients at its
own control rate (4, 8 or 16 frames), counted per sample so block size
never moves it, and restarted by each note so a note's first sample hears
its params. `ramp_frames` defines a linear segment. The smoother applies
only to unramped changes.
- Check: a step across a param's whole range is no rougher than the module
  held at either end or swept in 50 ms.

**A5 One modulation model.** Automation, LFOs, MIDI CC, macros and touch
expression are sources in one matrix per target: base + sum of mods in the
normalized domain, clamped to the descriptor range, per voice where the
target is per voice. Automation is saved; live modulation is runtime only.
- **The hand has the last word.** A control the player turns goes on from
  where its curve has it, and the curve waits: until BACK, the next PLAY,
  undo of the turn or an edit of the curve. Step locks, LFOs and pushes
  go on. The hand is never saved, and a render plays the curves.
- **Modulators are modules**, a kind beside instruments and pedals:
  descriptor, params, face, presets and migrations, so packages add them
  (F7). A modulator has no audio out (an envelope follower takes a side
  input) and writes up to four control outputs to the modulation bus.
- **Shared and routed.** The project holds its modulators. A route sends
  one output to any block's param (instrument, pedal, mixer, or another
  modulator's rate or depth) with an amount in −1..1. Modulators are
  monophonic, run in dependency order on the 32-frame grid before the
  slots, and a cycle is refused at install. Their state and routes are
  sized on the worker at install (B2), so adding one never allocates in
  `process`. Per-voice sources (an instrument's own LFOs and envelopes,
  per-note expression) stay inside the instrument; audio-rate modulation
  stays in module ports.
- **One shape.** Automation curves, LFO shapes and recorded paths are one breakpoint
  curve (position, value, tension) with one editor.
- **Lines, holds and gaps.** From a curve's point follows a line, a hold or
  nothing: where a curve has let go, the control's own value rules. A line
  toward such a point holds.
- **First modulators:** an LFO (drawn or stock shapes, synced or free rate,
  phase, retrigger free, by bar or by a chosen track's notes, fade-in,
  slew); a treadle, the pedal under the foot (touch, MIDI CC or an
  expression pedal, latched or springing back, playing a recorded path); an
  envelope follower; random and drift; a step modulator; macros. Today's
  track LFOs migrate to an LFO and a route.
- **Recording.** An armed treadle or knob captures its moves on the engine
  clock. On release the take is simplified (Ramer–Douglas–Peucker in
  normalized units, capped at the shape's points) into a curve or a
  bar-synced loop: one undoable step.
- Check: removing every mod returns the exact base value; automation render
  equals offline render; modulator chains render the same at any block
  size; a recorded path plays back within its tolerance of the gesture.

## B. Audio graph and real time

**B1 Real-time safety.** No allocation, lock, `try_lock`, syscall or
unbounded work in `process`.
- Every render test runs under a heap guard: `Engine::process` and
  `protocol::apply` fail the test if they allocate or free, from the first
  block. `xtask check` bans locks, blocking, I/O, threads and printing from
  the library code of the audio crates. The toolchain's real-time sanitizer
  is nightly-only; it joins CI when it is stable. The worklet's WASM test
  build counts allocations the same way once the worklet crate lands.
- No flush-to-zero mode (undefined in Rust, impossible in WASM); decaying
  state snaps before it becomes subnormal.
- NaN or Inf at a strip output becomes silence and lights the bad-audio
  pedal light.

**B2 Factory and staged installs.** `trait ModuleFactory { fn
descriptors(&self); fn create(&self, id) -> Option<Box<dyn Module>> }` is
passed into `Engine` and into patch parsing, so the engine has no dependency
on `confu-modules`. Rate and block size arrive at prepare.
- A `Stager`, taken from the engine and kept on the control side, builds the
  next graph one module per step. Native hosts step on a worker thread, which
  also touches every buffer so the audio thread takes no first-touch page
  faults. The worklet steps between blocks under a budget (≤ 0.3 ms per
  block), so WASM memory grows before the swap; a module whose single step
  is over budget (the punch pedal: about 0.5 ms) must split its clearing
  there.
- `Engine::install` switches whole between blocks: carried modules move by
  stable slot id with their state, vectors swap, nothing is allocated or
  freed. The old graph, with every module it dropped, returns through a
  deferred-drop queue to the control side. A full queue hands the graph
  back; a graph begun against another graph is refused.
- Check: edits staged on a worker play bit-exact with direct loads under the
  heap guard, and the worst install is far under budget.

**B3 One declaration per module.** The descriptor (id, version, family,
params, ports) lives beside the DSP; one `modules!` line per module (feature,
file, constructor) yields the registry, the factory arm and the cargo
feature. `confu descriptors` prints the JSON. Unknown ids fail when a patch
is parsed, never in `process`. Shipped ids and param order never change.
- Check that the registry, factory and features agree. Test versions and
  the order of shipped params. Compare the listing under G1.

**B4 One strip chain with named taps.** source → inserts → strip (EQ,
filter, gain, pan, mute, solo) → sends A–H → group → the sum with the
returns → master gain → master inserts → limiter → ports. A send leaves
after the fader, or before it by its own switch (`ch1_send_a_pre`); mute,
solo and the group's fader rule it either way.
- The strip starts with the channel's utilities: input trim and polarity,
  a low cut (12 or 24 dB an octave from 20 to 300 Hz), stereo width and
  mono bass. A channel at rest skips them and passes its input bit for bit.
  The pan law is the song's: a mono channel loses 0, 3, 4.5 or 6 dB per side
  at the centre. A stereo channel's balance is the same in every law.
- `confu_song::Tap` names the places: a channel before its fader or as it
  joins, a group, a return, the premaster (the sum before the master gain)
  and the master. Each resolves to a module's outputs or to one of its own
  channels, which `Module::taps` hands out. Meters measure the same places.
- `Engine::tap` copies the chosen places into room it takes beforehand and
  says how late each runs; they follow their modules through a live edit.
  An engine nobody taps does nothing for them.
- Check: channels, groups and returns, lined up, sum and null against the
  premaster below −120 dBFS, with look-ahead pedals on a channel and a
  group; each tap answers to its own control and to none after it.

**B5 Delay compensation.** Modules report `latency_frames`; latency changes
only on rebuild. The compiler balances every summing input, sends and
returns included, and warns when latency is ambiguous. Sources read ahead by
the master latency, so play-start, playhead and MIDI clock stay aligned.
Notes wait too: a track's events reach a pedal as late as its sound does.
- A key is what a ducker or a compressor follows in place of its input: a
  track's notes, a track's sound (the end of its chain, before the mixer) or
  a return's sound. Its cables are balanced like any other, so a kick-keyed
  duck lands on the kick. A return keys only the master's pedals and other
  returns, and no sound may follow itself: the song refuses such a key, and
  an edit elsewhere that would make one drops it.
- **Live playing** is a device setting, never in the song or a render. It
  compiles the song with every effect that adds latency held back: its
  input passes straight through, without the compensating delay. Press to
  sound is then the instruments' own latency and the device's. The final
  limiter is held back too, so a hot mix can clip. Switching rebuilds the
  graph, and every other module runs on.
- Check: a look-ahead test pedal on one channel still nulls the stems; a
  duck keeps one offset from its kick over paths of unequal latency.

**B6 Host ports and devices.** The engine exposes program, cue, record
taps, N inputs and MIDI out; the host maps ports to devices.
- Three layers ([Platform](PLATFORM.md#audio-and-midi-io)): fixed engine
  ports; a device setup per device, made by a pure default rule on first
  sight and kept in host settings; logical routing in the song (a track's
  MIDI channel and audio input, a MIDI out by number). No song names a
  device, and no device setup reaches a save.
- MIDI receive runs in the engine, between blocks, on H1's notes: a
  claimed channel plays the tracks that claim it, any other channel the
  selected track when it matches the port's auto channel. The routes swap
  with the graph. Each start remembers the tracks it played, so its end
  and expression follow it through a selection change or a live edit; a
  port that goes ends its notes.
- Browser: output by sink ID where the context can choose one, otherwise
  the system's device, chosen in the system's settings. Not through a
  media element: that adds a buffer of unknown length, and the context's
  output clock, which A1 maps through, would describe a route that no
  longer reaches the speakers. The engine's node has two outputs, made
  once: a stereo one, and one of four channels with the cue on 3–4, which
  plays where the device has four. Four sent to two would mix the cue
  into the room. The click goes where the headphones are.
- Input in the browser: one stereo pair at most, with echo cancellation,
  noise suppression and gain control off; the audio session switches to
  play-and-record while input is armed. The node takes it from the start,
  so arming one rebuilds nothing. A patch's `input` names the two input
  ports that hear it, an MX-1 channel's head like any source: it arrives
  there undelayed, and waits with the others where paths are latent.
- Route loss: a device that goes suspends the context and fires `error`;
  the browser moves nothing. The host moves the audio to the system's
  device with a notice, and back on `devicechange` when the chosen one
  returns. A clock that stands still while the context runs is a device
  gone without the event: the host asks for one again, then waits for a
  gesture or a new device, as it does when no device is left.

**B7 Voice allocation.** Every polyphonic instrument allocates its
preallocated voices with one allocator (`confu_dsp::voice`). Steal order:
same key, a free voice, the quietest released, then the oldest held, sparing
the lowest and highest held notes while three or more are held. A level
beats age for choosing a release, which only guesses at it. Stolen voices
fade over 3 ms. Each instrument reports voices sounding against capacity.
- No voice budget is shared across instruments:
  voices differ in cost and kind between instruments, and a pad stealing the
  bass is a surprise.
- Check: a 64-note burst with zero allocations.

**B8 Determinism.** Native, WASM, real-time and offline render the same
bits at any block size and after any locate.
- Random sources are counter-based, keyed by (song seed, instance id) and
  indexed by absolute frame.
- Forbidden in DSP: FTZ, relaxed SIMD, fused multiply-add, platform libm,
  unordered bus sums.
- DSP is written in seconds and Hz; each nonlinear module declares its
  oversampling.
- Check: block sizes 1, primes, 128, 1024 and one larger than prepared, at
  44.1, 48 and 96 kHz, bit-identical.

**B9 Transfer primitives.** `confu-rt`: SPSC rings (events, records), a
latest-value buffer (telemetry), a collapsing parameter queue, a
chunk-lending pool (recording), a deferred-drop queue. Our own small
implementations, one source for every target, `no_std`, 128-byte padding,
model-checked with loom in every check; copyleft code is never copied.
- Browser: `postMessage` by default. When the page is cross-origin isolated
  (planned, by headers from our own service worker, `require-corp`), rings live in a
  standalone shared buffer and the worklet copies each block's bytes into the
  engine's memory, keeping the engine import-free.

**B10 Overload policy.** The sound is whole or it stops: silent modules
always sleep (B11), then the page eases what nobody hears, then the
instrument takes a break and says so. It never drops a note or lowers its
quality by itself; only the player does, by picking Light. The host
measures; the engine stays clock-free and takes a `Step` per block, so a
render never goes lighter.
- Three powers in Settings, kept with the browser. Auto, the default, eases
  at a steady load of 60 % and back under 35 %; Full at 85 % and back under
  60 %; both go back only once the load has held 10 s. Light always eases
  and plays the `Draft` step, which keeps every note.
- Light runs at 32 kHz, for about a fifth less work, and asks the browser
  for a 30 ms buffer, to ride over interruptions: treble ends below 16 kHz
  and a key answers about 25 ms later. A browser fixes both when an audio
  context is made, so the host moves the engine to a new one
  (`Audio.move`), only while the music is stopped and nothing records;
  picked during play, it waits for Stop. Exports are rendered at their own
  rate and stay whole.
- Below 40 kHz the oversamplers' first stage is 3× in place of 2×, so a
  nonlinear stage runs at the rate it has at 48 kHz, and the poly's filters
  run at 2×. Check: at 32 kHz every drive and synth keeps its false tones
  below 14 kHz 60 dB down.
- Easing: at most 30 pictures a second. A press still paints at once.
- The break: a steady load of 100 % for 2 s, or three dropouts within 2 s
  while playing. The output fades over 50 ms, the transport stops where it
  is and the screen says "Overload. I need a break!". One key plays on in
  Light; Close or Play goes on in the power picked before. The song, its
  undo steps and what was recorded are kept. One late block never stops a
  performance. For 4 s after a break or a move to another context, dropouts
  are counted but call for no break: a browser tells them up to 1 s late. It
  tells one stumble as dozens, so the page looks twice a second and counts
  all it finds then as one.
- DSP load = elapsed ÷ period. It rises at once and falls toward the present
  load with τ = 5 s, the same at any block size. A time over four periods is
  a timer error and is ignored. Browser underruns come from `playbackStats`
  and count as full load.
- A coarse clock is timed in windows. A worklet mostly has only
  `Date.now()`, in whole milliseconds against a 2.7 ms block, and one block
  at a time its rounding alone reads 0.9 at a true load of 0.76. The host learns
  the clock's step q from its readings and sums blocks into windows of
  q² ÷ (4 p · 0.05²), so rounding moves the load by under 0.05: one block
  on a fine clock, 40 ms on whole milliseconds.
- The steady load is a mean over about 2 s, so a lone spike moves nothing;
  the peak only turns the meter amber, at 0.9. Blocks over four periods that
  last 2 s call for a break too.
- Draft: `Quality::Draft` lets a module use a cheaper algorithm with the
  same latency and level, never more. The sampler reads pitched samples with
  4-point Hermite instead of the 64-tap sinc (−86 dB error on a 440 Hz
  note); unity reads stay the same bits. Oversampling never drafts: it would
  move latency.
- Check: scripted loads give each power's easing and the break, the same
  every time; scripted steps render the same twice, and the full step is
  the plain render; draft changes only
  pitched reads.

**B11 Silence and tails.** Buffers carry silence flags; each slot reports
active, tail or asleep, so idle tracks cost almost nothing.
- A module that says `at_rest` sleeps: silence in, no events or modulation,
  the params it last heard, a steady transport and a settled footswitch.
  Asleep, its outputs stay zero and `skip` advances only what runs on in
  silence: a ring position, a noise source, the clock's place.
- Rest is exact, never close: processing silence would write +0.0 and leave
  the state as it is. A smoother is settled when a step leaves it where it
  is, which may be short of its target in f32; a coefficient retuned on the
  16-frame grid matches its settled value; a nonzero steady state (tape
  remanence, a DC blocker holding its input) passes one silent frame on a
  copy. A delay line rests once zeros have filled it, counted a block at a
  time.
- Awake stay the LFOs, whose output is not silence, a sequencer while the
  song plays and the echo's bucket-brigade mode, whose clock wobbles.
- Silence is not summed: a port that hears only silent sources keeps its
  zeros.
- A test skips each sleeper at rest, turns knobs, wakes it off the grid and
  compares it bit for bit with a copy that never slept; a stopped song and
  the trailer render the same with sleep on and off.

**B12 Offline renders.** A render is the live engine run as fast as it
goes: the same algorithms and the same bits at any block size, never
stepped (B10). There is no offline-only quality: Full is the best we ship,
so an export is what the player heard (B8, the M7 stems null). One desktop
core renders the reference song at about 33 times real time. One thread
does it: the trailer, 2:46 long, exported in under 17 seconds on the
owner's phone, about ten times real time. Helper threads for independent
branches, with bus sums in a fixed order, wait for a song that a phone
exports slower than that.

**B13 SIMD.** The engine is built with WASM SIMD128, and the hello says so
(F5). Native and WASM render the same bits: the host's tests play the
factory song against a native render in two block sizes. Voices laid out
four lanes wide, structure of arrays, wait for a device budget that needs
them (M9). Measure the bottleneck first and verify deterministic output
across targets after any change to the voice layout.

The floor device is the slowest one the owner tests on, a 2019 Surface
(4-core i5, 8 GB). SIMD128 sets the oldest browsers, those from early
2023 on; an older one gets one plain sentence saying what it lacks. CI's CPU
budgets are scaled by the floor device's measured speed against CI's,
so CI fails before the floor device would drop out.
On `/next` (2026-12-21) the floor device reads, with the demo playing:
steady load 25–45%, peak 75%, press to sound 69 ms; stopped: load 10%,
peak 50%, press to sound 60 ms. The Mac reads 11% playing, so the floor
runs the engine about 4× slower (45 ÷ 11), the upper steady figure
chosen so CI fails first.
