# Instruments: faces, acoustics, tape and knobs

How the instruments look and what their sound is measured against. Making an effect or an instrument:
[AUDIO-ARCHITECTURE](AUDIO-ARCHITECTURE.md).

## Faces

Selecting an instrument shows its controls in the left rack. On touch layouts,
**Sound** opens that rack. Tap the track name at the top to hear its sound
with the transport stopped.
Sections stack vertically in the narrow panel and scroll at their normal
control size. The faces share the pedal rack's enclosure, inset plates, screws
and Confu name decals.

| Face | Module | Control layout |
| --- | --- | --- |
| AcidLove Bass synth | `confu.acid` | Voice and voicing, a large cutoff knob and filter preview, accent and output |
| MonoCeros Mono synth | `confu.mono` | Controllers, three oscillator rows, mixer, filter and loudness contours, output and modulation strip |
| PolyPragmon Polyphonic synth | `confu.poly` | Short faders for modulation, oscillator mix and envelope, with selectors for chorus and voice mode |
| Piano | `confu.piano` | Tone controls, including Bridge Coupling, and sustain pedal |
| Strings | `confu.strings` | Which instrument and its tone, the bow, the players, the vibrato |

Blank areas on a face are deliberate grab areas for panning when zoomed
in. Keep them clear of controls ([Touch](TOUCH.md#navigation-zoom-and-pan)).

Hold a lit pad to select its step, then move an instrument control to save a
step lock. Use **Remove a step lock** to restore the sound's value for one
control, or **Done** to return to editing the sound. AcidLove's **Accent Note**
switch marks the selected step as accented.

### Implementation

The first version, which the egui faces port:

- [Face layout](https://github.com/IrgenSlj/Confustudio/blob/legacy-final/app/src/gb1/faces.ts) maps module IDs to sections, rows
  and presentation. Each control binds to a descriptor parameter. The layout
  test checks parameter coverage. Generic controls remain available for other
  instruments.
- [InstrumentFace](https://github.com/IrgenSlj/Confustudio/blob/legacy-final/app/src/gb1/InstrumentFace.svelte) renders the face and
  [InstrumentPanel](https://github.com/IrgenSlj/Confustudio/blob/legacy-final/app/src/gb1/InstrumentPanel.svelte) wires it to track
  edits, presets and step locks. Shared controls handle drag, wheel and keyboard
  input and expose the descriptor name to assistive technology.

Today a face is a table of measures (`crates/confu-app/src/face/`,
`crates/confu-app/src/pedal/faces.rs`) over a print (`assets/prints/`). The
page fetches a print when its face is first shown and unpacks it away from
the interface; until then, and with **Artwork on pedals and instruments**
off, the face is complete without it. `cargo xtask art PACKAGE [FACE]` makes
the prints from the owner's design package, which stays outside the repository.

Four prints move with the sound (`crates/confu-app/src/pedal/live.rs`): each
note that goes into a Delay sends waves over its rings, one into a Reverb runs
down its tunnel, the Ensemble's lights sway, and a Marsattack's pilots are
awake while their heads play. The app draws these parts as shapes under a
print with clear places. A pedal that is off, a stopped song and a device set
to reduced motion hold them still.

The [face browser tests](https://github.com/IrgenSlj/Confustudio/blob/legacy-final/app/e2e/faces.spec.ts) cover desktop and touch
entry points, edits and reload. Use the
[browser profiling procedure](https://github.com/IrgenSlj/Confustudio/blob/legacy-final/docs/BROWSER-AUDIO.md#browser-interaction-profile)
for layout changes during playback. Physical audio acceptance and instrument
listening are tracked in the ledger (`rewrite/ledger.json`) and the
[acoustic calibration notes](#acoustics-and-calibration).

## Acoustics and calibration

The [ledger](../rewrite/ledger.json) sets the work order. This note records the
acoustic targets, the test method and the parts of the models that still need
measurements.

### Grand piano

A grand is a coupled instrument. A weighted hammer compresses felt against one
to three stiff strings. The strike point gives the spectrum a spatial pattern,
and the contact time and force change with strike velocity. The strings return
energy through bridges to a ribbed soundboard. The soundboard radiates the sound
and changes the strings' frequencies and losses through its mechanical
admittance. A room or stereo pickup shapes the recording after that interaction.
[Chabassier, Chaigne and Joly, 2013](https://doi.org/10.1121/1.4809649)

#### What the current model does

The engine has eight sounding notes with bounded steals, each with up to three
detuned delay loops. A first-order allpass tunes the fundamental, four allpasses
fit dispersion near one upper partial, and a loss pole damps each string. The
strike is a cubic felt-force pulse with velocity-dependent duration. Five
soundboard modes color the sum. The damper attenuates feedback and output. Pedal
down prolongs notes that were played. Soundboard feedback into unstruck strings,
a measured radiation response, and separate action noise remain open.

The executable tests cover C2, C4 and C6 within one cent at their fundamentals,
positive fifth-partial stretch, brighter hard strikes, pedal and stop behavior,
sample-exact block-size invariance and raw headroom. The extreme eight-voice
pedaled sweep peaked at −1.87 dBFS. These tests are starting points for listening
and measurement across the keyboard.

Bridge Coupling is available directly on the Tone card. The default is zero
through the app, CLI and engine API, so v1 patches replay unchanged. The
coupled fixture uses 65%, with a provisional 1.3-second common-mode decay
constant before the existing string losses. At 48 kHz on a held C4 the
setting changes attack power by −0.06 dB and power from 0.5 to 0.75 seconds
by −11.30 dB. The raw stress chord run peaks at −1.94 dBFS at 65% and
−1.97 dBFS at 100%. The coupled fixture and regression bound characterize
the model. A measured grand and matched listening are needed to select a
calibrated default or fit per-register bridge losses.

#### Implementation sequence

| Increment | Method | Evidence |
| --- | --- | --- |
| 1. Unison and decay | Scatter returning waves through a passive local junction. A shared loss damps the sum of the string waves while the differences can ring longer. Small detuning transfers energy between those components. Keep the existing independent strings as the comparison. | Check the scattering energy bound, extract early and late decay slopes for individual partials, and compare note attacks and chord tails at matched loudness. |
| 2. String scale | Fit fundamental tuning, inharmonicity and frequency-dependent losses per register from controlled note recordings. Include the pitch stretch chosen by the tuner. Fit the waveguide phase to several observable partials using a stable allpass cascade. | Report signed cents errors and energy per partial at multiple velocities from A0 through C8, including string-count transitions. Count a partial only when it lies below the analysis limit and is measurably above the recording floor. Publish early and late T20 or T30 estimates before quoting T60. |
| 3. Hammer and board radiation | Add hammer position through a spatial excitation term and fit contact time from isolated soft, medium and hard notes. Use separate bass and treble bridge transfer weights and stereo radiation. Keep modal filters passive before connecting a feedback path. | Compare attack spectra and decay envelopes at matched velocity, verify main resonances through sustained dyads, and check mono compatibility. Audition with the same room and microphone perspective in the reference and render. |
| 4. Pedal, sympathetic strings and polyphony | Let open dampers expose a bounded diffuse resonance bank driven by bridge motion. Compare it with a measured passive reflection model before feeding energy back into the bridge. Add key-off and pedal action separately. Benchmark 8, 16 and 24 playing notes, then pick the voice budget from device evidence. | Measure a silently held/open note excited by another key, pedal release, repeated notes under sustain, and releases at the voice limit. Check raw stereo headroom, decay to zero, zero processing allocations, WASM parity and callback cost on a phone. |

The initial local junction is grounded in the faster decay of in-phase unisons
and the longer decay of their differential motion. Per-key fitting and a
passive shared bridge are separate work. An unconstrained feedback fit can add
energy even if its stand-alone filter is stable. [Weinreich's coupled-string
account](https://www.speech.kth.se/music/5_lectures/weinreic/strings.html),
[Bank and Karjalainen's passive admittance method](https://dsp.mit.bme.hu/eng/userfiles/publikaciok/bank_acoust08.pdf),
[Bank and Sujbert's hammer and waveguide method](https://dafx.de/papers/DAFX02_Bank_Sujbert_piano_synthesis.pdf)

For controlled measurements, collect dry stereo notes from one identified
grand with MIDI velocity, note-off and pedal timing. Include single notes,
unisons in different registers, six-note chords and dense pedaled passages.
Aligned performance data can validate voice stealing and pedal timing offline.
Recordings and performance files stay outside the shipped instrument. Check
source terms before obtaining or redistributing material. [Aligned performance
dataset and license](https://magenta.withgoogle.com/datasets/maestro)

### Strings

`confu.strings` is a violin, viola, cello or bass without a recording: a
string bowed in place, a body of twenty resonances, and up to six players on
a note. The string is two travelling waves that meet at the bow, where
friction holds the string and lets it slip; the tone speaks when it slips
once a period. The engine runs it at 88.2 kHz or more, starts it already in
that motion, and keeps the bow's speed, force and place where every note
speaks: that is why Attack shapes the loudness and not the bow, and why
Pressure and Place also set a tone filter.
[Woodhouse on bow force](https://euphonics.org/9-3-1-shellengs-bow-force-limits/),
[on friction](https://euphonics.org/9-6-friction-and-rosin-a-sticky-problem/)

Eight notes share eighteen strings, so a chord divides its players between
its notes. A test in `strings/bowed.rs` counts the notes that fail to speak at
the ends of Pressure and Place; with `--nocapture` it prints them, which
helps after a change to the string, the friction or those ranges. The render
tests in `strings.rs` measure tuning, loudness,
vibrato, glide and width.

### AcidLove

The sound goal is a single bass oscillator with a strongly interactive
sequencer, diode ladder and accent circuit. AcidLove now offers Circuit
voicing, with a direct accent sweep at low resonance, a delayed sweep at high
resonance, a separate amplifier path and residual envelope depth at minimum Env
Mod. The existing oscillator is still a band-limited saw or 50% pulse. Look for
Voicing in the Voice section. New tracks start on Circuit and old patches
without a profile replay in Original. The Rust test checks that the cutoff
peaks within the first 4 ms at minimum resonance and between 25 and 100 ms at
maximum resonance. `examples/acid-circuit.json` covers accents, slides and
resonance locks in the native/WASM parity check.

| Increment | Method | Evidence |
| --- | --- | --- |
| 1. Accent and articulation | Model the resonance control's direct and capacitor paths. Low resonance gives a sharper attack and high resonance favors the delayed sweep. Charge through the diode and continue the discharge during silent gaps. Route the short filter envelope separately into the amplifier through the documented RC. Leave gate-overlap slide intact. | Compare low and high resonance with Env Mod down, isolated accents, four consecutive accents and a run after silence. Compare the same pattern with identical pitch, gate timing and effects disabled. |
| 2. Oscillator and coupling | Measure or cross-check saw tilt and pitch-dependent square duty, then fit a band-limited source model. Include coupling around the filter and output in the frequency-response check. Measure resonance-dependent level, filter sweep and cutoff mapping together. | Check raw waveforms in several registers, inharmonic alias power and raw output peaks. Compare filter landmarks with published analysis, then check against a reference recording. |
| 3. Musical calibration | Level-match the same dry short pattern on the baseline, the new engine and a stock reference unit if one is available. Label recordings from modified units separately. Use the existing note-length representation to test a plain trig, a slide chain, accents inside slides and pattern boundaries. | Keep velocity, cutoff, resonance, accent and Env Mod sweeps for the listening pass. Compare attack time, decay and sweep memory as well as overall character. |

The reference's accent envelope changes both cutoff and amplifier current.
The filter branch behaves differently at the two ends of the resonance
control. Its several coupling capacitors also shape the bottom end. The
circuit notes support these mechanisms and component values. Exact behavior
through the full knob travel and across units needs recordings. [Whittle's
accent circuit notes](https://www.firstpr.com.au/rwi/dfish/303-unique.html),
[Whittle's slide timing notes](https://www.firstpr.com.au/rwi/dfish/303-slide.html),
[Stinchcombe's filter and coupling analysis](https://www.timstinchcombe.co.uk/index.php?pge=diode2)

### Compatibility and audio review

Keep existing patch parameter indices and defaults. Expose a real descriptor
control for each changed voicing or coupling amount. The piano keeps the same
default through every entry point. New GB-1 AcidLove tracks explicitly opt in
to Circuit. Established tracks and CLI fixtures retain their previous sound
when the new control is absent. Use the same tempo, parameter values and
sample rate for before/after renders. Report integrated loudness and true peak
alongside spectra, so level differences do not decide the listening comparison.
Native and WASM must agree on both the established and new sounds.

#### Current comparison renders

For AcidLove, use the same `examples/acid.json` score twice and set
`voicing: 1` on slot 1 in the second patch. For piano, compare
`examples/piano.json` to `examples/piano-coupled.json`. Both pairs
were rendered dry for eight seconds at 48 kHz. A constant gain offset
brought the AcidLove pair to −24 LUFS and the piano pair to −35 LUFS,
each within 0.02 LU. The true peaks were −12.40 and −12.53 dBTP for
AcidLove, and −12.43 and −11.80 dBTP for piano. The files are for
listening to this model change. Calibrated recordings and listening
judgments remain pending.

## Tape bench

The bench rendered the same drum pattern and bass tone through the aligned dry path, a soft clip, and
two widths of a normalized Jiles–Atherton hysteresis stage. The integrator
uses RK4 on linear field segments at 4× with the existing half-band filters.
The bench varied loop width with fixed reversible fraction and coupling.
This isolates magnetization so AC bias, record/play head coloration and
flutter do not influence the choice. [Chowdhury, DAFx 2019](https://dafx.de/paper-archive/2019/DAFx2019_paper_3.pdf)

### Initial results at 48 kHz

All program renders are matched to −17.26 dBFS RMS. The 128-frame stereo
p95 is a native ARM64 release benchmark of the prototype. The overload
probe is a 307 Hz sine at +6.02 dBFS into 8× input drive, before output trim.

| Model | Program peak | Overload peak | Stereo p95 | 7013 Hz alias + noise at 1× / 4× | 9973 Hz alias + noise at 1× / 4× |
| --- | ---: | ---: | ---: | ---: | ---: |
| Soft clip | −8.47 dBFS | +0.57 dBFS | 29 µs | −38.0 / −116.0 dB | −20.0 / −113.8 dB |
| Narrow loop | −8.39 dBFS | −0.44 dBFS | 138 µs | −12.6 / −75.2 dB | −10.7 / −63.7 dB |
| Wide loop | −7.02 dBFS | −0.49 dBFS | 151 µs | −15.0 / −69.4 dB | −12.5 / −63.6 dB |

Alias plus noise excludes in-band harmonics, DC and the fundamental. The wide
loop crosses zero field at −0.134 and +0.134 normalized magnetization. The
10 ms aligned bypass fades settle to exactly the dry path and had a maximum
adjacent sample difference of 0.002 during the tested transitions. The dry
signal is continuously oversampled in this bench, which makes the timing
comparison reproducible. The production footswitch path still needs its own
phase, transient and CPU checks.

### Voicing decision

Keep the narrow loop and soft clip for the first blind comparison. The wide
loop used more CPU, had higher matched peaks, and had no alias advantage at
the test frequencies. Listen to the matched WAVs on bass, percussion and a
full mix before choosing the stock control ranges. Verify true peaks and
mobile WASM render cost with the actual pedal and bypass path. Use the
prototype measurements as baselines for that comparison.

## Your own knob

Design a cap you'd want to turn on a real instrument. Try a favourite object, a material that catches the light, or a shape you can recognise at a glance.

### Make the artwork

1. Start with a square transparent canvas. Use 256 × 256 pixels and centre the shaft at (128, 128).
2. Keep the cap silhouette inside the middle 66% of the canvas (about 168 pixels across at 256 × 256). The app draws the ring and keeps the full control available for touch, keys, and scrolling.
3. Draw the pointer at twelve o'clock. Make it stand out from the cap by at least 3:1. On the instrument, the art turns through 270° with the value.
4. Save a PNG at up to 512 × 512 pixels and under 180 KB. The filename becomes the library label.
5. Open **Settings**, then **Swap knobs**. Choose which knobs wear it (BPM, Swing, the mixer's, the instruments' or the pedals') and press **Import cap**. Turn one and check both the Day and the Stage look. The knob keeps its value and behaviour.

### Share your design

Put your cap on and press **Share cap** to send or save a `.confu-cap.json` file. Another player brings it in with **Import cap**. The format is `confu.cap-art/1` with a `name`, an optional `author`, and the square PNG as a base64 `artwork` data URL. These files contain the cap only; which knob wears it stays with each player's settings.

For the contributor challenge, open a pull request with your shared cap file, an instrument screenshot showing it beside another cap, and a short note describing what inspired it. Include a CC0-1.0 or CC-BY-4.0 declaration for your original artwork. With CC-BY, include the name to credit.

### Built-in designs

The design collection in [the cap directory](../assets/caps/) contains the original `confu.cap/1` recipes and the supplied cap portraits, with their reference LED rings removed. Use those recipes and the included [schema](../assets/caps/cap.schema.json) if you also want to submit a material or geometry recipe. The browser library uses the portrait artwork.
