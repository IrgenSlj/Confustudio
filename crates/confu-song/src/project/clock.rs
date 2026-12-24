//! How a song keeps time: its swing at every level and its signatures.

use super::*;

/// What swing leans on. Saved as the note's number, only when it is not a
/// sixteenth.
#[derive(Clone, Copy, Debug, Default, PartialEq, Eq)]
pub enum SwingGrid {
    /// Every second eighth, the sixteenths around it carried along.
    Eighth,
    /// Every second step.
    #[default]
    Sixteenth,
}

impl SwingGrid {
    /// The grid saved as `note`.
    pub fn from_note(note: u32) -> Option<Self> {
        match note {
            8 => Some(Self::Eighth),
            16 => Some(Self::Sixteenth),
            _ => None,
        }
    }

    /// The note it is saved as: 8 or 16.
    pub fn note(self) -> u32 {
        match self {
            Self::Eighth => 8,
            Self::Sixteenth => 16,
        }
    }
}

impl Song {
    /// The signature of the first row that plays `pattern` and has its own:
    /// for every track, or else for some.
    pub fn own_signature(&self, pattern: PatternId) -> Option<Signature> {
        let of = |plays: &dyn Fn(&Row) -> bool| {
            let mut rows = self.rows.iter().filter(|row| plays(row));
            rows.find_map(|row| row.signature)
        };
        of(&|row| row.pattern == pattern)
            .or_else(|| of(&|row| row.tracks.values().any(|&p| p == pattern)))
    }

    /// The signature `pattern` is written in: its rows' own, else the
    /// song's.
    pub fn signature_of(&self, pattern: PatternId) -> Signature {
        self.own_signature(pattern).unwrap_or(self.signature)
    }
}

impl Project {
    /// The swing `track` plays with in `song`, `0..=1`: the song's, its
    /// group's and its own, added up.
    pub fn swing(&self, song: &Song, track: &Track) -> f64 {
        let group = (self.topology.voice(track.target))
            .and_then(|voice| self.topology.group(voice.group?))
            .map_or(0.0, |group| group.swing);
        (song.swing + group + track.swing).min(1.0)
    }
}
