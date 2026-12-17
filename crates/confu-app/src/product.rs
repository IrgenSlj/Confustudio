//! The products on the bench: GB-1, the groovebox; PL-1, the player;
//! MX-1, the mixer with one to four channels, narrower for each one fewer.
//! A test switch above the device's top edge picks one, until the setups
//! that put several on the bench arrive.

use std::sync::{Arc, OnceLock};

use egui::epaint::Shape;
use egui::{Align2, FontFamily, Id, Order, Pos2, Rect, Stroke, TextureHandle, Ui, Vec2, vec2};

use confu_widgets::board::{Board, Faces};
use confu_widgets::style::{colour, round};
use confu_widgets::tokens::{STAGE, STUDIO, Tokens};

use crate::app::Action;
use crate::sisters::{self, Live};
use crate::stage::{DEVICE, TOP};

/// One product, as the bench shows it.
#[derive(Clone, Copy, Debug, Default, PartialEq, Eq)]
pub enum Product {
    /// The groovebox.
    #[default]
    Groovebox,
    /// The player.
    Player,
    /// The mixer, with this many channels, 1 to [`CHANNELS`].
    Mixer(u8),
}

/// The mixer's most channels.
pub const CHANNELS: u8 = 4;
/// One mixer channel's width, in points.
const CHANNEL: f32 = 131.88;
/// The mixer's width outside its channels: mic and headphones on the
/// left, master and effects on the right.
const MIXER_SIDES: f32 = DEVICE.x - CHANNEL * CHANNELS as f32;

impl Product {
    /// Every choice on the switch, in its order.
    pub const ALL: [Self; 6] = [
        Self::Groovebox,
        Self::Player,
        Self::Mixer(1),
        Self::Mixer(2),
        Self::Mixer(3),
        Self::Mixer(4),
    ];

    /// The design size, in points. Every product stands as tall as GB-1,
    /// so any of them line up side by side.
    pub fn size(self) -> Vec2 {
        match self {
            Self::Groovebox | Self::Player => DEVICE,
            Self::Mixer(n) => vec2(MIXER_SIDES + CHANNEL * f32::from(n), DEVICE.y),
        }
    }

    /// The name on the switch.
    pub fn name(self) -> &'static str {
        match self {
            Self::Groovebox => "GB-1",
            Self::Player => "PL-1",
            Self::Mixer(1) => "MX-1 ·1",
            Self::Mixer(2) => "MX-1 ·2",
            Self::Mixer(3) => "MX-1 ·3",
            Self::Mixer(_) => "MX-1 ·4",
        }
    }
}

/// The test switch, centred above `device`, at its own size in pixels
/// whatever the zoom.
pub fn switch(
    ui: &Ui,
    tokens: &Tokens,
    (device, scale): (Rect, f32),
    on: Product,
) -> Option<Action> {
    let (c, s) = (&tokens.colours, &tokens.sizes);
    let point = 1.0 / scale;
    let label = &tokens.styles.label_11;
    let mut picked = None;
    egui::Area::new(Id::unique("product switch"))
        .order(Order::Foreground)
        .pivot(Align2::CENTER_BOTTOM)
        .fixed_pos(device.center_top() - vec2(0.0, s.space_2 * point))
        .constrain(false)
        .show(ui.ctx(), |ui| {
            ui.spacing_mut().item_spacing = vec2(s.space_1, 0.0) * point;
            ui.spacing_mut().button_padding = vec2(s.space_3, 0.0) * point;
            ui.horizontal(|ui| {
                for product in Product::ALL {
                    let lit = product == on;
                    let ink = if lit { c.milk_50 } else { c.ink };
                    let word = egui::RichText::new(product.name())
                        .size(label.size * point)
                        .color(colour(ink));
                    let key = egui::Button::new(word)
                        .fill(colour(if lit { c.ink_900 } else { c.body }))
                        .stroke(Stroke::NONE)
                        .corner_radius(round(s.radius_round))
                        .min_size(vec2(0.0, (TOP - 2.0 * s.space_2) * point));
                    if ui.add(key).clicked() && !lit {
                        picked = Some(Action::Product(product));
                    }
                }
            });
        });
    picked
}

/// The sister faces' files, by the names the page fetches them under:
/// each product's paint list, then its control sheet.
pub const FILES: [&str; 6] = [
    "pl1",
    "pl1-controls",
    "mx1-1ch",
    "mx1-2ch",
    "mx1-4ch",
    "mx1-controls",
];

/// The files the page has handed in.
static GIVEN: [OnceLock<Box<str>>; 6] = [const { OnceLock::new() }; 6];

/// Takes the face file `name`, for good: whether it is one, and new.
pub fn give(name: &str, text: &str) -> bool {
    let at = FILES.iter().position(|&f| f == name);
    at.is_some_and(|at| GIVEN[at].set(text.into()).is_ok())
}

/// The face file `FILES[at]`, once the page has handed it in. Outside a
/// browser it is built in.
fn file(at: usize) -> Option<&'static str> {
    #[cfg(not(target_arch = "wasm32"))]
    const BUILT_IN: [&str; 6] = [
        include_str!("../../../assets/boards/pl1.json"),
        include_str!("../../../assets/boards/pl1-controls.json"),
        include_str!("../../../assets/boards/mx1-1ch.json"),
        include_str!("../../../assets/boards/mx1-2ch.json"),
        include_str!("../../../assets/boards/mx1-4ch.json"),
        include_str!("../../../assets/boards/mx1-controls.json"),
    ];
    let given = GIVEN[at].get().map(|s| &**s);
    #[cfg(not(target_arch = "wasm32"))]
    let given = given.or(Some(BUILT_IN[at]));
    given
}

/// The board of `product` in the stage look or the studio one, with its
/// control sheet, read on first use and kept; none for GB-1, which draws
/// itself, nor before the page hands its files in. Its colours take the
/// built-in tokens.
pub(crate) fn board(product: Product, stage: bool) -> Option<&'static Board> {
    static BOARDS: [OnceLock<Option<Board>>; 8] = [const { OnceLock::new() }; 8];
    let (at, json, sheet) = match product {
        Product::Player => (0, 0, 1),
        Product::Mixer(1) => (2, 2, 5),
        Product::Mixer(2) => (4, 3, 5),
        Product::Mixer(4) => (6, 4, 5),
        // The design draws no three-channel mixer: four less the last.
        Product::Mixer(3) => {
            static THREE: [OnceLock<Option<Board>>; 2] = [const { OnceLock::new() }; 2];
            let four = board(Product::Mixer(4), stage)?;
            let three = THREE[usize::from(stage)].get_or_init(|| four.without_channel(4));
            return three.as_ref();
        }
        _ => return None,
    };
    let (json, sheet) = (file(json)?, file(sheet)?);
    let read = || {
        let tokens = Tokens::built_in(if stage { STAGE } else { STUDIO }).ok()?;
        Board::parse_with(json, sheet, &tokens).ok()
    };
    BOARDS[at + usize::from(stage)].get_or_init(read).as_ref()
}

/// A face painted once for a place and a zoom, and the ramps it reads.
#[derive(Clone)]
struct Painted {
    key: (Product, bool, Pos2, f32),
    /// How full the font atlas stood once its words were laid out: less
    /// now, and the atlas was cleared, its words pointing into nothing.
    fill: f32,
    shapes: Arc<Vec<Shape>>,
    live: Arc<Live>,
    /// Held while the shapes are drawn.
    _atlas: TextureHandle,
}

/// The face of a sister product on `device` at `scale` pixels a point:
/// its board past the chassis, which GB-1's own code draws, less the
/// controls a finger works, which it hands back to draw as they stand.
pub fn face(ui: &Ui, tokens: &Tokens, (device, scale): (Rect, f32), product: Product) -> Arc<Live> {
    let stage = tokens.theme == STAGE;
    let Some(board) = board(product, stage) else {
        let ink = colour(tokens.colours.ink);
        let font = egui::FontId::proportional(48.0);
        ui.painter().text(
            device.center(),
            Align2::CENTER_CENTER,
            product.name(),
            font,
            ink,
        );
        return Arc::default();
    };
    let key = (product, stage, device.min, scale);
    let id = Id::unique("sister face");
    let fill = || ui.ctx().fonts(|f| f.font_atlas_fill_ratio());
    let kept = ui
        .data(|d| d.get_temp::<Painted>(id))
        .filter(|p| p.key == key && p.fill <= fill());
    let painted = kept.unwrap_or_else(|| {
        let ctx = ui.ctx();
        let atlas = board.atlas(ctx);
        let faces = Faces {
            sans: FontFamily::Proportional,
            mono: FontFamily::Monospace,
            display: FontFamily::Name(crate::view::DISPLAY.into()),
        };
        let at = (device.min, scale, &atlas);
        let live = sisters::live(ctx, board, &faces, at);
        let shapes = board.shapes(ctx, &faces, at, |i, p| {
            p.item >= CHASSIS && p.state == 0 && !live.hides(i, p)
        });
        let painted = Painted {
            key,
            fill: fill(),
            shapes: Arc::new(shapes),
            live: Arc::new(live),
            _atlas: atlas,
        };
        ui.data_mut(|d| d.insert_temp(id, painted.clone()));
        painted
    });
    ui.painter().extend(painted.shapes.iter().cloned());
    painted.live
}

/// The paint list's first items, the chassis every product shares: the
/// gear, the body, its screws and the wordmark.
const CHASSIS: u16 = 12;

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn the_page_fetches_every_face_file() {
        let page = include_str!("../../confu-web/js/ui.js");
        let list = page.split("export const FACES = [").nth(1).unwrap();
        let names: Vec<&str> = (list.split(']').next().unwrap().split(','))
            .map(|n| n.trim().trim_matches('\''))
            .collect();
        assert_eq!(names, FILES);
    }
}
