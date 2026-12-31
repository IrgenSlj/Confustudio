//! What opens over the device, and what is done there: the sheets, the keys
//! bound on one, and the screensaver.

use confu_song::Chain;

use super::*;
use crate::action::Throw;

impl App {
    /// Opens the sheet `open`, or shuts the one there is, and asks the page for
    /// what it shows. Whether that changed anything.
    pub(super) fn open_sheet(&mut self, open: Option<Sheet>, now_ms: f64) -> bool {
        if self.sheet == Some(Sheet::Break) {
            self.wake_engine();
        }
        let was = core::mem::replace(&mut self.sheet, open);
        let changed = was != open;
        if changed && was == Some(Sheet::Presets) {
            self.arrived();
        }
        if changed && open == Some(Sheet::Stats) {
            self.stats.restart();
        }
        if changed && open == Some(Sheet::Settings(Page::Audio)) {
            self.ask_page(Ask::Outputs(false), now_ms);
        }
        let knobs = |sheet| matches!(sheet, Some(Sheet::Knobs(..)));
        if knobs(open) && !knobs(was) {
            self.ask_page(Ask::Caps, now_ms);
        }
        changed
    }

    /// Brings a sound to `sampler`: from the library, or from a file while
    /// there is none.
    pub(super) fn find_sound(&mut self, sampler: BlockId, now_ms: f64) {
        if self.library.as_ref().is_none_or(Vec::is_empty) {
            self.ask_page(Ask::Sound(sampler), now_ms);
        } else {
            self.sheet = Some(Sheet::Sounds(sampler));
        }
    }

    /// Has `combo` run `command`, says so, and shows the key list again.
    pub(super) fn bind(&mut self, command: keys::Command, combo: keys::Combo, now_ms: f64) {
        let mut settings = self.settings.clone();
        let said = match settings.keys.bind(command, combo) {
            Err(combo) => Text::KeyKept.with(combo.label()),
            Ok(taken) => {
                let set = format!("{}: {}", command.name(), combo.label());
                match taken {
                    Some(from) => format!("{set}, {}", Text::KeyTaken.with(from.name())),
                    None => set,
                }
            }
        };
        self.speaker.say(&said, now_ms);
        self.sheet = Some(Sheet::Settings(Page::KEYBOARD));
        self.set(settings);
    }

    /// Shows the screensaver, unless something records.
    pub(super) fn preview(&mut self, now_ms: f64) -> bool {
        let transport = self.session.transport();
        if transport.armed() || transport.recording() {
            return false;
        }
        self.sheet = None;
        self.saver.show(now_ms, true);
        true
    }

    /// Wakes the device from the screensaver, with `track` up front where it
    /// was tapped.
    pub(super) fn wake(&mut self, track: Option<BlockId>, at: Option<Pos2>, now_ms: f64) -> bool {
        if !self.saver.wake(at, now_ms) {
            return false;
        }
        let name = (self.session.project().tracks().iter())
            .find(|t| Some(t.seq) == track)
            .map(|t| t.name.to_uppercase());
        match track.zip(name) {
            Some((seq, name)) => {
                self.session.select(Select::Track(seq));
                self.speaker
                    .say(&Text::UpFront.with(name).to_uppercase(), now_ms);
            }
            // Woken from the keyboard, or beside the Band, the keys
            // go on from the wheel.
            None => self.views.wheel.focus = true,
        }
        true
    }

    /// Has the stick throw `mix` into `throw`, as picked on its sheet.
    pub(super) fn pick_throw(&mut self, mix: Chain, throw: Throw) {
        self.views.perform.pick(mix, throw);
        self.sheet = None;
    }
}
