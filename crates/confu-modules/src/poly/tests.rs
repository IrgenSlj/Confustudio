extern crate std;
use super::*;
use std::vec;
use std::vec::Vec;

const SR: f32 = 48_000.0;

fn synth() -> Poly {
    let mut m = Poly::new();
    m.prepare(&PrepareContext {
        sample_rate: SR,
        max_block: 128,
    });
    m.reset(&m.params.clone());
    m
}

/// Renders `ms` with the transport stopped; returns (left, right).
fn run(m: &mut Poly, ms: f32) -> (Vec<f32>, Vec<f32>) {
    let n = (ms * 0.001 * SR) as usize;
    let (mut l, mut r) = (vec![0.0; n], vec![0.0; n]);
    m.render(&mut l, &mut r, &Transport::default());
    (l, r)
}

fn with(params: &[(usize, f32)]) -> Poly {
    let mut m = synth();
    for &(i, v) in params {
        m.params[i] = v;
    }
    m.reset(&m.params.clone());
    m
}

fn sounding(m: &Poly) -> usize {
    m.voices.iter().filter(|v| v.active(m.gate_mode())).count()
}

#[test]
fn a_chord_takes_eight_voices_and_a_ninth_steals_cleanly() {
    let mut m = synth();
    for n in 0..VOICES {
        m.key_on(n as f32 / 12.0, 1.0);
    }
    run(&mut m, 50.0);
    assert_eq!(sounding(&m), VOICES);
    m.key_on(0.75, 1.0);
    let (l, _) = run(&mut m, 50.0);
    assert_eq!(sounding(&m), VOICES);
    // The steal fades: no sample-to-sample jump bigger than the wave's.
    let jump = l
        .windows(2)
        .map(|w| (w[1] - w[0]).abs())
        .fold(0.0, f32::max);
    assert!(jump < 0.2, "{jump}");
}

#[test]
fn round_robin_lets_the_previous_release_ring_under_the_next_note() {
    let mut m = with(&[(RELEASE, 2_000.0)]);
    m.key_on(0.0, 1.0);
    run(&mut m, 100.0);
    m.key_off(0.0);
    m.key_on(0.0, 1.0); // the same pitch retriggers its own voice
    m.key_off(0.0);
    m.key_on(0.25, 1.0);
    run(&mut m, 10.0);
    assert_eq!(sounding(&m), 2, "the tail rings on its own voice");
}

#[test]
fn an_octave_does_not_cancel_the_lower_notes_harmonic() {
    // Two octaves of saws with no filter: the upper note's fundamental
    // and the lower's second harmonic must not cancel, whatever the
    // seeded phases. The 2nd-harmonic bin stays within 6 dB of the sum
    // of the two levels' powers.
    let mut m = with(&[
        (CUTOFF, 20_000.0),
        (CHORUS, 0.0),
        (SUB, 0.0),
        (ENV_AMOUNT, 0.0),
    ]);
    m.key_on(-0.75, 1.0); // A3
    m.key_on(0.25, 1.0); // A4
    run(&mut m, 200.0);
    let (l, _) = run(&mut m, 1_000.0);
    let bin = |f: f64| {
        let w = core::f64::consts::TAU * f / f64::from(SR);
        let (mut a, mut b) = (0.0, 0.0);
        for (i, s) in l.iter().enumerate() {
            a += f64::from(*s) * libm::sin(w * i as f64);
            b += f64::from(*s) * libm::cos(w * i as f64);
        }
        libm::sqrt(a * a + b * b)
    };
    let fundamental = bin(220.0);
    let octave = bin(440.0);
    // A lone saw's 2nd harmonic is half its fundamental; with the upper
    // note on top the bin must hold more than that.
    assert!(octave > 0.6 * fundamental, "{octave} vs {fundamental}");
}

#[test]
fn unison_stacks_six_voices_and_mono_plays_one_legato() {
    let mut m = with(&[(VOICE_MODE, 1.0)]);
    m.key_on(0.0, 1.0);
    run(&mut m, 20.0);
    assert_eq!(sounding(&m), 6);
    let offsets: Vec<f32> = m.voices.iter().map(|v| v.offset).collect();
    assert!(offsets[0] < 0.0 && offsets[5] > 0.0 && (offsets[0] + offsets[5]).abs() < 1.0e-6);

    let mut m = with(&[(VOICE_MODE, 2.0)]);
    m.key_on(0.0, 1.0);
    run(&mut m, 300.0);
    let level = m.voices[0].env.value();
    m.key_on(0.5, 1.0);
    run(&mut m, 5.0);
    assert_eq!(sounding(&m), 1);
    assert_eq!(m.voices[0].pitch, 0.5);
    assert!(
        m.voices[0].env.value() <= level + 1.0e-3,
        "legato: no retrigger"
    );
    m.key_off(0.5);
    assert_eq!(m.voices[0].pitch, 0.0, "back to the held key");
}

#[test]
fn the_arpeggio_walks_up_down_and_both_over_its_range() {
    let notes = |mode: f32, range: f32, steps: i64| {
        let mut m = with(&[(ARP, mode), (ARP_RANGE, range)]);
        for p in [0.0, 4.0 / 12.0, 7.0 / 12.0] {
            m.key_on(p, 1.0);
        }
        (0..steps)
            .map(|n| libm::roundf(m.arp_note(n).0 * 12.0) as i32)
            .collect::<Vec<_>>()
    };
    assert_eq!(notes(1.0, 1.0, 7), [0, 4, 7, 12, 16, 19, 0]);
    assert_eq!(notes(2.0, 0.0, 4), [7, 4, 0, 7]);
    assert_eq!(notes(3.0, 0.0, 6), [0, 4, 7, 4, 0, 4]);
    let random = notes(4.0, 1.0, 64);
    assert!(random.iter().all(|n| [0, 4, 7, 12, 16, 19].contains(n)));
    assert!(random.windows(2).any(|w| w[0] != w[1]));
}

#[test]
fn hold_latches_the_chord_until_a_new_one() {
    let mut m = with(&[(ARP, 1.0), (ARP_HOLD, 1.0)]);
    m.key_on(0.0, 1.0);
    m.key_on(0.25, 1.0);
    m.key_off(0.0);
    m.key_off(0.25);
    assert_eq!(m.arp.pattern.len, 2, "latched");
    m.key_on(0.5, 1.0);
    assert_eq!(m.arp.pattern.len, 1, "a new chord replaces it");
}

/// Plays a held chord with the arpeggio through `process` at `block`,
/// transport running at 120 BPM.
fn arpeggiate(block: usize) -> (Vec<f32>, Vec<f32>) {
    let mut m = with(&[
        (ARP, 3.0),
        (ARP_RANGE, 1.0),
        (LFO_SYNC, 4.0),
        (FILTER_LFO, 0.5),
    ]);
    let params = m.params;
    let frames = 48_000;
    let (mut l, mut r) = (vec![0.0; frames], vec![0.0; frames]);
    let chord = [0.0f32, 0.25, 7.0 / 12.0].map(|pitch| {
        Event::new(
            0,
            EventKind::NoteOn {
                id: confu_sdk::NoteId(0),
                pitch,
                velocity: 0.9,
            },
        )
    });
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
        let mut outs = [&mut l[frame..frame + n], &mut r[frame..frame + n]];
        let mut q = confu_sdk::EventQueue::new();
        m.process(&mut ProcessContext {
            connected_inputs: 0,
            frames: n,
            params: &params,
            events: if frame == 0 { &chord } else { &[] },
            events_out: &mut q,
            transport: &transport,
            inputs: &[],
            outputs: &mut outs,
        });
        frame += n;
    }
    (l, r)
}

#[test]
fn the_arpeggio_and_synced_lfo_are_identical_at_any_block_size() {
    let a = arpeggiate(128);
    let b = arpeggiate(41);
    let same = |x: &[f32], y: &[f32]| x.iter().zip(y).all(|(p, q)| p.to_bits() == q.to_bits());
    assert!(same(&a.0, &b.0) && same(&a.1, &b.1));
    // 1/16 at 120 BPM: a new note every 6000 frames, sounding half.
    let onsets =
        a.0.chunks(6_000)
            .filter(|c| c[..2_900].iter().any(|s| s.abs() > 0.01))
            .count();
    assert_eq!(onsets, 8);
}

#[test]
fn silence_after_the_tail_is_exact_and_the_chorus_is_stereo() {
    let mut m = synth();
    m.key_on(0.0, 1.0);
    let (l, r) = run(&mut m, 300.0);
    assert!(l.iter().zip(&r).any(|(a, b)| a != b), "chorus I is stereo");
    m.key_off(0.0);
    run(&mut m, 2_000.0);
    let (l, r) = run(&mut m, 100.0);
    assert!(l.iter().chain(&r).all(|&s| s == 0.0));
}

#[test]
fn velocity_is_off_by_default_and_takes_level_when_on() {
    let peak = |vel_amp: f32, velocity: f32| {
        let mut m = with(&[(VEL_AMP, vel_amp), (CHORUS, 0.0)]);
        m.key_on(0.0, velocity);
        let (l, _) = run(&mut m, 300.0);
        l.iter().fold(0.0f32, |a, s| a.max(s.abs()))
    };
    assert_eq!(peak(0.0, 0.3), peak(0.0, 1.0));
    let ratio = peak(1.0, 0.5) / peak(1.0, 1.0);
    assert!((ratio - 0.5).abs() < 0.05, "{ratio}");
}

#[test]
fn the_lfo_waits_out_its_delay_after_the_first_key() {
    let mut m = with(&[(LFO_DELAY, 500.0), (OSC_LFO, 1.0)]);
    m.key_on(0.0, 1.0);
    run(&mut m, 100.0);
    assert!(m.lfo_fade > 0.15 && m.lfo_fade < 0.25, "{}", m.lfo_fade);
    run(&mut m, 500.0);
    assert_eq!(m.lfo_fade, 1.0);
}

/// A poly in `mode` at `rate`, played hard: chords that steal from notes
/// still sounding, retriggers, releases, and at last another mode while it
/// sounds, all at uneven places. Gives each run of samples to `heard`.
fn played_hard(rate: f32, mode: usize, mut heard: impl FnMut(&[f32])) {
    let mut m = with(&[
        (VOICE_MODE, mode as f32),
        (RELEASE, 150.0),
        (RESONANCE, 0.7),
        (GLIDE, 20.0),
    ]);
    m.prepare(&PrepareContext {
        sample_rate: rate,
        max_block: 128,
    });
    m.reset(&m.params.clone());
    let mut run = |m: &mut Poly, frames: usize| {
        let (mut l, mut r) = (vec![0.0; frames], vec![0.0; frames]);
        m.render(&mut l, &mut r, &Transport::default());
        heard(&l);
        heard(&r);
    };
    let pitch = |n: usize| (n * 7 % 29) as f32 / 12.0 - 1.0;
    for n in 0..40 {
        m.key_on(pitch(n), 0.4 + 0.1 * (n % 7) as f32);
        // The first notes come one by one, each while the others rest.
        run(&mut m, if n < 6 { 901 } else { 37 + 61 * (n % 5) });
        if n % 3 == 0 {
            m.key_off(pitch(n / 2));
            run(&mut m, 113);
        }
    }
    m.params[VOICE_MODE] = ((mode + 1) % 3) as f32;
    m.apply_params();
    run(&mut m, 1_999);
    for n in 0..40 {
        m.key_off(pitch(n));
    }
    run(&mut m, 9_001);
}

#[test]
fn every_way_of_playing_keeps_its_sound_to_the_last_bit() {
    // Taken from the voices filtered one by one (commit f322395b): poly,
    // unison and mono at each rate. Only a change of the sound, which the
    // owner approves, may change them.
    const SOUNDS: [[u64; 3]; 2] = [
        [
            0xb534_1bcf_aba7_ae14,
            0x4a62_82f3_e14e_b6a2,
            0xb108_234a_2f36_9e50,
        ],
        [
            0x3e72_f7ae_c092_4fe2,
            0x1ce3_658b_20fc_add3,
            0xc155_3d10_c477_637f,
        ],
    ];
    let now = [48_000.0, 32_000.0].map(|rate| {
        [0, 1, 2].map(|mode| {
            let (mut hash, mut loudest) = (0xcbf2_9ce4_8422_2325_u64, 0.0_f32);
            played_hard(rate, mode, |samples| {
                for x in samples {
                    loudest = loudest.max(x.abs());
                    hash = (hash ^ u64::from(x.to_bits())).wrapping_mul(0x0100_0000_01b3);
                }
            });
            assert!(loudest > 0.05, "mode {mode} at {rate} is silent");
            hash
        })
    });
    assert_eq!(now, SOUNDS, "now {now:#x?}");
}
