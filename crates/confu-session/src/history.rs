//! Undo and redo over command/inverse pairs.

use alloc::collections::VecDeque;
use alloc::vec::Vec;

use confu_song::{Command, Song, SongError};

/// Most undo steps kept.
pub const LIMIT: usize = 200;
/// Edits to the same target closer together than this (a slider drag)
/// become one undo step.
pub const COALESCE_MS: f64 = 800.0;

#[derive(Clone, Debug)]
struct Entry {
    redo: Command,
    undo: Command,
    /// Host time of the last edit merged into this entry, in ms.
    at: f64,
}

/// Undo/redo for one song. The song itself is owned by the caller and
/// passed in, so the history never holds a stale copy.
#[derive(Clone, Debug, Default)]
pub struct History {
    past: VecDeque<Entry>,
    future: Vec<Entry>,
    /// Whether the newest past entry may absorb the next edit (false right
    /// after an undo or redo, so an edit after undo starts a new step).
    open: bool,
}

impl History {
    /// An empty history.
    pub fn new() -> Self {
        Self::default()
    }

    /// Admits `command` to `song` (see [`Command::admit`]: a new edit is
    /// a client's) and records it. With `coalesce`, an edit
    /// to the same target as the previous one within [`COALESCE_MS`] joins
    /// its undo step; a drag that ends where it started leaves no step at
    /// all. `now_ms` is the host's clock (this crate cannot read one).
    ///
    /// Returns whether the song changed. On error nothing changes.
    pub fn apply(
        &mut self,
        song: &mut Song,
        command: Command,
        now_ms: f64,
        coalesce: bool,
    ) -> Result<bool, SongError> {
        // A step exists exactly when the song changed: a setter assigning the
        // value already there, a batch of those, or a batch that cancels
        // itself records nothing. Patterns are shared, so the snapshot and
        // the comparison cost only the song's small parts.
        let before = song.clone();
        let undo = command.clone().admit(song)?;
        if *song == before {
            return Ok(false);
        }
        self.future.clear();
        let target = command.target();
        match self.past.back_mut() {
            Some(last)
                if coalesce
                    && self.open
                    && target.is_some()
                    && last.redo.target() == target
                    && now_ms - last.at < COALESCE_MS =>
            {
                last.redo = command;
                last.at = now_ms;
                if last.redo == last.undo {
                    self.past.pop_back();
                    self.open = false;
                }
            }
            _ => {
                self.past.push_back(Entry {
                    redo: command,
                    undo,
                    at: now_ms,
                });
                if self.past.len() > LIMIT {
                    self.past.pop_front();
                }
                self.open = true;
            }
        }
        checked(song);
        Ok(true)
    }

    /// Whether there is something to undo.
    pub fn can_undo(&self) -> bool {
        !self.past.is_empty()
    }

    /// Whether there is something to redo.
    pub fn can_redo(&self) -> bool {
        !self.future.is_empty()
    }

    /// The command the next undo applies.
    pub fn next_undo(&self) -> Option<&Command> {
        self.past.back().map(|e| &e.undo)
    }

    /// The command the next redo applies.
    pub fn next_redo(&self) -> Option<&Command> {
        self.future.last().map(|e| &e.redo)
    }

    /// Undoes the newest step. Returns whether there was one.
    ///
    /// The redo is the inverse this undo returns, not the command first
    /// applied: redo restores exactly what undo took away.
    pub fn undo(&mut self, song: &mut Song) -> Result<bool, SongError> {
        let Some(mut entry) = self.past.pop_back() else {
            return Ok(false);
        };
        match entry.undo.clone().apply(song) {
            Ok(redo) => entry.redo = redo,
            Err(e) => {
                self.past.push_back(entry);
                return Err(e);
            }
        }
        self.future.push(entry);
        self.open = false;
        checked(song);
        Ok(true)
    }

    /// Redoes the newest undone step. Returns whether there was one.
    pub fn redo(&mut self, song: &mut Song) -> Result<bool, SongError> {
        let Some(mut entry) = self.future.pop() else {
            return Ok(false);
        };
        match entry.redo.clone().apply(song) {
            Ok(undo) => entry.undo = undo,
            Err(e) => {
                self.future.push(entry);
                return Err(e);
            }
        }
        self.past.push_back(entry);
        self.open = false;
        checked(song);
        Ok(true)
    }

    /// Forgets everything (after loading another song).
    pub fn clear(&mut self) {
        *self = Self::default();
    }
}

/// Every transition leaves a valid song. Debug builds check it after each
/// one; release builds trust the commands, which validate their own input.
fn checked(song: &Song) {
    if cfg!(debug_assertions)
        && let Err(e) = song.validate()
    {
        panic!("an edit left the song invalid: {e}");
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn a_drag_is_one_step_and_a_round_trip_drag_is_none() {
        let mut song = Song::factory();
        let mut h = History::new();
        for (n, bpm) in [100.0, 110.0, 120.0].into_iter().enumerate() {
            h.apply(&mut song, Command::SetTempo(bpm), n as f64 * 100.0, true)
                .unwrap();
        }
        assert!(h.undo(&mut song).unwrap());
        assert_eq!(song.tempo(), 122.0);
        assert!(!h.can_undo());

        h.redo(&mut song).unwrap();
        h.clear();
        let t0 = 10_000.0;
        h.apply(&mut song, Command::SetTempo(90.0), t0, true)
            .unwrap();
        h.apply(&mut song, Command::SetTempo(120.0), t0 + 50.0, true)
            .unwrap();
        assert!(!h.can_undo(), "dragged back to the start: nothing to undo");
    }

    #[test]
    fn a_lock_dragged_across_picked_steps_is_one_undo_step() {
        use confu_song::StepEdit;
        let mut song = Song::factory();
        let kick = song.tracks()[0].seq;
        let before = song.clone();
        let mut h = History::new();
        let batch = |velocity: f64, steps: &[usize]| {
            Command::Batch(
                steps
                    .iter()
                    .map(|&step| Command::EditStep {
                        track: kick,
                        pattern: 0,
                        step,
                        edit: StepEdit::Velocity(velocity),
                    })
                    .collect(),
            )
        };
        for (n, velocity) in [0.5, 0.4, 0.3].into_iter().enumerate() {
            h.apply(&mut song, batch(velocity, &[0, 4]), n as f64 * 100.0, true)
                .unwrap();
        }
        // Other steps are another gesture.
        h.apply(&mut song, batch(0.3, &[8]), 300.0, true).unwrap();
        assert!(h.undo(&mut song).unwrap());
        assert!(h.undo(&mut song).unwrap());
        assert_eq!(song, before);
        assert!(!h.can_undo());
    }

    #[test]
    fn edits_far_apart_or_after_undo_are_separate_steps() {
        let mut song = Song::factory();
        let mut h = History::new();
        h.apply(&mut song, Command::SetTempo(100.0), 0.0, true)
            .unwrap();
        h.apply(&mut song, Command::SetTempo(101.0), COALESCE_MS, true)
            .unwrap();
        h.undo(&mut song).unwrap();
        h.apply(&mut song, Command::SetTempo(102.0), COALESCE_MS + 1.0, true)
            .unwrap();
        h.undo(&mut song).unwrap();
        assert_eq!(song.tempo(), 100.0);
        h.undo(&mut song).unwrap();
        assert_eq!(song.tempo(), 122.0);
    }

    #[test]
    fn no_op_edits_are_not_recorded_and_the_limit_holds() {
        let mut song = Song::factory();
        let mut h = History::new();
        assert!(
            !h.apply(&mut song, Command::SetTempo(122.0), 0.0, false)
                .unwrap()
        );
        assert!(!h.can_undo());
        for n in 0..LIMIT + 10 {
            let bpm = 60.0 + (n % 2) as f64;
            h.apply(&mut song, Command::SetTempo(bpm), 0.0, false)
                .unwrap();
        }
        let mut undone = 0;
        while h.undo(&mut song).unwrap() {
            undone += 1;
        }
        assert_eq!(undone, LIMIT);
    }

    /// D1: history admits new edits through the registry, so a client
    /// cannot bring a value outside its range; undo and redo apply the
    /// inverses unchecked, so a value the song already held comes back.
    #[test]
    fn pattern_d1_history_admits_edits_and_restores_what_it_took() {
        let mut song = Song::factory();
        let mut h = History::new();
        let set = |v: f64| Command::SetParam {
            block: confu_song::Slot::DRUMS,
            id: "kick_tune".into(),
            value: Some(v),
        };
        let before = song.clone();
        assert!(h.apply(&mut song, set(500.0), 0.0, false).is_err());
        assert_eq!(song, before);
        assert!(!h.can_undo());

        set(500.0).apply(&mut song).unwrap();
        assert!(h.apply(&mut song, set(60.0), 0.0, false).unwrap());
        h.undo(&mut song).unwrap();
        assert_eq!(
            song.param(confu_song::Slot::DRUMS, "kick_tune"),
            Some(500.0)
        );
        h.redo(&mut song).unwrap();
        h.undo(&mut song).unwrap();
        assert_eq!(
            song.param(confu_song::Slot::DRUMS, "kick_tune"),
            Some(500.0)
        );
    }
}
