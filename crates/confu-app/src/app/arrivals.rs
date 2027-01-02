//! The player's presets as a file: out to share, and in again, where a sheet
//! asks about each whose name another sound has.

use super::*;
use crate::messages::To;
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
        self.messages.say(&words, now_ms);
    }

    /// An agent's `line`: the console whose display it is for, as its tape
    /// names it, or nothing for all, and after a line feed what it says. One
    /// for a console whose display is not on view runs on the one that
    /// answers the hand, with its name.
    ///
    /// # Errors
    /// No console has that name, the displays lack a letter of it, or none is
    /// on view.
    pub fn agent_line(&mut self, line: &str) -> Result<(), String> {
        let now_ms = self.ctx.input(|i| i.time) * 1000.0;
        let (console, text) = line.split_once('\n').unwrap_or(("", line));
        let tabs = 0..=self.set.decks().len() as u8;
        let names: Vec<String> = (tabs.clone()).map(|tab| self.set.name_at(tab)).collect();
        let named = names
            .iter()
            .position(|name| name.eq_ignore_ascii_case(console));
        let front = self.messages.front();
        let mut line = text.to_owned();
        let to = match named {
            Some(tab) => match self.set.id_at(tab as u8) {
                id if self.messages.shows(id) => To::Console(id),
                _ => {
                    line = format!("{}: {text}", names[tab]);
                    To::Console(front)
                }
            },
            None if console.is_empty() => To::Set,
            None => return Err(format!("The consoles are {}.", names.join(", "))),
        };
        if !self.messages.shows(front) {
            return Err("No dot display is on view.".to_owned());
        }
        let lacks = self.messages.lacks(text);
        if !lacks.is_empty() {
            return Err(format!("It cannot show {lacks}"));
        }
        self.messages.tell(to, &line, now_ms);
        self.ctx.request_repaint();
        Ok(())
    }
}
