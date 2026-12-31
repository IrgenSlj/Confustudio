//! The plate that stands in for a pedal this build doesn't know: its place
//! on the board, and a note that says why it has no controls.

use confu_song::{Block, Topology, descriptor};
use confu_widgets::strings::Text;
use confu_widgets::style::colour;
use confu_widgets::tokens::Tokens;
use egui::accesskit::Role;
use egui::{Pos2, Rect, Ui, vec2};

use super::{DECAL, TITLE_TYPE, TITLE_X, TITLE_Y, WIDTH, decal, font, plate, print_ink};

/// The plate's height in a side panel, and where its note starts, in the
/// rack's units.
pub const HEIGHT: f32 = 160.0;
const NOTE_Y: f32 = 74.0;
const NOTE_TYPE: f32 = 13.0;

/// Draws `block`'s plate with its top left at `at`, `u` points a unit,
/// clipped to `clip`, `tall` units high.
pub fn show(
    ui: &mut Ui,
    (at, u, clip): (Pos2, f32, Rect),
    tall: f32,
    (topology, block): (&Topology, &Block),
    tokens: &Tokens,
) {
    let rect = Rect::from_min_size(at, vec2(WIDTH, tall) * u);
    if !clip.intersects(rect) {
        return;
    }
    let painter = ui.painter_at(clip);
    plate(
        &painter,
        rect,
        u,
        (tokens.colours.grey_400, tokens.pedal.paper),
        tokens,
    );
    let name = descriptor(block.module).map_or(block.module, |d| d.name);
    let title = at + vec2(TITLE_X, TITLE_Y[0]) * u;
    let size = (u, TITLE_TYPE, DECAL);
    decal(&painter, (title, name.to_uppercase()), size, tokens);
    let module = topology.missing.get(&block.id);
    let note = Text::NewerPedal.with(module.map_or("", String::as_str));
    let ink = colour(print_ink(tokens));
    let wide = (WIDTH - 2.0 * TITLE_X) * u;
    let words = painter.layout(note.clone(), font(NOTE_TYPE * u), ink, wide);
    let note_at = at + vec2(TITLE_X, NOTE_Y) * u;
    let lines = Rect::from_min_size(note_at, words.size());
    painter.galley(note_at, words, ink);
    let shown = rect.intersect(clip);
    let id = block.id;
    crate::sliders::node(ui, shown, &format!("missing {id}"), (Role::Group, name));
    let (salt, said) = (format!("missing note {id}"), (Role::Label, &*note));
    crate::sliders::node(ui, lines.intersect(clip), &salt, said);
}
