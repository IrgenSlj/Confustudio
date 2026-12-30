//! The keys' own bend, for an instrument whose voices are not its notes: a
//! solo voice under several keys, or an arpeggio over them.
//!
//! A voice asks by the pitch it plays, which is a key's or, in an arpeggio,
//! some octaves above one.

use confu_dsp::math;
use confu_sdk::{EventKind, Expr, NoteId};

/// Keys kept, let go or not: past them the oldest is forgotten.
const KEYS: usize = 32;
/// How fast a bend follows its key's: quick enough for a hand's vibrato,
/// slow enough that a wheel's steps never zip.
const FOLLOW_MS: f32 = 12.0;
/// A bend this near its aim, in octaves, is there: a tenth of a cent.
const THERE: f32 = 1.0e-4;

/// Each key's bend, in octaves.
#[derive(Clone, Copy, Debug)]
pub(crate) struct Bends {
    /// The latest key first: which it is, its pitch and its bend.
    keys: [Option<(NoteId, f32, f32)>; KEYS],
    /// Whether any is bent.
    any: bool,
}

impl Bends {
    pub(crate) const NONE: Self = Self {
        keys: [None; KEYS],
        any: false,
    };

    /// Takes what `event` says of a key: that it starts, unbent, or bends.
    #[inline(never)]
    pub(crate) fn hear(&mut self, event: &EventKind) {
        match *event {
            EventKind::NoteOn {
                id,
                pitch,
                velocity,
            } if velocity > 0.0 => {
                let same = |k: &Option<(NoteId, f32, f32)>| k.is_none_or(|k| k.0 == id);
                let at = self.keys.iter().position(same).unwrap_or(KEYS - 1);
                self.keys.copy_within(..at, 1);
                self.keys[0] = Some((id, pitch, 0.0));
            }
            EventKind::NoteExpr {
                id,
                expr: Expr::Pitch,
                value,
            } => {
                let mut keys = self.keys.iter_mut().flatten();
                let Some(key) = keys.find(|k| k.0 == id) else {
                    return;
                };
                key.2 = value;
            }
            _ => return,
        }
        self.any = self.keys.iter().flatten().any(|k| k.2 != 0.0);
    }

    /// The bend of the latest key on `pitch`, or octaves below it.
    #[inline(never)]
    pub(crate) fn of(&self, pitch: f32) -> f32 {
        if !self.any {
            return 0.0;
        }
        let find = |on: &dyn Fn(f32) -> bool| {
            let mut keys = self.keys.iter().flatten();
            keys.find(|k| on(k.1)).map(|k| k.2)
        };
        let octaves = |key: f32| {
            let up = pitch - key;
            math::abs(up - libm::roundf(up)) < THERE
        };
        find(&|key| key == pitch)
            .or_else(|| find(&octaves))
            .unwrap_or(0.0)
    }

    /// `now`, a control tick nearer the bend of `pitch`; a voice that only
    /// starts has none yet and starts there. `share` is [`follow`]'s.
    #[inline]
    pub(crate) fn follow(&self, pitch: f32, now: Option<f32>, share: f32) -> f32 {
        let aim = self.of(pitch);
        match now {
            Some(now) if math::abs(aim - now) >= THERE => now + (aim - now) * share,
            _ => aim,
        }
    }
}

/// The share of the gap a bend closes in a control tick of `frames`.
#[inline(never)]
pub(crate) fn follow(sample_rate: f32, frames: u32) -> f32 {
    let ticks = FOLLOW_MS * 0.001 * sample_rate / frames as f32;
    1.0 - math::exp(-1.0 / ticks.max(1.0))
}

#[cfg(test)]
mod tests {
    use super::*;

    fn on(key: u8, pitch: f32) -> EventKind {
        EventKind::NoteOn {
            id: NoteId::midi(0, 0, key),
            pitch,
            velocity: 1.0,
        }
    }

    fn bend(key: u8, value: f32) -> EventKind {
        EventKind::NoteExpr {
            id: NoteId::midi(0, 0, key),
            expr: Expr::Pitch,
            value,
        }
    }

    #[test]
    fn midi_expression_a_voice_finds_its_key_or_the_one_octaves_below() {
        let mut bends = Bends::NONE;
        for event in [on(60, 0.0), on(67, 7.0 / 12.0), bend(60, 0.1)] {
            bends.hear(&event);
        }
        assert_eq!(bends.of(0.0), 0.1);
        assert_eq!(bends.of(2.0), 0.1, "an arpeggio's octaves");
        assert_eq!(bends.of(7.0 / 12.0), 0.0, "the other key is straight");
        bends.hear(&on(72, 1.0));
        assert_eq!(bends.of(1.0), 0.0, "a key of its own comes first");
        bends.hear(&on(60, 0.0));
        assert_eq!(bends.of(0.0), 0.0, "a key starts straight");
    }

    #[test]
    fn midi_expression_the_oldest_key_makes_room() {
        let mut bends = Bends::NONE;
        for key in 0..40 {
            bends.hear(&on(key, f32::from(key) / 12.0));
            bends.hear(&bend(key, 0.5));
        }
        assert_eq!(bends.of(39.0 / 12.0), 0.5);
        assert_eq!(bends.keys.iter().flatten().count(), KEYS);
    }

    #[test]
    fn midi_expression_a_bend_let_go_ends_at_nothing() {
        let mut bends = Bends::NONE;
        bends.hear(&on(60, 0.0));
        bends.hear(&bend(60, 1.0 / 6.0));
        let share = follow(48_000.0, 8);
        assert_eq!(bends.follow(0.0, None, share), 1.0 / 6.0, "a new voice");
        let run = |bends: &Bends, from| {
            (0..6_000).fold(from, |bent, _| bends.follow(0.0, Some(bent), share))
        };
        let first = bends.follow(0.0, Some(0.0), share);
        assert!((0.0..0.01).contains(&first), "no jump: {first}");
        let bent = run(&bends, 0.0);
        assert_eq!(bent, 1.0 / 6.0);
        bends.hear(&bend(60, 0.0));
        assert_eq!(run(&bends, bent), 0.0);
    }
}
