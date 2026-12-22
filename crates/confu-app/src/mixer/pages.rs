//! The pages the SHIFT key turns: every channel's fader gives its place to
//! its tone knobs, then to a knob for each return's send, then comes back.

use confu_song::Slot;
use confu_widgets::strings::Text;
use egui::{Rect, Ui};

use super::{Desk, Knob, SOLO, Strip, draw, param};
use crate::chains;
use crate::strip::SPACE;
use crate::view::Asks;

/// How many knobs stand one over the other in the fader's place.
const ROWS: usize = 4;

/// What every channel shows under its keys.
#[derive(Clone, Copy, Debug, Default, PartialEq, Eq)]
pub enum Page {
    #[default]
    Fader,
    /// High, mid, low and the filter.
    Tone,
    /// A send to each return.
    Sends,
}

impl Page {
    /// The page SHIFT turns to next.
    pub fn next(self) -> Self {
        match self {
            Self::Fader => Self::Tone,
            Self::Tone => Self::Sends,
            Self::Sends => Self::Fader,
        }
    }

    /// The word on the key, and what a screen reader hears.
    pub fn words(self) -> (Text, Text) {
        match self {
            Self::Fader => (Text::ShiftKey, Text::ShiftFaders),
            Self::Tone => (Text::ToneKey, Text::ShiftTone),
            Self::Sends => (Text::SendKey, Text::ShiftSends),
        }
    }
}

impl Desk<'_> {
    /// The knobs of the page on the `channel` called `name`, from the top:
    /// more than a column of sends stand in two.
    pub(super) fn knobs(
        &self,
        ui: &Ui,
        (strip, rect): (&Strip<'_>, Rect),
        (channel, name): (usize, &str),
        asks: &mut Asks,
    ) {
        let project = self.cx.session.project();
        let knobs: Vec<(String, String)> = match self.page {
            Page::Fader => Vec::new(),
            Page::Tone => [
                ("eq_high", Text::SlHigh),
                ("eq_mid", Text::SlMid),
                ("eq_low", Text::SlLow),
                ("filter", Text::FilterSection),
            ]
            .map(|(what, word)| (what.to_owned(), word.name().to_owned()))
            .into(),
            Page::Sends => (project.topology().returns.iter())
                .map(|back| {
                    let letter = chains::letter(back.send).to_ascii_lowercase();
                    let word = chains::name(back.send, back.effects.first());
                    (format!("send_{letter}"), word)
                })
                .collect(),
        };
        let middle = rect.center().x;
        let sides = if knobs.len() > ROWS {
            [
                rect.with_max_x(middle - SPACE / 2.0),
                rect.with_min_x(middle + SPACE / 2.0),
            ]
        } else {
            [rect; 2]
        };
        let row = (rect.height() - SOLO) / ROWS as f32;
        // The knobs share the room from the keys to the strip's foot.
        let top = SOLO - 2.0 * SPACE;
        let high = (rect.height() - SPACE - top) / ROWS as f32;
        for (n, (what, word)) in knobs.iter().enumerate() {
            let Some(param) = param(project, Slot::MIXER, &format!("ch{}_{what}", channel + 1))
            else {
                continue;
            };
            let side = sides[n / ROWS % 2];
            let at = (n % ROWS) as f32;
            let from = SOLO + row * at;
            let knob = Knob {
                param,
                tip: None,
                name: &format!("{name} {word}"),
                caption: word,
                close: true,
            };
            let dial = draw::row(side, top + high * at, high);
            let place = (dial, (from, from + row));
            self.knob(ui, (strip, side), place, knob, asks);
        }
    }
}
