//! `confu.autopan`: Panama Automatic, a pan that moves by itself, in time.
//!
//! A wave as long as Rate says swings the sound between left and right at
//! equal power, so it stays as loud wherever it stands. Width says how far
//! the right side's wave runs behind the left's: at 100% they stand opposite
//! each other and the sound pans, at 0% they move together and it is a
//! tremolo.
//!
//! The wave is a function of the engine's clock, which also runs while the
//! song is stopped: a pedal under live playing keeps moving. A short glide
//! rounds the square's edges and any jump of the clock or of a knob.

use confu_dsp::{
    math, noise,
    smooth::{OnePole, Smoother},
};
use confu_sdk::{
    Block, Curve, Family, Module, ModuleDescriptor, ModuleKind, Notch, PPQ, Page, ParamDescriptor,
    PortDescriptor, PortKind, PrepareContext, ProcessContext, Smoothing, Transport, Unit,
};

const RATE: usize = 0;
const DEPTH: usize = 1;
const WIDTH: usize = 2;
const WAVE: usize = 3;

/// The length of a round at each Rate, in quarter notes.
const ROUNDS: [f64; 7] = [0.25, 0.5, 1.0, 2.0, 4.0, 8.0, 16.0];
/// How fast a side follows its wave.
const GLIDE_MS: f32 = 3.0;
/// Which random numbers the random wave draws.
const DRAW: u64 = 0x5061_6e61;

const fn stepped(
    id: &'static str,
    name: &'static str,
    labels: &'static [&'static str],
    default: f32,
) -> ParamDescriptor {
    ParamDescriptor {
        id,
        name,
        unit: Unit::None,
        min: 0.0,
        max: labels.len() as f32 - 1.0,
        default,
        curve: Curve::Stepped(labels.len() as u16),
        smoothing: Smoothing::None,
        labels,
    }
}

const fn percent(id: &'static str, name: &'static str, default: f32) -> ParamDescriptor {
    ParamDescriptor {
        id,
        name,
        unit: Unit::Percent,
        min: 0.0,
        max: 1.0,
        default,
        curve: Curve::Linear,
        smoothing: Smoothing::Exponential { ms: 20.0 },
        labels: &[],
    }
}

const PARAMS: [ParamDescriptor; 4] = [
    stepped(
        "rate",
        "Rate",
        &["1/16", "1/8", "1/4", "1/2", "Bar", "2 Bars", "4 Bars"],
        3.0,
    ),
    percent("depth", "Depth", 0.7),
    percent("width", "Width", 1.0),
    stepped(
        "wave",
        "Wave",
        &["Sine", "Triangle", "Square", "Random"],
        0.0,
    ),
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

/// Descriptor for `confu.autopan`.
pub static DESCRIPTOR: ModuleDescriptor = ModuleDescriptor {
    id: "confu.autopan",
    name: "Panama Automatic",
    version: 1,
    kind: ModuleKind::Effect,
    params: &PARAMS,
    inputs: &PORTS,
    outputs: &PORTS,
    block: Block {
        family: Family::Effect,
        input: Some(Notch::Sound),
        output: Some(Notch::Sound),
        controls: &["rate", "depth", "width", "wave"],
        pages: &[Page {
            name: "Pan",
            params: &["rate", "depth", "width", "wave"],
        }],
    },
};

/// The random wave's value in round `n`, from -1 to 1.
fn drawn(n: i64) -> f32 {
    let bits = (noise::counter(DRAW, n as u64) >> 40) as f32;
    bits / 8_388_608.0 - 1.0
}

/// Where `wave` stands `at` rounds from the start, from -1 to 1, on a side
/// that runs `behind` of a round behind.
fn wave(wave: usize, at: f64, behind: f32) -> f32 {
    let round = math::floor(at);
    if wave == 3 {
        // Drawn once a round: behind by half is opposite, by a quarter a
        // number of its own.
        let turn = core::f32::consts::TAU * behind;
        let n = round as i64;
        return (math::cos(turn) * drawn(n) + math::sin(turn) * drawn(!n)).clamp(-1.0, 1.0);
    }
    let phase = (at - round) as f32 - behind;
    let phase = if phase < 0.0 { phase + 1.0 } else { phase };
    match wave {
        0 => math::sin(core::f32::consts::TAU * phase),
        1 => 1.0 - math::abs(4.0 * ((phase + 0.25) % 1.0) - 2.0),
        _ if phase < 0.5 => 1.0,
        _ => -1.0,
    }
}

/// A side's gain when the pan stands `away` from it, from -1 (all on this
/// side) to 1 (none): squared, both sides' add up to two.
fn gain(away: f32) -> f32 {
    let angle = core::f32::consts::FRAC_PI_4 * away;
    math::cos(angle) - math::sin(angle)
}

/// The autopan.
#[derive(Debug)]
pub struct Autopan {
    depth: Smoother,
    width: Smoother,
    /// How far the pan stands from each side.
    away: [OnePole; 2],
    /// Rate and Wave, as the last block had them.
    params: [f32; PARAMS.len()],
}

impl Default for Autopan {
    fn default() -> Self {
        let smoother = |i: usize| Smoother::new(PARAMS[i].smoothing, PARAMS[i].default, 48_000.0);
        Self {
            depth: smoother(DEPTH),
            width: smoother(WIDTH),
            away: [OnePole::new(0.0); 2],
            params: PARAMS.map(|p| p.default),
        }
    }
}

impl Autopan {
    /// Moves both sides on by a frame.
    fn step(&mut self, transport: &Transport, frame: u64) {
        let rounds = transport.tick_at(frame) / (PPQ * ROUNDS[self.params[RATE] as usize]);
        let (depth, width) = (self.depth.tick(), self.width.tick());
        for (away, behind) in self.away.iter_mut().zip([0.0, 0.5 * width]) {
            away.set_target(depth * wave(self.params[WAVE] as usize, rounds, behind));
            away.tick();
        }
    }
}

impl Module for Autopan {
    fn descriptor(&self) -> &'static ModuleDescriptor {
        &DESCRIPTOR
    }

    fn prepare(&mut self, ctx: &PrepareContext) {
        let smoother =
            |i: usize| Smoother::new(PARAMS[i].smoothing, PARAMS[i].default, ctx.sample_rate);
        self.depth = smoother(DEPTH);
        self.width = smoother(WIDTH);
        for away in &mut self.away {
            away.set_time(GLIDE_MS, ctx.sample_rate);
        }
    }

    fn reset(&mut self, params: &[f32]) {
        self.depth.reset(params[DEPTH]);
        self.width.reset(params[WIDTH]);
        self.away.iter_mut().for_each(|away| away.reset(0.0));
        self.params.copy_from_slice(params);
    }

    fn process(&mut self, ctx: &mut ProcessContext<'_, '_>) {
        self.params.copy_from_slice(ctx.params);
        self.depth.set_target(ctx.params[DEPTH]);
        self.width.set_target(ctx.params[WIDTH]);
        for i in 0..ctx.frames {
            self.step(ctx.transport, ctx.transport.frame + i as u64);
            for side in 0..2 {
                ctx.outputs[side][i] = ctx.inputs[side][i] * gain(self.away[side].value());
            }
        }
    }

    /// Silence stays silence wherever the pan stands.
    fn at_rest(&self) -> bool {
        self.depth.settled() && self.width.settled()
    }

    fn skip(&mut self, transport: &Transport, frames: usize) {
        for i in 0..frames {
            self.step(transport, transport.frame + i as u64);
        }
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    const SR: f32 = 48_000.0;
    /// A round at Rate 1/2, 120 BPM.
    const ROUND: usize = 48_000;

    /// Both sides of a constant 0.5, over two rounds, in blocks of `block`.
    fn run(params: [f32; 4], block: usize) -> [Vec<f32>; 2] {
        let mut pan = Autopan::default();
        pan.prepare(&PrepareContext {
            sample_rate: SR,
            max_block: block,
        });
        pan.reset(&params);
        let input = vec![0.5; block];
        let mut out = [Vec::new(), Vec::new()];
        let mut queue = confu_sdk::EventQueue::new();
        while out[0].len() < 2 * ROUND {
            let (mut l, mut r) = (vec![0.0; block], vec![0.0; block]);
            pan.process(&mut ProcessContext {
                frames: block,
                params: &params,
                events: &[],
                events_out: &mut queue,
                transport: &Transport {
                    frame: out[0].len() as u64,
                    ..Transport::default()
                },
                connected_inputs: 0b11,
                inputs: &[&input, &input],
                outputs: &mut [&mut l, &mut r],
            });
            out[0].extend(l);
            out[1].extend(r);
        }
        out.map(|mut side| {
            side.truncate(2 * ROUND);
            side
        })
    }

    fn range(side: &[f32]) -> (f32, f32) {
        let low = side.iter().copied().fold(f32::MAX, f32::min);
        (low, side.iter().copied().fold(f32::MIN, f32::max))
    }

    #[test]
    fn every_wave_pans_from_side_to_side_as_loud_all_the_way() {
        for wave in 0..4 {
            let [l, r] = run([3.0, 1.0, 1.0, wave as f32], 128);
            for (i, (l, r)) in l.iter().zip(&r).enumerate() {
                let power = l * l + r * r;
                assert!((power - 0.5).abs() < 1e-4, "wave {wave}, {i}: {power}");
            }
            if wave < 3 {
                for (low, high) in [range(&l), range(&r)] {
                    assert!(low < 0.01 && high > 0.7, "wave {wave}: {low} to {high}");
                }
            }
        }
    }

    #[test]
    fn without_width_both_sides_move_as_one() {
        for wave in 0..4 {
            let [l, r] = run([3.0, 1.0, 0.0, wave as f32], 128);
            assert_eq!(l, r, "wave {wave}");
            let (low, high) = range(&l);
            assert!(high - low > 0.05, "wave {wave}: {low} to {high}");
        }
    }

    #[test]
    fn the_wave_keeps_time() {
        let [l, r] = run([3.0, 1.0, 1.0, 0.0], 128);
        // A quarter into each round it stands on the right, then on the left.
        for round in 0..2 {
            let at = |part: usize| round * ROUND + part * ROUND / 4;
            assert!(l[at(1)] < 0.01 && r[at(1)] > 0.7);
            assert!(r[at(3)] < 0.01 && l[at(3)] > 0.7);
        }
    }

    #[test]
    fn no_wave_jumps() {
        for wave in 0..4 {
            for side in run([0.0, 1.0, 1.0, wave as f32], 128) {
                let step = side.windows(2).map(|w| (w[1] - w[0]).abs());
                let most = step.fold(0.0, f32::max);
                assert!(most < 0.01, "wave {wave}: {most}");
            }
        }
    }

    #[test]
    fn without_depth_the_sound_passes_bit_exact() {
        for side in run([3.0, 0.0, 1.0, 0.0], 128) {
            assert!(side.iter().all(|x| x.to_bits() == 0.5f32.to_bits()));
        }
    }

    #[test]
    fn a_block_of_any_size_gives_the_same_sound() {
        let params = [1.0, 0.8, 0.4, 3.0];
        assert_eq!(run(params, 128), run(params, 1));
    }
}
