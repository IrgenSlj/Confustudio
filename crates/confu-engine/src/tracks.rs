//! Where each deck is in its recording, for the interface: at the end of
//! the status ([`crate::status`]).

use confu_sdk::track::{CUES, Point, Track};

use crate::Engine;
use crate::status::Few;

/// Decks the status reports at most: a full set's.
pub const TRACKS: usize = 4;

/// The bytes of one: its slot, whether it loops and its frame, then its
/// loop and its cues, a place and a length each.
const TRACK: usize = 8 + (1 + CUES) * 8;
/// All their bytes in the status, their count and a zero first.
pub(crate) const LEN: usize = 4 + TRACKS * TRACK;
/// The place of a cue that is not set.
const UNSET: u32 = u32::MAX;

/// The decks of a set, in slot order.
#[derive(Clone, Copy, Debug, Default, PartialEq)]
pub struct Tracks(Few<(u16, Track), TRACKS>);

impl Tracks {
    /// Adds the deck in `slot`; `false` when there is no room.
    pub fn push(&mut self, slot: u16, track: Track) -> bool {
        self.0.push((slot, track))
    }

    /// Where the deck in `slot` is, if it reported it.
    #[must_use]
    pub fn of(&self, slot: u16) -> Option<&Track> {
        let at = self.0.as_slice().iter().find(|(s, _)| *s == slot);
        at.map(|(_, track)| track)
    }

    /// Writes them as bytes through `put`, which takes a place and what
    /// goes there.
    pub(crate) fn encode(&self, mut put: impl FnMut(usize, &[u8])) {
        put(0, &(self.0.as_slice().len() as u16).to_le_bytes());
        for (i, (slot, track)) in self.0.as_slice().iter().enumerate() {
            let at = 4 + i * TRACK;
            put(at, &slot.to_le_bytes());
            put(at + 2, &[u8::from(track.looping)]);
            put(at + 4, &track.head.to_le_bytes());
            for (k, point) in [track.round].iter().chain(&track.cues).enumerate() {
                let point = point.unwrap_or(Point {
                    at: UNSET,
                    length: 0,
                });
                put(at + 8 + k * 8, &point.at.to_le_bytes());
                put(at + 12 + k * 8, &point.length.to_le_bytes());
            }
        }
    }

    /// Reads them from their [`LEN`] bytes.
    pub(crate) fn decode(b: &[u8]) -> Self {
        let mut tracks = Self::default();
        let word =
            |b: &[u8], at: usize| u32::from_le_bytes([b[at], b[at + 1], b[at + 2], b[at + 3]]);
        for b in b[4..LEN].chunks_exact(TRACK).take(usize::from(b[0])) {
            let point = |k: usize| {
                let (at, length) = (word(b, 8 + k * 8), word(b, 12 + k * 8));
                (at != UNSET).then_some(Point { at, length })
            };
            let track = Track {
                head: word(b, 4),
                looping: b[2] != 0,
                round: point(0),
                cues: core::array::from_fn(|i| point(1 + i)),
            };
            tracks.push(u16::from_le_bytes([b[0], b[1]]), track);
        }
        tracks
    }
}

impl Engine {
    /// Where each deck is, in slot order, as many as fit.
    #[must_use]
    pub fn tracks(&self) -> Tracks {
        let mut tracks = Tracks::default();
        for (slot, s) in self.slots.iter().enumerate() {
            if let Some(track) = s.as_ref().and_then(|s| s.module.track()) {
                tracks.push(slot as u16, track);
            }
        }
        tracks
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn the_decks_keep_to_their_room() {
        let mut tracks = Tracks::default();
        for slot in 0..TRACKS as u16 {
            assert!(tracks.push(slot, Track::default()));
        }
        assert!(!tracks.push(9, Track::default()), "full");
        let mut b = [0; LEN];
        tracks.encode(|at, bytes| b[at..at + bytes.len()].copy_from_slice(bytes));
        // A count past the room reads as many as fit.
        b[0] = 0xff;
        assert_eq!(Tracks::decode(&b), tracks);
        assert_eq!(tracks.of(9), None);
    }
}
