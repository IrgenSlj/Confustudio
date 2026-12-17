//! Printed dots: the room's grid under the device and the pads' fine
//! grid. A small tile with one white square dot repeats over the whole
//! area as one textured shape tinted with the dots' colour, so a grid of
//! thousands of dots costs one quad. The tile is drawn at the screen's
//! own pixels for its pitch, kept in the context's memory, and drawn
//! again only when the zoom changes it.

use egui::epaint::{CornerRadius, RectShape};
use egui::{
    Color32, ColorImage, Context, Id, Painter, Pos2, Rect, TextureHandle, TextureId,
    TextureOptions, TextureWrapMode,
};

use crate::style::colour;
use crate::tokens::Rgba;

/// A grid of `size`-point square dots every `pitch` points.
#[derive(Clone, Copy)]
pub struct Dotted {
    /// From one dot to the next, in points.
    pub pitch: f32,
    /// A dot's side, in points.
    pub size: f32,
}

impl Dotted {
    /// Lays the grid over `rect` with `corners` in `ink`, its dots placed
    /// from `origin`.
    pub fn paint(
        self,
        painter: &Painter,
        (rect, corners): (Rect, CornerRadius),
        ink: Rgba,
        origin: Pos2,
    ) {
        if ink.a == 0 || self.pitch <= 0.0 || self.size <= 0.0 {
            return;
        }
        let id = self.tile(painter.ctx());
        let at = |p: Pos2| ((p - origin) / self.pitch).to_pos2();
        let uv = Rect::from_min_max(at(rect.min), at(rect.max));
        painter.add(RectShape::filled(rect, corners, colour(ink)).with_texture(id, uv));
    }

    /// The tile at the screen's pixels: a cell of whole pixels, the dot's
    /// coverage at its centre.
    fn tile(self, ctx: &Context) -> TextureId {
        let ppp = ctx.pixels_per_point();
        let cell = (self.pitch * ppp).round().max(2.0) as usize;
        // A sixteenth of a pixel is as fine as the dot's edge needs.
        let dot = (self.size * ppp * 16.0).round() as usize;
        let key = Id::unique(("print", cell, dot));
        if let Some(tile) = ctx.data(|d| d.get_temp::<TextureHandle>(key)) {
            return tile.id();
        }
        let options = TextureOptions {
            wrap_mode: TextureWrapMode::Repeat,
            ..TextureOptions::LINEAR
        };
        let tile = ctx.load_texture("print", image(cell, dot as f32 / 16.0), options);
        let id = tile.id();
        ctx.data_mut(|d| d.insert_temp(key, tile));
        id
    }
}

/// A `cell`-pixel tile with a white square of `dot` pixels at its centre,
/// each pixel as opaque as the square covers it.
fn image(cell: usize, dot: f32) -> ColorImage {
    let mut image = ColorImage::filled([cell, cell], Color32::TRANSPARENT);
    let half = cell as f32 / 2.0;
    let (from, to) = (half - dot / 2.0, half + dot / 2.0);
    let cover = |p: usize| ((p as f32 + 1.0).min(to) - (p as f32).max(from)).clamp(0.0, 1.0);
    for y in 0..cell {
        for x in 0..cell {
            image[(x, y)] = Color32::from_white_alpha((cover(x) * cover(y) * 255.0).round() as u8);
        }
    }
    image
}

#[cfg(test)]
mod tests {
    use super::image;

    #[test]
    fn a_tile_holds_one_dot_as_wide_as_asked() {
        // 14 px cell, 2.2 px dot: two whole pixels and two tenths.
        let tile = image(14, 2.2);
        let covered: f32 = (0..14).map(|x| f32::from(tile[(x, 7)].a()) / 255.0).sum();
        assert!((covered - 2.2).abs() < 0.02, "{covered}");
        assert_eq!(tile[(0, 0)].a(), 0);
    }
}
