//! The side tabs out past the device's right edge, design round 3: the
//! Project tab beside the screen, then Sequencer, Mixer, Roll and
//! Automation beside the strip and the pads, Automation greyed until its
//! view comes, then the FX key, F over X on red, which opens
//! the effects rack. Each tab is hatched in fine relief lines; the one
//! whose view shows is dark with an accent line down its inner edge. Past
//! the left edge two plates carry black keys in a well: the next deck of
//! the same kind beside the screen, and select or play beside the track
//! keys.

use core::f32::consts::{FRAC_PI_2, FRAC_PI_4};

use confu_widgets::paint;
use confu_widgets::print::Hatched;
use confu_widgets::strings::Text;
use confu_widgets::style::colour;
use confu_widgets::tokens::{Rgba, Tokens};
use egui::epaint::{CornerRadius, StrokeKind, TextShape};
use egui::{
    Color32, FontFamily, FontId, Painter, Pos2, Rect, Sense, Stroke, Ui, Vec2, WidgetInfo, pos2,
    vec2,
};

use crate::app::Action;
use crate::chassis::{Chassis, SIDE};
use crate::mode::Area;
use crate::panel::Panels;
use crate::product::{Change, Set};
use crate::stage::Shows;
use crate::view::{pressed, tip};

/// The tabs, top to bottom, and the view each brings up: none yet for
/// the greyed ones.
const TABS: [(Option<Area>, Text); SIDE - 1] = [
    (Some(Area::Project), Text::ShowProject),
    (Some(Area::Sequencer), Text::ShowSequencer),
    (Some(Area::Roll), Text::ShowRoll),
    (Some(Area::Mixer), Text::ShowMixer),
    (None, Text::ShowAutomation),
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
/// A greyed tab's name.
const GREYED: f32 = 0.4;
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
/// Their legends' sizes, and the gaps before the first deck and the next.
const NAMES: f32 = 16.0;
const NAMES_GAP: [f32; 2] = [18.5, 14.0];
const MODES: f32 = 9.0;
const MODES_GAP: f32 = 7.0;
/// How strong the kind's name is, and a word that is off; a lit one's glow
/// and how far it spreads.
const KIND: f32 = 0.5;
const OFF: f32 = 0.2;
const GLOW: f32 = 0.09;
const GLOW_WIDE: f32 = 2.0;

/// Draws the side tabs; a tab pressed brings up its view, the FX key
/// opens or shuts the rack. Returns the FX key's id.
pub fn show(
    ui: &Ui,
    chassis: &Chassis,
    (area, open): (Area, Panels),
    tokens: &Tokens,
    actions: &mut Vec<Action>,
) -> egui::Id {
    let keys = chassis.side();
    for ((view, text), rect) in TABS.into_iter().zip(keys) {
        if tab(ui, rect, text, (view.is_some(), view == Some(area)), tokens)
            && let Some(view) = view
        {
            actions.push(Action::Area(view));
        }
    }
    let r = fx(ui, keys[SIDE - 1], open.effects, tokens);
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
    let r = key(ui, ("track pads", well), well, tokens);
    r.widget_info(|| WidgetInfo::selected(egui::Role::Button, true, play, name.name()));
    let words = [
        ("SELECT", (!play).then_some(c.milk_50), 0.0),
        ("PLAY", play.then_some(c.green_led), MODES_GAP),
    ];
    upward(ui.painter(), inner(well), &words, MODES, tokens);
    if pressed(ui, &r) {
        actions.push(Action::TrackPadMode);
    }
}

/// The keys left of the screen, as tall, for the decks of the kind on the
/// bench: the long one brings up the next, the one on show lit in its
/// legend, and the square one above it shows two side by side. Over a
/// `pair` one key in their place goes back to one.
pub fn switch(
    ui: &Ui,
    chassis: &Chassis,
    set: &Set,
    pair: bool,
    tokens: &Tokens,
    actions: &mut Vec<Action>,
) {
    let Some(to) = set.next_of_kind() else {
        return;
    };
    let c = &tokens.colours;
    let well = plate(ui.painter(), chassis, chassis.screen, tokens);
    if pair {
        let r = key(ui, ("switch", well), well, tokens);
        r.widget_info(|| WidgetInfo::labeled(egui::Role::Button, true, Text::Minimize.name()));
        let words = [("MINIMIZE", Some(c.milk_50), 0.0)];
        upward(ui.painter(), inner(well), &words, NAMES, tokens);
        if pressed(ui, &tip(r, Text::Minimize)) {
            actions.push(Action::SwitchBench(Shows::Pair));
        }
        return;
    }
    let square = well.width();
    let (top, long) = well.split_top_bottom_at_y(well.top() + square + EXPAND_GAP);
    let top = top.with_max_y(top.bottom() - EXPAND_GAP);
    let says = Text::SwitchTo.with(set.name_at(to));
    let r = key(ui, ("switch", long), long, tokens);
    r.widget_info(|| WidgetInfo::labeled(egui::Role::Button, true, &says));
    if pressed(ui, &r) {
        actions.push(Action::Set(Change::Show(to)));
    }
    let names = set.alike_names();
    let kind = names[0].1.split(' ').next().unwrap_or_default();
    let mut words = vec![(kind, None, 0.0)];
    for (at, name) in &names {
        let letter = name.rsplit(' ').next().unwrap_or_default();
        let gap = NAMES_GAP[usize::from(words.len() > 1)];
        words.push((letter, (*at == set.on()).then_some(c.milk_50), gap));
    }
    upward(ui.painter(), inner(long), &words, NAMES, tokens);
    let name = Text::ShowPair;
    let r = key(ui, ("pair", top), top, tokens);
    r.widget_info(|| WidgetInfo::labeled(egui::Role::Button, true, name.name()));
    let ink = Stroke::new(1.6, colour(c.milk_50).gamma_multiply(KIND));
    for by in [-4.0, 4.0] {
        let one = Rect::from_center_size(top.center() + vec2(by, 0.0), vec2(5.4, 11.8));
        (ui.painter()).rect_stroke(one, 1.2, ink, StrokeKind::Middle);
    }
    if pressed(ui, &tip(r, name)) {
        actions.push(Action::SwitchBench(Shows::Pair));
    }
}

/// The plate in the body's colour out past the device's left edge beside
/// `band`, as tall, and the well sunk in it: returns the well.
fn plate(painter: &Painter, chassis: &Chassis, band: Rect, tokens: &Tokens) -> Rect {
    let c = &tokens.colours;
    let right = chassis.device.left();
    let plate = Rect::from_x_y_ranges(right - PLATE..=right, band.y_range());
    let left = |corner| CornerRadius {
        nw: corner,
        sw: corner,
        ne: 0,
        se: 0,
    };
    paint::rounded_box(painter, plate, left(9), c.body, &tokens.shadows.raise);
    let mut well = plate.shrink(WELL);
    well.max.x = plate.max.x - 1.5;
    let round = CornerRadius::same(5);
    paint::rounded_box(painter, well, round, c.grey_600, &tokens.shadows.well);
    well
}

/// The key in the part of a well `well`.
fn inner(well: Rect) -> Rect {
    well.shrink2(KEY_INSET)
}

/// The black key `id` that fills the part of a well at `well`: takes a
/// finger past the plate's outer edge for a thumb, never over the device.
fn key(ui: &Ui, (id, at): (&str, Rect), well: Rect, tokens: &Tokens) -> egui::Response {
    let c = &tokens.colours;
    let mut reach = at.expand2(vec2(WELL, 0.0));
    reach.min.x = reach.min.x.min(reach.max.x - tokens.sizes.touch_min);
    let r = ui.interact(reach, egui::Id::unique(("left key", id)), Sense::click());
    let (rect, round) = (inner(well), CornerRadius::same(4));
    let down = r.is_pointer_button_down_on();
    let face = if down { c.ink_950 } else { c.ink_900 };
    paint::rounded_box(ui.painter(), rect, round, face, &crate::seq::PAD_SHADOW);
    ring(ui, &r, (rect, round), tokens);
    r
}

/// `words` up the middle of `rect`, read from the foot: each in its light,
/// glowing, or faint without one, `gap` points after the one before.
fn upward(
    painter: &Painter,
    rect: Rect,
    words: &[(&str, Option<Rgba>, f32)],
    size: f32,
    tokens: &Tokens,
) {
    let milk = colour(tokens.colours.milk_50);
    let kind = words.len() > 2;
    let laid: Vec<_> = (words.iter().enumerate())
        .map(|(i, &(word, light, gap))| {
            let faint = if kind && i == 0 { KIND } else { OFF };
            let ink = light.map_or(milk.gamma_multiply(faint), colour);
            let galley = painter.layout_job(name(word.to_owned(), size, ink));
            (galley, ink, light.is_some(), gap)
        })
        .collect();
    // The spacing after a word's last letter does not count.
    let long = |galley: &egui::Galley| galley.size().x - TRACKING * size;
    let length: f32 = laid.iter().map(|(g, .., gap)| long(g) + gap).sum();
    let mut y = rect.center().y + length / 2.0;
    for (galley, ink, lit, gap) in laid {
        y -= gap;
        let at = pos2(rect.center().x - galley.size().y / 2.0, y);
        y -= long(&galley);
        if lit {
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

/// A view's tab, its name down the tab; greyed with no view. Says
/// whether it was pressed.
fn tab(ui: &Ui, rect: Rect, text: Text, (enabled, lit): (bool, bool), tokens: &Tokens) -> bool {
    let c = &tokens.colours;
    let sense = if enabled {
        Sense::click()
    } else {
        Sense::hover()
    };
    let r = ui.interact(
        reach(rect, tokens),
        egui::Id::unique(("side key", text)),
        sense,
    );
    r.widget_info(|| WidgetInfo::selected(egui::Role::Button, enabled, lit, text.name()));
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
        let ink = colour(ink(face, tokens)).gamma_multiply(if enabled { 1.0 } else { GREYED });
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

/// The effects key, pressed while the rack is `open`.
fn fx(ui: &Ui, rect: Rect, open: bool, tokens: &Tokens) -> egui::Response {
    let c = &tokens.colours;
    let r = ui.interact(
        reach(rect, tokens),
        egui::Id::unique("fx key"),
        Sense::click(),
    );
    r.widget_info(|| WidgetInfo::selected(egui::Role::Button, true, open, Text::Fx.name()));
    let r = tip(r, Text::Fx);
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
    ring(ui, &r, (rect, CORNERS), tokens);
    r
}

/// Where a side key at `rect` takes a finger: past its outer edge, as
/// wide as the least touch target, for a thumb.
fn reach(mut rect: Rect, tokens: &Tokens) -> Rect {
    rect.max.x = rect.max.x.max(rect.min.x + tokens.sizes.touch_min);
    rect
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
}
