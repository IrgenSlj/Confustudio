# Brief: faces for the three synthesizers

This is a working prompt for a Claude Code session in this repository. It
asks for the playable panels ("faces") of GB-1's three synthesizers, and
for the few sound-engine controls the panels need that don't exist yet.

The three instruments already exist or are specified as engine modules:

| Working ID | What it is | State |
|---|---|---|
| `confu.acid` | Monophonic bass voice: diode ladder, accent and slide | Built (`crates/confu-modules/src/acid.rs`) |
| `confu.mono` | Three-oscillator monosynth into a transistor ladder | Built (`crates/confu-modules/src/mono.rs`) |
| `confu.poly` | Six-voice polysynth, one oscillator per voice, stereo chorus | Built (`crates/confu-modules/src/poly.rs`) |

Each face carries its name on a removable title decal, the same way the pedals do.

---

## Implementation

Direction C is implemented in GB-1. Open a synth from the Instrument
panel to play back and edit it at native size. The face names are
**AcidLove Bass synth**, **MonoCeros Mono synth**, and
**PolyPragmon Polyphonic synth**. The module IDs and short track defaults
remain the durable identifiers and compact labels.

The face follows descriptor sections. A wide sheet shows section spreads
and a phone shows one swipeable card at a time. Hold a step while turning a
control, or select it and edit one-handed. Done exits lock editing.
AcidLove's Accent Note switch writes the selected step's accent flag in this mode,
matching the sequencer. Factory and user presets use the same commands as
the workbench. The oscillator, envelope and filter descriptions below are
the original design brief.

In headless Chrome at 4× CPU slowdown, a playing pattern and repeated knob
drags at 1180 × 820 and 390 × 844 gave a 95th-percentile animation frame
interval of 16.8 ms or less. Two simultaneous emulated touch points also
wrote an AcidLove step lock. Physical-device audio continuity and the
owner's listening pass remain open.

## 0. Ground rules (read before anything else)

1. **Originality.** Each face is an original instrument. It keeps the
   working method of a classic circuit family: signal flow left to right,
   a control for every musically important stage, and nothing hidden
   behind menus. It copies no product's look. Don't reproduce any of these
   recognisable panel styles:
   - wooden end cheeks around a black brushed panel with orange and blue
     rocker switches;
   - a long silver-grey strip with knurled silver caps in a single row;
   - a dark grey panel under red section-title bars, with white, blue and
     yellow square buttons topped by red LEDs.

   Don't copy proprietary legends, typefaces or logos. Never name a real
   brand, product or model in code, comments, commit messages, PRs or
   assets. Generic circuit terms (ladder, diode, OTA, bucket-brigade,
   footage, sub-oscillator) are fine. Reference notes go only in the
   gitignored `.research/`.
2. **Identity needs the owner.** Palette, type, layout model and device
   shape are owner decisions (CLAUDE.md). Phase 1 below ends in mockups
   and a question. Build nothing visual until the owner chooses.
3. **Read first:**
   - `CLAUDE.md`;
   - `docs/PLAN.md` §1 (identity, Blocks), §2.5 (front-end stack), and the
     §9 "Instruments" section;
   - `docs/SYSTEMS.md` §5b (acid) and §5c (mono);
   - `app/src/gb1/InstrumentPanel.svelte`, `controls.ts`,
     `Control.svelte`, `pedals.ts`, `pedal.css`,
     `design/tokens.css` and `design/pedal-tokens.css`;
   - the pedal prints in `app/src/gb1/design/pedals/`.

   The pedals already solve "a printed face with live controls on it". The
   synth faces should reuse that machinery, not invent a second one.
4. **Engine contract.** Every control is a real param of the module's
   descriptor, so presets, locks, automation, undo and MIDI learn all work
   unchanged.
   - Adding or changing params bumps the descriptor `version`.
   - New params default to the current sound. Existing songs must render
     bit-identically, and the golden and fixture tests prove it.
   - Every param sits on exactly one Block page. The face's sections *are*
     the pages: same names, same order, same members.
5. **Frame budget** (CLAUDE.md "Invariants").
   - Printed art ships as an SVG `<img>`, rasterised once. Never inline it.
   - Only the controls are live elements.
   - Use no `filter` or `mix-blend-mode` on anything that moves.
   - A value that changes every frame drives a composited `transform` or
     `opacity`.
   - Faces use `content-visibility: auto`.
   - Check with a 4× CPU slowdown in Chrome while a pattern plays and a
     knob is dragged.
6. **Accessibility.** Each control stays a native-semantics slider or
   switch with its param's name. Existing e2e tests address knobs by
   accessible name (`Emphasis`, `Loop`, `Glide`, `Accent`, `Env Mod`, …),
   so keep those names. Keyboard, wheel and fine-drag behaviour come from
   `Control.svelte`.

---

## 1. Phase 1: mockups and the owner's choice

Produce two visual directions for the shared face system. Show each
direction on all three instruments, at desktop panel width and at phone
width. Make static mockups (HTML or SVG, published as one private page)
and use the real param names and counts from §3–§5.

Each direction must answer:

- **Material and print.** Choose the faceplate material and how legends,
  scales and section rules are printed. It must sit inside the existing
  CONFUstudio palette (milk, grey, ink, marine, green, orange) and the
  Confu and dot type. The track colour appears only where the pedals use
  it: knob indicators and lights.
- **Control vocabulary.** Specify the knob sizes (hero, standard, trim),
  the switches (2- and 3-position, rotary selector for footage and
  waveform), and whether the polysynth uses short vertical faders. The
  first direction keeps knobs everywhere. The second gives the poly
  faders and the monos knobs.
- **Signal-flow line.** A single printed line threads the sections in the
  order the sound travels, so a beginner can read the patch.
- **Phone reflow.** Each section becomes a card the width of the phone,
  swiped horizontally in signal-flow order with the section name as the
  tab. Nothing shrinks below a 44 px touch target.
- **Live readout.** Each face gets at most one live element: the
  instrument's filter or envelope curve, served by the existing
  `soundPreview` and `SoundPreview.svelte`. Say where it sits.

End phase 1 by asking the owner which direction to build, then stop.

---

## 2. Phase 2: the shared face system

Build one component, `InstrumentFace.svelte`, plus a layout table,
`faces.ts`, modelled on `pedals.ts`.

- **Face entry.** A face is a printed SVG (`design/faces/<module>.svg`).
  Its layout entry lists sections. Each section lists controls by param
  ID, with a kind (`knob`, `hero`, `trim`, `switch2`, `switch3`,
  `selector`, `fader`) and a position given as a fraction of the print.
- **Desktop.** The panel shows the whole face at its native aspect ratio.
- **Phone.** The panel shows one section card at a time.
- **Fallback.** The generic knob groups in `InstrumentPanel.svelte` stay
  for instruments without a face (`confu.synth`).
- **Unchanged parts.** The machine picker, presets bar, the device
  screen's eight big controls (`Block.controls`) and the step and lock
  gestures stay as they are. Holding a step and turning a face control
  must still write a lock.

Build the acid face first, since it is the smallest, and use it to prove
the system on desktop and phone. Then build the mono face. The poly face
lands with the poly's engine (§5).

Each face PR needs:

- an e2e test that adds the instrument, finds every section's controls by
  name, turns one, and keeps it through a reload;
- screenshots at desktop and phone widths;
- a 4× slowdown check with a short note of the result;
- a grep over the diff for brand and product names, which must come back
  empty.

---

## 3. The acid bass face (`confu.acid`)

**What the archetype does.** A one-oscillator bass instrument where
the performance happens on five or six knobs while the pattern runs. The
player rides cutoff and envelope modulation with one hand. Accent and
slide come from the pattern, not from the panel.

**Adaptation.** A single long, low strip, the slimmest of the three faces,
with one row of equal knobs in signal order. Tempo, pattern and mode
controls are left out because GB-1's sequencer plays the part.

| Section (= Block page) | Controls, left to right | Param |
|---|---|---|
| Voice | Waveform (2-position switch: saw / square) | `waveform` |
| | Tuning (±12 semitones, centre detent) | `tuning` |
| | Slide time | `slide` |
| Filter | **Cutoff** (hero) | `cutoff` |
| | Resonance | `resonance` |
| | Env Mod | `env_mod` |
| | Decay | `decay` |
| Accent | Accent (amount) | `accent` |
| | Accent Note (a lamp, not a control: lights when the current step is accented) | `accented` |
| Output | Volume | `level` |

The current descriptor pages are Voice / Filter / Accent, with `level` on
Voice. Re-page so Output exists, or keep Volume at the end of Voice.
Choose one and keep pages and face identical.

**Live readout.** The filter curve with the accent sweep's charge drawn as
a second, brighter curve, from `acid::filter_response_db`.

**Engine changes.** None.

---

## 4. The monosynth face (`confu.mono`)

**What the archetype does.** The classic three-oscillator monosynth. Five
sections run left to right:

1. performance controls (tune, glide, modulation mix);
2. three oscillators (footage, waveform, and detune on the second and
   third);
3. a mixer with a level for each source, noise, and a feedback input that
   overdrives the filter;
4. modifiers (a 24 dB ladder with emphasis, contour amount and keyboard
   tracking, then two contour generators with attack, decay and sustain);
5. output.

A strip below holds modulation routing, key mode, an LFO and velocity
response.

**Adaptation.** The same five sections, plus a slim control strip
underneath for the modulation and key controls a modern player expects.
Params marked **new** needed the engine work in §4.1, which has landed (descriptor v2); the pages already match these sections.

| Section | Control | Kind | Param |
|---|---|---|---|
| Controllers | Glide | knob | `glide` |
| | Mod Mix (A ↔ B) | knob | `mod_mix` |
| | Mod Amount | knob | `mod_amount` |
| Oscillators | Osc 1 Range (Lo, 32′ … 2′) | selector | `osc1_range` |
| | Osc 1 Wave (6 shapes, drawn as icons) | selector | `osc1_wave` |
| | Osc 2 Range / Tune (±7 st) / Wave | selector, knob, selector | `osc2_range`, `osc2_tune`, `osc2_wave` |
| | Osc 3 Range / Tune / Wave | selector, knob, selector | `osc3_range`, `osc3_tune`, `osc3_wave` |
| | Osc 3 Keys (off = an audio-rate LFO) | switch2 | `osc3_keys` |
| | Drift | trim | `drift` |
| Mixer | Osc 1 / Osc 2 / Osc 3 levels | knob ×3 | `osc1_level`, `osc2_level`, `osc3_level` |
| | Noise level + White/Pink | knob, switch2 | `noise_level`, `noise_color` |
| | Loop (feedback into the mixer, with an overload lamp) | knob | `loop` |
| Modifiers: filter | **Cutoff** (hero) | hero | `cutoff` |
| | Emphasis | knob | `emphasis` |
| | Contour amount | knob | `contour` |
| | Key Track (Off, ⅓, ⅔, Full) | selector | `key_track` |
| | Mod → Filter | switch2 | `mod_filter` |
| | Attack / Decay / Sustain | knob ×3 | `f_attack`, `f_decay`, `f_sustain` |
| Modifiers: loudness | Attack / Decay / Sustain | knob ×3 | `a_attack`, `a_decay`, `a_sustain` |
| | Decay as release | switch2 | `decay_release` |
| Output | Volume | knob | `level` |
| Strip | Mod → Pitch (oscillators 1 and 2) | switch2 | `mod_osc` |
| | Source A: Osc 3 / Filter contour | switch2 | `mod_a` |
| | Source B: Noise / LFO / Sample-and-hold | switch3 | `mod_b` |
| | LFO rate, LFO shape (triangle / square), LFO sync (Free or a note division: 1 bar … 1/16, triplets) | knob, switch2, selector | `lfo_rate`, `lfo_shape`, `lfo_sync` |
| | Key priority (Low / Last / High) | switch3 | `priority` |
| | Retrigger (Legato / Retrig) | switch2 | `retrigger` |
| | Velocity → Cutoff / Contour / Loudness | trim ×3 | `vel_cutoff`, `vel_contour`, `vel_loudness` |
| | Bend (spring-back wheel) and Bend range (1–12 st) | wheel, selector | `bend`, `bend_range` |

Pages become Controllers, Oscillators, Mixer, Filter, Loudness, Output
and Strip, matching the face. The current six pages are regrouped.

**Live readout.** The filter curve (`mono::filter_response_db`) above
Modifiers. The overload lamp on Loop is driven by a per-block peak the
module already computes, or adds as telemetry.

### 4.1 Engine work the face needs (landed 2026-12-05, descriptor v2)

The descriptor goes from v1 to v2. Defaults reproduce today's sound
exactly.

- **`mod_a`** (0 = Osc 3, 1 = filter contour): the A side of `mod_mix`.
- **`mod_b`** (0 = Noise, 1 = LFO, 2 = sample-and-hold of the LFO clock
  over noise): the B side.
- **The LFO.** Rate 0.05–50 Hz, or note divisions when synced, read from
  the transport's anchored clock (`tick_at`) so renders stay identical at
  any block size. Shape is triangle or square. It is one LFO per voice,
  free-running, and resets on transport restart.
- **`retrigger`** (0 = legato, today's single trigger; 1 = every new key
  restarts both contours).
- **`vel_*`** (0–1, default 0): velocity scales cutoff (± up to 2
  octaves), contour amount and loudness. Zero is exactly today's
  behaviour.
- **`bend_range`**: the module gains a `bend` param (±1) scaled by
  `bend_range` semitones, smoothed like the synth's bend.

Tests:

- each new path at its extremes;
- an LFO sync test at two block sizes;
- velocity off is bit-identical to v1;
- the golden metrics and the CPU budget re-measured (`WORST_PARAMS`
  updated).

SYSTEMS §5c is redrawn in the same change.

---

## 5. The polysynth face (`confu.poly`)

**What the archetype does.** A six-voice polysynth built for chords and
pads.

- Each voice has one stable digital-clock oscillator: saw and pulse
  switch on independently, plus a sub-oscillator one octave down and
  noise. Pulse width can be manual or modulated by the LFO or the
  envelope.
- A shared four-position high-pass, one position a low boost.
- A resonant four-pole low-pass with envelope (switchable polarity), LFO
  and keyboard amounts.
- An amplifier driven by the envelope or a plain gate.
- One ADSR, and a triangle LFO with a delay.
- A stereo bucket-brigade chorus with modes I, II and I+II, which is half
  the sound.
- An arpeggiator: up, down, up-and-down and random, over 1–4 octaves.
- Voice modes: poly, unison with detune, and mono with portamento.

**Adaptation.** The face has two tiers. The upper tier is the voice, read
left to right: LFO, Oscillator, High-pass, Filter, Amp, Envelope. The
lower tier is performance: Voice mode, Arpeggio, Chorus, Bender, Output.
Delay and reverb are **not** part of this instrument. GB-1 already has
them as pedals (owner rule: no duplicate effects).

| Section | Control | Kind | Param |
|---|---|---|---|
| LFO | Rate | fader/knob | `lfo_rate` |
| | Delay | fader/knob | `lfo_delay` |
| | Sync to tempo | switch2 | `lfo_sync` |
| Oscillator | Range 16′ / 8′ / 4′ | switch3 | `range` |
| | LFO → pitch | fader/knob | `osc_lfo` |
| | Pulse width | fader/knob | `pw` |
| | PWM source (LFO / Manual / Envelope) | switch3 | `pwm_source` |
| | Pulse on, Saw on | switch2 ×2 | `pulse`, `saw` |
| | Sub level | fader/knob | `sub` |
| | Noise level | fader/knob | `noise` |
| High-pass | Position 0 (low boost), 1, 2, 3 | selector | `hpf` |
| Filter | **Cutoff** (hero) | hero | `cutoff` |
| | Resonance | fader/knob | `resonance` |
| | Env polarity (+ / −) | switch2 | `env_polarity` |
| | Env amount / LFO amount / Key track | fader/knob ×3 | `env_amount`, `filter_lfo`, `key_track` |
| | Velocity → cutoff | trim | `vel_cutoff` |
| Amp | Envelope / Gate | switch2 | `amp_mode` |
| | Level | fader/knob | `amp_level` |
| | Velocity → level | trim | `vel_amp` |
| Envelope | A / D / S / R | fader/knob ×4 | `attack`, `decay`, `sustain`, `release` |
| Voice | Mode (Poly / Unison / Mono) | switch3 | `voice_mode` |
| | Unison detune | knob | `detune` |
| | Portamento | knob | `glide` |
| Arpeggio | Mode (Off / Up / Down / Up-Down / Random) | selector | `arp` |
| | Range 1–4 octaves | selector | `arp_range` |
| | Rate (1/4, 1/8, 1/8T, 1/16, 1/16T, 1/32, tempo-locked) | selector | `arp_rate` |
| | Hold (latch the last chord through rests) | switch2 | `arp_hold` |
| Chorus | Off / I / II / I+II | selector | `chorus` |
| Bender | Bend → pitch range, Bend → filter | trim ×2 | `bend_range`, `bend_filter` |
| Output | Volume | knob | `level` |

**Why the arpeggiator belongs here.** Song v13 gives every step a chord.
A chord step plus the arpeggio turns one step into a figure that follows
the song's tempo: a broken-chord phrase from a single pad.
- The arpeggio reads the notes the instrument holds. Its clock comes from
  the transport's anchored ticks, never accumulated, so renders stay
  bit-identical at any block size.
- Hold keeps the last chord until the next one starts.

**Live readout.** The filter curve, plus the chorus mode drawn as two
antiphase sweep lines that move only while the transport plays (one SVG
path, composited).

The poly's engine work (the PLAN §9 spec plus the arpeggio, voice modes,
velocity and bender above) landed on 2026-12-05 (`confu.poly`, SYSTEMS
§5d). The descriptor's pages already match these sections, so the face
only places them. The chorus reports its delays (`Chorus::delays_ms`) for
the sweep lines.

---

## 6. Definition of done for the whole brief

- The owner picked a direction in phase 1, and all three faces follow it.
- Faces match their descriptor pages one to one.
- Every control is reachable by touch, keyboard and screen reader.
- A held step plus a turned control writes a lock.
- Existing songs render bit-identically, and the CI WASM parity loop
  passes.
- Frame-budget check at 4× slowdown: a full face on screen with a pattern
  playing drops no audio and keeps knob drags smooth.
- PLAN §8 status and SYSTEMS updated in the same changes.
- No brand, product or model names anywhere in the diff.
