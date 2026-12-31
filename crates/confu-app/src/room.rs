//! The room a side panel gives what it holds: how wide it is, and how far
//! that is scrolled.

use egui::{Rect, Response, Sense, Ui, Vec2};

use crate::asks::Asks;
use crate::{pull, wheel};

/// A panel's width, in device points, and the inset of everything in it.
pub(crate) const WIDTH: f32 = 360.0;
pub(crate) const INSET: f32 = 20.0;
/// The inside's width: what a panel's content is measured by.
pub(crate) const INSIDE: f32 = WIDTH - 2.0 * INSET;

/// How far a panel's content is scrolled, by the wheel or a finger on it.
#[derive(Default)]
pub(crate) struct Roll {
    /// How far it is scrolled, in its units.
    scroll: f32,
    /// Where it was scrolled when a finger took it: the finger moves it
    /// by how far it has gone since, not by where the pointer last was.
    held: f32,
    /// What it scrolls this frame, and how far that goes, in points and in
    /// its units, until the wheel is settled.
    over: Option<(Response, f32, f32)>,
}

impl Roll {
    /// Scrolls content `tall` units high, `u` points a unit, through
    /// `rect`; how far it is scrolled now.
    pub(crate) fn roll(
        &mut self,
        ui: &Ui,
        rect: Rect,
        (tall, u): (f32, f32),
        asks: &mut Asks,
    ) -> f32 {
        let along = |way: Vec2| way.y;
        self.along(ui, rect, (tall, u), along, asks)
    }

    /// The same for content `wide` units wide that scrolls sideways.
    pub(crate) fn sideways(
        &mut self,
        ui: &Ui,
        rect: Rect,
        (wide, u): (f32, f32),
        asks: &mut Asks,
    ) -> f32 {
        let along = |way: Vec2| way.x;
        self.along(ui, rect, (wide, u), along, asks)
    }

    fn along(
        &mut self,
        ui: &Ui,
        rect: Rect,
        (long, u): (f32, f32),
        along: impl Fn(Vec2) -> f32,
        asks: &mut Asks,
    ) -> f32 {
        let board = ui.interact(rect, ui.scope_id().with("roll"), Sense::DRAG);
        (asks.over).push((board.layer_id, board.interact_rect, Some(board.id)));
        let most = (long - along(rect.size()) / u).max(0.0);
        if let Some(pull) = pull::of(ui, &board) {
            if pull.began {
                self.held = self.scroll;
            }
            if pull.slides {
                self.scroll = self.held - along(pull.gone) / u;
            }
        }
        self.scroll = self.scroll.clamp(0.0, most);
        // A scroll under way goes on, whatever comes under the pointer.
        let under_way = wheel::holds(ui, &board);
        self.over = Some((board, most, u));
        if under_way {
            self.settle(ui);
        }
        self.scroll
    }

    /// How far it is scrolled.
    pub(crate) fn scrolled(&self) -> f32 {
        self.scroll
    }

    /// Scrolls to `scroll`, as far as that goes.
    pub(crate) fn to(&mut self, scroll: f32) {
        self.scroll = scroll;
    }

    /// Whether a finger is on it rather than on a control.
    pub(crate) fn held(&self, ui: &Ui) -> bool {
        (self.over.as_ref()).is_some_and(|(board, ..)| pull::of(ui, board).is_some())
    }

    /// Scrolls by the wheel that no control on it took, once they are
    /// drawn: it shows from the next frame.
    pub(crate) fn settle(&mut self, ui: &Ui) {
        if let Some((board, most, u)) = self.over.take() {
            let range = (self.scroll * u, most * u);
            let rolled = wheel::slide(ui, &board, range, ui.ctx().pixels_per_point(), true);
            if rolled != 0.0 {
                self.scroll = (self.scroll + rolled / u).clamp(0.0, most);
                ui.ctx().request_repaint();
            }
        }
    }
}
