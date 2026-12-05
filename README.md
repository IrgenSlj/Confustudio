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

Early, and playable: **https://irgenslj.github.io/Confustudio/**

- **Engine:** measured DSP foundations, a slot graph with sample-accurate
  sequencing and automation, a 16-channel console with group buses, a
  true-peak limiter and Punch performance effects. Native and WASM renders
  are bit-identical.
- **Document (`confu-doc`):** song v12 in Rust, with stable block IDs,
  effect chains, groups, exact undo and redo, migrations from every earlier
  save, and song mode.
- **GB-1 in the browser:** a fixed groovebox with a touchscreen, pads, a
  performance strip (Fill, Repeat, Tape, Keep, an A↔B scene fader), a piano
  roll, an automation window, a mixer and a pedalboard. Live Rust telemetry
  draws the scope, meters and spectrum; sound graphics come from the
  engine's own DSP.
- **Pedals:** a compressor, a side-chain ducker, an eight-band matched EQ,
  an overdrive, a distortion and a tape/BBD echo, each measured for
  aliasing, CPU and bit-exact bypass.

[`docs/PLAN.md`](./docs/PLAN.md) has the roadmap and the status table. The old
JavaScript prototype is kept only at the git tag `prototype-final`.

The Song screen exports editable song JSON and renders an arrangement as
stereo WAV. View the [demo and stress projects](./docs/PLAN.md#browser-playback-fixtures)
for two importable examples.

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
| `docs/SYSTEMS.md`      | Signal and data flow of every subsystem                     |
| `crates/confu-dsp`     | `no_std` DSP: oscillators, filters, matched EQ, envelopes, oversampling, saturation, BBD |
| `crates/confu-sdk`     | The module contract: `Module` trait, descriptors, contexts  |
| `crates/confu-modules` | First-party modules, one file each, plus the registry       |
| `crates/confu-doc`     | Versioned songs, editable chains, commands, undo and compile |
| `crates/confu-engine`  | The engine: graph, events, transport, patches, protocol     |
| `crates/confu-render`  | Offline rendering, WAV I/O, measurement, quality suite      |
| `targets/confu-cli`    | `confu` command line                                        |
| `targets/confu-web`    | The engine as a WASM module for an AudioWorklet             |
| `targets/confu-doc-web` | Document WASM for the browser main thread                 |
| `app/`                 | The browser app: worklet host, document bridge, GB-1 (Svelte 5) |
| `examples/`            | Patch files (`beat.json` is the reference song)             |

The plan, architecture, quality bar and milestones are in
[`docs/PLAN.md`](./docs/PLAN.md). The decision to rebuild in Rust is recorded in
[`docs/adr/0002-rust-audio-platform.md`](./docs/adr/0002-rust-audio-platform.md).

## License

[Apache License 2.0](./LICENSE). See [NOTICE](./NOTICE).
