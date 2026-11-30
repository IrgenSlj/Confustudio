# CLAUDE.md

This file provides guidance to Claude Code (claude.ai/code) when working with code in this repository.

## Orientation

CONFUstudio is a modular audio platform: a Rust realtime engine compiled to WASM (for an AudioWorklet) and to native (CLI, later plugins), with a document core, UI and "products" to be layered on top. **`docs/PLAN.md` is the single source of truth** for architecture, the module contract, the quality bar, milestones M0–M3 (done) and releases R1–R6 with acceptance criteria, and the status table. Read the status table before picking up work, and update it in the same change that moves a release. Direction: producer-level engineering and sound, a beginner-friendly interface, features designed by use (PLAN §1).

The repo was reset on 2026-11-29. The old JavaScript prototype lives only at the git tag `prototype-final`; read pieces with `git show prototype-final:<path>` (the porting map is PLAN.md §7). Don't resurrect prototype patterns: no session-handoff files, gate reviews, or feature-flagged dormant rewrites.

**Every session runs the loop:** a short research pass on how reference instruments solve the problem (principles go in the PR description), an original take with one or two options when the choice is taste, a result playable in the browser, and one idea that would make it feel more like a boutique instrument. Ask the owner before committing to identity-setting visuals (palette, type, layout model, device shape). Identity and the **Blocks** interaction model (tracks are towers of interlocking blocks; notch shape = signal kind; Rust decides what fits): PLAN §1 and ADR 0004. Where to start: the status table's "start here" row (PLAN §8).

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

- **`confu-dsp`** and **`confu-sdk`** are `no_std`, so code there physically can't allocate or do I/O. DSP primitives advance with `tick()`. Blocks: `osc` (table BLEP/BLAMP, 16-sample latency), `filter` (TPT `Svf`, `Ladder`), `env` (`Adsr`), `smooth` (`OnePole`, `LinearRamp`, `Smoother`), `oversample` (2×/4× half-band), `saturate`, `noise` (seeded `Rng`, white, pink). `build.rs` generates the BLEP/BLAMP and half-band tables with `libm` so they're identical on every machine.
- **`confu-sdk`** is the contract. A module = a `'static ModuleDescriptor` (id, version, kind, params with unit/range/curve/smoothing/labels, ports, and a `Block`: family, top/bottom `Notch`, big controls, pages) plus `prepare` (the only place to allocate), `reset(params)` (clear state, jump unsmoothed to params) and `process(&mut ProcessContext<'_, '_>)` (realtime). `ProcessContext` deliberately has two lifetimes, `'a` for the port arrays and `'io` for buffers, so hosts can reuse port arrays across blocks. Don't collapse them.
- **Blocks metadata** is checked by `blocks_are_well_formed` in `confu-modules`: notches must agree with the ports (audio → sound, instruments take events, sequencers emit them), controls and pages must name real params, each param on exactly one page. `confu_sdk::fits` is the only fit rule; `params.ts` mirrors it.
- **`confu-modules`**: one file per module (`osc`, `seq`, `synth`, `drums`, `mixer`, `master`, `delay`, `reverb`, `punch`). Register it in both `REGISTRY` and `create()`. Instruments use `confu_sdk::segments` to start notes on their exact sample. Drums map notes by semitone above C4 (0 kick … 4 clap). Instrument and bus levels were balanced with `confu render`'s per-slot peaks; check them after changing gain staging. The generic tests in `confu-modules` (descriptor sanity) and `confu-render/tests/{quality,realtime}.rs` (finite/DC/headroom at 44.1/48/96 kHz, determinism, zero allocations in `process`) iterate the registry, so new modules are covered automatically.
- **`confu-render`** measures: `spectrum` (exact bin-aligned harmonic analysis, FFT, audible-band aliasing), `loudness` (BS.1770-4 LUFS with gating), `report` (every ratchet metric). Tests are split: `tests/dsp_metrics.rs` holds spec requirements (e.g. filters match analog theory within 0.01 dB), `tests/golden.rs` fails if any metric in `tests/golden/metrics.json` gets worse. All metrics are lower-is-better. Measurements use N = 65536 with odd bins so test tones are exact in f32 and aliases never share a bin with a harmonic. Keep that when adding measurements.
- **`confu-engine`** runs an `EnginePatch` (`patch.rs`, JSON format documented there; `examples/beat.json` is the reference song). Slots in a `Vec<Option<Slot>>`, Kahn order, cycles read the previous block. While processing a slot it is `take()`n out of the vec so the others stay readable; keep that pattern instead of fighting the borrow checker. Sequencers write `events_out`; event cables deliver them the same block. Host control arrives as binary records (`protocol.rs`), applied between blocks. Stereo out via `output: [slot, l, r]`.
- **Musical time** is anchored (`Transport::anchor_frame/anchor_tick`): never accumulate ticks per block, always convert through `tick_at`/`frame_of`. That is what makes renders bit-identical at any block size (`tests/engine.rs` checks it).
- **`confu-web`** exposes plain `extern "C"` functions (`confu_create/buffer/load_patch/apply/process/output_ptr/position/peak/destroy`); the host writes patch JSON or control records into `confu_buffer` and calls `load_patch`/`apply`. Loading allocates and may grow memory, so JS re-creates typed-array views after it. **No `wasm-bindgen`**: its glue needs `TextDecoder`, which AudioWorklet scope lacks. Adding any WASM import breaks CI.

- **`confu-json`**: the strict JSON reader/writer every crate uses (`no_std`, zero deps; objects keep key order, numbers print like JS so documents round-trip). `confu_engine::json` re-exports it.
- **`confu-doc`** (`no_std` + `alloc`): the song document. `Song` (format v4, the app's IndexedDB JSON; fields private, read via accessors), `migrate` (v1/v2/v3 → v4 on the JSON value, one validating reader), `Scene` + `morph` (curve-aware interpolation between two scenes), `Command` (every edit is an assignment, so `apply` returns the exact inverse; `Batch` is atomic), `History` (undo/redo of command/inverse pairs, coalesces same-target edits within 800 ms, host passes the clock), `compile` (→ `EnginePatch`, fixed slot layout in `layout.rs`, to become per-track chains in R4 step 2), `EngineState`/`diff` (only the records that changed). `tests/properties.rs` runs seeded random edit sequences: exact undo/redo, failed commands change nothing, JSON round-trip, every song loads in the engine, and a diffed engine renders bit-identically to a freshly loaded one. `tests/fixtures.rs` pins Rust and the app's TS (`app/src/doc.test.ts`) to the same files in `tests/doc/`.
- **Front-end stack (PLAN §2.5, owner decision): Rust is the brain, the web is the skin.** Song logic (schema, migrations, commands, undo, compile) moves to a Rust crate `confu-doc` exposed as a second plain-`extern "C"` WASM module. The UI becomes Svelte 5 + TS + Vite at design handoff: **runes only, never Svelte 4 syntax** (`$state`, `$derived`, `$effect`, `$props`; no `export let`, `$:`, stores for local state, or `on:` directives). Plain CSS with token custom properties, no Tailwind or UI kit; DOM controls, Canvas 2D for meters/playhead in one rAF loop; one input map drives keyboard and pointer (act on `pointerdown`). Don't rewrite `main.ts` before the design arrives.
- **`app/`** (today): plain TypeScript. `engine.ts` (host: boots the worklet, batches control records per task), `worklet.ts` (audio thread), `protocol.ts` (encoder mirroring `protocol.rs`), `params.ts` (descriptor curves, labels, block types and `fits`, mirrors `descriptor.rs`), `song.ts` (the editable model, migrations and `compile()` to an `EnginePatch`, fixed slot layout), `sync.ts` (song → engine-state diff, so undo/song switches work while playing), `history.ts` (snapshot undo), `store.ts` (songs in IndexedDB), `ui.ts`, `main.ts` (the page, including the Perform strip: punch holds G/H, mutes/solos queued to the bar via `setParamAt`, scenes A/B with a crossfader). `song/sync/history` are interim TS until `confu-doc` replaces them. `src/descriptors.json` and `public/confu_web.wasm` are generated by `npm run engine`, never edited. Port 5291, because 5173 collides with other local projects' service workers.

## Invariants that are easy to break

- All transcendental math goes through `confu_dsp::math` (`libm`). Using `f32::sin`/`exp` from std breaks native/WASM bit-identity.
- Nothing in `process` may allocate. `realtime.rs` uses a thread-local counting allocator and will catch it.
- Smoothers snap to target below 1e-6 to avoid denormal tails; keep that behaviour in new smoothers.
- Engine crates aim for `libm` as their only dependency. Justify any new dependency in the PR.
- Changing a module's params or ports means bumping its descriptor `version` (document migrations will key on it).
- Changing the control record format means updating `protocol.rs`, `app/src/protocol.ts` and `tests/protocol/fixture.hex` together; tests on both sides compare against the fixture.
- Changing the song format or `compile` means: bump `VERSION` with a migration if stored songs change shape, regenerate `tests/doc/`, and keep `app/src/song.ts` passing `doc.test.ts` until the app uses `confu-doc`.
- Runtime state (play state, playhead, meters, selection) must never become part of the persisted document. Performance gestures count as runtime state: `confu.punch` values live in `main.ts`'s `perform` map and the engine, never in `song.params`.
- Effects that rest bypassed must be bit-exact passthrough at rest and after release (`punch.rs` tests show how); the CPU test measures them under `WORST_PARAMS`, not defaults. The prototype booted into a phantom transport because `isPlaying` was saved.
