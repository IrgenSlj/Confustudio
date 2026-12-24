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
//! Source Key plays the same curve, over the Rate's length, from each hit of
//! the key ([`crate::key`]): each note of a track, or each time its sound,
//! through the key's high-pass, rises to the key level. The sound has to
//! fall well under that level before it counts as a new hit. A hit in the
//! middle of a curve starts the next from where that one stands.

use crate::key;
use confu_dsp::{
    filter::{Svf, SvfMode},
    math,
    smooth::{OnePole, Smoother},
};
use confu_sdk::{
    Block, Curve, EventKind, Family, Module, ModuleDescriptor, ModuleKind, Notch, PPQ, Page,
    ParamDescriptor, PrepareContext, ProcessContext, Smoothing, Transport, Unit,
};

const DEPTH: usize = 0;
const RATE: usize = 1;
const ATTACK: usize = 2;
const HOLD: usize = 3;
const RELEASE: usize = 4;
const SHAPE: usize = 5;
const MIX: usize = 6;
const SOURCE: usize = 7;
const KEY_HPF: usize = 8;
const KEY_LEVEL: usize = 9;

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
/// How fast the key's level falls after a peak, and how far under the key
/// level it has to be, as a gain, before the next hit counts.
const KEY_FALL_MS: f32 = 30.0;
const KEY_REARM: f32 = 0.5;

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

const PARAMS: [ParamDescriptor; 10] = [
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
        &["Beat", "Key"],
    ),
    param(
        "key_hpf",
        "Key HPF",
        Unit::Hz,
        (20.0, 1_000.0, 20.0),
        Curve::Exponential,
        Smoothing::None,
        &[],
    ),
    param(
        "key_level",
        "Key Level",
        Unit::Db,
        (-60.0, 0.0, -24.0),
        Curve::Linear,
        Smoothing::None,
        &[],
    ),
];

/// Descriptor for `confu.ducker`.
pub static DESCRIPTOR: ModuleDescriptor = ModuleDescriptor {
    id: "confu.ducker",
    name: "RonaldDuck",
    version: 3,
    kind: ModuleKind::Effect,
    params: &PARAMS,
    inputs: &key::INPUTS,
    outputs: &key::OUTPUTS,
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
            Page {
                name: "Key",
                params: &["key_hpf", "key_level"],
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

/// The key's filter is off at its knob's lowest corner.
const OPEN_HZ: f32 = 20.5;

/// Finds the hits in a key's sound.
#[derive(Debug, Default)]
struct Hits {
    filters: [Svf; 2],
    hz: f32,
    /// The level's peaks, falling, and its factor a frame.
    level: f32,
    fall: f32,
    /// A hit is under way until the level has fallen.
    under_way: bool,
}

impl Hits {
    fn prepare(&mut self, sample_rate: f32) {
        self.fall = math::exp(-1.0 / (KEY_FALL_MS * 1e-3 * sample_rate));
        self.hz = 0.0;
    }

    fn reset(&mut self) {
        for f in &mut self.filters {
            f.reset();
        }
        self.level = 0.0;
        self.under_way = false;
    }

    /// At rest: a silent key starts no hit and leaves it at rest.
    fn is_silent(&self) -> bool {
        !self.under_way
            && self.level == 0.0
            && (self.hz <= OPEN_HZ || self.filters.iter().all(Svf::is_silent))
    }

    fn tune(&mut self, hz: f32, sample_rate: f32) {
        if hz != self.hz {
            self.hz = hz;
            for f in &mut self.filters {
                f.set(hz, core::f32::consts::FRAC_1_SQRT_2, sample_rate);
            }
        }
    }

    /// Whether a hit starts at this frame of the key, by the level `at`.
    fn tick(&mut self, frame: [f32; 2], at: f32) -> bool {
        // The knob's lowest corner is off: the hit is the sound's own.
        let filtered = self.hz > OPEN_HZ;
        let mut now = 0.0f32;
        for (x, f) in frame.into_iter().zip(&mut self.filters) {
            let x = if filtered {
                f.tick(x, SvfMode::Highpass)
            } else {
                x
            };
            now = now.max(math::abs(x));
        }
        self.level = now.max(self.level * self.fall);
        if self.level < 1e-9 {
            self.level = 0.0;
        }
        if self.under_way {
            self.under_way = self.level >= at * KEY_REARM;
            return false;
        }
        self.under_way = now >= at;
        self.under_way
    }
}

/// How far into its period the clock's own curve is at `frame`, `0..1`.
fn clock_phase(t: &Transport, frame: u64, period: f64) -> f64 {
    let tick = t.tick_at(frame);
    (tick - libm::floor(tick / period) * period) / period
}

/// The ducker.
#[derive(Debug)]
pub struct Ducker {
    sample_rate: f32,
    depth: Smoother,
    mix: Smoother,
    /// 1 while the transport plays, faded so Play and Stop never click.
    engaged: OnePole,
    /// Key source: frames since the key's last hit, until the curve has
    /// played out.
    since: Option<f64>,
    /// Where the curve before stood at that hit, until this one is lower.
    from: f32,
    /// The curve's own gain, before the mix and the fade.
    curve: f32,
    hits: Hits,
    /// The params and whether a key's sound was cabled, as the last block had
    /// them.
    params: [f32; PARAMS.len()],
    listens: bool,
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
            from: 1.0,
            curve: 1.0,
            hits: Hits::default(),
            params: PARAMS.map(|p| p.default),
            listens: false,
        };
        d.hits.prepare(48_000.0);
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
        self.hits.prepare(ctx.sample_rate);
    }

    fn reset(&mut self, params: &[f32]) {
        self.depth.reset(params[DEPTH]);
        self.mix.reset(params[MIX]);
        self.engaged.reset(0.0);
        self.gain = 1.0;
        self.since = None;
        self.from = 1.0;
        self.curve = 1.0;
        self.hits.reset();
    }

    fn display_gain(&self) -> f32 {
        self.gain
    }

    fn process(&mut self, ctx: &mut ProcessContext<'_, '_>) {
        let p = ctx.params;
        let t = ctx.transport;
        self.params.copy_from_slice(p);
        let period = period(p);
        let period_s = period / t.ticks_per_frame() / t.sample_rate;
        let period_frames = period_s * t.sample_rate;
        let keyed = p[SOURCE] >= 0.5;
        if t.restarted || !keyed {
            self.since = None;
        }
        let key = key::sound(ctx).filter(|_| keyed);
        self.listens = key.is_some();
        self.hits.tune(p[KEY_HPF], self.sample_rate);
        let key_level = math::db_to_gain(p[KEY_LEVEL]);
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
            // Each hit of the key restarts the curve.
            let mut hit = key.is_some_and(|[l, r]| self.hits.tick([l[i], r[i]], key_level));
            while let Some(event) = events.next_if(|e| e.offset as usize <= i) {
                hit |= key.is_none()
                    && keyed
                    && matches!(event.kind, EventKind::NoteOn { velocity, .. } if velocity > 0.0);
            }
            if hit {
                self.from = if self.since.is_some() {
                    self.curve
                } else {
                    1.0
                };
                self.since = Some(0.0);
            }
            let phase = if keyed {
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
                Some(clock_phase(t, t.frame + i as u64, period))
            };
            let gain = if engaged == 0.0 || depth == 0.0 || mix == 0.0 {
                self.curve = 1.0;
                1.0
            } else if let Some(phase) = phase {
                let shape = Shape::new(depth, p[ATTACK], p[HOLD], p[RELEASE], p[SHAPE], min_attack);
                self.curve = shape.gain(phase as f32);
                if keyed && self.from < 1.0 {
                    if self.curve <= self.from {
                        self.from = 1.0;
                    } else {
                        self.curve = self.from;
                    }
                }
                1.0 - engaged * mix * (1.0 - self.curve)
            } else {
                1.0
            };
            out_l[i] = x[0] * gain;
            out_r[i] = x[1] * gain;
            self.gain = gain;
        }
    }

    /// No key's hit plays out and no knob moves. The clock's own curve runs
    /// on, unheard.
    fn at_rest(&self) -> bool {
        self.since.is_none()
            && (!self.listens || self.hits.is_silent())
            && self.depth.settled()
            && self.mix.settled()
            && self.engaged.settled()
    }

    fn skip(&mut self, transport: &Transport, frames: usize) {
        // The curve and the gain stand where the last frame has them.
        let last = transport.frame + frames.saturating_sub(1) as u64;
        let (depth, mix, engaged) = (self.depth.value(), self.mix.value(), self.engaged.value());
        (self.curve, self.gain) = if engaged == 0.0 || depth == 0.0 || mix == 0.0 {
            (1.0, 1.0)
        } else if self.params[SOURCE] >= 0.5 {
            (self.curve, 1.0)
        } else {
            let p = &self.params;
            let period = period(p);
            let period_s = period / transport.ticks_per_frame() / transport.sample_rate;
            let min_attack = MIN_ATTACK_S / period_s as f32;
            let shape = Shape::new(depth, p[ATTACK], p[HOLD], p[RELEASE], p[SHAPE], min_attack);
            let curve = shape.gain(clock_phase(transport, last, period) as f32);
            (curve, 1.0 - engaged * mix * (1.0 - curve))
        };
    }
}

#[cfg(test)]
mod tests;
