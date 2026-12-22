//! A step and when it plays, as [`super::Seq`] holds it.

use super::{CHORD, CHORD_FIELD, LOCKS, MAX_RATCHET};

/// When a step plays.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum Condition {
    /// Every loop.
    Always,
    /// Only while fill is held.
    Fill,
    /// Only while fill is not held.
    NotFill,
    /// Only on the first loop after play or a pattern change.
    First,
    /// On every loop but the first.
    NotFirst,
    /// On loop `a` of every `b` (1-based): `Every { a: 2, b: 4 }` plays on
    /// the 2nd, 6th, 10th… loop.
    Every {
        /// Which loop of the cycle.
        a: u8,
        /// Cycle length, `2..=8`.
        b: u8,
    },
}

impl Condition {
    /// Decodes a condition field: `0` always, `1` fill, `2` not fill,
    /// `3` first, `4` not first, `10·b + a` for loop `a` of every `b`
    /// (`b` in `2..=8`, `a` in `1..=b`). Anything else plays always.
    pub fn from_code(code: f32) -> Self {
        let c = libm::roundf(code) as i32;
        match c {
            1 => Self::Fill,
            2 => Self::NotFill,
            3 => Self::First,
            4 => Self::NotFirst,
            21..=88 => {
                let (b, a) = ((c / 10) as u8, (c % 10) as u8);
                if (2..=8).contains(&b) && (1..=b).contains(&a) {
                    Self::Every { a, b }
                } else {
                    Self::Always
                }
            }
            _ => Self::Always,
        }
    }

    /// The field value for this condition.
    pub fn code(self) -> f32 {
        match self {
            Self::Always => 0.0,
            Self::Fill => 1.0,
            Self::NotFill => 2.0,
            Self::First => 3.0,
            Self::NotFirst => 4.0,
            Self::Every { a, b } => f32::from(10 * b + a),
        }
    }

    /// Whether a step with this condition plays on loop `lap` (0-based).
    pub fn passes(self, lap: u64, fill: bool) -> bool {
        match self {
            Self::Always => true,
            Self::Fill => fill,
            Self::NotFill => !fill,
            Self::First => lap == 0,
            Self::NotFirst => lap > 0,
            Self::Every { a, b } => lap % u64::from(b) == u64::from(a - 1),
        }
    }
}

/// One step.
#[derive(Clone, Copy, Debug, PartialEq)]
pub struct Step {
    /// Octaves relative to C4.
    pub pitch: f32,
    /// `0` = off.
    pub velocity: f32,
    /// Chance to play.
    pub probability: f32,
    /// Offset in steps, `-0.5..=0.5`.
    pub micro: f32,
    /// Gate length in steps.
    pub length: f32,
    /// When it plays.
    pub condition: Condition,
    /// Hits in the step.
    pub ratchet: u32,
    /// `(param, value)` overrides for the receiving module.
    pub locks: [Option<(u16, f32)>; LOCKS],
    /// Extra notes in semitones above (or below) `pitch`; `0` is unused.
    pub chord: [i8; CHORD],
}

/// A step that does not play.
pub(super) const OFF: Step = Step {
    pitch: 0.0,
    velocity: 0.0,
    probability: 1.0,
    micro: 0.0,
    length: 0.5,
    condition: Condition::Always,
    ratchet: 1,
    locks: [None; LOCKS],
    chord: [0; CHORD],
};

impl Step {
    /// The step in up to [`super::FIELDS`] values; missing ones take their
    /// defaults.
    pub(super) fn decode(f: &[f32]) -> Self {
        let get = |i: usize, default: f32| match f.get(i) {
            Some(v) if v.is_finite() => *v,
            _ => default,
        };
        let mut locks = [None; LOCKS];
        for (k, lock) in locks.iter_mut().enumerate() {
            let param = get(7 + 2 * k, -1.0);
            if (0.0..65_536.0).contains(&param) {
                *lock = Some((param as u16, get(8 + 2 * k, 0.0)));
            }
        }
        let mut chord = [0i8; CHORD];
        for (k, note) in chord.iter_mut().enumerate() {
            *note = libm::roundf(get(CHORD_FIELD + k, 0.0)).clamp(-48.0, 48.0) as i8;
        }
        Self {
            chord,
            pitch: get(0, 0.0).clamp(-5.0, 5.0),
            velocity: get(1, 0.0).clamp(0.0, 1.0),
            probability: get(2, 1.0).clamp(0.0, 1.0),
            micro: get(3, 0.0).clamp(-0.5, 0.5),
            length: get(4, 0.5).clamp(0.05, 64.0),
            condition: Condition::from_code(get(5, 0.0)),
            ratchet: (get(6, 1.0) as u32).clamp(1, MAX_RATCHET),
            locks,
        }
    }
}
