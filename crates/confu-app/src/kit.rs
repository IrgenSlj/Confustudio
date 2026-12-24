//! A group on the pads: with one in hand and Chromatic on, each pad plays
//! one of its tracks, the first at the lower left, as a drum kit lies.

use confu_session::Session;
use confu_song::{Chain, Track};

use crate::chains;
use crate::pads::{COLUMNS, PAGE};
use crate::play::Modes;
use crate::strip::places;

/// The tracks on the pads.
pub struct Kit<'a> {
    /// The tracks of this turn, in order from the lower left.
    tracks: Vec<&'a Track>,
    /// Which sixteen of the group's they are, and how many turns it has.
    pub turn: usize,
    pub turns: usize,
}

impl<'a> Kit<'a> {
    /// What the pads play, if they play a group.
    pub fn of(session: &'a Session, modes: &Modes) -> Option<Self> {
        let strip = group(session).filter(|_| modes.chromatic)?;
        let mut tracks: Vec<_> = places::members(session.project(), strip).collect();
        let turns = tracks.len().div_ceil(PAGE).max(1);
        let turn = modes.kit.min(turns - 1);
        tracks.drain(..turn * PAGE);
        tracks.truncate(PAGE);
        Some(Self {
            tracks,
            turn,
            turns,
        })
    }

    /// The track the `pad`th pad plays, counted from the top left.
    pub fn track(&self, pad: usize) -> Option<&'a Track> {
        self.tracks.get(rise(pad)).copied()
    }
}

/// The group in hand, whose tracks the pads can play.
pub fn group(session: &Session) -> Option<confu_song::BlockId> {
    match chains::current(session)? {
        Chain::Group(strip) => Some(strip),
        _ => None,
    }
}

/// The `pad`th pad's place, counted from the top left, on keys that rise
/// from the lower left.
pub const fn rise(pad: usize) -> usize {
    (PAGE / COLUMNS - 1 - pad / COLUMNS) * COLUMNS + pad % COLUMNS
}
