//! The products on the bench: GB-1, the groovebox; PL-1, the player;
//! MX-1, the mixer with one to four channels, narrower for each one fewer.
//! A test switch above the device's top edge picks one, until the setups
//! that put several on the bench arrive.

use egui::{Align2, CornerRadius, Id, Order, Rect, Stroke, Ui, Vec2, vec2};

use confu_widgets::paint;
use confu_widgets::style::{colour, round};
use confu_widgets::tokens::Tokens;

use crate::app::Action;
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
const CHANNEL: f32 = 150.0;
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

/// A sister product before its face lands: its body and its name.
pub fn placeholder(ui: &Ui, tokens: &Tokens, device: Rect, product: Product) {
    let (c, s) = (&tokens.colours, &tokens.sizes);
    let edge = round(s.radius_edge);
    let painter = ui.painter();
    paint::rounded_box(
        painter,
        device,
        CornerRadius::same(edge),
        c.body,
        &tokens.shadows.device,
    );
    painter.text(
        device.center(),
        Align2::CENTER_CENTER,
        product.name(),
        egui::FontId::proportional(48.0),
        colour(c.ink),
    );
}
