//! The microphone: how far a recording for a sampler is, its key, and what
//! stands in place of the sound's name meanwhile.

use confu_song::BlockId;
use confu_widgets::strings::Text;
use confu_widgets::style::colour;
use confu_widgets::tokens::Tokens;
use egui::accesskit::Role;
use egui::{Align2, Id, Rect, Ui};

use crate::action::{Action, Ask};
use crate::actions;
use crate::asks::Asks;
use crate::fittings::words as font;

/// How far it is, as the page says.
#[derive(Clone, Copy, Debug, Default, PartialEq)]
pub enum Mic {
    /// Closed.
    #[default]
    Off,
    /// The page asks for it.
    Asked,
    /// Open, it waits for the song's next bar line; how loud it is, as
    /// for [`Mic::On`].
    Waits(f32),
    /// Asked to end, it records to the end of the bar.
    Ends(f32),
    /// It records.
    On {
        /// Seconds so far.
        seconds: f32,
        /// The loudest sample of late, 1 at full scale.
        level: f32,
    },
}

/// Decibels below full scale at which the level's bar is empty.
const QUIET: f32 = 48.0;

impl Mic {
    /// Its key, for the sampler `block`: a tap opens it and another ends the
    /// recording. Red meanwhile.
    pub fn key(self, ui: &Ui, place: Rect, block: BlockId, tokens: &Tokens, asks: &mut Asks) {
        let under_way = self != Self::Off;
        let name = if under_way {
            Text::EndMic
        } else {
            Text::MicTip
        };
        let words = (Id::unique("microphone"), Text::Mic.name(), name.name());
        let pressed = actions::sign(ui, place, words, (true, under_way), tokens);
        crate::asks::near(ui, &pressed);
        if pressed.clicked() {
            let ask = if under_way {
                Ask::EndMic
            } else {
                Ask::Mic(block)
            };
            asks.actions.push(Action::Page(ask));
        }
    }

    /// How long and how loud it is, in `place`; whether it is open or asked
    /// for at all.
    pub fn show(self, ui: &mut Ui, place: Rect, tokens: &Tokens) -> bool {
        let (words, level) = match self {
            Self::Off => return false,
            Self::Asked => (Text::MicAsked.name().to_owned(), 0.0),
            Self::Waits(level) => (Text::NextBar.name().to_owned(), level),
            Self::Ends(level) => (Text::LastBar.name().to_owned(), level),
            Self::On { seconds, level } => {
                let s = seconds as u32;
                (format!("{}:{:02}", s / 60, s % 60), level)
            }
        };
        let c = &tokens.colours;
        let (painter, size) = (ui.painter_at(place), tokens.styles.ui_13.size);
        let at = place.left_center();
        painter.text(at, Align2::LEFT_CENTER, &words, font(size), colour(c.ink));
        let full = (1.0 + 20.0 * level.max(1e-6).log10() / QUIET).clamp(0.0, 1.0);
        let thick = tokens.sizes.space_1;
        let bar = Rect::from_min_max(place.left_bottom() - egui::vec2(0.0, thick), place.max);
        painter.rect_filled(bar, 0.0, colour(c.led_socket));
        let lit = bar.with_max_x(egui::lerp(bar.x_range(), full));
        painter.rect_filled(lit, 0.0, colour(c.led_red));
        crate::sliders::node(ui, place, "recording", (Role::Label, &words));
        true
    }
}
