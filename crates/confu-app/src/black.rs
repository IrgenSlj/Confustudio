//! The black keys, one matt material on every page (KEYS-01, KEYS-02): on
//! a ribbon they lie flat and touch, parted by a thin line; in the column
//! beside the pads each stands on its side. A key that is on is amber as a
//! whole, and one that asks is red.

use std::time::Duration;

use confu_widgets::paint;
use confu_widgets::strings::Text;
use confu_widgets::style::colour;
use confu_widgets::tokens::{Layer, Tokens};
use egui::epaint::{CornerRadius, StrokeKind};
use egui::{Color32, FontFamily, Id, Painter, Rect, Response, Sense, Stroke, Ui, WidgetInfo, vec2};

use crate::asks;
use crate::bar::{Look, centred, word};
use crate::seq::{layer, mix};

pub(crate) mod page;

/// The line between two keys.
pub(crate) const LINE: f32 = 1.3;
/// The keys down the column if all are half keys.
const HALVES: f32 = 8.0;
/// A ribbon's corners, and with them its end keys'.
const RIBBON: CornerRadius = CornerRadius {
    nw: 6,
    ne: 6,
    sw: 8,
    se: 8,
};
/// The column's corners and a key's in it: most at the lower right.
const COLUMN: CornerRadius = CornerRadius {
    nw: 7,
    ne: 7,
    sw: 7,
    se: 18,
};
const STANDS: CornerRadius = CornerRadius {
    nw: 5,
    ne: 5,
    sw: 5,
    se: 16,
};
/// How tall a standing key's side is, and what is left of it while the key
/// is held and while it is on.
const SIDE: f32 = 3.6;
const SIDE_HELD: f32 = 1.0;
const SIDE_ON: f32 = 1.6;
/// A ribbon is sunk a little; a flat key that is held, too.
const SUNK: [Layer; 1] = [layer(true, [0.0, 1.3], 3.3, 0.0, 0x00_00_00_99)];
const PRESSED: Layer = layer(true, [0.0, 1.3], 2.6, 0.0, 0x00_00_00_88);
/// The light on a key from above: white this strong at its top, none at its
/// foot; and on its top edge.
const SHEEN: u8 = 0x10;
const EDGE: f32 = 1.0;
/// The light beside the line between two keys.
const BESIDE_LINE: u8 = 0x1c;
/// Where the light of a key that is on has reached its edge's colour, as a
/// share of the way to its corners.
const LIT: f32 = 0.8;
/// The words' sizes and spacing; the second word's middle under the first's;
/// and how strong the words are on a key that does nothing.
const WORD: f32 = 13.0;
const SECOND: f32 = 11.0;
const TRACKING: f32 = 0.03;
const UNDER: f32 = 13.7;
const OFF_INK: f32 = 0.4;
/// The least a word leaves free at each side of its key; one that has to
/// fit is no smaller than this; and a lone sign's size.
pub(crate) const BESIDE_WORD: f32 = 6.0;
const SMALLEST: f32 = 7.0;
/// From one line of a long word to the next, on a key higher than this.
const NEXT_LINE: f32 = 16.0;
const TWO_LINES: f32 = 60.0;
const SIGN: f32 = 24.0;
/// A key that does its work at once shows it as on for this long.
const DONE_S: f64 = 0.26;

/// How a key looks.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub(crate) enum Face {
    /// It does nothing now.
    Off,
    Rest,
    Held,
    On,
    /// It asks to be pressed again.
    Ask,
}

impl Face {
    /// The face of a key pressed by `r`, that does something if `enabled`
    /// and stays `on`.
    pub(crate) fn of(r: &Response, enabled: bool, on: bool) -> Self {
        match (enabled, on) {
            (false, _) => Self::Off,
            (true, true) => Self::On,
            (true, false) if r.is_pointer_button_down_on() => Self::Held,
            (true, false) => Self::Rest,
        }
    }

    /// What its words are written in.
    fn ink(self, tokens: &Tokens) -> Color32 {
        let c = &tokens.colours;
        match self {
            Self::Off => colour(c.dark_key_ink).gamma_multiply(OFF_INK),
            Self::Rest | Self::Held | Self::Ask => colour(c.dark_key_ink),
            Self::On => colour(c.pad_ink),
        }
    }

    /// How strong the light on its top edge is.
    fn edge(self) -> u8 {
        match self {
            Self::Off => 0x14,
            Self::Rest => 0x2e,
            Self::Held => 0x1c,
            Self::On => 0x80,
            Self::Ask => 0x50,
        }
    }
}

/// A ribbon's ground.
pub(crate) fn ribbon(painter: &Painter, rect: Rect, tokens: &Tokens) {
    paint::rounded_box(painter, rect, RIBBON, tokens.colours.key_bar, &SUNK);
}

/// Where a screen lies in its `cell` of a ribbon.
pub(crate) fn inset(cell: Rect) -> Rect {
    cell.shrink2(vec2(LINE, 3.0))
}

/// The lines at the left of `keys` that lie beside another key.
pub(crate) fn parted(painter: &Painter, keys: &[Rect], tokens: &Tokens) {
    for key in keys {
        let line = key.with_max_x(key.left() + LINE);
        painter.rect_filled(line, 0.0, colour(tokens.colours.screen));
        let light = Rect::from_min_size(line.right_top(), vec2(1.0, key.height()));
        painter.rect_filled(light, 0.0, Color32::from_white_alpha(BESIDE_LINE));
    }
}

/// The corners of `key` on `ribbon`: round where it lies in the ribbon's.
fn corners(key: Rect, ribbon: Rect) -> CornerRadius {
    let left = key.left() - ribbon.left() < 1.0;
    let right = ribbon.right() - key.right() < 1.0;
    let at = |end: bool, radius: u8| if end { radius } else { 0 };
    CornerRadius {
        nw: at(left, RIBBON.nw),
        ne: at(right, RIBBON.ne),
        sw: at(left, RIBBON.sw),
        se: at(right, RIBBON.se),
    }
}

/// The ground of the column over `tray`.
pub(crate) fn column(painter: &Painter, tray: Rect, tokens: &Tokens) {
    painter.rect_filled(tray, COLUMN, colour(tokens.colours.screen));
}

/// The place of a key in the column over `tray`: `many` half keys tall,
/// after `from` of them.
pub(crate) fn slot(tray: Rect, from: usize, many: usize) -> Rect {
    let tall = (tray.height() + LINE) / HALVES;
    let top = tray.top() + from as f32 * tall;
    Rect::from_x_y_ranges(tray.x_range(), top..=top + many as f32 * tall - LINE)
}

/// The places of keys that take the whole column over `tray`, each as many
/// shares of its height as `shares` says, from the top.
pub(crate) fn shared(tray: Rect, shares: &[usize]) -> Vec<Rect> {
    let all = shares.iter().sum::<usize>().max(1);
    let share = (tray.height() + LINE) / all as f32;
    let mut top = tray.top();
    let place = |&many: &usize| {
        let (from, tall) = (top, many as f32 * share);
        top += tall;
        Rect::from_x_y_ranges(tray.x_range(), from..=from + tall - LINE)
    };
    shares.iter().map(place).collect()
}

/// A standing key in its `slot`, `first` and `second` on it; and the ring
/// round it while the keyboard is on it.
pub(crate) fn standing(
    painter: &Painter,
    slot: Rect,
    (first, second): (&str, Option<&str>),
    (face, focus): (Face, bool),
    tokens: &Tokens,
) {
    let c = &tokens.colours;
    let (side, tint) = match face {
        Face::Off | Face::Rest => (SIDE, c.strip_dark),
        Face::Held => (SIDE_HELD, c.strip_dark),
        Face::On => (SIDE_ON, c.key_on_side),
        Face::Ask => (SIDE, c.key_ask_side),
    };
    let rect = Rect::from_min_max(
        slot.min + vec2(0.0, SIDE - side),
        slot.max - vec2(0.0, side),
    );
    let mut under = layer(false, [0.0, side], 0.0, 0.0, 0);
    under.colour = tint;
    body(painter, rect, STANDS, (face, Some(under)), tokens);
    words(painter, rect, (first, second), face, tokens);
    if focus {
        ring(painter, rect, STANDS, tokens);
    }
}

/// The ring of the keyboard, inside a key.
fn ring(painter: &Painter, rect: Rect, corners: CornerRadius, tokens: &Tokens) {
    let stroke = Stroke::new(tokens.sizes.stroke_bold, colour(tokens.colours.focus));
    painter.rect_stroke(rect, corners, stroke, StrokeKind::Inside);
}

/// The light of a key that is on: an ellipse through its corners.
pub(crate) fn light(painter: &Painter, rect: Rect, round: CornerRadius, tokens: &Tokens) {
    let c = &tokens.colours;
    let reach = rect.size() / 2.0 * std::f32::consts::SQRT_2 * LIT;
    paint::shaded(painter, rect, round, |at| {
        let out = ((at - rect.center()) / reach).length().min(1.0);
        colour(mix(c.strip_lit_core, c.strip_lit, out))
    });
}

/// A key's `face` with the light on it: over its `side`, or flat.
fn body(
    painter: &Painter,
    rect: Rect,
    round: CornerRadius,
    (face, side): (Face, Option<Layer>),
    tokens: &Tokens,
) {
    let c = &tokens.colours;
    // Held, a flat key sinks into its ribbon; a standing one goes down.
    let sunk = face == Face::Held && side.is_none();
    let fill = match face {
        Face::Off => c.key_bar,
        Face::Held if sunk => c.key_bar,
        Face::Rest | Face::Held => c.dark_key,
        Face::On => c.strip_lit,
        Face::Ask => c.red,
    };
    let shadow = side.or(sunk.then_some(PRESSED));
    paint::rounded_box(painter, rect, round, fill, shadow.as_slice());
    match face {
        Face::Rest | Face::Held if !sunk => {
            paint::shaded(painter, rect, round, |at| {
                let up = (rect.bottom() - at.y) / rect.height();
                Color32::from_white_alpha((f32::from(SHEEN) * up).round() as u8)
            });
        }
        Face::On => light(painter, rect, round, tokens),
        _ => {}
    }
    let ends = rect.left() + f32::from(round.nw)..=rect.right() - f32::from(round.ne);
    let top = Rect::from_x_y_ranges(ends, rect.top()..=rect.top() + EDGE);
    painter.rect_filled(top, 0.0, Color32::from_white_alpha(face.edge()));
}

/// The words on a key: `first` in its exact middle, over two lines or
/// smaller where it would not fit, and `second` small under it.
fn words(
    painter: &Painter,
    rect: Rect,
    (first, second): (&str, Option<&str>),
    face: Face,
    tokens: &Tokens,
) {
    let ink = face.ink(tokens);
    let sized = |says: &str, size| {
        let spaced = if size == SIGN { 0.0 } else { TRACKING };
        word(says, FontFamily::Proportional, size, spaced, ink)
    };
    if first.chars().count() == 1 {
        centred(painter, rect, sized(first, SIGN), ink);
    } else {
        // Each letter's width is rounded, so it is measured, not worked out.
        let room = rect.width() - 2.0 * BESIDE_WORD;
        let wide = |says: &str, size| painter.layout_job(sized(says, size)).size().x;
        let fit = |says: &str| {
            let mut size = WORD;
            while size > SMALLEST && wide(says, size) > room {
                size -= 0.5;
            }
            size
        };
        let size = fit(first);
        let high = second.is_none() && rect.height() > TWO_LINES;
        let parts = (first.rsplit_once(' ')).filter(|_| high && size < WORD);
        if let Some((above, below)) = parts {
            let size = fit(above).min(fit(below));
            for (line, by) in [(above, -NEXT_LINE / 2.0), (below, NEXT_LINE / 2.0)] {
                let at = rect.translate(vec2(0.0, by));
                centred(painter, at, sized(line, size), ink);
            }
        } else {
            centred(painter, rect, sized(first, size), ink);
        }
    }
    if let Some(second) = second {
        let at = rect.translate(vec2(0.0, UNDER));
        centred(painter, at, sized(second, SECOND), ink);
    }
}

/// A flat key named `text` in the ribbon of `look`, showing what it `says`,
/// that does something if `enabled`.
pub(crate) fn key(
    ui: &Ui,
    at: (Rect, Id),
    label: (Text, &str),
    enabled: bool,
    look: &Look<'_>,
) -> Response {
    switch(ui, at, label, (enabled, false), look)
}

/// [`key`], amber while it is `on`.
pub(crate) fn switch(
    ui: &Ui,
    (rect, id): (Rect, Id),
    (text, says): (Text, &str),
    (enabled, on): (bool, bool),
    look: &Look<'_>,
) -> Response {
    let sense = if enabled {
        Sense::click()
    } else {
        Sense::hover()
    };
    let r = asks::tip(ui.interact(rect, id, sense), text);
    r.widget_info(|| WidgetInfo::labeled(egui::Role::Button, enabled, text.name()));
    flat(ui, &r, (rect, says), Face::of(&r, enabled, on), look);
    r
}

/// Paints a flat key for the press `r`: its `face`, what it `says` and the
/// keyboard's ring.
pub(crate) fn flat(ui: &Ui, r: &Response, (rect, says): (Rect, &str), face: Face, look: &Look<'_>) {
    let (painter, round) = (ui.painter(), corners(rect, look.ribbon));
    body(painter, rect, round, (face, None), look.tokens);
    words(painter, rect, (says, None), face, look.tokens);
    if r.has_focus() {
        ring(painter, rect, round, look.tokens);
    }
}

/// Whether the key `id` did its work just now: it shows that as on.
pub(crate) fn done(ui: &Ui, id: Id) -> bool {
    let Some(at) = ui.data(|d| d.get_temp::<f64>(id)) else {
        return false;
    };
    let left = at + DONE_S - ui.input(|i| i.time);
    if left > 0.0 {
        (ui.ctx()).request_repaint_after(Duration::from_secs_f64(left));
    }
    left > 0.0
}

/// The key `id` does its work now.
pub(crate) fn does(ui: &Ui, id: Id) {
    let now = ui.input(|i| i.time);
    ui.data_mut(|d| d.insert_temp(id, now));
    ui.ctx().request_repaint();
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::chassis::MIDDLE;
    use crate::pads::{COLUMNS, Grid};
    use egui::{Pos2, pos2};

    /// The column's ends are level with the pads' and its side with the
    /// ribbon's, as tall as the pads are.
    #[test]
    fn the_column_fills_its_place_and_its_keys_share_the_height() {
        for taller in [0.0, 60.0, 227.0] {
            let middle = MIDDLE + vec2(0.0, taller);
            let grid = Grid::of(Rect::from_min_size(pos2(28.0, 644.0), middle));
            let halves: [Rect; 8] = std::array::from_fn(|i| slot(grid.tray, i, 1));
            assert_eq!(halves[0].top(), grid.pads[0].top());
            assert!((halves[7].bottom() - grid.tray.bottom()).abs() < 0.01);
            assert_eq!(grid.tray.right(), grid.bar.right());
            assert!(grid.tray.bottom() <= grid.pads[3 * COLUMNS].bottom());
            for pair in halves.windows(2) {
                assert!((pair[1].top() - pair[0].bottom() - LINE).abs() < 0.01);
                assert!((pair[1].height() - pair[0].height()).abs() < 0.01);
            }
            assert!(halves[0].height() >= 48.0, "a half key is a finger tall");
            let whole = slot(grid.tray, 4, 2);
            assert!((whole.top() - halves[4].top()).abs() < 0.01);
            assert!((whole.bottom() - halves[5].bottom()).abs() < 0.01);
        }
    }

    #[test]
    fn only_a_ribbons_end_keys_are_round() {
        let key = |x| Rect::from_min_size(Pos2::new(x, 0.0), vec2(50.0, 56.0));
        let ribbon = Rect::from_min_size(Pos2::ZERO, vec2(150.0, 56.0));
        assert_eq!(corners(key(50.0), ribbon), CornerRadius::ZERO);
        let (first, last) = (corners(key(0.0), ribbon), corners(key(100.0), ribbon));
        assert_eq!([first.nw, first.ne, first.sw, first.se], [6, 0, 8, 0]);
        assert_eq!([last.nw, last.ne, last.sw, last.se], [0, 6, 0, 8]);
        assert_eq!(corners(ribbon, ribbon), RIBBON);
    }
}
