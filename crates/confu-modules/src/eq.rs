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
//! **Part.** A band works on both sides alike, or on the middle or the side
//! of the sound alone: then it filters `(l + r) / 2` or `(l − r) / 2` and
//! adds only the difference it made, so a flat band still passes bit-exact.
//! Its detector hears the same part. Turned while it plays, the band fades
//! out, changes over and fades in.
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

use confu_dsp::{filter::Svf, matched, math, smooth::Smoother, twins::Twins};
use confu_sdk::{Module, ModuleDescriptor, PrepareContext, ProcessContext};

mod params;

pub use params::DESCRIPTOR;
use params::PARAMS;

/// Bands, low to high.
pub const BANDS: usize = 8;
/// Gain range of a band, its Dyn and Output, dB.
pub const RANGE_DB: f32 = 24.0;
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
/// The first of the bands' Part params, after the dynamics.
const PART_BASE: usize = DYN_BASE + 12;
/// The fade under which a band on its way to another part changes over.
const GONE: f32 = 1.0e-4;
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

/// The part of the sound a band works on.
#[derive(Clone, Copy, Debug, Default, PartialEq, Eq)]
enum Part {
    #[default]
    Stereo,
    Mid,
    Side,
}

/// Where a band's knobs put it.
#[derive(Clone, Copy, Debug)]
struct Target {
    setting: Setting,
    /// The On switch as a fade, 0 or 1.
    on: f32,
    part: Part,
}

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

/// Target values of band `b` from params.
fn target(p: &[f32], b: usize) -> Target {
    let base = b * PER_BAND;
    let on = if p[base] >= 0.5 { 1.0 } else { 0.0 };
    let sections = SLOPES[(p[base + 2].max(0.0) + 0.5) as usize % SLOPES.len()];
    let amount = match KINDS[b] {
        Kind::LowCut | Kind::HighCut => 1.0,
        _ => p[base + 2],
    };
    Target {
        setting: Setting {
            freq: p[base + 1].clamp(20.0, 20_000.0),
            amount,
            q: p[base + 3].clamp(0.1, 18.0),
            sections,
        },
        on,
        part: match p[PART_BASE + b] {
            v if v >= 1.5 => Part::Side,
            v if v >= 0.5 => Part::Mid,
            _ => Part::Stereo,
        },
    }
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

/// The curve of the whole EQ at some params, as its pedal draws it: the
/// targets, not a glide in progress, Output and the ceiling included.
#[derive(Clone, Copy, Debug)]
pub struct Response {
    slots: [Slot; BANDS],
    level: f32,
    sample_rate: f64,
}

impl Response {
    /// The curve at `params`.
    pub fn new(params: &[f32], sample_rate: f32) -> Self {
        let slots = settled(params, sample_rate);
        let level = Ceiling::new(&slots).level(params[OUTPUT], &slots, &grid(sample_rate));
        Self {
            slots,
            level,
            sample_rate: f64::from(sample_rate),
        }
    }

    /// Its gain at `freq_hz`, dB, on the middle of the sound.
    pub fn db(&self, freq_hz: f32) -> f32 {
        self.parts_db(freq_hz)[0]
    }

    /// Its gain at `freq_hz`, dB, on the middle and on the side.
    pub fn parts_db(&self, freq_hz: f32) -> [f32; 2] {
        let phi = matched::phi(f64::from(freq_hz), self.sample_rate);
        together(&self.slots, |s| s.power(phi))
            .map(|power| self.level + math::power_to_db(power.max(1e-30)) as f32)
    }
}

/// The slots' squared `gain`s multiplied up, on the middle and on the side:
/// what leaves is never louder than the louder of the two.
fn together(slots: &[Slot; BANDS], gain: impl Fn(&Slot) -> f64) -> [f64; 2] {
    slots.iter().fold([1.0; 2], |[mid, side], slot| {
        let gain = gain(slot);
        match slot.part {
            Part::Stereo => [mid * gain, side * gain],
            Part::Mid => [mid * gain, side],
            Part::Side => [mid, side * gain],
        }
    })
}

/// Every slot at its target, as after a reset.
fn settled(params: &[f32], sample_rate: f32) -> [Slot; BANDS] {
    core::array::from_fn(|b| {
        let mut slot = Slot::new(KINDS[b]);
        slot.step(target(params, b), None, sample_rate);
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
    let curve = |phi: f64| {
        let [mid, side] = together(slots, |s| s.power(phi));
        mid.max(side)
    };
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
        let [mid, side] = together(slots, |s| s.peak);
        Self {
            bound_db: math::power_to_db(mid.max(side)) as f32,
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
    part: Part,
    /// On fade, `0..=1`.
    fade: f32,
    designed: Option<Setting>,
    coefs: [matched::Coefs; 4],
    /// Per channel; a band on one part plays the first alone.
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
            part: Part::Stereo,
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

    /// Listens to one input frame, the side of it or the middle, through the
    /// band's shape.
    #[inline]
    fn listen(&mut self, [mid, side]: [f32; 2], attack: f32, release: f32) {
        let o = self.detector.process(match self.part {
            Part::Side => side,
            _ => mid,
        });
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
    fn step(&mut self, to: Target, k: Option<f32>, sample_rate: f32) -> bool {
        let (target, mut on) = (to.setting, to.on);
        if self.part != to.part {
            if k.is_none() || self.fade < GONE {
                self.part = to.part;
                self.clear();
            } else {
                on = 0.0;
            }
        }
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

    /// Holds no sound; `listens` if its detector does.
    fn is_silent(&self, listens: bool) -> bool {
        let playing = self.sections();
        let silent =
            |side: &[matched::Section; 4]| side[..playing].iter().all(matched::Section::is_silent);
        self.state.iter().all(silent)
            && self.envelope == 0.0
            && (!listens || self.detector.is_silent())
    }

    fn clear(&mut self) {
        self.state
            .iter_mut()
            .flatten()
            .for_each(matched::Section::reset);
    }

    #[inline]
    fn tick(&mut self, x: [f32; 2], twins: bool) -> [f32; 2] {
        let Some(playing) = self.designed.filter(Setting::active) else {
            return x;
        };
        let n = self.kind.sections(&playing);
        let fades = matches!(self.kind, Kind::LowCut | Kind::HighCut) && playing.amount < 1.0;
        if self.part != Part::Stereo {
            return self.tick_part(x, n, if fades { playing.amount } else { 1.0 });
        }
        let mut y = x;
        let sides = if twins { 1 } else { 2 };
        for (side, state) in y[..sides].iter_mut().zip(&mut self.state) {
            for (section, coefs) in state[..n].iter_mut().zip(&self.coefs[..n]) {
                *side = section.tick(*side, coefs);
            }
        }
        if twins {
            y[1] = y[0];
        }
        if fades {
            // Fading a cut in or out: blend with the dry signal.
            let m = playing.amount;
            y = [x[0] + m * (y[0] - x[0]), x[1] + m * (y[1] - x[1])];
        }
        y
    }

    /// Filters one part of the frame through `n` sections, and adds `wet` of
    /// the difference that makes.
    #[inline]
    fn tick_part(&mut self, [l, r]: [f32; 2], n: usize, wet: f32) -> [f32; 2] {
        let to_right = if self.part == Part::Side { -1.0 } else { 1.0 };
        let x = 0.5 * (l + to_right * r);
        let mut y = x;
        for (section, coefs) in self.state[0][..n].iter_mut().zip(&self.coefs[..n]) {
            y = section.tick(y, coefs);
        }
        let made = wet * (y - x);
        [l + made, r + to_right * made]
    }
}

/// The equalizer.
#[derive(Debug)]
pub struct Eq {
    sample_rate: f32,
    slots: [Slot; BANDS],
    twins: Twins,
    output: Smoother,
    /// The output as a gain.
    gain: math::Gain,
    ceiling: Ceiling,
    grid: [f64; GRID],
    /// Glide factor per chunk.
    k: f32,
    /// Detector attack and release factors per sample.
    attack: f32,
    release: f32,
    /// Every band stands where its knobs put it, and is silent.
    rests: bool,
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
            twins: Twins::default(),
            output: Smoother::new(PARAMS[OUTPUT].smoothing, 0.0, 48_000.0),
            gain: math::Gain::default(),
            ceiling: Ceiling {
                bound_db: 0.0,
                curve_db: None,
            },
            grid: [0.0; GRID],
            k: 0.0,
            attack: 0.0,
            release: 0.0,
            rests: false,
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
        self.twins.reset();
        self.ceiling = Ceiling::new(&self.slots);
        let level = self.ceiling.level(params[OUTPUT], &self.slots, &self.grid);
        self.output.reset(level);
    }

    fn process(&mut self, ctx: &mut ProcessContext<'_, '_>) {
        let p = ctx.params;
        let level = self.ceiling.level(p[OUTPUT], &self.slots, &self.grid);
        self.output.set_target(level);
        let targets: [Target; BANDS] = core::array::from_fn(|b| target(p, b));
        // Which bands listen: on, with a Dyn range.
        let dynamics: [Option<(f32, f32)>; BANDS] = core::array::from_fn(|b| {
            dynamics(p, b).filter(|&(range, _)| range != 0.0 && targets[b].on > 0.0)
        });
        let inp = ctx.inputs;
        let [out_l, out_r] = ctx.outputs else {
            return;
        };
        let frame = ctx.transport.frame;
        // Whether the block's last step left every band on its target.
        let mut stands = false;
        let twins = self
            .twins
            .hold(&inp[0][..ctx.frames], &inp[1][..ctx.frames]);
        for i in 0..ctx.frames {
            if (frame + i as u64).is_multiple_of(CHUNK) {
                let mut moved = false;
                for ((slot, to), d) in self.slots.iter_mut().zip(&targets).zip(&dynamics) {
                    slot.dynamic = match d {
                        Some((range, threshold)) => {
                            let level = math::gain_to_db(slot.envelope.max(1.0e-9));
                            dynamic_db(level, *threshold, *range)
                        }
                        None => 0.0,
                    };
                    moved |= slot.step(*to, Some(self.k), self.sample_rate);
                    if d.is_some() {
                        let shape = match slot.kind {
                            Kind::Bell => slot.now.q,
                            _ => core::f32::consts::FRAC_1_SQRT_2,
                        };
                        slot.detector.set(slot.now.freq, shape, self.sample_rate);
                    }
                }
                let arrived = |(slot, to): (&Slot, &Target)| {
                    slot.now == to.setting
                        && slot.fade == to.on
                        && slot.part == to.part
                        && slot.dynamic == 0.0
                };
                stands = !moved && self.slots.iter().zip(&targets).all(arrived);
                if moved {
                    self.ceiling = Ceiling::new(&self.slots);
                    let level = self.ceiling.level(p[OUTPUT], &self.slots, &self.grid);
                    self.output.set_target(level);
                }
            }
            let mut y = [inp[0][i], inp[1][i]];
            let heard = [0.5 * (y[0] + y[1]), 0.5 * (y[0] - y[1])];
            for (slot, d) in self.slots.iter_mut().zip(&dynamics) {
                if d.is_some() {
                    slot.listen(heard, self.attack, self.release);
                } else if slot.envelope != 0.0 {
                    (slot.envelope, slot.dynamic) = (0.0, 0.0);
                    slot.detector.reset();
                }
            }
            for slot in &mut self.slots {
                y = slot.tick(y, twins);
            }
            let out = self.output.tick();
            if out != 0.0 {
                let g = self.gain.of(out);
                y = [y[0] * g, y[1] * g];
            }
            out_l[i] = y[0];
            out_r[i] = y[1];
        }
        if twins {
            let both = |slot: &&mut Slot| slot.part == Part::Stereo;
            for slot in self.slots.iter_mut().filter(both) {
                slot.state[1] = slot.state[0];
            }
        }
        let mut bands = self.slots.iter().zip(&dynamics);
        self.rests = stands && bands.all(|(slot, d)| slot.is_silent(d.is_some()));
    }

    fn at_rest(&self) -> bool {
        self.rests && self.output.settled()
    }
}

#[cfg(test)]
mod parts;
#[cfg(test)]
mod tests;
