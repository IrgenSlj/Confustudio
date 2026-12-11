# CONFUstudio Platform Plan

Start at the [session queue](#session-queue). The [status table](#8-status)
and [implementation sequence](#9-implementation-sequence) track release
work. Update this plan when a milestone or acceptance criterion changes.

## 1. What we are building

A modular audio platform: one realtime engine written in Rust, compiled to
WebAssembly for the browser and to native code for tools and (later) plugins. On
top of it sit a document core, a minimal UI, and _products_. A product is a
curated set of modules plus a layout and presets: a groovebox, a single synth, a
drum machine.

**Direction (decided 2026-11-30, ADR 0003).** The first product is a
groovebox its owner makes real tracks on, on phone and desktop:

- **Engineering and sound: producer level.** Measured, not claimed.
- **Interface: beginner friendly.** Every screen readable at a glance; no
  feature needs a manual to find.
- **Features: designed by use.** What the owner would reach for when making a
  track, nothing speculative.

**Identity.** CONFUstudio is an original, boutique music instrument:
designed, self-contained, opinionated, a little edgy. It is not a DAW in a
browser tab. The M3 prototype's look and sound is the seed.

- **Everything included.** One small world for a whole track: sequencer,
  sounds, sampling, effects, performance. No setup to make music.
- **A workflow you can feel.** Step entry, per-step sound changes,
  conditional trigs, chance, ratchets, chaining, performance gestures
  (punch-in effects, mutes, scenes, morphing), resampling. Constraints that
  make you creative.
- **Design as identity.** A strict visual system (type scale, grid, small
  palette, icons, motion, UI sound) that looks like an object worth owning.
  Edgy but legible. Identity-setting choices are art-directed by the owner.
- **Character in the sound.** Factory sounds and a demo song that say who we
  are in seconds; saturation and colour are deliberate features.
- **Learnable in minutes.** One mental model, visible state, forgiving
  defaults.
- **Original, never a clone.** Principles from the instruments we admire,
  never their names, layouts, graphics, legends or sounds.

**Interaction model: Blocks (ADR 0004).** Playful, viral, intuitive; in the
spirit of cubism, modernism and the Russian avant-garde, never a look-alike
of any existing product or game.

- **Everything is a block.** A track is a tower: pattern block on top,
  sound block below, effect blocks under it, standing on a shared floor (the
  mix). The master is the floor's own chain, ending in one bold diagonal.
- **Shapes mean signals.** Blocks interlock by notch: square = rhythm and
  events, round = sound, triangle = modulation. If it fits, it works; Rust
  decides what fits, from the descriptors.
- **Colour is family** (emerald sound, marine time and patterns, deep orange
  effects, dusty grey utility); **size** follows one modular grid.
- **Depth in place.** Tap a block for its big controls; hold to open it (every
  param). Release returns. No menus, no cables on the product surface.
- **Alive.** Blocks pulse with their own level, squash on a tape stop,
  stutter on repeat, reshape while scenes morph. The snap (motion, sound,
  haptic) is the signature gesture.
- **One action vocabulary.** Every gesture is a named action reachable by
  touch, mouse, trackpad, keyboard and MIDI (with learn); the keyboard
  overlay is generated from the same map.

Work ships as **releases** (section 4): each one is deployed, has a demo song,
and changes something you can hear or use. Infrastructure is built only for a
feature in the same release.

The engine is the product's foundation, so it is held to engineering standards
that are measured, not described:

- **Audio quality.** Band-limited oscillators, smoothed parameters, declicked
  voices, oversampled nonlinearities, documented headroom. Every claim has a test
  that renders audio and measures it.
- **Realtime safety.** No allocation, locks, I/O, or unbounded work inside
  `process`. Enforced by tests, not by convention.
- **Determinism.** The same document and seed render bit-identical audio in the
  native build and the WASM build.
- **Minimalism.** Small, stable interfaces; few dependencies; a UI that renders
  module descriptors instead of hand-built pages.
- **Extensibility.** A new module is one file. A new product is one manifest.

Borrowed principles: module descriptors, an engine that owns time and
patches as data; UI and audio separated by messages; a document compiled to
a graph and updated by diffs; block processing, lock-free queues and
smoothing. We study open designs and copy no code.

The JavaScript prototype that preceded this plan is preserved at the git tag
`prototype-final`. See section 7 for what is ported from it.

## 2. Architecture

See [Systems](SYSTEMS.md#1-the-whole) for the browser signal and data flow.

1. The engine owns musical time and DSP. The UI presents telemetry against
   the device clock.
2. The document core compiles songs into engine patches and binary updates.
   The engine has no dependency on the song format.
3. Rust descriptors define module parameters, ports and Blocks metadata.
   The app builds its controls from the exported descriptors.
4. Transport state, playhead, meters and selection live outside the
   persisted document.

### 2.1 Engine internals

- **Block processing with sample-accurate events.** The worklet calls the engine
  per 128-frame render quantum. The engine splits each block at event offsets, so
  a note at sample 37 starts at sample 37. Control-rate modulation runs per
  32-frame sub-block; audio-rate paths run per sample inside a module.
- **Graph.** Modules live in a `Vec` of slots and connect by `(slot, port)`
  index, not by pointer. Execution order is topologically sorted when the patch
  changes. A cable that closes a cycle gets one block of delay.
- **Memory.** Parameter changes and Rust `process` are allocation-free.
  Structural patch loads can grow WASM memory, and the worklet refreshes its
  typed-array views if the buffer changes. A fixed arena and bounded
  structural operations remain planned when the workload calls for them.
- **Math.** All transcendental functions go through `confu_dsp::math` (`libm`), so native
  and WASM produce identical floats and golden files are shared between them.
- **Signal conventions.** Audio is ±1.0 nominal with headroom to +6 dBFS before
  the master limiter. Control is 0..1 (unipolar) or −1..1 (bipolar). Pitch is
  octaves relative to C4 (1.0 per octave). Gates are 0/1. Notes travel as events,
  not cables; instrument modules own voice allocation. Polyphonic cables wait
  until a product needs them.
- **Transport and sequencing.** 960 PPQ. The transport is engine-level (tempo,
  play state, sample position). Sequencers are modules: they read the transport
  and emit events on event ports wired to instruments. Swing, microtiming and
  probability are resolved in ticks with a seeded RNG (pattern seed × loop count),
  so playback is repeatable.

### 2.2 The module contract (`confu-sdk`)

```rust
pub trait Module: Send {
    fn descriptor(&self) -> &'static ModuleDescriptor;
    /// Called off the hot path. Allocate everything here.
    fn prepare(&mut self, ctx: &PrepareContext);   // sample rate, max block
    /// Clear state, keep allocation, jump (unsmoothed) to these param values.
    fn reset(&mut self, params: &[f32]);
    /// Realtime. Must not allocate, lock, or block.
    fn process(&mut self, ctx: &mut ProcessContext);
    /// Module data (sequencer steps; later, sample frames). Between blocks.
    fn write_data(&mut self, offset: usize, data: &[f32]) -> bool { false }
}

pub struct ModuleDescriptor {
    pub id: &'static str,          // stable, namespaced: "confu.osc"
    pub name: &'static str,
    pub version: u16,              // bump on param/port changes; migrations keyed on it
    pub kind: ModuleKind,          // Instrument | Effect | Sequencer | Utility | Mixer
    pub params: &'static [ParamDescriptor],
    pub inputs: &'static [PortDescriptor],
    pub outputs: &'static [PortDescriptor],
}

pub struct ParamDescriptor {
    pub id: &'static str,          // stable within the module
    pub name: &'static str,
    pub unit: Unit,                // Hz, Db, Ms, Semitones, Percent, Ratio, None
    pub min: f32, pub max: f32, pub default: f32,
    pub curve: Curve,              // Linear | Exponential | Stepped(n)
    pub smoothing_ms: f32,         // 0 = unsmoothed (discrete params)
}
```

`ProcessContext` provides input/output buffers, smoothed per-sample parameter
values, the events for this block (with sample offsets), and transport state. The
SDK must stay small: if a change to it does not serve at least two modules, it
does not go in.

### 2.3 The host protocol

The browser host and worklet exchange messages over a `MessagePort`.
Ordered control batches contain little-endian binary records. The worklet
validates and applies those batches between engine renders. The host
coalesces replaceable previews and bounds the backlog. Patch loads form
ordering barriers and acknowledge graph initialization before subsequent
controls use its slots.

The patch compiler worker resolves and validates graph data and execution
order before sending the prepared bytes to the render instance. Telemetry
returns in recyclable buffers stamped with render time. The
[browser audio plan](BROWSER-AUDIO.md) records limits, recovery and the
remaining device checks.

The engine exports a plain C ABI from an import-free WASM module. CI checks
imports and native/WASM parity.

### 2.4 Repository layout

```
Cargo.toml              workspace
rust-toolchain.toml     pinned stable + wasm32 target
crates/
  confu-dsp/            oscillators, filters, envelopes, smoothing, oversampling
  confu-sdk/            Module trait, descriptors, contexts, events
  confu-engine/         graph, transport, event routing, modulation, protocol decode
  confu-modules/        one file per module
  confu-render/         offline render, WAV I/O, measurements, quality suite
  confu-json/           strict JSON reader/writer, no_std, shared
  confu-doc/            document core: schema, migrations, commands, undo, compile, diff
targets/
  confu-cli/            render (patches and songs) · song · measure · descriptors
  confu-web/            cdylib → WASM for the AudioWorklet
  confu-doc-web/        cdylib → WASM document core for the main thread
app/                    Svelte 5 + TS + Vite: host, GB-1 instrument
tests/golden/           reference renders shared by native and WASM
tests/doc/              song/patch fixtures shared by Rust and the app
docs/                   PLAN.md (this file), PLATFORM.md, CONTROL-PROTOCOL.md,
                        TOUCH.md, SYSTEMS.md, BROWSER-AUDIO.md, SAMPLER.md,
                        INSTRUMENT-FACES.md, INSTRUMENT-ACOUSTICS.md,
                        KNOB-DESIGN.md, TAPE-LAB.md, adr/, images/
```

### 2.5 Front-end stack (owner decision)

- **Rust owns correctness.** The engine, and from R2 the document core: song
  schema and migrations, commands with exact inverses, undo/redo, compile to
  `EnginePatch`. A no_std-friendly crate (`confu-doc`), tested with cargo,
  exposed to the main thread as a second WASM module in the same style as
  `confu-web`: plain `extern "C"`, shared buffers.
  Document commands happen at hand speed, so they cross as JSON (debuggable);
  engine records stay binary (`protocol.rs`), and `confu-doc` emits them
  directly from `diff`.
- **The UI is Svelte 5 + TypeScript + Vite, a thin view.** It renders
  document state and sends commands. Use Svelte 5 runes for component state.
- **Styling:** plain CSS, shared design tokens, component-scoped styles and self-hosted fonts.
- **Rendering:** controls are DOM elements (focus, keyboard, screen
  readers). Use canvas and small SVG updates for the live displays, driven
  by output-timed telemetry.
- **Input:** `actions.ts` defines the action map and Web MIDI adapter.
  Integrating the remaining gestures, keyboard overlay and MIDI learn is R4 work.
- **Runtime state** (playing, playhead, meters, selection) lives in Svelte
  state, never in the document.
- **Next stack.** [Platform](PLATFORM.md) holds the end state (one Rust
  interface, egui behind an art spike) and its rewrite plan. The shipping
  interface and this queue stay authoritative until each step lands.
- **Current app:** GB-1 uses Svelte 5 and the `confu-doc` bridge.
  Rust migrates older saves when the library opens them.

- **Blocks backend API.** `app/src/document.ts` loads `confu_doc_web.wasm`.
  `DocumentCore.open()` migrates a saved song and returns its engine update.
  `preview()` and `apply()` use the same Rust command validation. Read the
  canonical song document with `snapshot()` and routing-specific control values
  with `parameters()`. The IndexedDB library in `app/src/store.ts` passes
  stored payloads to the document reader for validation and saves canonical
  snapshots directly. Send updates in order to
  `EngineHost.applyDocumentUpdate()`. Binary records keep the playhead
  running. A graph edit is a live replacement: the patch carries
  `carry: [[old slot, new slot], ...]` for every block that survives, so
  those modules keep their state and the transport keeps playing; only
  opening a song loads fresh and stops. Await
  the patch acknowledgement before addressing its block IDs or starting
  playback. Feed visible block IDs to `EngineHost.monitor()` for RMS,
  optional scopes, or sequencer note-ons. `readOutputTelemetry()` delivers
  display updates against the device clock. The action map and Web MIDI
  adapter live in `app/src/actions.ts`.

## 3. Quality bar

Every module is run through a generic quality suite (`confu-render::quality`) on
top of its own tests:

| Check                 | Requirement                                                     |
| --------------------- | --------------------------------------------------------------- |
| Finite output         | No NaN/Inf for any param combination on a sweep grid            |
| DC                    | \|mean\| < 1e-3 over 1 s at defaults                            |
| Headroom              | Peak ≤ +6 dBFS at defaults; documented worst case               |
| Realtime safety       | Zero allocations inside `process` (counting allocator in tests) |
| Sample-rate stability | Same musical result at 44.1, 48, 96 kHz within tolerance        |
| Denormals             | No CPU spike on silence tails (tested with timing)              |
| Determinism           | Two renders are bit-identical; native == WASM                   |
| Param smoothing       | Step change in any smoothed param produces no click (> −60 dB HF burst) |
| CPU                   | Per-module budget in µs/block, tracked by benchmark, ratcheted  |

Oscillator and nonlinear modules also report an aliasing figure (energy of
non-harmonic components for a high-note sweep). The first measurement in M1 sets
the baseline; changes may only improve it.

The browser side has one serving mode in test: the built app. Playwright e2e runs
against `vite preview` and checks that the worklet boots, audio is non-silent,
meters move, undo restores state, and reload neither loses data nor auto-plays.

## 4. Roadmap

Each step ends with something you can hear or run. Acceptance is commands
and measurements passing in CI. What exists is specified by the code, its
tests and [Systems](SYSTEMS.md); git holds the history. This section keeps
the rules, the open work in order and what was measured and closed.

### Rules for new sound work

- Rust first. The document and engine land with tests, and the view follows
  in the same PR whenever it can.
- Every module passes the quality suite at 44.1, 48 and 96 kHz: finite, no
  DC, headroom, no allocations, determinism, native == WASM. It also gets
  golden metrics and a CPU figure.
- Effects pass the signal through bit-exact while they rest.
- Oversample only around the nonlinear stage. Use ADAA on static
  waveshapers, and keep the dry path of Mix delay-aligned with the wet.
- Character is designed and then measured. Each module gets an A/B render
  in `target/demo/` and the owner's ear decides.
- Format changes bump `VERSION`, with a migration and a frozen fixture.
- When a specific behavior inspires a feature, define it independently
  and develop an original implementation using a clean-room approach.

### Session queue

Start each session here, in order; strike items as they land. Items 1–2 and 7–10
come from the local pro-audio brief (`.research/pro-audio/brief.md`). The
queue holds the decided behaviour; the brief holds sketches and tests.

**Next session.** Start with the two reproducible cases in items 3 and 4:
a rebuilt host reporting an old underrun and an A/B hold writing a scene
after release. Run the existing playback gate with the corrected diagnostic.
Use the recording to choose the next worklet optimization. The remaining
release order and owner listening decisions stay in this queue.

1. **A mixer you can trust.** The meters are in
   ([Systems](SYSTEMS.md#10-screen-and-telemetry-confu-dspsrcdisplayrs-targetsconfu-websrcdisplayrs)); still open:
   - Master: limiter gain reduction and LUFS M/S/I on the master screen.
   - Output-clock alignment is implemented. Verify the lights against wired output after unlock and route recovery.
   - The mixer opens in < 30 ms (81 ms now).
   - Pre-fader metering as a Settings option.
2. **Bad audio never reaches the speakers.**
   - The engine guard and the pedal light are in ([Systems](SYSTEMS.md),
     `app/src/gb1/guard.ts`). Still open: an e2e fault hook, and a red
     light on the track's pedalboard entry while the board is closed
     (placement is an owner call).
   - A registry-wide hostile-input suite (silence, impulse, param corners,
     non-finite params, block sizes) removes the causes, one fix per
     commit.
3. **Recording, transport and keys.** In: the engine logs the notes its
   repeater and arpeggiator play and the host writes them per step (one
   undo step; arp lines single notes, repeat lines the held chord, finer
   hits a ratchet). Play and Stop act on press. A resume plays every step
   once on its own tick (the step under the playhead no longer replays).
   Stop stops and returns to the start while tails ring; Stop again while
   stopped fades out in one block and clears every voice, tail, delay line
   and held repeat. Keyboard (`app/src/gb1/keys.ts`, Settings → Keyboard,
   stored per browser): Space play/pause, Shift+Space stop or play from
   the start, 1–9 tracks 1–9, Shift+0 track 10, Shift+1–9 tracks 11–19,
   0 the master, Q Seq, W Mixer, E Roll, R Automation, T FX, Y Project,
   U Settings, I Instrument; arrows, Return, [ ], − =, ⌘/Ctrl Z, Y, S and
   Shift+⌘/Ctrl+E as usual. The piano, drum and held-effect keys are fixed.
   The step keys 1–8 Q–I gave way to the views and tracks; steps take the
   arrows and Return. Still open:
   - Knob moves while recording write automation (the owner expects
     "record" to keep everything heard: notes, repeats, arps and moves).
   - Press-to-sound: measure tap → first sample on desktop and a phone
     (target: one quantum plus the device's output latency) and show the
     output latency in Settings.
   - O and P are free for the owner to assign.
   Sequencer: a held or picked pad edits NOTE/PITCH, VELO, MICRO and COND
   on every pick as one undo step; a conditional trig keeps its light and
   only a small centre point breathes; COPY keeps every step detail. Note
   repeat holds sixteen notes, keeps repeating through a restart and loses
   no recorded hit. Still open: check note repeat and arp by ear on a
   phone at 1/32 and high tempo.
   Performance strip: REPEAT and ARP (rate below, ARP's style above;
   drag: REPEAT any way, ARP up/down rate and sideways style). While the
   song plays and does not record they are held on the master (punch
   repeat, ARP pitched on 0/+7/+12/+19); stopped or recording, a tap
   switches the selected track's repeat or arpeggiator, which records, and
   both start off at every mode change. Stop runs a tape stop first (Settings:
   off, 1/2, 1, 2 or 4 beats; default 2); a second Stop cuts it. The pads'
   function keys are [▲|▼], [Hold|Chromatic], Chords, [Accent|Vel 90]:
   chromatic, chords and the roll's scale (lit on the pads) are shared
   with the piano roll and kept across tracks; Hold ends with the track.
   The REPEAT and ARP captions hang outside the keys in the knobs' 10 px
   grey type, so the keys keep Fill's size and axis (e2e checks the boxes).
   Next session, on the owner's phone test:
   - Baseline the underrun counter when a host attaches to an existing
     audio context. Rebuild at count five, then advance to six. Only the
     increment should pause analysis. Keep lifetime counts available for
     diagnostics. Run master arp and tape stop under wired capture after
     this fix; correlate any new warning with an actual gap.
   - Tune the master arp by ear (gate length, note set, Played style maps
     to Up on the master) and the tape stop's default length.
   - Roll: show Hold and Chords state in the roll header (they work there
     but are only switched on the pads).
   - The Space bar while a tape stop runs; the tails after a tape stop.
4. **Master bar and mixer actions.** The master bar's DELETE / RESET,
   + RETURN and SHIFT keys, the in-place confirm with the screen warning,
   are in (`app/src/gb1/clear.ts`). Reset: track faders −3 dB, groups,
   returns and master 0 dB, every other mixer, bus and pedal param to
   default; instruments keep their sound. The master key folds the returns
   in the mixer only (folded elsewhere). The mixer shows ten fixed-width
   columns; edge keys (‹ N, › N) count the strips out of view and page to
   them. Group keys drag like track keys; a second tap on the selected
   group's key folds or opens it. No bar under a group: its key opens a
   group page in the instrument panel (`GroupPanel.svelte`) with name,
   tracks, fold, effects and delete (ungroup, the tracks stay). It has no
   colour, because groups stay black. An empty group's key deletes it on a
   double tap. Notices are tap-to-dismiss pop-ups: messages go after 5 s,
   audio problems stay until they clear. On a phone a drawer stops at the
   gear tabs, so Mixer and the rest stay in reach (an open drawer hid them:
   the reported "Mixer does nothing"). Still open:
   - Fix scene A/B hold ownership in `Crossfader.svelte`. Press A, press
     B, release A before the hold threshold, then release B before its
     threshold. Neither scene may be stored. Bind an accepted hold to its
     pointer and side. Cancel timers on release, cancellation, lost capture
     and unmount. An intentional hold stores once as one undoable edit.
   - The instrument window's return option makes a return and opens its
     effect picker.
   - Track colours: a wider palette (owner approves the swatches).
   - Check on a real phone: hold-and-drag of keys and groups, the side
     tabs beside an open drawer, and the mixer edge keys.
5. **CPU limits.**
   - A track's pedalboard holds one main effect; after it only EQ and
     Limiter may follow. Picking another effect replaces the main one.
     The same budget rule holds everywhere pedals are added.
   - A CPU indicator (Settings switch) only if it reads true on every
     device: worklet render time against the quantum budget.
6. **Playing tempo live.** Tempo knob turns while playing cause repeated
   artefacts: find the cause (clock re-anchor, retriggers, synced delay
   times) and make tempo glide without them. Knob drag accelerates:
   fine for small moves, fast for long drags.
7. **Timing.**
   - Modules report latency in whole samples; the 4× round trip becomes
     29 samples.
   - Choose the bypass transition from the existing level-matched auditions
     before changing saved mix timing. Compare both switch directions on
     bass, kick, sustained keys and parallel drums. The aligned ramp trades
     a smaller level dip for pitch and attack changes. Once selected,
     test the chosen dry-path timing against legacy mixes and stems.
   - Graph-wide delay compensation runs at every summing point, computed
     in worker preparation.
   - Budgets: engine latency = limiter lookahead + ≤ 1 ms; no long task
     > 50 ms while playing; INP < 100 ms.
8. **Export and stems.**
   - Export formats: 24-bit (default), 16-bit with seeded TPDF dither,
     and 32-bit float.
   - Rates 44.1, 48 and 96 kHz. Large files stream through OPFS. A
     loudness report follows each export.
   - Stems export from the PROJECT tab, with a checklist of tracks,
     groups and returns and presets. Float is the default for stems.
   - All stems share one pass, start at sample 0 and have equal length.
     Mix stems null against the pre-master bus.
9. **Metronome, Settings, MIDI.**
   - Metronome options in Settings: level, sound, accent, subdivision,
     count-in.
   - An always-visible CLICK indicator, lit when on and faded when off.
   - Settings become sections: working rows, plus disabled "Soon" rows
     for planned controls.
   - MIDI: sustain (CC64), pitch bend with a range setting, and the mod
     wheel driving vibrato.
10. **Audits.**
   - Undo: 25 varied edits undo to an identical document; one gesture is
     one step (200 steps exist).
   - Pitch: every note of every instrument within ±1 cent of 12-TET
     (piano: its stretch curve), with no drift on the anchored clock.
11. **DSP engineering review** (speed slice measured 2026-12-10). WASM in
   V8 runs at 1.0–1.4× native, and `+simd128` alone changes nothing, so
   the cost is algorithmic. The 4× inner stage is now 23 taps.
   Next: the saturator's tape solver (3.2%) and poly (3.4%), then the
   instrument and effect circuit audit, each change with a metric.
12. Saturator and fuzz prints, then a level-matched listening round for
   the saturator, fuzz, ensemble and dynamic EQ (A/B renders in
   `target/demo/`).
13. U35 step selection and per-step locks (design first with the owner).
14. Shared voice core (priority, unison, drift), ducker audio key, demo
    song and factory sounds.
15. Physical device gate (§9 rows 2–3), then close R4 (§9 row 6).
16. R5 sampler:
    - first close the S1 live-replacement and device checks in
      [sampler acceptance](SAMPLER.md#live-replacement-and-storage);
    - then the engine primitives: offline level, pitch and onset
      analysis; loop, reverse, envelope and choke; slice data;
    - then shaping and resampling on the accepted capture path.
17. Owner calls:
    - where the CLICK indicator sits;
    - the Settings layout;
    - the fault light when the pedalboard is hidden;
    - the Ensemble pedal's name and the next pedals;
    - cheaper abstract synth art;
    - the two pad-header boxes.

    Not yet checked on screen: the lock-screen mascot gags and the synth
    faces' taller art plate.

### Open scope by area

1. **Browser audio and touch reliability (§9 rows 2–3).** Steps and device
   acceptance are in the [browser audio plan](BROWSER-AUDIO.md).
   - **Physical release gate:** wired demo and stress captures on the
     owner's iPhone 11 and older Surface first, then iPad and Android.
     Check interruption, route changes and held releases with the
     [capture procedure](BROWSER-AUDIO.md#physical-capture-procedure).
     Record OS, browser and output route; set the support floor and
     callback budget from the results.
   - Trace the graph install, sample commit and first audible onset through
     the existing physical gate. Bound oversized transactions and recover
     the compiler after fallback. Use the
     [edit workload](BROWSER-AUDIO.md#live-edit-acceptance) to decide
     whether slot construction or retirement needs staging.
   - **Mixer opening** (Pixel 7 viewport, 4× CPU): stress 81 ms longest
     task, demo 60–69 ms; Svelte mount is ~85 ms of JS samples, the rest is
     style and layout of the console DOM. Reprofile mount and paint against item 1’s opening target before choosing a UI change.
   - **Audio-thread budget:** shedding oversampling and chorus under
     underruns changes the sound, so it waits for the owner (crossfaded
     switching and a listening check). Add per-voice cost to the stress
     report. Repaint only on telemetry changes, `ResizeObserver` sizes, no
     per-frame allocation.
   - A second loudness implementation for an independent level check.
   - On the library path, `loadLibrary` materializes every document.
     Compare time to first playable note and peak heap with one and 500
     saved songs. Fetch the remembered song by ID and page picker summaries
     if library size drives the cost. Update summaries with the same save
     transaction, including recovery copies and legacy import.
   - Exercise transport, graph initialization and recovery, storage, scene
     scope, Keep and both exports through the production bundle.
2. **Close R4 (§9 row 6).**
   - **Module readouts:** a small state record per module on the ~30 Hz
     telemetry frame, from preallocated buffers: the loudest voice's
     envelope stage, the kick's pitch sweep, the delay taps, the limiter's
     gain reduction.
   - **MIDI follow-ups** (sustain and bend are queue item 9): grouping simultaneous notes into a
     recorded chord, action-map integration and keyboard overlay, learn
     with pickup, relative encoders and 14-bit pairs, per-device mappings
     in IndexedDB, MIDI output and external sync. Physical controller
     checks.
   - **The rest of the screen:** the Band as a track picker, the
     drum-voice envelope phase dot (needs per-voice telemetry), lanes on
     effect and mixer params, and the automation precedence rules.
   - **First session, phone and tablet controls,** arrangement and routing
     feedback (review items 2–11). Check channel 7 beside the returns,
     two simultaneous faders, pad plus knob, cancellation and drawer
     changes during a drag. A captured pointer keeps its original target.
     Check that channel, value and unit are readable above the finger and
     that an audio notice leaves the active control usable.
   - **Release check:** build and rearrange a beat by touch and by
     keyboard; show a rejected placement and undo it; build a two-minute
     arrangement; reload without autoplay; keyboard, axe and 375 px checks;
     physical iPhone first-tap unlock, mute switch, backgrounding and
     visual sync.
3. **Finish R6 (§9 row 7).** Each item is its own audible increment.
   - Saturator and fuzz: the owner's prints and a listening round; a
     component-value tone stack for the fuzz if the SVF low-pass sounds
     too plain.
   - Echo: a BBD compander and its hiss. Ducker: an audio key.
   - **Voice core** (`confu-dsp/src/voice.rs` has allocation, the 3 ms
     steal fade and opt-in round-robin): move last, low and high note
     priority, unison with detune and stereo spread, and seeded per-voice
     drift into the shared core, so every instrument gets them.
   - **Mix:** validate gain staging, dry/wet alignment and transitions
     against the [signal-path timing baseline](BROWSER-AUDIO.md#signal-path-timing-baseline).
     The bypass decision and bus compensation belong to queue item 7.
   - A demo song and factory sounds that say who we are in seconds.
4. **Instruments.** Each sound change needs the quality suite, a CPU figure
   and a level-matched audition; [acoustics](INSTRUMENT-ACOUSTICS.md)
   tracks calibration.
   - Owner listening passes for AcidLove, MonoCeros, PolyPragmon and Piano.
   - MonoCeros: an aliasing metric for the voice.
   - Piano calibration: partials up to n = 20 within one cent of
     f₁·n·√((1+Bn²)/(1+B)); centroid rising with velocity; T60 per register
     within a published grand's range; visible two-stage decay; polyphony
     budget from the CPU test on a mid-range phone.
5. **R5, the sampler (§9 rows 8–9).** S1 is in [sampler projects](SAMPLER.md).
   Close live sample activation and measure large imports on physical devices, then add
   multi-slot selection, shaping and Keep-to-pad.
   - **Playback:** start, end and a crossfaded loop, reverse, a
     modulatable start; envelope, filter, velocity and choke groups; the
     vintage converter mode. Bit-exact playback at ratio 1.
   - **Assets.** Digest storage, acknowledged pages and shared resident
     PCM shipped in S1. Track storage accounting and safe reclamation under
     [sampler acceptance](SAMPLER.md#live-replacement-and-storage).
     A page pool or alternate backing store needs a measured workload.
   - **Resampling:** record the master or any track or bus tap into a pad
     through the engine capture path, reusing Keep's bar-aligned chunks.
   - **Full sampler:** slicing by grid, transient (spectral flux) or hand,
     with chop to pads; key and velocity zones with round-robin; a beats
     warp mode, then a phase-locked vocoder (Laroche–Dolson).
   - **Factory kit:** our drum synth resampled, plus CC0 recordings the
     owner confirms one by one. No recordings of other makers' instruments.
6. **Later instruments and workflow (§9 row 10), by use.**
   - **Drum synth generator** (`confu.drums` v2): kick (sine with pitch
     envelope, click and drive, plus a bridged-T mode), snare (two modes
     plus noise), hats (six squares into band-passes), clap (noise bursts
     and a tail); Generate rolls a kit from a seed within musical ranges,
     with a wildness amount and locked params.
   - **Shared module LFOs** (`confu-dsp::lfo`): shapes, S&H, smooth
     random, sync or Hz, fade-in, trigger modes, per-voice key-synced
     phase, LFO-to-LFO depth.
   - **Amp and cab:** triode preamp, power-amp sag, a short minimum-phase
     IR (sources approved by the owner).
   - **Timeline lanes:** any `(block, param)`, clip lanes per pattern and
     song lanes with curved segments, recorded from knobs (latch, touch,
     write) and thinned with Ramer–Douglas–Peucker; the song lane wins
     while it has points.
   - **MIDI:** MIDI tracks driving a `midi out` module with latency
     compensation; clock out at 24 PPQN with Start, Stop and SPP, clock in
     (PLL) last; thru per port; a MIDI strip in the mixer; native via
     `midir`.
7. **Deferred platform work.**
   - SPSC shared rings for control and telemetry when latency asks for
     them, with COOP/COEP/CORP and a production CSP.
   - A fixed WASM arena once samples need it.
   - ESLint and Prettier.
   - Revisit a step-edit fast path only if current traces show document
     work on the critical path. Worker-prepared binary graph loads already
     ship. Measure repeated identical prepares before caching them; key any
     cache by format version, relevant state, topology and carry mapping.
   - Oscillator hard sync. Stereo sends.

### Measured and closed

Do not reopen these without new evidence.

- **Poly 2× oversampling:** at resonance 0.9 the poly aliases at −82 dB,
  below the oversampled acid and mono voices; the floor is the oscillators,
  so 2× would only double the voice cost.
- **Cutoff interpolation:** stepped updates stay −61 to −75 dB from a
  per-sample reference on a 10 kHz → 300 Hz sweep in 15 ms; interpolating
  lags and measures worse.
- **WASM `simd128`:** bit-identical but no faster; the DSP is per-sample
  recursion the compiler cannot vectorise.
- **Spectrum in a worker:** one 2048-point analysis takes 40 µs, about
  0.12% of a core per visible analyser at 30 Hz; a worker would save under
  1% on a phone.
- **Limiter on tracks:** its ~4 ms lookahead would put the track late with
  no delay compensation; Partizan covers per-track dynamics.

### After GB-1

The pro mixer, deck and radio, the Rust interface, native hosts, the
control protocol, the assistant and sharing follow the
[platform rewrite plan](PLATFORM.md#rewrite-plan).

## 5. Working agreement

- Develop in small, verified increments on `main`. Each commit states what
  changes for the player or what it verifies. Push each finished increment
  and check CI on the pushed revision.
- Tests come with the change, not after it. A bug fix starts with a failing test.
- Dependencies are justified in the PR that adds them. The engine crates aim for
  `libm` plus nothing; tooling crates may use more.
- Update the status table below in the same PR that changes the status.
- Docs hold specs and the plan, not history: no dated notes, gate reviews,
  sign-off documents or session handoff files. Git is the archive. An ADR is
  written only when a decision in this file is reversed.

## 6. Browser requirements

GB-1 requires AudioWorklet and WebAssembly.

## 7. Porting map from `prototype-final`

Read with `git show prototype-final:<path>`. Everything else from the
prototype is either ported or superseded.

| Prototype path | Use in |
| --- | --- |
| `server.mjs` header and CSP policy | Production headers (deferred platform work) |
| `docs/security/*.md` | The assistant's account relay ([harness](CONTROL-PROTOCOL.md#harness)) |

## 8. Status

| Step | State | Notes |
| --- | --- | --- |
| M0–M3 Foundations | done | PRs #49–#52 |
| R1 Live and on phones | deployed | https://irgenslj.github.io/Confustudio/ · physical iPhone check open |
| R2 Sequencer | done | |
| R3 Performance | done | |
| R4 Blocks | integrated | Open: module readouts, MIDI learn, release check |
| R5 Sampler | S1 test release | Stereo WAV, pad and step playback with band-limited sinc reads, local save and portable project import/export. Next: live sample readiness and physical acceptance, then a lockable bank and shaping. [Sampler](SAMPLER.md) |
| R6 Sound and character | in progress | Thirteen pedals, returns A–H from any pedal (song v17), per-track colour. Next: the [session queue](#session-queue) |
| Instruments | in progress | Song v13 chords; AcidLove, MonoCeros, PolyPragmon and a first modelled piano in the left rack. Open: piano calibration, listening passes, physical-device profiling |

## 9. Implementation sequence

The release gate is rows 2 and 3. Review item numbers refer to the
[December 5 review snapshot](https://github.com/IrgenSlj/Confustudio/blob/47ea86f281143695ff98cceae664cbf6fabb9b50/docs/GB1-REVIEW.md).
Define versioning, import limits and consent before publishing a share flow.

| Order | Work | Evidence to advance | Review items |
| --- | --- | --- | --- |
| 1 | FireFighter detector queue, portrait Master entry, FX drawer selector, measured through the final limiter. | Done: deque fixture, independent offline peak check, browser acceptance. | 20, 30, 31, 54 |
| 2 | Demo and stress fixtures. Measure cold start, edit-to-paint and worklet rendering on browser and physical routes. Fix variable quantum output, audio interruption and held-note recovery. | Device, browser, route, sample rate, render timing and observed output gaps for playback and live edits. | 1, 7, 13–19, 25 |
| 3 | Bound control, graph, telemetry and capture work. Keep graph order and releases intact and expose overload counters. Profile main-thread snapshots and expensive paints on the same fixtures. | The stress project plays through graph edits, capture and pointer or MIDI bursts. Verify atomic publication under oversized batches, canceled edits and compiler fallback. | 21–24, 26–29 |
| 4 | Song-only export/import and worker-rendered stereo WAV. Dirty revisions, interrupted-save recovery, two-tab conflicts, round-trips. | Reopen exported and migrated projects, verify arrangement plus tails in WAV, keep the last committed edit across reload. | 10, 12, 39–41, 46 |
| 5 | Song v13 and the instrument family with [faces](INSTRUMENT-FACES.md). | Each instrument: quality suite, golden metrics for its signature behaviour, CPU on the stress fixture, a level-matched A/B render and the owner's listening pass. | 9, 36, 38 |
| 6 | Close R4: first session, phone and tablet controls, arrangement and routing feedback, action-map integration, MIDI learn, module readouts, automation precedence. | A two-minute track by touch and keyboard. Focus, drag alternatives, note and chord recording and MIDI on supported devices. | 2–11, 50–51 |
| 7 | Finish R6: mix gain, dry/wet alignment and transitions; demo and factory sounds; voice features; audio-key ducking. | Level-matched audition, DSP and latency checks, native/WASM parity and a measured cost on the stress fixture for each sound change. | 30–38, 41 |
| 8 | Validate R5 S1 on physical hardware, then per-step sample selection, shaping and engine tap capture. | WAV import, sequence, reload and a portable project round-trip in clean storage on desktop and an emulated phone. Verify first-hit continuity on cold live replacement, overlap memory pressure and physical audio before resampling. | 42–48 |
| 9 | Chops, tempo playback, the HQ interpolation path, mixer and effect automation, stems, MIDI interchange and MIDI out. | Slice placement, long-run sync, stem alignment, automation seek and MIDI loopback. | 12, 47–52 |
| 10 | Extend the instrument family; assess [platform](PLATFORM.md#rewrite-plan) steps from use; a native host if the browser misses device or routing requirements. | Each feature adds an audible capability or closes an observed gap within the device budget. | 19, 38, 49, 52, 56 |

### Browser playback fixtures

- [GB-1 demo](../examples/gb1-demo.confu-song.json): kick, hat and bass,
  then the full kit and lead; a drum group insert, conditional fills,
  section patterns and two filter scenes; 60 bars, two minutes at 120 BPM.
- [GB-1 stress](../examples/gb1-stress.confu-song.json): 12 tracks with
  active EQ, drive and echo chains, ratchets and frequent filter locks,
  through the same output path.

On a device: import the fixture in Song, enable Song mode and play. On the
stress project keep playing while switching Seq, Mixer and FX, dragging a
fader, changing a pedal and pressing Keep. Record device, OS, browser,
route, rough spots and the gesture that caused them; repeat after returning
from another app and after a route change. CI renders pattern A for
native/WASM parity.

To isolate Rust display work on the stress patch after a WASM build (local
ARM64 Node p95 per display block: 2.08–2.58 ms with 13 EQ analyzers,
1.44–1.47 ms with none):

```sh
cargo run --locked --release -p confu-cli -- compile examples/gb1-stress.confu-song.json > target/gb1-stress.patch.json
node scripts/measure-wasm-display.mjs target/wasm32-unknown-unknown/release/confu_web.wasm target/gb1-stress.patch.json
```

The worklet budgets 16 batches or 12 KiB per engine block and reports
the backlog in telemetry. It admits an oversized first transaction whole.
A graph replacement waits for old-control credits before switching slots.
