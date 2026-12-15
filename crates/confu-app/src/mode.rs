//! The contract a view in the middle or in a drawer keeps (D4). It reads
//! the session and hands back actions, which the App applies after; its
//! own state lives on the App, kept while hidden and never saved.

use confu_engine::status::Status;
use confu_session::{Session, SessionError};
use confu_widgets::tokens::Tokens;
use egui::{Pos2, Rect, Ui};

use crate::app::Action;
use crate::mixer;
use crate::play::{Modes, Sounding};
use crate::seq::{self, Focus};
use crate::view::Asks;

/// A view in the middle or in a drawer. `Self` is its own state.
pub trait Mode {
    /// Draws it in `rect`, asking for actions.
    fn show(&mut self, cx: &Cx, ui: &mut Ui, rect: Rect, asks: &mut Asks);

    /// Whether the zone `owner` is its own.
    fn owns(&self, _owner: u64) -> bool {
        false
    }

    /// Whether the finger `hold` is on it.
    fn has(&self, _hold: u64) -> bool {
        false
    }

    /// A finger's record on one of its zones, at a time in milliseconds.
    fn finger(&mut self, _cx: &Cx, _finger: (Finger, f64), _out: &mut Vec<Action>) {}

    /// Time passing to `now_ms`, between records.
    fn tick(&mut self, _cx: &Cx, _now_ms: f64, _out: &mut Vec<Action>) {}

    /// Whether no finger is on it; while one is, frames keep coming.
    fn idle(&self) -> bool {
        true
    }
}

/// What a mode reads: the song and what plays it.
pub struct Cx<'a> {
    /// The song, its selection and its transport.
    pub session: &'a Session,
    /// The look.
    pub tokens: &'a Tokens,
    /// The function keys' modes.
    pub modes: &'a Modes,
    /// The keys sounding.
    pub sounding: &'a Sounding,
    /// What the engine last said, while it is fresh.
    pub engine: Option<&'a Status>,
}

impl Cx<'_> {
    /// The step under the focused track's playhead, in the pattern shown.
    pub fn playing(&self) -> Option<usize> {
        let (focus, status) = Focus::of(self.session).zip(self.engine)?;
        focus.playing(self.session.project(), status)
    }
}

/// What the middle shows.
#[derive(Clone, Copy, Debug, Default, PartialEq, Eq)]
pub enum Area {
    /// The focused track's steps on the pads.
    #[default]
    Sequencer,
    /// A strip a track.
    Mixer,
}

/// Every mode's state, kept while hidden and never saved, and which one
/// the middle shows.
#[derive(Default)]
pub struct Views {
    /// What the middle shows.
    pub area: Area,
    /// The sequencer.
    pub seq: seq::State,
    /// The mixer.
    pub mixer: mixer::State,
}

impl Views {
    /// The mode the middle shows.
    pub fn shown(&mut self) -> &mut dyn Mode {
        match self.area {
            Area::Sequencer => &mut self.seq,
            Area::Mixer => &mut self.mixer,
        }
    }

    fn each(&self) -> [&dyn Mode; 2] {
        [&self.seq, &self.mixer]
    }

    fn all(&mut self) -> [&mut dyn Mode; 2] {
        [&mut self.seq, &mut self.mixer]
    }

    /// Whether the zone `owner` is a mode's.
    pub fn owns(&self, owner: u64) -> bool {
        self.each().iter().any(|m| m.owns(owner))
    }

    /// Whether the finger `hold` is on a mode, shown or not.
    pub fn has(&self, hold: u64) -> bool {
        self.each().iter().any(|m| m.has(hold))
    }

    /// Gives a finger's record to the mode that owns the zone it landed
    /// on, or that it is on.
    pub fn finger(&mut self, cx: &Cx, (finger, now_ms): (Finger, f64), out: &mut Vec<Action>) {
        let takes = |m: &&mut dyn Mode| match finger {
            Finger::Down { owner, .. } => m.owns(owner),
            Finger::Move { hold, .. } | Finger::Up { hold } | Finger::Cancel { hold } => {
                m.has(hold)
            }
        };
        if let Some(mode) = self.all().into_iter().find(takes) {
            mode.finger(cx, (finger, now_ms), out);
        }
    }

    /// Time passing to `now_ms`, for every mode.
    pub fn tick(&mut self, cx: &Cx, now_ms: f64, out: &mut Vec<Action>) {
        for mode in self.all() {
            mode.tick(cx, now_ms, out);
        }
    }

    /// Whether no finger is on any mode.
    pub fn idle(&self) -> bool {
        self.each().iter().all(|m| m.idle())
    }
}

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
