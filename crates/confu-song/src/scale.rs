//! A song's key and scale: one for every melodic track. It says which notes
//! the piano roll and the pads light and what a chord is made of; it never
//! changes a note that is written.
//!
//! A song that sets none is chromatic on C: every note is lit.

use alloc::vec;

use confu_json::Value;

use crate::error::ProjectError;
use crate::project::{Project, Reader, SongId};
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
    /// Major with a lowered sixth.
    HarmonicMajor,
    /// Phrygian with a raised third.
    PhrygianDominant,
    /// Lydian with a lowered seventh.
    LydianDominant,
    /// Locrian with a lowered fourth.
    Altered,
    /// Harmonic minor with a raised fourth.
    HungarianMinor,
    /// Dorian with a raised fourth.
    UkrainianDorian,
    /// Major with a lowered second and sixth.
    DoubleHarmonic,
    /// Six whole steps.
    WholeTone,
    /// Whole and half steps in turn.
    DiminishedWhole,
    /// Half and whole steps in turn.
    DiminishedHalf,
    /// Minor without its fourth and seventh.
    Hirajoshi,
    /// Phrygian without its third and sixth.
    InSen,
    /// Locrian without its third and sixth.
    Iwato,
    /// Dorian without its fourth and seventh.
    Kumoi,
    /// Phrygian without its fourth and seventh.
    Pelog,
}

impl Shape {
    /// Every shape, in the order a player turns through them.
    pub const ALL: [Self; 28] = [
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
        Self::HarmonicMajor,
        Self::PhrygianDominant,
        Self::LydianDominant,
        Self::Altered,
        Self::HungarianMinor,
        Self::UkrainianDorian,
        Self::DoubleHarmonic,
        Self::WholeTone,
        Self::DiminishedWhole,
        Self::DiminishedHalf,
        Self::Hirajoshi,
        Self::InSen,
        Self::Iwato,
        Self::Kumoi,
        Self::Pelog,
    ];
    /// Their names in a save, in the same order.
    pub const NAMES: [&'static str; 28] = [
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
        "harmonicMajor",
        "phrygianDominant",
        "lydianDominant",
        "altered",
        "hungarianMinor",
        "ukrainianDorian",
        "doubleHarmonic",
        "wholeTone",
        "diminishedWhole",
        "diminishedHalf",
        "hirajoshi",
        "inSen",
        "iwato",
        "kumoi",
        "pelog",
    ];

    /// Its notes in semitones above the key, rising.
    pub const fn notes(self) -> &'static [i32] {
        match self {
            Self::Chromatic => &[0, 1, 2, 3, 4, 5, 6, 7, 8, 9, 10, 11],
            Self::Major => &[0, 2, 4, 5, 7, 9, 11],
            Self::Minor => &[0, 2, 3, 5, 7, 8, 10],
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
            Self::HarmonicMajor => &[0, 2, 4, 5, 7, 8, 11],
            Self::PhrygianDominant => &[0, 1, 4, 5, 7, 8, 10],
            Self::LydianDominant => &[0, 2, 4, 6, 7, 9, 10],
            Self::Altered => &[0, 1, 3, 4, 6, 8, 10],
            Self::HungarianMinor => &[0, 2, 3, 6, 7, 8, 11],
            Self::UkrainianDorian => &[0, 2, 3, 6, 7, 9, 10],
            Self::DoubleHarmonic => &[0, 1, 4, 5, 7, 8, 11],
            Self::WholeTone => &[0, 2, 4, 6, 8, 10],
            Self::DiminishedWhole => &[0, 2, 3, 5, 6, 8, 9, 11],
            Self::DiminishedHalf => &[0, 1, 3, 4, 6, 7, 9, 10],
            Self::Hirajoshi => &[0, 2, 3, 7, 8],
            Self::InSen => &[0, 1, 5, 7, 10],
            Self::Iwato => &[0, 1, 5, 6, 10],
            Self::Kumoi => &[0, 2, 3, 7, 9],
            Self::Pelog => &[0, 1, 3, 7, 8],
        }
    }

    /// The notes its chords take every second one of: its own, or, with too
    /// few of them, those of a scale it is part of.
    pub const fn stack(self) -> &'static [i32] {
        match self {
            Self::Chromatic | Self::MajorPentatonic => Self::Major.notes(),
            Self::MinorPentatonic | Self::Blues | Self::Hirajoshi => Self::Minor.notes(),
            Self::InSen | Self::Pelog => Self::Phrygian.notes(),
            Self::Iwato => Self::Locrian.notes(),
            Self::Kumoi => Self::Dorian.notes(),
            _ => self.notes(),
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
    /// The key and scale `song` is in: its own, else chromatic on C.
    pub fn scale(&self, song: SongId) -> Scale {
        self.song(song).and_then(|s| s.scale).unwrap_or_default()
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
