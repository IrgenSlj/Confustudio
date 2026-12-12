//! B10: under overload the engine sheds voices, then drafts, the same way
//! every time, without touching the heap; at the full step it is the
//! engine that renders.

mod support;

use std::f64::consts::TAU;

use confu_assets::Sample;
use confu_engine::{Engine, Patch, Step};
use confu_sdk::ModuleFactory;
use support::heap_calls_in;

const SR: f32 = 48_000.0;
const BLOCK: usize = 128;

fn song() -> Engine {
    let patch = Patch::from_json(
        include_str!("../../../examples/beat.json"),
        &confu_modules::MODULES,
    )
    .unwrap();
    Engine::with_patch(&confu_modules::MODULES, SR, BLOCK, &patch)
}

/// Plays `engine` for `blocks`, setting `step(k)` before block `k`.
fn render(engine: &mut Engine, blocks: usize, step: impl Fn(usize) -> Option<Step>) -> Vec<u32> {
    let mut bits = Vec::new();
    for k in 0..blocks {
        if let Some(s) = step(k) {
            engine.set_step(s);
        }
        let (mut l, mut r) = ([0.0; BLOCK], [0.0; BLOCK]);
        engine.process(&mut l, &mut r);
        bits.extend(l.iter().chain(&r).map(|x| x.to_bits()));
    }
    bits
}

#[test]
fn pattern_b10_steps_render_the_same_every_time() {
    let blocks = 6 * SR as usize / BLOCK;
    // Up and down through every step, mid-song.
    let script = |k: usize| match k % 900 {
        0 => Some(Step::Full),
        300 => Some(Step::Shed),
        500 => Some(Step::Draft),
        700 => Some(Step::Shed),
        _ => None,
    };
    let mut takes = [song(), song()].map(|mut e| {
        e.play();
        render(&mut e, blocks, script)
    });
    assert_eq!(takes[0], takes[1], "the same steps render the same");
    // The full step, set or not, is the engine as it always renders.
    let mut plain = song();
    plain.play();
    let mut full = song();
    full.play();
    takes[1] = render(&mut full, blocks, |_| Some(Step::Full));
    assert_eq!(render(&mut plain, blocks, |_| None), takes[1]);
}

fn instrument(id: &str) -> Option<Engine> {
    let d = confu_modules::MODULES
        .descriptors()
        .iter()
        .find(|d| d.id == id)?;
    let ports: Vec<String> = d.outputs.iter().map(|p| format!("{:?}", p.id)).collect();
    let json = format!(
        r#"{{"modules": [{{"slot": 0, "type": "{id}"}}], "output": [0, {}]}}"#,
        ports.join(", ")
    );
    let patch = Patch::from_json(&json, &confu_modules::MODULES).ok()?;
    Some(Engine::with_patch(
        &confu_modules::MODULES,
        SR,
        BLOCK,
        &patch,
    ))
}

#[test]
fn pattern_b10_shedding_halves_the_voices_and_keeps_held_notes() {
    let mut polyphonic = 0;
    for d in confu_modules::MODULES.descriptors() {
        let Some(mut engine) = instrument(d.id) else {
            continue;
        };
        let (_, capacity) = engine.voices(0);
        if capacity < 4 {
            continue;
        }
        polyphonic += 1;
        let limit = capacity.div_ceil(2);
        let held = limit / 2;
        let pitch = |k: usize| (k as f32 - 8.0) / 12.0;
        for k in 0..capacity {
            engine.note(0, true, pitch(k), 0.2 + 0.8 * k as f32 / capacity as f32);
        }
        render(&mut engine, 2, |_| None);
        // Release all but the first few into their tails.
        for k in held..capacity {
            engine.note(0, false, pitch(k), 0.0);
        }
        render(&mut engine, 1, |_| None);
        // Untouched, the tails would still be sounding past the cap.
        let mut twin = instrument(d.id).unwrap();
        for k in 0..capacity {
            twin.note(0, true, pitch(k), 0.2 + 0.8 * k as f32 / capacity as f32);
        }
        render(&mut twin, 2, |_| None);
        for k in held..capacity {
            twin.note(0, false, pitch(k), 0.0);
        }
        render(&mut twin, 5, |_| None);
        assert!(twin.voices(0).0 > limit, "{}: the tails ended", d.id);
        let calls = heap_calls_in(|| {
            engine.set_step(Step::Shed);
            let (mut l, mut r) = ([0.0; BLOCK], [0.0; BLOCK]);
            for _ in 0..4 {
                engine.process(&mut l, &mut r);
            }
        });
        assert_eq!(calls, 0, "{} touched the heap", d.id);
        let (sounding, _) = engine.voices(0);
        assert!(sounding <= limit, "{}: {sounding} of {limit}", d.id);
        assert!(sounding >= held, "{}: a held note was cut", d.id);
        // A note past the cap steals; the cap holds.
        for k in 0..capacity {
            engine.note(0, true, pitch(k) + 2.0, 1.0);
        }
        render(&mut engine, 4, |_| None);
        assert_eq!(engine.voices(0), (limit, capacity), "{}", d.id);
        // Back to full: every voice is there again.
        render(&mut engine, 1, |_| Some(Step::Full));
        for k in 0..capacity {
            engine.note(0, true, pitch(k) + 3.0, 1.0);
        }
        render(&mut engine, 2, |_| None);
        assert_eq!(engine.voices(0), (capacity, capacity), "{}", d.id);
    }
    assert!(polyphonic >= 3, "the synth, the poly and the piano");
}

/// A 440 Hz sine sampled at the engine's rate.
fn sine() -> &'static [u8] {
    let frames = 48_000_u32;
    let mut bytes = b"CFP1".to_vec();
    for word in [48_000_u32, 1, frames] {
        bytes.extend(word.to_le_bytes());
    }
    for n in 0..frames {
        let v = 0.5 * (TAU * 440.0 * f64::from(n) / 48_000.0).sin();
        bytes.extend((v as f32).to_le_bytes());
    }
    Vec::leak(bytes)
}

fn sampler(step: Step, pitch: f32) -> Vec<f32> {
    let patch = Patch::from_json(
        r#"{"modules": [{"slot": 0, "type": "confu.sampler", "params": {"level": 1},
            "data": [[0,0,0,0,0,0,0,0,0,0,0,0,0,0,0,0,0]]}], "output": [0, "l", "r"]}"#,
        &confu_modules::MODULES,
    )
    .unwrap();
    let mut e = Engine::with_patch(&confu_modules::MODULES, SR, BLOCK, &patch);
    assert!(e.install_sample([0; 32], Sample::from_canonical(sine()).unwrap()));
    e.set_step(step);
    e.note(0, true, pitch, 1.0);
    let (left, _) = confu_render::render_engine(&mut e, 24_000);
    left
}

#[test]
fn pattern_b10_draft_changes_only_pitched_sampler_reads() {
    // At unity speed nothing is interpolated: the draft is the same bits.
    let bits = |x: Vec<f32>| x.into_iter().map(f32::to_bits).collect::<Vec<_>>();
    assert_eq!(
        bits(sampler(Step::Full, 0.0)),
        bits(sampler(Step::Draft, 0.0))
    );
    // Off unity the draft read differs, but only just: same timing, same
    // level, the error far below the note.
    for semitones in [-5.0, 7.0] {
        let (full, draft) = (
            sampler(Step::Full, semitones / 12.0),
            sampler(Step::Draft, semitones / 12.0),
        );
        assert_ne!(full, draft, "{semitones:+}: the draft read is in use");
        let power =
            |x: &mut dyn Iterator<Item = f32>| x.map(|v| f64::from(v) * f64::from(v)).sum::<f64>();
        let signal = power(&mut full.iter().copied());
        let error = power(&mut full.iter().zip(&draft).map(|(a, b)| a - b));
        let db = 10.0 * (error / signal).log10();
        assert!(db < -75.0, "{semitones:+}: draft error {db:.1} dB");
    }
}
