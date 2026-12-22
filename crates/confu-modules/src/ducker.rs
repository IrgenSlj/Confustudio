//! `confu.ducker`: RonaldDuck, a ducker that pumps in time.
//!
//! The ducking curve is the instrument. Each period of the beat (1/16 to a
//! bar) replays one curve: a short fade down by Depth, a hold, and a release
//! back to unity whose tension the Curve knob bends, from a slow swell to a
//! fast snap. Times are fractions of the period, so the duck breathes with
//! the tempo and always ends where the next one starts.
//!
//! The curve is a pure function of the musical position, so a render is
//! bit-identical at any block size and the screen can draw the same curve
//! with a dot riding it. Stopped, the duck fades out and the signal passes
//! bit-exact; so does Depth 0.
//!
//! Source Notes plays the same curve from each note of a key track (an
//! event cable from that track's sequencer), over the Rate's length.

use confu_dsp::{math, smooth::OnePole, smooth::Smoother};
use confu_sdk::{
    Block, Curve, EventKind, Family, Module, ModuleDescriptor, ModuleKind, Notch, PPQ, Page,
    ParamDescriptor, PortDescriptor, PortKind, PrepareContext, ProcessContext, Smoothing, Unit,
};

const DEPTH: usize = 0;
const RATE: usize = 1;
const ATTACK: usize = 2;
const HOLD: usize = 3;
const RELEASE: usize = 4;
const SHAPE: usize = 5;
const MIX: usize = 6;
const SOURCE: usize = 7;

/// Period of each Rate position, in quarter notes.
pub const RATES: [f64; 5] = [0.25, 0.5, 1.0, 2.0, 4.0];

/// Ticks one run of the curve lasts at `params`.
pub fn period(params: &[f32]) -> f64 {
    PPQ * RATES[(params[RATE].max(0.0) + 0.5) as usize % RATES.len()]
}

/// The shortest fade down, so a hard duck never clicks.
const MIN_ATTACK_S: f32 = 0.001;
/// How fast the duck fades in on Play and out on Stop.
const ENGAGE_MS: f32 = 5.0;

const fn param(
    id: &'static str,
    name: &'static str,
    unit: Unit,
    (min, max, default): (f32, f32, f32),
    curve: Curve,
    smoothing: Smoothing,
    labels: &'static [&'static str],
) -> ParamDescriptor {
    ParamDescriptor {
        id,
        name,
        unit,
        min,
        max,
        default,
        curve,
        smoothing,
        labels,
    }
}

const PARAMS: [ParamDescriptor; 8] = [
    param(
        "depth",
        "Depth",
        Unit::Percent,
        (0.0, 1.0, 0.6),
        Curve::Linear,
        Smoothing::Exponential { ms: 20.0 },
        &[],
    ),
    param(
        "rate",
        "Rate",
        Unit::None,
        (0.0, 4.0, 2.0),
        Curve::Stepped(5),
        Smoothing::None,
        &["1/16", "1/8", "1/4", "1/2", "Bar"],
    ),
    param(
        "attack",
        "Attack",
        Unit::Percent,
        (0.0, 0.25, 0.02),
        Curve::Linear,
        Smoothing::None,
        &[],
    ),
    param(
        "hold",
        "Hold",
        Unit::Percent,
        (0.0, 0.5, 0.05),
        Curve::Linear,
        Smoothing::None,
        &[],
    ),
    param(
        "release",
        "Release",
        Unit::Percent,
        (0.05, 1.0, 0.6),
        Curve::Linear,
        Smoothing::None,
        &[],
    ),
    param(
        "shape",
        "Curve",
        Unit::None,
        (-1.0, 1.0, 0.4),
        Curve::Linear,
        Smoothing::None,
        &[],
    ),
    param(
        "mix",
        "Mix",
        Unit::Percent,
        (0.0, 1.0, 1.0),
        Curve::Linear,
        Smoothing::Exponential { ms: 20.0 },
        &[],
    ),
    param(
        "source",
        "Source",
        Unit::None,
        (0.0, 1.0, 0.0),
        Curve::Stepped(2),
        Smoothing::None,
        &["Beat", "Notes"],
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

/// Descriptor for `confu.ducker`.
pub static DESCRIPTOR: ModuleDescriptor = ModuleDescriptor {
    id: "confu.ducker",
    name: "RonaldDuck",
    version: 2,
    kind: ModuleKind::Effect,
    params: &PARAMS,
    inputs: &PORTS,
    outputs: &PORTS,
    block: Block {
        family: Family::Effect,
        input: Some(Notch::Sound),
        output: Some(Notch::Sound),
        controls: &[
            "depth", "rate", "shape", "mix", "source", "attack", "hold", "release",
        ],
        pages: &[
            Page {
                name: "Duck",
                params: &["depth", "rate", "shape", "mix", "source"],
            },
            Page {
                name: "Curve",
                params: &["attack", "hold", "release"],
            },
        ],
    },
};

/// The drawn curve's shape: where each stage ends, as fractions of one
/// period, and the release tension.
#[derive(Clone, Copy, Debug, PartialEq)]
pub struct Shape {
    /// Gain at the bottom of the duck, `1 - depth`.
    pub floor: f32,
    /// End of the fade down.
    pub attack: f32,
    /// End of the hold.
    pub hold: f32,
    /// End of the release (at most 1).
    pub release: f32,
    /// Release tension: `y = t (1 + k) / (1 + k t)`; `k > 0` snaps back
    /// early, `k < 0` swells late.
    pub k: f32,
}

impl Shape {
    /// The shape for params, with the fade down at least `min_attack` long.
    pub fn new(
        depth: f32,
        attack: f32,
        hold: f32,
        release: f32,
        shape: f32,
        min_attack: f32,
    ) -> Self {
        let attack = attack.max(min_attack).min(1.0);
        let hold = (attack + hold).min(1.0);
        Self {
            floor: 1.0 - depth,
            attack,
            hold,
            release: (hold + release).min(1.0),
            // 8^shape - 1: from a slow swell (-0.875) to a fast snap (7).
            k: math::exp(shape * core::f32::consts::LN_2 * 3.0) - 1.0,
        }
    }

    /// The shape heard at `params` and `bpm`: its floor is as low as the
    /// mix lets it go.
    pub fn heard(params: &[f32], bpm: f64) -> Self {
        let seconds = period(params) / PPQ * 60.0 / bpm;
        Self::new(
            params[DEPTH] * params[MIX],
            params[ATTACK],
            params[HOLD],
            params[RELEASE],
            params[SHAPE],
            MIN_ATTACK_S / seconds as f32,
        )
    }

    /// Gain at a phase in `[0, 1)` of the period.
    pub fn gain(&self, phase: f32) -> f32 {
        let duck = if phase < self.attack {
            // Smoothstep down: no corner at either end.
            let t = phase / self.attack;
            t * t * (3.0 - 2.0 * t)
        } else if phase < self.hold {
            1.0
        } else if phase < self.release {
            let t = (phase - self.hold) / (self.release - self.hold);
            1.0 - t * (1.0 + self.k) / (1.0 + self.k * t)
        } else {
            0.0
        };
        1.0 - (1.0 - self.floor) * duck
    }
}

/// The ducker.
#[derive(Debug)]
pub struct Ducker {
    sample_rate: f32,
    depth: Smoother,
    mix: Smoother,
    /// 1 while the transport plays, faded so Play and Stop never click.
    engaged: OnePole,
    /// Notes source: frames since the last note of the key track, until the
    /// curve has played out.
    since: Option<f64>,
    /// Gain at the end of the last block, for the display.
    gain: f32,
}

impl Default for Ducker {
    fn default() -> Self {
        Self::new()
    }
}

impl Ducker {
    /// A ducker at default params.
    pub fn new() -> Self {
        let mut d = Self {
            sample_rate: 48_000.0,
            depth: Smoother::new(PARAMS[DEPTH].smoothing, PARAMS[DEPTH].default, 48_000.0),
            mix: Smoother::new(PARAMS[MIX].smoothing, PARAMS[MIX].default, 48_000.0),
            engaged: OnePole::new(0.0),
            gain: 1.0,
            since: None,
        };
        d.engaged.set_time(ENGAGE_MS, 48_000.0);
        d.reset(&PARAMS.map(|p| p.default));
        d
    }
}

impl Module for Ducker {
    fn descriptor(&self) -> &'static ModuleDescriptor {
        &DESCRIPTOR
    }

    fn prepare(&mut self, ctx: &PrepareContext) {
        self.sample_rate = ctx.sample_rate;
        self.depth = Smoother::new(
            PARAMS[DEPTH].smoothing,
            PARAMS[DEPTH].default,
            ctx.sample_rate,
        );
        self.mix = Smoother::new(PARAMS[MIX].smoothing, PARAMS[MIX].default, ctx.sample_rate);
        self.engaged.set_time(ENGAGE_MS, ctx.sample_rate);
    }

    fn reset(&mut self, params: &[f32]) {
        self.depth.reset(params[DEPTH]);
        self.mix.reset(params[MIX]);
        self.engaged.reset(0.0);
        self.gain = 1.0;
        self.since = None;
    }

    fn display_gain(&self) -> f32 {
        self.gain
    }

    fn process(&mut self, ctx: &mut ProcessContext<'_, '_>) {
        let p = ctx.params;
        let t = ctx.transport;
        let period = period(p);
        let period_s = period / t.ticks_per_frame() / t.sample_rate;
        let period_frames = period_s * t.sample_rate;
        let notes = p[SOURCE] >= 0.5;
        if t.restarted || !notes {
            self.since = None;
        }
        let mut events = ctx.events.iter().peekable();
        let min_attack = MIN_ATTACK_S / period_s as f32;
        self.depth.set_target(p[DEPTH]);
        self.mix.set_target(p[MIX]);
        self.engaged.set_target(if t.playing { 1.0 } else { 0.0 });

        let inp = ctx.inputs;
        let [out_l, out_r] = ctx.outputs else {
            return;
        };
        for i in 0..ctx.frames {
            let x = [inp[0][i], inp[1][i]];
            let depth = self.depth.tick();
            let mix = self.mix.tick();
            let engaged = self.engaged.tick();
            // Notes: each note of the key track restarts the curve.
            while let Some(event) = events.next_if(|e| e.offset as usize <= i) {
                if notes
                    && matches!(event.kind, EventKind::NoteOn { velocity, .. } if velocity > 0.0)
                {
                    self.since = Some(0.0);
                }
            }
            let phase = if notes {
                match self.since {
                    Some(frames) if frames < period_frames => {
                        self.since = Some(frames + 1.0);
                        Some(frames / period_frames)
                    }
                    _ => {
                        self.since = None;
                        None
                    }
                }
            } else {
                let tick = t.tick_at(t.frame + i as u64);
                Some((tick - libm::floor(tick / period) * period) / period)
            };
            let gain = if engaged == 0.0 || depth == 0.0 || mix == 0.0 {
                1.0
            } else if let Some(phase) = phase {
                let shape = Shape::new(depth, p[ATTACK], p[HOLD], p[RELEASE], p[SHAPE], min_attack);
                1.0 - engaged * mix * (1.0 - shape.gain(phase as f32))
            } else {
                1.0
            };
            out_l[i] = x[0] * gain;
            out_r[i] = x[1] * gain;
            self.gain = gain;
        }
    }
}

#[cfg(test)]
mod tests {
    extern crate std;
    use std::vec;
    use std::vec::Vec;

    use super::*;
    use confu_sdk::Transport;

    const SR: f32 = 48_000.0;

    fn defaults() -> [f32; 8] {
        PARAMS.map(|p| p.default)
    }

    /// Renders `n` frames of a constant 0.5 in blocks of `block`.
    fn run(params: &[f32], playing: bool, n: usize, block: usize) -> Vec<f32> {
        run_with(params, playing, n, block, &[])
    }

    /// As [`run`], with key-track notes at these frames.
    fn run_with(params: &[f32], playing: bool, n: usize, block: usize, hits: &[usize]) -> Vec<f32> {
        let mut d = Ducker::new();
        d.prepare(&PrepareContext {
            sample_rate: SR,
            max_block: block,
        });
        d.reset(params);
        let input = vec![0.5f32; block];
        let mut out = Vec::new();
        let mut queue = confu_sdk::EventQueue::new();
        let mut frame = 0;
        while frame < n {
            let (mut l, mut r) = (vec![0.0; block], vec![0.0; block]);
            let transport = Transport {
                playing,
                tempo: 120.0,
                sample_rate: SR as f64,
                frame: frame as u64,
                ..Transport::default()
            };
            let events: Vec<confu_sdk::Event> = hits
                .iter()
                .filter(|&&h| h >= frame && h < frame + block)
                .map(|&h| {
                    confu_sdk::Event::new(
                        (h - frame) as u32,
                        EventKind::NoteOn {
                            id: confu_sdk::NoteId(0),
                            pitch: 0.0,
                            velocity: 1.0,
                        },
                    )
                })
                .collect();
            d.process(&mut ProcessContext {
                frames: block,
                params,
                events: &events,
                events_out: &mut queue,
                transport: &transport,
                connected_inputs: 0b11,
                inputs: &[&input, &input],
                outputs: &mut [&mut l, &mut r],
            });
            out.extend_from_slice(&l);
            frame += block;
        }
        out.truncate(n);
        out
    }

    #[test]
    fn stopped_or_flat_it_passes_bit_exact() {
        let out = run(&defaults(), false, 4_800, 128);
        assert!(out.iter().all(|&y| y == 0.5));
        let mut p = defaults();
        p[DEPTH] = 0.0;
        let out = run(&p, true, 48_000, 128);
        assert!(out.iter().all(|&y| y == 0.5));
    }

    #[test]
    fn each_beat_ducks_to_the_floor_and_returns_to_unity() {
        // 120 BPM, quarter notes: a period of 24000 frames.
        let mut p = defaults();
        p[DEPTH] = 0.75;
        p[RELEASE] = 0.5;
        let out = run(&p, true, 72_000, 128);
        // Second beat: the bottom of the duck after the fade, unity after
        // the release ends (attack 2% + hold 5% + release 50% = 57%).
        let beat = 24_000;
        let floor = out[beat + beat * 4 / 100];
        assert!((floor - 0.5 * 0.25).abs() < 1e-4, "{floor}");
        assert_eq!(out[beat + beat * 60 / 100], 0.5);
        assert!(out[beat + beat * 30 / 100] < 0.5);
    }

    #[test]
    fn the_render_is_the_same_at_any_block_size() {
        let a = run(&defaults(), true, 50_000, 128);
        let b = run(&defaults(), true, 50_000, 37);
        assert_eq!(a, b);
    }

    #[test]
    fn the_curve_knob_bends_the_release() {
        let shape = |s| Shape::new(1.0, 0.0, 0.0, 1.0, s, 0.0).gain(0.25);
        // A quarter of the way through: the snap is mostly back, the swell
        // has barely moved, the straight line is a quarter back.
        assert!(shape(1.0) > 0.6);
        assert!((shape(0.0) - 0.25).abs() < 1e-6);
        assert!(shape(-1.0) < 0.1);
    }

    #[test]
    fn the_fade_down_never_clicks() {
        let mut p = defaults();
        p[DEPTH] = 1.0;
        p[ATTACK] = 0.0;
        p[RATE] = 0.0; // 1/16
        let out = run(&p, true, 48_000, 64);
        let steepest = out
            .windows(2)
            .fold(0.0f32, |m, w| m.max((w[1] - w[0]).abs()));
        // A 1 ms smoothstep from 0.5 to 0: at most 1.5 * 0.5 / 48 per sample.
        assert!(steepest < 0.02, "{steepest}");
    }

    #[test]
    fn notes_restart_the_curve_and_it_rests_between_them() {
        let mut p = defaults();
        p[SOURCE] = 1.0;
        p[DEPTH] = 1.0;
        p[RATE] = 0.0; // 1/16 at 120 BPM: 6000 frames
        let hits = [10_000, 30_000];
        let out = run_with(&p, true, 40_000, 128, &hits);
        // Unity before the first note and after its curve.
        assert_eq!(out[9_000], 0.5);
        assert_eq!(out[20_000], 0.5);
        // Ducked right after each note.
        assert!(out[10_000 + 300] < 0.05, "{}", out[10_300]);
        assert!(out[30_000 + 300] < 0.05);
        // The same at another block size.
        assert_eq!(out, run_with(&p, true, 40_000, 53, &hits));
    }
}
