//! The contract a view in the middle or in a drawer keeps (D4). It reads
//! the session and hands back actions, which the App applies after; its
//! own state lives on the App, kept while hidden and never saved.

use confu_session::SessionError;
use egui::Pos2;

/// What became of one action.
#[derive(Clone, Debug, PartialEq)]
pub enum Outcome {
    /// Something changed.
    Changed,
    /// Nothing changed: it was so already, or it lay out of reach.
    Same,
    /// The session would not have it.
    Refused(SessionError),
}

impl Outcome {
    /// The outcome of a session call.
    pub fn of(done: Result<bool, SessionError>) -> Self {
        match done {
            Ok(true) => Self::Changed,
            Ok(false) => Self::Same,
            Err(e) => Self::Refused(e),
        }
    }
}

/// A kernel record on a zone a view owns, in points.
#[derive(Clone, Copy, Debug, PartialEq)]
pub enum Finger {
    /// The finger `hold` landed on the zone `owner`.
    Down {
        /// The finger.
        hold: u64,
        /// The zone.
        owner: u64,
        /// Where.
        at: Pos2,
    },
    /// It moved.
    Move {
        /// The finger.
        hold: u64,
        /// Where to.
        at: Pos2,
    },
    /// It lifted.
    Up {
        /// The finger.
        hold: u64,
    },
    /// It was called off: what it did comes back.
    Cancel {
        /// The finger.
        hold: u64,
    },
}
