//! MPE's zones (H1): which channels carry a finger each, and what the
//! zone's master channel adds to every one of them.
//!
//! The lower zone's master is channel 1 and its members count up from 2;
//! the upper's is 16 and counts down from 15. Channels in this file count
//! from 0, as everywhere in the code.

use core::ops::Range;

/// How many member channels each zone of a port has; 0 is no zone.
#[derive(Clone, Copy, Debug, Default, PartialEq, Eq)]
pub(super) struct Zones {
    lower: u8,
    upper: u8,
}

pub(super) const LOWER: u8 = 0;
pub(super) const UPPER: u8 = 15;

impl Zones {
    /// Gives the zone of `master` its `members`. The newest wins: the other
    /// zone keeps what is left, and none if that is no member.
    #[must_use]
    pub(super) fn with(self, master: u8, members: u8) -> Self {
        let members = members.min(15);
        let left = 14u8.saturating_sub(members);
        if master == LOWER {
            Self {
                lower: members,
                upper: self.upper.min(left),
            }
        } else {
            Self {
                lower: self.lower.min(left),
                upper: members,
            }
        }
    }

    /// The master of the zone `channel` is in, itself included.
    pub(super) fn master(self, channel: u8) -> Option<u8> {
        if self.lower > 0 && channel <= self.lower {
            Some(LOWER)
        } else if self.upper > 0 && channel >= UPPER - self.upper {
            Some(UPPER)
        } else {
            None
        }
    }

    /// The channels under `master`, none where it leads no zone.
    pub(super) fn members(self, master: u8) -> Range<u8> {
        match master {
            LOWER => 1..self.lower + 1,
            UPPER => UPPER - self.upper..UPPER,
            _ => 0..0,
        }
    }
}

/// What a master channel adds to its members' notes.
#[derive(Clone, Copy, Debug, PartialEq)]
pub(super) struct Over {
    /// Octaves.
    pub(super) bend: f32,
    pub(super) pressure: u8,
    pub(super) timbre: u8,
    pub(super) pedal: bool,
}

/// Controller 74 at rest: the middle.
pub(super) const TIMBRE_REST: u8 = 64;

impl Over {
    /// Nothing: a channel of its own.
    pub(super) const NONE: Self = Self {
        bend: 0.0,
        pressure: 0,
        timbre: TIMBRE_REST,
        pedal: false,
    };
}
