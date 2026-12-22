use super::*;
use confu_sdk::EventQueue;

const SR: f32 = 48_000.0;
/// At 187.5 BPM a beat is 15360 frames and a 1/16 note 3840.
const TEMPO: f64 = 187.5;
const BEAT: usize = 15_360;
const BLOCK: usize = 128;

fn params() -> Vec<f32> {
    PARAMS.iter().map(|p| p.default).collect()
}

fn noise(frames: usize, seed: u32) -> Vec<f32> {
    let mut x = seed;
    (0..frames)
        .map(|_| {
            x ^= x << 13;
            x ^= x >> 17;
            x ^= x << 5;
            (x as f32 / u32::MAX as f32) - 0.5
        })
        .collect()
}

fn sine(frames: usize, hz: f32) -> Vec<f32> {
    (0..frames)
        .map(|n| 0.5 * math::sin(math::TAU * hz * n as f32 / SR))
        .collect()
}

/// Runs stereo `input` (same on both sides for sines, decorrelated for
/// noise) through a fresh `Punch` in blocks; `params_at(frame)` gives the
/// params of the block starting there.
fn run(l: &[f32], r: &[f32], mut params_at: impl FnMut(usize) -> Vec<f32>) -> [Vec<f32>; 2] {
    let mut punch = Punch::new();
    punch.prepare(&PrepareContext {
        sample_rate: SR,
        max_block: BLOCK,
    });
    punch.reset(&params_at(0));
    let mut out = [vec![0.0; l.len()], vec![0.0; l.len()]];
    let mut q = EventQueue::new();
    let mut frame = 0;
    while frame < l.len() {
        let n = BLOCK.min(l.len() - frame);
        let transport = Transport {
            playing: true,
            tempo: TEMPO,
            sample_rate: f64::from(SR),
            frame: frame as u64,
            ..Transport::default()
        };
        let p = params_at(frame);
        let [ol, or] = &mut out;
        punch.process(&mut ProcessContext {
            connected_inputs: 0,
            frames: n,
            params: &p,
            events: &[],
            events_out: &mut q,
            transport: &transport,
            inputs: &[&l[frame..frame + n], &r[frame..frame + n]],
            outputs: &mut [&mut ol[frame..frame + n], &mut or[frame..frame + n]],
        });
        frame += n;
    }
    out
}

fn with(changes: &[(usize, f32)]) -> Vec<f32> {
    let mut p = params();
    for &(i, v) in changes {
        p[i] = v;
    }
    p
}

fn fade() -> usize {
    (FADE_MS * 0.001 * SR) as usize
}

#[test]
fn a_repeat_during_a_tempo_glide_starts_on_its_grid_line() {
    let mut punch = Punch::new();
    punch.prepare(&PrepareContext {
        sample_rate: SR,
        max_block: BLOCK,
    });
    punch.reset(&params());
    let mut t = Transport {
        playing: true,
        tempo: 120.0,
        sample_rate: f64::from(SR),
        restarted: true,
        ..Transport::default()
    };
    let mut ticks = Vec::new();
    let mut q = EventQueue::new();
    let (mut ol, mut or) = ([0.0; BLOCK], [0.0; BLOCK]);
    let blocks = 400;
    for b in 0..blocks {
        let frame = (b * BLOCK) as u64;
        if b > 0 {
            // A tempo change, as the engine makes one: the new segment
            // starts at the last frame rendered.
            t.anchor_tick = t.tick_at(frame - 1);
            t.anchor_frame = frame - 1;
            t.tempo += 0.1;
            t.restarted = false;
        }
        t.frame = frame;
        ticks.extend((frame..frame + BLOCK as u64).map(|f| t.tick_at(f)));
        // Each input sample is its own frame number.
        let input: Vec<f32> = (frame..frame + BLOCK as u64).map(|f| f as f32).collect();
        // The last block presses a one-beat repeat.
        let p = if b + 1 == blocks {
            with(&[(REPEAT, 1.0), (REPEAT_DIV, 3.0)])
        } else {
            params()
        };
        punch.process(&mut ProcessContext {
            connected_inputs: 0,
            frames: BLOCK,
            params: &p,
            events: &[],
            events_out: &mut q,
            transport: &t,
            inputs: &[&input, &input],
            outputs: &mut [&mut ol, &mut or],
        });
    }
    let now = ticks[(blocks - 1) * BLOCK];
    let line = (now / PPQ).floor() * PPQ;
    let want = ticks.partition_point(|&x| x < line);
    assert!(
        want < (blocks - 1) * BLOCK - BLOCK,
        "the line is blocks back"
    );
    assert_eq!(punch.slicers[punch.active].data[0][0], want as f32);
}

#[test]
fn at_rest_the_output_is_the_input() {
    let (l, r) = (noise(20_000, 1), noise(20_000, 2));
    let [ol, or] = run(&l, &r, |_| params());
    assert!(ol.iter().zip(&l).all(|(a, b)| a.to_bits() == b.to_bits()));
    assert!(or.iter().zip(&r).all(|(a, b)| a.to_bits() == b.to_bits()));
}

#[test]
fn repeat_loops_the_slice_the_press_lands_in() {
    let (l, r) = (noise(4 * BEAT, 3), noise(4 * BEAT, 4));
    // 1/16 repeat pressed 1024 frames after the 1/16 line at 2 beats.
    let sixteenth = BEAT / 4;
    let line = 2 * BEAT;
    let press = line + 1024;
    let [ol, _] = run(&l, &r, |f| {
        with(&[(REPEAT, if f >= press { 1.0 } else { 0.0 })])
    });
    // Before and through the first pass: live.
    assert_eq!(&ol[..line + sixteenth], &l[..line + sixteenth]);
    // Then the slice [line, line + 1/16) again and again, past each
    // wrap's crossfade.
    for pass in 1..4 {
        let start = line + pass * sixteenth;
        for n in start + fade()..start + sixteenth {
            assert_eq!(ol[n], l[n - pass * sixteenth], "pass {pass}, frame {n}");
        }
    }
}

#[test]
fn an_arp_repeat_steps_up_in_pitch_without_clicks() {
    let (l, r) = (sine(6 * BEAT, 400.0), sine(6 * BEAT, 400.0));
    let sixteenth = BEAT / 4;
    let line = 2 * BEAT;
    let [ol, _] = run(&l, &r, |f| {
        with(&[(REPEAT, if f >= line { 1.0 } else { 0.0 }), (ARP, 1.0)])
    });
    let rises = |from: usize| {
        ol[from..from + sixteenth]
            .windows(2)
            .filter(|w| w[0] < 0.0 && w[1] >= 0.0)
            .count() as f32
    };
    // Passes 1, 2, 3: +7, +12 and +19 semitones over the live pass 0.
    let live = rises(line);
    for (pass, semis) in [(1, 7.0), (2, 12.0), (3, 19.0)] {
        let want = live * math::exp2(semis / 12.0);
        let got = rises(line + pass * sixteenth);
        assert!(
            (got - want).abs() <= want * 0.08 + 2.0,
            "pass {pass}: {got} rises, want {want}"
        );
    }
    // Each step and inner loop is gated: no sample jumps.
    let step = ol[line..line + 8 * sixteenth]
        .windows(2)
        .map(|w| (w[1] - w[0]).abs())
        .fold(0.0, f32::max);
    assert!(step < 0.15, "largest step {step}");
}

#[test]
fn every_effect_returns_exactly_after_release() {
    let (l, r) = (noise(5 * BEAT, 5), noise(5 * BEAT, 6));
    let (on, off) = (BEAT / 2, BEAT);
    // Continuous controls settle (and snap) within a second.
    let settled = off + 48_000;
    for (name, changes) in [
        ("repeat", vec![(REPEAT, 1.0)]),
        ("tape", vec![(TAPE, 1.0)]),
        ("crush", vec![(CRUSH, 0.8)]),
        ("low-pass", vec![(FILTER, -0.9)]),
        ("high-pass", vec![(FILTER, 0.7)]),
        ("cut", vec![(CUT, 1.0)]),
        ("resonance", vec![(FILTER, -0.5), (RESONANCE, 1.0)]),
        ("gate", vec![(GATE, 1.0)]),
        (
            "all",
            vec![(REPEAT, 1.0), (TAPE, 1.0), (CRUSH, 1.0), (FILTER, -1.0)],
        ),
    ] {
        let [ol, or] = run(&l, &r, |f| {
            if (on..off).contains(&f) {
                with(&changes)
            } else {
                params()
            }
        });
        assert_ne!(&ol[on..off], &l[on..off], "{name} did nothing");
        assert_eq!(&ol[settled..], &l[settled..], "{name}: left did not return");
        assert_eq!(
            &or[settled..],
            &r[settled..],
            "{name}: right did not return"
        );
    }
}

#[test]
fn tape_stop_ends_in_silence_on_time() {
    let s = sine(3 * BEAT, 220.0);
    let press = BEAT / 2;
    // `tape_time` 1 = one beat.
    let [ol, _] = run(&s, &s, |f| {
        with(&[(TAPE, if f >= press { 1.0 } else { 0.0 })])
    });
    assert_eq!(ol[press], s[press]);
    let stopped = press + BEAT + 1;
    assert!(ol[stopped..].iter().all(|&v| v == 0.0));
    // Slowing down: half way through, the level is about half.
    let mid = press + BEAT / 2;
    let peak = ol[mid - 600..mid + 600]
        .iter()
        .fold(0.0f32, |m, v| m.max(v.abs()));
    assert!((0.2..0.3).contains(&peak), "peak {peak}");
}

#[test]
fn presses_and_releases_do_not_click() {
    // On a sine, the largest sample-to-sample step stays near the
    // sine's own (crush is excluded: stepping is its sound).
    let s = sine(4 * BEAT, 220.0);
    let slope = 0.5 * math::TAU * 220.0 / SR;
    // Pressed mid-beat, released exactly on a loop wrap.
    let press = BEAT + (333 * BLOCK) % BEAT;
    for changes in [
        vec![(REPEAT, 1.0)],
        vec![(TAPE, 1.0)],
        vec![(FILTER, -1.0)],
        vec![(FILTER, 1.0)],
        vec![(CUT, 1.0)],
        vec![(REPEAT, 1.0), (CUT, 0.6)],
        vec![(GATE, 1.0)],
        vec![(ECHO, 1.0)],
        vec![(WASH, 1.0)],
    ] {
        let [ol, _] = run(&s, &s, |f| {
            if (press..3 * BEAT).contains(&f) {
                with(&changes)
            } else {
                params()
            }
        });
        let worst = ol
            .windows(2)
            .map(|w| (w[1] - w[0]).abs())
            .fold(0.0, f32::max);
        assert!(
            worst < 3.0 * slope,
            "{changes:?}: step {worst} vs sine {slope}"
        );
    }
}

#[test]
fn a_rate_change_mid_hold_crossfades_into_the_new_grid() {
    let (l, r) = (noise(5 * BEAT, 7), noise(5 * BEAT, 8));
    let sixteenth = BEAT / 4;
    let eighth = BEAT / 2;
    // 1/16 held from the 1/16 line at 1 beat; at 2 beats + 512 frames the
    // rate drops to 1/8 (index 2).
    let press = BEAT;
    let change = 2 * BEAT + 512;
    let [ol, _] = run(&l, &r, |f| {
        let div = if f >= change { 2.0 } else { 1.0 };
        with(&[
            (REPEAT, if f >= press { 1.0 } else { 0.0 }),
            (REPEAT_DIV, div),
        ])
    });
    // Before the change: the 1/16 slice from the press's line.
    let pass = 3 * sixteenth;
    for n in press + pass + fade()..press + pass + sixteenth {
        assert_eq!(ol[n], l[n - pass], "1/16 frame {n}");
    }
    // After the change: the new slice starts on the 1/8 line at 2 beats
    // (input there is live), then loops every 1/8, past each wrap fade.
    let line = 2 * BEAT;
    for n in line + eighth + fade()..line + 2 * eighth {
        assert_eq!(ol[n], l[n - eighth], "1/8 frame {n}");
    }
}

#[test]
fn full_cut_is_silence() {
    let s = sine(BEAT, 220.0);
    let [ol, _] = run(&s, &s, |_| with(&[(CUT, 1.0)]));
    assert!(ol[4800..].iter().all(|&v| v == 0.0));
}

fn rms(x: &[f32]) -> f32 {
    (x.iter().map(|v| v * v).sum::<f32>() / x.len() as f32).sqrt()
}

/// A press of the stick from `on` to `off`.
fn thrown(changes: &[(usize, f32)], (on, off): (usize, usize)) -> impl FnMut(usize) -> Vec<f32> {
    let changes = changes.to_vec();
    move |f| {
        if (on..off).contains(&f) {
            with(&changes)
        } else {
            params()
        }
    }
}

#[test]
fn perform_stick_mix_effects_gate_plays_the_first_half_of_each_line_of_the_grid() {
    let (l, r) = (noise(4 * BEAT, 9), noise(4 * BEAT, 10));
    // 1/16 on, from beat 1: well after the amount has glided in.
    let [ol, _] = run(&l, &r, thrown(&[(GATE, 1.0)], (BEAT, 4 * BEAT)));
    let sixteenth = BEAT / 4;
    let edge = 200;
    for cell in 0..4 {
        let at = 3 * BEAT + cell * sixteenth;
        let half = at + sixteenth / 2;
        assert_eq!(&ol[at + edge..half], &l[at + edge..half], "open {cell}");
        assert!(
            ol[half + edge..at + sixteenth]
                .iter()
                .all(|v| v.abs() < 1e-4)
        );
    }
}

#[test]
fn perform_stick_mix_effects_throw_rings_out_over_the_untouched_sound_then_sleeps() {
    // A second of noise, then silence: what is left is the tail.
    let mut l = noise(16 * 48_000, 11);
    l[48_000..].fill(0.0);
    let echo = BEAT * 3 / 4;
    for (name, changes) in [
        ("echo", vec![(ECHO, 1.0), (ECHO_FEEDBACK, 0.5)]),
        ("wash", vec![(WASH, 1.0), (WASH_DECAY, 0.3)]),
    ] {
        // Blocks end on multiples of 128: let go inside the noise.
        let [ol, or] = run(&l, &l, thrown(&changes, (128 * 100, 128 * 300)));
        let tail = |from: usize| rms(&ol[from..from + echo]);
        assert!(tail(50_000) > 0.005, "{name} rings on: {}", tail(50_000));
        assert!(tail(50_000) > 2.0 * tail(3 * 48_000), "{name} dies away");
        let last = &ol[15 * 48_000..];
        assert!(last.iter().all(|&v| v == 0.0), "{name} sleeps");
        assert!(or.iter().all(|v| v.is_finite()));
    }
    // The echo's first repeat comes a dotted eighth after the throw.
    let mut click = vec![0.0; 2 * BEAT];
    click[128 * 40] = 1.0;
    let [ol, _] = run(&click, &click, thrown(&[(ECHO, 1.0)], (0, BEAT)));
    let after = |n: usize| 128 * 40 + n;
    assert!(ol[after(1)..after(echo - 2)].iter().all(|&v| v == 0.0));
    assert!(
        ol[after(echo - 2)..after(echo + 40)]
            .iter()
            .any(|v| v.abs() > 0.05)
    );
}

#[test]
fn perform_stick_mix_effects_full_throw_stays_near_the_level_of_the_sound() {
    let (l, r) = (noise(10 * BEAT, 12), noise(10 * BEAT, 13));
    for changes in [
        vec![(ECHO, 1.0), (ECHO_FEEDBACK, 1.0)],
        vec![(WASH, 1.0), (WASH_DECAY, 1.0)],
        vec![(FILTER, 0.2), (RESONANCE, 1.0)],
        vec![(FILTER, -0.2), (RESONANCE, 1.0)],
        vec![(GATE, 1.0)],
    ] {
        let [ol, _] = run(&l, &r, thrown(&changes, (0, 10 * BEAT)));
        let late = 8 * BEAT..10 * BEAT;
        let db = 20.0 * (rms(&ol[late.clone()]) / rms(&l[late])).log10();
        assert!((-9.0..3.0).contains(&db), "{changes:?}: {db} dB");
    }
}
