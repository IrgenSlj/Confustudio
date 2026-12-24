//! A board's painted parts: each laid out once from its own corner, to be
//! moved where it stands. A mode that draws the same knob many times, or
//! in its places, keeps its parts from frame to frame.

use confu_widgets::board::{Board, Faces};
use confu_widgets::paint;
use confu_widgets::tokens::Tokens;
use egui::emath::TSTransform;
use egui::epaint::Shape;
use egui::{Context, FontFamily, Id, Pos2, TextureHandle, TextureId, Ui};

use crate::look::Look;

/// The parts of one paint list, by the names of its controls.
pub struct Parts {
    /// The look they wear, by its id.
    look: u64,
    board: Board,
    /// Held while the shapes are drawn.
    atlas: TextureHandle,
    /// Pixels a point the shapes are feathered for, and how full the font
    /// atlas stood once their words were laid out: less now, and it was
    /// cleared.
    density: f32,
    fill: f32,
    shapes: Vec<Vec<Shape>>,
}

impl Parts {
    /// The parts of `list` in the `look` of `tokens`: `was` while it still
    /// fits.
    pub fn kept(
        was: Option<Self>,
        ctx: &Context,
        list: List,
        (tokens, look): (&Tokens, u64),
    ) -> Self {
        let density = ctx.pixels_per_point();
        let fill = || ctx.fonts(|f| f.font_atlas_fill_ratio());
        let (board, atlas) = match was.filter(|p| p.look == look) {
            Some(parts) if parts.density == density && parts.fill <= fill() => return parts,
            Some(parts) => (parts.board, parts.atlas),
            None => {
                let board = Board::parse(list.text(), tokens).expect("the built-in parts read");
                let atlas = board.atlas(ctx);
                (board, atlas)
            }
        };
        ctx.data_mut(|d| d.insert_temp(list.worn_at(), atlas.id()));
        let part = |control| shapes(ctx, &board, control, (density, &atlas));
        Self {
            look,
            density,
            shapes: (0..board.controls.len() as u16).map(part).collect(),
            fill: fill(),
            board,
            atlas,
        }
    }

    /// Gives the part `name` the text `words`.
    pub fn reword(&mut self, ctx: &Context, name: &str, words: &str) {
        let part = self.board.control(name);
        debug_assert!(part.is_some(), "no part named {name}");
        if let Some(part) = part.filter(|&part| self.board.reword(part, words)) {
            let look = (self.density, &self.atlas);
            self.shapes[usize::from(part)] = shapes(ctx, &self.board, part, look);
        }
    }

    /// Paints the part `name` with its corner at `at`, `scale` its size.
    pub fn stand(&self, ui: &Ui, name: &str, at: Pos2, scale: f32) {
        let part = self.board.control(name);
        debug_assert!(part.is_some(), "no part named {name}");
        let shapes = part.map_or(&[][..], |n| &self.shapes[usize::from(n)]);
        paint::moved(ui, TSTransform::new(at.to_vec2(), scale), |ui| {
            ui.painter().extend(shapes.iter().cloned());
        });
    }
}

/// A paint list the groovebox keeps parts of.
#[derive(Clone, Copy, Debug, Hash, PartialEq, Eq)]
pub enum List {
    /// The performance strip's.
    Strip,
    /// The mixer's.
    Mixer,
}

impl List {
    /// The board itself.
    pub fn text(self) -> &'static str {
        match self {
            List::Strip => crate::perform::LIST,
            List::Mixer => crate::mixer::draw::LIST,
        }
    }

    /// Where the texture its parts last wore is kept.
    fn worn_at(self) -> Id {
        Id::unique(("parts worn", self))
    }
}

/// The textures the groovebox's parts last wore, each beside the one they
/// wear in `own`.
pub fn worn(ctx: &Context, own: &Look) -> Vec<(TextureId, TextureId)> {
    let worn = |list: List| ctx.data(|d| d.get_temp(list.worn_at()));
    ([List::Strip, List::Mixer].into_iter())
        .filter_map(|list| Some((worn(list)?, own.ramps(ctx, list).id())))
        .collect()
}

/// What paints one part of `board` from its own corner.
fn shapes(
    ctx: &Context,
    board: &Board,
    control: u16,
    (density, atlas): (f32, &TextureHandle),
) -> Vec<Shape> {
    let faces = Faces {
        sans: FontFamily::Proportional,
        mono: FontFamily::Monospace,
        display: FontFamily::Name(crate::fonts::DISPLAY.into()),
    };
    let at = (Pos2::ZERO, density, atlas);
    board.shapes(ctx, &faces, at, |_, p| p.control == Some(control))
}

#[cfg(test)]
mod tests {
    use super::*;
    use confu_widgets::tokens::{Rgba, STUDIO};

    /// Kept parts wear a new colour at once, not only a new theme.
    #[test]
    fn parts_follow_the_colours_of_their_look() {
        let ctx = Context::default();
        ctx.set_fonts(crate::fonts::fonts());
        ctx.run_ui(Default::default(), |_| {})
            .textures_delta
            .clear();
        let list = List::Strip;
        let mut tokens = Tokens::built_in(STUDIO).expect("a theme");
        let was = Parts::kept(None, &ctx, list, (&tokens, 1));
        let before = format!("{:?}", was.shapes);
        let same = Parts::kept(Some(was), &ctx, list, (&tokens, 1));
        assert_eq!(format!("{:?}", same.shapes), before);
        tokens.colours.key_strip = Rgba::hex(0x12_34_56_ff);
        let turned = Parts::kept(Some(same), &ctx, list, (&tokens, 2));
        assert_ne!(format!("{:?}", turned.shapes), before);
    }
}
