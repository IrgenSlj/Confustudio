# CONFUstudio

[![License: Apache 2.0](https://img.shields.io/badge/License-Apache_2.0-blue.svg)](./LICENSE)

A modular audio platform: one realtime engine written in Rust, running in the
browser through WebAssembly and natively for tools and (later) plugins. Products
such as a groovebox or a single synth are built on top as curated sets of
modules.

Audio quality, realtime safety and determinism are measured, not described:
every module renders through a quality suite, `process` is tested to never
allocate, and the native and WASM builds produce bit-identical audio.

## Status

Early, and playable. The repository was reset on 2026-11-29 from a JavaScript
prototype (kept at the git tag `prototype-final`) to the architecture in
[`docs/PLAN.md`](./docs/PLAN.md). Done: M0 (native + WASM), M1 (measured DSP
foundations), M2 (engine: graph, sample-accurate sequencing, mixer, true-peak
limiter). The browser groovebox adds step locks, conditions, patterns, arrangement and
live performance controls. The Blocks backend supports editable chains,
versioned songs and a main-thread document WASM module. GB-1 opens to a
compact performance surface in Studio or Stage. The Tools key opens the
mixer, instrument, pedalboard, piano roll, and project controls one panel at
a time. On phones, the panels open above the fixed transport dock. Rust
migrates songs saved by earlier editors when they open in GB-1.

## Quick start

Requires [rustup](https://rustup.rs) (the pinned toolchain and WASM target
install from `rust-toolchain.toml`) and Node 20+.

**Play it in the browser:**

```bash
cd app && npm install && npm run dev     # then open http://localhost:5291
```

**Render and measure from the command line:**

```bash
cargo test --workspace                                                    # all tests
cargo run -p confu-cli --release -- render examples/beat.json --out beat.wav --seconds 16
cargo run -p confu-cli --release -- render --performance-demo --out performance.wav
cargo run -p confu-cli -- descriptors                                     # module descriptors as JSON
cargo run -p confu-cli --release -- measure                               # quality report and DSP metrics
cargo run -p confu-render --release --example m1_demo                     # A/B listening renders in target/demo/
```

## Layout

| Path                   | What                                                        |
| ---------------------- | ----------------------------------------------------------- |
| `crates/confu-dsp`     | `no_std` DSP building blocks: oscillators, smoothing, math  |
| `crates/confu-sdk`     | The module contract: `Module` trait, descriptors, contexts  |
| `crates/confu-modules` | First-party modules, one file each, plus the registry       |
| `crates/confu-doc`     | Versioned songs, editable chains, commands, undo and compile |
| `crates/confu-engine`  | The engine: graph, events, transport, patches, protocol     |
| `crates/confu-render`  | Offline rendering, WAV I/O, measurement, quality suite      |
| `targets/confu-cli`    | `confu` command line                                        |
| `targets/confu-web`    | The engine as a WASM module for an AudioWorklet             |
| `targets/confu-doc-web` | Document WASM for the browser main thread                 |
| `app/`                 | The browser app: worklet host, song model, UI               |
| `examples/`            | Patch files (`beat.json` is the reference song)             |

The plan, architecture, quality bar and milestones are in
[`docs/PLAN.md`](./docs/PLAN.md). The decision to rebuild in Rust is recorded in
[`docs/adr/0002-rust-audio-platform.md`](./docs/adr/0002-rust-audio-platform.md).

## License

[Apache License 2.0](./LICENSE). See [NOTICE](./NOTICE).
