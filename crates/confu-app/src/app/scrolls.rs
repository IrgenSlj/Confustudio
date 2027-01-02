//! A finger that goes sideways on an upright slider or a knob: it lets the
//! value go and scrolls what the control stands on, a row of pedals, or
//! else the view.

use super::*;
use crate::pull::{across, slack};

/// A finger on an upright slider or a knob of a board-drawn face.
#[derive(Clone, Copy, Debug)]
struct Way {
    hold: Hold,
    start: Point,
    /// How far behind the finger the control follows, once it does.
    follows: Option<f32>,
}

/// What becomes of a finger's move.
pub(super) enum Goes {
    /// It is nothing yet.
    Nowhere,
    /// The control follows it to here.
    To(Point),
    /// It scrolls, from where it landed.
    Across(Point),
}

/// The fingers that have yet to show their way on a face, and those that
/// move the view, with where they were last.
#[derive(Debug, Default)]
pub(super) struct Scrolls {
    ways: Vec<Way>,
    moving: Vec<(Hold, Point)>,
}

impl Scrolls {
    /// A finger landed at `start` on a face's upright slider or knob.
    pub fn watch(&mut self, hold: Hold, start: Point) {
        self.ways.push(Way {
            hold,
            start,
            follows: None,
        });
    }

    /// Where `hold`, now `at`, takes its control.
    pub fn goes(&mut self, hold: Hold, at: Point) -> Goes {
        let Some(n) = self.ways.iter().position(|w| w.hold == hold) else {
            return Goes::To(at);
        };
        let way = &mut self.ways[n];
        let by = vec2(at.x - way.start.x, at.y - way.start.y);
        if way.follows.is_none() {
            match across(by) {
                None => return Goes::Nowhere,
                Some(true) => return Goes::Across(self.ways.swap_remove(n).start),
                Some(false) => way.follows = Some(slack(by)),
            }
        }
        Goes::To(Point::new(at.x, at.y - way.follows.unwrap_or_default()))
    }

    /// Whether `hold` moves the view.
    pub fn moves(&self, hold: Hold) -> bool {
        self.moving.iter().any(|m| m.0 == hold)
    }

    /// `hold` is over.
    pub fn end(&mut self, hold: Hold) {
        self.ways.retain(|w| w.hold != hold);
        self.moving.retain(|m| m.0 != hold);
    }
}

impl App {
    /// Hands the finger `hold`, which landed at `start` on a control and went
    /// sideways, to what the control stands on. Returns whether anything
    /// moved.
    pub(super) fn scroll(&mut self, hold: Hold, start: Point, at: Point) -> bool {
        let under = self.zones.iter().rev().find(|z| {
            matches!(z.policy, Policy::Ground | Policy::Slides) && z.rect.contains(start)
        });
        match under.map(|z| (z.policy, z.owner)) {
            Some((Policy::Slides, owner)) => {
                self.pulls.begin(hold, owner, start);
                self.pulls.moved(hold, at);
                true
            }
            // A panel that does not scroll keeps the view still.
            Some(_) => false,
            None => {
                self.scrolls.moving.push((hold, start));
                self.carry(hold, at)
            }
        }
    }

    /// Moves the view along with `hold`, now `at`; whether it moved.
    pub(super) fn carry(&mut self, hold: Hold, at: Point) -> bool {
        let Some((_, last)) = self.scrolls.moving.iter_mut().find(|m| m.0 == hold) else {
            return false;
        };
        let by = at.x - core::mem::replace(last, at).x;
        let mut stage = self.stage;
        stage.pan_by(vec2(by, 0.0), self.window);
        self.view(stage)
    }
}
