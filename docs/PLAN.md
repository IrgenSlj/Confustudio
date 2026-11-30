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
│ UI (Svelte 5, TS)       renders document + telemetry        │
│   │ dispatch(command)                                       │
│ Document core (TS)      schema · reducer · exact undo ·     │
│   │                     IndexedDB persistence               │
│   │ compile(document) → EnginePatch; diff(prev,next) → ops  │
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
   booted into a phantom transport; there is an e2e test for this in M5.)

### 2.1 Engine internals

- **Block processing with sample-accurate events.** The worklet calls the engine
  per 128-frame render quantum. The engine splits each block at event offsets, so
  a note at sample 37 starts at sample 37. Control-rate modulation runs per
  32-frame sub-block; audio-rate paths run per sample inside a module.
- **Graph.** Modules live in a `Vec` of slots and connect by `(slot, port)`
  index, not by pointer. Execution order is topologically sorted when the patch
  changes. A cable that closes a cycle gets one block of delay (Rack uses one
  sample; per-block is the price of block processing and is documented).
- **Memory.** WASM linear memory is sized once at startup and never grows; a
  fixed-arena global allocator serves structural changes (adding a module, loading
  a sample chunk). Parameter changes and `process` never allocate. `memory.grow`
  would invalidate the worklet's typed-array views, so it is a test failure.
- **Math.** All transcendental functions go through the `libm` crate, so native
  and WASM produce identical floats and golden files are shared between them.
- **Signal conventions.** Audio is ±1.0 nominal with headroom to +6 dBFS before
  the master limiter. Control is 0..1 (unipolar) or −1..1 (bipolar). Pitch is
  octaves relative to C4 (1.0 per octave). Gates are 0/1. Notes travel as events,
  not cables; instrument modules own voice allocation. Polyphonic cables are
  deferred to M8.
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
targets/
  confu-cli/            render · measure · descriptors (native)
  confu-web/            cdylib → WASM for the AudioWorklet
app/                    Vite + Svelte 5 + TS: host, document core, UI   (M3+)
products/               product manifests                               (M7)
tests/golden/           reference renders shared by native and WASM
docs/                   PLAN.md (this file), adr/
```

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
  `EnginePatch` format the document core will emit in M4.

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
examples/beat.json`. Pulled forward from M6 as first versions so there is
something to play: `confu.synth` (8 voices, 2 osc → ladder, filter env),
`confu.drums` (kick/snare/hats/clap), `confu.delay`, `confu.reverb` (8-line
FDN). Zero allocations across a 16 s song with control traffic; 8 s of the
song bit-identical native vs WASM in CI. **Moved:** the fixed-arena allocator
goes to M3 with the worklet (until then the host re-creates memory views
after a patch load); §3 smoothing-click, denormal and CPU-budget checks go to
M6 with the instrument polish.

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

### M4 — Document core

- Document schema (Valibot) generated from descriptors where possible: modules,
  connections, patterns, mixer, assets by content hash. Sparse: defaults are not
  stored. Versioned with forward migrations.
- Commands: envelope with stable target IDs, pure reducer returning
  `{next, inverse, touched}`. Port and adapt `src/commands/{envelope,reducer,
  history,random}.js` from `prototype-final`.
- History: explicit baseline, exact inverses, bounded, coalescing for knob drags.
- Persistence: IndexedDB for documents, history and assets (OPFS for large audio
  when available); localStorage only for small preferences. Autosave is
  debounced, transactional and visible.
- `compile(document) → EnginePatch` and `diff(prev, next) → ops`, with a test
  that `apply(diff(a, b), a) == b` for random documents.
- Default document: empty pattern, one instrument, one mixer channel. Small.

**Accept:** Vitest property tests for reducer/inverse/diff · serialized default
document < 50 KB · undo/redo p95 < 5 ms · a reload test restores the document
exactly.

### M5 — UI shell and design system

- Svelte 5 confirmed by a one-day spike (60 fps meter + 64-step grid with no
  dropped frames); fall back to Solid if it fails.
- Design tokens (color, type, spacing, motion) with light/dark themes; minimalist
  by default.
- Six controls generated from `ParamDescriptor`: knob, slider, toggle, select,
  step button, meter. Each has keyboard control, an accessible name, visible
  focus, fine adjustment, double-click to default, and MIDI-learn hooks.
- Screens: Sequencer (pattern grid, track list), Sound (descriptor-rendered
  module panel), Mixer.
- Keyboard map and transport shortcuts.

**Accept:** Playwright e2e — make a beat with keyboard only; undo/redo restores
steps; reload restores the document and does not auto-play; axe has no serious
violations; Chromium, Firefox and WebKit pass.

### M6 — Instruments and effects

- **Sampler:** streaming-free in-memory playback with high-quality interpolation
  (4-point cubic baseline, windowed sinc option), start/end/loop, pitch, ADSR,
  filter, velocity layers, choke groups. Asset pipeline: decode on main thread,
  hash, store, transfer to the engine's sample pool in chunks.
- **Subtractive synth:** 2 osc + sub + noise, SVF/ladder, 2 envelopes, LFO,
  8-voice allocation with stealing and declick.
- **Drum voices:** kick, snare, hat, clap synthesis.
- **Effects:** delay (tempo-synced, filtered feedback), algorithmic reverb
  (FDN), compressor, EQ, saturator.
- Each module ships with a golden render and passes the quality suite.

**Accept:** quality suite green for every module · CPU budget table in
`tests/golden/metrics.json` · a demo song rendered by `confu-cli` and the browser
identically.

### M7 — Products

- Product manifest: `products/<id>/product.json` — allowed modules, default
  document, screen layout, theme tokens, name/icon.
- Vite builds one PWA per product from the same app code.
- Product 1: **CONFUstudio Groovebox** (sequencer, sampler, drums, synth, mixer,
  FX). Product 2: **CONFUsynth**, a single-instrument app, to prove the manifest
  system with a second consumer.
- PWA: build-revisioned service worker with tested update and rollback.

**Accept:** both products build from one codebase with no product-specific code
outside `products/` · offline boot e2e · update e2e.

### M8 — Extensibility (ordered by demand, not committed)

- Modular patch view (cables between module ports) and polyphonic cables.
- MIDI in/out and clock, with the engine owning MIDI timing.
- Native plugin target via nih-plug (CLAP/VST3) sharing `confu-engine`.
- Faust-generated modules behind the same SDK.
- AI co-producer: tools generated from descriptors, edits as document proposals
  that are auditioned and merged by the user. Hosted provider access lives in a
  separate service; the prototype's egress, CSRF and quota policies are the
  reference (`prototype-final:docs/security/`).
- Third-party modules: only once there is demand; candidates are WASM components
  or WebAudioModules 2.

## 5. Working agreement

- One milestone at a time, one branch per step: `m<N>/<short-name>`. Each PR
  states which acceptance commands it moves forward.
- Tests come with the change, not after it. A bug fix starts with a failing test.
- Dependencies are justified in the PR that adds them. The engine crates aim for
  `libm` plus nothing; tooling crates may use more.
- Update the status table below in the same PR that changes the status.
- No gate reviews, sign-off documents or session handoff files. An ADR is written
  only when a decision in this file is reversed.

## 6. Not doing

- Migrating the prototype. It is replaced, and pieces are ported deliberately.
- A plugin ABI before eight first-party modules exist.
- Electron or another desktop shell. Native means the CLI and, later, plugins.
- An AI provider proxy in the app server.
- Supporting browsers without `crossOriginIsolated` and AudioWorklet.

## 7. Porting map from `prototype-final`

Read with `git show prototype-final:<path>`.

| Prototype path                                   | Use in                   |
| ------------------------------------------------ | ------------------------ |
| `src/commands/{envelope,reducer,history,random}.js` | M4 document core (adapt to TS) |
| `src/project/v4/`                                | M4 schema and migrations reference |
| `src/kernel/loudness.js`, `spectrum.js`          | M1 measurement (port to Rust) |
| `src/kernel/event-compiler.js`                   | M2 sequencer semantics reference |
| `src/security/runtime-validation.js`, `dom.js`   | M4 import validation, M5 rendering rules |
| `server.mjs` header/CSP policy                   | M3 production headers    |
| `docs/security/*.md`                             | M8 hosted AI service     |
| `src/worklets/*`                                 | Not ported. Original approximations, superseded by M1/M6 |

## 8. Status

| Milestone | State       | Notes |
| --------- | ----------- | ----- |
| M0 Workspace and toolchain | done | CI green on PR #49; native == WASM bit-identical, zero imports, 54 KB WASM; branch `reset/rust-platform` |
| M1 DSP foundations         | done | PR #50; see "Delivered" under M1 |
| M2 Engine core             | done | PR #51; see "Delivered" under M2 |
| M3 Web host                | prototype | playable at `cd app && npm run dev`; see "Delivered" under M3 |
| M4 Document core           | not started | |
| M5 UI shell                | not started | |
| M6 Instruments and effects | not started | |
| M7 Products                | not started | |
| M8 Extensibility           | not started | |
