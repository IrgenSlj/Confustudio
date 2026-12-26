# CONFUstudio

[![License: MIT OR Apache-2.0](https://img.shields.io/badge/License-MIT_OR_Apache--2.0-blue.svg)](#license)

**An original, boutique studio in the browser.** Three instruments share
one chassis and one engine: **GB-1** (CONFUgroover), a groovebox in which
you write a whole track; **PL-1** (CONFUplayer), a DJ player; and **MX-1**
(CONFUmixer), a DJ mixer.

> **Work in progress: a preview, for testing only.** It keeps your song in
> this browser, and clearing the browser's data takes it: export the song to
> a file to be safe. Things change from day to day.

**Try the preview: https://irgenslj.github.io/Confustudio/next/** or open it
[as a demo that keeps nothing](https://irgenslj.github.io/Confustudio/next/?demo).

![GB-1 in its stage look, playing a bass pattern: the touchscreen with the sound's filter curve and three sliders, the performance strip with the scene fader, sixteen pads and the track keys](./docs/images/console.webp)

The preview is written in Rust, sound and screen alike. The first version
of GB-1, which does save songs, stays at the
[site's front page](https://irgenslj.github.io/Confustudio/) until the
preview can take its place.

## What works today

**GB-1, the groovebox**

- **Sequencer:** sixteen pads, up to 64 steps a pattern, and a length of its
  own for each track. A step can have its own timing, chance, condition,
  ratchet, accent, note length, chord and up to four locked sound controls.
- **Playing:** pads as chromatic keys or chords, in the song's scale; note
  repeat and arpeggiator; a stick for bends and effects; MIDI keyboards.
- **Recording:** what you play goes into the steps, repeats and arpeggios as
  you heard them, a control you turn becomes a curve, and one undo takes back
  the take.
- **Scenes:** sixteen of them, two on the A and B keys, with a fader between.
- **Arrangement:** patterns, songs and sections, each with its own time
  signature, and a piano roll.
- **Instruments:** a synthesized drum kit, a synth, **AcidLove** (acid bass),
  **MonoCeros** (three-oscillator mono), **PolyPragmon** (eight-voice poly
  with chorus), a modelled piano, modelled **Strings** (violin to
  bass, bowed or plucked) and a **Sampler** that records or loads a
  sound, cuts it and plays the pieces on the pads.
- **Pedals:** any number on a track, a group, a return or the master, among
  them **Partizan** (compressor), **RonaldDuck** (ducker), **Fabulous EQ**,
  **BadDog** (overdrive), **BatCat** (distortion), **Marsattacks** (echo) and
  **Panama Automatic** (autopan).
- **Mixer:** faders, equalizers, sends, returns, mutes and solos, with a
  loudness meter and a true-peak limiter, **FireFighter**, at the end.
- **Undo** for every edit of the song, step by step.
- **Saving:** the song and its undo stay in the browser by themselves. A song
  or a single track goes out and comes back as a `.confu` file, the whole song
  goes out as a WAV, and SHARE records the next bars of what you hear.

**PL-1, the player, and MX-1, the mixer,** are younger. Load a WAV on a player,
set cues and loops, turn the jog wheel and let it follow the tempo. Listen in
the headphones and fade it into what GB-1 plays, with the mixer's beat and
sound colour effects, or GB-1's pedals on SEND / RETURN.

![The decks view: GB-1, MX-1 and PL-1 side by side, GB-1 playing](./docs/images/decks.webp)

## Planned

- A sampler that plays a recording for each key, and MIDI clock.
- PL-1's key lock and the wave to touch, and playing SHARE's takes on it.

[Products](./docs/PRODUCTS.md) and the
[engineering review](./docs/ENGINEERING-REVIEW.md) say what comes when.

## How it is built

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
- [Protocols](./docs/PROTOCOLS.md): notes, MIDI, audio files, loudness and
  licences.
- [Control protocol](./docs/CONTROL-PROTOCOL.md): editing by every caller,
  the assistant included. [Touch](./docs/TOUCH.md): finger and navigation
  rules.
- [Instrument faces](./docs/INSTRUMENTS.md#faces),
  [instrument acoustics](./docs/INSTRUMENTS.md#acoustics-and-calibration),
  [sampler](./docs/SAMPLER.md), [tape lab](./docs/INSTRUMENTS.md#tape-bench) and
  [knob design](./docs/INSTRUMENTS.md#your-own-knob).

## License

Licensed under either of

- Apache License, Version 2.0 ([LICENSE-APACHE](LICENSE-APACHE))
- MIT license ([LICENSE-MIT](LICENSE-MIT))

at your option.

Unless you explicitly state otherwise, any contribution intentionally submitted for inclusion
in the work by you, as defined in the Apache-2.0 license, shall be dual licensed as above,
without any additional terms or conditions.
