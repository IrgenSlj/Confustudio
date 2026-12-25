//! A track's wave: the peaks of its low, middle and high band, mirrored
//! on the centre line, low behind and high in front. A band's colour at a
//! height is a lookup in one small texture, so a point along the wave
//! costs two corners a band.

use confu_assets::wave::BANDS;
use confu_widgets::style::colour;
use confu_widgets::tokens::Tokens;
use egui::{
    Color32, ColorImage, Id, Mesh, Painter, Rect, Shape, TextureHandle, TextureId, TextureOptions,
    Ui, pos2, remap_clamp,
};

/// The lookup's rows, from a wave's top to its foot; its columns are the
/// bands.
const ROWS: usize = 65;
/// Where a band's three colours stand, from its peak to the centre line.
const STOPS: [f32; 3] = [0.0, 0.6, 1.0];

/// How a wave stands in its box.
#[derive(Clone, Copy, PartialEq)]
pub enum Stands {
    /// Mirrored on its middle.
    Mirrored,
    /// Its upper half alone, on the box's foot.
    OnFloor,
}

/// The bands' colours, made once a look.
pub fn lookup(ui: &Ui, tokens: &Tokens) -> TextureId {
    let d = &tokens.deck;
    let bands = [
        [d.wave_low_0, d.wave_low_1, d.wave_low_2],
        [d.wave_mid_0, d.wave_mid_1, d.wave_mid_2],
        [d.wave_high_0, d.wave_high_1, d.wave_high_2],
    ]
    .map(|band| band.map(colour));
    let id = Id::unique("wave colours");
    let made: Option<([[Color32; 3]; BANDS], TextureHandle)> = ui.data(|d| d.get_temp(id));
    if let Some((of, texture)) = made
        && of == bands
    {
        return texture.id();
    }
    let shade = |band: [Color32; 3], row: usize| {
        let t = row as f32 / (ROWS - 1) as f32;
        let t = 2.0 * t.min(1.0 - t);
        let half = usize::from(t > STOPS[1]);
        let part = remap_clamp(t, STOPS[half]..=STOPS[half + 1], 0.0..=1.0);
        band[half].lerp_to_gamma(band[half + 1], part)
    };
    let pixels = (0..ROWS).flat_map(|row| bands.map(|band| shade(band, row)));
    let image = ColorImage::new([BANDS, ROWS], pixels.collect());
    let texture = (ui.ctx()).load_texture("wave colours", image, TextureOptions::LINEAR);
    let shown = texture.id();
    ui.data_mut(|d| d.insert_temp(id, (bands, texture)));
    shown
}

/// Draws in `rect` the wave whose bands reach `peaks`, 0 to 1, at a
/// distance from its left, a point at a time.
pub fn draw(
    painter: &Painter,
    colours: TextureId,
    (rect, stands): (Rect, Stands),
    peaks: &dyn Fn(f32) -> [f32; BANDS],
) {
    let points = rect.width().round().max(1.0) as u32;
    let mut mesh = Mesh::with_texture(colours);
    let row = |t: f32| (t * (ROWS - 1) as f32 + 0.5) / ROWS as f32;
    for band in 0..BANDS {
        let u = (band as f32 + 0.5) / BANDS as f32;
        let first = mesh.vertices.len() as u32;
        for i in 0..=points {
            let along = rect.width() * i as f32 / points as f32;
            let reach = peaks(along)[band].clamp(0.0, 1.0) / 2.0;
            let foot = match stands {
                Stands::Mirrored => 0.5 + reach,
                Stands::OnFloor => 0.5,
            };
            for t in [0.5 - reach, foot] {
                let down = match stands {
                    Stands::Mirrored => t,
                    Stands::OnFloor => 2.0 * t,
                };
                mesh.vertices.push(egui::epaint::Vertex {
                    pos: pos2(rect.left() + along, rect.top() + down * rect.height()),
                    uv: pos2(u, row(t)),
                    color: Color32::WHITE,
                });
            }
            if i > 0 {
                let at = first + 2 * i;
                mesh.add_triangle(at - 2, at - 1, at);
                mesh.add_triangle(at - 1, at, at + 1);
            }
        }
    }
    painter.add(Shape::mesh(mesh));
}
