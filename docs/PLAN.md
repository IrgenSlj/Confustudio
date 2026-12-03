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
  confu-engine/         graph, transport, event routing, arena, protocol decode
  confu-modules/        one file per module
  confu-render/         offline render, WAV I/O, measurements, quality suite
  confu-json/           strict JSON reader/writer, no_std, shared
  confu-doc/            document core: schema, migrations, commands, undo, compile, diff
targets/
  confu-cli/            render (patches and songs) · song · measure · descriptors
  confu-web/            cdylib → WASM for the AudioWorklet
app/                    Vite + TS (Svelte 5 at design handoff): host, UI
products/               product manifests                               (R7+)
tests/golden/           reference renders shared by native and WASM
tests/doc/              song/patch fixtures shared by Rust and the app
docs/                   PLAN.md (this file), adr/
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

## 4. Milestones

Each milestone ends with an artifact you can hear or run, and its acceptance
criteria are commands. A milestone is done when those commands pass in CI and the
demo exists — not when a review document is written.

### M0 — Workspace and toolchain

Build the skeleton end to end, with one oscillator through every layer, to prove
the constraints before investing in them.

- Cargo workspace, pinned toolchain, `fmt` + `clippy -D warnings`.
- `confu-dsp`: one-pole smoother, PolyBLEP saw.
- `confu-sdk`: `Module`, descriptors, contexts (first cut).
- `confu-modules`: `confu.osc` (frequency, gain).
- `confu-engine`: fixed single-chain engine (the real graph is M2).
- `confu-render`: float WAV writer, peak/DC/finite measurement, allocation counter.
- `confu-cli render`: writes a WAV.
- `confu-web`: builds to `wasm32-unknown-unknown` with zero imports.
- CI: fmt, clippy, test, WASM build, zero-import assertion.

**Accept:** `cargo test --workspace` · `cargo run -p confu-cli -- render --out
/tmp/tone.wav` produces an audible saw · `cargo build -p confu-web --target
wasm32-unknown-unknown --release` · CI green.

### M1 — DSP foundations

- Oscillators: saw, pulse (variable width), triangle, sine with table-based
  BLEP/BLAMP residuals (Kaiser-windowed sinc, ±16 samples, generated by
  `build.rs`); 16-sample latency for every waveform. Hard sync later.
- Filters: TPT/ZDF state-variable filter (LP/BP/HP/notch) and a ladder filter;
  stable under fast modulation and self-oscillation.
- Envelopes: ADSR with exponential segments and retrigger without clicks; AR.
- Smoothing: one-pole and linear ramp; per-param choice from the descriptor.
- Oversampling: 2×/4× polyphase half-band, used by nonlinear stages.
- Saturation: tanh and asymmetric soft clip, oversampled.
- Noise: white and pink, seeded.
- Measurement in `confu-render`: aliasing as total energy minus the energy at
  the harmonic bins (Goertzel at each harmonic of a known fundamental), THD,
  frequency response by impulse, LUFS (port the prototype's loudness kernel).

**Accept:** property tests for every block (bounded, finite, stable) · frequency
response tests for each filter mode · aliasing baseline recorded in
`tests/golden/metrics.json` · `confu-cli measure` prints the module report.

**Delivered:** audible-band (< 16 kHz) aliasing ≤ −107 dB for every waveform up
to 8 kHz; SVF and ladder match analog theory within 0.01 / 0.02 dB; half-band
flat to 0.0013 dB, ≥ 76 dB stopband; 4× saturation −69 dB vs −18 dB naive;
LUFS passes EBU Tech 3341 cases 1, 2, 3, 5. Listening examples:
`cargo run -p confu-render --release --example m1_demo`. The remaining §3
checks (smoothing clicks, denormal timing, CPU budgets) move to M2, where the
engine gives them a realistic harness.

### M2 — Engine core

- Slot graph with topological ordering, cycle detection, one-block cycle delay.
- Event queue with block splitting at sample offsets.
- Transport (960 PPQ, tempo, play/stop/seek) and a step-sequencer module
  (64 steps, per-step note/velocity/probability/microtiming, swing, seeded RNG).
- Fixed arena allocator; structural ops apply between blocks within a time budget.
- Protocol decoder for the control ring; telemetry encoder.
- Mixer module: per-channel gain/pan/mute/solo, sends to two returns, master
  with a true-peak-safe limiter.
- `confu-cli render <patch.json>`: renders a patch file. Patch JSON is the
  `EnginePatch` format the document core will emit (R2).

**Accept:** event timing test (note at offset N starts at sample N, every N) ·
determinism test across seeds · golden render of `examples/beat.json` is
bit-identical native and WASM (WASM run under Node) · allocation counter is zero
across a full song render.

**Delivered:** graph with Kahn ordering and one-block cycles; host notes,
event cables and sample-accurate splitting (`confu_sdk::segments`); anchored
transport (`Transport::tick_at` / `frame_of`), so a song renders
bit-identically at any engine or host block size; `confu.seq` (64 steps,
probability as a pure hash of seed × loop × step, swing, micro-timing);
`confu.mixer` (8 ch, constant-power pan, smoothed mute/solo, 2 sends);
`confu.master` (returns, 4× true-peak lookahead limiter: −1.00 dBTP under +12
dB drive); binary control protocol (`confu_engine::protocol`); `confu render
examples/beat.json`. Pulled forward as first versions so there is
something to play: `confu.synth` (8 voices, 2 osc → ladder, filter env),
`confu.drums` (kick/snare/hats/clap), `confu.delay`, `confu.reverb` (8-line
FDN). Zero allocations across a 16 s song with control traffic; 8 s of the
song bit-identical native vs WASM in CI. **Moved:** the fixed-arena allocator
goes to M3 with the worklet (until then the host re-creates memory views
after a patch load); §3 smoothing-click, denormal and CPU-budget checks go to
R1.

### M3 — Web host: first sound in the browser

- `app/` scaffold: Vite, TypeScript strict, Vitest, Playwright, ESLint, Prettier.
- Worklet loader: fetch WASM bytes on the main thread, pass them in
  `processorOptions`, instantiate inside the worklet.
- SPSC ring buffer in TS (Atomics, tested against the Rust decoder with shared
  fixtures).
- Engine host API: `play()`, `stop()`, `setParam()`, `applyOps()`, telemetry
  subscription.
- A deliberately plain test page: play/stop, tempo, one knob per param of the
  demo patch, a meter.
- Static server: Vite preview for development; production serving with
  COOP/COEP/CORP and a strict CSP (port the header policy from the prototype's
  `server.mjs`, not the server itself).

**Accept:** Playwright: worklet boots, output non-silent (analyser), meter moves,
param change audible in the analyser, no console errors · measured control →
audio latency recorded.

**Delivered (prototype):** `app/` (Vite, strict TypeScript, Vitest,
Playwright on the installed Chrome). The worklet instantiates the engine from
a `WebAssembly.Module` compiled on the main thread; control records travel
by `postMessage` and are applied between blocks (the record format is
final; moving the transport to a `SharedArrayBuffer` ring is a drop-in
change, done when latency demands it). The page compiles a song model
(drum grid, two melodic grids, descriptor-generated controls, mixer and FX)
to an `EnginePatch`; edits stream as `WriteData`/`SetParam` records; the song
persists in `localStorage`, play state never does. Measured: 48 kHz, 5.3 ms
output latency plus at most one 2.7 ms block for control. Playwright checks
boot, sound at the master, playhead movement, an audible param change, no
console errors, and that edits persist while play state does not. Not yet:
ESLint/Prettier, production COOP/COEP headers (not needed until the SAB ring),
the fixed-arena allocator (memory views are re-created per block instead).

### Releases (from 2026-11-30)

M0–M3 built the platform bottom-up. From here every step is a release of the
groovebox: a live URL, a demo song, and a one-line statement of what you can
now hear or do. The former M4–M8 content is kept, reordered by need (ADR 0003).

### R1 — Live and on phones

The riskiest unknowns for a groovebox are mobile audio and CPU, and nobody can
try the app outside one Mac.

- Deploy `app/` to GitHub Pages on every merge to `main`.
- Safari (macOS, iOS) and Firefox: boot, unlock audio on first tap, survive
  the iOS mute switch and backgrounding, resume after interruption.
- Responsive layout down to a 375 px phone; touch targets ≥ 32 px.
- CPU budget per module (moved from M2): render cost in a benchmark, recorded
  in `tests/golden/metrics.json` and ratcheted. Measured on this machine; the
  phone is checked by ear on the physical device.
- The quality checks moved from M1/M2: smoothing clicks on param jumps, and
  no denormal slowdown on silence.

**Accept:** CI deploys the Pages site · Playwright passes in Chromium, Firefox
and WebKit · the demo plays on the owner's iPhone · CPU table in the golden
file, ratcheted · click and denormal tests green.

### R2 — A sequencer you can feel

The sequencer is the instrument. Rust engine work first, then the minimal UI
to play it (in the current look until the owner's design arrives).

- Per-step sound changes (locks): any param of the receiving module, set for
  a trig and held until the next one. Engine-level and sample-accurate: the
  engine splits a module's block at lock offsets, so every module gets them
  without code of its own.
- Trig conditions (every A of B loops, first, not first, fill, not fill),
  chance, ratchets (2–8 hits per step), micro-timing.
- 16 patterns per sequencer; switching is queued to the end of the loop.
  Chaining and song mode: rows of patterns with repeats.
- Document core in Rust (`confu-doc`, §2.5): song document with version and
  migrations; commands with exact inverses; undo/redo; compile and diff.
  Several songs in IndexedDB; visible autosave. Runtime state never
  persisted.

**Accept:** a lock lands on its exact sample at any block size · conditions
and ratchets are deterministic per seed · a 2-minute track can be built ·
undo/redo exact (property tests) · reload restores the song without playing.

**Delivered so far:** engine locks (`EventKind::Lock/Unlock`, applied by the
engine with block splitting, sample-exact at any block size); `confu.seq` v2
(16 patterns, conditions, chance, ratchets, micro-timing, locks, fill,
patterns queued to the loop end, block-size invariant); app: pattern bar,
copy/paste/clear, hold-to-fill (F), step editor (long-press / right-click),
song v2 with migration from v1. Then: song mode in the engine (an
arrangement in bars, a pure function of the playhead, so tracks stay in
sync and seeking lands right); songs in IndexedDB with visible autosave;
undo/redo. GB-1 uses Rust for history, diff and migrations.

**`confu-doc` (Rust), part 1:** the crate, `no_std` + `alloc`: song v3
schema with path-naming validation, v1/v2 migrations, the factory song,
commands as assignments (inverse captured at apply time; atomic batches),
command-pair undo with same-target coalescing, `compile`, and
`EngineState`/`diff`. Seeded property tests: exact undo/redo over random
edit sequences, JSON round-trip, every reachable song loads in the engine,
and a diffed engine renders bit-identically to a fresh one. The frozen
fixtures in `tests/doc/` pin the Rust reader and compiler to the original
outputs. `confu render` plays songs saved by the app; `confu song` prints the
factory song. The JSON reader moved to its own crate (`confu-json`) so the
document core does not depend on the engine. R4 delivered the main-thread
WASM bridge and moved the default GB-1 editor onto the Rust core.

### R3 — Performance

Playing it live, as a gesture.

- Mutes and solos per track, quantized or immediate.
- Hold-to-punch effects on the master: repeat/stutter, filter sweep,
  tape-stop, crush. Released, the sound returns exactly.
- Scenes: snapshots of params; morph between two with one control.
- Fill as a held performance key (drives fill conditions).

**Accept:** every gesture is sample-accurate and click-free (quality tests),
and a demo performance is recorded as a render.

**Delivered so far:** `confu.punch` (slot 14, after the master, so returns
are included): hold-to-repeat (grid-aligned slice, first pass is the live
signal, crossfaded wraps), tape stop (speed and level fall together to
silence), crush, and a one-knob LP/HP filter that glides. At rest it is a
bit-exact passthrough; tests prove every effect returns bit-exactly after
release, presses and releases don't click, and a tape stop on the factory
song silences the whole mix. GB-1 exposes Punch FX in the pedalboard and
uses G and H for held master repeat and tape stop. Filter and crush are
runtime gestures.
Quantized gestures: `Engine::schedule` / protocol `SetParamAt` set a param
on the exact sample the playhead reaches a tick (tested at any block
size); `confu.seq` v4 has `mute` (trigs silent, sounding notes end on
time). GB-1 track mutes and solos land on the next bar (Shift: now) and show
a queued notice. They are runtime controls.
Scenes: song v4 holds 8 scenes (sparse param values for the fixed
modules, `SetScene` command, v3 → v4 migration); `confu_doc::morph`
interpolates two scenes along each param's curve (a cutoff sweeps in
pitch), pinned to the app's TS mirror by `tests/doc/rich-morph.json`. App:
Save A/B capture the current sound, a crossfader morphs; which scenes are
loaded and the fader position are runtime only.

The scripted factory-song performance uses the same engine scheduler as
live gestures. Repeat, filter, crush, and tape stop each have a scheduled
press and release. A test compares the rendered audio against the dry
factory groove before, during, and after each hold.

```sh
cargo run -p confu-cli --release -- render --performance-demo --out target/performance.wav
```

### R4 — Blocks: the interface engine (ADR 0004)

Rust first, so the design lands on finished engineering. Every step keeps
the current app playable.

1. **Descriptor metadata** (`confu-sdk`, bump versions): block family,
   notch kinds per port, the 4–8 big controls in order, param groups
   (pages), and display labels for stepped params (move `CHOICES` out of
   `params.ts`). Exported by `confu descriptors`.
2. **Song v5: chains.** Each sequencer lane addresses a voice by stable ID.
   A voice owns an instrument and ordered inserts. Multiple lanes can play
   one voice, as the drum kit does. The master has inserts after its shared
   sends and limiter. Rust validates `InsertBlock`, `RemoveBlock`, `MoveBlock`
   and `ReplaceInstrument`, plus lane edits, and records exact inverses.
   Compilation assigns slots and wires mono and stereo from the chains.
   Migration preserves the v4 routing, patches, and sound.
3. **The `confu-doc` WASM bridge** (R2's part 2): a second module on the
   main thread, plain `extern "C"`, JSON commands in; song state, undo
   state, graph replacements, and binary engine records out. The Svelte
   view uses it for all song edits.
4. **Live block signals:** per-slot RMS and a small scope or spectrum from
   the worklet, at display rate, for blocks that pulse with their sound.
5. **Input layer:** actions as data; keyboard, pointer, Web MIDI with learn
   (Chrome, Edge, Firefox; not Safari or iOS); the overlay generated from
   the map.
6. **At design handover:** the Svelte 5 port in the Blocks language,
   tokens from the token sheet, accessibility (keyboard, axe).

**Delivered:** every `ModuleDescriptor` carries a `Block`
(family, top and bottom notch, up to 8 big controls in order, pages that
list each param exactly once) and every stepped param its display
`labels`; `confu_sdk::fits(upper, lower)` is the one notch rule, mirrored
by `fits` in `params.ts`. Registry tests prove notches agree with the
ports, controls and pages name real params, and a seq → synth → delay →
reverb → mixer → master → punch tower fits while misfits are refused.
`confu descriptors` exports those definitions for the view. Song v5, its
editable chains, the document WASM bridge, and worklet telemetry power the
GB-1 Seq, Sound, and Mix pages. The shared action map and Web MIDI adapter
are implemented. GB-1 still needs to route its gestures through the shared
map and expose MIDI learn. Graph edits (inserts, tracks, machines, undo of
either) apply live while playing: surviving blocks keep their state and the
transport runs on; tests prove the result matches a fresh load bit for bit.
Browser output timestamps align the playhead,
meters, and grille. The grille responds to sequencer note-ons.

**Accept:** a beat can be built and rearranged by stacking blocks on a
phone and with the keyboard; an invalid drop is refused by Rust and shown
as "won't fit"; v4 songs render bit-identically after migration; undo is
exact for every block edit (property tests); MIDI learn maps any action.

### R5 — Sampler and resampling

- `confu.sampler`: 4-point cubic interpolation (windowed sinc option),
  start/end/loop, pitch, envelope, filter, velocity, choke groups.
- Resampling from day one: record the master or any track into a pad.
- Assets by content hash in IndexedDB/OPFS, streamed to the engine in chunks.
- Factory kit: our own sounds, designed in the engine and resampled, plus
  CC0 recordings (each source confirmed with the owner). No recordings of
  other manufacturers' instruments.

**Accept:** a recorded pad plays back bit-exact · interpolation aliasing
metric in the golden file · allocation-free playback.

### R6 — Sound and character

- A colour stage (tape and saturation) as a deliberate feature; synth v2
  (sub, noise, LFO, second envelope, declick); our own acid mono voice;
  glue compressor, EQ.
- Demo song and factory sounds that say who we are in seconds.

**Accept:** quality suite and CPU budgets green · browser and CLI renders
identical · approved by ear.

### Placeholders: owner's engineering list (2026-12-02)

These are planned but not scheduled. Each one gets its own session or more,
with research and listening tests, and none ships half-done.

- **MIDI in, out and thru, and MIDI tracks.** Web MIDI in the browser and
  `midir` on native. Incoming notes and CC become engine events with their
  sample offsets. A MIDI track sequences an external device: it has a strip
  in the mixer with channel, program, CC lanes and latency compensation in
  place of the audio controls. Clock out and in: 24 PPQN, derived from the
  anchored transport. Thru is per port.
- **Real LFOs.** Free-running LFOs that live in a module, the way a synth's
  do, separate from the song LFOs in `modulation.rs`. Tempo sync and free
  Hz, sample-and-hold, smooth random, fade-in, polarity, key-synced phase
  per voice, and LFO → LFO depth. They are evaluated per sample where the
  destination needs it (pitch, PWM).
- **Character pedals.** Each pedal has its own voice and passes the quality
  suite: aliasing, CPU, bit-exact bypass at rest.
  - Echo: tape or BBD, with wow, flutter and a filtered feedback loop.
  - Distortion: oversampled, with tone stacks.
  - Detailed EQ: 6–8 band parametric, with RBJ and analog-matched
    curves and a spectrum overlay.
  - Compressor: VCA or opto, with external **side-chain** input
    (needs a second audio notch on a pedal).
  - Amp and cab: preamp, power amp and a short IR.
  - Saturator: tape, tube and transformer curves.
  - Chorus and ensemble.
- **Lane automation for most params, on a timeline.** This extends song
  v9's track lanes, in the style of desktop studio software, with curved segments over
  the arrangement. Lanes reach effect, mixer (volume, pan, sends) and
  master params. They can be recorded from knob moves, and clip and song
  lanes are kept apart. The engine layer is already param-generic, so most
  of the work is document targets and the timeline view.
- **Synth family.**
  - A monosynth: legato, glide, last- or low-note priority.
  - A polysynth: voice allocation and unison.
  - A bass synth: our own acid-style voice, see R6.
  - A **drum synth generator**: a synthesised kick, snare, hat and
    percussion voice with a "generate" control that rolls new kits
    reproducibly from a seed.
- **The sampler, in full.** R5 above, plus slicing, chop to pads, warp and
  time-stretch, reverse, sample-start modulation and multi-sample zones.

### Engineering plan (2026-12-02)

The order of work from here, with the engineering principles each part
rests on. Shared rules for every item:

- Rust first. The document and engine land with tests, and the view
  follows in the same PR whenever it can.
- Each new module passes the quality suite at 44.1, 48 and 96 kHz:
  finite output, no DC, headroom, no allocations, determinism, and
  native == WASM.
- Each new module gets golden metrics and a CPU figure from the release
  CPU test.
- Effects pass the signal through bit-exact while they rest.
- Character is designed and then measured, never guessed. Each module
  gets an A/B render in `target/demo/` and the owner's ear decides.
- Format changes bump `VERSION` and come with a migration and a frozen
  fixture.

Reference instruments are cited for the principle they prove, not as
something to copy.

#### Phase A: finish R4

**A1. Group buses** (song v11, mixer v7, new `confu.group`). **Done
2026-12-02** in the model the owner asked for, a group track as desktop studios have it: pick tracks (⇧/⌘-click,
or hold one key and tap others), Group (⌘G), and they move together inside a
black plastic bezel with their own key and mixer column; dragging a track
between two members joins, away from the group leaves. A deliberate
departure from common studio software: the members' sends follow the group
fader and mute.

The precedents are console subgroups, sampler-workstation submixes and
software group tracks:
- Channels sum to a bus.
- The bus has its own inserts.
- A group fader sits before the master.
- Sends from member channels go straight to the returns. They don't pass
  through the group's effects, as on a console.

The design:
- Each mixer channel gets an output switch, `chN_bus`, set to Main or
  A–D. The mixer gains eight outputs (`bus_a_l` … `bus_d_r`), taken
  after the fader and pan. The main sum leaves the routed channels out,
  so its arithmetic for unrouted channels is unchanged.
- The topology gains `groups: Vec<Group { bus, strip, effects }>`. The
  strip is a `confu.group` block: stereo in, then gain, balance, mute
  and sends A/B after the fader, then out to the master bus. The group's
  inserts are `Chain::Group(strip)`.
- A channel routed to a bus that has no group falls through to the master
  directly. Every value of the switch therefore sounds, and no edit can
  silence a channel.
- Edits are `addGroup` and `removeGroup`, with exact undo through the
  snapshot. The mixer page shows the group strips after the channels.
- Tests:
  - A song with no groups renders bit-identically to v10.
  - A group at unity gain with no inserts equals routing to Main.
  - Undo is exact.
  - A live edit equals a fresh load.

**A2. A pedal the app doesn't know** (approved by the owner 2026-12-02). Today a song
with an unknown module is refused as a whole. The proposal:
- Load the song.
- Keep the unknown block as a pass-through placeholder that shows "missing
  pedal" and keeps its params.
- Write it back unchanged on save.

This way, a song made in a newer build never loses work in an older one.

**Done (2026-12-03):** inserts only (an unknown instrument still refuses the
song: its tracks, lanes and notes need the instrument's descriptor). The
stand-in is `confu.missing`, known to the document but not the engine: no
slot, no cables, so the song sounds exactly as without it. The pedal card
names the module and drops its knobs, footswitch and presets; recapturing
a scene keeps the missing pedal's stored values.

**A3. Module readouts** (screen item 3.6). Modules publish a small state
record, read on the worklet's ~30 Hz telemetry frame from preallocated
buffers:
- the loudest voice's envelope stage and level,
- the kick's pitch sweep,
- the delay taps and their levels,
- gain reduction for the limiter, Punch and the compressor (Phase B).

**A4. Input layer and MIDI learn**:
- One action map serves the keyboard, pointer and MIDI, and the keyboard
  overlay is generated from it.
- Learning works the common way: arm learn, touch a control, move the
  hardware control.
- Absolute CCs use pickup (soft takeover), so a knob that doesn't match
  never jumps the sound. Relative encoders are supported, and so are
  14-bit CC pairs.
- The map is stored per device in IndexedDB, never in the song.
- Web MIDI works in Chrome, Edge and Firefox, but not on Safari or iOS.

**A5. R4 release check.** See item 5 under "Remaining work".

#### Phase B: dynamics and colour (R6 core, recommended before R5)

The compressor, EQ and saturation make every existing sound
producer-grade. They are also what group buses exist for. Common rules
for the pedals:
- Oversample only around the nonlinear stage, using the existing 2× or
  4× half-band filters.
- Use first-order antiderivative anti-aliasing (ADAA, Parker, Zavalishin
  and Le Bivic, DAFx 2016) on static waveshapers.
- The dry path of the Mix control is delay-aligned with the wet path.
- Each pedal has one "character" macro and auto-gain where it helps.

**B1. Compressor (Partizan, `confu.compressor`). First version done
2026-12-02:** the Comrade and Iron regimes, Suppress, the Ratio switch,
attack and release with Auto, a detector HPF, Output and Mix, and a GR
meter on the pedal. It costs 0.49% of a core in the worst case. Still to
do: listening A/B renders, and the Claude Design pedal art. The original
spec:
- A feed-forward VCA design with a blend of peak and RMS detection, in
  the tradition of bus compressors.
- Ratio 2, 4 or 10, attack 0.1–30 ms, release 0.1–1.2 s, plus an auto
  release that depends on the programme (two time constants).
- A soft knee, an HPF on the detector, and Mix for parallel compression.
- External side-chain is its own item, B1b (owner 2026-12-02).
- Gain reduction goes to telemetry.
- Tests: the static curve within ±0.1 dB, and attack and release time
  constants measured against the spec.

**B1b. Side-chain ducking** (owner: "mostly choosing and adjusting the
ducking curve"):
- A side-chain source picked from any track or group, through a second
  audio port on the SDK's notch rules and `blocks_are_well_formed`.
- The ducking shape is the instrument: depth, attack, hold, release, and
  a drawn curve, with a live trace of the gain on the screen.
- Also a tempo-synced trigger, so a duck can follow the beat without a
  kick track.
- **First version done (2026-12-02):** `confu.ducker` with the tempo-synced
  trigger (1/16 to a bar), Depth, Attack, Hold, Release, Curve and Mix, and
  a curve on the pedal with three handles and a dot riding it. Then the
  key track (song v12, `Block::key`): Source Notes replays the curve from
  each note of a chosen track, through an event cable from its sequencer;
  the pedal shows the live level. Next: an audio key.

**B2. EQ:**
- Eight bands: HP, a low shelf, four peaks, a high shelf and LP.
- Magnitude matches the analog prototype up to Nyquist, using matched
  second-order sections (Vicanek 2016), so there is no cramping at the
  top.
- Changes are smoothed per sample. The SVF is the fallback for bands
  under fast modulation.
- The spectrum overlay comes from the existing FFT telemetry.
- Tests: within 0.1 dB of the analog curve up to 16 kHz at 48 kHz.
- **First version done (2026-12-02):** `confu.eq` (Fabulous EQ) and
  `confu_dsp::matched`. Bells and cuts are matched sections in f64; the
  shelves were TPT at first (see below). Moves
  glide 20 ms with coefficients every 32 frames on the engine grid. The
  0.1 dB target holds below 2 kHz; near the top the method itself gives
  0.41 dB worst for a wide 8 kHz bell and 0.54 dB at 16 kHz (bilinear:
  2.45 and 4.37 dB), so the test pins those measured bounds. The pedal
  screen draws the exact response from Rust (`blockCurve`): tap to switch
  on a free bell, drag nodes, scroll for Q, double-click to switch off;
  the knobs follow the selected band. The EQ's output spectrum (a scope
  tap per unbypassed EQ, 64 log bands) sits behind the curve. Matched
  shelves done (2026-12-03): every band is now one matched path. Next:
  dynamic EQ per band.

**B3. Saturator**, with three curves:
- **Tape:** hysteresis in the manner of Chowdhury's physical tape model
  (DAFx 2019), at 4× oversampling, with a CPU budget.
- **Tube:** an asymmetric triode curve with bias shift through the
  coupling capacitors.
- **Transformer:** low-frequency-weighted drive.

Each curve has auto-gain and a tone tilt.

**B4. Synth v2 and the shared voice core** (moved up from R6):
- A voice allocator in `confu-dsp`:
  - Allocation by round-robin or by oldest note.
  - A stolen voice fades out over 2–5 ms rather than clicking.
  - Last, low or high note priority.
  - Glide at constant time or constant rate.
  - Unison with detune spread and a stereo spread.
  - A seeded, deterministic per-voice analog drift.
- Then: a sub oscillator, noise, a second envelope and declicking.
- **Glide done (2026-12-03):** `confu.synth` v4, constant time (0–1 s),
  from the last note played; a knob on the instrument panel's envelope
  row. Constant rate, priorities and unison follow.

#### Phase C: the sampler (R5, then the placeholder list)

**C1. Playback:**
- 4-point cubic Hermite interpolation by default.
- A polyphase windowed-sinc HQ mode whose cutoff follows the pitch ratio,
  so pitching up doesn't alias.
- Start, end and loop with a crossfaded loop, reverse, and a modulatable
  sample start.
- Envelope, filter, velocity and choke groups.
- Tests: the interpolation aliasing metric goes into the golden file, and
  playback at ratio 1 is bit-exact.

**C2. Assets:**
- Samples are addressed by content hash (SHA-256 via WebCrypto on the
  main thread) and kept in IndexedDB or OPFS.
- They are streamed to the worklet in chunks into pools allocated at load
  time, never in `process`.
- Songs reference samples by hash.

**C3. Resampling:** record the master or any track or bus tap into a pad
through the existing Keep ring. A pad recorded this way plays back
bit-exact.

**C4. The full sampler:**
- **Slicing:** by grid, by transient (spectral-flux onsets) or by hand,
  with chop to pads.
- **Zones:** key and velocity zones with round-robin.
- **Warp:** a Beats mode first, which re-triggers slices on the grid as
  classic loop-slicing tools do. It is deterministic and clean for
  drums.
- **Tonal stretch:** a phase-locked vocoder (Laroche–Dolson) next.

**C5. Factory kit:** our drum synth resampled (D3), plus CC0 recordings
that the owner confirms one by one. No recordings of other makers'
instruments.

#### Phase D: character pedals and the synth family (placeholders)

One session or more for each, in this order. Each starts with research
and ends with the owner's ear.

- **D1. Echo:**
  - **Tape mode:** a fractional delay with wow (0.5–2 Hz) and flutter
    (5–20 Hz) plus a little noise; saturation and HP/LP filters in the
    feedback loop; three playback heads in our own combinations; tempo
    sync, with a tape-style pitch glide when the time changes.
  - **BBD mode:** the bucket-brigade model of Holters and Parker
    (DAFx 2018), including the compander and anti-imaging filters. As
    on a real BBD, longer times mean less bandwidth.
  - Return A then uses this same Echo engine, so there is one delay
    engine in two places. That follows the owner's no-duplicates
    decision.
  - **Tape mode, first version done (2026-12-03):** `confu.echo`
    (Marsattack): three heads at 1×/2×/3× of a synced Time, any combination
    (lamp keys on the pedal), record-head saturation that holds
    self-oscillation, bandwidth falling with Time, one Wear knob for wow,
    flutter and darkness, Echo added to an untouched dry. Hermite reads
    (`confu_dsp::interp`, shared with the sampler later).
  - **BBD mode done (2026-12-03):** `confu_dsp::bbd` (clocked buckets,
    modal Butterworth input and output filters read between samples);
    Mode switch on the pedal, heads become taps. Next: Return A on this
    engine (a song migration, since it changes the return's sound; owner
    call), a compander and its noise (needs a decision on hiss).
- **D2. Distortion:**
  - Pre-emphasis, then a waveshaper at 2× oversampling with ADAA, then a
    passive tone stack modelled from component values (Yeh's tone stack
    work), then a post filter and a DC block.
  - Three types: diode clipper, op-amp and asymmetric fuzz.
  - **First two done (2026-12-03):** `confu.overdrive` (BadDog: op-amp
    soft clip added to the clean signal, 720 Hz loop high-pass, feedback
    low-pass falling with Drive, tone low-pass) and `confu.distortion`
    (BatCat: asymmetric transistor boost, op-amp gain, hard clip with a
    cubic knee, 723 Hz / 1.06 kHz blend stack). Nonlinear stages run at 4×
    with first-order ADAA (`saturate::Adaa`, f64). Audible aliasing flat
    out on a 5 kHz tone, after the tone stage: −65 dB (4× alone: −31 dB)
    and −53 dB; both ratcheted in the golden file. Second-order ADAA on
    the hard clip (2026-12-03) brings BatCat to −75 dB at 4× (8× alone
    measured −66 dB). Next: the fuzz, then a component-value tone stack.
- **D3. Drum synth generator** (`confu.drums` v2):
  - **Models:**
    - Kick: a sine with an exponential pitch envelope, a click and drive,
      plus an optional bridged-T resonator mode.
    - Snare: two tuned modes plus band-passed noise.
    - Hats: six square oscillators into band-passes and an HP, the
      metallic principle of the classic analog machines.
    - Clap: three or four noise bursts plus a tail.
  - **Generate:** rolls a whole kit from a seed within curated musical
    ranges. A "wildness" amount sets how far a roll strays, and locked
    parameters are kept between rolls. The same seed always makes the
    same kit.
- **D4. Bass synth (acid):**
  - The principles: one oscillator into a 4-pole diode-style ladder.
  - An accent shortens the decay and pushes a cutoff sweep that builds
    over consecutive accents.
  - Slide is a ~60 ms constant-time glide between overlapping notes.
    This needs a per-step slide flag in the sequencer, which is a song
    version bump.
  - It is our own voice, not a copy of a specific machine.
- **D5. Monosynth and polysynth** on the B4 voice core:
  - Mono: three oscillators plus noise into a ladder.
  - Poly: 8 voices, each with two oscillators and a sub into a 12/24 dB
    multimode filter, two envelopes and an LFO.
  - Voice counts are set from the CPU test on a mid-range phone.
- **D6. Real LFOs** (`confu-dsp::lfo`):
  - Shapes, sample-and-hold, smooth random, tempo sync or free Hz,
    fade-in, polarity, and trigger modes free, trig, hold, one-shot and
    half.
  - Per-voice key-synced phase, and LFO-to-LFO depth.
  - Evaluated per sample for pitch and PWM, and every 32 samples
    elsewhere.
  - They live inside modules, through a small modulation matrix per
    module. They are separate from the song LFOs.
- **D7. Amp and cab:**
  - A triode preamp with blocking distortion, power-amp sag, and a short
    minimum-phase cabinet IR.
  - The IR sources need the owner's approval (CC0, or measured by us).
- **D8. Chorus and ensemble:**
  - A BBD-style chorus with two or three voices and triangle LFOs.
  - Ensemble mode uses three LFO phases, as the string machines did.
- **D9. Timeline lanes** (song v12+):
  - Lane targets become any `(block, param)`: inserts, mixer, groups and
    the master.
  - There are clip lanes per pattern and song lanes on the arrangement,
    with curved segments.
  - Automation can be recorded from knob moves in latch, touch or write
    mode, and the recording is thinned (Ramer–Douglas–Peucker).
  - The engine's modulation layer is already generic over params. The
    open work is the document targets and the timeline view.
  - When a clip lane and a song lane drive the same param, the song lane
    wins while it has points; elsewhere the pattern's lane plays. This is
    the usual arrangement-over-clip rule. Chosen 2026-12-02 and open to
    change.
- **D10. MIDI:**
  - **Input:** Web MIDI timestamps are mapped to output frames through
    the output-clock telemetry, plus one block of safety latency, so
    there is no jitter. A `midi in` module emits engine events at their
    sample offsets.
  - **MIDI tracks:** a `confu.seq` drives a `midi out` module. The
    worklet posts timestamped messages, and the main thread sends them
    with `output.send(data, t)` plus a per-track latency compensation.
  - **Clock out:** 24 PPQN from the anchored transport, with Start, Stop
    and Song Position Pointer.
  - **Clock in:** a PLL-smoothed tempo follower, built last.
  - **Thru** per port.
  - **The MIDI track's mixer strip:** channel, program, CC knobs and
    latency instead of the audio controls. An optional audio return comes
    with the audio-input design.
  - **Native:** `midir` (a new dependency, justified in its PR).

#### The pedal family (owner concepts, 2026-12-02)

Fun names and our own art: the graphics come from Claude Design. Each
pedal takes a circuit principle, never a copy of a product's look or name.
The research notes (with the reference products) live outside the repo.
The engineering for each one is in Phases B and D. The names are working
names, checked before release.

| Pedal | Kind | Principle |
|---|---|---|
| **Partizan** | compressor | Two regimes. Comrade is a clean feed-forward bus glue with a soft knee. Iron is a feedback squash in the manner of the OTA pedal, where one "suppress" knob does most of the work. Themed as playful suppression. (B1) |
| **RonaldDuck** | side-chain ducker | A trigger from any track, or the beat, and a ducking curve you draw, with a live trace of the gain. (B1b) |
| **Fabulous EQ** | parametric EQ | Bands placed on the spectrum: tap to add, drag to move, wheel for Q. Analog-matched curves, dynamic EQ per band, and a spectrum overlay. (B2) |
| **BadDog** | overdrive | Soft clipping in the op-amp's feedback loop, a mid hump from the ~720 Hz high-pass in that loop, and a tone low-pass after it. (D2) |
| **BatCat** | distortion | A cat in a bat mask on the pedal art. A transistor boost, then hard diode clipping to ground, then a tilt tone stack with its mid scoop. (D2) |
| **FireFighter** | limiter | The existing `confu.limiter` as a pedal: ceiling, release and a GR meter. It puts out fires on the master. |
| **Marsattack** | echo | The Echo of D1: wow, flutter, saturation in the loop, and less bandwidth as the time gets longer. |

**All octaves on every instrument** (owner, 2026-12-02). A melodic track
should hold every note, and Record should write whatever the player
chooses. **Done (song v12, 2026-12-02):** a step stores its note in
semitones from the root (`Step::note`), any note in the MIDI range; `rows`
is only the display scale (pad lighting, the sideways pad drag walks it).
v11 and older rows migrate to the same pitches. The chromatic pads and the
piano roll (two octaves down to three up) record every note.

#### Pads and groups, owner feedback (2026-12-02)

- **Touch targets around the screen** (owner sketch, 2026-12-02, built):
  the four transport keys fill the screen's height; the screen sliders
  use the full height, with the bank name moved to a thin carousel strip
  under them (tap a name or drag the strip; a sideways drag on a slider
  still turns the wheel); bigger stick, square Fill/Repeat/Tape/Keep pads
  and taller A/B scene keys and crossfader.
- **Pads.** A 4×5 grid of big pads: a 4×4 page of steps and a column of
  four function keys.
  - The function keys are page or octave up, page or octave down,
    Chromatic, and Vel 90 (Chords while Chromatic is on).
  - Steps past the track's length stay on the grid, greyed.
  - Pads have the dotted face again.
  - **Chromatic** is a pad keyboard: 16 semitones per page,
    low notes at the bottom. The key note is brightest and notes the
    track holds are lit. Every note plays, but Record writes only the
    track's notes, and a chord writes its root.
- **Groups.** Picking: ⇧-click picks a range,
  Ctrl/⌘-click adds or removes one track, and on touch you hold one key
  and tap others. A fold tab on the group key folds the group to its own
  key and column. Fold is a view setting kept in this browser, not in the
  song.

### Design track (owner-led)

The GB-1 v5 export supplied the studio layout, both themes, the dot-matrix
grille, and interaction references. The default Svelte app uses the export's
tokens, typography, parts, and icons through the existing Rust document,
AudioWorklet, and IndexedDB library. The classic editor was retired after its
pattern tools, Fill and Punch controls moved to GB-1. The repository history
retains the editor source and Rust continues to migrate its saves.

**Rack pass (2026-12-01, owner brief).** One box: a fixed-size screen with
modes under it; a left rail (tempo, play, rec, browse, expression joystick);
two columns of three performance knobs; gear tabs on the right edge that
slide shelves (mixer strips, piano roll with scales, effects) between the
groovebox and a bottom track strip (tap select, double tap mute, hold-drag
reorder; sends and master pinned right). Brand in the owner's Confu font.
Next: per-channel EQ, group buses and multi-select, an automation lane,
per-note length, scales saved with the song, audio and MIDI track types.

Start the next design session with feedback from playing the compact startup
view. Use the feedback to decide which actions should reveal a producer panel
and which controls stay on the groovebox during live use.

| Design slot | Integrated in GB-1 | v5 export reference |
| --- | --- | --- |
| Studio and Stage | One groovebox on startup, with track keys, trigs, transport, pattern and three performance knobs. Tools opens one panel beside the desktop device or above the fixed phone dock. The piano roll is available for melodic tracks. | `tokens/`, `shots/desktop-*`, `shots/phones-*` |
| Trigs, screen and encoders | Printed beat and end marks, linked A–H touch cells, Rust chance and micro-timing, scrollable modes, pattern copy/paste/clear and held Fill | `examples/state-landmarks.html`, `examples/state-screen.html` |
| Track and mixer bay | A shared selection, carousel reveal, pinned master, Rust track edits, and immediate or bar-quantized mute/solo. Shared drum lanes display their kit routing. | `examples/state-tracks.html`, `examples/state-mixer.html` |
| Pedalboard | Track and master inserts, drag or keyboard reorder, Rust placement preview, graph acknowledgement and undo. Punch exposes held Repeat and Tape stop plus runtime Filter and Crush. | `examples/state-pedalboard.html` |
| Piano roll | Adds, moves and deletes notes on existing scale rows, edits velocity, and plays the Rust synth. It shows the lane's actual gate length. | `examples/state-roll.html` |
| Grille | Draws the supplied 5 × 7 glyphs on a canvas, announces messages, auditions the selected track, and pulses on output-clock kick events | `examples/state-speaker.html` |

**Touchscreen handoff v2 (2026-12-02, `confustudio-touchscreen-handoff.zip`).**
GB-1 already had the handoff's structure: the transport column, header,
four marked touchpads and the workflow graph. The following parts were
integrated on Rust data instead of the prototype's fake audio. The filter,
envelope and drum-voice graphics use the modules' own DSP (`soundPreview`).
The filter shows a live cutoff line from synth telemetry. The Mix page has
the EQ gain, EQ frequency/Q and sends pad sets, built on EQ v2 in the mixer.
The stopped view and held-step screen show a pattern map with velocity,
chance, timing, ratchet and condition. Pad drags are relative, and the
screensaver timing is 60 s while playing and 30 s while stopped. Parts not
taken as obsolete or conflicting: the prototype's own model and fake audio
(Rust owns both), the 96 PPQN transport (the engine uses 960), big tempo
digits when stopped (removed by owner decision 2026-12-01), and a 16-step
row and A/B/Keep keys on the glass (the device's pads and performance strip
already provide them). Owner decision 2026-12-02: the Band is the playful,
shareable layer. Done: the Band screensaver on real note-ons (hops, mouths,
nods, glances, resting members, idle acts, section banner, calm mode), the
selected member surfing the scope, and bandmate phrasing on the speaker.
The screen's page keys gave way to a slider wheel (swipe between banks).
A member peeks over the filter, envelope and voice graphics. Still open:
the Band as a track picker (tapping the track name), the wake ripple, and the drum-voice
envelope phase dot (needs per-voice telemetry). Next pass in Claude Design:
member art and motion polish, the ember type stack.

### Remaining work in release order

1. **Finish R4 capabilities.** ~~Add real group buses and mixer chains~~ (done 2026-12-02, song v11), track
   lights, ~~preset persistence~~ (done 2026-12-02: user library in IndexedDB, factory set in `app/src/presets/factory.json`, Export/Import as the owner's authoring path), ~~editable per-note lengths~~ (done 2026-12-02, song v10: drag a note's end in the roll, or Len on a held step), and ~~pedal bypass
   that retains settings~~ (done 2026-12-02, song v10: footswitch per pedal). Decide how to handle invalid pedals. (Done: the
   mixer has 16 channels; `SplitTrack` gives a shared-kit lane its own voice
   and channel with exact undo; the factory song has one channel per drum,
   balanced with per-slot peaks, while older saves keep their shared kit
   until the owner splits it from the mixer.) Add the supported subset of
   proposed synth and per-voice drum controls through Rust DSP and descriptors.
   The machine picker separates the available Drum and Synth handlers from
   Sampler, Audio and MIDI proposals.
2. **Automation window (owner decisions 2026-12-01).** Replaces the
   per-step lock list on the Automation gear tab. It fills the whole middle
   area, so lanes line up with the track keys below. Look: marine blue and red
   orange on black, as a retrofuturistic vector display. Per track: up to four
   parameter lanes with drawn breakpoint curves (curve tension per segment)
   over the pattern length, plus two LFOs with their own shape designer
   (segments), synced rate, depth, phase and retrigger (free / bar / note).
   **Rust first:** a modulation layer evaluated against transport ticks
   (anchored musical time, never per-block accumulation), applied every 32
   samples through the param smoothers, deterministic and bit-identical
   native/WASM. Store it in the song (v8 with migration); compile it to the
   engine; prove a render with automation matches at any block size. Step
   locks stay the step tool on the pads.
   **Done 2026-12-02 (song v9):** the engine modulation layer, lanes and
   LFOs in the document with exact undo, the window, and pad locks (hold a
   step, turn a sound control). The knobs and screen sliders show the live
   automated value (`Engine::modulated`, 2026-12-02). Still open: lanes on
   effect and mixer params (today the track's instrument only) and lanes per
   pattern; both fold into the timeline lanes placeholder (R6 placeholders).
3. **The screen as the centerpiece (owner decisions 2026-12-01).** Keep
   the box proportions and screen height. Extend the screen left across the
   transport column. Play, Stop, Record and Browse keep their positions as
   touchscreen buttons. The screen is the instrument's visual and control hub.
   - **Quick fixes first (one PR).** Show up to four vertical touchscreen
     sliders at a time, with a second bank for additional parameters. Number
     the slots ①–⑥ and show the same number on the focus readout. Support
     drag, two-finger scroll and keyboard adjustment. Show units on screen labels
     (`TUNE 63 Hz`, not `63`). Use designed short names instead of ellipses
     (`SNA…`, `FEEDB…`, `DAMPI…`). Colour rule: track colour = this track's
     sound, amber = global/transport, red = record on the screen (Stop is neutral).
     The independent speaker LED is bright red and scrolls musical prompts
     while idle.
     Check AA contrast on the screen labels. Remove the giant BPM digits
     (they duplicate the BPM knob; BPM shows as a focus overlay and in the
     status line). The screen and the left panel scope must never be blank
     when stopped. Label the joystick per track kind (drums drive filter and
     crush, not pitch/mod). Remove the drum-voice tabs on a split drum track.
     Mark beats on the pads and make the selected step distinct from the
     playhead. Use one selected indicator per mode button. Separate the
     destructive actions (Replace / Delete track / Reset sound). Fix the
     pedal header (`1 ×` reads as "one times") and hide the disabled GROUP
     tab. Make `‹ A01 ›` a 32 px touch target. Warn against duplicate
     delay/reverb inserts on a track that already sends to the returns.
   - **Performance strip.** Joystick · BPM (press = tap tempo) · Swing · Fill · Repeat ·
     Tape · Keep (save the last two bars of output at the current tempo as a stereo WAV) · A↔B scene fader.
   - **Screen contexts.** Track, transport, bar and beat, and editable pattern
     stay in place as the main graphic changes. Playback shows the selected
     track's scope and note hits. When stopped it shows the pattern as a dot
     score. Holding a pad opens step controls with a small scope. Mixer opens
     the selected channel's EQ and spectrum. Touching a sound control can
     bring forward a filter or envelope preview while keeping the drag target
     steady. Up to four segmented touchpads sit to the left of the graphic.
     Sound controls and named actions expose the detailed parameters.
     After 60 seconds without input while playing (30 stopped), a screensaver fills the glass with
     track characters and short tips. It uses note hits and beats during
     playback and slow ambient motion while stopped. Settings can preview
     it. Waking restores the current context without changing transport.
     Scope and playheads use output-clock telemetry. Filter and envelope previews use
     parameter values. Add descriptor-driven controls and live sound graphics
     as module telemetry becomes available. Mod (LFO
     shape with a beat-locked phase dot, drawable segments). FX (the chain as
     blocks, the selected pedal's graphic, gain reduction). Mix (EQ curve over
     a live spectrum, meter, pan, sends). Step (hold a pad: condition blink
     styles, ratchet, locks). Overlays: knob focus (~1.5 s), scene morph,
     gesture flashes, section change, record, "doesn't fit". Dragging a
     handle on the stage equals moving its slider. The sliders are
     available to keyboard and screen-reader users.
   - **Rust first, in order.** (1) A display telemetry frame per tap at
     ~30 Hz, stamped with the output clock, from preallocated buffers.
     (2) A real scope with a 4096-sample ring, a rising zero-crossing
     trigger tied to the playing note's period, and min/max per pixel
     column. (3) Meters: peak hold, 300 ms RMS, master true peak, short-term
     LUFS, limiter and Punch gain reduction. (4) Spectrum: `no_std` 2048-point
     FFT, Hann window, 64 log bands, 4.5 dB/oct tilt, peak hold. (5) The
     modulation layer and LFOs (item 2); modules report the modulated value
     so rings and graphics show what is heard. (6) Module state telemetry: the synth reports its loudest
     voice's actual cutoff and amp level, drawn live on the filter graphic;
     envelope stage, kick sweep and delay taps remain.
     (7) EQ v2: sweepable shelf corners and mid Q are done
     (`EqSettings`, mixer v6); HP/LP filters remain optional.
   - **Front end.** One `ScreenCanvas`: a dot-grid renderer (~160×112 dots
     at 2 px on the stage), palette tokens, an animation clock driven by
     transport ticks, reduced motion and a text mirror. Scenes are small pure
     draw functions of (frame, controls).
   - **Accept.** Rust tests for scope trigger stability at any block size,
     spectrum band accuracy (±0.5 dB), meter ballistics and zero
     allocations. Vitest snapshots of scene draw functions on fixed frames.
     Playwright: the screen is never blank when stopped, a handle drag equals
     the knob, no console errors. Axe contrast and a real-browser check.
   - **Design.** A Claude Design brief for the scenes is out with the owner;
     integrate the returned graphics and knob skins (skins are a user
     preference, never stored in the song). GB-1's Swap knobs library mixes
     independent caps for BPM, Swing and the first four Instrument source knobs. It ships the Claude Design portraits and
     imports and shares community artwork. See [Make your own knob](KNOB-DESIGN.md).
4. **Finish the GB-1 performance workflows.** Move scenes and step locks
   into designed surfaces and finish repeat echoes. Keep already captures
   the last two bars to a stereo WAV.
   Wire the shared action map and keyboard overlay and expose Web MIDI learn.
   Use the existing Rust history for undo and decide a separate speaker
   routing policy alongside the audio input design. Repeated arrow presses
   on a knob now accumulate locally while the document update is in flight.
5. **Verify and release R4.** Build and rearrange a beat by touch and keyboard,
   exercise a rejected placement and undo, build a two-minute arrangement,
   verify reload never starts playback, and test MIDI learn on a supported
   browser. Run keyboard and axe checks and verify legibility and touch
   targets down to 375 px. Exercise the built app in Chromium, Firefox, and
   WebKit. Confirm first-tap unlock, the mute switch, backgrounding and
   interruption recovery, playback load, and visual sync on a physical
   iPhone. The local WebKit runner crashed before navigation during the
   output-sync check. Ship the demo on the Pages build after merge.
6. **R5 and R6.** Deliver the sampler, track and master resampling, asset
   storage and transfer, and factory kit in R5. Deliver the colour stage,
   synth v2, acid voice, compressor, EQ, and factory sounds and demo song
   in R6. Use the acceptance measures in the release sections above.
7. **Deferred platform work.** Move control and telemetry to SPSC shared
   rings when latency measurements justify it. Include COOP/COEP/CORP and
   the production CSP when enabling the isolated host. Size a fixed WASM
   arena and bound structural operations when the graph or sample workload
   requires it. Record CPU baselines in the golden metrics alongside the
   existing release budget tests. ESLint and Prettier remain open from M3.
   Measured wiring (`examples/wiring_cost`, dense song, native): a live
   graph edit sends ~1.5 KB parsed in ~15 µs on the audio thread; opening
   a song sends ~97 KB (~0.9 ms, while stopped); each step edit costs the
   main thread ~0.6 ms (full compile + diff). Later options: a step-edit
   fast path, a binary patch format, a short crossfade for inserted
   effects.
   Oscillator hard sync and polyphonic cables remain later work.

### R7+ — By demand

Share links (songs render identically anywhere), MIDI out and clock, the
Tauri 2 desktop shell, the native plugin target (nih-plug), a second product
via manifests (former M7), an expert patch view, Faust modules, the AI co-producer (former M8: edits as
undoable document proposals; provider access in a separate service).

## 5. Working agreement

- One release at a time, one branch per step: `r<N>/<short-name>`. Each PR
  states what you can now hear or do, and which acceptance items it moves.
- CI green means mergeable; the author merges.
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

Read with `git show prototype-final:<path>`.

| Prototype path                                   | Use in                   |
| ------------------------------------------------ | ------------------------ |
| `src/commands/{envelope,reducer,history,random}.js` | R2 `confu-doc` (port to Rust) |
| `src/project/v4/`                                | R2 schema and migrations reference |
| `src/kernel/loudness.js`, `spectrum.js`          | M1 measurement (port to Rust) |
| `src/kernel/event-compiler.js`                   | M2 sequencer semantics reference |
| `src/security/runtime-validation.js`, `dom.js`   | R2 import validation, design-track rendering rules |
| `server.mjs` header/CSP policy                   | M3 production headers    |
| `docs/security/*.md`                             | R7+ hosted AI service    |
| `src/worklets/*`                                 | Not ported. Superseded by M1 and the engine modules |

## 8. Status

| Milestone | State       | Notes |
| --------- | ----------- | ----- |
| M0 Workspace and toolchain | done | CI green on PR #49; native == WASM bit-identical, zero imports, 54 KB WASM; branch `reset/rust-platform` |
| M1 DSP foundations         | done | PR #50; see "Delivered" under M1 |
| M2 Engine core             | done | PR #51; see "Delivered" under M2 |
| M3 Web host                | done | PR #52; prototype plays at `cd app && npm run dev` |
| R1 Live and on phones      | deployed | PR #53; https://irgenslj.github.io/Confustudio/. Physical iPhone acceptance remains open. |
| R2 Sequencer you can feel  | implemented | The default GB-1 editor uses `confu-doc` via the bridge delivered in R4. The two-minute arrangement workflow is part of R4 acceptance. |
| R3 Performance             | Engine and GB-1 controls delivered | Punch FX (#57), quantized mutes/solos (#58, #59), scenes and morph (#60), and scripted CLI performance render. Remaining performance design is tracked under R4. |
| R4 Blocks                  | GB-1 studio integrated | Rust owns the v12 song (groups, pedal bypass, note lengths), track edits, effect chains, playback and output-clock telemetry. The 16-channel console aligns with the track keys. New drums get their own channels, and older shared kits remain intact until split. Channel meters and spectrum read after the inserts and before the channel EQ and fader. Song sections assign patterns by track. The expanded touchscreen, banked sliders, tap tempo, stereo Keep capture, triggered scope and Mix meters are implemented. The Automation tab draws breakpoint lanes and LFOs (engine modulation layer, song v9); step locks are made by holding a step and turning a sound control. |
| R5 Sampler and resampling  | not started | |
| R6 Sound and character     | not started | |
| Design track               | GB-1 v5 export integrated | The default surface is the standalone performance instrument. Producer panels appear from Tools or track-edit shortcuts. |
