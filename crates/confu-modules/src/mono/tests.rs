use super::*;
use std::vec;
use std::vec::Vec;

const SR: f32 = 48_000.0;

fn synth() -> Mono {
    let mut m = Mono::new();
    m.prepare(&PrepareContext {
        sample_rate: SR,
        max_block: 128,
    });
    m
}

fn run(m: &mut Mono, ms: f32) -> Vec<f32> {
    let mut buf = vec![0.0; (ms * 0.001 * SR) as usize];
    m.render(&mut buf, &Transport::default());
    buf
}

#[test]
fn low_note_priority_keeps_the_lower_key_and_single_triggers() {
    let mut m = synth();
    m.note_on(0.0, 1.0);
    run(&mut m, 200.0);
    let level = m.amp_env.value();
    m.note_on(1.0, 1.0); // higher key while the low one is held
    assert_eq!(m.target, 0.0, "low note wins");
    m.note_off(0.0);
    assert_eq!(m.target, 1.0, "the remaining key sounds");
    run(&mut m, 5.0);
    assert!(
        m.amp_env.value() <= level + 1.0e-3,
        "no restart: single trigger"
    );
    m.params[PRIORITY] = 1.0;
    m.note_on(-1.0, 1.0);
    assert_eq!(m.target, -1.0, "last note wins");
}

#[test]
fn glide_covers_95_percent_in_its_time_on_every_note() {
    let mut m = synth();
    m.params[GLIDE] = 300.0;
    m.note_on(0.0, 1.0);
    run(&mut m, 50.0);
    m.note_off(0.0);
    run(&mut m, 50.0);
    // A detached note still glides from where the pitch was.
    m.note_on(1.0, 1.0);
    run(&mut m, 300.0);
    assert!((m.pitch - 0.95).abs() < 0.01, "{}", m.pitch);
}

#[test]
fn osc3_off_the_keys_holds_its_pitch() {
    let mut m = synth();
    m.params[OSC3_KEYS] = 0.0;
    m.params[OSC3_RANGE] = 0.0; // Lo
    m.params[DRIFT] = 0.0;
    m.note_on(1.0, 1.0);
    run(&mut m, 10.0);
    let first = m.vcos[2].hz;
    m.note_off(1.0);
    m.note_on(-1.0, 1.0);
    run(&mut m, 10.0);
    assert_eq!(m.vcos[2].hz, first, "two octaves apart, same LFO rate");
    // Lo at C4 with the default −0.06 semitone tune: about 2 Hz.
    assert!((first - 2.037).abs() < 0.005, "{first}");
    let c3 = math::pitch_to_hz(-1.0);
    assert!((m.vcos[0].hz - c3).abs() < 0.5, "osc 1 follows the key");
}

/// Fundamental amplitude at 110 Hz with both oscillators (saws) at
/// mixer level `mix`, through an open filter.
fn fundamental(mix: f32) -> f64 {
    let mut m = synth();
    m.params[OSC1_LEVEL] = mix;
    m.params[OSC2_LEVEL] = mix;
    m.params[OSC2_TUNE] = 0.0;
    m.params[CUTOFF] = 18_000.0;
    m.params[EMPHASIS] = 0.0;
    m.params[CONTOUR] = 0.0;
    m.params[KEY_TRACK] = 0.0;
    m.params[DRIFT] = 0.0;
    m.params[A_SUSTAIN] = 1.0;
    m.reset(&m.params.clone());
    m.note_on(-1.25, 1.0); // A2 = 110 Hz
    run(&mut m, 500.0);
    let x = run(&mut m, 1_000.0); // 110 whole periods
    let w = core::f64::consts::TAU * 110.0 / f64::from(SR);
    let (mut a, mut b) = (0.0f64, 0.0f64);
    for (i, s) in x.iter().enumerate() {
        a += f64::from(*s) * (w * i as f64).sin();
        b += f64::from(*s) * (w * i as f64).cos();
    }
    (a * a + b * b).sqrt()
}

#[test]
fn mixer_levels_overload_into_compression() {
    let db = |a: f32, b: f32| 20.0 * (fundamental(b) / fundamental(a)).log10();
    // Quiet levels are nearly linear: doubling is close to +6 dB.
    let quiet = db(0.05, 0.1);
    assert!((quiet - 6.02).abs() < 0.3, "{quiet}");
    // Two oscillators at full overload the mixer: doubling gains less.
    let loud = db(0.5, 1.0);
    assert!(loud < 4.5, "{loud}");
}

#[test]
fn full_loop_stays_bounded_and_release_reaches_silence() {
    let mut m = synth();
    m.params[LOOP] = 1.0;
    m.params[EMPHASIS] = 1.0;
    m.reset(&m.params.clone());
    m.note_on(-2.0, 1.0);
    let held = run(&mut m, 2_000.0);
    assert!(held.iter().all(|s| s.is_finite() && s.abs() < 2.0));
    m.note_off(-2.0);
    run(&mut m, 200.0);
    let tail = run(&mut m, 100.0);
    assert!(tail.iter().all(|s| s.abs() < 1.0e-6));
}

/// Plays `frames` through `process` in blocks of `block` with the
/// transport running at 120 BPM: one note held throughout.
fn play(m: &mut Mono, frames: usize, block: usize) -> Vec<f32> {
    let mut out = vec![0.0; frames];
    let params = m.params;
    let on = [Event::new(
        0,
        EventKind::NoteOn {
            id: confu_sdk::NoteId(0),
            pitch: -1.0,
            velocity: 1.0,
        },
    )];
    let mut frame = 0;
    while frame < frames {
        let n = block.min(frames - frame);
        let transport = Transport {
            playing: true,
            tempo: 120.0,
            sample_rate: f64::from(SR),
            frame: frame as u64,
            restarted: frame == 0,
            ..Transport::default()
        };
        let mut buf = [&mut out[frame..frame + n]];
        let mut q = confu_sdk::EventQueue::new();
        m.process(&mut ProcessContext {
            connected_inputs: 0,
            frames: n,
            params: &params,
            events: if frame == 0 { &on } else { &[] },
            events_out: &mut q,
            transport: &transport,
            inputs: &[],
            outputs: &mut buf,
        });
        frame += n;
    }
    out
}

fn base() -> Mono {
    let mut m = synth();
    m.params[DRIFT] = 0.0;
    m.reset(&m.params.clone());
    m
}

#[test]
fn velocity_off_ignores_velocity_and_on_takes_from_soft_notes() {
    let render = |vel_loudness: f32, velocity: f32| {
        let mut m = base();
        m.params[VEL_LOUDNESS] = vel_loudness;
        m.reset(&m.params.clone());
        m.note_on(-1.0, velocity);
        run(&mut m, 300.0)
    };
    assert_eq!(
        render(0.0, 0.3),
        render(0.0, 1.0),
        "v1 behaviour: velocity-blind"
    );
    let peak = |x: &[f32]| x.iter().fold(0.0f32, |a, s| a.max(s.abs()));
    let ratio = peak(&render(1.0, 0.5)) / peak(&render(1.0, 1.0));
    assert!((ratio - 0.5).abs() < 0.05, "{ratio}");
}

#[test]
fn retrig_restarts_the_contours_on_a_new_key_and_legato_does_not() {
    for (retrigger, restarts) in [(0.0, false), (1.0, true)] {
        let mut m = base();
        m.params[RETRIGGER] = retrigger;
        m.params[F_SUSTAIN] = 0.0;
        m.params[F_DECAY] = 50.0;
        m.reset(&m.params.clone());
        m.note_on(-1.0, 1.0);
        run(&mut m, 400.0);
        assert!(m.filter_env.value() < 0.01);
        m.note_on(-0.5, 1.0);
        run(&mut m, 10.0);
        assert_eq!(
            m.filter_env.value() > 0.5,
            restarts,
            "retrigger {retrigger}"
        );
    }
}

#[test]
fn bend_moves_the_keyed_oscillators_by_its_range() {
    let mut m = base();
    m.params[BEND] = 1.0;
    m.params[BEND_RANGE] = 1.0; // 2 semitones
    m.reset(&m.params.clone());
    m.note_on(0.0, 1.0);
    run(&mut m, 50.0);
    let up = math::pitch_to_hz(2.0 / 12.0);
    assert!((m.vcos[0].hz - up).abs() < 0.05, "{} vs {up}", m.vcos[0].hz);
}

#[test]
fn the_filter_contour_as_source_a_opens_the_filter_with_the_contour() {
    let cutoff_at_peak = |amount: f32| {
        let mut m = base();
        m.params[MOD_A] = 1.0;
        m.params[MOD_FILTER] = 1.0;
        m.params[MOD_AMOUNT] = amount;
        m.params[CONTOUR] = 0.0;
        m.params[F_ATTACK] = 1.0;
        m.reset(&m.params.clone());
        m.note_on(-1.0, 1.0);
        run(&mut m, 3.0);
        m.cutoff_hz
    };
    let ratio = cutoff_at_peak(1.0) / cutoff_at_peak(0.0);
    // Contour at its peak (~1) times three octaves of filter modulation.
    assert!(ratio > 6.0 && ratio < 8.5, "{ratio}");
}

#[test]
fn sample_and_hold_steps_once_per_lfo_cycle() {
    let mut m = base();
    m.params[MOD_B] = 2.0;
    m.params[MOD_MIX] = 1.0;
    m.params[MOD_AMOUNT] = 1.0;
    m.params[LFO_RATE] = 10.0;
    m.reset(&m.params.clone());
    m.note_on(-1.0, 1.0);
    let mut seen = Vec::new();
    for _ in 0..1_000 {
        run(&mut m, 1.0);
        seen.push(m.modulation);
    }
    let steps = seen.windows(2).filter(|w| w[0] != w[1]).count();
    // One second at 10 Hz: ten holds (the first may start mid-cycle).
    assert!((9..=11).contains(&steps), "{steps}");
}

#[test]
fn a_synced_lfo_is_identical_at_any_block_size() {
    let make = || {
        let mut m = base();
        m.params[MOD_B] = 1.0;
        m.params[MOD_MIX] = 1.0;
        m.params[MOD_AMOUNT] = 0.7;
        m.params[MOD_FILTER] = 1.0;
        m.params[LFO_SYNC] = 4.0; // 1/8
        m.reset(&m.params.clone());
        m
    };
    let a = play(&mut make(), 48_000, 128);
    let b = play(&mut make(), 48_000, 37);
    assert!(a.iter().zip(&b).all(|(x, y)| x.to_bits() == y.to_bits()));
    assert!(a.iter().any(|s| s.abs() > 0.01));
}
