//! egui's style from the tokens, for egui's own widgets until the
//! device's replace them. Each egui slot takes the role the sheets give
//! the same part: the page is `surface`, a key is `raised` and sinks to
//! `raised-side` when pressed, a slot is `well`, text is `ink`, lines are
//! `edge`, and what is on is `on` with `on-ink` text.

use egui::{CornerRadius, FontFamily, FontId, Stroke, Style, TextStyle, Visuals, vec2};

use crate::tokens::{Rgba, Text, Tokens};

/// A token colour for egui.
pub fn colour(c: Rgba) -> egui::Color32 {
    egui::Color32::from_rgba_unmultiplied(c.r, c.g, c.b, c.a)
}

/// `style` dressed in `tokens`: colours, lines, radii, spacing, the
/// finger's least target for every control, and the type sizes.
pub fn apply(style: &mut Style, tokens: &Tokens) {
    let (c, s) = (&tokens.colours, &tokens.sizes);
    let line = |rgba| Stroke::new(s.stroke, colour(rgba));
    let radius = CornerRadius::same(round(s.radius_sm));

    let v: &mut Visuals = &mut style.visuals;
    // Light text on a dark page is the dark mode.
    v.dark_mode = c.ink.luminance() > c.surface.luminance();
    v.override_text_color = None;
    v.weak_text_color = Some(colour(c.ink_muted));
    v.panel_fill = colour(c.surface);
    v.faint_bg_color = colour(c.body);
    v.extreme_bg_color = colour(c.well);
    v.text_edit_bg_color = Some(colour(c.well));
    v.window_fill = colour(c.faceplate);
    v.window_stroke = line(c.edge);
    v.window_corner_radius = CornerRadius::same(round(s.radius_edge));
    v.menu_corner_radius = radius;
    v.selection.bg_fill = colour(c.on);
    v.selection.stroke = line(c.on_ink);
    let w = &mut v.widgets;
    for (state, fill, edge) in [
        (&mut w.noninteractive, c.faceplate, c.edge),
        (&mut w.inactive, c.raised, c.edge),
        (&mut w.hovered, c.raised, c.ink),
        (&mut w.active, c.raised_side, c.ink),
        (&mut w.open, c.raised_side, c.edge),
    ] {
        state.bg_fill = colour(fill);
        state.weak_bg_fill = colour(fill);
        state.bg_stroke = line(edge);
        state.fg_stroke = line(c.ink);
        state.corner_radius = radius;
        state.expansion = 0.0;
    }

    // A device's words are printed on it: no label selects, so a finger
    // on one is on the bench.
    style.interaction.selectable_labels = false;

    let sp = &mut style.spacing;
    sp.item_spacing = vec2(s.space_2, s.space_2);
    sp.button_padding = vec2(s.space_3, s.space_1);
    sp.interact_size = vec2(s.touch_min, s.touch_min);
    sp.slider_width = s.fader_travel;

    let t = &tokens.styles;
    let id = |text: &Text, family| FontId::new(text.size, family);
    style.text_styles = [
        (TextStyle::Small, id(&t.label_11, FontFamily::Proportional)),
        (TextStyle::Body, id(&t.ui_16, FontFamily::Proportional)),
        (TextStyle::Button, id(&t.ui_16, FontFamily::Proportional)),
        (
            TextStyle::Heading,
            id(&t.title_20, FontFamily::Proportional),
        ),
        (TextStyle::Monospace, id(&t.value_13, FontFamily::Monospace)),
    ]
    .into();
}

/// A radius in whole points, as egui keeps them.
pub fn round(points: f32) -> u8 {
    // Radii in the sheets are small and never negative.
    points.round().clamp(0.0, f32::from(u8::MAX)) as u8
}
