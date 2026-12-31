//! Which view shows, what is selected in it, and where the keyboard is.

use super::*;

impl App {
    /// Shows `area`; a view picked shuts what lies over it.
    pub(super) fn show_area(&mut self, area: Area) -> bool {
        let shut = (self.drawer_layout() || self.on_pads()) && self.views.panels.any();
        if shut {
            self.views.panels = Panels::default();
        }
        let unasked = self.views.mixer.unask();
        core::mem::replace(&mut self.views.area, area) != area || shut || unasked
    }

    /// Opens the instrument panel at its list of instruments.
    pub(super) fn pick_instrument(&mut self) {
        if self.on_pads() {
            self.views.bay.pick();
        } else {
            self.views.instrument.pick();
        }
        let open = Panels {
            instrument: true,
            ..self.views.panels
        };
        self.open(open);
    }

    /// Presses an action of the track in hand, in its panel.
    pub(super) fn press_action(&mut self, press: Press) -> bool {
        let Some(track) = self.session.selection().track() else {
            return false;
        };
        let shown = self.views.panels.instrument;
        if self.on_pads() {
            self.views.bay.press(track, press);
        } else {
            self.views.instrument.press(track, press, shown);
        }
        self.open(Panels {
            instrument: true,
            ..self.views.panels
        });
        true
    }

    /// Moves the keyboard's step `by` on, round the pattern.
    pub(super) fn move_cursor(&mut self, by: isize) -> bool {
        let Some(focus) = Focus::of(&self.session) else {
            return false;
        };
        let (length, pages) = (focus.length(), focus.pages);
        let to = match self.cursor() {
            Some(step) => (step as isize + by).rem_euclid(length as isize) as usize,
            None => pages.steps(self.session.selection().bar()).start,
        };
        self.views.seq.pinned = true;
        let page = pages.page(to);
        self.session.select(Select::Bar(page));
        let pad = to - pages.steps(page).start;
        (self.ctx).memory_mut(|m| m.request_focus(seq::id(pad)));
        true
    }

    /// Selects `change`. On the device the pattern chosen is the one that plays;
    /// the engine starts it at loop end.
    pub(super) fn select(&mut self, change: Select) -> bool {
        self.views.effects.leave();
        self.views.seq.pinned |= matches!(change, Select::Bar(_));
        let cue = self.session.cue();
        let cued = match change {
            Select::Pattern(pattern) => self.session.cue_to(Cue { pattern, ..cue }),
            _ => false,
        };
        self.session.select(change) | cued
    }

    /// Switches between the day and the stage look.
    pub(super) fn switch_look(&mut self) -> bool {
        let next = if self.tokens().theme == STAGE {
            STUDIO
        } else {
            STAGE
        };
        self.switched = Some(next);
        self.theme(next)
    }

    /// Moves the bench `by` under the window.
    pub(super) fn pan(&mut self, by: Vec2) -> bool {
        let mut stage = self.stage;
        stage.pan_by(by, self.window);
        self.view(stage)
    }

    /// Zooms the bench `by` about the window's middle.
    pub(super) fn zoom(&mut self, by: f32) -> bool {
        let mut stage = self.stage;
        self.zoom_bench(&mut stage, by, (self.window / 2.0).to_pos2());
        self.view(stage)
    }
}
