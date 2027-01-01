//! The key a recording is in, as a player's screen says it, and which keys
//! go together.

use alloc::string::String;

/// The notes of an octave.
const NOTES: u8 = 12;
/// How they are written for a major key and for a minor one: as most sheets
/// have it, with the fewest signs.
const MAJOR: [&str; 12] = [
    "C", "Db", "D", "Eb", "E", "F", "F#", "G", "Ab", "A", "Bb", "B",
];
const MINOR: [&str; 12] = [
    "Cm", "C#m", "Dm", "Ebm", "Em", "Fm", "F#m", "Gm", "G#m", "Am", "Bbm", "Bm",
];
/// How far apart two recordings may be tuned, in semitones, and still sound
/// in one key: a third of one is heard as wrong.
const APART: f64 = 0.3;

/// A major or a minor key.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub struct Tonality {
    /// Its first note, from C: 0 to 11.
    note: u8,
    minor: bool,
}

impl Tonality {
    /// The key on `note`, counted from any C.
    #[must_use]
    pub fn new(note: i32, minor: bool) -> Self {
        let note = note.rem_euclid(NOTES.into()) as u8;
        Self { note, minor }
    }

    /// The key as its letter: `Am`, `Eb`.
    #[must_use]
    pub fn letter(self) -> &'static str {
        (if self.minor { MINOR } else { MAJOR })[usize::from(self.note)]
    }

    /// Its hour on the wheel of fifths, 0 to 11: a key and its relative one
    /// share it, and those a fifth away are next to it.
    fn hour(self) -> u8 {
        let major = if self.minor { self.note + 3 } else { self.note };
        (major * 7 + 7) % NOTES
    }

    /// The same by its place on the wheel: `8A` for A minor, `8B` for C.
    #[must_use]
    pub fn wheel(self) -> String {
        let ring = if self.minor { 'A' } else { 'B' };
        alloc::format!("{}{ring}", self.hour() + 1)
    }

    /// The key it sounds in `semitones` higher, the nearest there is.
    #[must_use]
    pub fn raised(self, semitones: f64) -> Self {
        let by = libm::round(semitones) as i32;
        Self::new(i32::from(self.note) + by, self.minor)
    }

    /// Whether the two go together: one key, its relative or a fifth away.
    #[must_use]
    pub(crate) fn suits(self, other: Self) -> bool {
        let apart = (self.hour() + NOTES - other.hour()) % NOTES;
        match apart {
            0 => true,
            1 | 11 => self.minor == other.minor,
            _ => false,
        }
    }

    /// Whether it goes together with `other` when each sounds so many
    /// semitones higher than it was made.
    #[must_use]
    pub fn blends(self, higher: f64, (other, its): (Self, f64)) -> bool {
        let apart = higher - its;
        libm::fabs(apart - libm::round(apart)) <= APART && self.raised(apart).suits(other)
    }

    /// As a byte, never 0.
    pub(crate) fn byte(self) -> u8 {
        1 + self.note + if self.minor { NOTES } else { 0 }
    }

    /// The key of such a byte.
    pub(crate) fn of_byte(byte: u8) -> Option<Self> {
        let at = byte.checked_sub(1).filter(|&at| at < 2 * NOTES)?;
        Some(Self {
            note: at % NOTES,
            minor: at >= NOTES,
        })
    }
}

#[cfg(test)]
mod tests {
    use alloc::vec::Vec;

    use super::*;

    fn all() -> impl Iterator<Item = Tonality> {
        (0..24).map(|i| Tonality::new(i, i >= 12))
    }

    #[test]
    fn a_key_has_a_letter_and_a_place_on_the_wheel() {
        let said = |note, minor| {
            let key = Tonality::new(note, minor);
            (key.letter(), key.wheel())
        };
        assert_eq!(said(9, true), ("Am", "8A".into()));
        assert_eq!(said(0, false), ("C", "8B".into()));
        assert_eq!(said(-1, false), ("B", "1B".into()));
        assert_eq!(said(8, true), ("G#m", "1A".into()));
        assert_eq!(said(5, false), ("F", "7B".into()));
        assert_eq!(said(1, true), ("C#m", "12A".into()));
        let mut places: Vec<_> = all().map(Tonality::wheel).collect();
        places.sort();
        places.dedup();
        assert_eq!(places.len(), 24, "each its own");
        for key in all() {
            assert_eq!(Tonality::of_byte(key.byte()), Some(key));
        }
        assert_eq!([0, 25].map(Tonality::of_byte), [None; 2]);
    }

    #[test]
    fn four_keys_go_with_each_and_a_bent_one_moves() {
        let am = Tonality::new(9, true);
        let fits: Vec<_> = all().filter(|k| am.blends(0.0, (*k, 0.0))).collect();
        let fits: Vec<_> = fits.iter().map(|k| k.letter()).collect();
        assert_eq!(fits, ["C", "Dm", "Em", "Am"]);
        // A semitone faster, A minor is B flat minor.
        let semitone = 1.0;
        assert_eq!(am.raised(semitone).letter(), "Bbm");
        assert!(!am.blends(semitone, (am, 0.0)));
        assert!(am.blends(semitone, (Tonality::new(10, true), 0.0)));
        // Both as much faster stay together; half a semitone fits nothing.
        assert!(am.blends(semitone, (am, semitone)));
        assert!(all().all(|k| !am.blends(0.5, (k, 0.0))));
        assert!(am.blends(0.25, (am, 0.0)));
    }
}
