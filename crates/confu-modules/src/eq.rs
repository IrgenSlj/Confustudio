//! `confu.eq`: Fabulous EQ, an eight-band parametric equalizer.
//!
//! Fixed slots, each with its own On switch: a low cut, a low shelf, four
//! bells, a high shelf and a high cut. Every band is matched second-order
//! sections (`confu_dsp::matched`), so a bell or a shelf at 12 kHz has the
//! shape it was set to instead of the bilinear transform's cramped one; the
//! cuts cascade Butterworth sections for 12, 24 or 48 dB/octave.
//!
//! **Dynamics.** The shelves and bells (bands 2–7) each have a Dyn range
//! and a Threshold. A stereo-linked detector listens to the EQ's input
//! through the band's own shape (a band-pass at a bell's frequency and Q,
//! a low- or high-pass at a shelf's corner), follows it with a 3 ms attack
//! and a 100 ms release, and once it crosses Threshold moves the band 1 dB
//! for every 2 dB over (a 6 dB soft knee), up to Dyn: negative Dyn cuts a
//! resonance or a harsh note only while it rings, positive Dyn lifts a band
//! only while it is there to lift. The dynamic gain adds to the static
//! gain on the same coefficient grid, so a band below its threshold sounds
//! exactly as a static one, and Dyn 0 is bit-exact with the static EQ.
//!
//! **Ceiling.** However the bands stack, Dyn included, the EQ lifts no
//! frequency more than +48 dB, as far as a band and Output at full boost
//! go together. Past it, Output turns down just enough, so the curve keeps
//! its shape; anything under it passes untouched.
//!
//! Parameter moves glide over 20 ms. Coefficients are recomputed every
//! [`CHUNK`] frames on the engine's frame grid (not the host's blocks), so a
//! render is the same at any block size. A band that is off or flat is
//! skipped; with every band out of the way and Output at 0 dB the signal
//! passes bit-exact.

use confu_dsp::{filter::Svf, matched, math, smooth::Smoother};
use confu_sdk::{
    Block, Curve, Family, Module, ModuleDescriptor, ModuleKind, Notch, Page, ParamDescriptor,
    PortDescriptor, PortKind, PrepareContext, ProcessContext, Smoothing, Unit,
};

/// Bands, low to high.
pub const BANDS: usize = 8;
/// Gain range of a band, its Dyn and Output, dB.
const RANGE_DB: f32 = 24.0;
/// The most the EQ lifts any frequency, dB: a band's full boost plus
/// Output's.
pub const CEILING_DB: f32 = 2.0 * RANGE_DB;
/// Points the stacked curve's peak is searched at, besides each section's
/// own: a third of an octave apart from 20 Hz to Nyquist.
const GRID: usize = 32;
/// Golden-section steps around the loudest point found: each narrows the
/// bracket to 0.618 of itself, 24 to a hundred-thousandth.
const REFINE: usize = 24;
/// Params per band: on, freq, gain (or slope for the cuts), q.
const PER_BAND: usize = 4;
const OUTPUT: usize = BANDS * PER_BAND;
/// Frames between coefficient updates while a band glides.
pub const CHUNK: u64 = 32;
/// Glide time for frequency, gain, Q and the On fade.
const GLIDE_S: f32 = 0.02;
/// The bands with dynamics: the shelves and bells (slots 1..=6), and the
/// index of the first of their params, after Output: Dyn, then Threshold.
const DYNAMIC: core::ops::RangeInclusive<usize> = 1..=6;
const DYN_BASE: usize = OUTPUT + 1;
/// Detector attack and release, in ms.
const ATTACK_MS: f32 = 3.0;
const RELEASE_MS: f32 = 100.0;
/// Above threshold the band moves 1 dB per this many dB over.
const RATIO: f32 = 2.0;
/// Soft-knee width, dB.
const KNEE_DB: f32 = 6.0;

/// What a slot does.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum Kind {
    /// High-pass at 12/24/48 dB per octave.
    LowCut,
    /// Low shelf.
    LowShelf,
    /// Peaking bell.
    Bell,
    /// High shelf.
    HighShelf,
    /// Low-pass at 12/24/48 dB per octave.
    HighCut,
}

/// Each slot's kind, low to high.
pub const KINDS: [Kind; BANDS] = [
    Kind::LowCut,
    Kind::LowShelf,
    Kind::Bell,
    Kind::Bell,
    Kind::Bell,
    Kind::Bell,
    Kind::HighShelf,
    Kind::HighCut,
];

/// Slope labels of the cuts and their section counts.
const SLOPES: [usize; 3] = [1, 2, 4];

macro_rules! band {
    ($n:literal, $kind:expr, $freq:expr, $q:expr) => {
        [
            ParamDescriptor {
                id: concat!("b", $n, "_on"),
                name: concat!("Band ", $n),
                unit: Unit::None,
                min: 0.0,
                max: 1.0,
                default: 0.0,
                curve: Curve::Stepped(2),
                smoothing: Smoothing::None,
                labels: &["Off", "On"],
            },
            ParamDescriptor {
                id: concat!("b", $n, "_freq"),
                name: concat!("Band ", $n, " Freq"),
                unit: Unit::Hz,
                min: 20.0,
                max: 20_000.0,
                default: $freq,
                curve: Curve::Exponential,
                smoothing: Smoothing::None,
                labels: &[],
            },
            match $kind {
                Kind::LowCut | Kind::HighCut => ParamDescriptor {
                    id: concat!("b", $n, "_slope"),
                    name: concat!("Band ", $n, " Slope"),
                    unit: Unit::None,
                    min: 0.0,
                    max: 2.0,
                    default: 1.0,
                    curve: Curve::Stepped(3),
                    smoothing: Smoothing::None,
                    labels: &["12 dB", "24 dB", "48 dB"],
                },
                _ => ParamDescriptor {
                    id: concat!("b", $n, "_gain"),
                    name: concat!("Band ", $n, " Gain"),
                    unit: Unit::Db,
                    min: -RANGE_DB,
                    max: RANGE_DB,
                    default: 0.0,
                    curve: Curve::Linear,
                    smoothing: Smoothing::None,
                    labels: &[],
                },
            },
            ParamDescriptor {
                id: concat!("b", $n, "_q"),
                name: concat!("Band ", $n, " Q"),
                unit: Unit::None,
                min: 0.1,
                max: 18.0,
                default: $q,
                curve: Curve::Exponential,
                smoothing: Smoothing::None,
                labels: &[],
            },
        ]
    };
}

const fn flatten(
    bands: [[ParamDescriptor; PER_BAND]; BANDS],
    output: ParamDescriptor,
) -> [ParamDescriptor; OUTPUT + 1] {
    let mut out = [output; OUTPUT + 1];
    let mut b = 0;
    while b < BANDS {
        let mut p = 0;
        while p < PER_BAND {
            out[b * PER_BAND + p] = bands[b][p];
            p += 1;
        }
        b += 1;
    }
    out
}

const STATIC: [ParamDescriptor; OUTPUT + 1] = flatten(
    [
        band!("1", Kind::LowCut, 30.0, core::f32::consts::FRAC_1_SQRT_2),
        band!("2", Kind::LowShelf, 100.0, core::f32::consts::FRAC_1_SQRT_2),
        band!("3", Kind::Bell, 250.0, 1.0),
        band!("4", Kind::Bell, 800.0, 1.0),
        band!("5", Kind::Bell, 2_500.0, 1.0),
        band!("6", Kind::Bell, 6_000.0, 1.0),
        band!(
            "7",
            Kind::HighShelf,
            8_000.0,
            core::f32::consts::FRAC_1_SQRT_2
        ),
        band!(
            "8",
            Kind::HighCut,
            18_000.0,
            core::f32::consts::FRAC_1_SQRT_2
        ),
    ],
    ParamDescriptor {
        id: "output",
        name: "Output",
        unit: Unit::Db,
        min: -RANGE_DB,
        max: RANGE_DB,
        default: 0.0,
        curve: Curve::Linear,
        smoothing: Smoothing::Exponential { ms: 20.0 },
        labels: &[],
    },
);

macro_rules! dynamics {
    ($n:literal) => {
        [
            ParamDescriptor {
                id: concat!("b", $n, "_dyn"),
                name: concat!("Band ", $n, " Dyn"),
                unit: Unit::Db,
                min: -RANGE_DB,
                max: RANGE_DB,
                default: 0.0,
                curve: Curve::Linear,
                smoothing: Smoothing::None,
                labels: &[],
            },
            ParamDescriptor {
                id: concat!("b", $n, "_thresh"),
                name: concat!("Band ", $n, " Thresh"),
                unit: Unit::Db,
                min: -60.0,
                max: 0.0,
                default: -30.0,
                curve: Curve::Linear,
                smoothing: Smoothing::None,
                labels: &[],
            },
        ]
    };
}

const DYNAMICS: [[ParamDescriptor; 2]; 6] = [
    dynamics!("2"),
    dynamics!("3"),
    dynamics!("4"),
    dynamics!("5"),
    dynamics!("6"),
    dynamics!("7"),
];

const fn with_dynamics() -> [ParamDescriptor; DYN_BASE + 12] {
    let mut out = [STATIC[0]; DYN_BASE + 12];
    let mut i = 0;
    while i < DYN_BASE {
        out[i] = STATIC[i];
        i += 1;
    }
    let mut b = 0;
    while b < 6 {
        out[DYN_BASE + 2 * b] = DYNAMICS[b][0];
        out[DYN_BASE + 2 * b + 1] = DYNAMICS[b][1];
        b += 1;
    }
    out
}

const PARAMS: [ParamDescriptor; DYN_BASE + 12] = with_dynamics();

const fn port(id: &'static str, name: &'static str) -> PortDescriptor {
    PortDescriptor {
        id,
        name,
        kind: PortKind::Audio,
        channels: 1,
    }
}

const PORTS: [PortDescriptor; 2] = [port("l", "Left"), port("r", "Right")];

/// Descriptor for `confu.eq`.
pub static DESCRIPTOR: ModuleDescriptor = ModuleDescriptor {
    id: "confu.eq",
    name: "Fabulous EQ",
    version: 2,
    kind: ModuleKind::Effect,
    params: &PARAMS,
    inputs: &PORTS,
    outputs: &PORTS,
    block: Block {
        family: Family::Effect,
        input: Some(Notch::Sound),
        output: Some(Notch::Sound),
        // The pedal face is the curve; these are its fallback knobs.
        controls: &["b4_freq", "b4_gain", "b4_q", "output"],
        pages: &[
            Page {
                name: "Low",
                params: &[
                    "b1_on", "b1_freq", "b1_slope", "b1_q", "b2_on", "b2_freq", "b2_gain", "b2_q",
                    "b3_on", "b3_freq", "b3_gain", "b3_q", "b4_on", "b4_freq", "b4_gain", "b4_q",
                ],
            },
            Page {
                name: "High",
                params: &[
                    "b5_on", "b5_freq", "b5_gain", "b5_q", "b6_on", "b6_freq", "b6_gain", "b6_q",
                    "b7_on", "b7_freq", "b7_gain", "b7_q", "b8_on", "b8_freq", "b8_slope", "b8_q",
                ],
            },
            Page {
                name: "Dynamics",
                params: &[
                    "b2_dyn",
                    "b2_thresh",
                    "b3_dyn",
                    "b3_thresh",
                    "b4_dyn",
                    "b4_thresh",
                    "b5_dyn",
                    "b5_thresh",
                    "b6_dyn",
                    "b6_thresh",
                    "b7_dyn",
                    "b7_thresh",
                ],
            },
            Page {
                name: "Output",
                params: &["output"],
            },
        ],
    },
};

/// A band's settings as the filter sees them.
#[derive(Clone, Copy, Debug, PartialEq)]
struct Setting {
    freq: f32,
    /// Gain in dB (shelves, bells) or the cut's wet amount `0..=1`, both
    /// already scaled by the On fade.
    amount: f32,
    q: f32,
    sections: usize,
}

/// Target values of band `b` from params, with the On switch as `fade`.
fn target(p: &[f32], b: usize) -> (Setting, f32) {
    let base = b * PER_BAND;
    let on = if p[base] >= 0.5 { 1.0 } else { 0.0 };
    let sections = SLOPES[(p[base + 2].max(0.0) + 0.5) as usize % SLOPES.len()];
    let amount = match KINDS[b] {
        Kind::LowCut | Kind::HighCut => 1.0,
        _ => p[base + 2],
    };
    (
        Setting {
            freq: p[base + 1].clamp(20.0, 20_000.0),
            amount,
            q: p[base + 3].clamp(0.1, 18.0),
            sections,
        },
        on,
    )
}

impl Setting {
    /// Whether the band changes the sound at all.
    fn active(&self) -> bool {
        self.amount != 0.0
    }
}

/// The band's sections for a setting.
fn design(kind: Kind, s: &Setting, sample_rate: f32) -> [matched::Coefs; 4] {
    let sr = f64::from(sample_rate);
    let mut sections = [matched::Coefs::FLAT; 4];
    let (freq, q, amount) = (f64::from(s.freq), f64::from(s.q), f64::from(s.amount));
    match kind {
        Kind::Bell => {
            sections[0] =
                matched::Coefs::bell(f64::from(s.freq), f64::from(s.q), f64::from(s.amount), sr);
        }
        Kind::LowCut | Kind::HighCut => {
            // The Q knob scales the last (most resonant) section, so 0.707
            // is a flat Butterworth at every slope.
            let qs = matched::butterworth_qs(s.sections);
            let scale = f64::from(s.q) / core::f64::consts::FRAC_1_SQRT_2;
            for (i, q) in qs.iter().enumerate() {
                let q = if i + 1 == qs.len() { q * scale } else { *q };
                sections[i] = if kind == Kind::LowCut {
                    matched::Coefs::highpass(f64::from(s.freq), q, sr)
                } else {
                    matched::Coefs::lowpass(f64::from(s.freq), q, sr)
                };
            }
        }
        Kind::LowShelf => sections[0] = matched::Coefs::low_shelf(freq, q, amount, sr),
        Kind::HighShelf => sections[0] = matched::Coefs::high_shelf(freq, q, amount, sr),
    }
    sections
}

impl Kind {
    /// Sections a band plays at a setting: one, or the cut's slope.
    fn sections(self, s: &Setting) -> usize {
        match self {
            Kind::LowCut | Kind::HighCut => s.sections,
            _ => 1,
        }
    }
}

/// Gain in dB of the whole EQ at `freq_hz`, from params (the curve the
/// pedal draws; the targets, not a glide in progress), Output and the
/// ceiling included.
pub fn response_db(params: &[f32], freq_hz: f32, sample_rate: f32) -> f32 {
    let slots = settled(params, sample_rate);
    let level = Ceiling::new(&slots).level(params[OUTPUT], &slots, &grid(sample_rate));
    let phi = matched::phi(f64::from(freq_hz), f64::from(sample_rate));
    let power: f64 = slots.iter().map(|s| s.power(phi)).product();
    level + math::power_to_db(power.max(1e-30)) as f32
}

/// Every slot at its target, as after a reset.
fn settled(params: &[f32], sample_rate: f32) -> [Slot; BANDS] {
    core::array::from_fn(|b| {
        let mut slot = Slot::new(KINDS[b]);
        let (t, on) = target(params, b);
        slot.step(t, on, None, sample_rate);
        slot
    })
}

/// The ceiling's search grid, as `φ1` (see [`matched::phi`]).
fn grid(sample_rate: f32) -> [f64; GRID] {
    let octaves = 0.5 * sample_rate / 20.0;
    core::array::from_fn(|i| {
        let f = 20.0 * math::pow(octaves, i as f32 / (GRID - 1) as f32);
        matched::phi(f64::from(f), f64::from(sample_rate))
    })
}

/// The stacked curve's loudest point, dB, Output aside. The loudest of
/// the grid and every section's own peak is bracketed by its nearest
/// neighbours, and a golden-section search closes in between them, where
/// overlapping narrow bands peak: within a twentieth of a dB of a dense
/// scan over random stacks.
fn curve_peak_db(slots: &[Slot; BANDS], grid: &[f64; GRID]) -> f32 {
    let curve = |phi: f64| slots.iter().map(|s| s.power(phi)).product::<f64>();
    let own = slots
        .iter()
        .flat_map(|s| s.peaks[..s.sections()].iter().copied());
    let points = grid.iter().copied().chain(own);
    let (best, mut peak) = points
        .clone()
        .map(|phi| (phi, curve(phi)))
        .fold((0.0, 0.0), |a, b| if b.1 > a.1 { b } else { a });
    let (mut lo, mut hi) = points.fold((0.0_f64, 1.0_f64), |(lo, hi), phi| {
        (
            if phi < best { lo.max(phi) } else { lo },
            if phi > best { hi.min(phi) } else { hi },
        )
    });
    const SHRINK: f64 = 0.618_033_988_749_895;
    let (mut a, mut b) = (hi - SHRINK * (hi - lo), lo + SHRINK * (hi - lo));
    let (mut fa, mut fb) = (curve(a), curve(b));
    for _ in 0..REFINE {
        if fa < fb {
            (lo, a, fa) = (a, b, fb);
            b = lo + SHRINK * (hi - lo);
            fb = curve(b);
        } else {
            (hi, b, fb) = (b, a, fa);
            a = hi - SHRINK * (hi - lo);
            fa = curve(a);
        }
        peak = peak.max(fa).max(fb);
    }
    math::power_to_db(peak.max(fa).max(fb)) as f32
}

/// What the ceiling knows of the stacked curve, Output aside: an upper
/// bound on its peak, the product of every section's own, and the peak
/// itself once searched for. Both hold until a band moves.
#[derive(Clone, Copy, Debug)]
struct Ceiling {
    bound_db: f32,
    curve_db: Option<f32>,
}

impl Ceiling {
    fn new(slots: &[Slot; BANDS]) -> Self {
        let bound: f64 = slots.iter().map(|s| s.peak).product();
        Self {
            bound_db: math::power_to_db(bound) as f32,
            curve_db: None,
        }
    }

    /// Output's level: as set, or lowered until the loudest frequency sits
    /// at [`CEILING_DB`]. It searches only when the bound could cross it.
    fn level(&mut self, output: f32, slots: &[Slot; BANDS], grid: &[f64; GRID]) -> f32 {
        if self.bound_db + output <= CEILING_DB {
            return output;
        }
        let curve = *self
            .curve_db
            .get_or_insert_with(|| curve_peak_db(slots, grid));
        output.min(CEILING_DB - curve)
    }
}

/// One slot: what it plays now, where it glides to, and its sections.
#[derive(Clone, Copy, Debug)]
struct Slot {
    kind: Kind,
    now: Setting,
    /// On fade, `0..=1`.
    fade: f32,
    designed: Option<Setting>,
    coefs: [matched::Coefs; 4],
    /// Per channel.
    state: [[matched::Section; 4]; 2],
    /// The detector: the band's shape on the input mid, its envelope, and
    /// the dynamic gain it sets, in dB.
    detector: Svf,
    envelope: f32,
    dynamic: f32,
    /// Each playing section's loudest point as `φ1`, and the slot's
    /// loudest squared gain at most: the product of theirs.
    peaks: [f64; 4],
    peak: f64,
}

/// Dyn range and Threshold of band `b`, if it has dynamics.
fn dynamics(p: &[f32], b: usize) -> Option<(f32, f32)> {
    if !DYNAMIC.contains(&b) {
        return None;
    }
    let i = DYN_BASE + 2 * (b - DYNAMIC.start());
    Some((p[i].clamp(-RANGE_DB, RANGE_DB), p[i + 1].clamp(-60.0, 0.0)))
}

/// The dynamic gain for a detector level over the threshold, dB: a 6 dB
/// soft knee, then 1 dB per [`RATIO`] dB over, up to the Dyn range.
pub fn dynamic_db(level_db: f32, threshold: f32, range: f32) -> f32 {
    let over = level_db - threshold;
    let half = 0.5 * KNEE_DB;
    let effective = if over <= -half {
        0.0
    } else if over < half {
        (over + half) * (over + half) / (2.0 * KNEE_DB)
    } else {
        over
    };
    let moved = (effective / RATIO).min(range.abs());
    if range < 0.0 { -moved } else { moved }
}

impl Slot {
    fn new(kind: Kind) -> Self {
        let now = Setting {
            freq: 1_000.0,
            amount: 0.0,
            q: 1.0,
            sections: 1,
        };
        Self {
            kind,
            now,
            fade: 0.0,
            designed: None,
            coefs: [matched::Coefs::FLAT; 4],
            state: [[matched::Section::default(); 4]; 2],
            detector: Svf::default(),
            envelope: 0.0,
            dynamic: 0.0,
            peaks: [0.0; 4],
            peak: 1.0,
        }
    }

    /// Sections the slot plays now: none while it is out of the way.
    fn sections(&self) -> usize {
        self.designed
            .filter(Setting::active)
            .map_or(0, |playing| self.kind.sections(&playing))
    }

    /// Squared gain at `φ1` as the slot plays (at most, while a cut fades).
    fn power(&self, phi: f64) -> f64 {
        let n = self.sections();
        let power = self.coefs[..n].iter().map(|c| c.power(phi)).product();
        self.blend(power)
    }

    /// A fading cut plays `x + m(y − x)`, whose gain is at most
    /// `(1 − m) + m·|H|`; anything else plays its sections.
    fn blend(&self, power: f64) -> f64 {
        match self.designed {
            Some(s) if matches!(self.kind, Kind::LowCut | Kind::HighCut) && s.amount < 1.0 => {
                let m = f64::from(s.amount);
                let gain = (1.0 - m) + m * math::sqrt_f64(power);
                gain * gain
            }
            _ => power,
        }
    }

    /// Finds each section's loudest point after a redesign.
    fn measure(&mut self) {
        let n = self.sections();
        let mut peak = 1.0;
        for (at, c) in self.peaks.iter_mut().zip(&self.coefs[..n]) {
            let (phi, power) = c.peak();
            *at = phi;
            peak *= power;
        }
        self.peak = if n == 0 { 1.0 } else { self.blend(peak) };
    }

    /// Listens to one input sample (the mid) through the band's shape.
    #[inline]
    fn listen(&mut self, mid: f32, attack: f32, release: f32) {
        let o = self.detector.process(mid);
        let heard = math::abs(match self.kind {
            Kind::LowShelf => o.low,
            Kind::HighShelf => o.high,
            // The band output at unity gain in the middle.
            _ => o.band / self.now.q,
        });
        let k = if heard > self.envelope {
            attack
        } else {
            release
        };
        self.envelope += k * (heard - self.envelope);
        if self.envelope < 1.0e-12 {
            self.envelope = 0.0;
        }
    }

    /// What the filter plays: the glide position plus the dynamic gain,
    /// with the On fade applied.
    fn playing(&self) -> Setting {
        let amount = match self.kind {
            Kind::LowCut | Kind::HighCut => self.fade,
            _ => (self.now.amount + self.dynamic) * self.fade,
        };
        Setting { amount, ..self.now }
    }

    /// Glides one chunk towards the target (or jumps there), then redesigns
    /// if what it plays changed, and says whether it did.
    fn step(&mut self, target: Setting, on: f32, k: Option<f32>, sample_rate: f32) -> bool {
        let glide = |now: f32, to: f32, log: bool| match k {
            None => to,
            Some(k) => {
                let next = if log {
                    math::exp2(libm::log2f(now) + k * (libm::log2f(to) - libm::log2f(now)))
                } else {
                    now + k * (to - now)
                };
                if (next - to).abs() <= 1e-4 * to.abs().max(1e-3) {
                    to
                } else {
                    next
                }
            }
        };
        self.now = Setting {
            freq: glide(self.now.freq, target.freq, true),
            amount: glide(self.now.amount, target.amount, false),
            q: glide(self.now.q, target.q, true),
            sections: target.sections,
        };
        self.fade = glide(self.fade, on, false);
        let playing = self.playing();
        if self.designed == Some(playing) {
            return false;
        }
        if !playing.active() {
            self.clear();
        }
        self.coefs = design(self.kind, &playing, sample_rate);
        self.designed = Some(playing);
        self.measure();
        true
    }

    fn clear(&mut self) {
        self.state
            .iter_mut()
            .flatten()
            .for_each(matched::Section::reset);
    }

    #[inline]
    fn tick(&mut self, x: [f32; 2]) -> [f32; 2] {
        let Some(playing) = self.designed.filter(Setting::active) else {
            return x;
        };
        let n = self.kind.sections(&playing);
        let mut y = x;
        for (side, state) in y.iter_mut().zip(&mut self.state) {
            for (section, coefs) in state[..n].iter_mut().zip(&self.coefs[..n]) {
                *side = section.tick(*side, coefs);
            }
        }
        if matches!(self.kind, Kind::LowCut | Kind::HighCut) && playing.amount < 1.0 {
            // Fading a cut in or out: blend with the dry signal.
            let m = playing.amount;
            y = [x[0] + m * (y[0] - x[0]), x[1] + m * (y[1] - x[1])];
        }
        y
    }
}

/// The equalizer.
#[derive(Debug)]
pub struct Eq {
    sample_rate: f32,
    slots: [Slot; BANDS],
    output: Smoother,
    ceiling: Ceiling,
    grid: [f64; GRID],
    /// Glide factor per chunk.
    k: f32,
    /// Detector attack and release factors per sample.
    attack: f32,
    release: f32,
}

impl Default for Eq {
    fn default() -> Self {
        Self::new()
    }
}

impl Eq {
    /// An EQ at default params (every band off).
    pub fn new() -> Self {
        let mut eq = Self {
            sample_rate: 48_000.0,
            slots: KINDS.map(Slot::new),
            output: Smoother::new(PARAMS[OUTPUT].smoothing, 0.0, 48_000.0),
            ceiling: Ceiling {
                bound_db: 0.0,
                curve_db: None,
            },
            grid: [0.0; GRID],
            k: 0.0,
            attack: 0.0,
            release: 0.0,
        };
        eq.prepare(&PrepareContext {
            sample_rate: 48_000.0,
            max_block: 128,
        });
        eq.reset(&PARAMS.map(|p| p.default));
        eq
    }
}

impl Module for Eq {
    fn descriptor(&self) -> &'static ModuleDescriptor {
        &DESCRIPTOR
    }

    fn prepare(&mut self, ctx: &PrepareContext) {
        self.sample_rate = ctx.sample_rate;
        self.output = Smoother::new(PARAMS[OUTPUT].smoothing, 0.0, ctx.sample_rate);
        self.grid = grid(ctx.sample_rate);
        self.ceiling.curve_db = None;
        self.k = 1.0 - math::exp(-(CHUNK as f32) / (GLIDE_S * ctx.sample_rate));
        let per_sample = |ms: f32| 1.0 - math::exp(-1.0 / (ms * 1.0e-3 * ctx.sample_rate));
        (self.attack, self.release) = (per_sample(ATTACK_MS), per_sample(RELEASE_MS));
    }

    fn reset(&mut self, params: &[f32]) {
        self.slots = settled(params, self.sample_rate);
        self.ceiling = Ceiling::new(&self.slots);
        let level = self.ceiling.level(params[OUTPUT], &self.slots, &self.grid);
        self.output.reset(level);
    }

    fn process(&mut self, ctx: &mut ProcessContext<'_, '_>) {
        let p = ctx.params;
        let level = self.ceiling.level(p[OUTPUT], &self.slots, &self.grid);
        self.output.set_target(level);
        let targets: [(Setting, f32); BANDS] = core::array::from_fn(|b| target(p, b));
        // Which bands listen: on, with a Dyn range.
        let dynamics: [Option<(f32, f32)>; BANDS] = core::array::from_fn(|b| {
            dynamics(p, b).filter(|&(range, _)| range != 0.0 && targets[b].1 > 0.0)
        });
        let inp = ctx.inputs;
        let [out_l, out_r] = ctx.outputs else {
            return;
        };
        let frame = ctx.transport.frame;
        for i in 0..ctx.frames {
            if (frame + i as u64).is_multiple_of(CHUNK) {
                let mut moved = false;
                for ((slot, (t, on)), d) in self.slots.iter_mut().zip(&targets).zip(&dynamics) {
                    slot.dynamic = match d {
                        Some((range, threshold)) => {
                            let level = math::gain_to_db(slot.envelope.max(1.0e-9));
                            dynamic_db(level, *threshold, *range)
                        }
                        None => 0.0,
                    };
                    moved |= slot.step(*t, *on, Some(self.k), self.sample_rate);
                    if d.is_some() {
                        let shape = match slot.kind {
                            Kind::Bell => slot.now.q,
                            _ => core::f32::consts::FRAC_1_SQRT_2,
                        };
                        slot.detector.set(slot.now.freq, shape, self.sample_rate);
                    }
                }
                if moved {
                    self.ceiling = Ceiling::new(&self.slots);
                    let level = self.ceiling.level(p[OUTPUT], &self.slots, &self.grid);
                    self.output.set_target(level);
                }
            }
            let mut y = [inp[0][i], inp[1][i]];
            let mid = 0.5 * (y[0] + y[1]);
            for (slot, d) in self.slots.iter_mut().zip(&dynamics) {
                if d.is_some() {
                    slot.listen(mid, self.attack, self.release);
                } else if slot.envelope != 0.0 {
                    (slot.envelope, slot.dynamic) = (0.0, 0.0);
                    slot.detector.reset();
                }
            }
            for slot in &mut self.slots {
                y = slot.tick(y);
            }
            let out = self.output.tick();
            if out != 0.0 {
                let g = math::db_to_gain(out);
                y = [y[0] * g, y[1] * g];
            }
            out_l[i] = y[0];
            out_r[i] = y[1];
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

    fn defaults() -> Vec<f32> {
        PARAMS.iter().map(|p| p.default).collect()
    }

    fn index(id: &str) -> usize {
        DESCRIPTOR.param_index(id).unwrap()
    }

    fn sine(f: f32, n: usize) -> Vec<f32> {
        (0..n)
            .map(|i| 0.25 * math::sin(core::f32::consts::TAU * f * i as f32 / SR))
            .collect()
    }

    fn run(params: &[f32], input: &[f32], block: usize) -> Vec<f32> {
        let mut eq = Eq::new();
        eq.prepare(&PrepareContext {
            sample_rate: SR,
            max_block: block,
        });
        eq.reset(params);
        let mut out = Vec::new();
        let mut queue = confu_sdk::EventQueue::new();
        for (n, chunk) in input.chunks(block).enumerate() {
            let (mut l, mut r) = (vec![0.0; chunk.len()], vec![0.0; chunk.len()]);
            let transport = Transport {
                frame: (n * block) as u64,
                ..Transport::default()
            };
            eq.process(&mut ProcessContext {
                frames: chunk.len(),
                params,
                events: &[],
                events_out: &mut queue,
                transport: &transport,
                connected_inputs: 0b11,
                inputs: &[chunk, chunk],
                outputs: &mut [&mut l, &mut r],
            });
            out.extend_from_slice(&l);
        }
        out
    }

    fn peak(v: &[f32]) -> f32 {
        v.iter().fold(0.0f32, |m, x| m.max(x.abs()))
    }

    #[test]
    fn every_band_off_passes_bit_exact() {
        let input = sine(997.0, 9_600);
        assert_eq!(run(&defaults(), &input, 128), input);
        // A band on at 0 dB is flat too.
        let mut p = defaults();
        p[index("b4_on")] = 1.0;
        assert_eq!(run(&p, &input, 128), input);
    }

    #[test]
    fn the_sound_follows_the_drawn_curve() {
        let mut p = defaults();
        p[index("b4_on")] = 1.0;
        p[index("b4_freq")] = 1_000.0;
        p[index("b4_gain")] = 9.0;
        p[index("b1_on")] = 1.0;
        p[index("b1_freq")] = 120.0;
        p[index("b7_on")] = 1.0;
        p[index("b7_gain")] = -6.0;
        for f in [60.0, 997.0, 12_000.0] {
            let out = run(&p, &sine(f, 48_000), 128);
            // RMS, not peak: at 12 kHz there are only four samples a cycle.
            let rms = |v: &[f32]| (v.iter().map(|x| x * x).sum::<f32>() / v.len() as f32).sqrt();
            let input = sine(f, 48_000);
            let measured = 20.0 * math::log10(rms(&out[24_000..]) / rms(&input[24_000..]));
            let drawn = response_db(&p, f, SR);
            assert!(
                (measured - drawn).abs() < 0.1,
                "{f} Hz: measured {measured:.2} dB, curve {drawn:.2} dB"
            );
        }
    }

    #[test]
    fn cuts_steepen_with_the_slope() {
        let mut p = defaults();
        p[index("b8_on")] = 1.0;
        p[index("b8_freq")] = 1_000.0;
        let octave = |p: &[f32]| response_db(p, 2_000.0, SR) - response_db(p, 4_000.0, SR);
        for (slope, want) in [(0.0, 12.0), (1.0, 24.0), (2.0, 48.0)] {
            p[index("b8_slope")] = slope;
            assert!((octave(&p) - want).abs() < 2.0, "{want}: {}", octave(&p));
            // Butterworth: -3 dB at the corner at every slope.
            assert!((response_db(&p, 1_000.0, SR) + 3.01).abs() < 0.1);
        }
    }

    #[test]
    fn the_render_is_the_same_at_any_block_size_while_bands_glide() {
        let mut p = defaults();
        p[index("b3_on")] = 1.0;
        p[index("b3_gain")] = 12.0;
        p[index("b1_on")] = 1.0;
        let input = sine(250.0, 20_000);
        assert_eq!(run(&p, &input, 128), run(&p, &input, 37));
    }

    #[test]
    fn switching_a_band_on_fades_in_without_a_click() {
        // Engage a +18 dB bell mid-tone: the jump between samples stays small.
        let mut eq = Eq::new();
        let mut p = defaults();
        eq.reset(&p);
        let input = sine(997.0, 9_600);
        let mut queue = confu_sdk::EventQueue::new();
        let mut out = Vec::new();
        for (n, chunk) in input.chunks(128).enumerate() {
            if n == 20 {
                p[index("b4_on")] = 1.0;
                p[index("b4_freq")] = 1_000.0;
                p[index("b4_gain")] = 18.0;
            }
            let (mut l, mut r) = (vec![0.0; chunk.len()], vec![0.0; chunk.len()]);
            let transport = Transport {
                frame: (n * 128) as u64,
                ..Transport::default()
            };
            eq.process(&mut ProcessContext {
                frames: chunk.len(),
                params: &p,
                events: &[],
                events_out: &mut queue,
                transport: &transport,
                connected_inputs: 0b11,
                inputs: &[chunk, chunk],
                outputs: &mut [&mut l, &mut r],
            });
            out.extend_from_slice(&l);
        }
        let step = out
            .windows(2)
            .fold(0.0f32, |m, w| m.max((w[1] - w[0]).abs()));
        // A 997 Hz sine at +18 dB moves at most ~0.26 per sample.
        assert!(step < 0.3, "{step}");
        assert!(
            peak(&out[8_000..]) > 1.9,
            "the bell is in: {}",
            peak(&out[8_000..])
        );
    }

    fn rms(v: &[f32]) -> f32 {
        (v.iter().map(|x| x * x).sum::<f32>() / v.len() as f32).sqrt()
    }

    fn tone(f: f32, amplitude: f32, n: usize) -> Vec<f32> {
        (0..n)
            .map(|i| amplitude * math::sin(core::f32::consts::TAU * f * i as f32 / SR))
            .collect()
    }

    /// Band 5 at 2.5 kHz, on and flat, with a Dyn range and a −30 dB threshold.
    fn dynamic_bell(range: f32) -> Vec<f32> {
        let mut p = defaults();
        p[index("b5_on")] = 1.0;
        p[index("b5_freq")] = 2_500.0;
        p[index("b5_q")] = 2.0;
        p[index("b5_dyn")] = range;
        p[index("b5_thresh")] = -30.0;
        p
    }

    fn gain_db(p: &[f32], f: f32, amplitude: f32) -> f32 {
        let input = tone(f, amplitude, 24_000);
        let out = run(p, &input, 128);
        20.0 * math::log10(rms(&out[12_000..]) / rms(&input[12_000..]))
    }

    #[test]
    fn the_knee_moves_a_band_one_db_per_two_over_up_to_the_range() {
        assert_eq!(dynamic_db(-40.0, -30.0, -12.0), 0.0);
        assert!((dynamic_db(-10.0, -30.0, -12.0) + 10.0).abs() < 1e-5);
        assert!((dynamic_db(0.0, -30.0, -12.0) + 12.0).abs() < 1e-5);
        assert!((dynamic_db(-10.0, -30.0, 6.0) - 6.0).abs() < 1e-5);
        // Continuous through the knee.
        let at = |o: f32| dynamic_db(-30.0 + o, -30.0, -24.0);
        assert!((at(3.0) - at(2.999)).abs() < 1e-3 && at(-3.0) == 0.0);
    }

    #[test]
    fn a_quiet_band_is_untouched_and_dyn_zero_is_the_static_eq() {
        // −46 dBFS at 2.5 kHz: under the threshold, bit-exact.
        let input = tone(2_500.0, 0.005, 9_600);
        assert_eq!(run(&dynamic_bell(-12.0), &input, 128), input);
        let mut p = dynamic_bell(0.0);
        p[index("b5_gain")] = 6.0;
        let mut static_eq = defaults();
        static_eq[index("b5_on")] = 1.0;
        static_eq[index("b5_freq")] = 2_500.0;
        static_eq[index("b5_q")] = 2.0;
        static_eq[index("b5_gain")] = 6.0;
        let input = tone(2_500.0, 0.5, 9_600);
        assert_eq!(run(&p, &input, 128), run(&static_eq, &input, 128));
    }

    #[test]
    fn a_loud_band_is_cut_only_while_it_rings_and_lifted_when_asked() {
        // −6 dBFS: 24 dB over, so −12 dB (the range) or +6 (the range).
        let cut = gain_db(&dynamic_bell(-12.0), 2_500.0, 0.5);
        assert!((cut + 12.0).abs() < 1.0, "cut {cut} dB");
        let lift = gain_db(&dynamic_bell(6.0), 2_500.0, 0.5);
        assert!((lift - 6.0).abs() < 1.0, "lift {lift} dB");
        // −18 dBFS: 12 dB over, so about −6.
        let half = gain_db(&dynamic_bell(-12.0), 2_500.0, 0.125);
        assert!((half + 6.0).abs() < 1.0, "half {half} dB");
        // A loud bass note does not trip the 2.5 kHz band.
        let bass = gain_db(&dynamic_bell(-12.0), 100.0, 0.5);
        assert!(bass.abs() < 0.2, "bass {bass} dB");
    }

    #[test]
    fn dynamic_bands_render_the_same_at_any_block_size() {
        let mut input = tone(2_500.0, 0.5, 20_000);
        for (i, x) in input.iter_mut().enumerate() {
            // A swell, so the band moves.
            *x *= (i as f32 / 20_000.0).min(1.0);
        }
        let p = dynamic_bell(-12.0);
        assert_eq!(run(&p, &input, 128), run(&p, &input, 37));
    }

    fn set(p: &mut [f32], band: usize, what: &str, value: f32) {
        p[index(&std::format!("b{band}_{what}"))] = value;
    }

    /// The stacked curve with no ceiling, Output aside, dB.
    fn uncapped(p: &[f32], f: f32) -> f32 {
        let phi = matched::phi(f64::from(f), f64::from(SR));
        let power: f64 = settled(p, SR).iter().map(|s| s.power(phi)).product();
        math::power_to_db(power) as f32
    }

    fn log_scan(n: usize) -> impl Iterator<Item = f32> {
        (0..n).map(move |i| 20.0 * math::pow(1_200.0, i as f32 / (n - 1) as f32))
    }

    /// Every bell and both shelves lifting 1 kHz by +24 dB, and Output at
    /// +24: about 160 dB, were there no ceiling.
    fn stacked() -> Vec<f32> {
        let mut p = defaults();
        for band in 2..=7 {
            set(&mut p, band, "on", 1.0);
            set(&mut p, band, "gain", 24.0);
        }
        for band in 3..=6 {
            set(&mut p, band, "freq", 1_000.0);
            set(&mut p, band, "q", 1.0);
        }
        set(&mut p, 2, "freq", 4_000.0);
        set(&mut p, 7, "freq", 250.0);
        p[OUTPUT] = 24.0;
        p
    }

    #[test]
    fn stacked_boosts_stop_at_the_ceiling_and_keep_their_shape() {
        let p = stacked();
        assert!(uncapped(&p, 1_000.0) + p[OUTPUT] > 150.0);
        let drawn = log_scan(4_000)
            .map(|f| response_db(&p, f, SR))
            .fold(f32::MIN, f32::max);
        assert!((drawn - CEILING_DB).abs() < 0.05, "drawn peak {drawn} dB");
        // Output came down; the bands did not.
        for (a, b) in [(1_000.0, 100.0), (1_000.0, 12_000.0), (300.0, 3_000.0)] {
            let drawn = response_db(&p, a, SR) - response_db(&p, b, SR);
            let shape = uncapped(&p, a) - uncapped(&p, b);
            assert!(
                (drawn - shape).abs() < 1e-3,
                "{a}/{b} Hz: {drawn} vs {shape}"
            );
        }
        let heard = gain_db(&p, 1_000.0, 1e-4);
        let want = response_db(&p, 1_000.0, SR);
        assert!((heard - want).abs() < 0.2, "heard {heard} dB, drawn {want}");
    }

    #[test]
    fn settings_under_the_ceiling_get_exactly_their_output() {
        let mut one = defaults();
        set(&mut one, 4, "on", 1.0);
        set(&mut one, 4, "gain", 24.0);
        one[OUTPUT] = 23.9;
        // Four +15 dB bells apart: their bound passes the ceiling, the
        // curve does not, so the search runs and finds nothing to do.
        let mut apart = defaults();
        for (band, f) in [(3, 100.0), (4, 500.0), (5, 2_000.0), (6, 8_000.0)] {
            set(&mut apart, band, "on", 1.0);
            set(&mut apart, band, "gain", 15.0);
            set(&mut apart, band, "freq", f);
            set(&mut apart, band, "q", 2.0);
        }
        apart[OUTPUT] = 20.0;
        let grid = grid(SR);
        for (p, searched) in [(&one, false), (&apart, true)] {
            let slots = settled(p, SR);
            let mut ceiling = Ceiling::new(&slots);
            assert_eq!(
                ceiling.level(p[OUTPUT], &slots, &grid).to_bits(),
                p[OUTPUT].to_bits()
            );
            assert_eq!(ceiling.curve_db.is_some(), searched);
        }
    }

    /// Two bells at 2.5 kHz at +24 dB, each with +24 dB of Dyn.
    fn stacked_dynamic() -> Vec<f32> {
        let mut p = defaults();
        for band in [4, 5] {
            set(&mut p, band, "on", 1.0);
            set(&mut p, band, "freq", 2_500.0);
            set(&mut p, band, "q", 2.0);
            set(&mut p, band, "gain", 24.0);
            set(&mut p, band, "dyn", 24.0);
            set(&mut p, band, "thresh", -30.0);
        }
        p
    }

    #[test]
    fn a_dynamic_lift_stops_at_the_ceiling() {
        // −6 dBFS: 24 dB over, so each band would lift another 12.
        let heard = gain_db(&stacked_dynamic(), 2_500.0, 0.5);
        assert!((heard - CEILING_DB).abs() < 0.5, "heard {heard} dB");
    }

    #[test]
    fn the_ceiling_renders_the_same_at_any_block_size() {
        let mut input = tone(2_500.0, 0.5, 20_000);
        for (i, x) in input.iter_mut().enumerate() {
            *x *= (i as f32 / 20_000.0).min(1.0);
        }
        let p = stacked_dynamic();
        let reference = run(&p, &input, 128);
        for block in [1, 37] {
            assert_eq!(run(&p, &input, block), reference, "block {block}");
        }
    }

    #[test]
    fn the_search_finds_the_stacked_peak() {
        let grid = grid(SR);
        let mut worst = 0.0_f32;
        for seed in 0..100u64 {
            let mut p = defaults();
            for band in 1..=6 {
                let r = |k: u64| {
                    (confu_dsp::noise::counter(seed, 10 * band as u64 + k) % 10_000) as f32
                        / 10_000.0
                };
                set(&mut p, band + 1, "on", 1.0);
                set(&mut p, band + 1, "freq", 200.0 * math::pow(10.0, r(0)));
                set(&mut p, band + 1, "q", 0.3 * math::pow(60.0, r(1)));
                set(&mut p, band + 1, "gain", 24.0 * r(2));
            }
            let slots = settled(&p, SR);
            let found = curve_peak_db(&slots, &grid);
            let scanned = log_scan(20_000)
                .map(|f| uncapped(&p, f))
                .fold(f32::MIN, f32::max);
            // The search only reads the curve, so it can top the scan only
            // by what falls between the scan's points.
            assert!(
                found <= scanned + 0.01,
                "seed {seed}: {found} above {scanned}"
            );
            worst = worst.max(scanned - found);
        }
        assert!(worst < 0.1, "worst shortfall {worst} dB");
    }
}
