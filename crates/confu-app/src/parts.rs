//! A board's painted parts: each laid out once from its own corner, to be
//! moved where it stands. A mode that draws the same knob many times, or
//! in its places, keeps its parts from frame to frame.

use confu_widgets::board::{Board, Faces};
use confu_widgets::paint;
use confu_widgets::tokens::{STAGE, Tokens};
use egui::emath::TSTransform;
use egui::epaint::Shape;
use egui::{Context, FontFamily, Pos2, TextureHandle, Ui};

/// The parts of one paint list, by the names of its controls.
pub struct Parts {
    stage: bool,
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
    /// The parts of `list` in `tokens`' look: `was` while it still fits.
    pub fn kept(was: Option<Self>, ctx: &Context, list: &str, tokens: &Tokens) -> Self {
        let stage = tokens.theme == STAGE;
        let density = ctx.pixels_per_point();
        let fill = || ctx.fonts(|f| f.font_atlas_fill_ratio());
        let (board, atlas) = match was.filter(|p| p.stage == stage) {
            Some(parts) if parts.density == density && parts.fill <= fill() => return parts,
            Some(parts) => (parts.board, parts.atlas),
            None => {
                let board = Board::parse(list, tokens).expect("the built-in parts read");
                let atlas = board.atlas(ctx);
                (board, atlas)
            }
        };
        let faces = Faces {
            sans: FontFamily::Proportional,
            mono: FontFamily::Monospace,
            display: FontFamily::Name(crate::view::DISPLAY.into()),
        };
        let part = |control: usize| {
            let at = (Pos2::ZERO, density, &atlas);
            board.shapes(ctx, &faces, at, |_, p| {
                p.control.map(usize::from) == Some(control)
            })
        };
        Self {
            stage,
            density,
            shapes: (0..board.controls.len()).map(part).collect(),
            fill: fill(),
            board,
            atlas,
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
