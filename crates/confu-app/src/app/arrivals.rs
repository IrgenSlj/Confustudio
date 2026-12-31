//! The player's presets as a file: out to share, and in again, where a sheet
//! asks about each whose name another sound has.

use super::*;
use crate::presets::{self, Answer, Arrivals};

impl App {
    /// The player's presets as a file, JSON.
    pub fn presets_file(&self) -> String {
        presets::file(&self.settings.presets)
    }

    /// Takes the presets in the file `text`.
    ///
    /// # Errors
    /// It has none.
    pub fn import_presets(&mut self, text: &str) -> Result<(), String> {
        let file = presets::opened(text);
        if file.is_empty() {
            return Err(format!("{}.", Text::NoPresets.name()));
        }
        self.arrive(|_, kept| Arrivals::new(file, kept));
        self.ctx.request_repaint();
        Ok(())
    }

    /// Does as the player answers for the preset the sheet asks about.
    pub(super) fn answer(&mut self, answer: Answer) {
        self.arrive(|mut arrivals, kept| {
            arrivals.answer(answer, kept);
            arrivals
        });
    }

    /// Lets `step` change the arrivals and the presets kept, then asks about
    /// the next, or ends.
    fn arrive(&mut self, step: impl FnOnce(Arrivals, &mut Vec<presets::Preset>) -> Arrivals) {
        let mut next = self.settings.clone();
        self.arrivals = step(core::mem::take(&mut self.arrivals), &mut next.presets);
        self.set(next);
        if self.arrivals.asks().is_some() {
            self.sheet = Some(Sheet::Presets);
        } else {
            self.sheet = None;
            self.arrived();
        }
    }

    /// Says how many presets joined; what still waited stays out.
    pub(super) fn arrived(&mut self) {
        let now_ms = self.ctx.input(|i| i.time) * 1000.0;
        let words = match core::mem::take(&mut self.arrivals).came {
            0 => Text::PresetsKnown.name().to_owned(),
            came => Text::PresetsCame.with(came),
        };
        self.speaker.say(&words, now_ms);
    }
}
