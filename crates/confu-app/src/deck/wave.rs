//! A track's wave: the peaks of its low, middle and high band, mirrored
//! on the centre line, low behind and high in front. A band's colour at a
//! height is a lookup in one small texture, so a point along the wave
//! costs two corners a band.

use confu_widgets::style::colour;
use confu_widgets::tokens::Tokens;
use egui::{
    Color32, ColorImage, Id, Mesh, Painter, Rect, Shape, TextureHandle, TextureId, TextureOptions,
    Ui, pos2, remap_clamp,
};

/// The lookup's rows, from a wave's top to its foot, and its columns, a
/// band each.
const ROWS: usize = 65;
const BANDS: usize = 3;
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

/// The example track close up, `beat` beats from a bar line: a kick on
/// every beat, a clap on every other, a bass and a hat between them.
/// `stabs` is how loud its chords play.
pub fn close(beat: f32, stabs: f32) -> [f32; BANDS] {
    let decay = |every: f32, from: f32, fall: f32| {
        (-fall * (beat / every - from).rem_euclid(1.0) * every).exp()
    };
    let grain = 0.86 + 0.14 * noise((beat * 60.0).floor());
    let low = decay(1.0, 0.0, 5.5).max(0.5 * decay(1.0, 0.5, 2.6));
    let clap = decay(2.0, 0.5, 4.5);
    let sixteenth = (4.0 * beat).floor().rem_euclid(16.0);
    let stab = match sixteenth as u8 {
        4 | 7 | 10 => 0.42,
        5 | 6 | 11 => 0.3,
        _ => 0.0,
    } * decay(0.25, 0.0, 3.0);
    let pad = 0.15 + 0.05 * (beat * std::f32::consts::TAU / 16.0).sin();
    let mid = pad.max(stabs * stab.max(0.52 * clap));
    let high = (0.26 * decay(1.0, 0.5, 5.0)).max(0.07 * decay(0.25, 0.0, 9.0));
    [0.95 * low * grain, mid * grain, high.max(0.03)]
}

/// The example track's parts: where each ends, from 0 to 1, how high its
/// low band stands, its middle at its start and end, and its high.
const PARTS: [(f32, f32, [f32; 2], f32); 8] = [
    (0.06, 0.72, [0.0, 0.0], 0.15),
    (0.25, 0.8, [0.3, 0.3], 0.17),
    (0.33, 0.0, [0.18, 0.4], 0.07),
    (0.58, 0.84, [0.5, 0.5], 0.25),
    (0.66, 0.0, [0.17, 0.32], 0.07),
    (0.88, 0.84, [0.5, 0.5], 0.25),
    (0.97, 0.72, [0.0, 0.0], 0.13),
    (1.0, 0.72, [0.0, 0.0], 0.13),
];

/// The example track whole, at `t` from its start, 0, to its end, 1.
pub fn whole(t: f32) -> [f32; BANDS] {
    let i = PARTS.partition_point(|p| p.0 < t).min(PARTS.len() - 1);
    let from = if i == 0 { 0.0 } else { PARTS[i - 1].0 };
    let (to, low, [mid, rise], high) = PARTS[i];
    let along = remap_clamp(t, from..=to, 0.0..=1.0);
    let fade = if i == PARTS.len() - 1 {
        1.0 - along
    } else {
        1.0
    };
    let grain = |salt: f32| 0.85 + 0.15 * noise((t * 760.0).floor() + salt);
    [
        low * grain(0.0) * fade,
        (mid + (rise - mid) * along) * grain(0.3) * fade,
        high * grain(0.6) * fade,
    ]
}

/// A number from 0 to 1 that looks drawn by chance, always the same at `n`.
fn noise(n: f32) -> f32 {
    ((n * 12.9898).sin() * 43_758.547).rem_euclid(1.0)
}
