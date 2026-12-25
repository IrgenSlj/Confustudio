//! Playback and asset publication through the engine.

use confu_assets::{Sample, SampleBuilder};
use confu_engine::{Engine, Patch};
use confu_modules::sampler;

const SOURCE: &str = r#"{"modules":[{"slot":4,"type":"confu.sampler",
    "params":{"level":1},"data":[[0,0,0,0,0,0,0,0,0,0,0,0,0,0,0,0,0]]}],
    "output":[4,"l","r"]}"#;

fn source(left: &[f32], right: &[f32]) -> Vec<u8> {
    let mut bytes = b"CFP1".to_vec();
    for word in [48_000_u32, 2, left.len() as u32] {
        bytes.extend(word.to_le_bytes());
    }
    for value in left.iter().chain(right) {
        bytes.extend(value.to_le_bytes());
    }
    bytes
}

#[test]
fn unity_preserves_each_channel_and_partial_pages_stay_silent() {
    let patch = Patch::from_json(SOURCE, &confu_modules::MODULES).unwrap();
    let mut engine = Engine::with_patch(&confu_modules::MODULES, 48_000.0, 3, &patch);
    let left = [0.125, -0.5, 0.25, 0.125, 0.0];
    let right = [0.25, 0.625, -0.5, 0.25, 0.0];
    let bytes = source(&left, &right);
    let mut sample = SampleBuilder::new(&bytes[..16]).unwrap();
    sample.append(&bytes[16..24]).unwrap();
    engine.note(4, true, 0.0, 1.0);
    let (mut l, mut r) = ([1.0; 8], [1.0; 8]);
    engine.process(&mut l, &mut r);
    assert_eq!(l, [0.0; 8]);
    assert_eq!(r, [0.0; 8]);
    sample.append(&bytes[24..]).unwrap();
    assert!(engine.install_sample([0; 32], sample.finish().unwrap()));

    engine.note(4, true, 0.0, 1.0);
    engine.process(&mut l, &mut r);
    assert_eq!(&l[..5], &left);
    assert_eq!(&r[..5], &right);
    assert_eq!(&l[5..], &[0.0; 3]);
    assert_eq!(&r[5..], &[0.0; 3]);

    // An octave up reads every other frame through the band-limited kernel
    // (half the source band), not the raw frames, which would alias.
    engine.note(4, true, 1.0, 0.5);
    engine.process(&mut l, &mut r);
    confu_dsp::sinc::init();
    for (k, at) in [0, 2, 4].into_iter().enumerate() {
        let [el, er] = confu_dsp::sinc::read2([&left, &right], at, 0.0, 2.0);
        assert_eq!([l[k], r[k]], [el * 0.5, er * 0.5], "frame {at}");
    }
    assert_eq!([l[3], r[3]], [0.0, 0.0]);
}

#[test]
fn gate_release_and_tail_are_independent_of_render_block_size() {
    let patch = Patch::from_json(SOURCE, &confu_modules::MODULES).unwrap();
    let render = |block| {
        let steady = [0.75; 1024];
        let bytes = source(&steady, &steady);
        let mut engine = Engine::with_patch(&confu_modules::MODULES, 48_000.0, block, &patch);
        assert!(engine.install_sample([0; 32], Sample::from_canonical(&bytes).unwrap()));
        engine.set_param_by_id(4, "gate", 1.0);
        engine.set_param_by_id(4, "release", 2.0);
        engine.note(4, true, 0.0, 1.0);
        let (mut l, mut r) = ([0.0; 500], [0.0; 500]);
        engine.process(&mut l[..173], &mut r[..173]);
        engine.note(4, false, 0.0, 0.0);
        engine.process(&mut l[173..], &mut r[173..]);
        assert_eq!(l, r);
        assert_eq!(l[172], 0.75);
        assert!(l[220] < 0.5 && l[220] > 0.25);
        assert!(l[271..].iter().all(|&x| x == 0.0));
        l
    };
    assert_eq!(render(64), render(257));
}

#[test]
fn an_asset_is_published_once_per_key_within_the_project_budget() {
    let patch = Patch::from_json(SOURCE, &confu_modules::MODULES).unwrap();
    let mut engine = Engine::with_patch(&confu_modules::MODULES, 48_000.0, 64, &patch);
    let sample = || Sample::from_canonical(&source(&[0.5; 8], &[0.5; 8])).unwrap();
    let bytes = sample().header().pcm_bytes();
    let (a, b) = ([1; 32], [2; 32]);
    assert!(!engine.has_sample(&a));
    assert_eq!(engine.missing_samples(), 1, "the sampler waits for its own");
    assert!(engine.install_sample(a, sample()));
    assert!(engine.has_sample(&a) && !engine.has_sample(&b));
    // The same key again is already resident and costs nothing more.
    assert!(engine.install_sample(a, sample()));
    let room = confu_assets::MAX_PROJECT_BYTES - bytes;
    assert!(engine.can_install_sample(room));
    assert!(!engine.can_install_sample(room + 1));
    assert!(engine.install_sample(b, sample()));
    assert!(engine.has_sample(&b));
    assert!(!engine.can_install_sample(room - bytes + 1));
}

#[test]
fn the_engine_holds_the_recordings_of_a_whole_song() {
    let patch = Patch::from_json(SOURCE, &confu_modules::MODULES).unwrap();
    let mut engine = Engine::with_patch(&confu_modules::MODULES, 48_000.0, 64, &patch);
    let sample = || Sample::from_canonical(&source(&[0.5; 8], &[0.5; 8])).unwrap();
    for k in 0..confu_assets::MAX_PROJECT_SAMPLES {
        assert!(engine.install_sample([k as u8; 32], sample()), "asset {k}");
    }
    let mut another = [0; 32];
    another[31] = 1;
    assert!(!engine.install_sample(another, sample()));
    assert!(
        engine.can_install_sample(1),
        "the budget is not what refused"
    );
}

/// A recording of `frames`, each frame's number as its level, and the words
/// that make the piece `start..end` of it pad `pad`.
fn ramp(frames: u32) -> Sample {
    let steps: Vec<f32> = (0..frames).map(|n| n as f32 / 1024.0).collect();
    Sample::from_canonical(&source(&steps, &steps)).unwrap()
}

fn piece(pad: i32, start: u32, end: u32) -> String {
    let key = "0,".repeat(16);
    format!("[{},{key}{pad},{start},0,{end},0,0,1]", pad.max(0))
}

fn kit(params: &str, pieces: &[String]) -> Engine {
    let source = format!(
        r#"{{"modules":[{{"slot":4,"type":"confu.sampler","params":{{"level":1{params}}},
            "data":[{}]}}],"output":[4,"l","r"]}}"#,
        pieces.join(",")
    );
    let patch = Patch::from_json(&source, &confu_modules::MODULES).unwrap();
    let mut engine = Engine::with_patch(&confu_modules::MODULES, 48_000.0, 256, &patch);
    assert!(engine.install_sample([0; 32], ramp(1024)));
    engine
}

fn heard(engine: &mut Engine, frames: usize) -> Vec<f32> {
    let (mut l, mut r) = (vec![1.0; frames], vec![1.0; frames]);
    engine.process(&mut l, &mut r);
    assert_eq!(l, r);
    l.iter().map(|x| x * 1024.0).collect()
}

const PAD: f32 = 1.0 / 12.0;

#[test]
fn each_pad_plays_its_piece_at_its_own_pitch() {
    let mut e = kit("", &[piece(0, 100, 300), piece(5, 600, 800)]);
    e.note(4, true, 5.0 * PAD, 1.0);
    let out = heard(&mut e, 256);
    assert_eq!(out[..100], (600..700).map(|n| n as f32).collect::<Vec<_>>());
    assert!(
        out[200..].iter().all(|&x| x == 0.0),
        "it ends where it ends"
    );
    e.note(4, true, 3.0 * PAD, 1.0);
    assert!(
        heard(&mut e, 256).iter().all(|&x| x == 0.0),
        "a pad without a piece is silent"
    );
}

#[test]
fn a_pad_cuts_itself_and_the_others_ring_on() {
    let mut e = kit("", &[piece(0, 0, 1000), piece(1, 512, 1000)]);
    e.note(4, true, 0.0, 1.0);
    heard(&mut e, 64);
    e.note(4, true, PAD, 1.0);
    let both = heard(&mut e, 64);
    assert_eq!(both[10], 74.0 + 522.0);
    e.note(4, true, 0.0, 1.0);
    heard(&mut e, 64);
    // Pad 0 again from its start, pad 1 on; the first pad 0 has gone.
    assert_eq!(heard(&mut e, 1)[0], 64.0 + 640.0);

    let mut one = kit(r#","voices":1"#, &[piece(0, 0, 1000), piece(1, 512, 1000)]);
    one.note(4, true, 0.0, 1.0);
    heard(&mut one, 64);
    one.note(4, true, PAD, 1.0);
    heard(&mut one, 64);
    assert_eq!(
        heard(&mut one, 1)[0],
        576.0,
        "with one voice a pad cuts every other"
    );
}

#[test]
fn start_length_and_direction_choose_a_part_of_the_piece() {
    let mut e = kit(r#","start":0.5,"length":0.5"#, &[piece(0, 200, 600)]);
    e.note(4, true, 0.0, 1.0);
    let out = heard(&mut e, 256);
    assert_eq!(out[..40], (400..440).map(|n| n as f32).collect::<Vec<_>>());
    assert!(out[100..].iter().all(|&x| x == 0.0));
    let mut e = kit(r#","reverse":1"#, &[piece(0, 200, 600)]);
    e.note(4, true, 0.0, 1.0);
    assert_eq!(
        heard(&mut e, 40),
        (560..600).rev().map(|n| n as f32).collect::<Vec<_>>()
    );
}

/// To cut a recording by ear, it plays from its first frame to its last,
/// however it is cut and set.
#[test]
fn sampler_taps_a_note_past_the_keys_plays_the_whole_recording() {
    let set = r#","start":0.5,"length":0.5,"reverse":1,"loop":1"#;
    let mut e = kit(set, &[piece(0, 100, 300), piece(1, 600, 800)]);
    e.note(4, true, sampler::WHOLE + 1.0, 1.0);
    let out = heard(&mut e, 1_100);
    let ramp: Vec<_> = (0..900).map(|n| n as f32).collect();
    assert_eq!(out[..900], ramp);
    assert!(out[1_024..].iter().all(|&x| x == 0.0), "it ends");
    e.note(4, true, sampler::WHOLE, 1.0);
    heard(&mut e, 64);
    e.note(4, false, sampler::WHOLE, 0.0);
    let out = heard(&mut e, 1_024);
    assert!(out[800..].iter().all(|&x| x == 0.0), "let go, it stops");
}

#[test]
fn eight_notes_sound_and_a_ninth_takes_the_oldest() {
    let mut e = kit("", &[piece(-1, 0, 0)]);
    for n in 0..9 {
        e.note(4, true, n as f32 * PAD, 0.1);
        heard(&mut e, 1);
    }
    heard(&mut e, 64);
    assert_eq!(e.voices(4), (8, 8));
}

/// A song's file may name any gain up to 4. Far below what is heard, the step down to silence rounds to nothing, and
/// the ninth note once waited for ever for one to end.
#[test]
fn a_note_too_quiet_to_hear_still_ends() {
    let whisper = piece(-1, 0, 0).replace(",1]", ",1e-44]");
    let mut e = kit("", &[whisper]);
    for n in 0..9 {
        e.note(4, true, n as f32 * PAD, 0.1);
        heard(&mut e, 1);
    }
    heard(&mut e, 64);
    assert_eq!(e.voices(4), (8, 8));
}

/// A sampler of one recording over the keys, at `rate`.
fn keys(rate: f32, params: &str, pcm: &[f32]) -> Engine {
    let json = SOURCE.replace(r#""level":1"#, &format!(r#""level":1{params}"#));
    let patch = Patch::from_json(&json, &confu_modules::MODULES).unwrap();
    let mut engine = Engine::with_patch(&confu_modules::MODULES, rate, 256, &patch);
    let sample = Sample::from_canonical(&source(pcm, pcm)).unwrap();
    assert!(engine.install_sample([0; 32], sample));
    engine
}

const HARD: &str = r#","character":1"#;
const CRUNCH: &str = r#","character":2"#;

/// What is heard of a tone of `level` at `hz`: how loud it is itself, and
/// everything else up to 10 kHz beside it, both in dB.
fn tone(character: &str, hz: usize, level: f64) -> (f64, f64) {
    const FRAMES: usize = 4_800;
    let turn = |hz: usize, n: usize| std::f64::consts::TAU * ((hz * n) % 48_000) as f64 / 48e3;
    let pcm = (0..12_000).map(|n| (level * turn(hz, n).sin()) as f32);
    let mut e = keys(48_000.0, character, &pcm.collect::<Vec<_>>());
    e.note(4, true, 0.0, 1.0);
    let out = &heard(&mut e, 2 * FRAMES)[FRAMES..];
    let size = |hz: usize| {
        let (mut a, mut b) = (0.0, 0.0);
        for (n, &x) in out.iter().enumerate() {
            let (sin, cos) = turn(hz, n).sin_cos();
            a += f64::from(x) * sin;
            b += f64::from(x) * cos;
        }
        2.0 * a.hypot(b) / (FRAMES as f64 * 1_024.0)
    };
    let others = (10..=10_000).step_by(10).filter(|&f| f != hz);
    let rest = others.map(|f| size(f).powi(2)).sum::<f64>().sqrt();
    let db = |x: f64| 20.0 * x.max(1e-9).log10();
    (db(size(hz) / level), db(rest / size(hz)))
}

/// Four output frames to each of the machine's: what it holds shows bare.
#[test]
fn sampler_character_crunch_holds_even_steps_and_tunes_by_repeating_them() {
    let ramp: Vec<f32> = (0..4_000).map(|n| n as f32 / 4_096.0).collect();
    for (pitch, holds) in [(1.0, 4), (0.0, 4), (-1.0, 8), (-2.0, 16)] {
        let mut e = keys(104_160.0, CRUNCH, &ramp);
        e.note(4, true, pitch, 1.0);
        let out = heard(&mut e, 2_048);
        for (n, held) in out[holds..].chunks_exact(holds).enumerate() {
            // The first frame of each is the edge itself.
            let (step, places) = (held[1], 2.0 * held[1]);
            assert!(
                held[1..].iter().all(|x| *x == step),
                "{pitch} {n}: {held:?}"
            );
            assert_eq!(places, places.round(), "12 bits");
            // One of the machine's frames, or two when an octave up drops
            // every other, is so many of the ramp's.
            let far = (n + 1) as f32 * if pitch > 0.0 { 2.0 } else { 1.0 } * 48_000.0 / 26_040.0;
            assert!(
                (step * 4.0 - far).abs() < 2.5 || n < 40,
                "{pitch} {n}: {step}"
            );
        }
    }
}

/// HARD's noise follows the sound down; CRUNCH's stays where it is.
#[test]
fn sampler_character_hard_hides_its_noise_and_crunch_does_not() {
    let noise = |character, level| tone(character, 1_010, level).1;
    let hard = [0.8, 0.02].map(|level| noise(HARD, level));
    assert!(
        hard.iter().all(|db| (-70.0..-55.0).contains(db)),
        "{hard:.1?}"
    );
    let crunch = [0.8, 0.02].map(|level| noise(CRUNCH, level));
    assert!(crunch[0] < -70.0 && crunch[1] > -50.0, "{crunch:.1?}");
    let clean = noise("", 0.8);
    assert!(clean < -100.0, "CLEAN adds nothing: {clean:.1}");
}

#[test]
fn sampler_character_closes_the_top_a_little_and_a_lot() {
    let top = |character, hz| tone(character, hz, 0.5).0;
    let hard = [17_000, 22_000].map(|hz| top(HARD, hz));
    assert!(hard[0] > -1.0 && hard[1] < -40.0, "{hard:.1?}");
    let crunch = [10_000, 15_500].map(|hz| top(CRUNCH, hz));
    assert!(crunch[0] > -5.0 && crunch[1] < -40.0, "{crunch:.1?}");
}

/// Played backwards, over the end, two octaves up: no
/// character reads outside the piece or goes quiet.
#[test]
fn sampler_character_plays_every_way_a_piece_can() {
    for character in [HARD, CRUNCH] {
        for way in [r#","reverse":1"#, r#","tune":24"#, r#","start":0.9"#] {
            let mut e = kit(&format!("{character}{way}"), &[piece(0, 200, 1_000)]);
            e.note(4, true, 0.0, 1.0);
            let out = heard(&mut e, 256);
            assert!(
                out[2..20].iter().all(|x| (150.0..1_024.0).contains(x)),
                "{way}"
            );
        }
    }
}

/// Held, a piece plays from its start to its end and then its loop again and
/// again; let go, it stops, though it is set to play as one shot.
#[test]
fn sampler_loop_goes_round_while_it_is_held() {
    let mut e = kit(
        r#","loop":1,"loop_from":0.5,"blend":0"#,
        &[piece(0, 100, 900)],
    );
    e.note(4, true, 0.0, 1.0);
    let out = heard(&mut e, 4000);
    let at = |frame: usize| out[frame].round() as usize;
    assert_eq!([at(0), at(399), at(700)], [100, 499, 800]);
    // The last millisecond of a round fades: nothing to blend with.
    for round in 1..8 {
        let first = 400 + round * 400;
        assert_eq!([at(first), at(first + 300)], [500, 800], "round {round}");
    }
    e.note(4, false, 0.0, 0.0);
    let after = heard(&mut e, 20_000);
    assert!(after[19_000..].iter().all(|&x| x == 0.0), "let go");
}

/// There and back plays the loop backwards every other time, and turns
/// without a jump.
#[test]
fn sampler_loop_goes_there_and_back() {
    let mut e = kit(r#","loop":2,"loop_from":0.5"#, &[piece(0, 100, 900)]);
    e.note(4, true, 0.0, 1.0);
    let out = heard(&mut e, 3000);
    let at = |frame: usize| out[frame].round() as usize;
    assert_eq!([at(799), at(800), at(900)], [899, 898, 798]);
    assert_eq!([at(799 + 399), at(799 + 400)], [500, 501]);
    let jump = out.windows(2).map(|w| (w[1] - w[0]).abs());
    assert!(jump.fold(0.0, f32::max) < 1.5);
}

/// Blend fades the end of the loop into what comes before its start: a tone
/// that does not fit the loop goes round without a click, whichever way and
/// however it is read, and in blocks of any size.
#[test]
fn sampler_loop_blends_its_ends() {
    let tone: Vec<f32> = (0..9600)
        .map(|n| 0.5 * (std::f32::consts::TAU * 210.7 * n as f32 / 48_000.0).sin())
        .collect();
    let step = |params: &str| {
        let mut e = keys(48_000.0, params, &tone);
        e.note(4, true, 0.0, 1.0);
        let out = heard(&mut e, 40_000);
        assert!(out[39_000..].iter().any(|x| x.abs() > 200.0), "{params}");
        let steps = out.windows(2).map(|w| (w[1] - w[0]).abs());
        steps.fold(0.0, f32::max)
    };
    let smooth = 512.0 * std::f32::consts::TAU * 210.7 / 48_000.0;
    let looped = r#","loop":1,"loop_from":0.4,"blend":0.3"#;
    assert!(step(looped) < 1.2 * smooth, "{}", step(looped));
    let back = format!(r#"{looped},"reverse":1"#);
    assert!(step(&back) < 1.2 * smooth, "{}", step(&back));
    // CRUNCH holds its samples: its steps are larger, and stay so.
    let crunch = |more: &str| step(&format!(r#"{more},"character":2"#));
    assert!(crunch(looped) < 1.2 * crunch(r#","loop":2,"loop_from":0.4"#));
    assert!(step(r#","loop":1,"loop_from":0.4,"blend":0"#) > 1.5 * smooth);
}
