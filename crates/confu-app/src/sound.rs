//! A sampler's sound in the instrument panel: its name, and the key that
//! loads another.

use confu_song::{BlockId, Project};
use confu_widgets::strings::Text;
use confu_widgets::style::colour;
use confu_widgets::tokens::Tokens;
use egui::accesskit::Role;
use egui::{Align2, Rect, Ui, pos2, vec2};

use crate::actions;
use crate::app::{Action, Ask};
use crate::pedal::font;
use crate::view::Asks;

/// Whether `module` plays sounds of the song's bank.
pub fn plays(module: &str) -> bool {
    module == "confu.sampler"
}

/// The row of the sampler `block`: the sound's name, cut to its half, and
/// Load sound, red while there is none.
pub fn show(
    ui: &mut Ui,
    row: Rect,
    (project, block): (&Project, BlockId),
    tokens: &Tokens,
    asks: &mut Asks,
) {
    let sound = (project.sound_of(block)).and_then(|id| project.sounds().get(&id));
    let name = sound.map_or(Text::NoSoundYet.name(), |s| &s.name);
    let (gap, c) = (tokens.sizes.space_2, &tokens.colours);
    let half = vec2((row.width() - gap) / 2.0, row.height());
    let label = Rect::from_min_size(row.min, half);
    let ink = if sound.is_some() { c.ink } else { c.ink_muted };
    let painter = ui.painter_at(label);
    let words = pos2(label.left(), label.center().y);
    let font = font(tokens.styles.ui_13.size);
    painter.text(words, Align2::LEFT_CENTER, name, font, colour(ink));
    crate::sliders::node(ui, label, "sound name", (Role::Label, name));
    let key = label.translate(vec2(half.x + gap, 0.0));
    let look = (true, sound.is_none());
    let words = ("load sound", Text::LoadSound.name());
    let pressed = actions::key(ui, key, words, look, tokens);
    crate::app::near(ui, &pressed);
    if pressed.clicked() {
        asks.actions.push(Action::Page(Ask::Sound(block)));
    }
}
