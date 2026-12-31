//! Every mode, and which one the middle shows.

use crate::action::Panels;
use crate::action::{Action, Area};
use crate::asks::Asks;
use crate::bay::Shows;
use crate::control::Held;
use crate::instrument::Instrument;
use crate::mixer;
use crate::mode::{Cx, Finger, Mode};
use crate::seq;
use egui::{Rect, Ui};

/// Every mode's state, kept while hidden and never saved, and which one
/// the middle shows.
#[derive(Default)]
pub struct Views {
    /// What the middle shows.
    pub area: Area,
    /// The sequencer.
    pub seq: seq::State,
    /// The piano roll.
    pub roll: crate::roll::State,
    /// The mixer.
    pub mixer: mixer::State,
    /// The patterns, the song and its file.
    pub project: crate::project::State,
    /// The lanes and LFOs.
    pub automation: crate::automation::State,
    /// Which side panels are open.
    pub panels: Panels,
    /// The keys that open them, as last drawn: a panel shut takes the
    /// focus back to its key.
    pub keys: Option<[egui::Id; 2]>,
    /// The key to take the focus once its panel has shut: a drawer's
    /// veil keeps it in the drawer while it shows.
    pub refocus: Option<egui::Id>,
    /// The screen's slider wheel.
    pub wheel: crate::sliders::Wheel,
    /// The instrument panel.
    pub instrument: Instrument,
    /// The effects rack.
    pub effects: crate::rack::Effects,
    /// The instrument and the pedals on the pads' place.
    pub bay: crate::bay::State,
    /// The mixer's pedals.
    pub pedals: crate::rack::Effects,
    /// The board-drawn faces' controls.
    pub faces: crate::faces::State,
    /// The performance strip over the pads.
    pub perform: crate::perform::State,
}

impl Views {
    /// The mode the middle shows.
    pub fn shown(&mut self) -> &mut dyn Mode {
        match self.area {
            Area::Sequencer => &mut self.seq,
            Area::Roll => &mut self.roll,
            Area::Mixer => &mut self.mixer,
            Area::Project => &mut self.project,
            Area::Automation => &mut self.automation,
        }
    }

    /// Draws the middle over `rect`: what lies `over` its mode, or that.
    pub(crate) fn middle(
        &mut self,
        cx: &Cx,
        ui: &mut Ui,
        (rect, over): (Rect, Option<Shows>),
        asks: &mut Asks,
    ) {
        let Some(shows) = over else {
            self.bay.rest();
            return self.shown().show(cx, ui, rect, asks);
        };
        let held = self.seq.held.filter(|_| self.area == Area::Sequencer);
        let cx = &Cx {
            held: held.and_then(|step| Held::of(cx.session, step)),
            ..*cx
        };
        (self.bay).show(ui, rect, (cx, shows, &mut self.effects), asks);
    }

    fn each(&self) -> [&dyn Mode; 10] {
        [
            &self.seq,
            &self.roll,
            &self.mixer,
            &self.project,
            &self.automation,
            &self.instrument,
            &self.effects,
            &self.pedals,
            &self.faces,
            &self.perform,
        ]
    }

    pub(crate) fn all(&mut self) -> [&mut dyn Mode; 10] {
        [
            &mut self.seq,
            &mut self.roll,
            &mut self.mixer,
            &mut self.project,
            &mut self.automation,
            &mut self.instrument,
            &mut self.effects,
            &mut self.pedals,
            &mut self.faces,
            &mut self.perform,
        ]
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

    /// Whether the mode the middle shows is halfway through something with
    /// the pattern in hand.
    pub fn works(&self) -> bool {
        match self.area {
            Area::Automation => self.automation.works(),
            Area::Project => self.project.works(),
            _ => false,
        }
    }

    /// Whether no finger is on any mode.
    pub fn idle(&self) -> bool {
        self.each().iter().all(|m| m.idle())
    }
}
