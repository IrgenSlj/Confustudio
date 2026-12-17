//! Printed relief: the room's dot grid under the device, the pads' fine
//! dot grid and the side tabs' diagonal lines. Each is one small tile
//! repeated over its area as one textured shape, so thousands of dots
//! cost one quad. A tile is drawn at the screen's own pixels, kept in the
//! context's memory, and drawn again only when the zoom changes it.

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
        cached(ctx, Id::unique(("print", cell, dot)), || {
            image(cell, dot as f32 / 16.0)
        })
    }
}
/// Diagonal relief lines at 45°, rising to the right: a `light` line and
/// a `shade` line, each `line` points wide, the pair every `period`
/// points across them.
#[derive(Clone, Copy, Debug)]
pub struct Hatched {
    /// From one light line to the next, across them, in points.
    pub period: f32,
    /// A line's width, in points.
    pub line: f32,
    /// The lit line's colour.
    pub light: Rgba,
    /// The shaded line's colour, half a period on.
    pub shade: Rgba,
}

impl Hatched {
    /// Lays the lines over `rect` with `corners`, placed from `origin`.
    pub fn paint(self, painter: &Painter, (rect, corners): (Rect, CornerRadius), origin: Pos2) {
        if self.period > 0.0 && self.line > 0.0 {
            painter.add(self.shape(painter.ctx(), (rect, corners), origin));
        }
    }

    /// The lines over `rect` with `corners`, placed from `origin`, as a
    /// shape to keep; the period and the line must be above zero.
    pub fn shape(
        self,
        ctx: &Context,
        (rect, corners): (Rect, CornerRadius),
        origin: Pos2,
    ) -> RectShape {
        // Along a row the lines repeat every period times √2.
        let span = self.period * core::f32::consts::SQRT_2;
        let ppp = ctx.pixels_per_point();
        let cell = (span * ppp).round().max(2.0) as usize;
        let line = (self.line * core::f32::consts::SQRT_2 * ppp * 16.0).round() as usize;
        let key = Id::unique(("hatch", cell, line, colour(self.light), colour(self.shade)));
        let id = cached(ctx, key, || {
            hatch(cell, line as f32 / 16.0, [self.light, self.shade])
        });
        let at = |p: Pos2| ((p - origin) / span).to_pos2();
        let uv = Rect::from_min_max(at(rect.min), at(rect.max));
        RectShape::filled(rect, corners, Color32::WHITE).with_texture(id, uv)
    }
}

/// A `cell`-pixel tile crossed by two diagonal lines `width` pixels wide
/// along a row, `inks[0]` and `inks[1]` half a tile apart.
fn hatch(cell: usize, width: f32, inks: [Rgba; 2]) -> ColorImage {
    let mut image = ColorImage::filled([cell, cell], Color32::TRANSPARENT);
    let n = cell as f32;
    for y in 0..cell {
        for x in 0..cell {
            // Where the pixel's centre sits along a row, against each line.
            let u = (x as f32 + y as f32 + 1.0) % n;
            for (k, ink) in inks.into_iter().enumerate() {
                let centre = n * (0.25 + 0.5 * k as f32);
                let d = (u - centre).abs().min(n - (u - centre).abs());
                let cover = (width / 2.0 + 0.5 - d).clamp(0.0, 1.0);
                if cover > 0.0 {
                    image[(x, y)] = colour(ink).gamma_multiply(cover);
                }
            }
        }
    }
    image
}

/// The tile kept under `key`, made by `make` the first time: linear and
/// repeating.
fn cached(ctx: &Context, key: Id, make: impl FnOnce() -> ColorImage) -> TextureId {
    if let Some(tile) = ctx.data(|d| d.get_temp::<TextureHandle>(key)) {
        return tile.id();
    }
    let options = TextureOptions {
        wrap_mode: TextureWrapMode::Repeat,
        ..TextureOptions::LINEAR
    };
    let tile = ctx.load_texture("print", make(), options);
    let id = tile.id();
    ctx.data_mut(|d| d.insert_temp(key, tile));
    id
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
