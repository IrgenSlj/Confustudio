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

The repository was reset on 2026-11-29 from a JavaScript prototype (kept at
the git tag `prototype-final`) to the architecture in
[`docs/PLAN.md`](./docs/PLAN.md), whose status table is the source of truth.

- **Engine (M0–M2, done):** measured DSP foundations, a slot graph with
  sample-accurate sequencing, a 16-channel console mixer with a per-strip
  three-band EQ (sweepable shelves, adjustable mid width) and two sends, a true-peak limiter and Punch performance effects. Native
  and WASM renders are bit-identical.
- **Document (`confu-doc`):** song v11 in Rust, with stable block IDs,
  editable effect chains, track groups, exact undo and redo, migrations from every earlier
  save, and song mode (sections where each track plays its own pattern).
- **GB-1 in the browser (R1–R4):** a fixed retro device. It has transport, a
  joystick, a touchscreen with banked sliders, and a performance strip with
  tap tempo, swing, Fill, Repeat, Tape, Keep (recent stereo WAV capture), and
  an A↔B scene fader. The sequencer and piano roll support up to 64 steps per
  track. The middle area also houses the mixer, step-lock editor, and song
  arranger. Instrument and effect panels sit at the sides (drawers on phones).
  Live Rust telemetry drives the Main screen's bar and beat, playing and queued
  patterns, track activity, instrument scope, channel spectrum, and master
  meters. Touching a sound control draws its filter, envelope or drum voice
  from the engine's own DSP, with the synth's live cutoff sweeping over it. New songs have separate drum channels, and older shared kits
  retain their routing until split from the mixer.

**Next** (PLAN §4): the automation window with breakpoint curves and Rust
LFOs, plus the remaining touchscreen pages and their live graphics. After
that come the sampler (R5) and sound and character (R6).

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
| `crates/confu-dsp`     | `no_std` DSP: oscillators, filters, EQ, envelopes, oversampling |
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
