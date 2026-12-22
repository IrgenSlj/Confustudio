# CONFUstudio

[![License: MIT OR Apache-2.0](https://img.shields.io/badge/License-MIT_OR_Apache--2.0-blue.svg)](#license)

**An original, boutique studio.** Three instruments share one chassis and
one engine: **GB-1** (CONFUgroover), a groovebox in which you write a whole
track, with drums, basses, leads and chords from your own synths, a
pedalboard of printed effect pedals, a console mixer with group buses, a
performance strip and an arrangement; **PL-1** (CONFUplayer), a DJ player;
and **MX-1** (CONFUmixer), a DJ mixer. Make it on GB-1, play it on PL-1,
mix it on MX-1.

**Play it: https://irgenslj.github.io/Confustudio/**

The site serves the first version of GB-1 (Rust engine in an AudioWorklet,
Svelte interface), kept on the `legacy` branch and the `legacy-final` tag.
This branch builds the studio in Rust with an egui interface for web and
native hosts. The [engineering review](./docs/ENGINEERING-REVIEW.md)
explains the remaining work, how to test the sound and how the new app
takes over. The [full-track playtest](https://irgenslj.github.io/Confustudio/next/?demo=full) opens a five-section arrangement in song mode.

![GB-1: the touchscreen with the master EQ and meters, the performance strip, the mixer with a group bus, and the pedalboard](./docs/images/gb1.jpg)

## GB-1, the groovebox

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

### Pedals and mix

- **Pedals:** every voice, group and the master has an effect chain with a
  bypass footswitch. Each pedal wears its own printed face:
  - **Partizan**, a compressor with two regimes;
  - **RonaldDuck**, a ducker whose curve you draw, keyed by the beat, a
    track or a return;
  - **Fabulous EQ**, eight analog-matched bands over a live spectrum;
  - **BadDog**, an overdrive;
  - **BatCat**, a distortion;
  - **Marsattacks**, a tape or bucket-brigade echo.
- **Mixer:** a 16-channel console, nine strips in view, with EQ, pan,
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
- **Performance strip:** Fill, Repeat, Tape stop, Share (capture what you
  just played and send it on), a filter/crush pad, tap tempo and swing.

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

## PL-1, the player, and MX-1, the mixer

**PL-1** (CONFUplayer) is a DJ player built on the sampler and the
engine. **MX-1** (CONFUmixer) is a DJ mixer with one to four channels,
built from GB-1's mixer parts. Their faces and controls are built; their
sound comes next, every control starting at rest, so a take recorded on
GB-1 plays on PL-1 and mixes on MX-1 straight away. Their own parts are in
[PL-1](./docs/PL-1.md) and [MX-1](./docs/MX-1.md).

## The studio

The three share one chassis, one engine and one recipe
([Products](./docs/PRODUCTS.md)). The studio opens on GB-1; the bar above
the device is a row of tabs: one brings up PL-1 or MX-1, **+** adds a
deck and **×** takes one away after asking, up to
four GB-1s and PL-1s, each on a channel of MX-1. Two views:
- **Console.** One device fills the screen. Built.
- **Setup.** The whole set side by side; the first zoom shows one console
  with its neighbours half in view, and the bar scrolls between them. Next.

![Set-ups. A: GB-1 with a one-channel MX-1 beside it. B: GB-1 left, PL-1 right, a two-channel MX-1 in the middle. C: two PL-1s around a four-channel MX-1, each switching between two decks](./docs/images/set-ups.webp)

## How the rewrite works

- `rewrite/ledger.json` lists every behaviour: kept, changed, dropped or
  new, with its milestone and the check that proves it. A row passes only
  when its check runs green.
- The current specs, tests, measurements and listening checks guide changes.
  The [oracle](./docs/ARCHITECTURE.md#g-quality-and-tooling) detects unexpected
  changes to selected outputs. After the site switch the new app supplies
  the reference outputs.
- Follow [the development loop](./CONTRIBUTING.md#the-loop) to ship related
  ready rows together with a test for each behaviour.

```bash
cargo xtask status              # milestone, progress, next rows, open questions
cargo xtask check               # the local gate; CI adds deny, oracle, ledger verify
cargo xtask ledger pass <id>... # run each distinct check once for these rows
cargo xtask oracle diff all     # check the current app against expected outputs
```

Requires [rustup](https://rustup.rs); the pinned toolchain installs from
`rust-toolchain.toml`. To run the first version locally:
`git worktree add ../confu-legacy legacy-final`, then
`cd ../confu-legacy/app && npm install && npm run dev`.

## Layout

| Path | What |
|---|---|
| `crates/` | The Rust crates, added as they are ported ([layers](./docs/PLATFORM.md#crate-layers)) |
| `xtask/` | The rewrite's tooling: checks, ledger, oracle, layers |
| `rewrite/` | The ledger and the current milestone |
| `tests/oracle/` | Reference hashes, recorded differences and face measurements |
| `tests/legacy/` | Legacy song fixtures and DSP golden metrics |
| `tests/protocol/` | Worklet message fixture shared by the engine and its host |
| `assets/` | Fonts, caps, faces, pedals, icons and tokens |
| `examples/` | Reference patches and songs |

## Documentation

- [Architecture](./docs/ARCHITECTURE.md): the patterns, the crates and the
  milestones of the rewrite.
- [Platform](./docs/PLATFORM.md): the product range, studio and DJ I/O,
  files and the open library.
- [Products](./docs/PRODUCTS.md): the range, the recipe every product
  follows, the studio's views, the set and the loop from GB-1's takes to
  the mixer; [PL-1](./docs/PL-1.md) and [MX-1](./docs/MX-1.md) for what is
  their own.
- [Control protocol](./docs/CONTROL-PROTOCOL.md): editing by every caller,
  the assistant included. [Touch](./docs/TOUCH.md): finger and navigation
  rules.
- [Instrument faces](./docs/INSTRUMENT-FACES.md),
  [instrument acoustics](./docs/INSTRUMENT-ACOUSTICS.md),
  [sampler](./docs/SAMPLER.md), [tape lab](./docs/TAPE-LAB.md) and
  [knob design](./docs/KNOB-DESIGN.md).

## License

Licensed under either of

- Apache License, Version 2.0 ([LICENSE-APACHE](LICENSE-APACHE))
- MIT license ([LICENSE-MIT](LICENSE-MIT))

at your option.

Unless you explicitly state otherwise, any contribution intentionally submitted for inclusion
in the work by you, as defined in the Apache-2.0 license, shall be dual licensed as above,
without any additional terms or conditions.
