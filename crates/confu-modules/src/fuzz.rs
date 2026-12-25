//! `confu.fuzz`: Psychotonic, a two-transistor feedback fuzz.
//!
//! The circuit behind it is the classic two-transistor fuzz: two direct-
//! coupled gain stages with a feedback resistor between them, a low-
//! impedance input through a coupling capacitor, and no clipping diodes. The
//! transistors clip by themselves, and what makes a fuzz a fuzz follows from
//! that:
//!
//! - **Asymmetric clipping.** One side of the wave clips where the output
//!   transistor saturates (a hard knee), the other where it cuts off (a soft
//!   toe). [`Transistor`] is that curve: flat beyond ±1, a quadratic knee of
//!   half-width [`SATURATION_KNEE`] at the top and [`CUTOFF_TOE`] at the
//!   bottom. It is piecewise polynomial, so its first and second
//!   antiderivatives are exact and cheap.
//! - **Bias.** The operating point sits mid-curve at Bias 1 (fat, the most
//!   sustain). Turning Bias down starves the transistor: the resting point
//!   moves into the cutoff toe, quiet signals fall into a dead zone and only
//!   the peaks get through — the gated, spitting fuzz.
//! - **Bias shift.** The input capacitor charges through the conducting
//!   base on every peak and discharges slowly through the bias network, so a
//!   loud note pushes the stage toward cutoff and holds it there. The
//!   pulse width narrows as a note builds, and as it decays below the held
//!   charge it breaks up and sputters before it stops. [`State::shift`]
//!   follows the positive peaks (1 ms charge, 150 ms discharge); Bias sets
//!   how far that charge moves the operating point.
//! - **Octave.** A full-wave rectifier (a centre-tapped transformer and two
//!   diodes in the octave fuzzes) folds the input up an octave before the
//!   gain stage; Octave blends it in, level-matched to the fundamental.
//!
//! The gain stage is 12 to 54 dB, linear in dB across the Fuzz travel. Then
//! a two-pole Tone low-pass (1 to 14 kHz; the fizz an amp's speaker would
//! remove), the output coupling (a DC blocker at 20 Hz) and the make-up.
//!
//! Everything from the input coupling to the blend runs at 4×
//! ([`Oversampler4x`]). The clip is anti-aliased to second order
//! ([`Adaa2`]); the rectifier's corners are rounded with polyBLAMP. The dry
//! path is delayed two 4× samples to line up with them, so Mix never combs,
//! and the blend is held two more, so the whole trip is one frame
//! more than the oversampler's. (At 32 kHz the inner rate is 6× and the blend
//! is held four.)
//!
//! Fuzz is level-matched: [`MAKEUP_DB`] keeps a −18 dBFS sine at its dry
//! RMS across the Fuzz travel (at full Bias, no Octave, default Tone), so
//! Fuzz changes the texture, not the loudness. Starving the bias does lose
//! level, as the gate takes part of the wave. A test re-measures the table.

use confu_dsp::{
    filter::{OnePole, Svf, SvfMode},
    math,
    oversample::{self, Oversampler4x},
    saturate::{Adaa2, Antiderivative, Antiderivative2, DcBlocker},
    smooth::Smoother,
    twins::Twins,
};
use confu_sdk::{
    Block, Curve, Family, Module, ModuleDescriptor, ModuleKind, Notch, Page, ParamDescriptor,
    PortDescriptor, PortKind, PrepareContext, ProcessContext, Smoothing, Unit,
};

const FUZZ: usize = 0;
const BIAS: usize = 1;
const TONE: usize = 2;
const OCTAVE: usize = 3;
const MIX: usize = 4;
const LEVEL: usize = 5;

/// Samples of the 4× rate the rectifier and the clip take.
const SHAPED: usize = 2;

/// The gain stage at Fuzz 0, in dB.
pub const GAIN_MIN_DB: f32 = 12.0;
/// The gain stage's rise from Fuzz 0 to Fuzz 1, in dB.
pub const GAIN_RANGE_DB: f32 = 42.0;
/// Half-width of the saturation knee (the hard side).
pub const SATURATION_KNEE: f64 = 0.15;
/// Half-width of the cutoff toe (the soft side).
pub const CUTOFF_TOE: f64 = 0.6;
/// The resting point at Bias 0: past the toe, so the stage idles cut off.
const STARVED: f32 = -1.9;
/// How far the held input charge moves the operating point, at Bias 1 and
/// Bias 0 (as a fraction of the input peak).
const SHIFT_FAT: f32 = 0.1;
const SHIFT_STARVED: f32 = 0.7;
const SHIFT_CHARGE_MS: f32 = 1.0;
const SHIFT_DISCHARGE_MS: f32 = 150.0;
/// Input coupling and output coupling corners.
const INPUT_HZ: f32 = 30.0;
const OUTPUT_HZ: f32 = 20.0;
/// The rectifier's DC block, and the gain that brings its second harmonic
/// (`4/3π` of the input) to the input's level.
const OCTAVE_DC_HZ: f32 = 20.0;
const OCTAVE_GAIN: f32 = 3.0 * core::f32::consts::PI / 4.0;
/// Tone low-pass range and its Q (just under Butterworth: no peak).
const TONE_MIN_HZ: f32 = 1_000.0;
/// log2 of the span (14×).
const TONE_OCTAVES: f32 = 3.807_355;
const TONE_Q: f32 = 0.6;

const PARAMS: [ParamDescriptor; 6] = [
    ParamDescriptor {
        id: "fuzz",
        name: "Fuzz",
        unit: Unit::Percent,
        min: 0.0,
        max: 1.0,
        default: 0.6,
        curve: Curve::Linear,
        smoothing: Smoothing::Exponential { ms: 30.0 },
        labels: &[],
    },
    ParamDescriptor {
        id: "bias",
        name: "Bias",
        unit: Unit::Percent,
        min: 0.0,
        max: 1.0,
        default: 0.85,
        curve: Curve::Linear,
        smoothing: Smoothing::Exponential { ms: 30.0 },
        labels: &[],
    },
    ParamDescriptor {
        id: "tone",
        name: "Tone",
        unit: Unit::Percent,
        min: 0.0,
        max: 1.0,
        default: 0.6,
        curve: Curve::Linear,
        smoothing: Smoothing::Exponential { ms: 30.0 },
        labels: &[],
    },
    ParamDescriptor {
        id: "octave",
        name: "Octave",
        unit: Unit::Percent,
        min: 0.0,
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
        id: "level",
        name: "Level",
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

/// Descriptor for `confu.fuzz`.
pub static DESCRIPTOR: ModuleDescriptor = ModuleDescriptor {
    id: "confu.fuzz",
    name: "Psychotonic",
    version: 1,
    kind: ModuleKind::Effect,
    params: &PARAMS,
    inputs: &PORTS,
    outputs: &PORTS,
    block: Block {
        family: Family::Effect,
        input: Some(Notch::Sound),
        output: Some(Notch::Sound),
        controls: &["fuzz", "bias", "tone", "octave", "mix", "level"],
        pages: &[Page {
            name: "Fuzz",
            params: &["fuzz", "bias", "tone", "octave", "mix", "level"],
        }],
    },
};

/// The output transistor's transfer curve (see the module docs).
#[derive(Clone, Copy, Debug, Default)]
pub struct Transistor;

/// Breakpoints: the cutoff toe spans `A0..A1`, the saturation knee `B0..B1`.
const A0: f64 = -1.0 - CUTOFF_TOE;
const A1: f64 = -1.0 + CUTOFF_TOE;
const B0: f64 = 1.0 - SATURATION_KNEE;
const B1: f64 = 1.0 + SATURATION_KNEE;

impl Transistor {
    /// The first antiderivative at the breakpoints, `F(0) = 0`.
    const F_A1: f64 = A1 * A1 / 2.0;
    const F_A0: f64 =
        Self::F_A1 + (A1 - A0) - (A1 - A0) * (A1 - A0) * (A1 - A0) / (12.0 * CUTOFF_TOE);
    const F_B0: f64 = B0 * B0 / 2.0;
    const F_B1: f64 =
        Self::F_B0 + (B1 - B0) - (B1 - B0) * (B1 - B0) * (B1 - B0) / (12.0 * SATURATION_KNEE);
    /// The second antiderivative at the breakpoints, `F₂(0) = 0`.
    const G_A1: f64 = A1 * A1 * A1 / 6.0;
    const G_B0: f64 = B0 * B0 * B0 / 6.0;

    /// `F₂` on the toe: `F₂(A1) − ∫ₓ^A1 F`.
    fn toe2(x: f64) -> f64 {
        let (w, r, d) = (A1 - A0, A1 - x, x - A0);
        let k = 12.0 * CUTOFF_TOE;
        Self::G_A1
            - (Self::F_A1 * r + r * r / 2.0 - w * w * w * r / k
                + (w * w * w * w - d * d * d * d) / (4.0 * k))
    }

    /// `F₂` on the knee: `F₂(B0) + ∫_B0^x F`.
    fn knee2(x: f64) -> f64 {
        let (w, r, d) = (B1 - B0, x - B0, B1 - x);
        let k = 12.0 * SATURATION_KNEE;
        Self::G_B0 + Self::F_B0 * r + r * r / 2.0 - w * w * w * r / k
            + (w * w * w * w - d * d * d * d) / (4.0 * k)
    }
}

impl Antiderivative for Transistor {
    fn f(x: f64) -> f64 {
        if x <= A0 {
            -1.0
        } else if x < A1 {
            let d = x - A0;
            -1.0 + d * d / (4.0 * CUTOFF_TOE)
        } else if x <= B0 {
            x
        } else if x < B1 {
            let d = B1 - x;
            1.0 - d * d / (4.0 * SATURATION_KNEE)
        } else {
            1.0
        }
    }

    fn big_f(x: f64) -> f64 {
        if x <= A0 {
            Self::F_A0 + (A0 - x)
        } else if x < A1 {
            let (w, d) = (A1 - A0, x - A0);
            Self::F_A1 + (A1 - x) - (w * w * w - d * d * d) / (12.0 * CUTOFF_TOE)
        } else if x <= B0 {
            x * x / 2.0
        } else if x < B1 {
            let (w, d) = (B1 - B0, B1 - x);
            Self::F_B0 + (x - B0) + (d * d * d - w * w * w) / (12.0 * SATURATION_KNEE)
        } else {
            Self::F_B1 + (x - B1)
        }
    }
}

impl Antiderivative2 for Transistor {
    fn big_f2(x: f64) -> f64 {
        if x <= A0 {
            let d = A0 - x;
            Self::toe2(A0) - Self::F_A0 * d - d * d / 2.0
        } else if x < A1 {
            Self::toe2(x)
        } else if x <= B0 {
            x * x * x / 6.0
        } else if x < B1 {
            Self::knee2(x)
        } else {
            let d = x - B1;
            Self::knee2(B1) + Self::F_B1 * d + d * d / 2.0
        }
    }
}

/// The full-wave rectifier `|x|`, band-limited at its corners.
///
/// `|x|` bends where `x` crosses zero: a slope step of twice the slope,
/// whose harmonics fall only 12 dB per octave and fold back at 4×
/// (antiderivative anti-aliasing left the octave at −36 dB of aliasing flat
/// out). Each crossing is located between samples and the two samples
/// around it get the two-point polyBLAMP residual `(1 − |t|)³ / 6` (Esqueda,
/// Välimäki and Bilbao, DAFx 2016), scaled by the slope step: the corner is
/// rounded as a band-limited one would be. It delays by one sample.
#[derive(Clone, Copy, Debug, Default)]
struct Rectifier {
    x1: f32,
    /// The previous sample's output, with any correction it is still owed.
    y1: f32,
}

impl Rectifier {
    #[inline]
    fn tick(&mut self, x: f32) -> f32 {
        let mut out = self.y1;
        let mut next = math::abs(x);
        if (self.x1 < 0.0) != (x < 0.0) && self.x1 != 0.0 && x != 0.0 {
            // The crossing, a fraction `d` of a sample after the last input.
            let d = self.x1 / (self.x1 - x);
            let step = math::abs(x - self.x1) / 3.0;
            let (before, after) = (1.0 - d, d);
            out += step * before * before * before;
            next += step * after * after * after;
        }
        self.x1 = x;
        self.y1 = next;
        out
    }
}

/// Make-up gain in dB at Fuzz 0, 1/16, … 1: a −18 dBFS 1 kHz sine leaves at
/// its dry RMS (full Bias, no Octave, default Tone). Measured by
/// `makeup_table_matches_the_circuit`, which prints a fresh table on failure.
pub const MAKEUP_DB: [f32; ROWS] = [
    -11.614, -13.888, -15.615, -16.393, -16.788, -17.017, -17.151, -17.229, -17.274, -17.299,
    -17.313, -17.321, -17.325, -17.327, -17.329, -17.329, -17.330,
];
/// Rows in [`MAKEUP_DB`].
const ROWS: usize = 17;

/// Make-up gain at a Fuzz setting (linear in dB between rows).
pub fn makeup(fuzz: f32) -> f32 {
    let at = fuzz.clamp(0.0, 1.0) * (ROWS - 1) as f32;
    let i = (at as usize).min(ROWS - 2);
    let t = at - i as f32;
    math::db_to_gain(MAKEUP_DB[i] + (MAKEUP_DB[i + 1] - MAKEUP_DB[i]) * t)
}

/// The gain stage's gain at a Fuzz setting.
pub fn stage_gain(fuzz: f32) -> f32 {
    math::db_to_gain(GAIN_MIN_DB + GAIN_RANGE_DB * fuzz)
}

/// The resting point and the bias-shift depth at a Bias setting.
fn operating_point(bias: f32) -> (f32, f32) {
    let starve = 1.0 - bias.clamp(0.0, 1.0);
    (
        STARVED * starve,
        SHIFT_FAT + (SHIFT_STARVED - SHIFT_FAT) * starve,
    )
}

fn tone_hz(tone: f32) -> f32 {
    TONE_MIN_HZ * math::exp2(tone.clamp(0.0, 1.0) * TONE_OCTAVES)
}

#[inline]
fn flush(x: f32) -> f32 {
    if math::abs(x) < 1.0e-20 { 0.0 } else { x }
}

/// Coefficients fixed per sample rate, at 4×.
#[derive(Clone, Copy, Debug, Default)]
struct Fixed {
    charge: f32,
    discharge: f32,
    /// How many samples hold the blend, to make a whole frame with
    /// [`SHAPED`].
    hold: usize,
}

/// One channel's state at the 4× rate.
#[derive(Clone, Copy, Debug, Default)]
struct State {
    input: OnePole,
    rectifier: Rectifier,
    /// The input one 4× sample ago, in step with the rectifier.
    driven1: f32,
    octave_dc: OnePole,
    /// The input capacitor's held charge, in input units.
    shift: f32,
    clip: Adaa2<Transistor>,
    tone: Svf,
    dc: DcBlocker,
    /// The dry input two 4× samples ago (the rectifier's and the clip's
    /// delay).
    dry: [f32; 2],
    /// The blend, held [`Fixed::hold`] samples to round the trip to whole
    /// frames, newest first.
    held: [f32; 4],
}

/// Per-sample settings shared by both channels.
#[derive(Clone, Copy, Debug)]
struct Settings {
    gain: f32,
    rest: f32,
    /// The curve's value at rest, subtracted so silence stays silent.
    rest_out: f32,
    depth: f32,
    octave: f32,
    mix: f32,
    makeup: f32,
}

impl State {
    /// Clears the memory, keeping the coefficients.
    fn reset(&mut self, rest: f32) {
        self.input.reset();
        self.rectifier = Rectifier::default();
        self.driven1 = 0.0;
        self.octave_dc.reset();
        self.shift = 0.0;
        self.clip.reset_at(rest);
        self.tone.reset();
        self.dc.reset();
        self.dry = [0.0; 2];
        self.held = [0.0; 4];
    }

    /// At rest with the clip resting at `rest`: silence in gives silence
    /// out and leaves it so.
    fn rests(&self, rest: f32) -> bool {
        self.input.is_silent()
            && self.rectifier.x1 == 0.0
            && self.rectifier.y1 == 0.0
            && self.driven1 == 0.0
            && self.octave_dc.is_silent()
            && self.shift == 0.0
            && self.clip.rests_at(rest)
            && self.tone.is_silent()
            && self.dc.is_silent()
            && self.dry == [0.0; 2]
            && self.held == [0.0; 4]
    }

    /// One 4× sample: the dry input in, the blend out.
    #[inline]
    fn tick(&mut self, v: f32, s: &Settings, f: &Fixed) -> f32 {
        let driven = self.input.highpass(v);
        let folded = self.octave_dc.highpass(self.rectifier.tick(driven));
        let driven = core::mem::replace(&mut self.driven1, driven);
        let driven = driven + s.octave * (OCTAVE_GAIN * folded - driven);
        // The input capacitor charges on positive peaks, fast, and leaks
        // back slowly.
        let rate = if driven > self.shift {
            f.charge
        } else {
            f.discharge
        };
        self.shift = flush(self.shift + rate * (driven.max(0.0) - self.shift));
        let w = s.gain * (driven - s.depth * self.shift) + s.rest;
        let wet = self.clip.tick(w) - s.rest_out;
        let wet = self.dc.tick(self.tone.tick(wet, SvfMode::Lowpass)) * s.makeup;
        let dry = self.dry[1];
        self.dry = [v, self.dry[0]];
        let out = self.held[f.hold - 1];
        self.held.copy_within(..3, 1);
        self.held[0] = dry + s.mix * (wet - dry);
        out
    }
}

#[derive(Clone, Copy, Debug, Default)]
struct Channel {
    oversampler: Oversampler4x,
    state: State,
}

/// The fuzz.
#[derive(Debug)]
pub struct Fuzz {
    sample_rate: f32,
    channels: [Channel; 2],
    twins: Twins,
    fixed: Fixed,
    fuzz: Smoother,
    bias: Smoother,
    tone: Smoother,
    octave: Smoother,
    mix: Smoother,
    level: Smoother,
    /// Level as a gain.
    gain: math::Gain,
    /// The Tone the filter was last tuned to.
    tuned: f32,
}

impl Default for Fuzz {
    fn default() -> Self {
        Self::new()
    }
}

impl Fuzz {
    /// A fuzz at default params.
    pub fn new() -> Self {
        let smoother = |i: usize| Smoother::new(PARAMS[i].smoothing, PARAMS[i].default, 48_000.0);
        let mut f = Self {
            sample_rate: 48_000.0,
            channels: [Channel::default(); 2],
            twins: Twins::default(),
            fixed: Fixed::default(),
            fuzz: smoother(FUZZ),
            bias: smoother(BIAS),
            tone: smoother(TONE),
            octave: smoother(OCTAVE),
            mix: smoother(MIX),
            level: smoother(LEVEL),
            gain: math::Gain::default(),
            tuned: PARAMS[TONE].default,
        };
        f.prepare(&PrepareContext {
            sample_rate: 48_000.0,
            max_block: 128,
        });
        f.reset(&PARAMS.map(|p| p.default));
        f
    }

    fn tune(&mut self, tone: f32) {
        self.tuned = tone;
        let fast = oversample::rate_4x(self.sample_rate);
        for c in &mut self.channels {
            c.state.tone.set(tone_hz(tone), TONE_Q, fast);
        }
    }
}

impl Module for Fuzz {
    fn descriptor(&self) -> &'static ModuleDescriptor {
        &DESCRIPTOR
    }

    fn latency_frames(&self) -> usize {
        oversample::latency_4x(self.sample_rate) + 1
    }

    fn prepare(&mut self, ctx: &PrepareContext) {
        let sr = ctx.sample_rate;
        let fast = oversample::rate_4x(sr);
        self.sample_rate = sr;
        let smoother = |i: usize| Smoother::new(PARAMS[i].smoothing, PARAMS[i].default, sr);
        self.fuzz = smoother(FUZZ);
        self.bias = smoother(BIAS);
        self.tone = smoother(TONE);
        self.octave = smoother(OCTAVE);
        self.mix = smoother(MIX);
        self.level = smoother(LEVEL);
        let coefficient = |ms: f32| 1.0 - math::exp(-1.0 / (ms * 1.0e-3 * fast));
        self.fixed = Fixed {
            charge: coefficient(SHIFT_CHARGE_MS),
            discharge: coefficient(SHIFT_DISCHARGE_MS),
            hold: (fast / sr) as usize - SHAPED,
        };
        for c in &mut self.channels {
            c.oversampler.set_rate(sr);
            c.state.input.set(INPUT_HZ, fast);
            c.state.octave_dc.set(OCTAVE_DC_HZ, fast);
            c.state.dc.set(OUTPUT_HZ, fast);
        }
        // The corner is to be tuned again, for this rate.
        self.tuned = f32::NAN;
    }

    fn reset(&mut self, params: &[f32]) {
        let (rest, _) = operating_point(params[BIAS]);
        for c in &mut self.channels {
            c.oversampler.reset();
            c.state.reset(rest);
        }
        self.twins.reset();
        self.fuzz.reset(params[FUZZ]);
        self.bias.reset(params[BIAS]);
        self.tone.reset(params[TONE]);
        self.octave.reset(params[OCTAVE]);
        self.mix.reset(params[MIX]);
        self.level.reset(params[LEVEL]);
        self.tune(params[TONE]);
    }

    fn at_rest(&self) -> bool {
        let smoothers = [
            &self.fuzz,
            &self.bias,
            &self.tone,
            &self.octave,
            &self.mix,
            &self.level,
        ];
        let (rest, _) = operating_point(self.bias.value());
        smoothers.iter().all(|s| s.settled())
            && self.tuned.to_bits() == self.tone.value().to_bits()
            && self
                .channels
                .iter()
                .all(|c| c.oversampler.is_silent() && c.state.rests(rest))
    }

    fn process(&mut self, ctx: &mut ProcessContext<'_, '_>) {
        let p = ctx.params;
        self.fuzz.set_target(p[FUZZ]);
        self.bias.set_target(p[BIAS]);
        self.tone.set_target(p[TONE]);
        self.octave.set_target(p[OCTAVE]);
        self.mix.set_target(p[MIX]);
        self.level.set_target(p[LEVEL]);
        let inp = ctx.inputs;
        let [out_l, out_r] = ctx.outputs else {
            return;
        };
        let twins = self
            .twins
            .hold(&inp[0][..ctx.frames], &inp[1][..ctx.frames]);
        let sides = if twins { 1 } else { 2 };
        // Fuzz, and the gain and make-up it asks for, worked out when it moves.
        let mut stage = (f32::NAN, 0.0, 0.0);
        for i in 0..ctx.frames {
            let (fuzz, bias, tone) = (self.fuzz.tick(), self.bias.tick(), self.tone.tick());
            // The Tone corner follows its knob every 16 frames of the engine grid.
            if (ctx.transport.frame + i as u64).is_multiple_of(16)
                && tone.to_bits() != self.tuned.to_bits()
            {
                self.tune(tone);
            }
            if fuzz.to_bits() != stage.0.to_bits() {
                stage = (fuzz, stage_gain(fuzz), makeup(fuzz));
            }
            let (rest, depth) = operating_point(bias);
            let settings = Settings {
                gain: stage.1,
                rest,
                rest_out: Transistor::f(f64::from(rest)) as f32,
                depth,
                octave: self.octave.tick(),
                mix: self.mix.tick(),
                makeup: stage.2,
            };
            let level = self.gain.of(self.level.tick());
            let fixed = &self.fixed;
            let x = [inp[0][i], inp[1][i]];
            let mut y = [0.0; 2];
            for (side, Channel { oversampler, state }) in
                self.channels[..sides].iter_mut().enumerate()
            {
                y[side] = oversampler.process(x[side], |v| state.tick(v, &settings, fixed)) * level;
            }
            out_l[i] = y[0];
            out_r[i] = y[sides - 1];
        }
        if twins {
            self.channels[1] = self.channels[0];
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

    fn run(params: &[f32], input: &[f32]) -> Vec<f32> {
        let mut f = Fuzz::new();
        f.prepare(&PrepareContext {
            sample_rate: SR,
            max_block: input.len(),
        });
        f.reset(params);
        let (mut l, mut r) = (vec![0.0; input.len()], vec![0.0; input.len()]);
        let mut queue = confu_sdk::EventQueue::new();
        let transport = confu_sdk::Transport::default();
        f.process(&mut ProcessContext {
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

    /// Params: fuzz, bias, tone, octave, mix, level.
    fn params(fuzz: f32, bias: f32, octave: f32) -> [f32; 6] {
        [fuzz, bias, PARAMS[TONE].default, octave, 1.0, 0.0]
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

    fn probe() -> Vec<f32> {
        sine(
            1_000.0,
            math::db_to_gain(-18.0) * core::f32::consts::SQRT_2,
            24_000,
        )
    }

    /// Amplitude of `f` Hz in `x` (a single-bin DFT).
    fn bin(x: &[f32], f: f32) -> f32 {
        let (mut re, mut im) = (0.0f64, 0.0f64);
        for (i, &v) in x.iter().enumerate() {
            let phase = core::f64::consts::TAU * f64::from(f) * i as f64 / f64::from(SR);
            re += f64::from(v) * phase.cos();
            im += f64::from(v) * phase.sin();
        }
        (2.0 * (re * re + im * im).sqrt() / x.len() as f64) as f32
    }

    #[test]
    fn the_antiderivatives_are_exact() {
        // Central differences of F and F₂ give back f and F on every piece,
        // across the breakpoints, and both are continuous there.
        let h = 1e-5;
        let mut x = -4.0;
        while x < 4.0 {
            let d1 = (Transistor::big_f(x + h) - Transistor::big_f(x - h)) / (2.0 * h);
            let d2 = (Transistor::big_f2(x + h) - Transistor::big_f2(x - h)) / (2.0 * h);
            assert!((d1 - Transistor::f(x)).abs() < 1e-6, "F' at {x}: {d1}");
            assert!((d2 - Transistor::big_f(x)).abs() < 1e-6, "F₂' at {x}: {d2}");
            x += 0.0137;
        }
        for b in [A0, A1, B0, B1] {
            let e = 1e-9;
            assert!((Transistor::big_f(b - e) - Transistor::big_f(b + e)).abs() < 1e-7);
            assert!((Transistor::big_f2(b - e) - Transistor::big_f2(b + e)).abs() < 1e-7);
        }
    }

    #[test]
    fn silence_stays_silent_and_output_is_bounded() {
        for bias in [0.0, 0.5, 1.0] {
            assert!(
                run(&params(1.0, bias, 1.0), &vec![0.0; 4_800])
                    .iter()
                    .all(|&y| y == 0.0),
                "bias {bias}"
            );
        }
        let loud = run(&params(1.0, 0.3, 1.0), &sine(80.0, 1.0, 48_000));
        assert!(loud.iter().all(|y| y.is_finite() && y.abs() < 4.0));
    }

    #[test]
    fn clipping_is_asymmetric() {
        // The two sides clip differently: even harmonics, strongest when
        // the bias is starved.
        let input = probe();
        let h2 = |bias: f32| {
            let out = run(&params(0.6, bias, 0.0), &input);
            let tail = &out[12_000..];
            db(bin(tail, 2_000.0) / bin(tail, 1_000.0))
        };
        let (fat, starved) = (h2(1.0), h2(0.2));
        assert!(fat > -40.0, "fat H2 {fat:.1} dB");
        assert!(starved > fat + 6.0, "fat {fat:.1}, starved {starved:.1}");
    }

    #[test]
    fn starved_bias_gates_quiet_notes() {
        // A starved stage passes almost nothing of a quiet note that a fat
        // one fuzzes up; a loud note still gets through.
        let gain = |bias: f32, level: f32| {
            let input = sine(220.0, math::db_to_gain(level), 24_000);
            let out = run(&params(0.3, bias, 0.0), &input);
            db(rms(&out[12_000..]) / rms(&input[12_000..]))
        };
        let quiet_fat = gain(1.0, -50.0);
        let quiet_starved = gain(0.0, -50.0);
        assert!(
            quiet_starved < quiet_fat - 20.0,
            "fat {quiet_fat:.1}, starved {quiet_starved:.1}"
        );
        assert!(gain(0.0, -12.0) > quiet_starved + 20.0);
    }

    #[test]
    fn a_decaying_note_sputters_out_when_starved() {
        // A note that decays 60 dB over a second: the held charge cuts the
        // starved stage off well before the fat one stops sounding.
        let n = 48_000;
        let input: Vec<f32> = (0..n)
            .map(|i| {
                let t = i as f32 / SR;
                0.5 * math::db_to_gain(-60.0 * t) * math::sin(core::f32::consts::TAU * 110.0 * t)
            })
            .collect();
        let last_loud = |bias: f32| {
            let out = run(&params(0.5, bias, 0.0), &input);
            let peak = out.iter().fold(0.0f32, |m, y| m.max(y.abs()));
            out.iter().rposition(|y| y.abs() > 0.1 * peak).unwrap_or(0)
        };
        let (fat, starved) = (last_loud(1.0), last_loud(0.0));
        assert!(
            starved + 4_800 < fat,
            "fat sounds until {fat}, starved until {starved}"
        );
    }

    #[test]
    fn octave_folds_the_note_up() {
        // Clean enough to see the fold: low Fuzz, a quiet note.
        let input = sine(220.0, 0.01, 48_000);
        let spectrum = |octave: f32| {
            let out = run(&params(0.0, 1.0, octave), &input);
            let tail = &out[24_000..];
            (bin(tail, 220.0), bin(tail, 440.0))
        };
        let (fund_off, up_off) = spectrum(0.0);
        let (fund_on, up_on) = spectrum(1.0);
        assert!(db(up_on / up_off) > 20.0, "{up_off} → {up_on}");
        assert!(db(up_on / fund_on) > 15.0, "{fund_on} vs {up_on}");
        // Level-matched to within a few dB.
        assert!(db(up_on / fund_off).abs() < 3.0, "{fund_off} vs {up_on}");
    }

    fn raw_gain(fuzz: f32) -> f32 {
        let input = probe();
        let out = run(&params(fuzz, 1.0, 0.0), &input);
        db(rms(&out[12_000..]) / rms(&input[12_000..])) - db(makeup(fuzz))
    }

    #[test]
    fn makeup_table_matches_the_circuit() {
        let mut fresh = [0.0f32; ROWS];
        let mut worst = 0.0f32;
        for (k, cell) in fresh.iter_mut().enumerate() {
            *cell = -raw_gain(k as f32 / (ROWS - 1) as f32);
            worst = worst.max((*cell - MAKEUP_DB[k]).abs());
        }
        assert!(
            worst < 0.05,
            "MAKEUP_DB is stale by {worst:.2} dB; fresh table:\n{fresh:?}"
        );
    }

    #[test]
    fn fuzz_changes_texture_not_loudness() {
        let input = probe();
        for step in 0..=32 {
            let fuzz = step as f32 / 32.0;
            let out = run(&params(fuzz, 1.0, 0.0), &input);
            let gain = db(rms(&out[12_000..]) / rms(&input[12_000..]));
            assert!(gain.abs() < 0.5, "fuzz {fuzz}: {gain:.2} dB");
        }
    }

    #[test]
    fn mix_blends_in_time_with_the_dry_path() {
        // Mix 0 is the dry signal, delayed by exactly the reported latency.
        let input = sine(1_000.0, 0.25, 9_600);
        let mut p = params(1.0, 1.0, 0.0);
        p[MIX] = 0.0;
        let out = run(&p, &input);
        let lag = (0..80)
            .max_by(|&a, &b| {
                let c = |d: usize| -> f32 {
                    (0..4_000)
                        .map(|i| out[4_000 + i] * input[4_000 + i - d])
                        .sum()
                };
                c(a).total_cmp(&c(b))
            })
            .unwrap();
        assert_eq!(lag, Fuzz::new().latency_frames());
        let aligned: Vec<f32> = (4_000..9_000).map(|i| out[i] - input[i - lag]).collect();
        assert!(
            rms(&aligned) < 0.02,
            "lag {lag}, residual {}",
            rms(&aligned)
        );
    }
}
