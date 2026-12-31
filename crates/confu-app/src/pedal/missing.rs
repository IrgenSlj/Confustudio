//! The plate that stands in for a pedal this build doesn't know: its place
//! on the board, and a note that says why it has no controls.

use confu_song::{Block, Topology, descriptor};
use confu_widgets::strings::Text;
use confu_widgets::style::colour;
use confu_widgets::tokens::Tokens;
use egui::accesskit::Role;
use egui::{Pos2, Rect, Ui, vec2};

use super::{TITLE_X, WIDTH, coat, screws};
use crate::fittings::{INK, Pen, words};

/// The plate's height in a side panel, and where its note starts, in the
/// rack's units.
pub const HEIGHT: f32 = 160.0;
const TITLE_Y: f32 = 42.5;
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
    let pen = Pen {
        painter: &painter,
        u,
    };
    coat(pen, rect, colour(tokens.pedal.paper), tokens);
    screws(pen, rect);
    let name = descriptor(block.module).map_or(block.module, |d| d.name);
    let title = at + vec2(TITLE_X, TITLE_Y) * u;
    let module = topology.missing.get(&block.id);
    let note = Text::NewerPedal.with(module.map_or("", String::as_str));
    let wide = (WIDTH - 2.0 * TITLE_X) * u;
    let lines = painter.layout(note.clone(), words(NOTE_TYPE * u), INK, wide);
    let note_at = at + vec2(TITLE_X, NOTE_Y) * u;
    let under = Rect::from_min_size(note_at, lines.size());
    painter.galley(note_at, lines, INK);
    pen.title((title, None, 1.0), [name, ""], None);
    let shown = rect.intersect(clip);
    let id = block.id;
    crate::sliders::node(ui, shown, &format!("missing {id}"), (Role::Group, name));
    let (salt, said) = (format!("missing note {id}"), (Role::Label, &*note));
    crate::sliders::node(ui, under.intersect(clip), &salt, said);
}
