//! A track's fine tuning: what its instrument adds to the pitch of the
//! notes that reach it, from the sequencer, the player and MIDI alike. What
//! is recorded or sent on keeps the note as it was played.
//!
//! Most instruments know a note to end by its pitch. So a note ends at the
//! pitch it started at, wherever the tuning has moved since, and only a note
//! remembered here is moved at all: a tuning turns the notes that start
//! after it.

use confu_sdk::{EventKind, ModuleKind, NoteId};

/// The furthest a track is tuned either way, in cents: a quarter tone.
pub const FINE: f32 = 50.0;
/// Notes remembered at once. One past them plays untuned.
const HELD: usize = 64;

/// An instrument's tuning and the notes it holds.
#[derive(Default)]
pub(crate) struct Fine {
    octaves: f32,
    held: Vec<Held>,
}

/// A note that sounds. Its number alone does not tell it: two sequencers on
/// one instrument each count their own.
struct Held {
    id: NoteId,
    played: f32,
    sounds: f32,
}

impl Fine {
    /// The tuning of a module of `kind`: an instrument's alone moves notes.
    /// Allocates.
    pub(crate) fn new(kind: ModuleKind, cents: f32) -> Self {
        let room = if kind == ModuleKind::Instrument {
            HELD
        } else {
            0
        };
        let mut fine = Self {
            octaves: 0.0,
            held: Vec::with_capacity(room),
        };
        fine.set(cents);
        fine
    }

    /// Tunes the notes to come; false for one that is not an instrument's
    /// or not a number.
    pub(crate) fn set(&mut self, cents: f32) -> bool {
        if self.held.capacity() == 0 || !cents.is_finite() {
            return false;
        }
        self.octaves = cents.clamp(-FINE, FINE) / 1200.0;
        true
    }

    /// Forgets the notes held.
    pub(crate) fn forget(&mut self) {
        self.held.clear();
    }

    /// Tunes one event on its way in.
    pub(crate) fn hear(&mut self, kind: &mut EventKind) {
        let at = |held: &[Held], id, pitch| {
            let mut notes = held.iter();
            notes.position(|note| note.id == id && note.played == pitch)
        };
        match kind {
            EventKind::NoteOn {
                id,
                pitch,
                velocity,
            } if *velocity > 0.0 => {
                if let Some(i) = at(&self.held, *id, *pitch) {
                    // Struck again while it is held: the same note.
                    *pitch = self.held[i].sounds;
                } else if self.held.len() < self.held.capacity().min(HELD) {
                    let played = *pitch;
                    *pitch += self.octaves;
                    self.held.push(Held {
                        id: *id,
                        played,
                        sounds: *pitch,
                    });
                }
            }
            EventKind::NoteOn { id, pitch, .. } | EventKind::NoteOff { id, pitch } => {
                if let Some(i) = at(&self.held, *id, *pitch) {
                    *pitch = self.held.swap_remove(i).sounds;
                }
            }
            EventKind::NoteChoke { id } => self.held.retain(|note| note.id != *id),
            EventKind::AllNotesOff => self.held.clear(),
            _ => {}
        }
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    const UP: f32 = 25.0 / 1200.0;

    /// What `fine` makes of a start or a release of note `id` at `pitch`.
    fn hear(fine: &mut Fine, on: bool, id: u32, pitch: f32) -> f32 {
        let id = NoteId(id);
        let mut kind = if on {
            EventKind::NoteOn {
                id,
                pitch,
                velocity: 1.0,
            }
        } else {
            EventKind::NoteOff { id, pitch }
        };
        fine.hear(&mut kind);
        match kind {
            EventKind::NoteOn { pitch, .. } | EventKind::NoteOff { pitch, .. } => pitch,
            _ => unreachable!(),
        }
    }

    #[test]
    fn two_sequencers_notes_of_one_number_stay_apart() {
        // Tracks that share an instrument each count their notes from 0.
        let mut fine = Fine::new(ModuleKind::Instrument, 25.0);
        assert_eq!(hear(&mut fine, true, 0, 0.0), UP);
        assert_eq!(hear(&mut fine, true, 0, 1.0), 1.0 + UP);
        fine.set(-50.0);
        assert_eq!(hear(&mut fine, false, 0, 0.0), UP);
        assert_eq!(hear(&mut fine, false, 0, 1.0), 1.0 + UP);
        assert!(fine.held.is_empty());
    }

    #[test]
    fn a_note_past_the_room_plays_untuned_and_ends() {
        let mut fine = Fine::new(ModuleKind::Instrument, 25.0);
        let room = fine.held.capacity();
        for id in 0..HELD as u32 {
            hear(&mut fine, true, id, 0.0);
        }
        assert_eq!(hear(&mut fine, true, 99, 0.0), 0.0);
        assert_eq!(hear(&mut fine, false, 99, 0.0), 0.0);
        assert_eq!(fine.held.capacity(), room, "nothing is allocated");
    }
}
