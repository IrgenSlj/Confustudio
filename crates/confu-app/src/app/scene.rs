//! Console and Setup views use the same stage and move the same cached faces.

use crate::setup::Setup;

use super::*;

impl App {
    /// Sets whether the primary pointer needs touch-sized controls.
    pub fn coarse_pointer(&mut self, coarse: bool) {
        self.coarse_pointer = coarse;
    }

    pub(super) fn drawer_layout(&self) -> bool {
        self.coarse_pointer || stage::narrow(self.window)
    }

    pub(super) fn bench(&self) -> Bench {
        let scale = self.stage.scale(self.window);
        let room = self.stage.device(self.window) / scale;
        let product = self.set.product();
        let setup = self.stage.is_setup().then(|| Setup::new(self.set));
        let drawer_layout = self.drawer_layout();
        let bare = !(drawer_layout && self.views.panels.any());
        Bench {
            device: setup.map_or(room, |s| s.picked(self.set.on()).rect(room)),
            room,
            setup,
            drawer_layout,
            scale,
            zoom: self.stage.zoom(),
            grown: self.stage.height(self.window) - product.size().y,
            fit: bare && !self.stage.fitted(),
            zoom_in: bare
                && (setup.is_some() || stage::narrow(self.window))
                && self.stage.zoom() < stage::MAX_ZOOM,
            switch: bare,
            product,
            set: self.set,
        }
    }

    pub(super) fn zoom_bench(&self, stage: &mut Stage, by: f32, at: Pos2) {
        if stage.is_setup() && stage.fitted() && by > 1.0 {
            Setup::new(self.set).zoom(stage, self.set.on(), self.window);
        } else {
            stage.zoom_at(stage.zoom() * by, at, self.window);
        }
    }

    pub(super) fn switch_bench(&mut self) -> bool {
        let stage = if self.stage.is_setup() {
            let product = self.set.product();
            Stage::fit(product.size(), product.reach())
        } else {
            Setup::new(self.set).fit()
        };
        self.view(stage)
    }

    pub(super) fn change_set(&mut self, change: Change) -> bool {
        let gone = match change {
            Change::Remove(at) => self
                .set
                .slot_at(at)
                .filter(|&s| s < usize::from(crate::product::DECKS)),
            _ => None,
        };
        let before = self.set;
        let changed = self.set.change(change);
        if self.stage.is_setup() && matches!(change, Change::Show(_)) {
            let mut stage = self.stage;
            Setup::new(self.set).scroll(&mut stage, self.set.on(), self.window);
            return self.view(stage) || changed;
        }
        if !changed {
            return false;
        }
        if before.blend_slots() != self.set.blend_slots() {
            self.synced = None;
            self.bind_blend();
        }
        if let Some(slot) = gone {
            self.views.faces.forget(slot);
        }
        let product = self.set.product();
        if self.stage.is_setup() {
            self.view(Setup::new(self.set).fit());
        } else if product != before.product() {
            self.view(Stage::fit(product.size(), product.reach()));
        }
        true
    }
}
