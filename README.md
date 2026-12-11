# CONFUstudio

[![License: Apache 2.0](https://img.shields.io/badge/License-Apache_2.0-blue.svg)](./LICENSE)

**An original, boutique groovebox that runs in your browser.** You can write a
whole track in one small, opinionated instrument: drums, basses, leads and
chords from your own synths, a pedalboard of printed effect pedals, a console
mixer with group buses, a performance strip and an arrangement.

Underneath it is a realtime audio engine written in Rust. It runs in an
AudioWorklet through WebAssembly and natively for command-line tools. Its
Rust render path runs through DSP quality and allocation tests. CI
requires bit-identical native and WASM output on the reference fixtures.
Physical browser playback has its own acceptance procedure.

**Play it: https://irgenslj.github.io/Confustudio/**

GB-1 is in active development. The [session queue](./docs/PLAN.md#session-queue)
lists what comes next: recording what the arpeggiator played, CPU limits on
pedal chains, live tempo changes without artefacts, and delay compensation.

![GB-1: the touchscreen with the master EQ and meters, the performance strip, the mixer with a group bus, and the pedalboard](./docs/images/gb1.jpg)

## GB-1, the instrument

### Sequencer

- **Steps:** 16 patterns per track and up to 64 steps per pattern. Each
  track has its own length.
- **Per step:**
  - micro-timing, chance, trig conditions (fill, first, "2nd of 4" …) and
    ratchets;
  - per-note lengths, where a note longer than its step slides into the next;
  - accents;
  - sound locks: any parameter changed for one step, sample-exactly;
  - **chords**: up to six notes from one step, with 17 qualities on the step
    screen and chord entry from the chromatic pads.
- **Arrangement:** song mode, with per-track patterns in every section.
- **Automation:** lanes and LFOs for every track, and eight scenes with an
  A↔B morph fader.
- **Editing:** a piano roll for melodic tracks.

### Instruments

| Machine | What it is |
|---|---|
| **Drums** | A synthesized kit: kick, snare, hat, open hat, clap. |
| **Synth** | Eight voices, two oscillators each, a ladder filter, glide, bend and vibrato. |
| **AcidLove** | A bass voice into a zero-delay diode ladder. Accents charge a sweep that climbs with resonance, and overlapping notes slide. |
| **MonoCeros** | Three oscillators with footage ranges and six shapes, plus noise and a feedback loop that overdrives the mixer. Then a transistor ladder that self-oscillates in tune. Filter and loudness contours, glide, key priority, a modulation section (oscillator 3, contour, noise, LFO, sample-and-hold) and velocity. |
| **PolyPragmon** | Six voices, one digital-clock oscillator each (saw, pulse with PWM, sub, noise), into an OTA four-pole filter and a stereo bucket-brigade chorus (I, II, I+II). Poly, unison and mono modes, and an arpeggiator locked to the song that turns a chord step into a figure. |
| **Piano** | An eight-note modelled grand with velocity-dependent felt, stiff strings, a shared soundboard and a sustain pedal. |

The named instruments use playable faces in the left Instrument rack.
See the [face guide](./docs/INSTRUMENT-FACES.md) and the
[acoustic calibration plan](./docs/INSTRUMENT-ACOUSTICS.md).

### Pedals and mix

- **Pedals:** every voice, group and the master has an effect chain with a
  bypass footswitch. Each pedal wears its own printed face:
  - **Partizan**, a compressor with two regimes;
  - **RonaldDuck**, a ducker whose curve you draw, keyed by the beat or a
    track;
  - **Fabulous EQ**, eight analog-matched bands over a live spectrum;
  - **BadDog**, an overdrive;
  - **BatCat**, a distortion;
  - **Marsattacks**, a tape or bucket-brigade echo.
- **Mixer:** a 16-channel console, ten strips in view, with EQ, pan,
  level meters (peak hold, a latching clip light, a −18 dB reference
  mark), and mutes and solos quantized to the bar. It also has:
  - up to eight return channels, each with any pedal;
  - four group buses with their own inserts. A group's key opens its page,
    where you can rename it, fold it or delete it while its tracks stay.
- **Master:** ends in the **FireFighter** true-peak limiter. The master bar
  deletes the selected track, group or return. On the master it resets the
  mix to neutral while the music keeps playing; both are one undo away.
- **Bad audio stays out:** a pedal that produces broken audio switches off
  and flashes red. Turning it on again restores its last clean settings.
- **Performance strip:** Fill, Repeat, Tape stop, Keep (capture what you
  just played), a filter/crush pad, tap tempo and swing.

### Screen and workflow

- **The screen:** live engine telemetry drives a scope, meters, a spectrum,
  gain reduction and each sound's own filter and envelope curves.
- **Undo:** exact undo and redo for every edit.
- **Saving:** songs autosave to the browser (IndexedDB). Every older save
  migrates forward.
- **Interchange:** export and import song files, and render the arrangement to a
  24-bit stereo WAV.
- **Presets:** sound presets with import and export, and a knob-cap library
  where you can [design your own cap](./docs/KNOB-DESIGN.md).
- **Notices:** messages pop up over the device. They go after a few
  seconds, when the problem clears, or with a tap.
- **Layouts:** phone and desktop, keyboard reachable. Hold any track key to
  drag it; hold a group key to move the whole group.

## Engineering

- **Measured DSP:**
  - band-limited oscillators with audible aliasing ≤ −107 dB up to 8 kHz;
  - SVF and ladder filters within 0.01 dB of analog theory;
  - diode and OTA ladders matching their linear models (golden error
    0.0000 dB);
  - half-band oversampling flat to 0.0013 dB;
  - BS.1770 loudness that passes the EBU test cases.
- **Ratchet metrics:** `tests/golden/metrics.json` holds every DSP metric
  (aliasing, model errors, chorus mono compatibility …). CI fails if any of
  them gets worse.
- **Realtime safety and cost:** a counting allocator proves that `process`
  never allocates. Every module has a CPU budget, measured under worst-case
  parameters (the polysynth: 3.3% of a core for six voices and the chorus).
- **Determinism:**
  - Musical time is anchored, never accumulated, so renders are
    bit-identical at any block size.
  - All transcendental math goes through `libm`.
  - CI renders the reference patches natively and in WASM and requires
    identical bits.
- **The song lives in Rust.** `confu-doc` owns v13 songs and v15 sampler projects.
  It handles migrations from v1, commands with exact inverses, compiling to
  an engine patch, and live graph edits. Those edits keep the surviving
  modules' state and land bit-identically on a fresh load.
- **Zero-import WASM:** plain `extern "C"` exports, with no `wasm-bindgen`
  glue in the AudioWorklet.

## Quick start

Requires [rustup](https://rustup.rs) (the pinned toolchain and WASM target
install from `rust-toolchain.toml`) and Node 20+.

```bash
cd app && npm install && npm run dev     # builds the engine, serves http://localhost:5291
```

Render and measure from the command line:

```bash
cargo test --workspace                                                     # everything
cargo run -p confu-cli --release -- render examples/beat.json --seconds 16 --out beat.wav
cargo run -p confu-cli --release -- render examples/poly.json --seconds 11 --out poly.wav
cargo run -p confu-cli --release -- render song.json --seconds 30 --out song.wav   # a song saved by the app
cargo run -p confu-cli --release -- render --performance-demo --out performance.wav
cargo run -p confu-cli --release -- measure                                # quality report and DSP metrics
cargo run -p confu-cli -- descriptors                                      # module descriptors as JSON
```

CI checks native and WASM parity for `beat.json`, the AcidLove, MonoCeros,
PolyPragmon and Piano reference patches, and both importable GB-1 songs.
Use [GB-1 demo](./examples/gb1-demo.confu-song.json) for the two-minute
arrangement and [GB-1 stress](./examples/gb1-stress.confu-song.json) for
live editing and playback checks.

For external notes, enable MIDI input in Settings and select a track. To use
a WAV, add a Sampler track, open its instrument panel, and choose Load WAV.
Export song includes the PCM when the song uses samples.

## Layout

| Path | What |
|---|---|
| `crates/confu-dsp` | `no_std` DSP: oscillators, filters (SVF, ladder, transistor, diode, OTA), matched EQ, envelopes, oversampling, ADAA saturation, bucket-brigade lines and chorus, voice allocation |
| `crates/confu-sdk` | The module contract: `Module`, descriptors, Blocks metadata, events, transport |
| `crates/confu-modules` | First-party modules, one file each, plus the registry |
| `crates/confu-engine` | Slot graph, events, anchored transport, modulation, patches, protocol |
| `crates/confu-doc` | The song document: schema, migrations, commands and undo, compile, diff |
| `crates/confu-json` | Strict `no_std` JSON shared by every crate |
| `crates/confu-render` | Offline rendering, WAV I/O, measurement, quality and CPU suites |
| `targets/confu-cli` | The `confu` command line |
| `targets/confu-web` | The engine as WASM for the AudioWorklet |
| `targets/confu-doc-web` | The document core as WASM for the main thread |
| `app/` | The browser app: worklet host, document bridge, GB-1 (Svelte 5) |
| `examples/` | Reference patches and songs |

## Documentation

- [Plan](./docs/PLAN.md) holds the session queue, release order, engineering
  priorities and acceptance.
- [Browser audio](./docs/BROWSER-AUDIO.md) covers callback measurements,
  browser traces and physical-device capture.
- [Systems](./docs/SYSTEMS.md) documents signal flow and browser wiring.
- [Instrument faces](./docs/INSTRUMENT-FACES.md) covers the integrated rack.
  [Instrument acoustics](./docs/INSTRUMENT-ACOUSTICS.md) covers calibration.
- [Sampler](./docs/SAMPLER.md) covers WAV playback, portable projects and the remaining R5 work.
- [Platform](./docs/PLATFORM.md) holds the Rust architecture, the product
  range, studio and DJ I/O, files and the open library.
  [Control protocol](./docs/CONTROL-PROTOCOL.md) specifies editing by every
  caller, the assistant included. [Touch](./docs/TOUCH.md) sets the finger
  and navigation rules.
- [Architecture decisions](./docs/adr/) record the platform and interaction
  choices. The JavaScript prototype is archived at the git tag `prototype-final`.

## License

[Apache License 2.0](./LICENSE). See [NOTICE](./NOTICE).
