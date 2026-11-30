# CLAUDE.md

This file provides guidance to Claude Code (claude.ai/code) when working with code in this repository.

## Orientation

CONFUstudio is a modular audio platform: a Rust realtime engine compiled to WASM (for an AudioWorklet) and to native (CLI, later plugins), with a document core, UI and "products" to be layered on top. **`docs/PLAN.md` is the single source of truth** for architecture, the module contract, the quality bar, milestones (M0–M8) with acceptance commands, and the status table. Read the status table before picking up work, and update it in the same change that moves a milestone.

The repo was reset on 2026-11-29. The old JavaScript prototype lives only at the git tag `prototype-final`; read pieces with `git show prototype-final:<path>` (the porting map is PLAN.md §7). Don't resurrect prototype patterns: no session-handoff files, gate reviews, or feature-flagged dormant rewrites.

## Commands

```bash
cargo test --workspace                                   # everything
cargo test -p confu-dsp                                  # one crate
cargo test -p confu-render --test realtime               # one integration test file
cargo test -p confu-dsp smooth::tests::settles           # one test by name filter
cargo clippy --workspace --all-targets -- -D warnings    # CI fails on any warning
cargo fmt --all
cargo run -p confu-cli -- render --out /tmp/t.wav --freq 220 [--level 0.5 --seconds 2 --sample-rate 48000]
cargo run -p confu-cli -- descriptors                    # registry as JSON (the UI/schema contract)
cargo run -p confu-cli --release -- measure              # module report + every DSP metric
cargo run -p confu-cli --release -- measure --write-golden   # re-baseline tests/golden/metrics.json (only after a real improvement)
cargo run -p confu-render --release --example m1_demo    # listening A/B renders into target/demo/
cargo build -p confu-web --target wasm32-unknown-unknown --release
node scripts/check-wasm.mjs target/wasm32-unknown-unknown/release/confu_web.wasm target/tone.wav
```

The last step asserts the WASM module has **zero imports** and renders **bit-identical** samples to a native render at default params (`target/tone.wav` from `confu render --seconds 1 --out target/tone.wav`). CI (`.github/workflows/ci.yml`) runs exactly the commands above.

## Architecture

Crate dependencies flow one way: `confu-dsp` / `confu-sdk` → `confu-modules` → `confu-engine` → `confu-render` and the targets.

- **`confu-dsp`** and **`confu-sdk`** are `no_std`, so code there physically can't allocate or do I/O. DSP primitives advance with `tick()`. Blocks: `osc` (table BLEP/BLAMP, 16-sample latency), `filter` (TPT `Svf`, `Ladder`), `env` (`Adsr`), `smooth` (`OnePole`, `LinearRamp`, `Smoother`), `oversample` (2×/4× half-band), `saturate`, `noise` (seeded `Rng`, white, pink). `build.rs` generates the BLEP/BLAMP and half-band tables with `libm` so they're identical on every machine.
- **`confu-sdk`** is the contract. A module = a `'static ModuleDescriptor` (id, version, kind, params with unit/range/curve/smoothing, ports) plus `prepare` (the only place to allocate), `reset(params)` (clear state, jump unsmoothed to params) and `process(&mut ProcessContext<'_, '_>)` (realtime). `ProcessContext` deliberately has two lifetimes, `'a` for the port arrays and `'io` for buffers, so hosts can reuse port arrays across blocks. Don't collapse them.
- **`confu-modules`**: one file per module. Register it in both `REGISTRY` and `create()`. The generic tests in `confu-modules` (descriptor sanity) and `confu-render/tests/{quality,realtime}.rs` (finite/DC/headroom at 44.1/48/96 kHz, determinism, zero allocations in `process`) iterate the registry, so new modules are covered automatically.
- **`confu-render`** measures: `spectrum` (exact bin-aligned harmonic analysis, FFT, audible-band aliasing), `loudness` (BS.1770-4 LUFS with gating), `report` (every ratchet metric). Tests are split: `tests/dsp_metrics.rs` holds spec requirements (e.g. filters match analog theory within 0.01 dB), `tests/golden.rs` fails if any metric in `tests/golden/metrics.json` gets worse. All metrics are lower-is-better. Measurements use N = 65536 with odd bins so test tones are exact in f32 and aliases never share a bin with a harmonic. Keep that when adding measurements.
- **`confu-engine`** is M0-scope: a fixed single `confu.osc` chain, mono. The slot graph, transport/sequencer, event block-splitting, fixed arena allocator and ring-buffer protocol are M2 (PLAN §2.1–2.3).
- **`confu-web`** exposes plain `extern "C"` functions (`confu_create/process/output_ptr/set_param/reset/destroy`). **No `wasm-bindgen`**: its glue needs `TextDecoder`, which AudioWorklet scope lacks. Adding any WASM import breaks CI.

## Invariants that are easy to break

- All transcendental math goes through `confu_dsp::math` (`libm`). Using `f32::sin`/`exp` from std breaks native/WASM bit-identity.
- Nothing in `process` may allocate. `realtime.rs` uses a thread-local counting allocator and will catch it.
- Smoothers snap to target below 1e-6 to avoid denormal tails; keep that behaviour in new smoothers.
- Engine crates aim for `libm` as their only dependency. Justify any new dependency in the PR.
- Changing a module's params or ports means bumping its descriptor `version` (document migrations will key on it).
- Runtime state (play state, playhead, meters, selection) must never become part of the persisted document. The prototype booted into a phantom transport because `isPlaying` was saved.
