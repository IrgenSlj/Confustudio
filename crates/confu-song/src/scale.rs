//! A song's key and scale: one for every melodic track. It says which notes
//! the piano roll and the pads light and what a chord is made of; it never
//! changes a note that is written.
//!
//! A song that sets none follows its first melodic track, whose pad rows
//! are the scale it was made with.

use alloc::vec;

use confu_json::Value;

use crate::error::ProjectError;
use crate::project::{Project, Reader, SongId, Track, TrackKind};
use crate::write;

/// The shape of a scale: its steps above the key.
#[derive(Clone, Copy, Debug, Default, PartialEq, Eq, Hash)]
pub enum Shape {
    /// Every note: no scale.
    #[default]
    Chromatic,
    /// Major.
    Major,
    /// Natural minor.
    Minor,
    /// Minor with a raised sixth.
    Dorian,
    /// Minor with a lowered second.
    Phrygian,
    /// Major with a raised fourth.
    Lydian,
    /// Major with a lowered seventh.
    Mixolydian,
    /// Minor with a lowered second and fifth.
    Locrian,
    /// Minor with a raised seventh.
    HarmonicMinor,
    /// Minor with a raised sixth and seventh.
    MelodicMinor,
    /// Major without its fourth and seventh.
    MajorPentatonic,
    /// Minor without its second and sixth.
    MinorPentatonic,
    /// The minor pentatonic with a lowered fifth beside its fifth.
    Blues,
}

const MAJOR: [i32; 7] = [0, 2, 4, 5, 7, 9, 11];
const MINOR: [i32; 7] = [0, 2, 3, 5, 7, 8, 10];

impl Shape {
    /// Every shape, in the order a player turns through them.
    pub const ALL: [Self; 13] = [
        Self::Chromatic,
        Self::Major,
        Self::Minor,
        Self::Dorian,
        Self::Phrygian,
        Self::Lydian,
        Self::Mixolydian,
        Self::Locrian,
        Self::HarmonicMinor,
        Self::MelodicMinor,
        Self::MajorPentatonic,
        Self::MinorPentatonic,
        Self::Blues,
    ];
    /// Their names in a save, in the same order.
    pub const NAMES: [&'static str; 13] = [
        "chromatic",
        "major",
        "minor",
        "dorian",
        "phrygian",
        "lydian",
        "mixolydian",
        "locrian",
        "harmonicMinor",
        "melodicMinor",
        "majorPentatonic",
        "minorPentatonic",
        "blues",
    ];

    /// Its notes in semitones above the key, rising.
    pub const fn notes(self) -> &'static [i32] {
        match self {
            Self::Chromatic => &[0, 1, 2, 3, 4, 5, 6, 7, 8, 9, 10, 11],
            Self::Major => &MAJOR,
            Self::Minor => &MINOR,
            Self::Dorian => &[0, 2, 3, 5, 7, 9, 10],
            Self::Phrygian => &[0, 1, 3, 5, 7, 8, 10],
            Self::Lydian => &[0, 2, 4, 6, 7, 9, 11],
            Self::Mixolydian => &[0, 2, 4, 5, 7, 9, 10],
            Self::Locrian => &[0, 1, 3, 5, 6, 8, 10],
            Self::HarmonicMinor => &[0, 2, 3, 5, 7, 8, 11],
            Self::MelodicMinor => &[0, 2, 3, 5, 7, 9, 11],
            Self::MajorPentatonic => &[0, 2, 4, 7, 9],
            Self::MinorPentatonic => &[0, 3, 5, 7, 10],
            Self::Blues => &[0, 3, 5, 6, 7, 10],
        }
    }

    /// The seven notes its chords are built from: its own, or those of the
    /// major or minor scale it is part of.
    pub fn sevens(self) -> [i32; 7] {
        match self {
            Self::Chromatic | Self::MajorPentatonic => MAJOR,
            Self::MinorPentatonic | Self::Blues => MINOR,
            _ => self.notes().try_into().unwrap_or(MAJOR),
        }
    }
}

/// A key and a scale on it.
#[derive(Clone, Copy, Debug, Default, PartialEq, Eq, Hash)]
pub struct Scale {
    /// The key's note, from C: 0 to 11.
    pub key: u8,
    /// The scale on it.
    pub shape: Shape,
}

impl Scale {
    /// How far the note `midi` stands above the key, 0 to 11.
    pub fn degree(self, midi: i32) -> i32 {
        (midi - i32::from(self.key)).rem_euclid(12)
    }

    /// Whether the note `midi` is on the scale, at any octave.
    pub fn contains(self, midi: i32) -> bool {
        self.shape.notes().contains(&self.degree(midi))
    }

    /// Whether the note `midi` is the key, at any octave.
    pub fn is_key(self, midi: i32) -> bool {
        self.degree(midi) == 0
    }

    /// The scale `track`'s pad rows spell on its root: chromatic when they
    /// spell none that is known. None for a drum track.
    fn of(track: &Track) -> Option<Self> {
        let TrackKind::Melodic { root, rows, .. } = &track.kind else {
            return None;
        };
        let spelt = rows.iter().fold(0u32, |notes, row| {
            notes | 1 << (libm::round(*row) as i32).rem_euclid(12)
        });
        let bits = |shape: &Shape| shape.notes().iter().fold(0u32, |b, n| b | 1 << n);
        let shape = Shape::ALL.into_iter().find(|shape| bits(shape) == spelt);
        Some(Self {
            key: (libm::round(root * 12.0) as i32).rem_euclid(12) as u8,
            shape: shape.unwrap_or_default(),
        })
    }

    /// As saved.
    pub fn to_value(self) -> Value {
        let at = Shape::ALL.iter().position(|&s| s == self.shape);
        write::object(vec![
            ("key", write::int(u32::from(self.key))),
            ("shape", Value::from(Shape::NAMES[at.unwrap_or(0)])),
        ])
    }
}

impl Project {
    /// The key and scale `song` is in: its own, else its first melodic
    /// track's, else none.
    pub fn scale(&self, song: SongId) -> Scale {
        let own = self.song(song).and_then(|s| s.scale);
        own.or_else(|| self.tracks().iter().find_map(Scale::of))
            .unwrap_or_default()
    }
}

impl Reader<'_> {
    /// A key and scale.
    pub fn scale(&self) -> Result<Scale, ProjectError> {
        let key = self.field("key")?.integer_in(0, 11)? as u8;
        let shape = self.field("shape")?;
        let name = shape.string()?;
        let at = Shape::NAMES.iter().position(|&n| n == name);
        let at = at.ok_or_else(|| shape.error("expected a scale's name"))?;
        Ok(Scale {
            key,
            shape: Shape::ALL[at],
        })
    }
}
