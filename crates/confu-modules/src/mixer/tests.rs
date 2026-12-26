extern crate std;
use std::vec;
use std::vec::Vec;

use super::*;

const SR: f32 = 48_000.0;
const N: usize = 4_800;

/// Renders a sine at `freq` into channel 1 (mono) and returns the left bus.
fn render(params: &[f32], freq: f32) -> Vec<f32> {
    let mut m = Mixer::new();
    m.prepare(&PrepareContext {
        sample_rate: SR,
        max_block: N,
    });
    m.reset(params);
    let tone: Vec<f32> = (0..N)
        .map(|i| math::sin(core::f32::consts::TAU * freq * i as f32 / SR))
        .collect();
    let silence = vec![0.0; N];
    let mut inputs: Vec<&[f32]> = vec![&silence[..]; 3 * CHANNELS];
    inputs[0] = &tone;
    let (mut l, mut r, mut a, mut b) = (vec![0.0; N], vec![0.0; N], vec![0.0; N], vec![0.0; N]);
    let mut outputs: [&mut [f32]; 4] = [&mut l, &mut r, &mut a, &mut b];
    let mut q = confu_sdk::EventQueue::new();
    let transport = confu_sdk::Transport::default();
    m.process(&mut ProcessContext {
        frames: N,
        params,
        events: &[],
        events_out: &mut q,
        transport: &transport,
        connected_inputs: 1,
        inputs: &inputs,
        outputs: &mut outputs,
    });
    l
}

/// Channel 1 (mono) through `blocks`-sized blocks with all twelve
/// outputs; `params_at(frame)` gives the params for each block.
fn render_routed(
    n: usize,
    block: usize,
    params_at: impl Fn(usize) -> Vec<f32>,
) -> [Vec<f32>; OUTS] {
    let mut m = Mixer::new();
    m.reset(&params_at(0));
    let tone: Vec<f32> = (0..n).map(|i| math::sin(i as f32 * 0.02) * 0.5).collect();
    let silence = vec![0.0; n];
    let mut outs: [Vec<f32>; OUTS] = core::array::from_fn(|_| vec![0.0; n]);
    let mut q = confu_sdk::EventQueue::new();
    let transport = confu_sdk::Transport::default();
    let mut start = 0;
    while start < n {
        let end = (start + block).min(n);
        let params = params_at(start);
        let mut inputs: Vec<&[f32]> = vec![&silence[start..end]; 3 * CHANNELS];
        inputs[0] = &tone[start..end];
        let mut outputs: Vec<&mut [f32]> = outs.iter_mut().map(|o| &mut o[start..end]).collect();
        m.process(&mut ProcessContext {
            frames: end - start,
            params: &params,
            events: &[],
            events_out: &mut q,
            transport: &transport,
            connected_inputs: 1,
            inputs: &inputs,
            outputs: &mut outputs,
        });
        start = end;
    }
    outs
}

fn routed_to(bus: f32) -> Vec<f32> {
    let mut p = defaults();
    p[BUS] = bus;
    p
}

#[test]
fn a_routed_channel_moves_whole_from_the_main_sum_to_its_bus() {
    let mut p = routed_to(0.0);
    p[SEND_A] = 0.5;
    p[SEND_B] = 0.25;
    let main = render_routed(2_048, 128, |_| p.clone());
    p[BUS] = 2.0;
    let on_b = render_routed(2_048, 128, |_| p.clone());
    // Bus B is outputs 20 to 29; the main sum and main sends stay empty.
    for (bus, out) in (20..30).zip(0..4) {
        assert_eq!(on_b[bus], main[out], "output {bus}");
        assert!(
            main[out].iter().any(|&x| x != 0.0),
            "output {out} carries sound"
        );
    }
    for (bus, out) in (RIGHT + 2 * SENDS..).zip(RIGHT..RIGHT + 2) {
        assert_eq!(on_b[bus], main[out], "output {bus}");
        assert!(main[out].iter().any(|&x| x != 0.0), "output {out}");
    }
    for other in (0..20)
        .chain(30..RIGHT + 2 * SENDS)
        .chain(RIGHT + 3 * SENDS..OUTS)
    {
        assert!(on_b[other].iter().all(|&x| x == 0.0), "output {other}");
    }
}

/// A send keeps the two sides apart and follows the pan; a channel in the
/// centre sends as much as it plays.
#[test]
fn a_send_is_stereo_and_follows_the_pan() {
    let sent = |pan: f32| {
        let mut p = defaults();
        (p[SEND_A], p[PAN]) = (1.0, pan);
        let outs = render_routed(2_048, 128, |_| p.clone());
        [2, RIGHT].map(|out| outs[out].iter().fold(0.0f32, |most, x| most.max(x.abs())))
    };
    let [left, right] = sent(0.0);
    assert!(left > 0.1 && left == right, "{left} {right}");
    assert_eq!(sent(-1.0)[0], left);
    assert!(sent(-1.0)[1] < 1e-6);
    assert_eq!(sent(1.0)[1], right);
    assert!(sent(1.0)[0] < 1e-6);
}

#[test]
fn switching_route_fades_through_silence_at_any_block_size() {
    let switch = |frame: usize| routed_to(if frame >= 1_000 { 1.0 } else { 0.0 });
    let reference = render_routed(4_096, 1, switch);
    // Any block size gives the same audio once the switch lands on a block edge.
    for block in [8, 125, 250] {
        let outs = render_routed(4_096, block, switch);
        for (o, (x, y)) in outs.iter().zip(&reference).enumerate() {
            let first = x.iter().zip(y).position(|(a, b)| a != b);
            assert_eq!(first, None, "block {block} output {o}");
        }
    }
    // Main fades out over SWITCH samples, then bus A fades in.
    let (main, bus) = (&reference[0], &reference[STRIDE]);
    assert!(
        reference[STRIDE + 2..2 * STRIDE]
            .iter()
            .all(|o| o.iter().all(|&x| x == 0.0))
    );
    let total: Vec<f32> = main.iter().zip(bus).map(|(a, b)| a + b).collect();
    let max_step = total
        .windows(2)
        .map(|w| (w[1] - w[0]).abs())
        .fold(0.0, f32::max);
    assert!(max_step < 0.02, "the switch clicks: step {max_step}");
    assert!(main[1_000 + SWITCH..].iter().all(|&x| x == 0.0));
    assert!(bus[..1_000 + SWITCH].iter().all(|&x| x == 0.0));
    assert!(bus[1_000 + 2 * SWITCH..].iter().any(|&x| x.abs() > 0.1));
}

/// Feeds `left`/`right` into channel 1's stereo inputs; returns the bus.
fn render_stereo(params: &[f32], left: &[f32], right: &[f32]) -> (Vec<f32>, Vec<f32>) {
    render_origin(params, left, right, false)
}

/// [`render_stereo`], with channel 1 marked mono-origin or not.
fn render_origin(
    params: &[f32],
    left: &[f32],
    right: &[f32],
    origin: bool,
) -> (Vec<f32>, Vec<f32>) {
    let mut m = Mixer::new();
    m.reset(params);
    if origin {
        assert!(m.write_data(0, &[1.0]));
    }
    let n = left.len();
    let silence = vec![0.0; n];
    let mut inputs: Vec<&[f32]> = vec![&silence[..]; 3 * CHANNELS];
    inputs[CHANNELS] = left;
    inputs[CHANNELS + 1] = right;
    let (mut l, mut r, mut a, mut b) = (vec![0.0; n], vec![0.0; n], vec![0.0; n], vec![0.0; n]);
    let mut outputs: [&mut [f32]; 4] = [&mut l, &mut r, &mut a, &mut b];
    let mut q = confu_sdk::EventQueue::new();
    let transport = confu_sdk::Transport::default();
    m.process(&mut ProcessContext {
        frames: n,
        params,
        events: &[],
        events_out: &mut q,
        transport: &transport,
        connected_inputs: 3 << CHANNELS,
        inputs: &inputs,
        outputs: &mut outputs,
    });
    (l, r)
}

#[test]
fn stereo_pan_is_a_balance_that_never_boosts() {
    let left = [0.5_f32; 64];
    let right = [-0.25_f32; 64];
    let pan = DESCRIPTOR.param_index("ch1_pan").unwrap();
    let mut p = defaults();
    let (l, r) = render_stereo(&p, &left, &right);
    assert_eq!((l[63], r[63]), (0.5, -0.25), "centre is unity");
    for (value, expect_l, expect_r) in [(-1.0, 0.5, 0.0), (1.0, 0.0, -0.25)] {
        p[pan] = value;
        let (l, r) = render_stereo(&p, &left, &right);
        assert!(
            (l[63] - expect_l).abs() < 1e-6,
            "pan {value}: left {}",
            l[63]
        );
        assert!(
            (r[63] - expect_r).abs() < 1e-6,
            "pan {value}: right {}",
            r[63]
        );
    }
}

#[test]
fn a_mono_origin_channel_keeps_the_mono_pan_law_and_folds_when_panned() {
    let x: Vec<f32> = (0..256).map(|i| math::sin(i as f32 * 0.05) * 0.5).collect();
    let pan = DESCRIPTOR.param_index("ch1_pan").unwrap();
    let mut p = defaults();
    for value in [0.0, -0.4, 1.0] {
        p[pan] = value;
        // Dual mono into a mono-origin stereo channel is the mono channel.
        let mono = {
            let mut m = Mixer::new();
            m.reset(&p);
            let silence = vec![0.0; x.len()];
            let mut inputs: Vec<&[f32]> = vec![&silence[..]; 3 * CHANNELS];
            inputs[0] = &x;
            let n = x.len();
            let (mut l, mut r, mut a, mut b) =
                (vec![0.0; n], vec![0.0; n], vec![0.0; n], vec![0.0; n]);
            let mut outputs: [&mut [f32]; 4] = [&mut l, &mut r, &mut a, &mut b];
            let mut q = confu_sdk::EventQueue::new();
            m.process(&mut ProcessContext {
                frames: n,
                params: &p,
                events: &[],
                events_out: &mut q,
                transport: &confu_sdk::Transport::default(),
                connected_inputs: 1,
                inputs: &inputs,
                outputs: &mut outputs,
            });
            (l, r)
        };
        assert_eq!(render_origin(&p, &x, &x, true), mono, "pan {value}");
    }
    // Hard left carries both sides of a real stereo signal.
    p[pan] = -1.0;
    let (l, r) = render_origin(&p, &[0.5; 64], &[-0.25; 64], true);
    assert!(
        (l[63] - 0.125).abs() < 1e-6 && r[63].abs() < 1e-6,
        "{} {}",
        l[63],
        r[63]
    );
    // A short write clears the flags past it.
    let mut m = Mixer::new();
    assert!(m.write_data(0, &[0.0, 1.0, 1.0]));
    assert_eq!(m.origin, 0b110);
    assert!(m.write_data(0, &[0.0, 0.0]));
    assert_eq!(m.origin, 0);
    assert!(!m.write_data(1, &[1.0]));
}

#[test]
fn channel_meters_read_the_post_fader_post_pan_signal() {
    let measure = |params: &[f32]| {
        let mut m = Mixer::new();
        m.reset(params);
        let tone: Vec<f32> = (0..N).map(|i| 0.5 * math::sin(i as f32 * 0.05)).collect();
        let silence = vec![0.0; N];
        let mut inputs: Vec<&[f32]> = vec![&silence[..]; 3 * CHANNELS];
        inputs[0] = &tone;
        let (mut l, mut r) = (vec![0.0; N], vec![0.0; N]);
        let mut outputs: [&mut [f32]; 2] = [&mut l, &mut r];
        let mut q = confu_sdk::EventQueue::new();
        let transport = confu_sdk::Transport::default();
        m.process(&mut ProcessContext {
            frames: N,
            params,
            events: &[],
            events_out: &mut q,
            transport: &transport,
            connected_inputs: 1,
            inputs: &inputs,
            outputs: &mut outputs,
        });
        let peak = |x: &[f32]| x.iter().fold(0.0f32, |p, s| p.max(s.abs()));
        let energy = l
            .iter()
            .zip(&r)
            .map(|(a, b)| (a * a + b * b) * 0.5)
            .sum::<f32>()
            / N as f32;
        (
            m.channel_meter(0).unwrap(),
            [peak(&l), peak(&r), energy],
            m.channel_meter(1).unwrap(),
        )
    };
    let mut params = defaults();
    params[PAN] = -0.5;
    let (meter, out, idle) = measure(&params);
    assert_eq!(meter[0], out[0]);
    assert_eq!(meter[1], out[1]);
    assert!(meter[0] > meter[1], "pan moves the meter");
    assert!(
        (meter[2] - out[2]).abs() < 1e-6 * out[2],
        "{} {}",
        meter[2],
        out[2]
    );
    assert_eq!(idle, [0.0; 3]);
    params[MUTE] = 1.0;
    assert_eq!(measure(&params).0, [0.0; 3], "mute silences the meter");
    assert_eq!(Mixer::new().channel_meter(CHANNELS), None);
}

fn defaults() -> Vec<f32> {
    DESCRIPTOR.params.iter().map(|p| p.default).collect()
}

fn rms_db(x: &[f32]) -> f32 {
    let tail = &x[x.len() / 2..];
    let e: f32 = tail.iter().map(|s| s * s).sum::<f32>() / tail.len() as f32;
    10.0 * math::log10(e)
}

#[test]
fn filter_sweeps_low_pass_left_and_high_pass_right() {
    let level = |params: &[f32], freq: f32| {
        let out = render(params, freq);
        let tail = &out[N / 2..];
        math::sqrt(tail.iter().map(|x| x * x).sum::<f32>() / tail.len() as f32)
    };
    let set = |p: &mut Vec<f32>, id: &str, v: f32| {
        p[DESCRIPTOR.param_index(id).unwrap()] = v;
    };
    let flat = defaults();
    let mut lp = defaults();
    set(&mut lp, "ch1_filter", -1.0);
    let mut hp = defaults();
    set(&mut hp, "ch1_filter", 1.0);
    // Low-pass at 80 Hz: 5 kHz falls by more than 40 dB, 40 Hz passes.
    assert!(level(&lp, 5_000.0) < level(&flat, 5_000.0) * 0.01);
    assert!(level(&lp, 40.0) > level(&flat, 40.0) * 0.8);
    // High-pass at 8 kHz: 200 Hz falls by more than 40 dB, 16 kHz passes.
    assert!(level(&hp, 200.0) < level(&flat, 200.0) * 0.01);
    assert!(level(&hp, 16_000.0) > level(&flat, 16_000.0) * 0.8);
    // The drawn curve is the DSP's.
    let curve = |f: f32| {
        EqSettings {
            filter: -1.0,
            ..EqSettings::FLAT
        }
        .response_db(f, SR)
    };
    assert!(curve(5_000.0) < -40.0 && curve(30.0).abs() < 1.0);
    // A knob left just off centre is off: bit-exact with no filter.
    let mut near = defaults();
    set(&mut near, "ch1_filter", FILTER_DEAD * 0.5);
    assert_eq!(render(&near, 100.0), render(&flat, 100.0));
}

#[test]
fn flat_eq_is_bit_exact() {
    let flat = render(&defaults(), 100.0);
    let gain = math::cos(core::f32::consts::FRAC_PI_4);
    let tone: Vec<f32> = (0..N)
        .map(|i| math::sin(core::f32::consts::TAU * 100.0 * i as f32 / SR) * gain)
        .collect();
    assert_eq!(flat, tone);
}

#[test]
fn swept_bands_and_mid_width_match_the_drawn_curve() {
    let set = |p: &mut Vec<f32>, id: &str, v: f32| {
        p[DESCRIPTOR.param_index(id).unwrap()] = v;
    };
    let mut p = defaults();
    set(&mut p, "ch1_eq_low", 9.0);
    set(&mut p, "ch1_eq_low_freq", 300.0);
    set(&mut p, "ch1_eq_mid", -12.0);
    set(&mut p, "ch1_eq_mid_q", 4.0);
    set(&mut p, "ch1_eq_high", 6.0);
    set(&mut p, "ch1_eq_high_freq", 3_000.0);
    let settings = EqSettings::from_array(ChannelEq::targets(&p, 0));
    for freq in [150.0, 400.0, 900.0, 1_000.0, 1_300.0, 2_500.0, 6_000.0] {
        let change = rms_db(&render(&p, freq)) - rms_db(&render(&defaults(), freq));
        let curve = settings.response_db(freq, SR);
        assert!(
            (change - curve).abs() < 0.15,
            "{freq} Hz: measured {change} dB, curve {curve} dB"
        );
    }
    // A narrow bell leaves an octave away nearly untouched.
    assert!(settings.response_db(1_000.0, SR) < -11.0);
    let wide = EqSettings {
        mid_q: 0.5,
        ..settings
    };
    assert!(settings.response_db(500.0, SR) > wide.response_db(500.0, SR) + 3.0);
}

#[test]
fn bands_shape_the_channel_like_the_drawn_curve() {
    for (param, freq, db) in [
        ("ch1_eq_low", 50.0, 9.0),
        ("ch1_eq_mid", 1_000.0, -9.0),
        ("ch1_eq_high", 15_000.0, 6.0),
    ] {
        let mut p = defaults();
        p[DESCRIPTOR.param_index(param).unwrap()] = db;
        let change = rms_db(&render(&p, freq)) - rms_db(&render(&defaults(), freq));
        let curve = EqSettings::from_array(ChannelEq::targets(&p, 0)).response_db(freq, SR);
        assert!(
            (change - curve).abs() < 0.1,
            "{param}: measured {change} dB, curve {curve} dB"
        );
    }
}

/// The defaults with `set` changed, by the params' own names.
fn with(set: &[(&str, f32)]) -> Vec<f32> {
    let mut params = defaults();
    for (id, value) in set {
        params[DESCRIPTOR.param_index(id).expect("a param")] = *value;
    }
    params
}

/// Loudest sample of `x` once the gains have settled.
fn settled_peak(x: &[f32]) -> f32 {
    x[x.len() / 2..].iter().fold(0.0, |m, x| m.max(x.abs()))
}

/// B4: a send that leaves before the fader keeps its level wherever the
/// fader stands, on the main sum and on a group's bus; a mute, or another
/// channel's solo, still silences it, and what the fader passes is the same.
#[test]
fn mixer_pre_fader_sends_ignore_the_fader_and_obey_mute_and_solo() {
    let run = |set: &[(&str, f32)]| render_routed(N, 128, |_| with(set));
    let sent = [("ch1_send_a", 0.5), ("ch1_send_h", 0.25)];
    let down = ("ch1_gain", -60.0);
    let early = [("ch1_send_a_pre", 1.0), ("ch1_send_h_pre", 1.0)];
    for (bus, base) in [(0.0, 0), (2.0, 2 * STRIDE)] {
        let to = ("ch1_bus", bus);
        let whole = run(&[sent[0], sent[1], to]);
        let after = run(&[sent[0], sent[1], to, down]);
        let before = run(&[sent[0], sent[1], to, down, early[0], early[1]]);
        for send in [0, SENDS - 1] {
            let out = base + 2 + send;
            assert!(settled_peak(&whole[out]) > 0.1);
            assert_eq!(settled_peak(&after[out]), 0.0, "after the fader");
            assert_eq!(before[out], whole[out], "before it, at bus {bus}");
        }
        assert_eq!(before[base..base + 2], after[base..base + 2]);
        for quiet in [("ch1_mute", 1.0), ("ch2_solo", 1.0)] {
            let outs = run(&[sent[0], sent[1], to, early[0], early[1], quiet]);
            assert!(outs.iter().all(|o| settled_peak(o) == 0.0), "{quiet:?}");
        }
        // One send's choice is its own.
        let one = run(&[sent[0], sent[1], to, down, early[0]]);
        assert_eq!(one[base + 2], whole[base + 2]);
        assert_eq!(settled_peak(&one[base + 2 + SENDS - 1]), 0.0);
    }
}

/// Moving a send over the fader and back glides, in blocks of any size.
#[test]
fn mixer_pre_fader_sends_switch_without_a_click() {
    let n = 9_600;
    let set = [("ch1_send_a", 1.0), ("ch1_gain", -60.0)];
    for block in [32, 128, 480] {
        let outs = render_routed(n, block, |at| {
            let mut params = with(&set);
            let pre = DESCRIPTOR.param_index("ch1_send_a_pre").expect("a param");
            params[pre] = f32::from((n / 3..2 * n / 3).contains(&at));
            params
        });
        let sent = &outs[2];
        assert!(settled_peak(&sent[..2 * n / 3]) > 0.4, "it was heard");
        // The tone itself moves 0.01 a sample; an 8 ms glide adds little.
        let step = sent.windows(2).map(|w| (w[1] - w[0]).abs());
        let step = step.fold(0.0, f32::max);
        assert!(step < 0.015, "a step of {step} in blocks of {block}");
    }
}
