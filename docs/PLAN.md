# CONFUstudio Platform Plan

The [GB-1 UI checklist](#gb-1-ui-fine-tuning-checklist) records the annotated
feedback. The [engineering handoff](#engineering-before-detailed-uiux-tuning)
and [status table](#8-status) track release work. Update this plan when
implementation changes a milestone or acceptance criterion.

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

Prior art this design borrows from: VCV Rack (module descriptors, an engine that
owns time, patches as data), SuperCollider (UI and audio separated by messages),
Elementary Audio (compile a document to a graph and apply diffs), JUCE/Ardour
(block processing, lock-free queues, smoothing). Rack is GPLv3: we study its
design and copy none of its code.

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
  changes. A cable that closes a cycle gets one block of delay (Rack uses one
  sample; per-block is the price of block processing and is documented).
- **Memory.** Parameter changes and Rust `process` are allocation-free.
  Structural patch loads can grow WASM memory, and the worklet refreshes its
  typed-array views if the buffer changes. A fixed arena and bounded
  structural operations remain planned when the workload calls for them.
- **Math.** All transcendental functions go through the `libm` crate, so native
  and WASM produce identical floats and golden files are shared between them.
- **Signal conventions.** Audio is ±1.0 nominal with headroom to +6 dBFS before
  the master limiter. Control is 0..1 (unipolar) or −1..1 (bipolar). Pitch is
  octaves relative to C4 (1.0 per octave). Gates are 0/1. Notes travel as events,
  not cables; instrument modules own voice allocation. Polyphonic cables are
  deferred to R7+.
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
docs/                   PLAN.md (this file), SYSTEMS.md, INSTRUMENT-FACES.md,
                        BROWSER-AUDIO.md, INSTRUMENT-ACOUSTICS.md, SAMPLER.md,
                        KNOB-DESIGN.md, adr/, images/
```

### 2.5 Front-end stack (owner decision)

- **Rust owns correctness.** The engine, and from R2 the document core: song
  schema and migrations, commands with exact inverses, undo/redo, compile to
  `EnginePatch`. A no_std-friendly crate (`confu-doc`), tested with cargo,
  exposed to the main thread as a second WASM module in the same style as
  `confu-web`: plain `extern "C"`, shared buffers, no wasm-bindgen.
  Document commands happen at hand speed, so they cross as JSON (debuggable);
  engine records stay binary (`protocol.rs`), and `confu-doc` emits them
  directly from `diff`. Reused later by Tauri and nih-plug.
- **The UI is Svelte 5 + TypeScript + Vite, a thin view.** It renders
  document state and sends commands. Use Svelte 5 runes for component state.
- **Styling:** plain CSS with design tokens as custom properties (names from
  the owner's Claude Design token sheet) plus Svelte scoped styles. No
  Tailwind, no UI kit. Fonts self-hosted via Fontsource (OFL).
- **Rendering:** controls are DOM elements (focus, keyboard, screen
  readers). Use canvas and small SVG updates for the live displays, driven
  by output-timed telemetry.
- **Input:** `actions.ts` defines the action map and Web MIDI adapter.
  Integrating the remaining gestures, keyboard overlay and MIDI learn is R4 work.
- **Runtime state** (playing, playhead, meters, selection) lives in Svelte
  state, never in the document.
- **Later:** a Tauri 2 desktop shell around the same UI; the nih-plug plugin.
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

Each step ends with something you can hear or run. Its acceptance criteria
are commands and measurements, and a step is done when they pass in CI, not
when a document says so. Specs for finished work live in the code and its
tests. This section keeps what was decided and measured, then the open work
in order.

### Done

- **M0–M3, foundations (PRs #49–#52).** The workspace, CI, and the zero-import
  WASM that renders bit-identically to native.
  - DSP blocks: table BLEP/BLAMP oscillators with audible aliasing ≤ −107 dB
    up to 8 kHz; SVF and ladder within 0.01/0.02 dB of analog theory;
    half-band oversampling flat to 0.0013 dB with ≥ 76 dB stopband;
    BS.1770 LUFS passing the EBU 3341 cases.
  - The engine: Kahn-ordered slot graph, sample-accurate event splitting,
    and an anchored transport, so renders are bit-identical at any block
    size.
  - The first modules (sequencer, synth, drums, mixer, master with a 4×
    true-peak limiter, delay, FDN reverb), and the browser host with a
    5.3 ms output latency at 48 kHz.
- **R1, live and on phones (#53).** Pages deploy on every merge, Chromium,
  Firefox and WebKit in CI, per-module CPU budgets, click and denormal
  tests. Open: the physical-iPhone check (see R4 release below).
- **R2, a sequencer you can feel.**
  - Engine locks: sample-exact per-step sound changes for any param.
  - Trig conditions, chance, ratchets and micro-timing.
  - 16 queued patterns per track, and song mode as a pure function of the
    playhead.
  - `confu-doc` owns the song: migrations from v1, commands with exact
    inverses, undo and redo, compile and diff. Songs live in IndexedDB with
    visible autosave.
- **R3, performance.**
  - `confu.punch`: hold-to-repeat, tape stop, crush and a gliding filter.
    It is bit-exact at rest and after release.
  - Mutes and solos quantized to the bar, through `Engine::schedule`.
  - Eight scenes and an A↔B morph along each param's curve.
  - A scripted performance render: `confu render --performance-demo`.
- **R4, Blocks (most of it).**
  - Every descriptor carries its Block (family, notches, big controls,
    pages), and `confu_sdk::fits` is the one fit rule.
  - The v12 song: voice chains, group buses A–D with their own inserts,
    pedal bypass, per-note lengths, any MIDI note, key tracks, and a
    stand-in for unknown pedals.
  - The document WASM bridge. Live graph edits keep the surviving blocks'
    state and land bit-identically on a fresh load.
  - Output-clock telemetry: scope, meters, spectrum, gain reduction and the
    synth's live cutoff.
  - The automation window: lanes and LFOs over the engine's modulation
    layer (song v9), plus pad locks.
  - Presets: a user library plus a factory set. Knob-cap library.
- **R6 so far, sound and character.** The engineering rules for every
  pedal are under "Rules" below.

  | Pedal | Module | What it is |
  |---|---|---|
  | **Partizan** | `confu.compressor` | Two regimes. Comrade is a feed-forward glue with a soft knee; Iron is a feedback squash driven by one Suppress knob. Auto release, detector HPF, Mix, a GR meter. |
  | **RonaldDuck** | `confu.ducker` | A ducking curve you draw (depth, attack, hold, release, curve), triggered by the beat or by a key track's notes, with the live level on the pedal. |
  | **Fabulous EQ** | `confu.eq` | Eight bands: HP, shelves, four bells and LP, every band an analog-matched section (Vicanek). At 8 kHz a shelf is 0.07 dB off the analog curve (bilinear: 0.62 dB). Shown over the live spectrum. |
  | **BadDog** | `confu.overdrive` | An op-amp soft clip added to the clean signal, the ~720 Hz loop high-pass's mid hump, and a tone low-pass. 4× with first-order ADAA: −65 dB aliasing on a 5 kHz tone. |
  | **BatCat** | `confu.distortion` | A transistor boost into a hard clip with a cubic knee, then a tilt stack. 4× with second-order ADAA: −75 dB (8× alone: −66 dB). |
  | **Marsattacks** | `confu.echo` | Tape mode: three heads at 1×/2×/3×, saturation that holds self-oscillation, bandwidth falling with Time, one Wear knob. BBD mode: clocked buckets with modal Butterworth filters (Holters–Parker). |
  | **FireFighter** | `confu.limiter` | The master true-peak limiter and its master-only pedal face. |

  The synth gained glide (constant time, 0–1 s). The pedals have printed
  faces (`app/src/gb1/design/pedals/`).
- **Instruments, engines (2026-12-05).** Song v13 chord steps. `confu.acid`
  (diode ladder, accent sweep, slide), `confu.mono` v2 (three oscillators,
  transistor ladder, modulation section, velocity, bend) and `confu.poly`
  (six voices, OTA cascade, bucket-brigade chorus, voice modes, arpeggiator).
  Details and measurements under [Instruments](#instruments);
  signal flow in SYSTEMS §5b–5d.
- **Design track (owner-led).** These are integrated on Rust data:
  - the GB-1 v5 export (tokens, type, parts, both themes);
  - the one-box rack;
  - the touchscreen hand-off (transport column, touchpads, sound graphics
    from the modules' own DSP);
  - the Band screensaver;
  - the knob-cap library;
  - the pedal faces.

  The owner leads each identity pass. The [face guide](INSTRUMENT-FACES.md)
  records the integrated rack.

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
- Reference instruments are cited for the principle they prove, never
  copied, and never named in the repo.

### Next, in order

The rows of the [implementation sequence](#9-implementation-sequence) are
the order. This list holds each row's scope.

1. **Browser audio and touch reliability (§9 rows 2–3, review 21–23).**
   - Implementation steps and device acceptance are in the
     [browser audio release plan](BROWSER-AUDIO.md).
   - The worker prepares graph data and execution order off the render thread.
     Verify live commit and reclamation costs on the device gate. Preserve
     stable-ID carry, transport and release ordering.
   - Control backlogs are bounded and replaceable updates coalesce within a
     graph revision. Rejected batches recover through canonical state resync.
   - The visible chain scopes the analyzers. The worklet staggers analysis
     and recycles telemetry buffers. Use the local queue counters and
     external device recordings during acceptance. The baseline ARM64 Node
     p95 was 2.08–2.58 ms for a whole instrumented block against
     1.44–1.47 ms without analyzers.
   - Gate releases on repeatable phone and tablet playback plus interruption
     recovery. The [capture procedure](BROWSER-AUDIO.md#physical-capture-procedure)
     provides an instrumented worklet and a WAV gap detector. Record WASM
     transfer sizes and control-queue limits.
2. **Close R4 (§9 row 6).**
   - **Live record:** pads, computer keys and MIDI record against the same
     audible sample clock. Rust keeps rendered pattern and step transitions
     for each lane, including short loops and queued pattern changes. A
     chromatic pad chord is one undoable edit. Count-in and the runtime
     metronome remain open.
   - **Module readouts:** a small state record per module on the ~30 Hz
     telemetry frame, from preallocated buffers. It carries the loudest
     voice's envelope stage, the kick's pitch sweep, the delay taps and
     the limiter's gain reduction.
   - **MIDI input:** enable it in Settings on a platform with Web MIDI.
     All open inputs address the selected track. Melodic tracks receive
     pitched notes, drums play the selected lane's voice, and both capture
     velocity. A melodic step captures the last note pressed at that step
     when playing MIDI. Chrome desktop and emulated Android tests cover
     permission wiring with a simulated input, recording velocity, disconnect
     and track change. Physical controller and device checks remain open.
     [Web MIDI API](https://www.w3.org/TR/webmidi/)
   - **MIDI follow-ups:** sustain pedal control, grouping simultaneous MIDI
     notes into a recorded chord, action-map integration and keyboard overlay,
     learn with pickup, relative encoders and 14-bit pairs, per-device mappings
     in IndexedDB, MIDI output and external sync.
   - **The rest of the screen.** The Band as a track picker, the
     drum-voice envelope phase dot (needs per-voice telemetry), lanes on
     effect and mixer params, and the automation precedence rules.
   - **First session, phone and tablet controls,** arrangement and routing
     feedback (review items 2–11).
   - **Release check:**
     - Build and rearrange a beat by touch and by keyboard.
     - Show a rejected placement, and undo it.
     - Build a two-minute arrangement.
     - Reload, and check that playback doesn't start.
     - Keyboard, axe and 375 px checks.
     - Physical iPhone: first-tap unlock, the mute switch, backgrounding
       and visual sync.
3. **Finish R6 (§9 row 7).** Each item is its own audible increment.
   - **Saturator** (`confu.saturator`, BananaMontana): built. Tape is
     biased (an anti-aliased Langevin core plus 15% of the narrow
     Jiles–Atherton loop, substepped RK4), Tube a sagging biased triode,
     Iron a pre-/de-emphasised core. Drive is level-matched by a measured
     table; full-drive aliasing is −86 (tape), −61 (tube) and −62 dB (iron);
     3.4% of a core. Open: the owner's print and a listening round.
   - **Fuzz** (`confu.fuzz`, Psychotonic): built. A two-transistor-style
     gain stage into a piecewise-quadratic transistor curve (soft cutoff toe,
     hard saturation knee) with second-order ADAA, at 4×. Bias sets the
     resting point and a peak follower shifts it with the note, so a starved
     bias gates and sputters on decays. Octave blends a polyBLAMP full-wave
     fold (Esqueda, Välimäki and Bilbao, DAFx 2016). Level-matched by a
     measured table. Full-fuzz aliasing at 5 kHz: −92 (fat), −77 (starved)
     and −63 dB (octave); 2.1% of a core. Open: the owner's print, a
     listening round, and a component-value tone stack if the SVF low-pass
     sounds too plain next to it.
     [Yeh, Abel and Smith, DAFx 2007](https://dafx.de/paper-archive/details/mIq7vlQKu6pUlF467vvhgw)
   - **Echo:** done as returns: any return can hold Marsattacks (`dry`
     param, song v17). Open: a BBD compander and its hiss.
   - **EQ:** dynamic bands done (descriptor v2). **Ducker:** an audio key.
   - **Voice core** (`confu-dsp/src/voice.rs`: allocation, the 3 ms steal
     fade and opt-in round-robin are done; the poly has its own unison and
     the mono its own priority): move last, low and high note priority,
     unison with detune and stereo spread, and seeded per-voice drift into
     the shared core, so every instrument gets them.
   - **Mix:** validate gain staging, dry/wet alignment and transitions.
     The [signal-path timing baseline](BROWSER-AUDIO.md#signal-path-timing-baseline)
     records the source onsets, master delay and parallel return timing.
     Prototype phase-aligned oversampled insert bypass before bus compensation.
   - **A demo song and factory sounds** that say who we are in seconds,
     using the new instruments.
4. **R5, the sampler (§9 rows 8–9).** The S1 WAV workflow is available in
   [sampler projects](SAMPLER.md). Next, measure large imports and playback
   on physical devices, then add multi-slot selection, shaping and Keep-to-pad.
   - **Playback:** Hermite by default, plus a polyphase windowed-sinc HQ
     mode whose cutoff follows the pitch ratio. Start, end and a crossfaded
     loop, reverse, a modulatable start. Envelope, filter, velocity and
     choke groups. Accept: an interpolation aliasing metric in the golden
     file, and bit-exact playback at ratio 1.
   - **Assets:** content-hashed (SHA-256 via WebCrypto) in IndexedDB or
     OPFS. They stream to the worklet in chunks, into pools allocated at
     load time.
   - **Resampling:** record the master or any track or bus tap into a pad
     through the engine capture path, reusing Keep's bar-aligned take chunks.
   - **Full sampler:**
     - Slicing by grid, transient (spectral flux) or hand, with chop to
       pads.
     - Key and velocity zones with round-robin.
     - A beats warp mode, then a phase-locked vocoder (Laroche–Dolson).
   - **Factory kit:** our drum synth resampled, plus CC0 recordings the
     owner confirms one by one. No recordings of other makers'
     instruments.
5. **Later instruments and workflow (§9 row 10), by use.**
   - **Drum synth generator** (`confu.drums` v2):
     - Kick: a sine with a pitch envelope, click and drive, plus a
       bridged-T mode.
     - Snare: two modes plus noise.
     - Hats: six squares into band-passes.
     - Clap: noise bursts and a tail.
     - Generate: rolls a kit from a seed within musical ranges, with a
       wildness amount and locked params.
   - **Shared module LFOs** (`confu-dsp::lfo`; the mono and poly have
     their own for now):
     - Shapes, S&H, smooth random, sync or Hz, fade-in, trigger modes.
     - Per-voice key-synced phase, LFO-to-LFO depth.
   - **Amp and cab:** triode preamp, power-amp sag, a short
     minimum-phase IR (sources approved by the owner).
   - **Timeline lanes:**
     - Any `(block, param)`, with clip lanes per pattern and song lanes
       with curved segments.
     - Recorded from knobs (latch, touch, write), thinned with
       Ramer–Douglas–Peucker.
     - The song lane wins while it has points.
   - **MIDI:**
     - MIDI tracks driving a `midi out` module, with latency compensation.
     - Clock out at 24 PPQN with Start, Stop and SPP; clock in (PLL) last.
     - Thru per port.
     - A MIDI strip in the mixer.
     - Native via `midir`.
6. **Deferred platform work.**
   - SPSC shared rings for control and telemetry when latency asks for
     them, with COOP/COEP/CORP and a production CSP.
   - A fixed WASM arena once samples need it.
   - ESLint and Prettier.
   - Measured wiring (`examples/wiring_cost`): a live graph edit costs
     ~1.5 KB, parsed in ~15 µs on the audio thread; a step edit costs
     ~0.6 ms on the main thread. Later options: a step-edit fast path and
     a binary patch format.
   - Oscillator hard sync.
   - Oversampling for the poly's OTA cascade, if its aliasing metric asks
     for it.

### R7+, by demand

Share links (songs render identically anywhere), a desktop shell, the native
plugin target, more products via manifests, an expert patch view, and an AI
co-producer (edits as undoable document proposals, with provider access in a
separate service).

## 5. Working agreement

- Develop in small, verified increments on `main`. Each commit states what
  changes for the player or what it verifies. Push each finished increment
  and check CI on the pushed revision.
- Tests come with the change, not after it. A bug fix starts with a failing test.
- Dependencies are justified in the PR that adds them. The engine crates aim for
  `libm` plus nothing; tooling crates may use more.
- Update the status table below in the same PR that changes the status.
- No gate reviews, sign-off documents or session handoff files. An ADR is written
  only when a decision in this file is reversed.

## 6. Not doing

- Migrating the prototype. It is replaced, and pieces are ported deliberately.
- A third-party plugin ABI before there is demand.
- Electron. The desktop app, when it comes, is Tauri 2 around the same UI
  (§2.5); native also means the CLI and, later, plugins.
- An AI provider proxy in the app server.
- Supporting browsers without AudioWorklet and WebAssembly.
- Features nobody making a track would reach for.

## 7. Porting map from `prototype-final`

Read with `git show prototype-final:<path>`. Everything else from the
prototype is either ported or superseded.

| Prototype path | Use in |
| --- | --- |
| `server.mjs` header and CSP policy | Production headers (deferred platform work) |
| `docs/security/*.md` | The hosted AI service (R7+) |

## 8. Status

| Step | State | Notes |
| --- | --- | --- |
| M0–M3 Foundations | done | PRs #49–#52 |
| R1 Live and on phones | deployed | https://irgenslj.github.io/Confustudio/ · physical iPhone check open |
| R2 Sequencer | done | |
| R3 Performance | done | |
| R4 Blocks | integrated | Open: module readouts, MIDI learn, release check |
| R5 Sampler | S1 test release | Stereo WAV, pad and step playback with band-limited sinc reads, local save and portable project import/export. Next are device acceptance, a lockable bank and sample shaping. [Sampler](SAMPLER.md) |
| R6 Sound and character | in progress | Thirteen pedals: saturator, fuzz, ensemble chorus and a dynamic EQ joined on 2026-12-09; returns A–H from any pedal (song v17); per-track colour. Next: the [session queue](#session-queue-2026-12-09) |
| Instruments | in progress | Song v13 chords; AcidLove, MonoCeros and PolyPragmon use scrollable direction C faces in the left instrument rack. The AcidLove envelope preview and slide hint are available. `confu.piano` has a first playable model and touch controls. Open: piano calibration, listening passes and physical-device profiling |

## 9. Implementation sequence

Rows 2 and 3 are the next release gate. After the gate, validate existing
instruments by ear and close R4. Editable song and WAV export are available.
A shareable permalink, face-art preview and open-a-copy flow are unshipped.
Define versioning, import limits and consent before publishing a share flow.
Keep first-session demo and touch activation in R4. Keep stems, swing, MIDI
input and loudness targets scoped to producer workflows. Delay adding modules
until the mobile gate is proven. [Acoustic calibration](INSTRUMENT-ACOUSTICS.md)

The numbered references below trace back to the
[December 5 review snapshot](https://github.com/IrgenSlj/Confustudio/blob/47ea86f281143695ff98cceae664cbf6fabb9b50/docs/GB1-REVIEW.md).
The current implementation and remaining acceptance checks are recorded here
and in the [browser audio release plan](BROWSER-AUDIO.md).

| Order | Work on main | Evidence to advance | Review items |
| --- | --- | --- | --- |
| 1 | Repair FireFighter's saturated detector queue. Cover the portrait Master entry and the FX drawer selector. Measure on a current document routed through the final limiter. | Failing deque fixture passes after the fix. Independent offline peak check and browser acceptance pass. | 20, 30, 31, 54 |
| 2 | Establish demo and stress project fixtures. Measure cold start, edit-to-paint and worklet rendering on browser and physical routes. Fix variable quantum output, audio interruption and held-note recovery. | Report device, browser, route, sample rate, render timing and observed output gaps for representative playback and live edits. | 1, 7, 13–19, 25 |
| 3 | Bound control, graph, telemetry and capture work. Keep graph order and releases intact and expose overload counters. Keep reads in bounded chunks and writes sample-position bar cues. Profile main-thread snapshots and expensive paints on the same fixtures. | The supported stress project plays through graph edits, capture and pointer or MIDI bursts. Tests exercise full queues, large transactions and canceled work. | 21–24, 26–29 |
| 4 | Add song-only export/import and worker-rendered stereo WAV. Track dirty revisions immediately, recover interrupted saves, handle two-tab conflicts and validate round-trips. | Reopen exported and migrated projects, verify the arrangement plus tails in WAV, and preserve the last committed edit across reload. | 10, 12, 39–41, 46 |
| 5 | **Song v13 and the instrument family.** Chord steps, gate-overlap slide, AcidLove, MonoCeros, PolyPragmon and the modelled piano have landed with [faces](INSTRUMENT-FACES.md). Keep [instrument calibration](INSTRUMENT-ACOUSTICS.md) scoped to the current voices until the browser audio gate passes. | Each instrument passes the module quality suite, has golden metrics for its signature behaviour, a CPU figure on the stress fixture, a level-matched A/B render and the owner's listening pass. | 9, 36, 38 |
| 6 | Close R4. Improve first session, phone and tablet controls, arrangement and routing feedback. Finish action-map integration, MIDI learn, clock-mapped live record with a one-bar count-in and a metronome (runtime only), module readouts and the automation precedence rules. | Build a two-minute track by touch and keyboard. Validate focus, drag alternatives, note and chord recording and MIDI on supported devices. | 2–11, 50–51 |
| 7 | Finish R6. Validate mix gain, dry/wet alignment and transitions. Ship the demo and factory sounds. Choose saturator voicing after the tape bench, then build wet-only Return A conversion, voice features, audio-key ducking and dynamic EQ as separate audible increments. | Each sound change has a level-matched audition, DSP and latency checks, native/WASM parity and a measured cost on the current stress fixture. | 30–38, 41 |
| 8 | Validate the R5 S1 release on physical hardware. Continue with per-step sample selection, shaping and engine tap capture. | Desktop and emulated Android cover WAV import, sequence, reload and a portable project round-trip in clean storage. Verify memory pressure and physical audio, then captured timing before shipping resampling. | 42–48 |
| 9 | Continue with chops, tempo playback and the HQ interpolation path. Complete mixer and effect automation, stems, MIDI interchange and MIDI out when their preceding workflow gates pass. | Test slice placement, long-run sync, stem alignment, automation seek and MIDI loopback. | 12, 47–52 |
| 10 | Extend the instrument family and assess S7 and R7+ from actual use. Consider a native host if the browser misses defined device or routing requirements. | Each feature adds an audible capability or closes an observed workflow gap and fits the device budget. | 19, 38, 49, 52, 56 |

### Review ledger (2026-12-06)

| Scope | On main | Remaining |
| --- | --- | --- |
| Playback and recovery (13–19, 25–26) | Full-quantum output, releases under queue pressure, content-hashed WASM, interruption recovery and same-context processor rebuild | Wired physical runs and route recovery |
| Live graph edits (21) | Worker prepares and validates routing and execution order. New lanes receive runtime controls in the load transaction. Carried lanes preserve scheduled controls. | Measure live slot construction and reclamation on physical stress runs before changing the ownership model |
| Controls and telemetry (22–23) | Bounded queues, coalescing, overload resync and local counters. Visible-chain analyzers, staggered FFTs and recyclable telemetry buffers. | Check combined callback behavior on physical devices |
| Browser interaction (18, 27–29) | Reproducible demo and stress traces. Tempo command fast path and cheaper effect drawer mount. | Mixer opening profiled 2026-12-08 (Pixel 7 viewport, 4× CPU): stress 81 ms longest task, 200 ms interaction; demo 60–69 ms. Svelte mount is ~85 ms of JS samples, the rest is style and layout of the console DOM (16 LED elements per meter, two knob controls per strip). Removing the mount-time scroll read only moved the layout. Next: fewer meter nodes (one element with a gradient mask) and measure again |
| Capture and project continuity (12, 24, 39–41, 46) | Timed Keep takes, streamed in pooled chunks, with engine-timed bar cues. 24-bit arrangement WAV with cancellation, editable song interchange, Sampler S1 PCM bundles and retryable autosave with quota and two-tab recovery. | Sharing, stems, the lockable sample bank and wet-only Return A |
| Sound and navigation (20, 30, 54) | FireFighter detector fix, independent peak check and both portrait Master entries | Second loudness implementation and level-matched listening |

### Session queue (2026-12-09)

Start each session here, in order; strike items as they land.

1. **DSP engineering review** (speed slice measured 2026-12-10). WASM in
   V8 runs at 1.0–1.4× native (cpu test built for `wasm32-wasip1`, run in
   Node), and `+simd128` alone changes nothing, so cost is algorithmic. The
   4× oversampler was a third to half of each drive pedal; its inner stage
   is now 23 taps (drive pedals 12–37% cheaper, no golden metric worse).
   Next: the saturator's tape solver (3.2%), poly (3.4%), then the
   instrument and effect circuit audit, each change with a metric.
2. Saturator and fuzz prints, then a level-matched listening round for
   the saturator, fuzz, ensemble and dynamic EQ (A/B renders in `target/demo/`).
3. U35 step selection and per-step locks (design first with the owner).
4. Shared voice core (priority, unison, drift), ducker audio key, mix
   gain-staging validation, demo song and factory sounds.
5. Physical device gate (§9 rows 2–3), then close R4 (§9 row 6).
6. R5 sampler: device acceptance, then shaping and resampling.
7. Owner calls: PR #112, palette additions for track colours, the
   Ensemble pedal's name.

### Engineering before detailed UI/UX tuning

**Order from 2026-12-08:** the owner's UI round comes first.
1. [UI notes U1–U7](UI-NOTES-2026-12-08.md) are in progress on main.
   U1 (tall narrow windows), U7 (recessed greys), U2 (performance
   strip), U3 (PROJECT tab and settings nut), U4 (icon-only keys), U5
   (closable side panels), U6 (speaker gestures), U8 (FX key height) and
   U9 (ten mixer strips) are in.
   Round 2 (U10–U18) and round 3 (U19–U31, the last UI round before sound
   engineering) are recorded; every item lands before step 2. Each note's
   **Done.** line is the status. U18 is done: up to eight returns, any
   pedal, folded with the master (song v17). Open on 2026-12-09: U35 (step
   selection and per-step locks, design first with the owner).
2. **A6** is superseded: any return can hold the Marsattacks echo, so the
   `a6-return-a-echo` branch is not merged.
3. Then the [audio review queue](#audio-review-queue-2026-12-06): E1 step 2–3, E3, S6 (E2 and E1 step 1 done).

- **Live record:** note and chord recording now resolves the event timestamp
  against rendered Rust sequencer history, including MIDI note input. Retest
  that contract through the new keyboard, pad and transport layouts. The
  one-bar count-in (armed Record + Play) and the runtime click (screen
  CLICK, Shift+K) shipped 2026-12-08, sample-accurate in Rust and outside
  the master chain. Live record rounds to the nearest rendered step (it
  floored before, so a note played just ahead landed a 16th early), and a
  note up to an eighth before the count-in's downbeat records on step 1.
  [Web Audio output timestamp](https://www.w3.org/TR/webaudio/#dom-audiocontext-getoutputtimestamp)
- **Physical release gate:** run wired demo and stress captures on iPhone 11
  and the older Surface first, then iPad and Android. Check interruption,
  route changes and held releases. The
  [capture procedure](BROWSER-AUDIO.md#physical-capture-procedure) defines the
  test build, route and gap detector. The Chrome and Node measurements are
  repeatable proxies. Acceptance still requires recordings from the devices.
- **Audio review:** audition the
  [oversampled bypass renders](BROWSER-AUDIO.md#signal-path-timing-baseline)
  and use the [acoustic calibration renders](INSTRUMENT-ACOUSTICS.md) for
  AcidLove and Piano. Preserve saved mix timing through the bypass experiments.
- **Code and wiring pass:** exercise transport, graph initialization and
  recovery, storage, scene scope, Keep and both exports through the production
  bundle. Reuse the
  [browser interaction profile](BROWSER-AUDIO.md#browser-interaction-profile)
  for the mixer opening and drawer work. Keep browser clock and device API
  integration in TypeScript, and share musical timing, document commands and
  DSP in Rust. Move work across the WASM boundary when it removes duplicated
  rules or measured cost.
- **Detailed UI/UX:** the annotated checklist below shipped in #110 and
  #111. Open nits: RonaldDuck and Fabulous EQ faces are taller than the
  other pedals (their screens), and mixer channel 7 is clipped by the
  returns at the right edge.

### Audio review queue (2026-12-06)

Done: A1 limiter hold and two-stage release, 4 ms S-curve lookahead
(attack sidebands above 2 kHz −19.5 → −45.8 dB) and a gliding ceiling;
A2 sinc sampler playback (golden metrics for all). Next, in order:

1. **E1 audio-thread budget.** Step 1 is done (2026-12-08). Chrome 146+
   reports underruns in `AudioContext.playbackStats`. When it does, the
   host pauses spectrum and track scopes; master meters keep running.
   They return after 15 s without a dropout. That frees the 0.6–1.1 ms
   per stress block that analysis costs, with no change to the sound.
   Step 2, shedding oversampling and chorus, changes the sound. It waits
   for the owner's call: it needs crossfaded switching and a listening
   check. Step 3 adds per-voice cost to the stress report. Moving the
   spectrum to a worker is closed (2026-12-08): one 2048-point analysis
   takes 40 µs here, staggered across blocks at 30 Hz, about 0.12% of a
   core per visible analyser; a worker ring would save under 1% on a
   phone.
2. **A6** superseded by returns from any pedal. Stereo sends stay deferred.

Measured and closed without a change (2026-12-08): **A3** PolyPragmon at
resonance 0.9 aliases at −82 dB, below the oversampled AcidLove and
MonoCeros (golden `voice.*.saw_1khz_resonant`); the floor is the
oscillators, so 2× would only double the voice cost. **A4** stepped
cutoff updates stay −61 to −75 dB from a per-sample reference on a
10 kHz → 300 Hz sweep in 15 ms; interpolating lags and measures worse.
**A5** reverb shipped: line drift with Hermite reads (noise coloration
3.99 → 1.43 dB), a 100 Hz input low cut (40 Hz against 1 kHz
+3.6 → −12.9 dB), denser diffusers that scale with Size.
Its Hermite reads cost 0.34% of a core here (CI 0.74%); budgets for
reverb and sampler now follow the 5× rule. **WASM SIMD** (`simd128`)
stays off: bit-identical, but the stress song renders no faster, since
the DSP is per-sample recursion the compiler cannot vectorise.
3. **A7** done 2026-12-08: Keep clips are symmetric 24-bit, shared with the song export.
   **E2** done 2026-12-08: a short engine block ramps from the last heard
   sample to silence over 64 frames and is counted (`shortFrames` in the
   control-queue telemetry). A trapped engine fades its quantum out and
   raises the fault one quantum later, so host recovery starts from silence. **E3** repaint only on
   telemetry changes; `ResizeObserver` sizes; no per-frame allocation.
4. Sampler S6 rest: the vintage converter mode.

### GB-1 UI fine-tuning checklist

Open round 2026-12-08: [UI notes U1–U31](UI-NOTES-2026-12-08.md) (narrow
layout space, performance strip, PROJECT tab and settings gear, icon-only
instrument and FX keys, closable side panels, speaker gestures, recessed
greys).

The annotations are numbered in the order supplied. Image 1 shows shared
console controls, the sequencer, AcidLove, Punch FX and RonaldDuck. Image 2
shows the mixer, the generic drum panel, Marsattacks and Fabulous EQ. Image 3
shows the piano roll, PolyPragmon, Delay and Reverb. The visual notes below
combine the sketches with the written requirements so the checklist can be
used without the image attachments. Items are open until verified in the
production build. All items below were verified in the production build on
desktop and phone Chrome on 2026-12-06.

Preserve the fixed GB-1 chassis, the left instrument and right effects racks,
the existing artwork and finish, and the sequencer and signal-path contracts.
Prefer the current component language, Confu instrument titles, clear labels,
larger controls and usable contrast. Fit the existing device silhouette on
desktop and keep the side drawers reachable on touch layouts.

#### Shared screen and performance strip · Image 1

- [x] **Transport stack.** Make the four keys meet edge to edge, with larger
  icons and the same overall bank geometry across views. Add the vertical bar
  beside the Play triangle. Keep separate Stop and Record keys and preserve
  Play/Pause behavior and accessible names. Make the bottom instrument-rack
  key red with a keyboard or synth pictogram.
- [x] **Screen sliders and bank wheel.** Remove the small white symbols above
  the four sliders. Put the control names at the screen's upper edge, with the
  tracks close underneath and as tall as the area allows. Keep the four values
  legible. Make the horizontal bank wheel about twice its current height.
  Dragging it or using a trackpad must change banks as the wheel passes them,
  during the gesture. Keep tap, keyboard access and the existing per-bank
  editing behavior. Turning the wheel should send no audio parameter edits.
- [x] **Expression stick.** Enlarge the stick and give its cap a red finish.
  Move the vertical-axis caption to the left and the horizontal-axis caption
  above the cap. Verify that captions describe the connected destinations for
  both drum and melodic tracks. Preserve diagonal input, spring-back, focus,
  pointer cancel and loss-of-focus release.
- [x] **Tempo and swing.** Enlarge both knobs. Hide the swing amount printed
  beneath its knob while leaving the Swing label and screen readout. Format
  the screen, focused readout and accessibility value as a readable rounded
  percentage, including values such as 0.240000005 from a saved song. Keep tap
  tempo and the existing swing range and musical timing.
- [x] **Keep and scenes.** Use a red Keep key with white text, with clear
  availability and busy states. Make A and B narrow black keys with white
  text, roughly half their current width and as tall as the adjacent
  performance keys. Give the reclaimed width to the crossfader and add a red
  center marker. Retain tap-to-recall, hold-to-store, and keyboard and pointer
  fader operation.
- [x] **Right edge.** Stack five equal tall view tabs from the top of the
  performance strip down to the bottom of the pads. Use Sequencer, Mixer,
  Roll, Automation and Song. In the mobile layout fit six tabs into that same
  span, with a red Effects tab and black text. Give Settings its own large,
  deep marine-blue cartridge aligned to the screen above the stack. Give it
  the same protrusion as the tabs. Treat the cartridge as the Settings entry
  for both layouts. Retest focus, stage fit, zoom, labels and drawer access.

#### Sequencer, groups and instrument rack · Images 1–3

- [x] **Pad tray.** Carry the mixer's dark group bezel onto the sequencer.
  Keep Length, bar buttons, step count, page controls, and Copy, Paste,
  Clear and New in fixed places when availability changes. Reserve their
  footprint so disabled actions and page changes leave the 4×4 pads in the
  same position. Give the four function pads a permanent dark finish,
  larger symbols and lettering, and clear backlight on press or toggle.
  Retain page, chromatic, chord and fixed-velocity behavior.
- [x] **Group keys and Main.** Put a black nameplate or command strip beneath
  the group channel keys only. Give it direct access to adding the immediately
  adjacent track on either side. Use one undoable routing edit with the current
  group capacity, ordering and shared-instrument rules. Disable unavailable
  edges. Keep fold, mute, group FX, and track selection reachable. Visually
  group Delay and Reverb returns with Main by default in the footer and mixer
  so they read as an output section. Preserve separate return levels, access
  to both returns and Master, and the current send/return signal paths.
- [x] **Replace and unify the instrument rack.** Put a prominent red
  **REPLACE INSTRUMENT** key with white text at the top. Give each synth one
  continuous faceplate with logical sections printed into it. Favor larger
  knobs and faders and a clear hierarchy where it helps recognition. Stack
  related controls vertically in the narrow rack and keep each instrument's
  color, Confu title and appropriately sized touch controls. Realign the
  PolyPragmon oscillator controls marked in Image 3 so Range, Pulse, PWM and
  Saw read as intentional groups with consistent gaps and switch alignment.
- [x] **One sequencer and transport.** Remove the instrument face's pattern
  footer, duplicate step picker and instrument-pattern Play/Pause. Play
  instruments from the central sequencer, MIDI or main note controls. Keep the
  existing sound preview where useful and the one-shot audition action as a
  direct check of a sound or preset. Remove the crossed-out AcidLove Accent
  plot from the face and keep the Accent controls. Start lock editing from
  the main sequencer, preserve base versus locked values and provide a clear
  exit. Update the face tests that currently use the duplicate step picker.
- [x] **Track actions.** Make Delete Track red on every left instrument page.
  Show Confirm Delete in the same position, with a clear Cancel action and a
  predictable focus return. Keep Undo Delete and the guard against deleting
  the last track. Pair Export Presets and Import Presets as equal, wide keys
  in one row. Keep instrument-replacement confirmation distinct from
  deletion.

#### Mixer · Image 2

- [x] **Unity and travel.** Add a prominent red 0 dB mark at the actual
  unity position for every mixer fader, including groups, returns and Master
  where their ranges permit unity. Keep a readable dB scale, tall fader
  travel, usable fine adjustments around unity, headroom above unity on
  dB faders and a true off at the bottom. Keep the meter independent of
  fader position and preserve the existing Rust fader law, parameter
  smoothing and signal routing. Compare normalized travel, displayed dB
  and rendered gain at unity, at the ends, and during a smooth move.
  [Mackie Onyx fader and unity reference](https://mackie.com/img/file_resources/Onyx_Series_OM.pdf#page=16)
- [x] **Mute and Solo.** Stack two full-width controls, Mute above Solo,
  on channels and group strips with independent active states. The requested
  interaction is exclusive **between modes** and additive **within a mode**.
  Turning on the first mute clears active solos, and turning on the first
  solo clears active mutes. Further presses add or remove channels in that
  mode. Removing the last selection restores normal monitoring. Use one
  coherent engine update, including double-tap track mute, group membership,
  shared drum voices and the existing immediate or quantized timing. Test
  while stopped and while running, with sends and tails in the mix.
  [Ableton mixing and Solo in Place reference](https://www.ableton.com/en/manual/mixing/)
- [x] **Lock gesture direction.** Holding and dragging horizontally over
  mixer channel strips or faders scrolls the channel rail without moving a
  fader. Vertical fader motion adjusts only the captured channel. Support
  vertical pointer drag, trackpad vertical scroll over the fader and the
  requested two-finger touchscreen vertical adjustment. Handle the latter
  as one gesture with no gain jump when a finger joins or leaves. Preserve
  keyboard operation and fine adjustment. Sync the track rail with the mixer,
  keep returns and Main pinned, suppress accidental selection on drag, and
  release pointer capture cleanly. Test diagonal starts, touch cancellation
  and loss of focus. [W3C Pointer Events](https://www.w3.org/TR/pointerevents3/)

#### Piano roll · Image 3

- [x] **Vertical order and space.** From top to bottom use the note grid,
  a horizontal velocity lane, a black scale and selected-note strip, and
  a large two-octave keyboard. Give the note grid less total height than
  before while showing only two octaves at once so the notes and pitch lanes
  are taller and easier to hit. Align velocity bars with their step columns
  and keep their drag targets easy to find.
- [x] **Piano keys and pitch navigation.** Put octave up and down at the
  right side of the keyboard. Use properly overlaid black keys, large white
  keys and clear playing feedback. Keep the keyboard and two-octave note
  view in sync when stepping octaves, selecting an outside note, or reaching
  MIDI limits. All pitches reachable today should remain editable through
  octave navigation or the precise pitch field. Note audition should respond
  promptly on touch and preserve the existing shared input clock.
- [x] **Black edit strip.** Put Key, Scale, and the selected note's pitch,
  step, velocity and length together above the keyboard. Keep precise inputs,
  selection, undo, length handles, drag placement, follow and longer-pattern
  paging. Verify both two-octave octave navigation and note access at the
  ends of the full MIDI range.

#### Pedal fine-tuning · Images 1–3

- [x] **Shared foot row.** Enlarge each secondary foot-row knob and align
  its dial center vertically with the main footswitch. Put the knob name
  above and numeric value below. Keep the footswitch, LED, Trails where
  present, preset and reorder affordances clear at narrow widths.
- [x] **Punch FX.** Enlarge the central knob substantially and make it red.
  Place its name above and digits below. Recess the two performance sliders
  in gray using Partizan's inset as a material reference. Keep Repeat and
  Tape Stop reachable and preserve their hold and release behavior.
- [x] **RonaldDuck.** Enlarge the three main knobs. Tuck the far headphone
  cup behind the duck's head and enlarge the near cup on both full and
  thumbnail prints where it appears. Check the displayed curve against
  Rust's gain formula, tempo-derived minimum attack, trigger mode and Mix.
  Keep the curve, handles and riding dot in agreement, and show actual
  engine gain in note-triggered mode. Verify the release handle's inverse
  mapping as well as drawing the line. Use the existing DSP envelope as the
  reference for this visual fix.
- [x] **Marsattacks.** Bring the enclosure closer to the height of the other
  singles and crop the art to frame the UFO cleanly. Place the green
  Intensity knob at the pilot seat. Stack the two black Time and Wear knobs
  on the right. Recess Mode and Heads in gray to match the Partizan inset.
  Preserve separate head toggles, Tape/BBD selection and Trails.
- [x] **Fabulous EQ.** Add eight clear, individually backlit band on/off
  keys beneath the graph. Use bands 1, 3, 6 and 8 on for newly inserted EQs.
  Owner decision: song v16 switches bands 2, 4, 5 and 7 off in every saved
  EQ, including scenes (`eq_inner_bands_off` in `migrate.rs`). Keep the
  toggles consistent with the curve, selected-band knobs, bypass and audible
  response.
- [x] **Delay and Reverb.** Enlarge both pedals' knobs and arrange them around
  their respective artwork. For Delay, use the concentric print to support a
  central Feedback focal control with Time and Tone flanking it. For Reverb,
  use the stepped print to place Size and Damping in the upper pair with
  Decay lower and central. Keep the original illustrations readable and
  apply the shared foot-row Mix treatment to both.

#### Implementation order and verification

1. Capture current Seq, Mixer and Roll views with the same tracks and pedal
   chains as the annotations. Use the fixed stage as the layout reference.
2. Update the shared transport, screen, bank wheel and performance controls.
   Verify gesture routing before changing the sequencer and right-edge tabs.
3. Stabilize the pad controls and track footer. Apply the mixer gain and mute
   changes with runtime state tests. Verify group-extension undo and that
   return and master routing load as before.
4. Rebuild the roll footer and two-octave note view. Update the integrated
   instrument racks and move track confirmation into the action position.
5. Refine the pedals in isolation, then inspect the full effects rack.
   Check the ducker and EQ visually and against engine behavior. Reload an
   existing EQ preset and compare its curve and output before and after.
6. Review production screenshots from desktop, narrow phone portrait and
   tablet or landscape. Check drawer scroll, control reach, keyboard focus,
   accessible names, reduced motion and a playing stress project. Use
   existing Rust and browser tests where possible. Add regressions for
   bank-wheel changes during drag, fader axis isolation, additive mute/solo,
   inline confirmation, two-octave editing and per-band enable state. Preserve
   audio clock, automation, save/reload and graph-recovery behavior.

Two interpretation choices to carry into implementation are the visual
grouping of the already separate Main/return controls and preserving the
one-shot instrument audition action while removing the duplicate pattern
transport. A local exploratory implementation was stashed at this
documentation checkpoint. Review it against this checklist before reuse.

### Instruments

AcidLove, MonoCeros, PolyPragmon and Piano are playable in the integrated
left rack. The [face guide](INSTRUMENT-FACES.md) describes the current layout
and [instrument acoustics](INSTRUMENT-ACOUSTICS.md) tracks calibration.
Each sound change needs the module quality suite at 44.1/48/96 kHz, a CPU
measurement and a level-matched audition.

**Song v13 before the poly.** Landed on 2026-12-05. A step gains `chord`:
up to five extra notes in semitones from `note`, ascending, distinct,
non-zero and within ±24 (below the note allows drop and bass voicings), so
the poly and the piano can play six-note chords from one step. Migration:
no chord. `confu.seq` is descriptor v6. A step without a chord compiles to
the same 15 values as before, so every frozen fixture kept its bytes. The
step screen offers 17 qualities from a native select, and a chord it doesn't
list (from an import) shows as Custom and is kept. Chromatic pads record
the played chord and velocity together. The acid voice needed no format change.
- **Slide is gate overlap.** A step whose Length reaches the next step
  slides into it. That is how hardware-protocol acid instruments read
  overlapping MIDI notes.
- **Accent reaches an instrument as a lock.** `compile` turns a step's
  accent into a lock on the instrument's `accented` param. Locks sort
  before notes on the same sample. Every other instrument keeps the
  velocity boost.

1. **`confu.acid`: a single-oscillator bass with a diode ladder.** Landed
   on 2026-12-05 as AcidLove. The signal flow is in SYSTEMS §5b.
   The amp preview, waveform controls and original A/B render are available.
   The [articulation calibration](INSTRUMENT-ACOUSTICS.md#acidlove) tracks the
   reference listening gap. The early filter response measured within
   0.0001 dB of its linear model, and CPU was 0.65% of one core.
   - Saw, plus a square shaped from the saw, so both share its tilt.
   - The filter is a four-pole diode ladder solved zero-delay. The stages
     load each other, so the slope near cutoff is gentler than the
     transistor ladder and resonance squeals rather than rings. `tanh` at
     the input, 2× oversampled.
   - The filter envelope has a Decay control. The amplifier has a fixed
     1.2 s decay while held and a 4 ms release.
   - Accent shortens the filter decay, lifts the level and charges an RC
     "sweep" capacitor. Consecutive accents stack, and cutoff climbs with
     resonance.
   - Slide is an RC glide on pitch (60 ms default, a Slide knob from 20 to 300 ms) with no retrigger.
   - Accept:
     - Linear response matches the diode-ladder transfer function within
       0.1 dB.
     - Self-oscillation is bounded.
     - Peak cutoff rises across four consecutive accents, and the sweep
       charge drains through a plain step.
     - Slide covers 95% of the interval in the Slide time, within 1%.
     - The ladder's model error and sustained saw aliasing baselines are
       in the golden file.
2. **`confu.mono`: three oscillators into a transistor ladder.** Landed
   on 2026-12-05 (SYSTEMS §5c). The MonoCeros listening pass is
   open. Measured: the ladder rings within 3.5 cents over three octaves;
   CPU is 1.49% of a core worst case; the reference phrase peaks at
   −7.1 dBFS (−20.9 LUFS). Two things changed from the spec below. The
   overdrive sits in a mixer stage (ADAA `tanh` at 2×), because the
   ladder's per-stage `tanh`s cancel far below cutoff. The transistor
   ladder is a new `TransistorLadder`, so `Ladder` and the synth are
   untouched. v2 (landed the same day) added the modulation section,
   a synced LFO, retrigger, velocity and bend; at defaults it renders v1
   bit-identically. Not built yet: an aliasing metric for the voice.
   - Each oscillator has shapes (triangle, triangle-saw, saw, square, wide
     and narrow pulse) and octave ranges. Oscillator 3 can drop to LFO rate
     and leave keyboard control.
   - The mixer adds noise and a feedback loop. Its summing stage is a
     soft-saturating ADAA stage, so high mixer levels drive the filter
     input. That overdrive is the instrument's signature.
   - `TransistorLadder` uses per-stage `tanh` at 2× oversampling and
     keyboard tracking of 0, ⅓ and ⅔. The base synth retains `Ladder`.
   - Filter and loudness contours: attack, decay and sustain, with a switch
     that makes decay double as release.
   - Glide is constant-time. Low-note priority by default, with last- and
     high-note priority from the voice core. Single trigger on legato.
   - Each oscillator drifts slowly from a seed.
   - Accept:
     - Mixer drive raises the 3rd harmonic monotonically.
     - Key-tracked self-oscillation is in tune within 5 cents over three
       octaves.
     - Priority and legato tests in `voice.rs`.
3. **`confu.poly`: six voices, one DCO each, a chorus.** Engine landed on
   2026-12-05 (SYSTEMS §5d), with voice modes, the arpeggiator,
   velocity and the bender from the faces brief. The PolyPragmon face is integrated. The owner's
   listening pass is open. Measured against the accept list below:
   - chord steps play;
   - the chorus rates and sweeps are tested against the circuit
     measurements;
   - the hiss sits about 87 dB down;
   - the mono sum loses at most 1.12 dB.

   Changed from the spec:
   - The chorus has no compander, because the circuit analysis found
     none.
   - The high-pass is global, after the voices, as in the circuit.
   - Each voice starts at a seeded phase, so octaves in a chord don't
     cancel.

   The spec:
   - Each voice mixes saw, pulse (manual, LFO or envelope PWM), a square
     sub one octave down and noise.
   - The shared high-pass has four positions, one of which is a low boost.
   - Each voice has a four-pole OTA low-pass whose saturation is softer
     than the ladder's.
   - One ADSR drives the filter and the amplifier, with an amplifier
     gate mode. The LFO is a triangle with a delay.
   - Voices are allocated round-robin.
   - The stereo bucket-brigade chorus is half the sound: two `bbd` lines
     whose LFOs run in antiphase, mode I slow, mode II faster, and I+II.
     It adds clock noise and a hiss floor.
   - Accept:
     - Chord-step playback.
     - Chorus depth in ms and rate in Hz measured against spec.
     - The hiss floor below −80 dBFS.
     - Mono compatibility (the L+R sum loses no more than 3 dB at
       1 kHz).
4. **`confu.piano`: a modelled grand.**
   - The first playable model loads from the GB-1 machine picker. The Tone
     and Pedal cards use the same presets, step locks and touch gestures as
     the synths. `examples/piano.json` exercises six-note chords and register
     changes through the normal event path.
   - The piano test measures fundamental error below one cent at C2, C4 and
     C6. It also checks fifth-partial stretch, brightness at three velocities,
     sustain release and block-size invariance. The raw stress render of
     fast six-note chords at maximum level and sustain peaked at −1.87 dBFS.
     The targets below describe the remaining acoustic calibration and
     acceptance work.
   - Each note has one to three strings as digital waveguides:
     - a fractional-delay read;
     - dispersion from a cascade of allpasses fitted to the inharmonicity
       coefficient B per key;
     - a per-note loss filter for the decay in each register.
   - Small unison detuning and passive bridge coupling produce beating
     and different decay rates for the coupled modes.
   - The hammer is a nonlinear felt spring (force ∝ compressionᵖ), so
     velocity changes the spectrum, not only the level.
   - The soundboard and body are a shared modal/FDN resonator. Undamped
     strings couple through it, which gives the sustain pedal its bloom.
   - Damper and key-off noise. The keyboard is spread across the stereo
     field.
   - The polyphony budget is set from the CPU test on a mid-range phone.
   - Accept:
     - For measurable partials up to n = 20, target a phase fit within one
       cent of f₁·n·√((1+Bn²)/(1+B)), where f₁ is the measured fundamental.
     - The spectral centroid rises monotonically with velocity.
     - T60 per register is within a published grand's range.
     - Two-stage decay is visible in the envelope.
     - No denormal tails.
     - The owner's listening pass across the keyboard.

For each release, keep the current document fixtures, native/WASM renders,
browser acceptance and source decisions together with the status table.
The legacy beat stays in CI as a low-level reference. The current demo covers
the product master path. Start with the owner's iPhone 11 and older Microsoft
Surface. Record OS, browser and output route with each result. The iPhone 11
is the baseline for portrait fit and touch, while the Surface checks tablet
layout and playback. Add physical iPad and Android runs before extending the
support claim. Use those measurements to set the support floor and callback
budget. A listening pass accompanies changes to sound.

### Browser playback fixtures

- [GB-1 demo](../examples/gb1-demo.confu-song.json) starts with kick, hat and
  bass, then adds the full kit and lead. It exercises a drum group insert,
  conditional fills, track-specific section patterns and two filter scenes.
  At 120 BPM the 60-bar arrangement takes two minutes. This is the
  engineering reference arrangement pending the R6 listening pass.
- [GB-1 stress](../examples/gb1-stress.confu-song.json) plays 12 tracks and
  uses active EQ, drive and echo chains, ratchets and frequent filter locks.
  It exercises a denser mix while keeping the same final output path.

Download a fixture, open Song, choose Import song, enable Song mode, and
press Play. Run the demo first. On the stress project, keep playing while
switching Seq, Mixer and FX, dragging a fader, changing a pedal and pressing
Keep. Record device, OS, browser, playing route, rough spots and the exact
gesture that triggered them. Repeat after returning from another app and
after a route change. CI renders pattern A for native/WASM parity. The
device run exercises the arrangement and real output.

In Song, Export WAV renders the full arrangement from its saved settings in
a worker, including a four-second tail. Download WAV saves the resulting
48 kHz stereo 24-bit file. This pass supports up to ten minutes including
the tail. Keep captures a recent performance from the running instrument.

To isolate the Rust display work on the stress patch, run the commands below
after a WASM build. In two local ARM64 Node runs, the 95th-percentile render
block that published a display frame took 2.08–2.58 ms with 13 EQ analyzers,
1.51 ms with one and 1.44–1.47 ms with none. The benchmark includes WASM DSP
and display work. Browser worklet packaging, route latency and physical audio
dropouts require separate measurements.

```sh
cargo run --locked --release -p confu-cli -- compile examples/gb1-stress.confu-song.json > target/gb1-stress.patch.json
node scripts/measure-wasm-display.mjs target/wasm32-unknown-unknown/release/confu_web.wasm target/gb1-stress.patch.json
```

In the local ARM64 Node harness, 1,024 small parameter records took 0.012 ms
at p95 to copy and apply. Indexing modules by slot and reusing carried cable
buffers lowered compact live replacement p95 from 0.13–0.14 ms to
0.11–0.12 ms on the stress graph and from about 0.41 ms to 0.31 ms on a
synthetic 256-slot graph. The browser worklet defers queued controls after
16 batches or 12 KiB in one engine block and reports the backlog in
telemetry. A single atomic batch can exceed that budget. A graph replacement waits for the host to receive the old-control credits
before it switches slot assignments.
