//! `confu.saturator`: BananaMontana, a three-voice saturator.
//!
//! Each Mode is a different physical way a signal saturates:
//!
//! - **Tape**: biased tape. Ideal AC bias records onto the anhysteretic
//!   (Langevin) curve, so that is the core, anti-aliased like the others; a
//!   sixth of normalized Jiles–Atherton hysteresis (Chowdhury, DAFx 2019,
//!   the narrow loop the tape bench chose) adds the loop's memory, as
//!   slightly under-biased tape. Then a gentle head bump at 90 Hz. Quiet
//!   material passes linear; loud material compresses.
//! - **Tube**: a biased `tanh` triode, `tanh(u + b) − tanh(b)`. Even
//!   harmonics come from the bias; the bias shifts up with the signal's
//!   envelope (grid conduction), so loud notes grow more asymmetric.
//! - **Transformer**: a low-shelf pre-emphasis into a soft clip, then its
//!   exact inverse: the core saturates the lows first and small signals
//!   pass flat.
//!
//! Everything nonlinear runs at 4× ([`Oversampler4x`]); the `tanh` curves
//! use first-order antiderivative anti-aliasing ([`Adaa`]). The dry blend is
//! taken inside the same oversampled closure, so dry and wet share the
//! half-band filters' latency and phase and Mix never combs.
//!
//! Drive is level-matched: [`MAKEUP_DB`] holds, per Mode, the gain that
//! keeps a −18 dBFS sine at its dry RMS across the Drive travel, so turning
//! Drive changes the colour, not the loudness. A test re-measures the
//! table so it cannot drift from the curves. Tone tilts around 1 kHz (±6 dB
//! at the ends); Output trims after the blend. A Mode change crossfades the
//! two voices over 10 ms.

use confu_dsp::{
    eq::{Band, Coefs, Shape},
    math,
    oversample::{self, Oversampler4x},
    rest,
    saturate::{Adaa, Antiderivative, DcBlocker, Tanh},
    smooth::Smoother,
};
use confu_sdk::{
    Block, Curve, Family, Module, ModuleDescriptor, ModuleKind, Notch, Page, ParamDescriptor,
    PortDescriptor, PortKind, PrepareContext, ProcessContext, Smoothing, Unit,
};

const MODE: usize = 0;
const DRIVE: usize = 1;
const TONE: usize = 2;
const MIX: usize = 3;
const OUTPUT: usize = 4;

/// Drive's range into the curve, in dB.
pub const DRIVE_DB: f32 = 30.0;
/// The Mode crossfade.
const FADE_MS: f32 = 10.0;

/// Tape: field per unit of driven input, the field clamp, the reversible
/// fraction, the mean-field coupling and the loop width (the bench's narrow
/// loop; see `docs/INSTRUMENTS.md`).
const TAPE_FIELD: f32 = 0.5;
const FIELD_LIMIT: f32 = 8.0;
const REVERSIBLE: f32 = 0.35;
const COUPLING: f32 = 0.06;
const LOOP_WIDTH: f32 = 0.35;
/// The largest field step per 4× sample integrated by RK2 (see
/// [`Magnetization::tick`]).
const RK2_STEP: f32 = 0.02;
/// The largest field step one RK4 stage takes; bigger moves are split.
const MAX_STEP: f32 = 0.25;
/// Bounds the split: a full-scale swing (2 × `FIELD_LIMIT`) at `MAX_STEP`.
const MAX_SUBSTEPS: usize = (2.0 * FIELD_LIMIT / MAX_STEP) as usize;
/// Tube: the resting bias, how far the envelope shifts it, the most it
/// shifts, and the envelope's attack and release.
const TUBE_BIAS: f32 = 0.25;
const TUBE_SAG: f32 = 0.12;
const TUBE_SAG_MAX: f32 = 3.0;
const TUBE_ATTACK_MS: f32 = 4.0;
const TUBE_RELEASE_MS: f32 = 90.0;
/// Transformer: the pre-emphasis corner and how much low end it adds
/// (`1 + k` below the corner, about +9.5 dB at `k = 2`).
const IRON_HZ: f32 = 150.0;
const IRON_BOOST: f32 = 2.0;

const PARAMS: [ParamDescriptor; 5] = [
    ParamDescriptor {
        id: "mode",
        name: "Mode",
        unit: Unit::None,
        min: 0.0,
        max: 2.0,
        default: 0.0,
        curve: Curve::Stepped(3),
        smoothing: Smoothing::None,
        labels: &["Tape", "Tube", "Iron"],
    },
    ParamDescriptor {
        id: "drive",
        name: "Drive",
        unit: Unit::Percent,
        min: 0.0,
        max: 1.0,
        default: 0.25,
        curve: Curve::Linear,
        smoothing: Smoothing::Exponential { ms: 30.0 },
        labels: &[],
    },
    ParamDescriptor {
        id: "tone",
        name: "Tone",
        unit: Unit::None,
        min: -1.0,
        max: 1.0,
        default: 0.0,
        curve: Curve::Linear,
        smoothing: Smoothing::Exponential { ms: 30.0 },
        labels: &[],
    },
    ParamDescriptor {
        id: "mix",
        name: "Mix",
        unit: Unit::Percent,
        min: 0.0,
        max: 1.0,
        default: 1.0,
        curve: Curve::Linear,
        smoothing: Smoothing::Exponential { ms: 20.0 },
        labels: &[],
    },
    ParamDescriptor {
        id: "output",
        name: "Output",
        unit: Unit::Db,
        min: -12.0,
        max: 12.0,
        default: 0.0,
        curve: Curve::Linear,
        smoothing: Smoothing::Exponential { ms: 20.0 },
        labels: &[],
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

/// Descriptor for `confu.saturator`.
pub static DESCRIPTOR: ModuleDescriptor = ModuleDescriptor {
    id: "confu.saturator",
    name: "BananaMontana",
    version: 1,
    kind: ModuleKind::Effect,
    params: &PARAMS,
    inputs: &PORTS,
    outputs: &PORTS,
    block: Block {
        family: Family::Effect,
        input: Some(Notch::Sound),
        output: Some(Notch::Sound),
        controls: &["mode", "drive", "tone", "mix", "output"],
        pages: &[Page {
            name: "Heat",
            params: &["mode", "drive", "tone", "mix", "output"],
        }],
    },
};

/// The three voices, in the order of the Mode param.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum Voice {
    /// Magnetic hysteresis.
    Tape,
    /// A biased triode.
    Tube,
    /// Low-weighted iron core.
    Iron,
}

impl Voice {
    fn of(mode: f32) -> Self {
        match mode.round() as i32 {
            1 => Self::Tube,
            2 => Self::Iron,
            _ => Self::Tape,
        }
    }
}

/// Make-up gain in dB at Drive 0, 1/16, … 1 for each voice (Tape, Tube,
/// Iron): a −18 dBFS 1 kHz sine leaves at its dry RMS. Measured by
/// `makeup_table_matches_the_curves`, which prints a fresh table on failure.
pub const MAKEUP_DB: [[f32; ROWS]; 3] = [
    // Tape
    [
        -0.022, -0.054, -0.095, -0.148, -0.213, -0.296, -0.399, -0.521, -0.658, -0.793, -0.900,
        -0.949, -0.908, -0.751, -0.454, 0.007, 0.651,
    ],
    // Tube
    [
        0.139, 0.188, 0.256, 0.352, 0.487, 0.677, 0.942, 1.308, 1.807, 2.472, 3.332, 4.402, 5.671,
        7.110, 8.665, 10.309, 12.020,
    ],
    // Iron
    [
        0.080, 0.123, 0.188, 0.287, 0.435, 0.654, 0.974, 1.427, 2.049, 2.868, 3.897, 5.126, 6.527,
        8.059, 9.686, 11.377, 13.111,
    ],
];
/// Rows in [`MAKEUP_DB`].
const ROWS: usize = 17;

/// Make-up gain for a voice at a Drive setting (linear in dB between rows).
pub fn makeup(voice: Voice, drive: f32) -> f32 {
    let row = &MAKEUP_DB[voice as usize];
    let at = drive.clamp(0.0, 1.0) * (ROWS - 1) as f32;
    let i = (at as usize).min(ROWS - 2);
    let t = at - i as f32;
    math::db_to_gain(row[i] + (row[i + 1] - row[i]) * t)
}

/// L(x) = coth(x) − 1/x and its derivative, from the continued fraction
/// through denominator 11: no cancellation or singularity near zero.
#[inline]
fn langevin(x: f32) -> (f32, f32) {
    let z = x * x;
    let n = 3465.0 + z * (189.0 + z);
    let d = 10395.0 + z * (1260.0 + 21.0 * z);
    let ratio = n / d;
    let derivative = ratio + 2.0 * z * ((189.0 + 2.0 * z) - ratio * (1260.0 + 42.0 * z)) / d;
    (x * ratio, derivative)
}

/// Normalized Jiles–Atherton magnetization (Chowdhury, DAFx 2019, Eq. 18):
/// saturation magnetization and the shape parameter are unity.
#[derive(Clone, Copy, Debug, Default, PartialEq)]
struct Magnetization {
    field: f32,
    value: f32,
}

impl Magnetization {
    #[inline]
    fn slope(field: f32, value: f32, direction: f32) -> f32 {
        let (target, reversible) = langevin(field + COUPLING * value);
        let gap = target - value;
        let irreversible = if gap * direction > 0.0 {
            let weight = 1.0 - REVERSIBLE;
            weight * gap / (weight * direction * LOOP_WIDTH - COUPLING * gap)
        } else {
            0.0
        };
        (irreversible + REVERSIBLE * reversible) / (1.0 - REVERSIBLE * COUPLING * reversible)
    }

    /// Integrates over the linear field segment since the last sample; the
    /// segment's direction holds for every stage. Small steps (quiet or low
    /// material, most of a mix) take midpoint RK2, whose error against RK4
    /// stays below −70 dB of the signal under [`RK2_STEP`]; larger steps take RK4. The two
    /// agree at the switch, so crossing it is seamless.
    #[inline]
    fn tick(&mut self, field: f32) -> f32 {
        let field = field.clamp(-FIELD_LIMIT, FIELD_LIMIT);
        let delta = field - self.field;
        if delta != 0.0 {
            let size = math::abs(delta);
            if size <= MAX_STEP {
                self.step(field, delta);
            } else {
                // Loud high material at full drive moves the field by up to
                // two units a sample; one RK4 stage over that is unstable on
                // the steep part of the loop. Equal substeps (at most
                // `MAX_SUBSTEPS`, since the field is clamped) keep it exact.
                let n = (size / MAX_STEP) as usize + 1;
                let n = n.min(MAX_SUBSTEPS);
                let part = delta / n as f32;
                let start = self.field;
                for i in 1..n {
                    self.step(start + part * i as f32, part);
                }
                self.step(field, field - self.field);
            }
        }
        self.value
    }

    /// One solver step to `field`, `delta` from the current field.
    #[inline]
    fn step(&mut self, field: f32, delta: f32) {
        let direction = delta.signum();
        let half = self.field + delta * 0.5;
        let m = self.value;
        let k1 = delta * Self::slope(self.field, m, direction);
        let k2 = delta * Self::slope(half, m + 0.5 * k1, direction);
        let next = if math::abs(delta) < RK2_STEP {
            m + k2
        } else {
            let k3 = delta * Self::slope(half, m + 0.5 * k2, direction);
            let k4 = delta * Self::slope(field, m + k3, direction);
            m + (k1 + 2.0 * (k2 + k3) + k4) / 6.0
        }
        .clamp(-1.0, 1.0);
        // A non-finite step (never seen, but cheap to rule out) restarts
        // from the anhysteretic curve rather than poisoning the state.
        self.value = if next.is_finite() {
            flush(next)
        } else {
            langevin(field).0
        };
        self.field = field;
    }
}

/// The Langevin function as an anti-aliased curve: L(x) = coth x − 1/x, the
/// anhysteretic magnetization (normalized, shape parameter one). Ideal AC
/// bias drives recorded tape onto this curve, so it is the biased core of
/// the tape voice. Its antiderivative is ln(sinh x / x).
#[derive(Clone, Copy, Debug, Default, PartialEq)]
struct Anhysteretic;

impl Antiderivative for Anhysteretic {
    fn f(x: f64) -> f64 {
        if x.abs() < 0.1 {
            // x/3 − x³/45 + 2x⁵/945: below 1e-12 off at the switch.
            let z = x * x;
            x * (1.0 / 3.0 - z * (1.0 / 45.0 - z * (2.0 / 945.0)))
        } else {
            1.0 / libm::tanh(x) - 1.0 / x
        }
    }
    fn big_f(x: f64) -> f64 {
        let a = x.abs();
        if a < 0.1 {
            // x²/6 − x⁴/180 + x⁶/2835.
            let z = a * a;
            z * (1.0 / 6.0 - z * (1.0 / 180.0 - z * (1.0 / 2835.0)))
        } else {
            // ln(sinh a / a) = a + ln(1 − e^{−2a}) − ln 2 − ln a.
            a + libm::log(-libm::expm1(-2.0 * a)) - core::f64::consts::LN_2 - libm::log(a)
        }
    }
}

/// The measured small-signal slope of the narrow loop (field to
/// magnetization, about 0.13): tape output is divided by it so the stage
/// sits near unity; [`MAKEUP_DB`] does the exact level match.
const TAPE_SLOPE: f32 = 0.13;
/// How far the tape falls short of ideal bias: the share of the raw
/// hysteresis loop blended over the anhysteretic core. Unbiased tape alone
/// expands quiet material (its initial slope is a third of its working
/// slope); this much loop keeps the memory and asymmetry of a real loop
/// while quiet signals stay within a dB of unity.
const UNDER_BIAS: f32 = 0.15;

#[inline]
fn flush(x: f32) -> f32 {
    if math::abs(x) < 1.0e-20 { 0.0 } else { x }
}

/// One channel: its oversampler and every voice's state at the 4× rate.
#[derive(Clone, Copy, Debug, Default, PartialEq)]
struct Channel {
    oversampler: Oversampler4x,
    state: State,
}

/// What a frame needs besides its channel.
struct Frame {
    voice: Voice,
    leaving: Voice,
    fade: f32,
    up: f32,
    down: f32,
    gain: f32,
    mix: f32,
    output: f32,
}

impl Frame {
    #[inline]
    fn new(
        (voice, leaving): (Voice, Voice),
        drive: f32,
        mix: f32,
        output_db: f32,
        fade: f32,
    ) -> Self {
        Self {
            voice,
            leaving,
            fade,
            up: makeup(voice, drive),
            down: makeup(leaving, drive),
            gain: math::db_to_gain(DRIVE_DB * drive),
            mix,
            output: math::db_to_gain(output_db),
        }
    }
}

impl Channel {
    /// One base-rate frame of one side.
    #[inline]
    fn frame(&mut self, x: f32, k: &Frame, fixed: &Fixed, tilt: &Coefs) -> f32 {
        let Self { oversampler, state } = self;
        oversampler.process(x, |v| {
            let mut wet = k.up * state.voice(k.voice, v, k.gain, fixed);
            if k.fade > 0.0 {
                let old = k.down * state.voice(k.leaving, v, k.gain, fixed);
                wet += k.fade * (old - wet);
            }
            let wet = state.dc.tick(state.tilt.tick(wet, tilt));
            v + k.mix * (wet - v)
        }) * k.output
    }
}

#[derive(Clone, Copy, Debug, Default, PartialEq)]
struct State {
    tape: Magnetization,
    biased: Adaa<Anhysteretic>,
    bump: Band,
    tube: Adaa<Tanh>,
    envelope: f32,
    iron: Adaa<Tanh>,
    /// The emphasis one-pole's integrator, shared by the pre- and
    /// de-emphasis so the pair is an exact inverse.
    iron_pre: f32,
    iron_de: f32,
    tilt: Band,
    dc: DcBlocker,
}

/// Coefficients fixed per sample rate, at 4×.
#[derive(Clone, Copy, Debug)]
struct Fixed {
    bump: Coefs,
    /// One-pole TPT gain `g / (1 + g)` of the emphasis corner.
    iron_k: f32,
    attack: f32,
    release: f32,
}

impl Channel {
    fn reset(&mut self) {
        let dc = self.state.dc;
        *self = Self::default();
        self.state.dc = dc;
        self.state.dc.reset();
        self.state.tube.reset_at(TUBE_BIAS);
    }
}

impl State {
    /// One 4×-rate sample of a voice: driven by `gain`, back to unity small
    /// signal, before make-up.
    #[inline]
    fn voice(&mut self, voice: Voice, v: f32, gain: f32, f: &Fixed) -> f32 {
        let u = gain * v;
        match voice {
            Voice::Tape => {
                let field = u * TAPE_FIELD;
                let hysteretic = self.tape.tick(field) / (TAPE_FIELD * TAPE_SLOPE);
                let biased = 3.0 * self.biased.tick(field) / TAPE_FIELD;
                let m = biased + UNDER_BIAS * (hysteretic - biased);
                self.bump.tick(m, &f.bump) / gain
            }
            Voice::Tube => {
                let level = math::abs(u);
                let rate = if level > self.envelope {
                    f.attack
                } else {
                    f.release
                };
                self.envelope = flush(self.envelope + rate * (level - self.envelope));
                let bias = TUBE_BIAS + TUBE_SAG * self.envelope.min(TUBE_SAG_MAX);
                let slope = 1.0 - math::tanh(TUBE_BIAS) * math::tanh(TUBE_BIAS);
                (self.tube.tick(u + bias) - Tanh::f(bias as f64) as f32) / (slope * gain)
            }
            Voice::Iron => {
                // Pre-emphasis x + k·LP(x), then the clip, then its inverse.
                let lp = self.iron_pre + f.iron_k * (u - self.iron_pre);
                self.iron_pre = flush(2.0 * lp - self.iron_pre);
                let clipped = self.iron.tick(u + IRON_BOOST * lp);
                // Solve z + k·LP(z) = y for z with the second integrator.
                let s = self.iron_de;
                let z =
                    (clipped - IRON_BOOST * s * (1.0 - f.iron_k)) / (1.0 + IRON_BOOST * f.iron_k);
                let lp_z = s + f.iron_k * (z - s);
                self.iron_de = flush(2.0 * lp_z - s);
                z / gain
            }
        }
    }

    /// Leaves a voice's memory at rest before it fades in.
    fn wake(&mut self, voice: Voice) {
        match voice {
            Voice::Tape => {
                self.tape = Magnetization::default();
                self.biased.reset();
                self.bump.reset();
            }
            Voice::Tube => {
                self.tube.reset_at(TUBE_BIAS);
                self.envelope = 0.0;
            }
            Voice::Iron => {
                self.iron.reset();
                self.iron_pre = 0.0;
                self.iron_de = 0.0;
            }
        }
    }
}

/// The saturator.
#[derive(Debug)]
pub struct Saturator {
    sample_rate: f32,
    channels: [Channel; 2],
    fixed: Fixed,
    tilt: Coefs,
    voice: Voice,
    /// The voice fading out and the fade left, in base-rate frames.
    leaving: Voice,
    fade_left: u32,
    fade_len: u32,
    drive: Smoother,
    tone: Smoother,
    mix: Smoother,
    output: Smoother,
    /// The Tone the tilt was last set to.
    tilted: f32,
}

impl Default for Saturator {
    fn default() -> Self {
        Self::new()
    }
}

fn tilt_coefs(tone: f32, fast: f32) -> Coefs {
    Coefs::new(Shape::HighShelf, 1_000.0, 0.5, 12.0 * tone, fast)
}

impl Saturator {
    /// A saturator at default params.
    pub fn new() -> Self {
        let mut s = Self {
            sample_rate: 48_000.0,
            channels: [Channel::default(); 2],
            fixed: Fixed {
                bump: Coefs::FLAT,
                iron_k: 0.0,
                attack: 0.0,
                release: 0.0,
            },
            tilt: Coefs::FLAT,
            voice: Voice::Tape,
            leaving: Voice::Tape,
            fade_left: 0,
            fade_len: 1,
            drive: Smoother::new(PARAMS[DRIVE].smoothing, PARAMS[DRIVE].default, 48_000.0),
            tone: Smoother::new(PARAMS[TONE].smoothing, PARAMS[TONE].default, 48_000.0),
            mix: Smoother::new(PARAMS[MIX].smoothing, PARAMS[MIX].default, 48_000.0),
            output: Smoother::new(PARAMS[OUTPUT].smoothing, PARAMS[OUTPUT].default, 48_000.0),
            tilted: PARAMS[TONE].default,
        };
        s.prepare(&PrepareContext {
            sample_rate: 48_000.0,
            max_block: 128,
        });
        s.reset(&PARAMS.map(|p| p.default));
        s
    }
}

impl Module for Saturator {
    fn descriptor(&self) -> &'static ModuleDescriptor {
        &DESCRIPTOR
    }

    fn latency_frames(&self) -> usize {
        oversample::LATENCY_4X
    }

    fn prepare(&mut self, ctx: &PrepareContext) {
        let sr = ctx.sample_rate;
        let fast = sr * 4.0;
        self.sample_rate = sr;
        self.drive = Smoother::new(PARAMS[DRIVE].smoothing, PARAMS[DRIVE].default, sr);
        self.tone = Smoother::new(PARAMS[TONE].smoothing, PARAMS[TONE].default, sr);
        self.mix = Smoother::new(PARAMS[MIX].smoothing, PARAMS[MIX].default, sr);
        self.output = Smoother::new(PARAMS[OUTPUT].smoothing, PARAMS[OUTPUT].default, sr);
        let w = core::f32::consts::PI * IRON_HZ / fast;
        let g = math::sin(w) / math::cos(w);
        self.fixed = Fixed {
            bump: Coefs::new(Shape::Bell, 90.0, 0.9, 2.0, fast),
            iron_k: g / (1.0 + g),
            attack: 1.0 - math::exp(-1.0 / (TUBE_ATTACK_MS * 1.0e-3 * fast)),
            release: 1.0 - math::exp(-1.0 / (TUBE_RELEASE_MS * 1.0e-3 * fast)),
        };
        self.fade_len = ((FADE_MS * 1.0e-3 * sr) as u32).max(1);
        for c in &mut self.channels {
            c.state.dc.set(10.0, fast);
        }
    }

    fn reset(&mut self, params: &[f32]) {
        for c in &mut self.channels {
            c.reset();
        }
        self.voice = Voice::of(params[MODE]);
        self.leaving = self.voice;
        self.fade_left = 0;
        self.drive.reset(params[DRIVE]);
        self.tone.reset(params[TONE]);
        self.mix.reset(params[MIX]);
        self.output.reset(params[OUTPUT]);
        self.tilt = tilt_coefs(params[TONE], self.sample_rate * 4.0);
        self.tilted = params[TONE];
    }

    fn at_rest(&self) -> bool {
        let settled = [&self.drive, &self.tone, &self.mix, &self.output]
            .iter()
            .all(|s| s.settled())
            && self.tilted.to_bits() == self.tone.value().to_bits()
            && self.fade_left == 0;
        // Tape holds its magnetization at zero field: rest is where a silent
        // frame changes nothing, not all zeros.
        let k = Frame::new(
            (self.voice, self.leaving),
            self.drive.value(),
            self.mix.value(),
            self.output.value(),
            0.0,
        );
        settled
            && self
                .channels
                .iter()
                .all(|c| rest::holds(c, |c| c.frame(0.0, &k, &self.fixed, &self.tilt)))
    }

    fn process(&mut self, ctx: &mut ProcessContext<'_, '_>) {
        let p = ctx.params;
        let next = Voice::of(p[MODE]);
        if next != self.voice {
            for c in &mut self.channels {
                c.state.wake(next);
            }
            self.leaving = self.voice;
            self.voice = next;
            self.fade_left = self.fade_len;
        }
        self.drive.set_target(p[DRIVE]);
        self.tone.set_target(p[TONE]);
        self.mix.set_target(p[MIX]);
        self.output.set_target(p[OUTPUT]);
        let inp = ctx.inputs;
        let [out_l, out_r] = ctx.outputs else {
            return;
        };
        let fast = self.sample_rate * 4.0;
        for i in 0..ctx.frames {
            let (drive, tone) = (self.drive.tick(), self.tone.tick());
            // The tilt follows its knob every 16 frames of the engine grid.
            if (ctx.transport.frame + i as u64).is_multiple_of(16) {
                self.tilt = tilt_coefs(tone, fast);
                self.tilted = tone;
            }
            let mix = self.mix.tick();
            let output = self.output.tick();
            let fade = if self.fade_left > 0 {
                self.fade_left -= 1;
                self.fade_left as f32 / self.fade_len as f32
            } else {
                0.0
            };
            let k = Frame::new((self.voice, self.leaving), drive, mix, output, fade);
            let (fixed, tilt) = (&self.fixed, &self.tilt);
            let [l, r] = &mut self.channels;
            out_l[i] = l.frame(inp[0][i], &k, fixed, tilt);
            out_r[i] = r.frame(inp[1][i], &k, fixed, tilt);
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

    fn run_with(s: &mut Saturator, params: &[f32], input: &[f32]) -> Vec<f32> {
        let (mut l, mut r) = (vec![0.0; input.len()], vec![0.0; input.len()]);
        let mut queue = confu_sdk::EventQueue::new();
        let transport = confu_sdk::Transport::default();
        s.process(&mut ProcessContext {
            frames: input.len(),
            params,
            events: &[],
            events_out: &mut queue,
            transport: &transport,
            connected_inputs: 0b11,
            inputs: &[input, input],
            outputs: &mut [&mut l, &mut r],
        });
        l
    }

    fn run(params: &[f32], input: &[f32]) -> Vec<f32> {
        let mut s = Saturator::new();
        s.prepare(&PrepareContext {
            sample_rate: SR,
            max_block: input.len(),
        });
        s.reset(params);
        run_with(&mut s, params, input)
    }

    fn sine(f: f32, amplitude: f32, n: usize) -> Vec<f32> {
        (0..n)
            .map(|i| amplitude * math::sin(core::f32::consts::TAU * f * i as f32 / SR))
            .collect()
    }

    fn rms(v: &[f32]) -> f32 {
        (v.iter().map(|x| x * x).sum::<f32>() / v.len() as f32).sqrt()
    }

    fn db(x: f32) -> f32 {
        20.0 * math::log10(x)
    }

    /// Dry RMS of a −18 dBFS sine.
    fn probe() -> Vec<f32> {
        sine(
            1_000.0,
            math::db_to_gain(-18.0) * core::f32::consts::SQRT_2,
            24_000,
        )
    }

    /// RMS gain in dB of a voice at a Drive with no make-up.
    fn raw_gain(voice: f32, drive: f32) -> f32 {
        let input = probe();
        let out = run(&[voice, drive, 0.0, 1.0, 0.0], &input);
        db(rms(&out[12_000..]) / rms(&input[12_000..])) - db(makeup(Voice::of(voice), drive))
    }

    #[test]
    fn adaptive_steps_track_rk4() {
        // A reference RK4 in sixteen substeps per sample; the adaptive
        // solver stays within −70 dB of it on quiet and loud, low and high
        // material.
        fn reference(m: &mut Magnetization, field: f32) -> f32 {
            let field = field.clamp(-FIELD_LIMIT, FIELD_LIMIT);
            let start = m.field;
            let part = (field - start) / 16.0;
            if part != 0.0 {
                for i in 1..=16 {
                    let to = if i == 16 {
                        field
                    } else {
                        start + part * i as f32
                    };
                    let delta = to - m.field;
                    let d = delta.signum();
                    let half = m.field + delta * 0.5;
                    let v = m.value;
                    let k1 = delta * Magnetization::slope(m.field, v, d);
                    let k2 = delta * Magnetization::slope(half, v + 0.5 * k1, d);
                    let k3 = delta * Magnetization::slope(half, v + 0.5 * k2, d);
                    let k4 = delta * Magnetization::slope(to, v + k3, d);
                    m.value = (v + (k1 + 2.0 * (k2 + k3) + k4) / 6.0).clamp(-1.0, 1.0);
                    m.field = to;
                }
            }
            m.value
        }
        for (amp, drive) in [(0.05f32, 0.25f32), (0.2, 0.5), (0.5, 0.8), (0.9, 1.0)] {
            for f in [100.0f32, 1_000.0, 8_000.0] {
                let gain = math::db_to_gain(DRIVE_DB * drive) * TAPE_FIELD;
                let (mut a, mut b) = (Magnetization::default(), Magnetization::default());
                let (mut e, mut p) = (0.0f64, 0.0f64);
                for i in 0..96_000 {
                    let x = amp * math::sin(core::f32::consts::TAU * f * i as f32 / (4.0 * SR));
                    let ya = reference(&mut a, gain * x);
                    let yb = b.tick(gain * x);
                    if i > 48_000 {
                        e += ((ya - yb) as f64).powi(2);
                        p += (ya as f64).powi(2);
                    }
                }
                let err = 10.0 * libm::log10(e / p + 1e-30);
                assert!(err < -70.0, "{amp} at drive {drive}, {f} Hz: {err:.1} dB");
            }
        }
    }

    #[test]
    fn makeup_table_matches_the_curves() {
        let mut fresh = [[0.0f32; ROWS]; 3];
        let mut worst = 0.0f32;
        for (v, row) in fresh.iter_mut().enumerate() {
            for (k, cell) in row.iter_mut().enumerate() {
                *cell = -raw_gain(v as f32, k as f32 / (ROWS - 1) as f32);
                worst = worst.max((*cell - MAKEUP_DB[v][k]).abs());
            }
        }
        assert!(
            worst < 0.05,
            "MAKEUP_DB is stale by {worst:.2} dB; fresh table:\n{fresh:?}"
        );
    }

    #[test]
    fn biased_tape_stays_linear_when_quiet_and_compresses_when_loud() {
        // Unbiased hysteresis alone expanded: 7 dB more gain at −6 dBFS than
        // at −60 at half drive.
        let gain = |level: f32, drive: f32| {
            let input = sine(1_000.0, math::db_to_gain(level), 24_000);
            let out = run(&[0.0, drive, 0.0, 1.0, 0.0], &input);
            db(rms(&out[12_000..]) / rms(&input[12_000..]))
        };
        for drive in [0.25, 0.5, 1.0] {
            let quiet = gain(-60.0, drive);
            let nominal = gain(-18.0, drive);
            let loud = gain(-6.0, drive);
            assert!(
                (nominal - quiet).abs() < 1.0,
                "drive {drive}: {quiet:.2} → {nominal:.2}"
            );
            assert!(loud < quiet + 1.0, "drive {drive}: {quiet:.2} → {loud:.2}");
        }
        assert!(gain(-6.0, 1.0) < gain(-60.0, 1.0) - 4.0);
    }

    #[test]
    fn drive_changes_colour_not_loudness() {
        // Between the table's rows too: ±0.5 dB across the whole travel.
        let input = probe();
        for voice in 0..3 {
            for step in 0..=32 {
                let out = run(&[voice as f32, step as f32 / 32.0, 0.0, 1.0, 0.0], &input);
                let gain = db(rms(&out[12_000..]) / rms(&input[12_000..]));
                assert!(
                    gain.abs() < 0.5,
                    "voice {voice} drive {step}/32: {gain:.2} dB"
                );
            }
        }
    }

    #[test]
    fn each_voice_has_its_own_harmonics() {
        // Odd-only for symmetric curves; the tube's bias adds the 2nd.
        let input = sine(500.0, 0.5, 48_000);
        let harmonic = |out: &[f32], n: f32| {
            let (mut re, mut im) = (0.0f64, 0.0f64);
            for (i, &y) in out[24_000..].iter().enumerate() {
                let phase =
                    core::f64::consts::TAU * 500.0 * n as f64 * (i + 24_000) as f64 / SR as f64;
                re += y as f64 * libm::cos(phase);
                im += y as f64 * libm::sin(phase);
            }
            libm::sqrt(re * re + im * im) as f32
        };
        let tube = run(&[1.0, 0.8, 0.0, 1.0, 0.0], &input);
        let tape = run(&[0.0, 0.8, 0.0, 1.0, 0.0], &input);
        let second = |out: &[f32]| db(harmonic(out, 2.0) / harmonic(out, 1.0));
        let third = |out: &[f32]| db(harmonic(out, 3.0) / harmonic(out, 1.0));
        assert!(second(&tube) > -40.0, "tube 2nd: {:.1} dB", second(&tube));
        assert!(second(&tape) < -60.0, "tape 2nd: {:.1} dB", second(&tape));
        assert!(third(&tape) > -40.0, "tape 3rd: {:.1} dB", third(&tape));
    }

    #[test]
    fn iron_saturates_the_lows_first() {
        // Same level at 60 Hz and 2 kHz: the lows lose more to the clip.
        let compression = |f: f32| {
            let input = sine(f, 0.05, 48_000);
            let out = run(&[2.0, 0.5, 0.0, 1.0, 0.0], &input);
            let third = {
                let (mut re, mut im) = (0.0f64, 0.0f64);
                for (i, &y) in out[24_000..].iter().enumerate() {
                    let phase =
                        core::f64::consts::TAU * 3.0 * f as f64 * (i + 24_000) as f64 / SR as f64;
                    re += y as f64 * libm::cos(phase);
                    im += y as f64 * libm::sin(phase);
                }
                libm::sqrt(re * re + im * im) as f32 / 24_000.0
            };
            db(third / rms(&out[24_000..]))
        };
        let (low, high) = (compression(60.0), compression(2_000.0));
        assert!(low > high + 6.0, "60 Hz {low:.1} dB, 2 kHz {high:.1} dB");
    }

    #[test]
    fn mix_blends_without_combing() {
        // Dry and wet share the oversampler, so a half blend of a quiet
        // signal (both paths near unity) loses nothing at any frequency.
        for f in [100.0, 1_000.0, 8_000.0, 15_000.0] {
            let input = sine(f, 0.001, 24_000);
            let half = run(&[1.0, 0.0, 0.0, 0.5, 0.0], &input);
            let full = run(&[1.0, 0.0, 0.0, 1.0, 0.0], &input);
            let drop = db(rms(&half[12_000..]) / rms(&full[12_000..]));
            assert!(drop.abs() < 0.3, "{f} Hz: {drop:.2} dB");
        }
    }

    #[test]
    fn tone_tilts_around_one_kilohertz() {
        let gain = |tone: f32, f: f32| {
            let input = sine(f, 0.001, 24_000);
            let out = run(&[1.0, 0.0, tone, 1.0, 0.0], &input);
            db(rms(&out[12_000..]) / rms(&input[12_000..]))
        };
        assert!(gain(1.0, 10_000.0) - gain(1.0, 100.0) > 8.0);
        assert!(gain(-1.0, 100.0) - gain(-1.0, 10_000.0) > 8.0);
    }

    #[test]
    fn mode_changes_fade_without_a_click() {
        let mut s = Saturator::new();
        let input = sine(220.0, 0.5, 4_800);
        let mut a = [0.0, 0.6, 0.0, 1.0, 0.0];
        let before = run_with(&mut s, &a, &input);
        a[MODE] = 1.0;
        let after = run_with(&mut s, &a, &input);
        let mut step = 0.0f32;
        let mut prev = *before.last().unwrap();
        for &y in &after {
            step = step.max((y - prev).abs());
            prev = y;
        }
        // A 220 Hz sine at this level moves at most ~0.03 per sample.
        assert!(step < 0.06, "largest step {step}");
    }

    #[test]
    fn silence_stays_silent_and_output_is_bounded() {
        for voice in 0..3 {
            let p = [voice as f32, 0.5, 0.0, 1.0, 0.0];
            assert!(run(&p, &vec![0.0; 4_800]).iter().all(|&y| y == 0.0));
            let loud = run(
                &[voice as f32, 1.0, 1.0, 1.0, 12.0],
                &sine(60.0, 1.0, 48_000),
            );
            assert!(
                loud.iter().all(|y| y.is_finite() && y.abs() < 8.0),
                "voice {voice}"
            );
        }
    }
}
