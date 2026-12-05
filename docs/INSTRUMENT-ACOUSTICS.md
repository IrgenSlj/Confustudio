# Instrument acoustics and calibration

[PLAN](PLAN.md) sets the work order. [SYSTEMS](SYSTEMS.md) describes the running
signal paths. This note records the acoustic targets, test method and the parts
of the models that still need measurements.

## Grand piano

A grand is a coupled instrument. A weighted hammer compresses felt against one
to three stiff strings. The strike point gives the spectrum a spatial pattern,
and the contact time and force change with strike velocity. The strings return
energy through bridges to a ribbed soundboard. The soundboard radiates the sound
and changes the strings' frequencies and losses through its mechanical
admittance. A room or stereo pickup shapes the recording after that interaction.
[Chabassier, Chaigne and Joly, 2013](https://doi.org/10.1121/1.4809649)

### What the current model does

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

### Implementation sequence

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

## AcidLove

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

## Compatibility and audio review

Keep existing patch parameter indices and defaults. Expose a real descriptor
control for each changed voicing or coupling amount. The piano keeps the same
default through every entry point. New GB-1 AcidLove tracks explicitly opt in
to Circuit. Established tracks and CLI fixtures retain their previous sound
when the new control is absent. Use the same tempo, parameter values and
sample rate for before/after renders. Report integrated loudness and true peak
alongside spectra, so level differences do not decide the listening comparison.
Native and WASM must agree on both the established and new sounds.

### Current comparison renders

For AcidLove, use the same `examples/acid.json` score twice and set
`voicing: 1` on slot 1 in the second patch. For piano, compare
`examples/piano.json` to `examples/piano-coupled.json`. Both pairs
were rendered dry for eight seconds at 48 kHz. A constant gain offset
brought the AcidLove pair to −24 LUFS and the piano pair to −35 LUFS,
each within 0.02 LU. The true peaks were −12.40 and −12.53 dBTP for
AcidLove, and −12.43 and −11.80 dBTP for piano. The files are for
listening to this model change. Calibrated recordings and listening
judgments remain pending.
