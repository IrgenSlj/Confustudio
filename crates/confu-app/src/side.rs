//! The side tabs out past the device's right edge, design round 3: the
//! Project tab beside the screen, then Sequencer, Mixer, Roll and
//! Automation beside the strip and the pads, then the FX key, F over X on
//! red, which opens the effects rack. Each tab is hatched in relief lines; the one
//! whose view shows is dark with an accent line down its inner edge. Past
//! the left edge two dark plates, lower than the device, carry black keys: the next deck of
//! the same kind beside the screen, loop or song beside the performance
//! strip, and select or play beside the track keys.

use core::f32::consts::{FRAC_PI_2, FRAC_PI_4};

use confu_widgets::paint;
use confu_widgets::print::Hatched;
use confu_widgets::strings::Text;
use confu_widgets::style::colour;
use confu_widgets::tokens::{Rgba, Tokens};
use egui::epaint::{CornerRadius, StrokeKind, TextShape};
use egui::{
    Color32, FontFamily, FontId, Painter, Pos2, Rect, Sense, Stroke, Ui, Vec2, WidgetInfo, vec2,
};

use crate::action::Action;
use crate::action::Area;
use crate::action::Change;
use crate::action::Panels;
use crate::asks::{pressed, tip};
use crate::chassis::{Chassis, SIDE};
use crate::product::Set;
use crate::stage::Shows;
use crate::trips::{self, Lamp};

/// The tabs, top to bottom, and the view each brings up.
const TABS: [(Area, Text); SIDE - 1] = [
    (Area::Project, Text::ShowProject),
    (Area::Sequencer, Text::ShowSequencer),
    (Area::Roll, Text::ShowRoll),
    (Area::Mixer, Text::ShowMixer),
    (Area::Automation, Text::ShowAutomation),
];
/// Square where a tab meets the device, the large fillet at its bottom
/// right, as on the keys.
const CORNERS: CornerRadius = CornerRadius {
    nw: 0,
    sw: 0,
    ne: 3,
    se: 12,
};
/// A tab's name: 14 points, its letters this much of that apart.
pub(crate) const NAME: f32 = 14.0;
pub(crate) const TRACKING: f32 = 0.08;
/// The accent line down a lit tab's inner edge, and the dark one down the
/// FX key's while the rack is open.
const LINE: f32 = 2.5;
/// The FX key's white letters, a line of this many letters apart.
const LETTER: f32 = 23.0;
const LEADING: f32 = 0.9;
/// The plates on the left: how wide, how far in their well is, and the
/// keys in it, a square one and a gap above the long one.
const PLATE: f32 = 34.5;
const WELL: f32 = 4.0;
const KEY_INSET: Vec2 = vec2(1.75, 1.75);
const EXPAND_GAP: f32 = 0.5;
/// The part of a key's length its lit word has, the part of that a word
/// fills, and the largest type for the key's width.
const ON: f32 = 0.7;
const FILL: f32 = 0.84;
const TALLEST: f32 = 0.96;
/// How strong a word that is off is; a lit one's glow and how far it
/// spreads.
const DIM: f32 = 0.45;
const GLOW: f32 = 0.09;
const GLOW_WIDE: f32 = 2.0;
/// The fault light on the effects key: how far down.
const FAULT: f32 = 12.0;

/// Draws the side tabs, the one of `area` lit; a tab pressed brings up its
/// view, the FX key
/// opens or shuts the rack. Returns the FX key's id.
pub fn show(
    ui: &Ui,
    chassis: &Chassis,
    (area, open, fault): (Option<Area>, Panels, Option<Lamp>),
    tokens: &Tokens,
    actions: &mut Vec<Action>,
) -> egui::Id {
    let keys = chassis.side();
    for ((view, text), rect) in TABS.into_iter().zip(keys) {
        if tab(ui, rect, (text, Some(view) == area), chassis, tokens) {
            actions.push(Action::Area(view));
        }
    }
    let fault = fault.filter(|_| !open.effects);
    let r = fx(ui, keys[SIDE - 1], (open.effects, fault), (chassis, tokens));
    if pressed(ui, &r) {
        actions.push(Action::Panels(Panels {
            effects: !open.effects,
            ..open
        }));
    }
    r.id
}

/// The key left of the track pads: whether a track key selects its track
/// or plays it too, the one of the two that is on lit.
pub fn track_pads(
    ui: &Ui,
    chassis: &Chassis,
    play: bool,
    tokens: &Tokens,
    actions: &mut Vec<Action>,
) {
    let c = &tokens.colours;
    let name = Text::PlayTrackPads;
    let well = plate(ui.painter(), chassis, chassis.strip, tokens);
    let r = key(ui, ("track pads", well), well, (chassis, tokens));
    r.widget_info(|| WidgetInfo::selected(egui::Role::Button, true, play, name.name()));
    let words = [
        ("SELECT", (!play).then_some(c.milk_50)),
        ("PLAY", play.then_some(c.green_led)),
    ];
    upward(ui.painter(), inner(well), &words, tokens);
    if pressed(ui, &r) {
        actions.push(Action::TrackPadMode);
    }
}

/// The key left of the performance strip: whether the pattern loops or the
/// song plays on, the one of the two that is on lit. True once pressed.
pub fn looping(ui: &Ui, chassis: &Chassis, on: bool, tokens: &Tokens) -> bool {
    let c = &tokens.colours;
    let name = Text::LoopPattern;
    let well = plate(ui.painter(), chassis, chassis.under, tokens);
    let r = key(ui, ("loop", well), well, (chassis, tokens));
    r.widget_info(|| WidgetInfo::selected(egui::Role::Button, true, on, name.name()));
    let words = [
        ("LOOP", on.then_some(c.accent)),
        ("SONG", (!on).then_some(c.milk_50)),
    ];
    upward(ui.painter(), inner(well), &words, tokens);
    pressed(ui, &tip(r, name))
}

/// The keys left of the screen, as tall, for the decks of the kind on the
/// bench: the long one brings up the next, the one on show lit in its
/// legend, and the square one above it shows two side by side. Over a
/// `pair` one key in their place goes back to one.
pub fn switch(
    ui: &Ui,
    chassis: &Chassis,
    (set, pair): (&Set, bool),
    tokens: &Tokens,
    actions: &mut Vec<Action>,
) {
    let Some(to) = set.next_of_kind() else {
        return;
    };
    let c = &tokens.colours;
    let well = plate(ui.painter(), chassis, chassis.screen, tokens);
    if pair {
        let r = key(ui, ("switch", well), well, (chassis, tokens));
        r.widget_info(|| WidgetInfo::labeled(egui::Role::Button, true, Text::Minimize.name()));
        let words = [("MINIMIZE", Some(c.milk_50))];
        upward(ui.painter(), inner(well), &words, tokens);
        if pressed(ui, &tip(r, Text::Minimize)) {
            actions.push(Action::SwitchBench(Shows::Pair));
        }
        return;
    }
    let square = well.width();
    let (top, long) = well.split_top_bottom_at_y(well.top() + square + EXPAND_GAP);
    let top = top.with_max_y(top.bottom() - EXPAND_GAP);
    let says = Text::SwitchTo.with(set.name_at(to));
    let r = key(ui, ("switch", long), long, (chassis, tokens));
    r.widget_info(|| WidgetInfo::labeled(egui::Role::Button, true, &says));
    if pressed(ui, &r) {
        actions.push(Action::Set(Change::Show(to)));
    }
    let names = set.alike_names();
    let words: Vec<_> = (names.iter())
        .map(|(at, name)| {
            let on = *at == set.on();
            // Several that are off have room for their letters alone.
            let short = !on && names.len() > 2;
            let word = name.rsplit(' ').next().filter(|_| short).unwrap_or(name);
            (word, on.then_some(c.milk_50))
        })
        .collect();
    upward(ui.painter(), inner(long), &words, tokens);
    let name = Text::ShowPair;
    let r = key(ui, ("pair", top), top, (chassis, tokens));
    r.widget_info(|| WidgetInfo::labeled(egui::Role::Button, true, name.name()));
    let ink = Stroke::new(1.6, colour(c.milk_50).gamma_multiply(DIM));
    for by in [-4.0, 4.0] {
        let one = Rect::from_center_size(top.center() + vec2(by, 0.0), vec2(5.4, 11.8));
        (ui.painter()).rect_stroke(one, 1.2, ink, StrokeKind::Middle);
    }
    if pressed(ui, &tip(r, name)) {
        actions.push(Action::SwitchBench(Shows::Pair));
    }
}

/// The dark plate out past the device's left edge beside `band`, as tall,
/// and the well sunk in it: returns the well. It lies lower than the
/// device, so no light catches its rim.
fn plate(painter: &Painter, chassis: &Chassis, band: Rect, tokens: &Tokens) -> Rect {
    let c = &tokens.colours;
    let right = chassis.device.left();
    let plate = Rect::from_x_y_ranges(right - PLATE - chassis.wider..=right, band.y_range());
    let left = |corner| CornerRadius {
        nw: corner,
        sw: corner,
        ne: 0,
        se: 0,
    };
    painter.rect_filled(plate, left(9), colour(c.strip_dark));
    let mut well = plate.shrink(WELL);
    well.max.x = plate.max.x - 1.5;
    let round = CornerRadius::same(5);
    painter.rect_filled(well, round, colour(c.ink_950));
    well
}

/// The key in the part of a well `well`.
fn inner(well: Rect) -> Rect {
    well.shrink2(KEY_INSET)
}

/// The black key `id` that fills the part of a well at `well`: takes a
/// finger past the plate's outer edge for a thumb, never over the device.
fn key(
    ui: &Ui,
    (id, at): (&str, Rect),
    well: Rect,
    (chassis, tokens): (&Chassis, &Tokens),
) -> egui::Response {
    let c = &tokens.colours;
    let mut reach = at.expand2(vec2(WELL, 0.0));
    reach.min.x = reach.min.x.min(reach.max.x - thumb(chassis, tokens));
    let r = ui.interact(reach, egui::Id::unique(("left key", id)), Sense::click());
    let (rect, round) = (inner(well), CornerRadius::same(4));
    let down = r.is_pointer_button_down_on();
    let face = if down { c.ink_950 } else { c.ink_900 };
    paint::rounded_box(ui.painter(), rect, round, face, &crate::seq::PAD_SHADOW);
    ring(ui, &r, (rect, round), tokens);
    r
}

/// `words` up the key at `rect`, read from the foot, each as large as its
/// part of the key takes: the one with a light, glowing, has [`ON`] of the
/// key and the others, dimmed, share the rest.
fn upward(painter: &Painter, rect: Rect, words: &[(&str, Option<Rgba>)], tokens: &Tokens) {
    let dim = colour(tokens.colours.milk_50).gamma_multiply(DIM);
    let mut foot = rect.bottom();
    for &(word, light) in words {
        let share = match words.len() {
            1 => 1.0,
            _ if light.is_some() => ON,
            n => (1.0 - ON) / (n - 1) as f32,
        };
        let part = rect
            .with_max_y(foot)
            .with_min_y(foot - rect.height() * share);
        foot = part.top();
        let ink = light.map_or(dim, colour);
        // The spacing after a word's last letter does not count.
        let laid = |size: f32| {
            let galley = painter.layout_job(name(word.to_owned(), size, ink));
            let long = galley.size().x - TRACKING * size;
            (galley, long)
        };
        let widest = part.width() * TALLEST;
        let size = widest * (part.height() * FILL / laid(widest).1).min(1.0);
        let (galley, long) = laid(size);
        let at = part.center() + vec2(-galley.size().y, long) / 2.0;
        if light.is_some() {
            let glow = ink.gamma_multiply(GLOW);
            for turn in 0..8 {
                let by = Vec2::angled(turn as f32 * FRAC_PI_4) * GLOW_WIDE;
                let shape = TextShape::new(at + by, galley.clone(), glow);
                painter.add(shape.with_override_text_color(glow).with_angle(-FRAC_PI_2));
            }
        }
        painter.add(TextShape::new(at, galley, ink).with_angle(-FRAC_PI_2));
    }
}

/// `title` down the middle of `rect`: a quarter turn clockwise about its
/// top left, so it reads downwards.
fn down(painter: &Painter, rect: Rect, title: String, ink: Color32) {
    let galley = painter.layout_job(name(title, NAME, ink));
    // The spacing after the last letter does not count.
    let size = galley.size() - vec2(TRACKING * NAME, 0.0);
    let at = rect.center() + vec2(size.y, -size.x) / 2.0;
    painter.add(TextShape::new(at, galley, ink).with_angle(FRAC_PI_2));
}

/// A view's tab, its name down the tab. Says whether it was pressed.
fn tab(ui: &Ui, rect: Rect, (text, lit): (Text, bool), chassis: &Chassis, tokens: &Tokens) -> bool {
    let c = &tokens.colours;
    let id = egui::Id::unique(("side key", text));
    let r = ui.interact(reach(rect, chassis, tokens), id, Sense::click());
    r.widget_info(|| WidgetInfo::selected(egui::Role::Button, true, lit, text.name()));
    let r = tip(r, text);
    if ui.is_rect_visible(rect) {
        let painter = ui.painter();
        let face = match text {
            _ if lit => c.key_bar,
            Text::ShowProject => c.project_tab,
            _ => c.tab,
        };
        paint_face(painter, (rect, CORNERS), face, tokens);
        if lit {
            let line = rect.with_max_x(rect.left() + LINE);
            painter.rect_filled(line, 0, colour(c.accent));
        }
        let ink = colour(ink(face, tokens));
        down(painter, rect, text.name().to_uppercase(), ink);
        ring(ui, &r, (rect, CORNERS), tokens);
    }
    pressed(ui, &r)
}

/// A tab's face: `fill` in relief lines, raised, with `corners`. The
/// set's tabs share it.
pub(crate) fn paint_face(
    painter: &Painter,
    (rect, corners): (Rect, CornerRadius),
    fill: Rgba,
    tokens: &Tokens,
) {
    paint::rounded_box(painter, rect, corners, fill, &tokens.shadows.raise);
    hatch(tokens).paint(painter, (rect, corners), rect.min);
}

/// A tab's name in `ink`, `size` points tall, its letters spaced.
pub(crate) fn name(text: String, size: f32, ink: Color32) -> egui::text::LayoutJob {
    egui::text::LayoutJob::single_section(
        text,
        egui::TextFormat {
            font_id: FontId::new(size, FontFamily::Proportional),
            extra_letter_spacing: TRACKING * size,
            color: ink,
            ..egui::TextFormat::default()
        },
    )
}

/// The tabs' relief lines.
fn hatch(tokens: &Tokens) -> Hatched {
    let (c, s) = (&tokens.colours, &tokens.sizes);
    Hatched {
        period: s.hatch_period,
        line: s.hatch_line,
        light: c.hatch_light,
        shade: c.hatch_shade,
    }
}

/// Milk or ink on `face`, whichever reads better, so a recoloured tab
/// keeps its name.
pub(crate) fn ink(face: Rgba, tokens: &Tokens) -> Rgba {
    let c = &tokens.colours;
    if face.contrast(c.milk_50) >= face.contrast(c.ink) {
        c.milk_50
    } else {
        c.ink
    }
}

/// The effects key, pressed while the rack is `open`, with the light of a
/// pedal in it that switched itself off.
fn fx(
    ui: &Ui,
    rect: Rect,
    (open, fault): (bool, Option<Lamp>),
    (chassis, tokens): (&Chassis, &Tokens),
) -> egui::Response {
    let c = &tokens.colours;
    let r = ui.interact(
        reach(rect, chassis, tokens),
        egui::Id::unique("fx key"),
        Sense::click(),
    );
    r.widget_info(|| WidgetInfo::selected(egui::Role::Button, true, open, Text::Fx.name()));
    let r = tip(r, Text::Fx);
    if let Some(said) = trips::said(fault) {
        (ui.ctx()).accesskit_node_builder(r.id, |node| node.set_description(said));
    }
    if !ui.is_rect_visible(rect) {
        return r;
    }
    let painter = ui.painter();
    paint_face(painter, (rect, CORNERS), c.red, tokens);
    if open {
        let line = Rect::from_min_size(rect.min, vec2(LINE, rect.height()));
        painter.rect_filled(line, 0, colour(c.ink));
    }
    for (letter, at) in ["F", "X"].into_iter().zip(letters(rect.center())) {
        let font = FontId::proportional(LETTER);
        let galley = painter.layout_no_wrap(letter.to_owned(), font, Color32::WHITE);
        painter.galley(at - galley.size() / 2.0, galley, Color32::WHITE);
    }
    if let Some(lamp) = fault {
        lamp.paint(painter, rect.center_top() + vec2(0.0, FAULT), tokens);
    }
    ring(ui, &r, (rect, CORNERS), tokens);
    r
}

/// Where a side key at `rect` takes a finger: past its outer edge for a
/// thumb.
fn reach(mut rect: Rect, chassis: &Chassis, tokens: &Tokens) -> Rect {
    rect.max.x = rect.min.x + thumb(chassis, tokens);
    rect
}

/// How wide the keys on either side take a finger: as the least touch
/// target, or to the window's edge.
fn thumb(chassis: &Chassis, tokens: &Tokens) -> f32 {
    chassis.reach().max(tokens.sizes.touch_min)
}

/// The FX key's letters' centres about the key's: F over X.
fn letters(centre: Pos2) -> [Pos2; 2] {
    let half = vec2(0.0, LEADING * LETTER / 2.0);
    [centre - half, centre + half]
}

/// The focus ring round a tab at `rect` with `corners`.
pub(crate) fn ring(
    ui: &Ui,
    r: &egui::Response,
    (rect, corners): (Rect, CornerRadius),
    tokens: &Tokens,
) {
    if r.has_focus() {
        let ring = Stroke::new(tokens.sizes.stroke_bold, colour(tokens.colours.focus));
        (ui.painter()).rect_stroke(rect.expand(2.0), corners, ring, StrokeKind::Outside);
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn the_fx_key_stacks_f_over_x() {
        let [f, x] = letters(egui::pos2(900.0, 700.0));
        assert_eq!(f.x, x.x, "on one axis");
        assert!(x.y - f.y > LETTER / 2.0, "X below the middle of F");
    }

    /// The word that is on takes seven tenths of a key, whichever it is,
    /// and stands larger than those that are off, each in its own part.
    #[test]
    fn the_word_that_is_on_takes_most_of_its_key() {
        let tokens =
            Tokens::built_in(confu_widgets::tokens::STUDIO).expect("the built-in tokens read");
        let ctx = egui::Context::default();
        ctx.set_fonts(crate::fonts::fonts());
        ctx.run_ui(egui::RawInput::default(), |_| {})
            .drop_without_applying_deltas();
        let key = Rect::from_min_size(egui::pos2(100.0, 100.0), vec2(25.5, 120.0));
        let lit = Some(tokens.colours.milk_50);
        for on in [0, 1] {
            let words = [
                ("SELECT", lit.filter(|_| on == 0)),
                ("PLAY", lit.filter(|_| on == 1)),
            ];
            let mut output = ctx.run_ui(egui::RawInput::default(), |ui| {
                upward(ui.painter(), key, &words, &tokens);
            });
            let shapes = core::mem::take(&mut output.shapes);
            output.drop_without_applying_deltas();
            let drawn = |word: &str| {
                let last = shapes.iter().rev().find_map(|s| match &s.shape {
                    egui::Shape::Text(t) if t.galley.text() == word => Some(t),
                    _ => None,
                });
                last.expect("the word").visual_bounding_rect()
            };
            let (select, play) = (drawn("SELECT"), drawn("PLAY"));
            assert!(key.contains_rect(select) && key.contains_rect(play));
            let split = key.bottom() - key.height() * [ON, 1.0 - ON][on];
            assert!(
                select.top() > split && split > play.bottom(),
                "each in its part"
            );
            let (large, small) = if on == 0 {
                (select, play)
            } else {
                (play, select)
            };
            assert!(large.width() > 1.2 * small.width(), "{large:?} {small:?}");
        }
    }
}
