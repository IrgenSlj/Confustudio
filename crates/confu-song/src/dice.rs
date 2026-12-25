//! What a track rolls in a pattern: a rhythm dealt onto its steps, and a
//! variation of how they play. Both come from a kept seed: the same seed
//! always rolls the same.
//!
//! A deal writes steps, to be edited as any others. A variation never
//! touches them: it is added as the song is compiled, so taking it away
//! gives the pattern back as it was written.

use alloc::borrow::Cow;
use alloc::format;
use alloc::string::String;
use alloc::vec::Vec;

use confu_dsp::noise::Rng;
use confu_json::Value;

use crate::error::ProjectError;
use crate::project::{MICRO_RANGE, NOTE_LENGTH, Reader, STEPS, Sequence, Step, Steps, Track};
use crate::scale::{Scale, Shape};
use crate::write;

/// The softest a variation plays a step that sounds.
const SOFTEST: f64 = 0.05;
/// What the whole of an amount moves a step by, either way: its velocity,
/// its time in steps, and its length as a share of it.
const VELOCITY: f64 = 0.5;
const TIMING: f64 = 0.25;
const LENGTH: f64 = 0.5;

/// What a track rolls in a pattern.
#[derive(Clone, Copy, Debug, Default, PartialEq)]
pub struct Dice {
    /// The rhythm last dealt onto its steps.
    pub deal: Option<Deal>,
    /// How its steps vary as they play.
    pub vary: Option<Vary>,
}

/// A rhythm dealt onto a track's steps.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub struct Deal {
    /// Any steps, else as evenly spread as the length allows.
    pub random: bool,
    /// Steps that play, `1..=STEPS`; no more than the track's length do.
    pub hits: u32,
    /// Steps the rhythm is turned later by, `0..STEPS`.
    pub turn: u32,
    /// Notes from the song's scale, else the track's own on every step.
    pub notes: bool,
    /// What the random steps and notes come from.
    pub seed: u32,
}

/// How far a track's steps vary as they play, each amount `0..=1`.
#[derive(Clone, Copy, Debug, PartialEq)]
pub struct Vary {
    /// Louder and softer.
    pub velocity: f64,
    /// Early and late.
    pub timing: f64,
    /// Longer and shorter.
    pub length: f64,
    /// What the variation comes from.
    pub seed: u32,
}

impl Default for Deal {
    fn default() -> Self {
        Self {
            random: false,
            hits: 4,
            turn: 0,
            notes: false,
            seed: 1,
        }
    }
}

/// The seed after `seed`: another roll.
pub fn reroll(seed: u32) -> u32 {
    Rng::new(seed).next_u32()
}

/// A number source for step `i` alone, so that no step's roll hangs on
/// which others play.
fn of_step(seed: u32, i: usize) -> Rng {
    let mut rng = Rng::new(seed ^ (i as u32 + 1).wrapping_mul(0x9E37_79B9));
    // Seeds a bit apart start alike.
    for _ in 0..4 {
        rng.next_u32();
    }
    rng
}

/// A whole number below `n`.
fn below(rng: &mut Rng, n: usize) -> usize {
    (f64::from(rng.next_unit()) * n as f64) as usize
}

impl Deal {
    /// Which of the first `length` steps play.
    fn rhythm(&self, length: usize) -> [bool; STEPS] {
        let hits = (self.hits as usize).min(length);
        let mut on = [false; STEPS];
        if self.random {
            let mut left: Vec<usize> = (0..length).collect();
            let mut rng = of_step(self.seed, STEPS);
            for _ in 0..hits {
                on[left.swap_remove(below(&mut rng, left.len()))] = true;
            }
        } else {
            for (i, on) in on[..length].iter_mut().enumerate() {
                *on = i * hits % length < hits;
            }
        }
        on[..length].rotate_right(self.turn as usize % length.max(1));
        on
    }

    /// The steps of `sequence` on `track` with this rhythm in the place of
    /// its own, as far as its length: each the track's plain step, with a
    /// note on `scale` if the deal has notes. On a kit only `pad`'s hits
    /// change.
    ///
    /// # Errors
    /// A step of the kit has no room for `pad`.
    pub fn onto(
        &self,
        track: &Track,
        sequence: &Sequence,
        scale: Scale,
        pad: Option<i32>,
    ) -> Result<Steps, String> {
        let length = (sequence.length as usize).min(STEPS);
        let notes = if self.notes && pad.is_none() {
            choices(track, scale)
        } else {
            Vec::new()
        };
        let mut steps = sequence.steps.clone();
        for (i, on) in self.rhythm(length).into_iter().take(length).enumerate() {
            let mut plain = track.default_step();
            steps[i] = match pad {
                Some(pad) => {
                    let others = steps[i].take().and_then(|step| step.without_pad(pad));
                    match others {
                        Some(step) if on => Some(step.with_pad(pad)?),
                        None if on => {
                            plain.note = Some(pad);
                            Some(plain)
                        }
                        others => others,
                    }
                }
                None => on.then(|| {
                    if !notes.is_empty() {
                        let at = below(&mut of_step(self.seed, i), notes.len());
                        plain.note = Some(notes[at]);
                    }
                    plain
                }),
            };
        }
        Ok(steps)
    }

    /// As saved.
    fn to_value(self) -> Value {
        write::object(alloc::vec![
            ("random", Value::Bool(self.random)),
            ("hits", write::int(self.hits)),
            ("turn", write::int(self.turn)),
            ("notes", Value::Bool(self.notes)),
            ("seed", write::int(self.seed)),
        ])
    }
}

/// The notes a deal picks from on `track`, in semitones from its root: an
/// octave of `scale`, or while the song has none the root, fifth and octave,
/// which fit any. None on a track without notes.
fn choices(track: &Track, scale: Scale) -> Vec<i32> {
    let Some((root, (low, high))) = track.kind.notes() else {
        return Vec::new();
    };
    let midi = libm::round(60.0 + root * 12.0) as i32;
    let fits = |semis: &i32| match scale.shape {
        Shape::Chromatic => matches!(semis, 0 | 7 | 12),
        _ => scale.contains(midi + semis),
    };
    (0..=12)
        .filter(fits)
        .filter(|&n| (low..=high).contains(&f64::from(n)))
        .collect()
}

impl Vary {
    /// `step`, the `i`th of its sequence, as it plays: `gate` long unless
    /// it has a length of its own.
    fn play(&self, i: usize, step: &Step, gate: f64) -> Step {
        let mut rng = of_step(self.seed, i);
        let mut by = |amount: f64, most: f64| f64::from(rng.next_bipolar()) * amount * most;
        // Each draws its number whether it is used or not: one amount never
        // changes what another rolls.
        let louder = by(self.velocity, VELOCITY);
        let later = by(self.timing, TIMING);
        let longer = 1.0 + by(self.length, LENGTH);
        let mut step = step.clone();
        if self.velocity > 0.0 && step.velocity > 0.0 {
            let least = step.velocity.min(SOFTEST);
            step.velocity = (step.velocity + louder).clamp(least, 1.0);
        }
        step.micro = (step.micro + later).clamp(MICRO_RANGE.0, MICRO_RANGE.1);
        if self.length > 0.0 {
            let within = |length: f64| (length * longer).clamp(NOTE_LENGTH.0, NOTE_LENGTH.1);
            if step.hits.is_empty() {
                step.length = Some(within(step.length.unwrap_or(gate)));
            }
            for hit in &mut step.hits {
                hit.length = within(hit.length);
            }
        }
        step
    }

    /// As saved.
    fn to_value(self) -> Value {
        write::object(alloc::vec![
            ("velocity", Value::Number(self.velocity)),
            ("timing", Value::Number(self.timing)),
            ("length", Value::Number(self.length)),
            ("seed", write::int(self.seed)),
        ])
    }
}

impl Dice {
    /// Whether nothing was rolled.
    pub fn is_empty(&self) -> bool {
        *self == Self::default()
    }

    /// Checks that every value is in its range.
    pub(crate) fn check(&self) -> Result<(), String> {
        if let Some(deal) = self.deal {
            if !(1..=STEPS as u32).contains(&deal.hits) {
                return Err(format!("hits {} outside 1..={STEPS}", deal.hits));
            }
            if deal.turn >= STEPS as u32 {
                return Err(format!("turn {} outside 0..{STEPS}", deal.turn));
            }
        }
        if let Some(vary) = self.vary {
            for amount in [vary.velocity, vary.timing, vary.length] {
                if !(0.0..=1.0).contains(&amount) {
                    return Err(format!("amount {amount} outside 0..=1"));
                }
            }
        }
        Ok(())
    }

    /// As saved: what was rolled.
    pub fn to_value(&self) -> Value {
        let mut fields = Vec::new();
        fields.extend(self.deal.map(|deal| ("deal", deal.to_value())));
        fields.extend(self.vary.map(|vary| ("vary", vary.to_value())));
        write::object(fields)
    }
}

impl Sequence {
    /// The steps as they play on `track`, varied if the sequence is, each
    /// with its place.
    pub fn played<'a>(
        &'a self,
        track: &Track,
    ) -> impl Iterator<Item = (usize, Cow<'a, Step>)> + use<'a> {
        let (vary, gate) = (self.dice.vary, track.gate());
        (self.steps.iter().enumerate()).filter_map(move |(i, step)| {
            let step = step.as_ref()?;
            Some((
                i,
                match vary {
                    Some(vary) => Cow::Owned(vary.play(i, step, gate)),
                    None => Cow::Borrowed(step),
                },
            ))
        })
    }
}

impl Reader<'_> {
    /// What a track rolls in a pattern.
    pub fn dice(&self) -> Result<Dice, ProjectError> {
        let bool = |r: &Self, name| r.field(name)?.boolean();
        let int = |r: &Self, name| r.field(name)?.integer_in(0, u32::MAX);
        let number = |r: &Self, name| r.field(name)?.number();
        let deal = |r: &Self| {
            Ok(Deal {
                random: bool(r, "random")?,
                hits: int(r, "hits")?,
                turn: int(r, "turn")?,
                notes: bool(r, "notes")?,
                seed: int(r, "seed")?,
            })
        };
        let vary = |r: &Self| {
            Ok(Vary {
                velocity: number(r, "velocity")?,
                timing: number(r, "timing")?,
                length: number(r, "length")?,
                seed: int(r, "seed")?,
            })
        };
        let dice = Dice {
            deal: self.optional("deal").map(|r| deal(&r)).transpose()?,
            vary: self.optional("vary").map(|r| vary(&r)).transpose()?,
        };
        dice.check().map_err(|m| self.error(&m))?;
        Ok(dice)
    }
}
