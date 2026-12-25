//! Autosampling: our own synths play a planned take, recorded with a delay,
//! noise and a clock that drifts, so every note's place and pitch is known.

use confu_assets::{Sample, canonical, take};
use confu_engine::{Engine, Patch};
use confu_modules::piano;

use crate::support::on_every_core;

const RATE: u32 = 48_000;
/// Frames before the plan starts in the recording.
const LATE: usize = 34_567;
/// How much slower the recorder's clock is: 50 parts in a million.
const DRIFT: f64 = 50e-6;
/// The noise's level: about -66 dB.
const NOISE: f32 = 0.000_5;
/// The note that is asked for and never comes, and the one out of tune.
const MISSING: usize = 5;
const SHARP: (usize, f64) = (3, 17.0);

const SYNTHS: [(&str, &str); 3] = [
    (
        "confu.synth",
        r#"{"detune": 0, "vibrato": 0, "glide": 0, "env_amount": 0, "sustain": 1, "cutoff": 4000}"#,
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
];

fn engine(id: &str, params: &str) -> Engine {
    let patch = |ports: &str| {
        let json = format!(
            r#"{{"modules": [{{"slot": 0, "type": "{id}", "params": {params}}}], "output": [0, {ports}]}}"#
        );
        Patch::from_json(&json, &confu_modules::MODULES)
    };
    let patch = patch(r#""l", "r""#).or_else(|_| patch(r#""out""#)).unwrap();
    Engine::with_patch(&confu_modules::MODULES, RATE as f32, 128, &patch)
}

/// The frame a plan's second comes at in the recording.
fn frame(seconds: f64) -> usize {
    LATE + (seconds * f64::from(RATE) * (1.0 + DRIFT)).round() as usize
}

/// The plan as the synth plays it into a recorder.
fn record(id: &str, params: &str, plan: &take::Plan) -> Sample {
    let mut pcm = vec![0.0_f32; frame(plan.seconds())];
    for (i, note) in plan.notes.iter().enumerate() {
        if i == MISSING {
            continue;
        }
        let cents = if i == SHARP.0 { SHARP.1 } else { 0.0 };
        let pitch = (f64::from(note.key) - 60.0 + cents / 100.0) / 12.0;
        let mut e = engine(id, params);
        let (held, rings) = (frame(plan.hold) - LATE, frame(plan.tail) - LATE);
        let strength = f32::from(note.strength) / 127.0;
        e.note(0, true, pitch as f32, strength);
        let mut heard = confu_render::render_engine(&mut e, held).0;
        e.note(0, false, pitch as f32, strength);
        heard.extend(confu_render::render_engine(&mut e, rings).0);
        for (out, x) in pcm[frame(note.at)..].iter_mut().zip(heard) {
            *out += x;
        }
    }
    let mut x = 0x2545_f491_u32;
    for out in &mut pcm {
        x ^= x << 13;
        x ^= x >> 17;
        x ^= x << 5;
        *out += NOISE * (x as f32 / 2_147_483_648.0 - 1.0);
    }
    Sample::from_canonical(&canonical(RATE, &[&pcm]).unwrap()).unwrap()
}

/// Two strengths over five octaves.
fn plan() -> take::Plan {
    let keys: Vec<u8> = (36..=96).step_by(6).collect();
    take::Plan::new(&keys, &[120, 50], 1, 0.6, 0.4)
}

/// Each note played with what was cut for it, which must start within a
/// millisecond of it; the missing one must come back as missing.
fn found(id: &str, params: &str) -> Vec<(take::Note, take::Cut)> {
    let plan = plan();
    let cuts = take::cut(&record(id, params, &plan), &plan).expect("it fits the plan");
    assert_eq!(cuts.len(), plan.notes.len());
    let missing: Vec<usize> = (0..cuts.len()).filter(|&i| cuts[i].is_none()).collect();
    assert_eq!(missing, [MISSING], "{id}");
    let notes = plan.notes.into_iter().zip(cuts);
    let notes: Vec<_> = notes.filter_map(|(n, cut)| Some((n, cut?))).collect();
    for (note, cut) in &notes {
        let ms = 1_000.0 * (cut.frames.start as f64 - frame(note.at) as f64) / f64::from(RATE);
        assert!(ms.abs() <= 1.0, "{id}: key {} is {ms:.2} ms off", note.key);
        let held = cut.frames.len() as f64 / f64::from(RATE);
        assert!(held < 1.0, "{id}: key {} rings into the next", note.key);
    }
    notes
}

/// How many cents `hz` is above `key`.
fn cents(hz: f32, key: u8) -> f64 {
    1_200.0 * (f64::from(hz) / 440.0).log2() - 100.0 * (f64::from(key) - 69.0)
}

/// S7: each note of a take of our own synth comes back within 1 ms and
/// 1 cent, a missing one as missing and one out of tune as that.
#[test]
fn autosampling_gives_each_note_back_within_a_millisecond_and_a_cent() {
    on_every_core(&SYNTHS, |&(id, params)| {
        for (i, (note, cut)) in found(id, params).iter().enumerate() {
            let key = note.key;
            let hz = cut
                .hz
                .unwrap_or_else(|| panic!("{id}: key {key} has no pitch"));
            let off = cents(hz, key) - if i == SHARP.0 { SHARP.1 } else { 0.0 };
            assert!(off.abs() <= 1.0, "{id}: key {key} is {off:.2} cents off");
            let held = cut.frames.len() as f64 / f64::from(RATE);
            assert!(held > 0.59, "{id}: key {key} is cut after {held} s");
        }
    });
}

/// A piano's notes fade, and its strings are too stiff to repeat exactly:
/// they are found as well, and a pitch that is not steady is not told.
#[test]
fn autosampling_finds_a_pianos_notes_and_tells_no_wrong_pitch() {
    let notes = found("confu.piano", r#"{"bridge_coupling": 0}"#);
    let mut told = 0;
    for (i, (note, cut)) in notes.iter().enumerate() {
        let Some(hz) = cut.hz else { continue };
        let sharp = if i == SHARP.0 { SHARP.1 } else { 0.0 };
        let tuned = f64::from(piano::stretch_cents(f32::from(note.key)));
        let off = cents(hz, note.key) - tuned - sharp;
        assert!(off.abs() <= 3.0, "key {} is {off:.2} cents off", note.key);
        told += 1;
    }
    assert!(told * 2 >= notes.len(), "{told} of {}", notes.len());
}
