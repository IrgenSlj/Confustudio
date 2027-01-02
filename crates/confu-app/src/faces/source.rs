//! The selector at the top of each of the mixer's channels: a list of what
//! the channel plays, its own deck or the device's input.

use confu_widgets::strings::Text;
use confu_widgets::tokens::Tokens;
use egui::{Rect, Sense, Ui};

use super::{Live, State, semantic};
use crate::action::Action;
use crate::asks::Asks;
use crate::menu::{Came, Menu, Row};
use crate::set::Set;

/// Where the mixer takes the device's input in.
#[derive(Clone, Copy, Debug, PartialEq)]
pub enum Ear {
    /// A channel, from 0, in place of its deck.
    Channel(usize),
    /// Its microphone, over the music.
    Mic,
}

/// The device's input on the mixer.
#[derive(Clone, Copy, Debug, Default, PartialEq)]
pub(crate) struct Feed {
    /// Where it was asked for.
    pub at: Option<Ear>,
    /// Once the page has it open: how late it is heard, in milliseconds.
    pub late: Option<f32>,
}

impl Feed {
    /// Where it is heard.
    pub(crate) fn heard(self) -> Option<Ear> {
        self.late.and(self.at)
    }

    /// The channel that hears it.
    pub(crate) fn channel(self) -> Option<usize> {
        match self.heard()? {
            Ear::Channel(strip) => Some(strip),
            Ear::Mic => None,
        }
    }
}

/// The list of a selector, while it is open.
pub(super) struct Open {
    /// The face it is on, and its channel there.
    pub at: (usize, usize),
    menu: Menu,
}

/// The mixer's channel, from 0, whose selector the control `name` is.
pub(super) fn channel(name: &str) -> Option<usize> {
    let channel = name.strip_prefix("ch")?.strip_suffix("_input")?;
    channel.parse::<usize>().ok()?.checked_sub(1)
}

impl Live {
    /// The channel whose selector `lamp` is.
    pub(super) fn source(&self, lamp: usize) -> Option<usize> {
        let mut sources = self.sources.iter();
        sources.find(|(i, _)| *i == lamp).map(|&(_, strip)| strip)
    }
}

impl State {
    /// Shows the list of the mixer's face in `slot`, if one is open, inside
    /// `room` and `larger` times the face's scale, and asks for what is chosen
    /// in it.
    pub(crate) fn sources(
        &mut self,
        ui: &Ui,
        (slot, room, larger): (usize, Rect, f32),
        set: &Set,
        tokens: &Tokens,
        asks: &mut Asks,
    ) {
        let face = &mut self.slots[slot];
        if let Some(strip) = face.picks.take() {
            let at = (slot, strip);
            let open = self.open.take().is_some_and(|open| open.at == at);
            self.open = (!open).then(|| Open {
                at,
                menu: Menu::default(),
            });
        }
        let Some(open) = self.open.as_mut().filter(|open| open.at.0 == slot) else {
            return;
        };
        let strip = open.at.1;
        let lamp = face.live.sources.iter().find(|&&(_, s)| s == strip);
        let Some(&(lamp, _)) = lamp else {
            self.open = None;
            return;
        };
        let rect = face.live.lamps[lamp].rect.translate(face.corner);
        let id = semantic::id(&format!("ch{}_input", strip + 1)).with(slot);
        let key = ui.interact(rect, id, Sense::focusable_noninteractive());
        let on = self.feed.at == Some(Ear::Channel(strip));
        let deck = match set.decks().get(strip) {
            Some(_) => set.name_at(strip as u8),
            None => Text::NoDeck.name().to_owned(),
        };
        let input = match self.feed.late.filter(|_| on) {
            Some(late) => Text::InputLate.with(late.round()),
            None => Text::Input.name().to_owned(),
        };
        let row = |words, on, apart| Row {
            words,
            on,
            apart,
            own: false,
        };
        let rows = [row(&*deck, !on, false), row(&*input, on, true)];
        let label = (Text::ChannelSource, &rows[..]);
        let tokens = &tokens.scaled(larger);
        match open.menu.show(ui, (&key, room), label, tokens, asks) {
            Came::Shut(chosen) => {
                self.open = None;
                let feed = chosen.map(|row| (row == 1).then_some(Ear::Channel(strip)));
                let feed = feed.filter(|feed| on != feed.is_some());
                asks.actions.extend(feed.map(Action::Feed));
            }
            Came::Open | Came::Rename(_) | Came::Delete(_) => {}
        }
    }
}
