//! Console and Setup views use the same stage and move the same cached faces.

use crate::chassis::REACH;
use crate::setup::Setup;
use crate::stage::Shows;
use egui::{LayerId, Order};

use super::*;

impl App {
    /// Sets whether the primary pointer needs touch-sized controls.
    pub fn coarse_pointer(&mut self, coarse: bool) {
        self.coarse_pointer = coarse;
    }

    pub(super) fn drawer_layout(&self) -> bool {
        !self.on_pads() && (self.coarse_pointer || stage::narrow(self.window))
    }

    /// Whether the instrument and the pedals open on the pads' place.
    pub(super) fn on_pads(&self) -> bool {
        self.settings.on_pads && self.set.product() == Product::Gb1
    }

    pub(super) fn bench(&self, now_ms: f64) -> Bench {
        let scale = self.stage.scale(self.window);
        let room = self.stage.device(self.window) / scale;
        let product = self.set.product();
        let setup = Setup::showing(self.set, self.stage.shows());
        let drawer_layout = self.drawer_layout();
        // Zoomed in, the keys lie over the device: they make way for a finger
        // on the pads. At fit they have the bench to themselves.
        let aside = !self.stage.fitted() && self.aside.left(now_ms).is_some();
        let beside = (self.views.panels).beside(product, self.settings.on_pads, drawer_layout);
        let bare = !(aside || drawer_layout && beside.any());
        // A phone on its side has no height for the joystick. One that is
        // held stays while the others play.
        let stick = !self.stage.fitted() && !stage::sideways(self.window);
        let held = self.glide.held();
        Bench {
            device: setup.map_or(room, |s| s.picked(self.set.on()).rect(room)),
            room,
            setup,
            drawer_layout,
            scale,
            zoom: self.stage.zoom(),
            grown: self.stage.height(self.window) - product.size().y,
            fit: bare && !self.stage.fitted(),
            nears: self.stage.zoom() < self.stage.closest(),
            stick: (stick && (bare || held)).then(|| self.glide.lean()),
            keys: bare,
            product,
            set: self.set,
            tab: self.set.on(),
        }
    }

    pub(super) fn zoom_bench(&self, stage: &mut Stage, by: f32, at: Pos2) {
        let setup = Setup::showing(self.set, stage.shows());
        if let Some(setup) = setup.filter(|_| stage.fitted() && by > 1.0) {
            setup.zoom(stage, by, self.set.on(), self.window);
        } else {
            stage.zoom_at(stage.zoom() * by, at, self.window);
        }
    }

    /// Shows what `shows` asks for, or the console in hand alone again if
    /// it does already. Where several stand, a panel would lie over the one
    /// beside its own, so the panels shut, but for those on GB-1's pads.
    pub(super) fn switch_bench(&mut self, shows: Shows) -> bool {
        let shown = self.stage.shows() == shows;
        let shows = if shown { Shows::One } else { shows };
        if shows != Shows::One {
            let stay = self.settings.on_pads;
            self.views.panels.instrument &= stay;
            self.views.panels.effects &= stay;
            self.views.panels.pedals = false;
        }
        self.view(self.fit(shows))
    }

    /// The bench at rest with what `shows` asks for, or with the console in
    /// hand where it has no pair.
    pub(super) fn fit(&self, shows: Shows) -> Stage {
        let product = self.set.product();
        Setup::showing(self.set, shows)
            .map_or_else(|| Stage::fit(product.size(), REACH), |setup| setup.fit())
    }

    /// The console under `at`, in points, where several show: none under a
    /// sheet, a drawer or a tape.
    pub(super) fn console_at(&self, at: Pos2) -> Option<u8> {
        let setup = Setup::showing(self.set, self.stage.shows())?;
        let over = |l: LayerId| l.order != Order::Background;
        if self.sheet.is_some() || self.ctx.layer_id_at(at).is_some_and(over) {
            return None;
        }
        let room = self.stage.device(self.window) / self.stage.scale(self.window);
        (setup.consoles().iter())
            .find(|c| c.rect(room).contains(at))
            .map(|c| c.tab)
    }

    pub(super) fn change_set(&mut self, change: Change) -> bool {
        let gone = match change {
            Change::Remove(at) => self
                .set
                .slot_at(at)
                .filter(|&s| s < usize::from(crate::set::DECKS)),
            _ => None,
        };
        let before = self.set;
        let changed = self.set.change(change);
        let shows = self.stage.shows();
        let fit = self.fit(shows);
        // The same bench round another console: it scrolls there.
        if let Some(setup) = Setup::showing(self.set, shows)
            && matches!(change, Change::Show(_))
            && fit == self.stage.refit()
        {
            let mut stage = self.stage;
            setup.scroll(&mut stage, self.set.on(), self.window);
            return self.view(stage) || changed;
        }
        if !changed {
            return false;
        }
        if let Some(slot) = gone {
            self.views.faces.forget(slot);
            self.takes[slot] = None;
        }
        if before.decks() != self.set.decks() {
            self.synced = None;
            self.keep_fed();
        }
        if shows != Shows::One || self.set.product() != before.product() {
            self.view(fit);
        }
        true
    }
}
