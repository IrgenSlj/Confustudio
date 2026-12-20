# Architecture

How CONFUstudio is built: the patterns every crate, host and view
follows, and the order the rewrite lands in. Each pattern has a rule, a
spec and a check. [Platform](PLATFORM.md) holds products, layers and
platform decisions; [control protocol](CONTROL-PROTOCOL.md) and
[touch](TOUCH.md) hold their own specs.

Everything is Rust except the browser's unavoidable glue: the page
loader, the AudioWorklet processor shim and the service worker. The
interface is egui, drawn with the existing art, fonts and layout.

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
and arpeggiator; sequencer playback carries `dont_record`, so overdubs never
double. At punch-out the session writes notes or steps as one undo step,
quantized per the owner setting. An always-on ring of the last 4096 events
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
- **One shape.** Lanes, LFO shapes and recorded paths are one breakpoint
  curve (position, value, tension) with one editor.
- **First modulators:** an LFO (drawn or stock shapes, synced or free rate,
  phase, retrigger free, by bar or by a chosen track's notes, fade-in,
  slew); a treadle, the pedal under the foot (touch, MIDI CC or an
  expression pedal, latched or springing back, playing a recorded path); an
  envelope follower; random and drift; a step modulator; macros. Today's
  track LFOs migrate to an LFO and a route.
- **Recording.** An armed treadle or knob captures its moves on the engine
  clock. On release the take is simplified (Ramer–Douglas–Peucker in
  normalized units, capped at the shape's points) into a lane or a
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

**B4 One strip chain with named taps.** source → inserts → strip (gain,
pan, EQ, filter, mute, solo) → sends A–H (each pre or post) → group →
master inserts → master strip → limiter → ports. Taps: `ch{n}.pre`,
`ch{n}.post`, `group{x}.post`, `return{x}.post`, `premaster`, `master`.
Meters, stems and cue read taps.
- Check: post taps sum and null against `premaster` below −120 dBFS.

**B5 Delay compensation.** Modules report `latency_frames`; latency changes
only on rebuild. The compiler balances every summing input, sends and
returns included, and warns when latency is ambiguous. Sources read ahead by
the master latency, so play-start, playhead and MIDI clock stay aligned.
- Check: a look-ahead test pedal on one channel still nulls the stems.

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
  longer reaches the speakers. Input with echo cancellation, noise
  suppression and gain control off; the audio session switches to
  play-and-record while input is armed.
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
- One budget across instruments is B10's voice shedding, not a shared pool:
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
  (headers from our own service worker, `require-corp`), rings live in a
  standalone shared buffer and the worklet copies each block's bytes into the
  engine's memory, keeping the engine import-free.

**B10 Overload policy.** In order: skip silent modules and finished tails
(B11, always on), shed voices, then draft. The host measures; the engine
stays clock-free and takes a `Step` per block, so a render never sheds.
- DSP load = elapsed ÷ period. It rises at once and falls toward the present
  load with τ = 5 s, the same at any block size. A time over four periods is
  a timer error and is ignored. Browser underruns come from `playbackStats`
  and count as full load.
- A coarse clock is timed in windows. A worklet mostly has only
  `Date.now()`, in whole milliseconds against a 2.7 ms block, and one block
  at a time its rounding alone sheds at a true load of 0.76. The host learns
  the clock's step q from its readings and sums blocks into windows of
  q² ÷ (4 p · 0.05²), so rounding moves the load by under 0.05: one block
  on a fine clock, 40 ms on whole milliseconds.
- One step at a time: up at load 0.9 once the step has held 1 s, down below
  0.5 once it has held 10 s. The first spike sheds at once. The gap stops a
  step's own relief from flapping it.
- Shed: each instrument caps its voices at half. Release tails past the cap
  fade over the steal fade, quietest first; held notes are never cut; a note
  past the cap steals in B7's order.
- Draft: `Quality::Draft` lets a module use a cheaper algorithm with the
  same latency and level, never more. The sampler reads pitched samples with
  4-point Hermite instead of the 64-tap sinc (−86 dB error on a 440 Hz
  note); unity reads stay the same bits. Oversampling never drafts: it would
  move latency.
- Check: scripted steps render the same twice, and the full step is the
  plain render; shedding holds the cap without the heap; draft changes only
  pitched reads.

**B11 Silence and tails.** Buffers carry silence flags; each slot reports
active, tail or asleep, so idle tracks cost almost nothing.
- A module that says `at_rest` sleeps: silence in, no events or modulation,
  the params it last heard, a steady transport and a settled footswitch.
  Asleep, its outputs stay zero and `skip(frames)` advances only what runs
  on in silence (a ring position).
- Rest is exact, never close: processing silence would write +0.0 and leave
  the state as it is. A smoother is settled when a step leaves it where it
  is, which may be short of its target in f32; a coefficient retuned on the
  16-frame grid matches its settled value; a nonzero steady state (tape
  remanence, a DC blocker holding its input) passes one silent frame on a
  copy.
- Free-running clocks (LFOs, noise) and long feedback tails keep a module
  awake. Instruments idle at about 0.1% of a core and stay awake for now.
- A test skips each sleeper at rest, turns knobs, wakes it off the grid and
  compares it bit for bit with a copy that never slept; a stopped song
  renders the same with sleep on and off.

**B12 Offline renders.** A render is the live engine run as fast as it
goes: the same algorithms and the same bits at any block size, never
stepped (B10). There is no offline-only quality: Full is the best we ship,
so an export is what the player heard (B8, the M7 stems null). One desktop
core renders the reference song at about 33 times real time. Helper
threads for independent branches, with bus sums in a fixed order, come at
M7 if the stress song exports under 10 times real time on a phone-class
core.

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

## C. Song and session

**C1 Crates.**
- `confu-song` holds the schema, validation, commands and the compiler.
  It is no_std, has no engine dependency and no serde in the worklet
  build. It reads the current format only. The command registry (D1)
  lives here, beside the commands it describes.
- `confu-session` holds revision, history, leases, selection, clipboard
  and the transport and record state machines.
- `confu-control` holds the protocol envelope.
- The compiler emits `confu-graph::Patch`.
- `confu-legacy` reads every older format: each migrates on the JSON to
  the next, and only the current one is parsed, so new code never sees
  old shapes. Its check is one frozen save per version, written by that
  version's own build.

**C2 Commands with inverses.** `apply(&mut Song) -> Result<Inverse>`.
- Step lists are copy on write. A structural edit's undo snapshot shares
  every one it did not write, so a step costs kilobytes, not the
  project's patterns.
- A step exists exactly when the saved song changed. Undo captures redo at
  undo time, and redo captures undo.
- A gesture's values are one step; the session holds its target with a
  2 s lease ([protocol](CONTROL-PROTOCOL.md#gestures-and-leases)).
  `doc.batch` is all or nothing.
- Check: state-machine property tests. Random command sequences, then undo
  everything, give the original bytes; redo everything gives the final
  bytes; `validate()` runs after every transition.

**C3 Identity.** Blocks, tracks, patterns and songs have stable numeric
IDs that the project stores and every command uses; nothing saved names
one by its position. Fixed banks (scenes, mixer channels, buses, sends)
are addressed by position, which is their identity.
- New IDs come from `Project::fresh_ids`, smallest first. A freed ID may
  return, because removing a block forgets everything stored under it.
- Commands carry their base revision (C7), so no client acts on IDs from a
  song it has not seen.
- Actor-scoped IDs and fractional order keys wait for co-editing; the log
  format leaves room for them.

**C4 Strict schema and codegen.**
- Reading is strict at both layers. The JSON reader takes RFC 8259 with
  I-JSON's limits: no duplicate keys, no unpaired surrogates, no number
  beyond f64. A song or command holding a key no reader visits is refused
  with that key's path; `null` reads as absent unless it is the value.
- Other tools keep data only in the song's `extensions` object, preserved
  verbatim on round trip.
- The writer is byte for byte `JSON.stringify` and keeps the song's fixed
  key order, so saves stay readable and diffable. Hashes and the protocol
  use the RFC 8785 canonical form.
- `confu commands schema|docs` writes the JSON Schema and the
  [command reference](COMMANDS.md) from the registry (D1); a test fails
  when either file is stale.

**C5 Migrations.** Pure JSON-to-JSON steps from version n to n+1, with a
frozen fixture per version (`tests/legacy/songs/`, `tests/project/v<n>.json`).
The steps live in confu-legacy and never call the current writer.
- Each object kind keeps an append-only list of retired keys
  (`RETIRED`): never written again, refused on read.
- A save names its `version` and its `minReader`, the oldest format
  that reads it whole. A change older readers would refuse or misread
  raises `minReader`; a key written only when used keeps it, and the
  save that first uses it names that version. A reader opens a newer
  save whose `minReader` it meets, read-only (E1), and refuses the rest
  naming the format needed.
- Persisted commands are versioned by the registry: the journal (C10)
  records its version and migrates older steps. The clipboard is
  transient: a clip from another format is refused.

**C6 Invariants.** One rule, the reader's: a song is valid when it reads
back from its own save equal to itself. `Project::validate()` runs it on every
load and after every transition in debug builds.
- It checks ranges, references, unique block IDs and lengths. Routing is a
  tree by construction (voice, group, master), so no cycle can be written.
- Stored param values need only be finite and known: the engine clamps,
  so a song outlives a narrowed range. New client edits are range-checked
  in `Command::admit` (D1); undo, redo and scene recall skip it, so they
  can restore any value a song holds.

**C7 One revisioned log.** Every change goes through the session, which
logs `(rev, actor, command)`: undo and redo log the inverse they applied,
opening a song logs the song. Watchers, the protocol and the crash journal
replay `changes_since(rev)`; one further back than the newest 1024 changes
re-reads the song. Views query the session per frame; there is no JSON
snapshot per revision.
- A command may name the revision it was written against. If the song has
  moved on, it is refused and the sender re-reads: no client edits a song
  it has not seen.
- Digests belong to the journal's checkpoints (C10), not to each change.
- Future collaboration would be server-authoritative, last writer wins per
  property. There is no CRDT now, and the log format already allows one
  later.
- Check: the mixer opens in under 30 ms; each edit stays within its
  main-thread budget.

**C8 Transport and record** are one pure machine in `confu-session`. The
host feeds it presses and the engine's clock reports; each transition
returns what the engine must do. Nothing in it is saved.
- Play pauses where it is. Stop returns to the start, through the master's
  tape stop when Settings has one; Stop while stopped silences everything.
- A tape stop ends on an engine frame, never a host timer. The transport
  stops under the run-down tape, which holds 0.4 s so tails die under it.
- Armed, Play counts in one bar; recording is armed while playing. A live
  take is one undo step, which restores each pattern it touched.
- Check: the transition table, and every path of six inputs against a
  model engine (in step, tape always let go).

**C9 Selection, focus and clipboard** live in the session; none is saved
or undone.
- The selection names a track, a focused block (whose controls show; the
  track's instrument by default), a pattern, a bar and picked steps. It is
  fitted after every change, so it never names what is gone: a removed
  track gives way to its neighbour, a removed block to the track's
  instrument, and shortening drops picks and bars past the end.
- Clips are tagged: steps (offsets from the first pick) and a bar (every
  track's shown bar). Track and pedal-chain clips arrive with their
  surfaces (M5), since they mint fresh IDs. The text form names the song
  format; another format is refused ("copy it again"), never migrated.
- Paste is one undo step and lands at the first pick, else at the shown
  bar. Each step is fitted to the track it lands on (`Track::fit`): a drum
  drops pitch, a note shifts by octaves into range, locks on params the
  instrument lacks are dropped and the rest clamped. Clear empties the
  picks, else every track's pattern.
- Check: random edits never leave the selection naming what is gone;
  clips round-trip, strangers are refused, and mangled clips paste
  validly or not at all.

**C10 Crash journal.**
- Records are length-prefixed and checksummed. Replay recomputes the
  inverses.
- Autosave every 2 minutes or 200 commands, keeping a ring of 10 backups.
- In the browser, journal appends are relaxed and saves are strict.
- Undo history is not saved in `.confu`.
- Check: killing the app at every write step, including a torn last
  record, then reopening gives the last durable document.

**C11 Project, songs and patterns.** A project is one sound and the music
played on it: songs are made of patterns, patterns of track sequences.
- The sound is shared by the whole project: tracks (name, colour, kind,
  instrument, LFOs), routing, params, samples and scenes. A pattern varies
  it only through its steps' locks and its lanes; scenes are recalled by
  hand. No kit per pattern: one sound keeps every switch instant and lets
  any pattern follow any other.
- The pattern bank holds 1 to 64 patterns in display order.
  Each has a stable ID (smallest free first), a name of up to 8
  characters and a sequence per track: length, steps and automation
  lanes. A track a pattern does not hold rests there; that default
  (16 empty steps, no lanes) is never stored. Patterns never share
  sequences: a duplicate is a copy, whose steps are shared only until
  written (C2).
- 1 to 64 songs, each with a stable ID, a name of up to 32 characters, a
  tempo, a swing and up to 64 rows of (pattern, bars). A pattern played on
  its own takes the selected song's tempo and swing. Removing a pattern
  removes the rows that play it.
- Saved as `{"version","minReader","songs":[{"id","name","tempo","swing","rows"}],
  "patterns":[{"id","name","tracks":[{"track","length","steps","lanes"}]}],
  "tracks",…}`. Version 17 migrates: every pattern up to the last one a
  track or row uses keeps its number ("P1"…), a row that gave tracks
  patterns of their own becomes one pattern per distinct combination
  ("Row n"), each track's length and lanes copy into its sequences, and
  tempo, swing and rows become "Song 1".
- Compiling takes a cue (song, pattern): the song gives tempo, swing and
  rows, the cue the pattern played outside the song. The session keeps the
  cue apart from the selection, never saved or undone, and fits it like
  the selection when its song or pattern goes; the device cues the pattern
  it selects. Each sequencer holds
  the whole bank, every pattern's steps and length, at a fixed size so an
  edit reaches any pattern without allocating, and plays pattern `n` from
  its slot `n`, so an edit never moves the pattern playing.
- A new pattern, and joining or leaving the song, waits for the playing
  pattern's loop end. In the song each row starts its pattern at the row's
  first bar, so what plays is a function of the playhead alone.
- A lane belongs to one pattern and runs in steps over its loop. The
  sequencer that feeds the track's instrument says which pattern plays
  and where in its loop; while the pattern has no lane, the param plays
  its own value.
- The selection names a song and a pattern, fitted like tracks (C9); a
  take records into the pattern it plays.
- Check: random bank, song and step edits keep every reference valid and
  undo exactly; every older save migrates and renders as before.

**C12 Engine link.** The session keeps a running engine in step with the
song. After the commands of a frame it compiles the project with the cue
once and compares the engine state the last patch implied with the next
(`confu_song::sync`), built from the modules that changed alone, so an
edit costs what it touched. The same graph gets only what differs: tempo,
params, footswitches and data writes. A changed graph gets a live patch,
whose carried modules are bare `{slot, type}` and keep their state (B2).
Undo, redo, scene recall and song switches take the same path, so all of
them work while playing.
- Check: random command sequences sent live leave the engine in the state
  the final song implies, and a graph change keeps the carried modules'
  state.

## D. Control and interface

**D1 The registry is the only way in.** UI, keys, MIDI learn, assistant
and scripts all call commands.
- Each command declares:
  - id and argument schema;
  - range and unit;
  - undo kind and merge kind (assign or structural);
  - scope and gesture policy;
  - journal flag and schema version;
  - doc text.
- The registry generates the JSON Schema and the command reference;
  later, the control inventory and the assistant tools.

**D2 Gesture kernel** ([touch](TOUCH.md)), in `confu-surface`:
- one owner per contact;
- a second-finger policy per control;
- a 2 s lease;
- cancel restores the previous value;
- one undo step per gesture.

**D3 Keymap as data.** A table maps keys to commands; CI fails on
conflicts. Keys are physical codes, so a binding stays put on any layout,
and the note keys are reserved. A focused control keeps the keys it
presses and moves with; a text field keeps every key.

**D4 egui views.** `confu-app` holds the interface and the session in one
module: a pure frame function from input records to meshes, platform
output and engine edits. Each host owns its glue: on the web an
import-free module with our own WebGL2 painter and input forwarding
([measured](PLATFORM.md#why-egui)); native hosts choose at their
milestone.
- Views read session state each frame and emit commands; they never write
  the song.
- Each middle view (SEQ, MIXER, ROLL, AUTOMATION, PROJECT) and each drawer
  is a mode, chosen by a `match`. Its own state lives on the App, kept
  while hidden and never saved; selection stays in the session, egui
  memory holds only widget internals. A mode draws from a read-only
  context and returns actions, which the App applies after the pass,
  each to a typed outcome: changed, same or refused. A refusal speaks
  through D7, and a refused stroke stays refused until its mode ends it.
  A batch reads the song as it stood before it, so a mode whose asks in
  one batch build on each other keeps the running value itself. The
  contract is `trait Mode` in `confu-app`; its test harness runs each mode
  alone on a fixed song, with no engine, and reads the actions it returns
  and the name of every control it draws.
- A mode names the finger zones it owns, and the kernel routes their
  records to it. A stroke is a key and a command: the App maps keys to
  session gestures, so one paint with several fingers is one undo step.
- Side panels and drawers lie over the device, which never moves.
  Opening one is device state with no undo step; it owns the fingers
  under it, and its content is a mode.
- Widgets live in `confu-widgets` (knob, fader, pad, meter, LED, key,
  pedal, screen) and draw the existing art and fonts.
- The device is a fixed scene that zooms and pans, as today.
- Spacing: a panel's inset on every side equals the gap between its
  children, and both stay tight. A wider or narrower space is a named
  choice: a group gap, the bezel, a segmented column, rows kept level
  with a neighbouring grid.
- Layout and paint time are measured during playback.
- Check: scenario scripts drive the app headless through the semantic
  layer (D6), pressing, dragging and typing by a control's label, and
  compare the song and the engine edits. A mode harness runs one mode on
  a fixed session and checks the actions it returns.

**D5 Design tokens.** The token sheets in `assets/` hold colours,
shadows, type, spacing, radii and motion per theme. They are CSS custom
properties, the form the design tool exports, so a new design drops in
without a second format to keep in step. `confu-widgets` reads them into
typed groups:
- A theme is every `:root` block and its own `[data-theme]` blocks, the
  last declaration winning.
- A skin is one more sheet on top. It can retint a palette colour, which
  every role reading it follows, override any token, or add a theme.
- A name no widget reads, and text below WCAG 2.2 contrast (4.5:1, or
  3:1 for marks), come back as notes. Anything outside the subset is an
  error with its line, never a guess.
- The look is a setting of the device, never song data: the wordmark
  switches it and the host keeps it for the next visit.

**Boards.** The faces of PL-1 and of MX-1 with one to four channels are
drawn from the design hand-off by the board painter in
`confu-widgets` (`board.rs`), not by hand-placed widgets:
- A board file in `assets/boards/` is one paint list for both looks,
  one item a line. A colour both looks share is written once; a token's
  colour is `var(--name)`, so a token sheet or a skin retints it; any
  other is `pair(studio, stage)`. An item's `stage` field holds what
  the stage look changes in its shape. `board::look` resolves a list
  for the theme in use before it is read.
- egui has no gradients or inner shadows, so the painter meshes each
  box as rings of points round its outline. The shapes are kept until
  the place or the pixel density changes.
- A control sheet beside each face (`*-controls.json`) names the
  controls and their drawn states. The face is painted less the
  controls a finger works; `confu-app`'s `faces` module draws those
  from their states each frame. MX-1 with three channels is cut from
  four.
- The faces cost nothing until shown: the web build serves their files
  under `boards/`, the page fetches them when idle and hands each in
  through `ui_board`; native builds include them.
- The set's bar above the device (`product::bar`) is one flat stripe
  of tabs, as tall as the side tabs are wide: it chooses what the bench shows (view
  state, never song data), adds decks and takes them away after asking. The modules, the rack, the set clock and the
  loop from GB-1's takes to PL-1 are in [Products](PRODUCTS.md), with
  the recipe every product follows.

**D6 Semantic layer.** Every inventory control has a role, label and value.
AccessKit provides it on native; on the web it is our own hidden DOM
mirror of the AccessKit tree.
- The app sends only the nodes that changed since the last frame, with
  ids mapped to small numbers; a still frame sends nothing.
- The glue keeps one element per node, laid over the canvas at its
  scale: a knob or fader is a native range input with its value text, a
  pad or key a pressed-state button, a meter a meter that takes no
  focus.
- Meters, load and position change the mirror at most four times a
  second and are never announced.
- Tab walks the controls in tree order and leaves the page after the
  last; focus follows both ways.
- One live region, there from page load, speaks the status line and host
  messages: debounced, joined, and a deliberate repeat still spoken.
- Keyboard reach is always on. Touch exploration by a screen reader is
  off until switched on, in Settings or by a "Screen reader" button only
  a screen reader finds, as it routes pointer events through the mirror.
- Check: unit tests of the diff, glue tests on a small fake DOM, and a
  browser journey that tabs through every control and out.

**D7 Strings table.** Tips, errors and manual text live in one table. A
tip may link to a manual section that Short shows; the manual check holds
it there.
The manual is [one Markdown file](MANUAL.md) that Settings shows in two
readings, Short and Full. In each `##` or `###` section the text before a
`<!-- more -->` line is in both; the rest is Full only. A section that
starts with the marker is Full only, and a heading shows in Short when it
or a child has short text. Links are `[text](#slug)` to GitHub-style
heading slugs. `xtask check` keeps it sound: unique slugs, every link
resolves, short text links only to sections Short shows, one marker per
section, and no code spans.

**D8 Errors and recovery.**
- Errors are typed per crate; user messages come from D7.
- A stalled or failed audio processor is rebuilt, and the graph and
  transport are restored from the session.
- The `interrupted` audio state resumes on the next gesture.
- Check: an injected failure recovers within one second.

## E. Files and assets

**E1 `.confu` container**, a zip:
- A stored first entry `mimetype` names the format, so readers can sniff it.
- `manifest.json`:
  - kind (song, track, preset or kit), `format_version`, `min_reader`;
  - app and engine version, sample rate, tempo, key, length, title;
  - credits, SPDX licence, packages by digest, optional signature.
- `song.json` in canonical JSON.
- `media/<digest>`, each with its original name, format, rate, channels,
  frames, file digest and original relative path.
- Optional `view.json`; `cache/`, cover and preview can always be rebuilt.

Saving and reading:
- Native save writes a temp file in the same folder, syncs, renames, then
  syncs the folder. In a browser it is an atomic OPFS write, or a worker
  temp file and a move where the atomic write is missing.
- A newer file opens read-only with a notice.
- Missing media relinks by digest, then size, then name.
- Check: every legacy song opens and saves losslessly.

**E2 Asset store.**
- Two digests per file: the original file (relink, import dedupe) and the
  canonical PCM (storage key).
- Native rate is kept; resampling happens at load.
- Files are reference-counted, decoded lazily in a worker, and kept under a
  memory budget with least-recently-used eviction (never audible PCM).
- The browser asks for persistent storage and shows the answer.

**E3 Jobs.** Render, export, analysis and import are jobs with progress,
cancel and a result, through the protocol. Cancel takes effect within
100 ms.

**E4 Settings** live in a separate versioned store with C5 migrations, never
in the song.

## F. Hosts and platform

**F1 Layers.** `cargo xtask layers` fails on any upward dependency
([layers](PLATFORM.md#crate-layers)).

**F2 Capabilities.** Hosts declare what they can do (output select, input,
MIDI, files, share, background audio, wake lock, media keys). Features
ask for a capability, never test the platform. Hosts declare them by the
names in `tests/protocol/capabilities.txt`; an app ignores a name it does
not know.

**F3 Portable core.** Everything below the hosts builds for wasm32 and
native. The worklet stays single-threaded; stems, analysis and decoding run
in workers with their own instances.

**F4 Budgets**, recorded in CI:
- first-load compressed size, attributed to groups of crates by
  `cargo xtask web size`, and cold time to the first note;
- mixer open time and main-thread time per edit;
- CPU per module in ns per sample and the worst block;
- memory high-water.

The engine takes its memory when it is made: room for two graphs of the
heaviest demo at the device's rate, the most a load holds at once, since
it frees the graph it replaced on the next block. Loads within it never
grow the memory, and `process` never allocates.

**F5 Handshake.** The host makes the engine with the device's sample rate
and block size (`renderQuantumSize`); the engine answers with a hello: its
protocol and engine versions, rate, largest block, SIMD build, memory
pages and its audio channels in port order. The host refuses an engine older than its protocol (in a browser, a
stale cache) and reloads. Binary fixtures pin the records and the hello.

**F6 Browser life cycle.**
- Hidden, silent pages are throttled after five minutes; a wake lock and a
  media session keep a playing set alive.
- Autoplay waits for the first gesture: a key, a mouse press, or a touch
  as the finger lifts (the standard's activation events).
- Web MIDI is missing on some browsers, and the UI says so (F2).

**F7 Extension seams.** Instruments, effects, sounds and faces from
outside arrive as [packages](PLATFORM.md#community-extensions) after
parity. Until then every layer keeps the door open:
- Projects name modules by descriptor id and version, never by a closed
  enum, and an unknown or missing module opens as a labelled bypass. The
  B3 registry is a table, so WASM modules join it at load time (import-free,
  memory and CPU capped) without a format change.
- Presets, kits and scenes are data read by the C4 reader with C5
  migrations; a preset names its module, so it loads on any track that
  holds that module, including a second instance.
- Widgets draw by role from D5 tokens and a face, never from art fixed in
  code, so a face package swaps knobs, faders, pads and pedals whole.

## G. Quality and tooling

**G1 Oracle.** A reference hash tells us that bytes changed. The current
spec, test and measurement tell us whether the result is right. New features
get tests in the current system. Use the first version to resolve a
`keep` row's behaviour or investigate a regression.

1. **During the rewrite**, `cargo xtask oracle diff all` compares the current
   CLI's renders, compiled patches, descriptors and factory song with
   `tests/oracle/manifest.json` and the latest differences in
   `tests/oracle/approved.json`. The manifest stays frozen. The separate
   `cargo xtask oracle legacy` rebuilds the tagged CLI to reproduce it.
2. **When an output changes**, isolate the cause. Fix unintended changes.
   For an intended change, add a test of the new behaviour and compare the
   affected outputs. For audible changes include measurements and a
   level-matched listen. Record the new hash and reason as a proposal.
   An earlier approval applies only to its exact hash. Only the owner can
   approve a replacement by date. A recorded hash supersedes all earlier
   hashes, including the original. A return to one fails as unexpected.
3. **Before switching the root**, resolve every proposal with the owner.
   Daily checks accept proposed hashes. `cargo xtask milestone M9` rejects
   them. That command runs after the switch, so check the verdicts before
   `cutover.root-switch` as well. A null test alone cannot approve a hash.
4. **After the switch**, `studio.oracle-rebase` records every reference
   from the accepted new app, clears the legacy differences and retires
   the tagged rebuild and its approval path. Future changes to those
   references still require owner approval. Keep the independent DSP,
   migration and geometry tests. See the
   [retirement checks](ENGINEERING-REVIEW.md#retiring-the-legacy-oracle).

**G2 Tests.**
- unit tests;
- property and state-machine tests;
- golden audio and the block-size matrix;
- scenario replay;
- fuzzing of the song reader, protocol decoder and command parser;
- mutation testing of the engine core (`cargo xtask mutants`): each
  planted fault fails a test, or is listed as equivalent with its reason;
  functions are recorded by hash, so a run tests what changed;
- one end-to-end script per mode, driven through `ui.pointer`.

**G3 Counters.** The engine counts late events, event overflow, lost MIDI
and guard trips; the host counts each block's render time as a share of
its budget (a histogram that sets B10's timer errors apart), xruns and
dropped frames. Counts only rise; a debug panel and telemetry show the
change between reads.

**G4 One command.** `cargo xtask check` is the gate CI runs; until the
product ships, clippy, the mutants record and loom only advise, and the
nightly `--strict` run makes them fail. CI adds
`cargo deny`, the web tests and `ledger verify`. A push's CI stays under
ten minutes: `verify` runs the rows' cargo tests in one invocation per
package set and still fails a row whose filter ran no test, and a parallel
job runs `cargo deny` and the rows built in release. A push reruns only
the rows whose line changed or whose check builds a crate the change
reaches: a crate and those depending on it. A change outside the crates
reruns them all, but for files no row reads (the docs other than the
manual and the command reference, the agent notes, the state file). A
nightly run reruns every row.

**G5 Guards.**
- Own, researched Rust implementations come first. A workspace member may
  name only the external crates on the check's allowlist, each with its
  reason, and every crate in the build must be permissively licensed.
- Brand grep runs before every commit.
- A test count may never drop, and no new ignored tests are allowed.

## H. Protocols

Standards apply at the edges; inside, everything is A2 events, C commands
and frames. Each protocol has one owning crate, a pinned version and a
ledger row. Versions and sources: `lab/research/protocols/` (local).

**H1 Notes at MIDI 2 precision.** The A2 model (note ids, absolute `f32`
per-note expression, pitch in octaves) holds everything MIDI 1.0, MPE and
MIDI 2.0 per-note messages carry, so no later protocol changes the engine.
Mapping lives at the host edge: (channel, key) or the per-note number
becomes a `NoteId`; 7-, 14- and 32-bit values normalise to `f32`; MPE
member channels become `NoteExpr`. MIDI input at M4 (parity, no SysEx);
MPE input at M10 (`proto.mpe-in`).

**H2 MIDI out ports.** An external instrument is the `confu.midi_out`
module (port and channel params, no audio) standing where a track's
instrument would, so live notes, note repeat and sequencer cables reach it
as they reach any instrument. Its encoder writes MIDI 1.0 channel messages
and keeps one note per key per channel: a retrigger sends the off first;
a stop, a target change, leaving the graph or `release_midi` releases
every held key. The engine stamps each message with its absolute frame,
merges a block's by frame (slot order at equal frames, O(n log n)) into
a queue of fixed capacity. A full queue loses and counts starts, but owes
a release: it goes out at the first block with room, before any newer
start on its key, so no key stays held. The host drains after
every block and install and converts frames to device time with a
per-port offset (A1). M6 adds clock out (24 PPQN, start, stop, song
position) aligned to program latency, then clock in with drift smoothing.
- Check: three sequenced notes leave on their exact frames at block sizes
  1 to 1000; stop, removal and release leave no key held, even past a
  full queue; sending touches no heap.

**H3 Audio files.** Our own RIFF writer in `confu-media` (M2): PCM 16 and
24 bit, 32-bit float; the extensible format for PCM above 16 bits and above
two channels (float stereo keeps format 3); `fact` with float; `cue `
markers with labels. 16-bit is TPDF-dithered from counter-based noise, so a
render is the same file every time. The 24-bit writer rounds. M10 adds
broadcast `bext` with `TimeReference` on stems and RF64 for takes past
4 GiB (a reserved `JUNK` chunk becomes `ds64`). Tests read
every file back with a strict reader. Media in `.confu` is FLAC
(RFC 9639); lossy input is decoded once on import and stored as FLAC, so
renders stay deterministic.

**H4 Control and agents.** The C envelope is JSON lines, shaped like
JSON-RPC 2.0 without claiming it; param schemas are JSON Schema 2020-12
generated from the registry (C4). Hashed JSON is RFC 8785 canonical;
integers above 2^53 are strings. An MCP adapter over stdio ships in
`confu-cli` at M3, on the current stateless MCP revision: grants come from
the transport, never a handshake, and jobs map to its tasks extension. MCP
over HTTP (OAuth 2.1, protected-resource metadata, resource indicators)
and OSC 1.0 come after parity with the native host.

**H5 Browser platform.** Each API is feature-detected and degrades as the
[I/O table](PLATFORM.md#studio-io) says.
- M4: AudioWorklet (render-size hint and playback stats where present);
  output device choice with the media-element fallback, our service worker
  for cross-origin isolation, wake lock, media session and MIDI in.
- M5: Pointer Events 3; the WAI-ARIA 1.2 DOM mirror (D6) is our own, as
  the accessibility-tree library has no web adapter.
- M7 records takes. M8 keeps them in origin-private storage with
  `persist()` and uses Web Locks and `BroadcastChannel` for one journal writer.
- M10 adds browser input with echo cancellation, noise suppression and
  gain control off.

**H6 Loudness.** BS.1770-5 (in `confu-dsp`) feeds R 128 meters:
momentary, short-term, integrated, range and true peak (M6), checked
against the EBU conformance signals. The export report (M10) states
integrated level and true peak against a chosen streaming target.

**H7 Licences.** Specs are free to implement; code is the constraint. G5
refuses copyleft dependencies, MPL-2.0 included; LGPL system audio and
MIDI libraries are linked dynamically, never vendored. Plugins: the open format first, then
the widely supported commercial format through its MIT SDK on a
permissive binding, then the system format on Apple platforms. Network
tempo sync and the low-latency Windows driver interface stay out: their
licences are not taken.

**After parity.** The longer-term plan includes community packages
(faces, sounds, then modules, F7), native audio and MIDI, plugins in H7
order, open DAW project export then import, and MCP over HTTP and OSC.
Other directions include MIDI 2.0 I/O with capability inquiry, network
MIDI 2.0, control surfaces over MIDI, HID and gamepads, and WHIP and HLS
for going live. Private project formats, post-production interchange
(custom licence) and notation exchange stay out of scope.

**Sounds after parity.** Each is a module behind `module!` with its own
face, named by the owner or by what it is; a model follows a circuit or an
instrument, never a product.
- **Panama Automatic**, an autopan pedal: equal-power pan from an LFO
  synced to the engine clock (sine, triangle, slewed square, random),
  with depth, width and a tremolo mode.
- **NaughtyCEO**, an orange four-stage phaser pedal: four all-pass stages
  swept by one LFO through a modelled transistor bias, Speed and a
  feedback switch.
- **Smile Toddler**, a wah pedal with three modes: wah (an inductor
  band-pass swept by its treadle, A5), auto-wah (an envelope follower
  sweeps it) and a vowel mode (formant filters).
- **A pitch pedal** swept by its treadle: bend (fully shifted, heel to toe
  between two intervals), harmony (the dry note with a bent interval),
  detune (a few cents; the treadle sets the mix) and dive. Time domain,
  under 10 ms: two read heads on a delay line spaced by the detected
  period (a 1-bit autocorrelation tracker), crossfaded, reset at attacks.
  The wah and the pitch pedal are two pedals, each with its own treadle;
  they share the treadle's face and code.
- **An amp pedal**: preamp, tone stack and power-amp sag modelled per amp
  family of the 1950s to the 2000s, a clean channel, a noise gate before
  the gain, and a cabinet impulse response from the sample pool.
- **An FM and wavetable synth**: operators that modulate each other,
  wavetables from the pool, unison up to 16 voices a note (detune, spread,
  blend), several envelopes and LFOs through a modulation matrix, macros
  that turn many destinations from one knob, per-note expression (A2).
  Its cost is polyphony × unison, so B10 shedding drops unison first.
- **An electric bass and a single-coil guitar**: waveguide strings from
  the piano's work, pluck and pickup positions, the pickup's coil as a
  resonant low-pass, a passive tone control; slides, bends and mutes as
  per-note expression.
- **A granulator, its own instrument.** It reads the sampler's pool through
  the sampler's interpolating reader, so the sampler keeps its params and
  descriptor. Its grain engine (scheduler, windows, per-grain pitch and
  pan, freeze) lives in the SDK, so a later live grain delay that writes a
  ring buffer reuses it.
- **Also:** a tuner for guitar and bass inputs, a spring reverb
  (dispersive all-pass chirps, which the delay-network reverb cannot
  make), a bit crusher and sample-rate reducer, an octaver, and a vocoder
  with a synth as carrier and an input as modulator.

## Rewrite

The legacy app is frozen on the `legacy` branch and tag `legacy-final`,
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
| M0 Freeze | `legacy` branch and tag; legacy site at root; oracle; ledger; xtask | Oracle hashes reproduce on the legacy build |
| M1 Core | Workspace by layer, xtask, CI; `confu-dsp`, `confu-json`, B9 primitives, `confu-sdk` with A1 clock and A2 events | DSP goldens and metrics equal the oracle |
| M2 Engine | `confu-modules` via `module!` (B3), `confu-engine` with B1, B2, B7, B8, B10, B11, H2; `confu-render` with H3, `confu-cli` | Every oracle render bit-exact; block-size matrix green |
| M3 Song | `confu-song`, `confu-legacy`, `confu-session`, `confu-control`: C1–C11, D1; MCP over stdio (H4) | Every legacy song loads, validates and renders equal to the oracle; undo property tests |
| M4 Web host | Worklet shim, engine WASM with SIMD (B13), B9 browser side, F5, F6, D8, B6 | The demo plays at `/next`; touch-to-sound measured |
| M5 Interface | `confu-widgets`, `confu-surface` (D2), `confu-app` with C12: device scene, transport, pads, SEQ; then in slices: first-load and edit-time measures, the mode contract (D4), side panels and drawers, knobs and step locks, tracks and keys, scenes, screen life, the web mirror (D6) | Ledger rows for those areas; owner plays a beat once panels, knobs and step locks land |
| M6 Modes | Playable slices in ledger order. Studio accessibility and views, MX-1 core and first blend, instruments, B5 and FX, mixer with R 128 and sidechains, scenes, recording with A3, MIDI, Roll, automation with A5, time signatures, settings and press budgets | Each area's ledger rows |
| M7 Taps | B4 taps, stems real time and offline (B12); PL-1's deck core, media and jog; the set on one clock | Stems null |
| M8 Files | E1–E4, C10 journal, relink, settings; takes with their grid, their library, the deck library and the mixer's settings | Kill-and-recover; legacy import |
| M9 Parity | Key lock, the rack and the default set. Meet floor-device budgets, check the owner's library and screen readers, switch the root and verify rollback. Complete every row through M9 | The root serves the new app and `studio.oracle-rebase` passes |
| M10 After the switch | MPE, more export formats, cue and inputs, treadle pedals, master multiband and mid/side, microtuning, pattern generators, stem separation after its research, final face art and the measured first-load pass | Each area's ledger rows |
