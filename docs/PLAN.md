# CONFUstudio Platform Plan

**Status table is at the bottom. This file is the single source of truth for
direction and progress.** If code and this file disagree, fix one of them in the
same change.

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

```
┌──────────────────────── main thread ────────────────────────┐
│ UI (Svelte 5 runes, TS) thin view: renders document +       │
│   │ dispatch(command)   telemetry; runtime state only       │
│ Document core (Rust → WASM, second module)                  │
│   │                     schema · migrations · commands with │
│   │                     exact inverses · undo/redo ·        │
│   │                     compile → EnginePatch · diff → ops  │
│ Persistence (TS)        IndexedDB, bytes from the core      │
│ Engine host (TS)        writes ops to the control ring,     │
│                         reads telemetry ring                │
└───────────│──────────────────────────────▲──────────────────┘
            │ SharedArrayBuffer SPSC rings │
┌───────────▼──────── audio thread ────────│──────────────────┐
│ AudioWorklet (thin JS)  copies ring bytes into WASM memory  │
│ Engine (Rust → WASM)    transport · graph · sequencer ·     │
│                         modules · voices · mixer · meters   │
└─────────────────────────────────────────────────────────────┘

Native builds of the same engine:  confu-cli (render, measure, descriptors)
                                   plugin (later, via nih-plug: CLAP/VST3)
```

Rules that follow from the diagram:

0. **Rust is the brain, the web is the skin** (owner decision, 2026-11-30).
   Everything that must be correct is Rust. See §2.5.

1. **One engine owns time and DSP.** No other code schedules audio. The UI shows
   transport position; it never determines it.
2. **The engine never reads the document.** The document compiles into an
   `EnginePatch`; changes cross the boundary as ops. Undo, persistence, and any
   future AI work on the document only.
3. **Descriptors are the source of truth.** Each module declares its params and
   ports in Rust. `confu-cli descriptors` exports them as JSON, and the TS schema,
   UI controls, MIDI learn, and automation targets are generated from that file.
4. **Runtime state is never persisted.** Transport state, playhead, meters and
   selection live outside the document. (The prototype saved `isPlaying` and
   booted into a phantom transport; an e2e test checks this; see M3.)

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

Two single-producer/single-consumer ring buffers in one `SharedArrayBuffer`
(the server already sends COOP/COEP; `crossOriginIsolated` is required):

- **Control (main → engine):** `SetParam{slot, param, value}`, `Note{slot, on,
  pitch, velocity, offset}`, `Transport{play|stop|seek|tempo}`,
  `AddModule{slot, type}`, `RemoveModule`, `Connect`, `Disconnect`,
  `SetPattern{slot, chunk}`, `SampleChunk{id, offset, frames}`.
- **Telemetry (engine → main):** playhead (sample, tick), meters per slot
  (peak, RMS), engine CPU load, xrun count.

Messages are fixed little-endian records with a `u16` type and `u16` length. The
worklet drains the control ring into a buffer inside WASM memory at the start of
each block; WASM memory itself is not shared, which avoids needing threaded
WASM. `postMessage` is used only for boot and bulk transfers that are not
time-critical.

The engine is built as a plain `cdylib` with `extern "C"` exports and **no
`wasm-bindgen`**: its glue needs `TextDecoder`, which the AudioWorklet scope does
not reliably provide. CI asserts that the WASM module has zero imports.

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
                        SAMPLER.md, GB1-REVIEW.md, KNOB-DESIGN.md, adr/, images/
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
  document state, sends commands, and never holds song logic. Runes only;
  no Svelte 4 syntax.
- **Styling:** plain CSS with design tokens as custom properties (names from
  the owner's Claude Design token sheet) plus Svelte scoped styles. No
  Tailwind, no UI kit. Fonts self-hosted via Fontsource (OFL).
- **Rendering:** controls are DOM elements (focus, keyboard, screen
  readers); meters, waveforms and the playhead are drawn on Canvas 2D in one
  `requestAnimationFrame` loop.
- **Input:** one input map (data) turns keyboard and pointer events into
  commands. Pointer events only, acting on `pointerdown`. The keyboard
  overlay is rendered from the same map.
- **Runtime state** (playing, playhead, meters, selection) lives in Svelte
  state, never in the document.
- **Later:** a Tauri 2 desktop shell around the same UI; the nih-plug plugin.
- **Rejected:** Rust UI frameworks (Leptos, Dioxus): slow iteration, weaker
  AI output, no rendering gain. React: heavy. Canvas-only UI: inaccessible.
- **Current app:** GB-1 uses Svelte 5 and the `confu-doc` bridge.
  Rust migrates older saves when the library opens them.

- **Blocks backend API.** `app/src/document.ts` loads `confu_doc_web.wasm`.
  `DocumentCore.open()` migrates a saved song and returns its engine update.
  `preview()` and `apply()` use the same Rust command validation. Read the
  canonical v5 document with `snapshot()` and routing-specific control values
  with `parameters()`. The IndexedDB library in `app/src/store.ts` passes
  stored payloads to the document reader for validation and can save v5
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
  | **Marsattack** | `confu.echo` | Tape mode: three heads at 1×/2×/3×, saturation that holds self-oscillation, bandwidth falling with Time, one Wear knob. BBD mode: clocked buckets with modal Butterworth filters (Holters–Parker). |
  | **FireFighter** | `confu.limiter` | The master limiter. It has art but no pedal yet. |

  The synth gained glide (constant time, 0–1 s). The pedals have printed
  faces (`app/src/gb1/design/pedals/`).
- **Instruments, engines (2026-12-05).** Song v13 chord steps. `confu.acid`
  (diode ladder, accent sweep, slide), `confu.mono` v2 (three oscillators,
  transistor ladder, modulation section, velocity, bend) and `confu.poly`
  (six voices, OTA cascade, bucket-brigade chorus, voice modes, arpeggiator).
  Details and measurements under [Instruments](#instruments-from-2026-12-05);
  signal flow in SYSTEMS §5b–5d.
- **Design track (owner-led).** These are integrated on Rust data:
  - the GB-1 v5 export (tokens, type, parts, both themes);
  - the one-box rack;
  - the touchscreen hand-off (transport column, touchpads, sound graphics
    from the modules' own DSP);
  - the Band screensaver;
  - the knob-cap library;
  - the pedal faces.

  The interaction rules are in memory notes and the code, and the owner
  leads each next pass.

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

1. **Browser audio and touch reliability, now (§9 rows 2–3, review 21–23).**
   - Implementation steps and device acceptance are in the
     [browser audio release plan](BROWSER-AUDIO.md).
   - The worker prepares graph data and execution order off the render thread.
     Verify live commit and reclamation costs on the device gate. Preserve
     stable-ID carry, transport and release ordering.
   - Bound control backlogs and coalesce replaceable updates within a graph
     revision. Recover from rejected batches while playback continues.
   - Keep analyzers scoped to the visible chain, amortize their analysis and
     recycle telemetry buffers. Report queue depth, rejected batches and
     engine event loss locally. Use external device recordings to count
     signal gaps. The ARM64 Node p95 is 2.08–2.58 ms for a whole
     instrumented block against 1.44–1.47 ms without analyzers.
   - Gate releases on repeatable phone and tablet playback plus interruption
     recovery. The [capture procedure](BROWSER-AUDIO.md#physical-capture-procedure)
     provides an instrumented worklet and a WAV gap detector. Record WASM
     transfer sizes and control-queue limits.
2. **Close R4 (§9 row 6).**
   - **Live record:** clock-mapped note and chord recording from the pads,
     a one-bar count-in and a metronome (runtime only).
   - **Module readouts:** a small state record per module on the ~30 Hz
     telemetry frame, from preallocated buffers. It carries the loudest
     voice's envelope stage, the kick's pitch sweep, the delay taps and
     the limiter's gain reduction.
   - **Input layer and MIDI learn.** `app/src/actions.ts` already holds
     the action map and the Web MIDI adapter. What's left:
     - Route GB-1's gestures through the map and generate the keyboard
       overlay from it.
     - Learn: arm, touch a control, move the hardware control.
     - Pickup for absolute CCs; relative encoders and 14-bit pairs.
     - Store maps per device in IndexedDB, never in the song.
     - Supported in Chrome, Edge and Firefox (not Safari or iOS).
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
   - **Saturator** (`confu.saturator`, next up):
     - Tape: hysteresis after Chowdhury (DAFx 2019), at 4×.
     - Tube: an asymmetric triode curve with bias shift.
     - Transformer: low-frequency-weighted drive.
     - Each with auto-gain and a tone tilt.
   - **Distortion:** the fuzz, then a tone stack modelled from component
     values (Yeh).
   - **Echo:** Return A on the Marsattack engine, so there is one delay
     engine (migration approved; the echo first needs a `dry` param so a
     return is wet-only, then the v14 song migration). Then a BBD compander
     and its hiss.
   - **EQ:** dynamic EQ per band. **Ducker:** an audio key.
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
4. **R5, the sampler (§9 rows 8–9).** Scheme, critique and phases S1–S7:
   `docs/SAMPLER.md`. Sample bank is song v15.
   - **Playback:** Hermite by default, plus a polyphase windowed-sinc HQ
     mode whose cutoff follows the pitch ratio. Start, end and a crossfaded
     loop, reverse, a modulatable start. Envelope, filter, velocity and
     choke groups. Accept: an interpolation aliasing metric in the golden
     file, and bit-exact playback at ratio 1.
   - **Assets:** content-hashed (SHA-256 via WebCrypto) in IndexedDB or
     OPFS. They stream to the worklet in chunks, into pools allocated at
     load time.
   - **Resampling:** record the master or any track or bus tap into a pad
     through the engine capture path. Keep reuses frame-stamped master history.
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
   - **Ensemble:** three LFO phases over the chorus lines (the two-line
     chorus is in `confu-dsp/src/chorus.rs`).
   - **Timeline lanes:**
     - Any `(block, param)`, with clip lanes per pattern and song lanes
       with curved segments.
     - Recorded from knobs (latch, touch, write), thinned with
       Ramer–Douglas–Peucker.
     - The song lane wins while it has points.
   - **MIDI:**
     - Input timestamps mapped to output frames via the output-clock
       telemetry.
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
| R5 Sampler | planned | Scheme in `docs/SAMPLER.md`; next: S1 (pool, `confu.sampler` v1, assets) |
| R6 Sound and character | in progress | Seven pedals, glide, fader law and tapers, trails, FireFighter, voice allocator with round-robin, BBD chorus; next (after the instruments): saturator, fuzz, echo return, shared voice core |
| Instruments | in progress | Song v13 chords; AcidLove, MonoCeros and PolyPragmon use scrollable direction C faces in the left instrument rack. The AcidLove envelope preview and slide hint are available. `confu.piano` has a first playable model and touch controls. Open: piano calibration, listening passes and physical-device profiling |

## 9. Implementation sequence

Rows 2 and 3 are the next release gate. After the gate, validate existing
instruments by ear and close R4. Editable song and WAV export are available.
A shareable permalink, face-art preview and open-a-copy flow are unshipped.
Define versioning, import limits and consent before publishing a share flow.
Keep first-session demo and touch activation in R4. Keep stems, swing, MIDI
input and loudness targets scoped to producer workflows. Delay adding modules
until the mobile gate is proven. [Acoustic calibration](INSTRUMENT-ACOUSTICS.md)

The [GB-1 review](GB1-REVIEW.md) records the findings and source references.
Its item numbers trace the work below. Changes touching several items can
land independently if their player-facing behavior is complete and verified.

| Order | Work on main | Evidence to advance | Review items |
| --- | --- | --- | --- |
| 1 | Repair FireFighter's saturated detector queue. Cover the portrait Master entry and the FX drawer selector. Measure on a current document routed through the final limiter. | Failing deque fixture passes after the fix. Independent offline peak check and browser acceptance pass. | 20, 30, 31, 54 |
| 2 | Establish demo and stress project fixtures. Measure cold start, edit-to-paint and worklet rendering on browser and physical routes. Fix variable quantum output, audio interruption and held-note recovery. | Report device, browser, route, sample rate, render timing and observed output gaps for representative playback and live edits. | 1, 7, 13–19, 25 |
| 3 | Bound control, graph, telemetry and capture work. Keep graph order and releases intact and expose overload counters. Keep reads in bounded chunks and writes sample-position bar cues. Profile main-thread snapshots and expensive paints on the same fixtures. | The supported stress project plays through graph edits, capture and pointer or MIDI bursts. Tests exercise full queues, large transactions and canceled work. | 21–24, 26–29 |
| 4 | Add song-only export/import and worker-rendered stereo WAV. Track dirty revisions immediately, recover interrupted saves, handle two-tab conflicts and validate round-trips. | Reopen exported and migrated projects, verify the arrangement plus tails in WAV, and preserve the last committed edit across reload. | 10, 12, 39–41, 46 |
| 5 | **Song v13 and the instrument family.** Chord steps, gate-overlap slide, AcidLove, MonoCeros, PolyPragmon and the modelled piano have landed with [faces](INSTRUMENT-FACES.md). Keep [instrument calibration](INSTRUMENT-ACOUSTICS.md) scoped to the current voices until the browser audio gate passes. | Each instrument passes the module quality suite, has golden metrics for its signature behaviour, a CPU figure on the stress fixture, a level-matched A/B render and the owner's listening pass. | 9, 36, 38 |
| 6 | Close R4. Improve first session, phone and tablet controls, arrangement and routing feedback. Finish action-map integration, MIDI learn, clock-mapped live record with a one-bar count-in and a metronome (runtime only), module readouts and the automation precedence rules. | Build a two-minute track by touch and keyboard. Validate focus, drag alternatives, note and chord recording and MIDI on supported devices. | 2–11, 50–51 |
| 7 | Finish R6. Validate mix gain, dry/wet alignment and transitions. Ship the demo and factory sounds. Build the saturator, fuzz, wet-only Return A conversion (song v14), voice features, audio-key ducking and dynamic EQ as separate audible increments. | Each sound change has a level-matched audition, DSP and latency checks, native/WASM parity and a measured cost on the current stress fixture. | 30–38, 41 |
| 8 | Ship R5 S1–S3 in order (sample bank: song v15). Add Sample as a track source, canonical PCM storage and bounded loading, then shaping and engine tap capture. Deliver asset-bearing project interchange with S1. | Import, sequence, save, reopen and move a sample project. Verify unity playback, asset lifetimes, memory pressure and captured timing before shipping resampling. | 42–48 |
| 9 | Continue with chops, tempo playback and the HQ interpolation path. Complete mixer and effect automation, stems, MIDI interchange and MIDI out when their preceding workflow gates pass. | Test slice placement, long-run sync, stem alignment, automation seek and MIDI loopback. | 12, 47–52 |
| 10 | Extend the instrument family and assess S7 and R7+ from actual use. Consider a native host if the browser misses defined device or routing requirements. | Each feature adds an audible capability or closes an observed workflow gap and fits the device budget. | 19, 38, 49, 52, 56 |

### Review ledger (2026-12-05)

Each review item checked against `main` at `8530a9b` and this change. *Done*
means code plus a test; *partial* names what is still missing.

| State | Items |
| --- | --- |
| Done | 20 limiter queue (`4fbc20b`) · 24 bounded Keep readout with bar cues · 25 full-quantum rendering (`b527390`) · 26 releases survive full engine queues and losses are counted and shown (this change) · 17 content-hashed WASM, so a cached engine never meets a newer protocol (this change) · 54 both portrait Master entries (`1bf85b2`) · 41 one migration per version: v13 steps, v14 Return A, v15 sample bank (this change) |
| Partial | 1 demo and stress fixtures exist, listening pass open · 8 audition releases follow graph edits; record timing, count-in and metronome open · 12 24-bit arrangement WAV with progress and cancel; stems, 32-bit float and the share sheet open · 16 interruption resumed from a gesture and failed processors rebuilt in the same context; physical verification open · 21 worker-prepared graph and routing order; live slot construction, reclamation and device gate open · 22 per-block budget, preview coalescing, credits, graph barriers, bounded backlog and canonical resync; physical verification open · 23 visible-chain analyzers, staggered FFTs and recyclable telemetry; physical verification open · 30 independent peak check; second loudness implementation open · 39 1.5 s autosave deadline · 40 recovery copy on tab conflicts · 46 song-only export/import · 55 schema header fixed; SAMPLER capture wording open |
| Open, software | 2–7, 9–11 (R4 close, row 6) · 18, 27–29 profiling · 31–38 sound work (row 7) · 42–49 R5 (rows 8–9) · 50–53 automation, MIDI, regression fixtures |
| Owner | 13–15, 19 physical device runs: the owner tests on their iPhone 11 and Surface and reports device, browser, route and the gesture that stuttered · every listening pass |

Where the review was wrong or now stale: item 41's collision was already
resolved in `SAMPLER.md` and is now renumbered with the step format. Item 9
assumed the single-note step was fine to keep. The owner chose chords. Item
14's p99.9 budget cannot be measured inside an AudioWorklet in every browser
(no high-resolution clock there), so the Node harness is the render-work
proxy and device output capture is the dropout evidence.

The Rust follow-up reduced graph-load allocations and event scratch storage,
preserved note-retrigger timing across host blocks, and added a release
fallback for a queue saturated entirely with note-offs. The
[browser audio measurements](BROWSER-AUDIO.md) record the spectrum, graph
swap and bypass results. The release gate remains physical-device capture.
The host now bounds queued edits and direct controls. It reloads the
latest document after overload and rebuilds failed processors inside the
existing context. Chromium desktop and phone emulation exercise a real
render exception while playing and paused. Physical capture still has to
measure the effect of recovery and stress edits on audible output. Keep
saved mix timing through the bypass experiments.

### Engineering before detailed UI/UX tuning

- Keep graph startup controls in the load transaction for new sequencers.
  Live edits that carry a lane preserve its queued pattern and timed mute.
  Verify newly added lanes, overload resync and processor recovery against
  the production bundle.
- Storage recovery, scene performance scope, export and Keep bar cues are
  covered by the [browser audio release plan](BROWSER-AUDIO.md). The
  document view, autosave and export share the parsed Rust snapshot for
  each revision.
- The [browser interaction profile](BROWSER-AUDIO.md#browser-interaction-profile)
  covers cold startup, pad edits, tempo sweeps and the effects and mixer
  paths during playback. Reuse it for the first mixer paint and for
  physical-device measurements.
- Hardware acceptance remains open. Run the wired demo and stress
  captures, test interruption and route recovery, and audition the
  oversampled bypass renders. Use the recordings and build details to
  identify any remaining issues with live graph commits and cleanup.
- The detailed UI/UX pass follows the engineering review. Start from the
  integrated rack on phone and tablet, using the R4 touch, keyboard and
  arrangement tasks above to check complete workflows.

### Instruments (from 2026-12-05)

The owner asked for four instruments built to producer standards. They are
original takes on well-known circuit families. The reference hardware is
named only in `.research/`. The owner names the instruments and designs
their faces later. Until then the module IDs are `confu.acid`, `confu.mono`,
`confu.poly` and `confu.piano`. Each ships alone, with the module quality
suite at 44.1/48/96 kHz, golden metrics, a CPU figure and an A/B render. The
DSP lives in `confu-dsp` so later instruments reuse it.

**Faces, and the order from here (owner, 2026-12-05).** Each synthesizer
gets its own playable face: an original panel that keeps a classic circuit
family's working method (signal flow left to right, every important stage
on a control) without copying any product's look. The working prompt is
[`INSTRUMENT-FACES.md`](INSTRUMENT-FACES.md). It reuses the pedal machinery
(printed SVG face, live controls placed by a layout table), and its
sections are the descriptor pages. The order:
1. Phase 1 of the brief: two visual directions as mockups. The owner
   picks one (identity decision).
2. The shared face system, proved on the acid face, then the mono face.
3. Mono v2 engine controls before its face (landed, descriptor v2): modulation sources A/B
   (Osc 3 or filter contour; noise, LFO or sample-and-hold), a synced LFO,
   legato/retrigger, velocity to cutoff, contour and loudness, and bend
   range. Defaults reproduce v1 bit-identically.
4. The poly engine (landed: voice modes, a tempo-locked arpeggiator that
   plays chord steps as figures, velocity and bender), then its face.
   Delay and reverb stay pedals.
5. The modelled piano.

**Song v13 before the poly.** Landed on 2026-12-05. A step gains `chord`:
up to five extra notes in semitones from `note`, ascending, distinct,
non-zero and within ±24 (below the note allows drop and bass voicings), so
the poly and the piano can play six-note chords from one step. Migration:
no chord. `confu.seq` is descriptor v6. A step without a chord compiles to
the same 15 values as before, so every frozen fixture kept its bytes. The
step screen offers 17 qualities from a native select, and a chord it doesn't
list (from an import) shows as Custom and is kept. Chord recording from the
pads belongs to live record (row 6). The acid voice needed no format
change.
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
   on 2026-12-05 (SYSTEMS §5c). The owner's listening pass and a name are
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
   - The ladder gets per-stage `tanh` (an upgrade of `filter::Ladder`, kept
     bit-compatible for the synth by a mode flag), 2× oversampled, with
     keyboard tracking of 0, ⅓ and ⅔.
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
   velocity and the bender from the faces brief. Its face and the owner's
   listening pass are open. Measured against the accept list below:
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
