//! The first two-source monitoring and performance path.

use confu_assets::{Sample, parse_key};
use confu_engine::{Activity, Engine, Patch};
use confu_modules::{MODULES, deck};
use confu_song::{Cue, Project, SampleRef, blend::compile_blend, compile};

const RATE: u32 = 48_000;
const SOURCE_FRAMES: u32 = 96_000;
const FRAMES: usize = 256;
type Stereo = [[f32; FRAMES]; 2];

fn asset() -> (SampleRef, Sample) {
    let mut pcm = b"CFP1".to_vec();
    for word in [RATE, 1, SOURCE_FRAMES] {
        pcm.extend_from_slice(&word.to_le_bytes());
    }
    for i in 0..SOURCE_FRAMES {
        let sample: f32 = if i < 10_000 { 0.125 } else { -0.125 };
        pcm.extend_from_slice(&sample.to_le_bytes());
    }
    let take = SampleRef {
        hash: "b0".repeat(32),
        name: "Take".to_owned(),
        bytes: pcm.len(),
    };
    (take, Sample::from_canonical(&pcm).unwrap())
}

fn render(engine: &mut Engine) -> [Stereo; 3] {
    let mut buses = [[[0.0; FRAMES]; 2]; 3];
    let [[l, r], [cl, cr], [rl, rr]] = &mut buses;
    engine.process_buses([l, r], [cl, cr], [rl, rr]);
    buses
}

#[test]
fn set_first_blend_preserves_gb1_and_keeps_closed_deck_cue_out_of_capture() {
    let project = Project::factory();
    let cue = Cue::first(&project);
    let (take, sample) = asset();
    let blend = compile_blend(&project, cue, &take).unwrap();
    let patch = Patch::from_json(&blend.patch.to_json(), &MODULES).unwrap();
    let plain = Patch::from_json(&compile(&project, cue).to_json(), &MODULES).unwrap();
    let mut engine = Engine::with_patch(&MODULES, RATE as f32, 128, &patch);
    let mut reference = Engine::with_patch(&MODULES, RATE as f32, 128, &plain);
    assert!(engine.install_sample(parse_key(&take.hash).unwrap(), sample));
    engine.play();
    reference.play();

    let [program, cue, capture] = render(&mut engine);
    assert_eq!(cue, [[0.0; FRAMES]; 2], "PL-1 loads paused");
    assert_eq!(program, render(&mut reference)[0]);
    assert_eq!(capture, program);

    assert!(engine.set_param_by_id(blend.deck as usize, "play", 1.0));
    let [program, cue, capture] = render(&mut engine);
    assert!(
        cue[0].iter().any(|&x| x > 0.1),
        "cue is audible with the fader closed"
    );
    assert_eq!(cue[0], cue[1]);
    assert_eq!(program, render(&mut reference)[0]);
    assert_eq!(capture, program);
    // The play fade ends a little late: the mixer lines the deck up with
    // GB-1's oversampled tracks (B5).
    let [program, cue, _] = render(&mut engine);
    assert!(cue[0][..64].iter().any(|&x| x < 0.125));
    assert_eq!(program, render(&mut reference)[0]);

    assert!(engine.set_param_by_id(blend.mixer as usize, "ch2_fader", 1.0));
    let [program, cue, capture] = render(&mut engine);
    assert_ne!(
        program,
        render(&mut reference)[0],
        "the deck reaches program after fading in"
    );
    assert_eq!(capture, program);
    assert!(cue[0].iter().all(|&x| x == 0.125));
    engine.stop();
    let mut readout = [0.0];
    engine.telemetry(blend.deck as usize, &mut readout);
    let before = readout[0];
    assert!(render(&mut engine)[1][0].iter().all(|&x| x == 0.125));
    engine.telemetry(blend.deck as usize, &mut readout);
    assert_eq!(
        readout[0],
        before + FRAMES as f32,
        "GB-1 Stop does not stop PL-1"
    );
}

#[test]
fn set_deck_seek_crossfades_during_play_and_queues_the_latest_position() {
    let project = Project::factory();
    let (take, sample) = asset();
    let blend = compile_blend(&project, Cue::first(&project), &take).unwrap();
    let patch = Patch::from_json(&blend.patch.to_json(), &MODULES).unwrap();
    let mut engine = Engine::with_patch(&MODULES, RATE as f32, 128, &patch);
    let slot = blend.deck as usize;
    assert!(engine.install_sample(parse_key(&take.hash).unwrap(), sample));
    assert!(engine.set_param_by_id(slot, "play", 1.0));
    render(&mut engine);
    render(&mut engine); // the play fade, late by the mixer's alignment (B5)
    assert!(engine.write_data(slot, deck::SEEK, &[20_000.0]));
    let mut hot = [[0.0; 128]; 6];
    let [l, r, cl, cr, rl, rr] = &mut hot;
    engine.process_buses([l, r], [cl, cr], [rl, rr]);
    assert_eq!(cl[0], 0.125);
    assert!(
        cl[127] < 0.1,
        "a crossfade towards the new place is under way"
    );
    assert!(cl.windows(2).all(|pair| (pair[1] - pair[0]).abs() < 0.002));
    assert!(engine.write_data(slot, deck::SEEK, &[30_000.0]));
    assert!(engine.write_data(slot, deck::SEEK, &[1_000.0]));
    let cue = render(&mut engine)[1][0];
    assert!(cue.windows(2).all(|pair| (pair[1] - pair[0]).abs() < 0.002));
    render(&mut engine);
    let mut readout = [0.0];
    engine.telemetry(slot, &mut readout);
    assert!((1_300.0..1_512.0).contains(&readout[0]));

    let next = compile_blend(&project, Cue::first(&project), &take).unwrap();
    let carry = blend.carry(&next);
    assert!(carry.contains(&(blend.deck, next.deck)));
    let mut other = take;
    other.hash = "e8".repeat(32);
    let different = compile_blend(&project, Cue::first(&project), &other).unwrap();
    assert!(
        !blend
            .carry(&different)
            .contains(&(blend.deck, different.deck))
    );
}

#[test]
fn set_the_deck_sleeps_at_eof_and_wakes_for_a_cue() {
    let project = Project::factory();
    let (take, sample) = asset();
    let blend = compile_blend(&project, Cue::first(&project), &take).unwrap();
    let patch = Patch::from_json(&blend.patch.to_json(), &MODULES).unwrap();
    let mut engine = Engine::with_patch(&MODULES, RATE as f32, 128, &patch);
    let slot = blend.deck as usize;
    assert!(engine.install_sample(parse_key(&take.hash).unwrap(), sample));
    assert!(engine.set_param_by_id(slot, "play", 1.0));
    assert!(engine.write_data(slot, deck::SEEK, &[SOURCE_FRAMES as f32 - 40.0]));
    for _ in 0..4 {
        render(&mut engine);
    }
    assert_eq!(engine.activity(slot), Some(Activity::Asleep));
    assert_eq!(render(&mut engine)[1], [[0.0; FRAMES]; 2]);
    assert!(engine.write_data(slot, deck::SEEK, &[100.0]));
    assert!(render(&mut engine)[1][0].iter().any(|&x| x > 0.05));
    assert_ne!(engine.activity(slot), Some(Activity::Asleep));
}

#[test]
fn studio_blend_monitor_reads_program_and_cue_on_the_capture_clock() {
    let project = Project::factory();
    let cue = Cue::first(&project);
    let (take, _) = asset();
    let mut blend = compile_blend(&project, cue, &take).unwrap();
    blend.patch.cue = Some((blend.mixer, "phones_l", "phones_r"));
    let patch = Patch::from_json(&blend.patch.to_json(), &MODULES).unwrap();
    let engine = || {
        let mut engine = Engine::with_patch(&MODULES, RATE as f32, 128, &patch);
        assert!(engine.install_sample(parse_key(&take.hash).unwrap(), asset().1));
        assert!(engine.set_param_by_id(blend.deck as usize, "play", 1.0));
        assert!(engine.set_param_by_id(blend.mixer as usize, "phones_level", 1.0));
        engine.play();
        engine
    };
    let mut monitor = engine();
    let mut capture = engine();
    let [[mut l, mut r], [mut cl, mut cr]] = [[[0.0; FRAMES]; 2]; 2];
    assert!(monitor.process_with_cue([&mut l, &mut r], [&mut cl, &mut cr]));
    let [program, cue, recording] = render(&mut capture);
    assert_eq!([l, r], program);
    assert_eq!(recording, program);
    assert_eq!([cl, cr], cue);
    assert!(cl.iter().any(|&value| value > 0.1));

    let mut plain = Engine::new(&MODULES, RATE as f32, 128);
    assert!(!plain.process_with_cue([&mut l, &mut r], [&mut cl, &mut cr]));
    assert_eq!([l, r], [[0.0; FRAMES]; 2]);
    assert_eq!([cl, cr], cue);
}
