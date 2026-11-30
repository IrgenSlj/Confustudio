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

Early. The repository was reset on 2026-11-29 from a JavaScript prototype (kept
at the git tag `prototype-final`) to the architecture in
[`docs/PLAN.md`](./docs/PLAN.md). M0 (workspace, native + WASM) and M1 (DSP
foundations: band-limited oscillators, ZDF filters, envelopes, oversampled
saturation, LUFS, all measured) are complete. There is no browser app yet; that
arrives in M3.

## Quick start

Requires [rustup](https://rustup.rs). The pinned toolchain and the WASM target
install automatically from `rust-toolchain.toml`. Node 20+ is used only for the
WASM check script.

```bash
cargo test --workspace                       # all tests
cargo run -p confu-cli -- render --out tone.wav --freq 220
cargo run -p confu-cli -- descriptors        # module descriptors as JSON
cargo run -p confu-cli --release -- measure  # quality report and DSP metrics
cargo run -p confu-render --release --example m1_demo   # A/B listening renders in target/demo/
cargo build -p confu-web --target wasm32-unknown-unknown --release
node scripts/check-wasm.mjs target/wasm32-unknown-unknown/release/confu_web.wasm tone.wav
```

## Layout

| Path                   | What                                                        |
| ---------------------- | ----------------------------------------------------------- |
| `crates/confu-dsp`     | `no_std` DSP building blocks: oscillators, smoothing, math  |
| `crates/confu-sdk`     | The module contract: `Module` trait, descriptors, contexts  |
| `crates/confu-modules` | First-party modules, one file each, plus the registry       |
| `crates/confu-engine`  | The realtime engine                                         |
| `crates/confu-render`  | Offline rendering, WAV I/O, measurement, quality suite      |
| `targets/confu-cli`    | `confu` command line                                        |
| `targets/confu-web`    | The engine as a WASM module for an AudioWorklet             |

The plan, architecture, quality bar and milestones are in
[`docs/PLAN.md`](./docs/PLAN.md). The decision to rebuild in Rust is recorded in
[`docs/adr/0002-rust-audio-platform.md`](./docs/adr/0002-rust-audio-platform.md).

## License

[Apache License 2.0](./LICENSE). See [NOTICE](./NOTICE).
