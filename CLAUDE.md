# CLAUDE.md

This file provides guidance to Claude Code (claude.ai/code) when working with code in this repository.

## Orientation

CONFUstudio is a modular audio platform: a Rust realtime engine compiled to WASM (for an AudioWorklet) and to native (CLI, later plugins), with a document core, UI and "products" to be layered on top. **`docs/PLAN.md` is the single source of truth** for architecture, the module contract, the quality bar, the roadmap (what is done, the rules for sound work, and the open work in order) and the status table. Read the status table before picking up work, and update it in the same change that moves a release. `docs/SYSTEMS.md` draws every subsystem's signal and data flow; update a schematic in the same change that alters its circuit. Direction: producer-level engineering and sound, a beginner-friendly interface, features designed by use (PLAN §1).

The repo was reset on 2026-11-29. The old JavaScript prototype lives only at the git tag `prototype-final`; read pieces with `git show prototype-final:<path>` (what is left to port is PLAN.md §7). Don't resurrect prototype patterns: no session-handoff files, gate reviews, or feature-flagged dormant rewrites.

**Every session runs the loop:** a short research pass on how reference instruments solve the problem (principles go in the PR description), an original take with one or two options when the choice is taste, a result playable in the browser, and one idea that would make it feel more like a boutique instrument. Ask the owner before committing to identity-setting visuals (palette, type, layout model, device shape). Identity and the **Blocks** interaction model (tracks are towers of interlocking blocks; notch shape = signal kind; Rust decides what fits): PLAN §1 and ADR 0004. Where to start: "Next, in order" in PLAN §4, and the status table in §8.

The piano and AcidLove acoustic targets, reference methods and compatibility choices are in [Instrument acoustics](docs/INSTRUMENT-ACOUSTICS.md). Use its matched renders alongside the generic module tests while developing those voices.

## Commands

```bash
cargo test --workspace                                   # everything
cargo test -p confu-dsp                                  # one crate
cargo test -p confu-render --test realtime               # one integration test file
cargo test -p confu-dsp smooth::tests::settles           # one test by name filter
cargo clippy --workspace --all-targets -- -D warnings    # CI fails on any warning
cargo fmt --all
cargo run -p confu-cli --release -- render examples/beat.json --seconds 16 --out /tmp/beat.wav   # a song; prints per-slot peaks
cargo run -p confu-cli -- render --out /tmp/t.wav --freq 220     # no patch: one oscillator
cargo run -p confu-cli --release -- render song.json --seconds 30 --out /tmp/song.wav   # a song saved by the app (any version)
cargo run -p confu-cli -- song                           # the factory song document as JSON
cargo run -p confu-cli -- descriptors                    # registry as JSON (the UI/schema contract)
CONFU_WRITE_FIXTURES=1 cargo test -p confu-doc --test fixtures   # regenerate tests/doc/ after an intended format change
cargo run -p confu-cli --release -- measure              # module report + every DSP metric
cargo run -p confu-cli --release -- measure --write-golden   # re-baseline tests/golden/metrics.json (only after a real improvement)
cargo run -p confu-render --release --example m1_demo    # listening A/B renders into target/demo/
cargo run -p confu-doc --release --example wiring_cost   # document → engine costs (compile, diff, patch bytes, audio-thread parse)
cargo build -p confu-web --target wasm32-unknown-unknown --release
node scripts/check-wasm.mjs target/wasm32-unknown-unknown/release/confu_web.wasm target/beat.wav examples/beat.json
```

Web app (`app/`, needs the Rust toolchain too):

```bash
cd app && npm install
npm run dev          # builds the engine WASM + descriptors, serves http://localhost:5291
npm test             # Vitest: TS protocol encoder == tests/protocol/fixture.hex
npm run typecheck
npm run e2e          # production build + Playwright in the installed Chrome
```

The last Rust step asserts the WASM module has **zero imports** and renders the patch **bit-identically** to the native render (`target/beat.wav` from `confu render examples/beat.json --seconds 8 --out target/beat.wav`). CI (`.github/workflows/ci.yml`) runs exactly the commands above.

## Architecture

Crate dependencies flow one way: `confu-dsp` / `confu-sdk` → `confu-modules` → `confu-engine` → `confu-render` and the targets. `confu-json` (no deps) is shared; `confu-doc` depends on `confu-modules` (for descriptors), never on the engine.

- **`confu-dsp`** and **`confu-sdk`** are `no_std`, so code there physically can't allocate or do I/O. DSP primitives advance with `tick()`. Blocks: `osc` (table BLEP/BLAMP, 16-sample latency), `filter` (TPT `Svf`, `Ladder`), `env` (`Adsr`), `smooth` (`OnePole`, `LinearRamp`, `Smoother`), `oversample` (2×/4× half-band), `matched` (analog-matched biquads), `interp` (4-point Hermite, fractional delay reads), `bbd` (bucket-brigade line with modal filters), `chorus` (stereo two-line BBD chorus), `diode` (diode ladder), `voice` (allocation, steal fades, round-robin), the transistor and OTA ladders in `filter`, `saturate` (first- and second-order ADAA), `noise` (seeded `Rng`, white, pink). `build.rs` generates the BLEP/BLAMP and half-band tables with `libm` so they're identical on every machine.
- **`confu-sdk`** is the contract. A module = a `'static ModuleDescriptor` (id, version, kind, params with unit/range/curve/smoothing/labels, ports, and a `Block`: family, top/bottom `Notch`, big controls, pages) plus `prepare` (the only place to allocate), `reset(params)` (clear state, jump unsmoothed to params) and `process(&mut ProcessContext<'_, '_>)` (realtime). `ProcessContext` deliberately has two lifetimes, `'a` for the port arrays and `'io` for buffers, so hosts can reuse port arrays across blocks. Don't collapse them.
- **Blocks metadata** is checked by `blocks_are_well_formed` in `confu-modules`: notches must agree with the ports (audio → sound, instruments take events, sequencers emit them), controls and pages must name real params, each param on exactly one page. `confu_sdk::fits` is the only fit rule; `params.ts` mirrors it.
- **`confu-modules`**: one file per module (`osc`, `seq`, `synth`, `acid`, `mono`, `poly`, `drums`, `mixer`, `group`, `master`, `limiter`, `delay`, `reverb`, `punch`, `compressor`, `ducker`, `eq`, `overdrive`, `distortion`, `echo`). Register it in both `REGISTRY` and `create()`. Instruments use `confu_sdk::segments` to start notes on their exact sample. Drums map notes by semitone above C4 (0 kick … 4 clap). Instrument and bus levels were balanced with `confu render`'s per-slot peaks; check them after changing gain staging. The generic tests in `confu-modules` (descriptor sanity) and `confu-render/tests/{quality,realtime}.rs` (finite/DC/headroom at 44.1/48/96 kHz, determinism, zero allocations in `process`) iterate the registry, so new modules are covered automatically.
- **`confu-render`** measures: `spectrum` (exact bin-aligned harmonic analysis, FFT, audible-band aliasing), `loudness` (BS.1770-4 LUFS with gating), `report` (every ratchet metric). Tests are split: `tests/dsp_metrics.rs` holds spec requirements (e.g. filters match analog theory within 0.01 dB), `tests/golden.rs` fails if any metric in `tests/golden/metrics.json` gets worse. All metrics are lower-is-better. Measurements use N = 65536 with odd bins so test tones are exact in f32 and aliases never share a bin with a harmonic. Keep that when adding measurements.
- **`confu-engine`** runs an `EnginePatch` (`patch.rs`, JSON format documented there; `examples/beat.json` is the reference song). Slots in a `Vec<Option<Slot>>`, Kahn order, cycles read the previous block. While processing a slot it is `take()`n out of the vec so the others stay readable; keep that pattern instead of fighting the borrow checker. Sequencers write `events_out`; event cables deliver them the same block. Host control arrives as binary records (`protocol.rs`), applied between blocks. A patch with `carry` (`Engine::replace`) swaps the graph live, keeping the listed modules and the transport; `confu-doc` computes it (`Compiled::carry`, `EngineState::carried`), and `tests/blocks.rs` proves a live edit lands on a fresh load's sound bit-identically. Stereo out via `output: [slot, l, r]`.
- **Musical time** is anchored (`Transport::anchor_frame/anchor_tick`): never accumulate ticks per block, always convert through `tick_at`/`frame_of`. That is what makes renders bit-identical at any block size (`tests/engine.rs` checks it).
- **`confu-web`** exposes plain `extern "C"` functions (`confu_create/buffer/load_patch/apply/process/output_ptr/position/playing/signal/emitted_note_on/destroy`); the host writes patch JSON or control records into `confu_buffer` and calls `load_patch`/`apply`. Loading allocates and may grow memory, so JS re-creates typed-array views after it. **No `wasm-bindgen`**: its glue needs `TextDecoder`, which AudioWorklet scope lacks. Adding any WASM import breaks CI.

- **`confu-json`**: the strict JSON reader/writer every crate uses (`no_std`, zero deps; objects keep key order, numbers print like JS so documents round-trip). `confu_engine::json` re-exports it.
- **`confu-doc`** (`no_std` + `alloc`) owns v13 documents and stable block IDs; tracks carry automation (lanes and LFOs, `automation.rs`), compiled to the engine's tick-based modulation (`confu-engine/src/modulation.rs`). Arrangement sections can give each track its own pattern (`ArrangementRow::lanes`). Sequencer lanes can share a voice. Each voice, group and the master have editable inserts, each with a bypass that keeps its settings; voices can join groups (mixer buses A–D, each with inserts and a `confu.group` strip before the master); the master inserts sit between the bus (`confu.master`) and `confu.limiter`, which is always last. The mixer retains two shared returns. Melodic steps store notes in semitones from the track's root (any MIDI note; `rows` is only the display scale). A step may carry a chord (v13): up to five more notes; its engine record is 15 values, or 20 with a chord, so older fixtures keep their bytes. An instrument with `l` and `r` outputs (the poly) is wired to its mixer channel on both sides. `migrate` reads v1–v12, and `compile` assigns engine slots and wires the graph. An insert this build doesn't know loads as the doc-only `MISSING` stand-in (`Topology::missing` keeps its ID; no slot, no cables) and saves back unchanged. Command inverses give exact undo/redo. Tests cover legacy render parity, atomic edits, and undo for topology changes. The bridge is `targets/confu-doc-web`, exposed as `DocumentCore` in `app/src/document.ts`. It validates previews and emits binary records for live edits or a full patch for graph edits. Use `EngineHost.applyDocumentUpdate` and `EngineHost.monitor` to connect a view. GB-1 uses Svelte 5 and the Rust API. The frozen fixtures under `tests/doc/` pin older saves and their compiled audio.
- **Front-end stack (PLAN §2.5):** Svelte 5 + TypeScript + Vite with native controls and plain CSS tokens. Use Svelte 5 runes and event properties for component state and input. GB-1 starts with one performance instrument. Tools reveals a single producer panel beside the desktop device or above the phone dock.
- **`app/`:** `src/gb1/` renders the instrument. `store.ts` reads IndexedDB and imports old localStorage songs, `blocks/workspace.ts` serializes edits and audio updates, and `document.ts` bridges the Rust document. `engine.ts` and `worklet.ts` exchange control records and telemetry. Generate `src/descriptors.json` and the WASM files with `npm run engine`. Effect pedals wear printed faces: `src/gb1/pedals.ts` maps each effect module to its print in `src/gb1/design/pedals/` (an image in its own inks on every track; the track colour is on the knobs and screen light) and to its layout (`LAYOUTS`: a knob row or a right-side stack, the foot knob beside the footswitch, where the mix wears the blend cap, and an optional hero knob placed on a point of the print); `pedal.css` and `design/pedal-tokens.css` style the enclosure, board and cords. A new effect needs a print or falls back to the bare metal face. The app serves on port 5291.

## Invariants that are easy to break

- All transcendental math goes through `confu_dsp::math` (`libm`). Using `f32::sin`/`exp` from std breaks native/WASM bit-identity.
- Nothing in `process` may allocate. `realtime.rs` uses a thread-local counting allocator and will catch it.
- Smoothers snap to target below 1e-6 to avoid denormal tails; keep that behaviour in new smoothers.
- Engine crates aim for `libm` as their only dependency. Justify any new dependency in the PR.
- Changing a module's params or ports means bumping its descriptor `version` (document migrations will key on it).
- Changing the control record format means updating `protocol.rs`, `app/src/protocol.ts` and `tests/protocol/fixture.hex` together; tests on both sides compare against the fixture.
- Changing the song format or `compile` means: bump `VERSION` with a migration if stored songs change shape, verify the Rust fixture tests and the document WASM tests.
- Runtime state (play state, playhead, meters, selection) must never become part of the persisted document. Performance gestures count as runtime state: `confu.punch` gestures use live engine records and transient Svelte state. The song stores document parameters.
- UI frame budget (check with a 4× CPU slowdown, where the lag shows first): anything that changes every frame is one SVG `path`, a canvas, or a composited `transform`, never dozens of elements; key `$effect`s that measure layout or call the document core on primitives (`$derived(track?.id)`), since every edit makes new `song`/`track` objects; throttle sound previews that run module DSP (`SoundPreview.svelte`); no `mix-blend-mode` on large surfaces; a live widget inside a big panel gets its own layer (`transform: translateZ(0)`, not `will-change`, which keeps a stale raster scale on zoom). No `filter` (drop-shadow, blur) on anything that changes while you play; draw a glow as a soft stroke on the same path. A level that changes every frame drives `opacity` on a composited overlay, never a colour or a shadow. Pedals use `content-visibility: auto`, so an edit paints only the pedal it touches and off-screen pedals cost nothing. Printed art ships as SVG `<img>` (rasterised once, measured free); never inline it.
- Effects that rest bypassed must be bit-exact passthrough at rest and after release (`punch.rs` tests show how); the CPU test measures them under `WORST_PARAMS`, not defaults. The prototype booted into a phantom transport because `isPlaying` was saved.
