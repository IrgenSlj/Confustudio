//! Pitch audit: every note from C2 to C7 of every pitched instrument sounds
//! within one cent of its tuning at every rate, and a held note stays
//! there. The tuning is equal temperament (A4 = 440 Hz), stretched for the
//! piano so its octaves do not beat.
//!
//! Frequency is the spectral peak of a one-second window. Pitch features
//! (detune, drift, vibrato, glide, chorus, filter sweeps) are set neutral:
//! a moving filter shifts phase and would read as a pitch error.
//!
//! As they are played, features and all, the instruments wander: `BOUNDS` says
//! how far each may.

use crate::support::on_every_core;
use confu_assets::Sample;
use confu_engine::{Engine, Patch};
use confu_modules::piano;
use confu_sdk::ModuleKind;
use confu_song::{Cue, Project, compile};
use std::f64::consts::TAU;

const RATES: [f32; 3] = [44_100.0, 48_000.0, 96_000.0];

/// Instruments and their neutral params.
pub const INSTRUMENTS: &[(&str, &str)] = &[
    (
        "confu.synth",
        r#"{"detune": 0, "vibrato": 0, "glide": 0, "env_amount": 0, "sustain": 1, "cutoff": 4000}"#,
    ),
    (
        "confu.acid",
        r#"{"tuning": 0, "env_mod": 0, "accent": 0, "decay": 3000, "cutoff": 4000}"#,
    ),
    (
        "confu.mono",
        r#"{"osc2_level": 0, "osc3_level": 0, "drift": 0, "contour": 0, "a_sustain": 1,
            "mod_amount": 0, "cutoff": 4000, "glide": 0}"#,
    ),
    (
        "confu.poly",
        r#"{"detune": 0, "chorus": 0, "sub": 0, "env_amount": 0, "sustain": 1, "glide": 0,
            "cutoff": 4000}"#,
    ),
    ("confu.piano", r#"{"bridge_coupling": 0}"#),
];

/// Instruments that hold a note at a steady level, for the drift test.
const SUSTAINED: [&str; 3] = ["confu.synth", "confu.mono", "confu.poly"];

/// One instrument alone.
fn solo(id: &str, params: &str, data: &str) -> Patch {
    // Stereo instruments name both ports, mono ones one.
    [r#""l", "r""#, r#""out""#]
        .iter()
        .find_map(|ports| {
            let json = format!(
                r#"{{"modules": [{{"slot": 0, "type": "{id}", "params": {params}{data}}}],
                    "output": [0, {ports}], "midi": [{{"track": 1, "slot": 0}}]}}"#
            );
            Patch::from_json(&json, &confu_modules::MODULES).ok()
        })
        .unwrap()
}

pub fn engine(id: &str, params: &str, data: &str, rate: f32) -> Engine {
    let patch = solo(id, params, data);
    Engine::with_patch(&confu_modules::MODULES, rate, 128, &patch)
}

fn hz(pitch: f64) -> f64 {
    f64::from(confu_dsp::math::C4_HZ) * pitch.exp2()
}

/// Where an instrument tunes a note.
pub fn tuned_hz(id: &str, pitch: f64) -> f64 {
    let stretch = match id {
        "confu.piano" => f64::from(piano::stretch_cents((pitch * 12.0 + 60.0) as f32)),
        _ => 0.0,
    };
    hz(pitch) * (stretch / 1200.0).exp2()
}

/// The first 1.25 s of a note held from the start.
fn play(id: &str, params: &str, rate: f32, pitch: f64) -> Vec<f32> {
    let mut e = engine(id, params, "", rate);
    e.note(0, true, pitch as f32, 0.8);
    confu_render::render_engine(&mut e, (rate * 1.25) as usize).0
}

/// Magnitude of the Hann-windowed spectrum of `x` at `hz`. A rotating
/// phasor replaces a sine per sample; over a second it drifts by ~1e-12.
fn magnitude(x: &[f32], window: &[f64], rate: f64, hz: f64) -> f64 {
    let (step_sin, step_cos) = (TAU * hz / rate).sin_cos();
    let (mut c, mut s) = (1.0_f64, 0.0_f64);
    let (mut re, mut im) = (0.0, 0.0);
    for (&v, &w) in x.iter().zip(window) {
        let v = f64::from(v) * w;
        re += v * c;
        im -= v * s;
        (c, s) = (c * step_cos - s * step_sin, s * step_cos + c * step_sin);
    }
    re.hypot(im)
}

/// [`peak`] within ten cents of `guess`.
fn frequency(x: &[f32], rate: f64, guess: f64, at: usize) -> f64 {
    peak(x, rate, guess, at, 10.0)
}

/// Frequency of the spectral peak within `around` cents of `guess`, over one
/// second from frame `at`.
pub fn peak(x: &[f32], rate: f64, guess: f64, at: usize, around: f64) -> f64 {
    let len = rate as usize;
    let x = &x[at..at + len];
    let energy = x.iter().map(|&v| f64::from(v).powi(2)).sum::<f64>() / len as f64;
    // The render is noiseless, so the peak holds down to -140 dB.
    assert!(energy > 1e-14, "silent at frame {at}");
    let window: Vec<f64> = (0..len)
        .map(|n| 0.5 - 0.5 * (TAU * n as f64 / len as f64).cos())
        .collect();
    let at = |hz| magnitude(x, &window, rate, hz);
    // A grid at half the main lobe (±2 Hz) lands on the lobe; a
    // golden-section search then climbs to its top.
    let reach = guess * ((around / 1200.0).exp2() - 1.0);
    let steps = reach.ceil() as i32;
    let best = (-steps..=steps)
        .map(|k| guess + reach * f64::from(k) / f64::from(steps))
        .max_by(|a, b| at(*a).total_cmp(&at(*b)))
        .unwrap();
    let ratio = (5.0_f64.sqrt() - 1.0) / 2.0;
    let (mut lo, mut hi) = (best - 1.2, best + 1.2);
    let (mut a, mut b) = (hi - ratio * (hi - lo), lo + ratio * (hi - lo));
    let (mut fa, mut fb) = (at(a), at(b));
    for _ in 0..28 {
        if fa < fb {
            (lo, a, fa) = (a, b, fb);
            b = lo + ratio * (hi - lo);
            fb = at(b);
        } else {
            (hi, b, fb) = (b, a, fa);
            a = hi - ratio * (hi - lo);
            fa = at(a);
        }
    }
    0.5 * (lo + hi)
}

pub fn cents(hz: f64, target: f64) -> f64 {
    1200.0 * (hz / target).log2()
}

/// One note: what played, its output, rate and target frequency.
type Note = (String, Vec<f32>, f64, f64);

/// Measures every note on all cores and asserts each is within a cent.
fn audit(notes: Vec<Box<dyn Fn() -> Note + Send + Sync>>) {
    let errors = on_every_core(&notes, |note| {
        let (name, left, rate, target) = note();
        let at = (rate * 0.2) as usize;
        (cents(frequency(&left, rate, target, at), target), name)
    });
    let mut worst: Vec<(f64, String)> = Vec::new();
    for (error, name) in errors {
        let instrument = name.split(' ').next().unwrap_or_default();
        match worst.iter_mut().find(|(_, n)| n.starts_with(instrument)) {
            Some(w) if error.abs() > w.0.abs() => *w = (error, name),
            Some(_) => {}
            None => worst.push((error, name)),
        }
    }
    for (error, name) in &worst {
        println!("worst {error:+.3} cents: {name}");
        assert!(error.abs() <= 1.0, "{error:.3} cents: {name}");
    }
}

#[test]
fn engine_pitch_audit_every_note_within_a_cent() {
    let mut notes: Vec<Box<dyn Fn() -> Note + Send + Sync>> = Vec::new();
    for &(id, params) in INSTRUMENTS {
        for rate in RATES {
            for semitone in -24..=36 {
                notes.push(Box::new(move || {
                    let pitch = f64::from(semitone) / 12.0;
                    (
                        format!("{id} @ {rate} note {semitone:+}"),
                        play(id, params, rate, pitch),
                        f64::from(rate),
                        tuned_hz(id, pitch),
                    )
                }));
            }
        }
    }
    audit(notes);
}

/// How far an instrument may sound off its key as it is played, in cents.
struct Bound {
    id: &'static str,
    /// Any one note. Two waves detuned against each other beat, and the peak
    /// of a second is now the one, now the other.
    note: f64,
    /// The middle of a sound's nine notes: what wanders to both sides is in
    /// tune, what leans to one is not. The bow holds a string a little flat.
    middle: f64,
}

const fn bound(id: &'static str, note: f64, middle: f64) -> Bound {
    Bound { id, note, middle }
}

const BOUNDS: [Bound; 6] = [
    bound("confu.acid", 1.0, 0.5),
    bound("confu.mono", 4.5, 0.5),
    bound("confu.piano", 1.0, 0.5),
    bound("confu.poly", 7.5, 0.5),
    bound("confu.strings", 7.0, 3.5),
    bound("confu.synth", 13.0, 3.5),
];

/// Instruments with no key of their own: drums, recordings (the sampler has
/// its audit below), a tone at a set frequency and gear on a MIDI port.
pub const KEYLESS: [&str; 6] = [
    "confu.deck",
    "confu.drums",
    "confu.kit",
    "confu.midi_out",
    "confu.osc",
    "confu.sampler",
];

/// Every sound that plays notes, by name and instrument, alone in a patch:
/// each instrument's first, and those of the songs the studio brings along.
fn as_played() -> Vec<(String, &'static str, Patch)> {
    let mut all = Vec::new();
    for module in confu_modules::REGISTRY {
        if module.kind == ModuleKind::Instrument && !KEYLESS.contains(&module.id) {
            all.push((
                format!("first {}", module.id),
                module.id,
                solo(module.id, "{}", ""),
            ));
        }
    }
    for (name, song) in [("trailer", Project::trailer()), ("start", Project::start())] {
        let patch = compile(&song, Cue::arrangement(&song)).to_json();
        let patch = Patch::from_json(&patch, &confu_modules::MODULES).unwrap();
        for route in &patch.midi {
            let mut module = (patch.modules.iter())
                .find(|m| m.slot == route.slot)
                .unwrap()
                .clone();
            let id = module.descriptor.id;
            if KEYLESS.contains(&id) {
                continue;
            }
            let mut alone = solo(id, "{}", "");
            (module.slot, module.modulation) = (0, Vec::new());
            alone.modules = vec![module];
            all.push((format!("{name} track {} {id}", route.track), id, alone));
        }
    }
    all
}

#[test]
fn instruments_tuning_bounds_each_sound_stays_by_its_key_as_it_is_played() {
    const RATE: f32 = 48_000.0;
    const KEYS: [i32; 9] = [-24, -18, -12, -6, 0, 6, 12, 18, 24];
    let sounds = as_played();
    let notes: Vec<_> = (sounds.iter())
        .flat_map(|s| KEYS.map(|key| (s, key)))
        .collect();
    let off = on_every_core(&notes, |((_, id, patch), key)| {
        let pitch = f64::from(*key) / 12.0;
        let mut e = Engine::with_patch(&confu_modules::MODULES, RATE, 128, patch);
        e.note(0, true, pitch as f32, 0.8);
        let (left, _) = confu_render::render_engine(&mut e, 60_000);
        let target = tuned_hz(id, pitch);
        cents(peak(&left, f64::from(RATE), target, 4_800, 60.0), target)
    });
    for ((name, id, _), off) in sounds.iter().zip(off.chunks(KEYS.len())) {
        let bound = BOUNDS.iter().find(|b| b.id == *id);
        let bound = bound.unwrap_or_else(|| panic!("{id} has no bound"));
        let middle = off.iter().sum::<f64>() / off.len() as f64;
        println!("{name}: {off:+.1?}, middle {middle:+.2}");
        for (key, off) in KEYS.iter().zip(off) {
            assert!(
                off.abs() <= bound.note,
                "{name}, key {key:+}: {off:+.1} cents"
            );
        }
        assert!(
            middle.abs() <= bound.middle,
            "{name} leans {middle:+.2} cents"
        );
    }
}

/// The recording the sampler plays: a sine at 48 kHz.
pub const SINE_HZ: f64 = 440.0;

pub fn sine() -> &'static [u8] {
    recording(48_000 * 4, |n| {
        0.5 * (TAU * SINE_HZ * f64::from(n) / 48_000.0).sin()
    })
}

/// `frames` of `wave` at 48 kHz, as a recording is kept.
pub fn recording(frames: u32, wave: impl Fn(u32) -> f64) -> &'static [u8] {
    let mut bytes = b"CFP1".to_vec();
    for word in [48_000_u32, 1, frames] {
        bytes.extend(word.to_le_bytes());
    }
    for n in 0..frames {
        bytes.extend((wave(n) as f32).to_le_bytes());
    }
    Vec::leak(bytes)
}

pub fn sampler(params: &str, recording: &'static [u8], rate: f32) -> Engine {
    let data = r#", "data": [[0,0,0,0,0,0,0,0,0,0,0,0,0,0,0,0,0]]"#;
    let mut e = engine("confu.sampler", params, data, rate);
    assert!(e.install_sample([0; 32], Sample::from_canonical(recording).unwrap()));
    e
}

#[test]
fn engine_pitch_audit_sampler_transposes_within_a_cent() {
    let bytes = sine();
    let mut notes: Vec<Box<dyn Fn() -> Note + Send + Sync>> = Vec::new();
    for rate in RATES {
        for semitone in -24..=12 {
            notes.push(Box::new(move || {
                let pitch = f64::from(semitone) / 12.0;
                let mut e = sampler(r#"{"level": 1}"#, bytes, rate);
                e.note(0, true, pitch as f32, 1.0);
                let (left, _) = confu_render::render_engine(&mut e, (rate * 1.25) as usize);
                let target = SINE_HZ * pitch.exp2();
                (
                    format!("confu.sampler @ {rate} note {semitone:+}"),
                    left,
                    f64::from(rate),
                    target,
                )
            }));
        }
    }
    audit(notes);
}

#[test]
fn engine_pitch_audit_a_long_note_does_not_drift() {
    for &(id, params) in INSTRUMENTS.iter().filter(|(id, _)| SUSTAINED.contains(id)) {
        let rate = 48_000.0;
        let mut e = engine(id, params, "", rate as f32);
        let pitch = 9.0 / 12.0;
        e.note(0, true, pitch as f32, 0.8);
        let (left, _) = confu_render::render_engine(&mut e, (rate * 60.0) as usize);
        let target = hz(pitch);
        let early = cents(frequency(&left, rate, target, 12_000), target);
        let late = cents(
            frequency(&left, rate, target, (rate * 58.0) as usize),
            target,
        );
        println!("{id}: {early:.4} → {late:.4} cents");
        assert!(
            early.abs() <= 1.0 && late.abs() <= 1.0,
            "{id}: {early} → {late}"
        );
        assert!((late - early).abs() <= 0.01, "{id} drifts {early} → {late}");
    }
}

/// Every instrument that bends, by name, with what it plays on C4.
fn bending() -> Vec<(String, Engine, f64)> {
    let synths = (INSTRUMENTS.iter()).filter(|(id, _)| *id != "confu.piano");
    let mut all: Vec<_> = synths
        .map(|&(id, params)| (id.to_owned(), engine(id, params, "", 48_000.0), hz(0.0)))
        .collect();
    for mode in [1, 2] {
        let params = INSTRUMENTS[3]
            .1
            .replacen('{', &format!(r#"{{"voice_mode": {mode}, "#), 1);
        let e = engine("confu.poly", &params, "", 48_000.0);
        all.push((format!("confu.poly mode {mode}"), e, hz(0.0)));
    }
    let recording = sine();
    for character in 0..3 {
        let params = format!(r#"{{"level": 1, "gate": 1, "character": {character}}}"#);
        let e = sampler(&params, recording, 48_000.0);
        all.push((format!("confu.sampler character {character}"), e, SINE_HZ));
    }
    all
}

/// The pitch wheel of a MIDI keyboard moves the note it holds, on every
/// instrument that can: two semitones up at the top, and back.
#[test]
fn midi_expression_the_wheel_bends_a_held_note_within_a_cent() {
    for (name, mut e, rest) in bending() {
        e.select_track(Some(1));
        e.receive_midi(0, 0, &[0x90, 60, 100]);
        e.receive_midi(0, 9_600, &[0xE0, 0x7F, 0x7F]);
        e.receive_midi(0, 72_000, &[0xE0, 0x00, 0x40]);
        let (left, _) = confu_render::render_engine(&mut e, 144_000);
        for (at, target) in [(14_400, rest * (2.0_f64 / 12.0).exp2()), (84_000, rest)] {
            let off = cents(frequency(&left, 48_000.0, target, at), target);
            assert!(off.abs() <= 1.0, "{name}: {off:.2} cents at {at}");
        }
    }
}

/// A key struck with the wheel already up plays bent, and a second key bends
/// with the first.
#[test]
fn midi_expression_a_new_key_takes_the_wheel_where_it_is() {
    for (name, mut e, rest) in bending() {
        e.select_track(Some(1));
        e.receive_midi(0, 0, &[0xE0, 0x00, 0x00]);
        e.receive_midi(0, 480, &[0x90, 60, 100]);
        let (left, _) = confu_render::render_engine(&mut e, 72_000);
        let target = rest * (-2.0_f64 / 12.0).exp2();
        let off = cents(frequency(&left, 48_000.0, target, 9_600), target);
        assert!(off.abs() <= 1.0, "{name}: {off:.2} cents");
    }
}

/// Turning the wheel is a slide: no step in the sound is larger than the
/// bent note's own by more than a little.
#[test]
fn midi_expression_a_turn_of_the_wheel_never_clicks() {
    let steepest = |x: &[f32]| {
        let turns = x.windows(3).map(|w| (w[2] - 2.0 * w[1] + w[0]).abs());
        turns.fold(0.0_f32, f32::max)
    };
    let recording = sine();
    let mut e = sampler(r#"{"level": 1}"#, recording, 48_000.0);
    e.select_track(Some(1));
    e.receive_midi(0, 0, &[0x90, 60, 127]);
    for k in 0..64_u8 {
        e.receive_midi(0, 9_600 + 240 * u64::from(k), &[0xE0, 0, 64 + k]);
    }
    let (left, _) = confu_render::render_engine(&mut e, 48_000);
    let (turning, bent) = (steepest(&left[9_000..30_000]), steepest(&left[32_000..]));
    assert!(turning <= 1.02 * bent, "{turning} beside {bent}");
}

/// How far the wheel bends is the port's, set by the host or by the device
/// itself, and a note already bent moves with it.
#[test]
fn midi_expression_the_bend_range_is_the_ports() {
    let (id, params) = INSTRUMENTS[0];
    let bent = |semitones: f64, turn: &dyn Fn(&mut Engine)| {
        let mut e = engine(id, params, "", 48_000.0);
        e.select_track(Some(1));
        turn(&mut e);
        let (left, _) = confu_render::render_engine(&mut e, 72_000);
        let target = hz(semitones / 12.0);
        let off = cents(frequency(&left, 48_000.0, target, 9_600), target);
        assert!(off.abs() <= 1.0, "{semitones} semitones: {off:.2} cents");
    };
    let up = |e: &mut Engine| {
        e.receive_midi(0, 0, &[0x90, 60, 100]);
        e.receive_midi(0, 0, &[0xE0, 0x7F, 0x7F]);
    };
    bent(12.0, &|e| {
        e.set_bend_range(0, 12);
        up(e);
    });
    bent(7.0, &|e| {
        up(e);
        e.set_bend_range(0, 7);
    });
    bent(2.0, &|e| {
        e.set_bend_range(1, 12);
        up(e);
    });
    bent(5.0, &|e| {
        e.set_bend_range(0, 12);
        for (controller, value) in [(101, 0), (100, 0), (6, 5)] {
            e.receive_midi(0, 0, &[0xB0, controller, value]);
        }
        up(e);
    });
}
