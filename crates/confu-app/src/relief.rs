//! The name on the head, pressed into the body: CONFU as a hollow, the
//! product's word as an engraved line. Each word is a picture of its light
//! and shade alone, so the body shows through it, and one that was drawn
//! for a lighter body lights a dark one wrongly: there are four to choose
//! from.

use confu_widgets::tokens::{Rgba, Tokens};
use egui::{Color32, Context, Painter, Rect, TextureId, vec2};

use crate::prints;
use crate::set::Product;

/// The bodies the pictures were drawn on.
const BODIES: [(&str, Rgba); 4] = [
    ("studio", Rgba::hex(0xd4_d1_ce_ff)),
    ("stage", Rgba::hex(0x15_20_3c_ff)),
    ("orange", Rgba::hex(0xe2_54_1a_ff)),
    ("green", Rgba::hex(0x00_28_18_ff)),
];
/// Where the words start, from the device's corner, how wide each picture
/// is and how tall both are.
const WORDS: [(f32, f32); 2] = [(19.5, 164.0), (183.5, 150.0)];
const TOP: f32 = 43.0;
const TALL: f32 = 56.0;

/// The body among [`BODIES`] that `body` is nearest to.
fn nearest(body: Rgba) -> &'static str {
    let off = |to: Rgba| {
        [(body.r, to.r), (body.g, to.g), (body.b, to.b)]
            .map(|(a, b)| u32::from(a.abs_diff(b)).pow(2))
            .iter()
            .sum::<u32>()
    };
    let near = BODIES.iter().min_by_key(|(_, to)| off(*to));
    near.map_or(BODIES[0].0, |(name, _)| name)
}

/// The pictures of a product's two words on the body of `tokens`.
fn pictures(tokens: &Tokens, product: Product) -> [String; 2] {
    let word = match product {
        Product::Gb1 => "studio",
        Product::Pl1 => "player",
        Product::Mx1(_) => "mixer",
    };
    let body = nearest(tokens.colours.body);
    ["confu", word].map(|word| format!("name-{body}-{word}"))
}

/// Presses `product`'s name into the device at `device`.
pub fn press(painter: &Painter, tokens: &Tokens, device: Rect, product: Product) {
    let dark = ["stage", "green"].contains(&nearest(tokens.colours.body));
    let extra = if dark {
        lift(painter.pixels_per_point())
    } else {
        0.0
    };
    for (name, (x, wide)) in pictures(tokens, product).iter().zip(WORDS) {
        let place = Rect::from_min_size(device.min + vec2(x, TOP), vec2(wide, TALL));
        prints::turned(painter, (place, 0.0), (name, prints::WHOLE));
        if extra > 0.0 && painter.clip_rect().intersects(place) {
            let mut mesh = prints::mesh(painter.ctx(), (place, 0.0), (name, prints::WHOLE));
            // Without alpha it only adds: the light goes on, the shade not.
            let light = Color32::WHITE.gamma_multiply(extra).additive();
            mesh.vertices.iter_mut().for_each(|v| v.color = light);
            painter.add(mesh);
        }
    }
}

/// How much of its light a name on a dark body needs once more, `density`
/// pixels a unit: drawn small, the light and the shade of a thin line fall
/// on one pixel and put each other out.
fn lift(density: f32) -> f32 {
    ((1.2 - density) / 0.6).clamp(0.0, 1.0)
}

/// The pictures of a groovebox in the look `worn`, each beside the one it
/// has in the look `own`.
pub fn worn(ctx: &Context, worn: &Tokens, own: &Tokens) -> [(TextureId, TextureId); 2] {
    let [from, to] = [worn, own].map(|look| pictures(look, Product::Gb1));
    std::array::from_fn(|i| (prints::texture(ctx, &from[i]), prints::texture(ctx, &to[i])))
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn a_name_drawn_small_gets_more_light() {
        assert_eq!([2.0, 1.2, 0.6, 0.3].map(lift), [0.0, 0.0, 1.0, 1.0]);
        assert!((lift(0.9) - 0.5).abs() < 1e-3);
    }

    /// Each picture is there, and a body none was drawn for wears one of
    /// its own brightness.
    #[test]
    fn every_body_has_a_relief() {
        for (name, body) in BODIES {
            assert_eq!(nearest(body), name);
            for word in ["confu", "studio", "player", "mixer"] {
                let file = format!("../../assets/prints/name-{name}-{word}.webp");
                let at = std::path::Path::new(env!("CARGO_MANIFEST_DIR")).join(file);
                assert!(at.is_file(), "{}", at.display());
            }
        }
        for (light, body) in [
            (true, 0xfc_fb_f9_ff),
            (true, 0xc9_d2_e8_ff),
            (false, 0x24_23_23_ff),
        ] {
            let bright = nearest(Rgba::hex(body)) == "studio";
            assert_eq!(bright, light, "{body:08x}");
        }
    }
}
