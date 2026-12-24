//! `confu.ensemble`: a bucket-brigade ensemble chorus.
//!
//! The string machines of the seventies thickened one oscillator into a
//! section with three short delay lines. Each line's delay is swept by two
//! LFOs at once, a slow one that makes the chorus and a fast one near 6 Hz
//! that makes the shimmer, and the three lines take the LFOs a third of a
//! cycle apart. At any instant one line is rising in pitch, one falling and
//! one turning, so the detune never collapses to a single beating pair the
//! way a two-line chorus does. This pedal keeps that principle and makes it
//! playable:
//!
//! | Mode | Lines | Centre | Slow sweep | Fast sweep | Filters |
//! |---|---|---|---|---|---|
//! | Strings | 3 at 120° | 5.5 ms | ±1.6 ms | ±0.20 ms | 8 kHz |
//! | Wide | 2 at 180° | 3.2 ms | ±0.6 ms | ±0.05 ms | 9 kHz |
//! | Deep | 3 at 120° | 8.5 ms | ±3.2 ms | ±0.30 ms | 5 kHz |
//!
//! Sweeps are at Depth and Shimmer 100%. Strings at the default Rate
//! (0.6 Hz) detunes by about ±6 cents from the slow LFO and ±13 from the
//! fast one; Wide is the quiet doubler that only spreads the image; Deep is
//! the long, seasick end.
//!
//! - **Lines:** each is a 256-stage device (128 buckets) clocked at
//!   `128 / delay`, so the clock stays above 2.1 times the filter corner
//!   over every sweep. The grit is the line's own, and Deep is darker
//!   because its clock is slower, as on the hardware. The filters are the
//!   4th-order input and output low-passes of
//!   [`confu_dsp::bbd`]. The input is the mid of the stereo signal, as on a
//!   mono ensemble; the dry passes in stereo.
//! - **Low cut:** a 150 Hz 12 dB/octave high-pass feeds the lines, so the
//!   bass stays dry, centred and free of the comb a 5 ms delay would cut
//!   into it at 90 Hz. Producers put a chorus on pads and keys and expect
//!   the low end to survive.
//! - **Width** pans the lines across the image with equal-power pans, each
//!   side normalised so a low note keeps its level. At zero the wet is mono.
//! - **Mix** adds the wet to the dry. Detuned lines add in power, not in
//!   amplitude, so the sum is scaled by `1/√(1 + (0.83·mix·dry)²)`: a chord
//!   above the low cut keeps its loudness as Mix rises, the bass under it
//!   dips 2 dB at full Mix, and at zero the pedal is a wire. **Dry** at
//!   zero leaves only the lines, at unity, for a send return.
//! - **Hiss:** the lines add a seeded floor about 85 dB down while sound
//!   comes in. One second after the input falls silent the lines are
//!   cleared and the pedal sleeps, so silence stays exactly silent and the
//!   resting pedal costs nothing.
//!
//! Mode changes glide: the centre delay slides over 40 ms and the line
//! weights over 10 ms, so the lines bend into place instead of clicking.

use confu_dsp::{
    bbd::Bbd,
    filter::{Svf, SvfMode},
    math,
    noise::WhiteNoise,
    smooth::{OnePole, Smoother},
};
use confu_sdk::{
    Block, Curve, Family, Module, ModuleDescriptor, ModuleKind, Notch, Page, ParamDescriptor,
    PortDescriptor, PortKind, PrepareContext, ProcessContext, Smoothing, Transport, Unit,
};

const MODE: usize = 0;
const RATE: usize = 1;
const DEPTH: usize = 2;
const SHIMMER: usize = 3;
const WIDTH: usize = 4;
const MIX: usize = 5;
const DRY: usize = 6;

/// Buckets per line.
const BUCKETS: usize = 128;
/// Lines in the busiest mode.
const LINES: usize = 3;
/// The fast LFO, in Hz.
const FAST_HZ: f64 = 6.1;
/// Wet level relative to dry at full Mix, and the hiss into each line.
const WET: f32 = 0.83;
const HISS: f32 = 1.0e-4;
/// Below this the input counts as silent (−120 dBFS).
/// The lines' low cut, Hz.
const LOW_CUT_HZ: f32 = 150.0;
const SILENT: f32 = 1.0e-6;
/// How long the lines run on after the input falls silent, in seconds.
const TAIL_S: f32 = 1.0;
/// Glide of the centre delay and the line weights, in ms.
const CENTRE_GLIDE_MS: f32 = 40.0;
const WEIGHT_GLIDE_MS: f32 = 10.0;

/// One mode of the ensemble.
#[derive(Clone, Copy, Debug, PartialEq)]
pub struct Spec {
    /// Lines in use, `2..=3`, spread evenly over the LFO cycle.
    pub lines: usize,
    /// Centre delay, ms.
    pub centre: f32,
    /// Slow sweep, ±ms at Depth 100%.
    pub slow: f32,
    /// Fast sweep, ±ms at Shimmer 100%.
    pub fast: f32,
    /// The lines' filter corners, Hz.
    pub filter: f32,
}

/// The modes, by param index.
pub const MODES: [Spec; 3] = [
    Spec {
        lines: 3,
        centre: 5.5,
        slow: 1.6,
        fast: 0.20,
        filter: 8_000.0,
    },
    Spec {
        lines: 2,
        centre: 3.2,
        slow: 0.6,
        fast: 0.05,
        filter: 9_000.0,
    },
    Spec {
        lines: 3,
        centre: 8.5,
        slow: 3.2,
        fast: 0.30,
        filter: 5_000.0,
    },
];

const fn percent(id: &'static str, name: &'static str, default: f32) -> ParamDescriptor {
    ParamDescriptor {
        id,
        name,
        unit: Unit::Percent,
        min: 0.0,
        max: 1.0,
        default,
        curve: Curve::Linear,
        smoothing: Smoothing::Exponential { ms: 30.0 },
        labels: &[],
    }
}

const PARAMS: [ParamDescriptor; 7] = [
    ParamDescriptor {
        id: "mode",
        name: "Mode",
        unit: Unit::None,
        min: 0.0,
        max: 2.0,
        default: 0.0,
        curve: Curve::Stepped(3),
        smoothing: Smoothing::None,
        labels: &["Strings", "Wide", "Deep"],
    },
    ParamDescriptor {
        id: "rate",
        name: "Rate",
        unit: Unit::Hz,
        min: 0.1,
        max: 3.0,
        default: 0.6,
        curve: Curve::Exponential,
        smoothing: Smoothing::Exponential { ms: 30.0 },
        labels: &[],
    },
    percent("depth", "Depth", 0.7),
    percent("shimmer", "Shimmer", 0.5),
    percent("width", "Width", 1.0),
    ParamDescriptor {
        smoothing: Smoothing::Exponential { ms: 20.0 },
        ..percent("mix", "Mix", 1.0)
    },
    ParamDescriptor {
        curve: Curve::Fader,
        smoothing: Smoothing::Exponential { ms: 20.0 },
        ..percent("dry", "Dry", 1.0)
    },
];

const fn port(id: &'static str, name: &'static str) -> PortDescriptor {
    PortDescriptor {
        id,
        name,
        kind: PortKind::Audio,
        channels: 1,
    }
}

const PORTS: [PortDescriptor; 2] = [port("l", "Left"), port("r", "Right")];

/// Its code name, empty for now: it shows its plain name.
const CODE_NAME: &str = "";

/// Descriptor for `confu.ensemble`.
pub static DESCRIPTOR: ModuleDescriptor = ModuleDescriptor {
    id: "confu.ensemble",
    name: crate::named(CODE_NAME, "Ensemble"),
    version: 1,
    kind: ModuleKind::Effect,
    params: &PARAMS,
    inputs: &PORTS,
    outputs: &PORTS,
    block: Block {
        family: Family::Effect,
        input: Some(Notch::Sound),
        output: Some(Notch::Sound),
        controls: &["mode", "rate", "depth", "shimmer", "width", "mix", "dry"],
        pages: &[Page {
            name: "Ensemble",
            params: &["mode", "rate", "depth", "shimmer", "width", "mix", "dry"],
        }],
    },
};

/// Left and right weights of each line for a mode and a width: equal-power
/// pans spread evenly from −width to +width, each side summing to one.
pub fn weights(spec: &Spec, width: f32) -> [[f32; 2]; LINES] {
    let mut w = [[0.0; 2]; LINES];
    let n = spec.lines;
    let mut sum = [0.0; 2];
    for (k, w) in w.iter_mut().enumerate().take(n) {
        let position = width * (2.0 * k as f32 / (n - 1) as f32 - 1.0);
        let angle = core::f32::consts::FRAC_PI_4 * (position + 1.0);
        *w = [math::cos(angle), math::sin(angle)];
        sum[0] += w[0];
        sum[1] += w[1];
    }
    for w in w.iter_mut().take(n) {
        w[0] /= sum[0];
        w[1] /= sum[1];
    }
    w
}

/// The delay of line `k` of `lines`, in ms, at LFO phases in cycles.
pub fn delay_ms(
    spec: &Spec,
    centre: f32,
    k: usize,
    slow_phase: f64,
    fast_phase: f64,
    depth: f32,
    shimmer: f32,
) -> f32 {
    let offset = k as f64 / spec.lines as f64;
    let turn = |phase: f64| {
        let p = phase + offset;
        math::sin(core::f32::consts::TAU * (p - libm::floor(p)) as f32)
    };
    centre + depth * spec.slow * turn(slow_phase) + shimmer * spec.fast * turn(fast_phase)
}

fn flush(x: f32) -> f32 {
    if math::abs(x) < 1.0e-20 { 0.0 } else { x }
}

/// The ensemble.
#[derive(Debug)]
pub struct Ensemble {
    sample_rate: f32,
    lines: [Bbd; LINES],
    buckets: [[f32; BUCKETS + 1]; LINES],
    low_cut: Svf,
    noise: WhiteNoise,
    slow_phase: f64,
    fast_phase: f64,
    mode: usize,
    centre: OnePole,
    weights: [[OnePole; 2]; LINES],
    rate: Smoother,
    depth: Smoother,
    shimmer: Smoother,
    width: Smoother,
    mix: Smoother,
    dry: Smoother,
    /// Samples the lines keep running after the input falls silent.
    awake: u32,
    tail: u32,
}

impl Default for Ensemble {
    fn default() -> Self {
        Self::new()
    }
}

impl Ensemble {
    /// An ensemble at default params.
    pub fn new() -> Self {
        let smoother = |i: usize| Smoother::new(PARAMS[i].smoothing, PARAMS[i].default, 48_000.0);
        let mut e = Self {
            sample_rate: 48_000.0,
            lines: [Bbd::default(); LINES],
            buckets: [[0.0; BUCKETS + 1]; LINES],
            low_cut: Svf::default(),
            noise: WhiteNoise::new(0x656e_736d),
            slow_phase: 0.0,
            fast_phase: 0.0,
            mode: 0,
            centre: OnePole::default(),
            weights: [[OnePole::default(); 2]; LINES],
            rate: smoother(RATE),
            depth: smoother(DEPTH),
            shimmer: smoother(SHIMMER),
            width: smoother(WIDTH),
            mix: smoother(MIX),
            dry: smoother(DRY),
            awake: 0,
            tail: 48_000,
        };
        e.prepare(&PrepareContext {
            sample_rate: 48_000.0,
            max_block: 128,
        });
        e.reset(&PARAMS.map(|p| p.default));
        e
    }

    /// Whether the lines are running (sound came in within the last second).
    pub fn awake(&self) -> bool {
        self.awake > 0
    }

    /// The LFOs move on by a sample.
    #[inline]
    fn sweep(&mut self, rate: f32) {
        let sr = f64::from(self.sample_rate);
        self.slow_phase += f64::from(rate) / sr;
        self.slow_phase -= libm::floor(self.slow_phase);
        self.fast_phase += FAST_HZ / sr;
        self.fast_phase -= libm::floor(self.fast_phase);
    }

    fn select(&mut self, mode: usize) {
        self.mode = mode;
        let spec = &MODES[mode];
        self.centre.set_target(spec.centre);
        for line in &mut self.lines {
            line.set_cutoff(spec.filter, self.sample_rate);
        }
    }

    fn aim_weights(&mut self, width: f32) {
        let spec = &MODES[self.mode];
        let w = weights(spec, width);
        for (pole, w) in self.weights.iter_mut().zip(w) {
            pole[0].set_target(w[0]);
            pole[1].set_target(w[1]);
        }
    }

    fn sleep(&mut self) {
        for line in &mut self.lines {
            line.reset();
        }
        self.buckets = [[0.0; BUCKETS + 1]; LINES];
        self.low_cut.reset();
    }
}

/// The output scale at a Mix and Dry: dry plus detuned wet, added in power.
fn norm(mix: f32, dry: f32) -> f32 {
    let w = WET * mix * dry;
    1.0 / math::sqrt(1.0 + w * w)
}

fn mode_index(v: f32) -> usize {
    (libm::roundf(v).clamp(0.0, 2.0)) as usize
}

impl Module for Ensemble {
    fn descriptor(&self) -> &'static ModuleDescriptor {
        &DESCRIPTOR
    }

    fn prepare(&mut self, ctx: &PrepareContext) {
        let sr = ctx.sample_rate;
        self.sample_rate = sr;
        let smoother = |i: usize| Smoother::new(PARAMS[i].smoothing, PARAMS[i].default, sr);
        self.rate = smoother(RATE);
        self.depth = smoother(DEPTH);
        self.shimmer = smoother(SHIMMER);
        self.width = smoother(WIDTH);
        self.mix = smoother(MIX);
        self.dry = smoother(DRY);
        self.centre.set_time(CENTRE_GLIDE_MS, sr);
        for pole in self.weights.iter_mut().flatten() {
            pole.set_time(WEIGHT_GLIDE_MS, sr);
        }
        self.tail = (TAIL_S * sr) as u32;
        self.low_cut
            .set(LOW_CUT_HZ, core::f32::consts::FRAC_1_SQRT_2, sr);
        self.select(self.mode);
    }

    fn reset(&mut self, params: &[f32]) {
        self.sleep();
        self.noise = WhiteNoise::new(0x656e_736d);
        (self.slow_phase, self.fast_phase, self.awake) = (0.0, 0.0, 0);
        self.rate.reset(params[RATE]);
        self.depth.reset(params[DEPTH]);
        self.shimmer.reset(params[SHIMMER]);
        self.width.reset(params[WIDTH]);
        self.mix.reset(params[MIX]);
        self.dry.reset(params[DRY]);
        self.select(mode_index(params[MODE]));
        self.centre.reset(MODES[self.mode].centre);
        let w = weights(&MODES[self.mode], params[WIDTH]);
        for (pole, w) in self.weights.iter_mut().zip(w) {
            pole[0].reset(w[0]);
            pole[1].reset(w[1]);
        }
    }

    fn process(&mut self, ctx: &mut ProcessContext<'_, '_>) {
        let p = ctx.params;
        let mode = mode_index(p[MODE]);
        if mode != self.mode {
            self.select(mode);
        }
        self.rate.set_target(p[RATE]);
        self.depth.set_target(p[DEPTH]);
        self.shimmer.set_target(p[SHIMMER]);
        self.width.set_target(p[WIDTH]);
        self.mix.set_target(p[MIX]);
        self.dry.set_target(p[DRY]);
        let inp = ctx.inputs;
        let [out_l, out_r] = ctx.outputs else {
            return;
        };
        let sr = f64::from(self.sample_rate);
        let spec = MODES[self.mode];
        for i in 0..ctx.frames {
            let (l, r) = (inp[0][i], inp[1][i]);
            let rate = self.rate.tick();
            let (depth, shimmer) = (self.depth.tick(), self.shimmer.tick());
            let width = self.width.tick();
            let mix = self.mix.tick();
            let dry = self.dry.tick();
            // The LFOs run on while asleep, so waking never resets the sweep.
            self.sweep(rate);
            if (ctx.transport.frame + i as u64).is_multiple_of(16) {
                self.aim_weights(width);
            }
            let centre = self.centre.tick();
            let mut w = [[0.0; 2]; LINES];
            for (w, pole) in w.iter_mut().zip(&mut self.weights) {
                *w = [pole[0].tick(), pole[1].tick()];
            }
            if math::abs(l) > SILENT || math::abs(r) > SILENT {
                self.awake = self.tail;
            } else if self.awake > 0 {
                self.awake -= 1;
                if self.awake == 0 {
                    self.sleep();
                }
            }
            if self.awake == 0 || mix == 0.0 {
                // Asleep, or no wet: the dry alone, as the awake path scales it.
                let g = norm(mix, dry) * dry;
                out_l[i] = l * g;
                out_r[i] = r * g;
                continue;
            }
            let mid = self.low_cut.tick(0.5 * (l + r), SvfMode::Highpass);
            let mut wet = [0.0f32; 2];
            let lines = self.lines.iter_mut().zip(&mut self.buckets).zip(&w);
            for (k, ((line, buckets), w)) in lines.enumerate().take(spec.lines) {
                let ms = delay_ms(
                    &spec,
                    centre,
                    k,
                    self.slow_phase,
                    self.fast_phase,
                    depth,
                    shimmer,
                );
                let period = f64::from(ms) * 1.0e-3 * sr / BUCKETS as f64;
                let hiss = HISS * self.noise.tick();
                let y = line.tick(buckets, mid + hiss, period, &[BUCKETS], 1.0);
                wet[0] += w[0] * y;
                wet[1] += w[1] * y;
            }
            let g = norm(mix, dry);
            // The lines sit 1.6 dB under the dry beside it, at unity alone.
            let w = mix * (WET + (1.0 - WET) * (1.0 - dry));
            out_l[i] = flush(g * (dry * l + w * wet[0]));
            out_r[i] = flush(g * (dry * r + w * wet[1]));
        }
    }

    fn at_rest(&self) -> bool {
        if self.awake > 0 {
            return false;
        }
        let smoothers = [
            &self.rate,
            &self.depth,
            &self.shimmer,
            &self.width,
            &self.mix,
            &self.dry,
        ];
        let aims = weights(&MODES[self.mode], self.width.value());
        let mut aimed = self.weights.iter().flatten().zip(aims.iter().flatten());
        smoothers.iter().all(|s| s.settled())
            && self.centre.settled()
            && aimed.all(|(pole, aim)| pole.target() == *aim && pole.settled())
    }

    fn skip(&mut self, _: &Transport, frames: usize) {
        for _ in 0..frames {
            self.sweep(self.rate.value());
        }
    }
}

#[cfg(test)]
mod tests {
    extern crate std;
    use std::vec;
    use std::vec::Vec;

    use super::*;

    const SR: f32 = 48_000.0;

    fn params(mode: f32, mix: f32) -> [f32; 7] {
        [mode, 0.6, 0.7, 0.5, 1.0, mix, 1.0]
    }

    fn run_stereo(params: &[f32], l: &[f32], r: &[f32]) -> (Vec<f32>, Vec<f32>) {
        let mut e = Ensemble::new();
        e.prepare(&PrepareContext {
            sample_rate: SR,
            max_block: 128,
        });
        e.reset(params);
        let (mut ol, mut or) = (vec![0.0; l.len()], vec![0.0; l.len()]);
        let mut queue = confu_sdk::EventQueue::new();
        for start in (0..l.len()).step_by(128) {
            let end = (start + 128).min(l.len());
            let transport = confu_sdk::Transport {
                frame: start as u64,
                ..Default::default()
            };
            let (a, b) = (&mut ol[start..end], &mut or[start..end]);
            e.process(&mut ProcessContext {
                frames: end - start,
                params,
                events: &[],
                events_out: &mut queue,
                transport: &transport,
                connected_inputs: 0b11,
                inputs: &[&l[start..end], &r[start..end]],
                outputs: &mut [a, b],
            });
        }
        (ol, or)
    }

    fn run(params: &[f32], x: &[f32]) -> (Vec<f32>, Vec<f32>) {
        run_stereo(params, x, x)
    }

    fn sine(f: f32, amplitude: f32, n: usize) -> Vec<f32> {
        (0..n)
            .map(|i| amplitude * libm::sinf(core::f32::consts::TAU * f * i as f32 / SR))
            .collect()
    }

    fn rms(x: &[f32]) -> f32 {
        libm::sqrtf(x.iter().map(|s| s * s).sum::<f32>() / x.len() as f32)
    }

    #[test]
    fn mix_zero_is_a_wire_and_silence_is_exact() {
        let x = sine(440.0, 0.5, 9_600);
        let (l, r) = run(&params(0.0, 0.0), &x);
        assert_eq!(l, x);
        assert_eq!(r, x);
        let silence = vec![0.0; 9_600];
        let (l, r) = run(&params(0.0, 1.0), &silence);
        assert!(l.iter().chain(&r).all(|&v| v == 0.0));
    }

    #[test]
    fn the_lines_sleep_a_second_after_the_input_stops() {
        let n = 3 * SR as usize;
        let mut x = sine(220.0, 0.5, n);
        x[SR as usize / 2..].fill(0.0);
        let (l, r) = run(&params(0.0, 1.0), &x);
        // The tail rings out, then the hiss stops and the output is exact zero.
        let after = SR as usize / 2 + (TAIL_S * SR) as usize + 16;
        assert!(l[after..].iter().chain(&r[after..]).all(|&v| v == 0.0));
        let tail = &l[SR as usize / 2 + 960..SR as usize];
        let db = math::gain_to_db(rms(tail));
        assert!(db < -70.0, "hiss floor {db} dBFS");
    }

    #[test]
    fn three_lines_sit_a_third_of_a_cycle_apart() {
        let spec = MODES[0];
        for step in 0..50 {
            let phase = step as f64 / 50.0;
            let d: Vec<f32> = (0..3)
                .map(|k| delay_ms(&spec, spec.centre, k, phase, 0.0, 1.0, 0.0))
                .collect();
            // Three sines 120° apart sum to zero.
            let sum: f32 = d.iter().map(|d| d - spec.centre).sum();
            assert!(sum.abs() < 1.0e-4, "{sum}");
            for d in d {
                assert!(d >= spec.centre - spec.slow - 1e-4 && d <= spec.centre + spec.slow + 1e-4);
            }
        }
    }

    #[test]
    fn every_sweep_keeps_the_clock_above_twice_the_filter() {
        for spec in MODES {
            let longest = spec.centre + spec.slow + spec.fast;
            let clock = BUCKETS as f32 / (longest * 1.0e-3);
            assert!(clock > 2.1 * spec.filter, "{spec:?}: {clock} Hz");
        }
    }

    #[test]
    fn weights_keep_each_side_at_unity_and_width_zero_is_mono() {
        for spec in MODES {
            for width in [0.0, 0.5, 1.0] {
                let w = weights(&spec, width);
                let (l, r): (f32, f32) =
                    (w.iter().map(|w| w[0]).sum(), w.iter().map(|w| w[1]).sum());
                assert!((l - 1.0).abs() < 1e-5 && (r - 1.0).abs() < 1e-5);
                if width == 0.0 {
                    assert!(
                        w.iter()
                            .take(spec.lines)
                            .all(|w| (w[0] - w[1]).abs() < 1e-6)
                    );
                }
            }
        }
    }

    #[test]
    fn bass_stays_whole_and_a_chord_keeps_its_loudness() {
        let k = SR as usize / 2;
        for mode in 0..3 {
            // The bass passes under the low cut: only the power scale.
            let x = sine(55.0, 0.5, 2 * SR as usize);
            let (l, _) = run(&params(mode as f32, 1.0), &x);
            let db = math::gain_to_db(rms(&l[k..]) / rms(&x[k..]));
            assert!(db < -1.5 && db > -3.0, "mode {mode} bass: {db} dB");
            // A three-note chord above it keeps its level within a dB.
            let x: Vec<f32> = sine(440.0, 0.2, 2 * SR as usize)
                .iter()
                .zip(sine(554.4, 0.2, 2 * SR as usize))
                .zip(sine(659.3, 0.2, 2 * SR as usize))
                .map(|((a, b), c)| a + b + c)
                .collect();
            let (l, r) = run(&params(mode as f32, 1.0), &x);
            for side in [&l, &r] {
                let db = math::gain_to_db(rms(&side[k..]) / rms(&x[k..]));
                assert!(db.abs() < 1.0, "mode {mode} chord: {db} dB");
            }
        }
    }

    #[test]
    fn the_wet_spreads_the_image_and_sums_to_mono_without_a_hole() {
        for mode in 0..3 {
            for f in [220.0, 1_000.0, 3_000.0] {
                let x = sine(f, 0.5, 3 * SR as usize);
                let (l, r) = run(&params(mode as f32, 1.0), &x);
                let k = SR as usize / 2;
                let diff: Vec<f32> = l[k..].iter().zip(&r[k..]).map(|(a, b)| a - b).collect();
                let sum: Vec<f32> = l[k..]
                    .iter()
                    .zip(&r[k..])
                    .map(|(a, b)| 0.5 * (a + b))
                    .collect();
                let channels = libm::sqrtf(0.5 * (rms(&l[k..]).powi(2) + rms(&r[k..]).powi(2)));
                assert!(
                    rms(&diff) > 0.05 * channels,
                    "mode {mode} {f} Hz: no stereo"
                );
                let loss = math::gain_to_db(rms(&sum) / channels);
                assert!(loss > -3.0, "mode {mode} {f} Hz: mono sum {loss} dB");
            }
        }
    }

    #[test]
    fn the_wet_is_detuned_both_ways() {
        // Strings: the wet of a 1 kHz tone spreads into sidebands, and the
        // three lines keep it from beating down to a single null.
        let x = sine(1_000.0, 0.5, 4 * SR as usize);
        let (l, _) = run(&params(0.0, 1.0), &x);
        let k = SR as usize / 2;
        let wet: Vec<f32> = l[k..]
            .iter()
            .zip(&x[k..])
            .map(|(y, x)| y / norm(1.0, 1.0) - x)
            .collect();
        // Envelope over 10 ms windows: no deep null.
        let windows: Vec<f32> = wet.chunks(480).map(rms).collect();
        let mean = rms(&wet);
        let low = windows.iter().cloned().fold(f32::MAX, f32::min);
        assert!(
            math::gain_to_db(low / mean) > -16.0,
            "wet null {}",
            math::gain_to_db(low / mean)
        );
    }

    #[test]
    fn a_mode_change_glides_without_a_click() {
        let mut e = Ensemble::new();
        e.reset(&params(0.0, 1.0));
        let x = sine(110.0, 0.5, 4_800);
        let mut queue = confu_sdk::EventQueue::new();
        let mut out = Vec::new();
        for (block, chunk) in x.chunks(128).enumerate() {
            let p = params(if block < 20 { 0.0 } else { 2.0 }, 1.0);
            let transport = confu_sdk::Transport {
                frame: (block * 128) as u64,
                ..Default::default()
            };
            let (mut a, mut b) = (vec![0.0; chunk.len()], vec![0.0; chunk.len()]);
            e.process(&mut ProcessContext {
                frames: chunk.len(),
                params: &p,
                events: &[],
                events_out: &mut queue,
                transport: &transport,
                connected_inputs: 0b11,
                inputs: &[chunk, chunk],
                outputs: &mut [&mut a, &mut b],
            });
            out.extend(a);
        }
        let jump = out
            .windows(2)
            .map(|w| (w[1] - w[0]).abs())
            .fold(0.0, f32::max);
        // A 110 Hz sine at 0.5 moves at most 0.0072 a sample.
        assert!(jump < 0.02, "{jump}");
    }

    #[test]
    fn dry_zero_leaves_only_the_lines_for_a_return() {
        let x = sine(1_000.0, 0.5, 2 * SR as usize);
        let mut p = params(0.0, 1.0);
        p[DRY] = 0.0;
        let (l, _) = run(&p, &x);
        let k = SR as usize / 2;
        // The wet alone, near unity (detuned lines sum in power), no dry.
        let db = math::gain_to_db(rms(&l[k..]) / rms(&x[k..]));
        assert!(db > -4.0 && db < 0.0, "{db} dB");
        let bass = sine(40.0, 0.5, 2 * SR as usize);
        let (l, _) = run(&p, &bass);
        assert!(math::gain_to_db(rms(&l[k..]) / rms(&bass[k..])) < -15.0);
    }
}
