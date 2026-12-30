//! Static descriptions of modules, params and ports.

/// What role a module plays. Used for grouping in the UI and for routing
/// defaults.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum ModuleKind {
    /// Turns events into sound.
    Instrument,
    /// Processes audio.
    Effect,
    /// Emits events.
    Sequencer,
    /// Combines channels.
    Mixer,
    /// Moves other modules' params: writes control outputs, no audio.
    Modulator,
    /// Anything else.
    Utility,
}

impl ModuleKind {
    /// Stable lowercase name for serialization.
    pub const fn as_str(self) -> &'static str {
        match self {
            Self::Instrument => "instrument",
            Self::Effect => "effect",
            Self::Sequencer => "sequencer",
            Self::Mixer => "mixer",
            Self::Modulator => "modulator",
            Self::Utility => "utility",
        }
    }
}

/// The unit a param value is expressed in. Values are always stored in this
/// unit, never normalized.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum Unit {
    /// Unitless.
    None,
    /// Hertz.
    Hz,
    /// Decibels.
    Db,
    /// Milliseconds.
    Ms,
    /// Semitones.
    Semitones,
    /// A fraction `0.0..=1.0`, displayed as a percentage.
    Percent,
    /// What a MIDI control is sent, `0..=127`; below zero, nothing is.
    Midi,
}

impl Unit {
    /// Stable lowercase name for serialization.
    pub const fn as_str(self) -> &'static str {
        match self {
            Self::None => "none",
            Self::Hz => "hz",
            Self::Db => "db",
            Self::Ms => "ms",
            Self::Semitones => "semitones",
            Self::Percent => "percent",
            Self::Midi => "midi",
        }
    }
}

/// How a control's travel maps onto the param range.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum Curve {
    /// Even spacing.
    Linear,
    /// Even spacing in ratio (octaves, decades). Requires `min > 0`.
    Exponential,
    /// `n` discrete positions from `min` to `max` inclusive (`n >= 2`).
    Stepped(u16),
    /// A console fader: travel follows [`FADER_LAW`], fine near unity and
    /// coarse toward the bottom, where the fader is off. A dB param spans
    /// exactly [`FADER_OFF_DB`]`..=+12` with unity at three quarters of the
    /// travel; a linear-gain param (`min` 0) uses the law below unity, so
    /// `max` sits at the top.
    Fader,
    /// `min + (max - min) · travel³`: fine near `min`, for amounts that
    /// start at zero and matter most when small (glide, pre-delay, detune,
    /// vibrato). Half travel is an eighth of the range.
    Cubic,
}

/// The fader law as `(travel, dB)` breakpoints, linear in dB between them:
/// unity at 75 %, then roughly 0.5 dB per percent of travel around it,
/// widening to 1.7 dB per percent near the bottom (a long-throw console
/// scale). Travel 0 is off.
pub const FADER_LAW: [(f32, f32); 8] = [
    (0.0, -60.0),
    (0.06, -50.0),
    (0.14, -40.0),
    (0.24, -30.0),
    (0.37, -20.0),
    (0.54, -10.0),
    (0.75, 0.0),
    (1.0, 12.0),
];

/// The bottom of a fader: a dB param at or below this is silent.
pub const FADER_OFF_DB: f32 = -60.0;

/// Fader travel where the law sits at unity.
const FADER_UNITY: f32 = 0.75;

/// dB at a fader position `0..=1`.
pub fn fader_db(travel: f32) -> f32 {
    let t = travel.clamp(0.0, 1.0);
    let i = FADER_LAW[1..]
        .iter()
        .position(|&(x, _)| t <= x)
        .unwrap_or(FADER_LAW.len() - 2);
    let ((x0, y0), (x1, y1)) = (FADER_LAW[i], FADER_LAW[i + 1]);
    y0 + (t - x0) / (x1 - x0) * (y1 - y0)
}

/// Fader position for `db` (the inverse of [`fader_db`]).
pub fn fader_travel(db: f32) -> f32 {
    let d = db.clamp(FADER_OFF_DB, FADER_LAW[FADER_LAW.len() - 1].1);
    let i = FADER_LAW[1..]
        .iter()
        .position(|&(_, y)| d <= y)
        .unwrap_or(FADER_LAW.len() - 2);
    let ((x0, y0), (x1, y1)) = (FADER_LAW[i], FADER_LAW[i + 1]);
    x0 + (d - y0) / (y1 - y0) * (x1 - x0)
}

/// Linear gain of a fader dB value: [`FADER_OFF_DB`] and below are silence.
pub fn fader_gain(db: f32) -> f32 {
    if db <= FADER_OFF_DB {
        0.0
    } else {
        confu_dsp::math::db_to_gain(db)
    }
}

/// What flows through a port.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum PortKind {
    /// Audio, ±1.0 nominal.
    Audio,
    /// Control signal, `0..1` or `-1..1`.
    Control,
}

impl PortKind {
    /// Stable lowercase name for serialization.
    pub const fn as_str(self) -> &'static str {
        match self {
            Self::Audio => "audio",
            Self::Control => "control",
        }
    }
}

/// One port.
#[derive(Clone, Copy, Debug, PartialEq)]
pub struct PortDescriptor {
    /// Stable within the module.
    pub id: &'static str,
    /// Display name.
    pub name: &'static str,
    /// Signal type.
    pub kind: PortKind,
    /// Channel count (1 mono, 2 stereo).
    pub channels: u8,
}

/// One param.
#[derive(Clone, Copy, Debug, PartialEq)]
pub struct ParamDescriptor {
    /// Stable within the module. Renaming it breaks saved documents.
    pub id: &'static str,
    /// Display name.
    pub name: &'static str,
    /// Unit of the stored value.
    pub unit: Unit,
    /// Lowest value.
    pub min: f32,
    /// Highest value.
    pub max: f32,
    /// Value for a new module.
    pub default: f32,
    /// Control travel mapping.
    pub curve: Curve,
    /// How the module approaches a new value.
    pub smoothing: crate::Smoothing,
    /// Display labels for the positions of a stepped param, lowest first
    /// (one per step), e.g. waveform names. Empty: show the number.
    pub labels: &'static [&'static str],
}

impl ParamDescriptor {
    /// Clamps `value` into range. NaN maps to the default.
    pub fn clamp(&self, value: f32) -> f32 {
        if value.is_nan() {
            self.default
        } else {
            value.clamp(self.min, self.max)
        }
    }

    /// Maps a value to control travel `0.0..=1.0` according to the curve.
    pub fn to_normalized(&self, value: f32) -> f32 {
        let v = self.clamp(value);
        let n = match self.curve {
            Curve::Linear | Curve::Stepped(_) => (v - self.min) / (self.max - self.min),
            Curve::Exponential => libm::logf(v / self.min) / libm::logf(self.max / self.min),
            Curve::Cubic => libm::cbrtf((v - self.min) / (self.max - self.min)),
            Curve::Fader if self.unit == Unit::Db => fader_travel(v),
            Curve::Fader if v <= 0.0 => 0.0,
            Curve::Fader => fader_travel(confu_dsp::math::gain_to_db(v / self.max)) / FADER_UNITY,
        };
        n.clamp(0.0, 1.0)
    }

    /// Maps control travel `0.0..=1.0` to a value according to the curve.
    pub fn from_normalized(&self, normalized: f32) -> f32 {
        let n = normalized.clamp(0.0, 1.0);
        let v = match self.curve {
            Curve::Linear => self.min + n * (self.max - self.min),
            Curve::Exponential => self.min * libm::powf(self.max / self.min, n),
            Curve::Cubic => self.min + n * n * n * (self.max - self.min),
            Curve::Fader if self.unit == Unit::Db => fader_db(n),
            Curve::Fader if n <= 0.0 => 0.0,
            Curve::Fader => self.max * fader_gain(fader_db(n * FADER_UNITY)),
            Curve::Stepped(steps) => {
                let last = f32::from(steps.max(2) - 1);
                self.min + libm::roundf(n * last) / last * (self.max - self.min)
            }
        };
        self.clamp(v)
    }
}

/// The family a block belongs to. On the product surface it is the block's
/// colour (PLAN §1, ADR 0004).
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum Family {
    /// Makes sound: instruments.
    Sound,
    /// Time and patterns: sequencers.
    Time,
    /// Processes sound: effects.
    Effect,
    /// Everything else: mixing, the floor, utilities.
    Utility,
}

impl Family {
    /// Stable lowercase name for serialization.
    pub const fn as_str(self) -> &'static str {
        match self {
            Self::Sound => "sound",
            Self::Time => "time",
            Self::Effect => "effect",
            Self::Utility => "utility",
        }
    }
}

/// The shape of a block's notch, which is the kind of signal crossing it.
/// Two blocks interlock when the upper block's bottom notch is the lower
/// block's top notch.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum Notch {
    /// Square: rhythm and events (notes, locks).
    Events,
    /// Round: audio.
    Sound,
    /// Triangle: modulation (control signals).
    Modulation,
}

impl Notch {
    /// Stable lowercase name for serialization.
    pub const fn as_str(self) -> &'static str {
        match self {
            Self::Events => "events",
            Self::Sound => "sound",
            Self::Modulation => "modulation",
        }
    }
}

/// A named group of params, shown together when a block is opened.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub struct Page {
    /// Display name.
    pub name: &'static str,
    /// Param ids, in display order.
    pub params: &'static [&'static str],
}

/// How a module appears as a block: what it looks like, what it fits, and
/// which controls it puts forward.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub struct Block {
    /// Colour family.
    pub family: Family,
    /// Top notch: what the block takes from the block above. `None` for a
    /// block that starts a tower (a sequencer).
    pub input: Option<Notch>,
    /// Bottom notch: what the block hands to the block below. `None` for a
    /// block that ends a chain.
    pub output: Option<Notch>,
    /// The big controls shown on a tap, in order (param ids, at most 8).
    pub controls: &'static [&'static str],
    /// Every param, grouped into pages, shown when the block is opened.
    /// Together the pages list each param exactly once.
    pub pages: &'static [Page],
}

/// Whether `lower` can stand directly under `upper`: the upper block's
/// bottom notch is the lower block's top notch. The one rule the drawing,
/// the snapping and the document commands share.
pub fn fits(upper: &ModuleDescriptor, lower: &ModuleDescriptor) -> bool {
    upper.block.output.is_some() && upper.block.output == lower.block.input
}

/// A module type.
#[derive(Debug)]
pub struct ModuleDescriptor {
    /// Stable, namespaced id, e.g. `confu.osc`.
    pub id: &'static str,
    /// Display name.
    pub name: &'static str,
    /// Bumped whenever params or ports change; document migrations key on it.
    pub version: u16,
    /// Role.
    pub kind: ModuleKind,
    /// Params, in the order `ProcessContext::params` delivers them.
    pub params: &'static [ParamDescriptor],
    /// Input ports, in order.
    pub inputs: &'static [PortDescriptor],
    /// Output ports, in order.
    pub outputs: &'static [PortDescriptor],
    /// How the module appears as a block.
    pub block: Block,
}

impl ModuleDescriptor {
    /// Index of the param with this id.
    pub fn param_index(&self, id: &str) -> Option<usize> {
        self.params.iter().position(|p| p.id == id)
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    const FREQ: ParamDescriptor = ParamDescriptor {
        id: "freq",
        name: "Frequency",
        unit: Unit::Hz,
        min: 20.0,
        max: 20_000.0,
        default: 440.0,
        curve: Curve::Exponential,
        smoothing: crate::Smoothing::Exponential { ms: 20.0 },
        labels: &[],
    };

    #[test]
    fn clamp_handles_range_and_nan() {
        assert_eq!(FREQ.clamp(5.0), 20.0);
        assert_eq!(FREQ.clamp(1.0e9), 20_000.0);
        assert_eq!(FREQ.clamp(f32::NAN), 440.0);
    }

    #[test]
    fn exponential_midpoint_is_the_geometric_mean() {
        let mid = FREQ.from_normalized(0.5);
        assert!((mid - 632.455_5).abs() < 0.01, "{mid}");
    }

    #[test]
    fn normalized_round_trips() {
        for value in [20.0, 55.0, 440.0, 1_234.5, 20_000.0] {
            let back = FREQ.from_normalized(FREQ.to_normalized(value));
            assert!((back - value).abs() / value < 1.0e-4, "{value} -> {back}");
        }
    }

    #[test]
    fn the_fader_law_is_a_console_scale() {
        // Unity at three quarters, off at the bottom, +12 at the top.
        assert_eq!(fader_db(0.75), 0.0);
        assert_eq!(fader_db(0.0), FADER_OFF_DB);
        assert_eq!(fader_db(1.0), 12.0);
        assert_eq!(fader_gain(FADER_OFF_DB), 0.0);
        // Finer near unity than near the bottom, and monotonic.
        let slope = |t: f32| (fader_db(t + 0.01) - fader_db(t)) / 0.01;
        assert!(slope(0.7) < slope(0.3) && slope(0.3) < slope(0.02));
        let mut last = f32::MIN;
        for i in 0..=1000 {
            let t = i as f32 / 1000.0;
            let db = fader_db(t);
            assert!(db > last);
            assert!((fader_travel(db) - t).abs() < 1e-5, "{t}");
            last = db;
        }
    }

    #[test]
    fn a_linear_gain_fader_reaches_its_max_at_the_top() {
        let p = ParamDescriptor {
            unit: Unit::Percent,
            min: 0.0,
            max: 1.0,
            default: 1.0,
            curve: Curve::Fader,
            ..FREQ
        };
        assert_eq!(p.from_normalized(0.0), 0.0);
        assert!((p.from_normalized(1.0) - 1.0).abs() < 1e-6);
        for v in [0.01, 0.1, 0.5, 0.9] {
            assert!(
                (p.from_normalized(p.to_normalized(v)) - v).abs() < 1e-4,
                "{v}"
            );
        }
    }

    #[test]
    fn stepped_snaps_to_positions() {
        let mode = ParamDescriptor {
            curve: Curve::Stepped(4),
            min: 0.0,
            max: 3.0,
            default: 0.0,
            ..FREQ
        };
        assert_eq!(mode.from_normalized(0.0), 0.0);
        assert_eq!(mode.from_normalized(0.4), 1.0);
        assert_eq!(mode.from_normalized(0.6), 2.0);
        assert_eq!(mode.from_normalized(1.0), 3.0);
    }
}
