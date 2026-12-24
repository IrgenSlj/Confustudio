//! `confu.reverb`: an eight-line feedback delay network reverb.
//!
//! Mono in, stereo out. Low cut → pre-delay → four series all-pass
//! diffusers that grow with Size → eight slowly moving delay lines mixed
//! by a Householder matrix (lossless, so decay is set exactly by the
//! per-line gains) with a damping low-pass in each line. Decay time is the
//! RT60 at low frequencies.
//!
//! Each line's length drifts by a fraction of a millisecond at its own slow
//! rate. A static network colours a sustained sound with a fixed comb of
//! resonances; moving lines let those resonances wander, so pads and vocals
//! bloom instead of ringing metallic.

use confu_dsp::{
    filter::{Svf, SvfMode},
    math,
    rest::Stillness,
    smooth::{OnePole, Smoother},
};
use confu_sdk::{
    Block, Curve, Family, Module, ModuleDescriptor, ModuleKind, Notch, Page, ParamDescriptor,
    PortDescriptor, PortKind, PrepareContext, ProcessContext, Smoothing, Transport, Unit,
};

const SIZE: usize = 0;
const DECAY: usize = 1;
const DAMPING: usize = 2;
const PREDELAY: usize = 3;
const MIX: usize = 4;
const DRY: usize = 5;
const LOW_CUT: usize = 6;

const PARAMS: [ParamDescriptor; 7] = [
    ParamDescriptor {
        id: "size",
        name: "Size",
        unit: Unit::Percent,
        min: 0.0,
        max: 1.0,
        default: 0.6,
        curve: Curve::Linear,
        smoothing: Smoothing::None,
        labels: &[],
    },
    ParamDescriptor {
        id: "decay",
        name: "Decay",
        unit: Unit::None,
        min: 0.2,
        max: 12.0,
        default: 2.2,
        curve: Curve::Exponential,
        smoothing: Smoothing::Multiplicative { ms: 10.0 },
        labels: &[],
    },
    ParamDescriptor {
        id: "damping",
        name: "Damping",
        unit: Unit::Hz,
        min: 1_000.0,
        max: 18_000.0,
        default: 6_000.0,
        curve: Curve::Exponential,
        smoothing: Smoothing::Multiplicative { ms: 10.0 },
        labels: &[],
    },
    ParamDescriptor {
        id: "predelay",
        name: "Pre-delay",
        unit: Unit::Ms,
        min: 0.0,
        max: 200.0,
        default: 15.0,
        curve: Curve::Cubic,
        smoothing: Smoothing::None,
        labels: &[],
    },
    ParamDescriptor {
        id: "mix",
        name: "Wet",
        unit: Unit::Percent,
        min: 0.0,
        max: 1.0,
        default: 1.0,
        curve: Curve::Linear,
        smoothing: Smoothing::Exponential { ms: 20.0 },
        labels: &[],
    },
    ParamDescriptor {
        id: "dry",
        name: "Dry",
        unit: Unit::Percent,
        min: 0.0,
        max: 1.0,
        default: 0.0,
        curve: Curve::Fader,
        smoothing: Smoothing::Exponential { ms: 20.0 },
        labels: &[],
    },
    ParamDescriptor {
        id: "low_cut",
        name: "Low Cut",
        unit: Unit::Hz,
        min: 20.0,
        max: 600.0,
        default: 100.0,
        curve: Curve::Exponential,
        smoothing: Smoothing::None,
        labels: &[],
    },
];

const fn input(id: &'static str, name: &'static str) -> PortDescriptor {
    PortDescriptor {
        id,
        name,
        kind: PortKind::Audio,
        channels: 1,
    }
}

const INPUTS: [PortDescriptor; 3] = [
    input("in", "Mono Send"),
    input("l", "Left"),
    input("r", "Right"),
];

const OUTPUTS: [PortDescriptor; 2] = [
    PortDescriptor {
        id: "l",
        name: "Left",
        kind: PortKind::Audio,
        channels: 1,
    },
    PortDescriptor {
        id: "r",
        name: "Right",
        kind: PortKind::Audio,
        channels: 1,
    },
];

/// Its code name, empty for now: it shows its plain name.
const CODE_NAME: &str = "";

/// Descriptor for `confu.reverb`.
pub static DESCRIPTOR: ModuleDescriptor = ModuleDescriptor {
    id: "confu.reverb",
    name: crate::named(CODE_NAME, "Reverb"),
    version: 5,
    kind: ModuleKind::Effect,
    params: &PARAMS,
    inputs: &INPUTS,
    outputs: &OUTPUTS,
    block: Block {
        family: Family::Effect,
        input: Some(Notch::Sound),
        output: Some(Notch::Sound),
        controls: &["size", "decay", "damping", "mix", "dry"],
        pages: &[Page {
            name: "Reverb",
            params: &[
                "size", "decay", "damping", "predelay", "low_cut", "mix", "dry",
            ],
        }],
    },
};

const LINES: usize = 8;
/// Line lengths in ms at size 1 (mutually prime in samples at common rates).
const LINE_MS: [f32; LINES] = [43.1, 51.7, 59.3, 67.9, 74.3, 83.9, 91.1, 101.3];
/// Diffuser lengths in ms at size 1; size 0 halves them.
const DIFFUSER_MS: [f32; 4] = [6.37, 4.79, 3.61, 2.33];
/// All-pass coefficients: dense first, gentler after, so a snare smears
/// into a wash without the diffusers ringing on their own.
const DIFFUSION: [f32; 4] = [0.75, 0.75, 0.625, 0.625];
/// Line drift rates in Hz: slow, and unrelated so no beat repeats.
const DRIFT_HZ: [f32; LINES] = [0.31, 0.47, 0.23, 0.61, 0.37, 0.53, 0.29, 0.71];
/// Line drift depth in ms (each way). About two cents of pitch wander at
/// the fastest rate: heard as life, never as chorus.
const DRIFT_MS: f32 = 0.30;
const MAX_PREDELAY_MS: f32 = 200.0;
/// Size and pre-delay glide over this time constant: turning them while the
/// tail rings bends its pitch slightly, like tape, instead of clicking.
const GLIDE_MS: f32 = 60.0;

/// Samples mirrored past the ring's end for branch-free 4-point reads.
const GUARD: usize = 3;

/// A delay line whose length glides: written every sample, read with linear
/// interpolation `delay` samples behind the write head.
#[derive(Debug, Default)]
struct Glide {
    /// The ring, then a copy of its first [`GUARD`] samples so a
    /// 4-point read never wraps.
    buf: Vec<f32>,
    /// Ring length (without the guard).
    len: usize,
    write: usize,
    still: Stillness,
    delay: OnePole,
    /// Samples kept free beyond the longest length for `read_moved`.
    margin: f32,
}

impl Glide {
    fn with_capacity(samples: usize, sample_rate: f32) -> Self {
        Self::with_margin(samples, 0, sample_rate)
    }

    fn with_margin(samples: usize, margin: usize, sample_rate: f32) -> Self {
        let mut delay = OnePole::new(1.0);
        delay.set_time(GLIDE_MS, sample_rate);
        let len = (samples + margin).max(3);
        Self {
            buf: vec![0.0; len + GUARD],
            len,
            write: 0,
            still: Stillness::default(),
            delay,
            margin: margin as f32,
        }
    }

    /// Sets the length to glide to, clamped to what the buffer holds.
    fn set_length(&mut self, samples: f32) {
        let max = (self.len - 2) as f32 - self.margin;
        self.delay.set_target(samples.clamp(1.0, max));
    }

    /// Jumps to the target length.
    fn settle(&mut self) {
        self.delay.reset(self.delay.target());
    }

    /// The target length in samples.
    fn length(&self) -> f32 {
        self.delay.target()
    }

    /// Reads the line's output and advances its length by one sample.
    #[inline]
    fn read(&mut self) -> f32 {
        self.read_linear()
    }

    /// As [`Glide::read`], `offset` samples further back (up to the
    /// margin), with 4-point Hermite interpolation: inside the feedback
    /// loop a linear read would be a low-pass whose depth follows the
    /// drift, a slow tremolo on the highs.
    #[inline]
    fn read_moved(&mut self, offset: f32) -> f32 {
        let delay = (self.delay.tick() + offset).max(2.0);
        let whole = delay as usize;
        let t = delay - whole as f32;
        // Oldest of the four first: with the guard they are contiguous.
        let start = self.index(whole + 2);
        let [y3, y2, y1, y0] = self.buf[start..start + 4] else {
            unreachable!()
        };
        let c1 = 0.5 * (y2 - y0);
        let c2 = y0 - 2.5 * y1 + 2.0 * y2 - 0.5 * y3;
        let c3 = 0.5 * (y3 - y0) + 1.5 * (y1 - y2);
        ((c3 * t + c2) * t + c1) * t + y1
    }

    /// Buffer index of the sample written `delay` samples ago (`1..=len`).
    #[inline]
    fn index(&self, delay: usize) -> usize {
        let len = self.len;
        let i = self.write + len - delay;
        if i >= len { i - len } else { i }
    }

    /// Reads at the gliding length with linear interpolation.
    #[inline]
    fn read_linear(&mut self) -> f32 {
        let delay = self.delay.tick();
        let whole = delay as usize;
        let frac = delay - whole as f32;
        let older = self.index(whole + 1);
        let [older, newer] = self.buf[older..older + 2] else {
            unreachable!()
        };
        newer + (older - newer) * frac
    }

    #[inline]
    fn write(&mut self, x: f32) {
        self.buf[self.write] = x;
        if self.write < GUARD {
            self.buf[self.len + self.write] = x;
        }
        self.write += 1;
        if self.write == self.len {
            self.write = 0;
        }
    }

    fn clear(&mut self) {
        self.buf.fill(0.0);
        self.write = 0;
        self.still.clear();
    }

    /// After a block: whether it took in silence.
    fn listen(&mut self, frames: usize) {
        self.still.hear(&self.buf[..self.len], self.write, frames);
    }

    /// Holds nothing but silence, at a length that stands.
    fn rests(&self) -> bool {
        self.still.fills(self.len) && self.delay.settled()
    }

    /// `frames` of silence at rest.
    fn skip(&mut self, frames: usize) {
        self.write = (self.write + frames) % self.len.max(1);
    }
}

/// The reverb.
#[derive(Debug, Default)]
pub struct Reverb {
    low_cut: Svf,
    predelay: Glide,
    diffusers: [Glide; 4],
    lines: [Glide; LINES],
    /// Drift phases in cycles, their increments and depth in samples.
    drift: [f32; LINES],
    drift_step: [f32; LINES],
    drift_depth: f32,
    gains: [f32; LINES],
    damp_state: [f32; LINES],
    damp: f32,
    /// Decay and damping glide; the lines' gains and damping follow them
    /// while they move.
    decay: Smoother,
    damping: Smoother,
    mix: OnePole,
    dry: OnePole,
    sample_rate: f32,
    applied: [f32; 3],
}

/// A sine-like wave in `-1..=1` for a phase in cycles (`0..1`): two
/// parabolas, smooth enough for a slow delay drift and cheap per sample.
#[inline]
fn drift_wave(phase: f32) -> f32 {
    let x = 2.0 * phase - 1.0;
    4.0 * x * (1.0 - math::abs(x))
}

/// A tail that dies away becomes silence before it turns subnormal.
#[inline]
fn snapped(x: f32) -> f32 {
    if math::abs(x) < 1.0e-20 { 0.0 } else { x }
}

impl Reverb {
    /// A reverb; call `prepare` before use.
    pub fn new() -> Self {
        Self::default()
    }

    fn glides(&self) -> impl Iterator<Item = &Glide> {
        (self.diffusers.iter().chain(&self.lines)).chain([&self.predelay])
    }

    fn glides_mut(&mut self) -> impl Iterator<Item = &mut Glide> {
        (self.diffusers.iter_mut().chain(&mut self.lines)).chain([&mut self.predelay])
    }

    /// The lines' drift moves on by a sample.
    #[inline]
    fn wander(&mut self) {
        for (phase, step) in self.drift.iter_mut().zip(&self.drift_step) {
            *phase += step;
            if *phase >= 1.0 {
                *phase -= 1.0;
            }
        }
    }

    fn settle(&mut self) {
        self.predelay.settle();
        for l in self.diffusers.iter_mut().chain(&mut self.lines) {
            l.settle();
        }
    }

    fn configure(&mut self, p: &[f32]) {
        let sr = self.sample_rate;
        let scale = 0.35 + 0.65 * p[SIZE];
        let spread = 0.5 + 0.5 * p[SIZE];
        for (diffuser, ms) in self.diffusers.iter_mut().zip(DIFFUSER_MS) {
            diffuser.set_length(libm::floorf(ms * spread * 0.001 * sr));
        }
        for (line, ms) in self.lines.iter_mut().zip(LINE_MS) {
            // Whole samples keep the lines mutually prime once settled.
            line.set_length(libm::floorf(ms * scale * 0.001 * sr));
        }
        self.set_decay(self.decay.value());
        self.predelay
            .set_length(libm::floorf(p[PREDELAY] * 0.001 * sr));
        self.low_cut
            .set(p[LOW_CUT], core::f32::consts::FRAC_1_SQRT_2, sr);
        self.applied = [p[SIZE], p[PREDELAY], p[LOW_CUT]];
    }

    /// Sets the lines' gains for a decay (RT60) of `seconds`.
    fn set_decay(&mut self, seconds: f32) {
        let sr = self.sample_rate;
        for (g, line) in self.gains.iter_mut().zip(&self.lines) {
            // -60 dB after `decay` seconds.
            *g = math::pow(10.0, -3.0 * line.length() / (seconds * sr));
        }
    }

    /// Sets the lines' damping corner to `hz`.
    fn set_damping(&mut self, hz: f32) {
        self.damp = 1.0 - math::exp(-math::TAU * hz / self.sample_rate);
    }

    /// Builds the decay and damping smoothers resting at `params`.
    fn rest_smoothers(&mut self, params: &[f32]) {
        let sr = self.sample_rate;
        self.decay = Smoother::new(PARAMS[DECAY].smoothing, params[DECAY], sr);
        self.damping = Smoother::new(PARAMS[DAMPING].smoothing, params[DAMPING], sr);
        self.set_damping(params[DAMPING]);
    }
}

impl Module for Reverb {
    fn descriptor(&self) -> &'static ModuleDescriptor {
        &DESCRIPTOR
    }

    fn prepare(&mut self, ctx: &PrepareContext) {
        let sr = ctx.sample_rate;
        self.sample_rate = sr;
        let samples = |ms: f32| (ms * 0.001 * sr) as usize + 2;
        self.predelay = Glide::with_capacity(samples(MAX_PREDELAY_MS), sr);
        self.diffusers = DIFFUSER_MS.map(|ms| Glide::with_capacity(samples(ms), sr));
        self.drift_depth = DRIFT_MS * 0.001 * sr;
        let margin = 2 * self.drift_depth as usize + 2;
        self.lines = LINE_MS.map(|ms| Glide::with_margin(samples(ms), margin, sr));
        self.drift_step = DRIFT_HZ.map(|hz| hz / sr);
        self.dry.set_time(20.0, ctx.sample_rate);
        self.mix.set_time(20.0, sr);
        let defaults = PARAMS.map(|p| p.default);
        self.rest_smoothers(&defaults);
        self.configure(&defaults);
        self.settle();
    }

    fn reset(&mut self, params: &[f32]) {
        self.predelay.clear();
        for l in &mut self.diffusers {
            l.clear();
        }
        for l in &mut self.lines {
            l.clear();
        }
        self.damp_state = [0.0; LINES];
        self.mix.reset(params[MIX]);
        self.dry.reset(params[DRY]);
        self.low_cut.reset();
        // Lines start spread across their drift cycles.
        self.drift = core::array::from_fn(|k| k as f32 / LINES as f32);
        if self.sample_rate > 0.0 {
            self.rest_smoothers(params);
            self.configure(params);
            self.settle();
        }
    }

    fn process(&mut self, ctx: &mut ProcessContext<'_, '_>) {
        if self.lines[0].buf.is_empty() {
            return;
        }
        let p = ctx.params;
        if self.applied != [p[SIZE], p[PREDELAY], p[LOW_CUT]] {
            self.configure(p);
        }
        self.decay.set_target(p[DECAY]);
        self.damping.set_target(p[DAMPING]);
        self.mix.set_target(p[MIX]);
        self.dry.set_target(ctx.params[DRY]);
        let stereo = ctx.input_connected(1) || ctx.input_connected(2);
        let [send, left, right, ..] = ctx.inputs else {
            return;
        };
        let [out_l, out_r] = ctx.outputs else {
            return;
        };
        for i in 0..ctx.frames {
            let (decay, damping) = (self.decay.value(), self.damping.value());
            let next = (self.decay.tick(), self.damping.tick());
            if next.0 != decay {
                self.set_decay(next.0);
            }
            if next.1 != damping {
                self.set_damping(next.1);
            }
            let mut x = self.predelay.read();
            let input = if stereo {
                (left[i] + right[i]) * 0.5
            } else {
                send[i]
            };
            self.predelay
                .write(self.low_cut.tick(input, SvfMode::Highpass));
            for (d, g) in self.diffusers.iter_mut().zip(DIFFUSION) {
                // Schroeder all-pass.
                let delayed = d.read();
                let v = snapped(x + g * delayed);
                d.write(v);
                x = delayed - g * v;
            }

            self.wander();
            let mut taps = [0.0_f32; LINES];
            let depth = self.drift_depth;
            for ((t, line), phase) in taps.iter_mut().zip(&mut self.lines).zip(&self.drift) {
                *t = line.read_moved(depth * (1.0 + drift_wave(*phase)));
            }
            let (mut l, mut r) = (0.0, 0.0);
            for (k, t) in taps.iter().enumerate() {
                if k % 2 == 0 {
                    l += t;
                } else {
                    r += t;
                }
            }
            // Householder reflection: y = t − (2/N)·Σt. Lossless.
            let sum: f32 = taps.iter().sum::<f32>() * (2.0 / LINES as f32);
            let damp = self.damp;
            let lines = self
                .lines
                .iter_mut()
                .zip(&self.gains)
                .zip(&mut self.damp_state);
            for (k, ((line, gain), s)) in lines.enumerate() {
                let fed = (taps[k] - sum) * gain;
                *s = snapped(*s + (fed - *s) * damp);
                let sign = if k % 2 == 0 { 1.0 } else { -1.0 };
                line.write(*s + sign * 0.35 * x);
            }
            let wet = self.mix.tick() * 0.5;
            let dry = self.dry.tick();
            if stereo {
                out_l[i] = wet * l + dry * left[i];
                out_r[i] = wet * r + dry * right[i];
            } else {
                out_l[i] = wet * l;
                out_r[i] = wet * r;
            }
        }
        self.glides_mut().for_each(|g| g.listen(ctx.frames));
    }

    fn at_rest(&self) -> bool {
        self.low_cut.is_silent()
            && self.damp_state == [0.0; LINES]
            && [&self.decay, &self.damping].iter().all(|s| s.settled())
            && [&self.mix, &self.dry].iter().all(|s| s.settled())
            && self.glides().all(Glide::rests)
    }

    fn skip(&mut self, _: &Transport, frames: usize) {
        self.glides_mut().for_each(|g| g.skip(frames));
        for _ in 0..frames {
            self.wander();
        }
    }
}

#[cfg(test)]
mod tests {
    extern crate std;
    use super::*;
    use std::vec;
    use std::vec::Vec;

    /// Renders a sine through the reverb, switching `size` and
    /// `predelay` halfway; returns the left output.
    fn render(change: bool) -> Vec<f32> {
        const N: usize = 48_000;
        let mut reverb = Reverb::new();
        reverb.prepare(&PrepareContext {
            sample_rate: 48_000.0,
            max_block: N,
        });
        let mut params: Vec<f32> = PARAMS.iter().map(|p| p.default).collect();
        params[MIX] = 1.0;
        params[DRY] = 0.0;
        reverb.reset(&params);
        // A steady low sine: its reverb is smooth, so a jump in a read
        // position shows as a step.
        let input: Vec<f32> = (0..N)
            .map(|i| 0.5 * math::sin(math::TAU * ((i as f64 * 80.0 / 48_000.0).fract() as f32)))
            .collect();
        let silence = vec![0.0; N];
        let mut out = vec![0.0; N];
        let mut right = vec![0.0; N];
        let mut q = confu_sdk::EventQueue::new();
        let transport = confu_sdk::Transport::default();
        for (start, end) in [(0, N / 2), (N / 2, N)] {
            if start > 0 && change {
                params[SIZE] = 0.1;
                params[PREDELAY] = 150.0;
            }
            let inputs: [&[f32]; 3] = [
                &input[start..end],
                &silence[start..end],
                &silence[start..end],
            ];
            let mut outputs: [&mut [f32]; 2] = [&mut out[start..end], &mut right[start..end]];
            reverb.process(&mut ProcessContext {
                frames: end - start,
                params: &params,
                events: &[],
                events_out: &mut q,
                transport: &transport,
                connected_inputs: 1,
                inputs: &inputs,
                outputs: &mut outputs,
            });
        }
        out
    }

    fn largest_step(x: &[f32]) -> f32 {
        x.windows(2)
            .map(|w| (w[1] - w[0]).abs())
            .fold(0.0, f32::max)
    }

    #[test]
    fn moving_size_and_predelay_during_the_tail_does_not_click() {
        let still = render(false);
        let moved = render(true);
        let tail = 24_000..27_000;
        let (a, b) = (
            largest_step(&still[tail.clone()]),
            largest_step(&moved[tail]),
        );
        assert!(b < 2.0 * a, "step {b} after the change vs {a} without");
    }
}
