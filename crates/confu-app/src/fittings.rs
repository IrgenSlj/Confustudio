//! The parts the faces of the pedals and the instruments are made of: name
//! plates, shells, screens and screws here, the knobs in [`knob`], the keys,
//! and faders in [`key`]. A face says where its parts stand and in
//! which colours; a part is drawn the same on every face. The metal comes as
//! one picture ([`cell`]); until it is there a part is whole in its plain
//! colour.

use egui::epaint::text::TextFormat;
use egui::text::LayoutJob;
use egui::{
    Align, Color32, CornerRadius, FontFamily, FontId, Galley, Painter, Pos2, Rect, Shape, Stroke,
    StrokeKind, pos2, vec2,
};
use std::sync::Arc;

use confu_widgets::paint;
use confu_widgets::style::{colour, round};
use confu_widgets::tokens::Tokens;

use crate::fonts::PLATE;
use crate::prints;

pub mod key;
pub mod knob;
pub mod plain;

/// The print's inks, the palette's own: a print is the same in both looks.
pub const INK: Color32 = Color32::from_rgb(0x13, 0x13, 0x14);
pub const GLASS: Color32 = Color32::from_rgb(0x0f, 0x0c, 0x0b);
pub const SHADE: Color32 = Color32::from_rgb(0x39, 0x37, 0x36);
pub const SOCKET: Color32 = Color32::from_rgb(0xa7, 0xa4, 0xa0);
pub const PEBBLE: Color32 = Color32::from_rgb(0x8c, 0x89, 0x85);
pub const CONSOLE: Color32 = Color32::from_rgb(0xd4, 0xd1, 0xce);
pub const LINEN: Color32 = Color32::from_rgb(0xeb, 0xe8, 0xe5);
pub const MILK: Color32 = Color32::from_rgb(0xfc, 0xfb, 0xf9);
pub const CREAM: Color32 = Color32::from_rgb(0xf7, 0xe0, 0xb5);
pub const IVORY: Color32 = Color32::from_rgb(0xff, 0xf3, 0xd6);
pub const HONEY: Color32 = Color32::from_rgb(0xff, 0xae, 0x00);
/// A light that is off.
pub const UNLIT: Color32 = Color32::from_rgb(0x4a, 0x47, 0x44);
/// A key that is off, on glass.
pub const OFF: Color32 = Color32::from_rgba_premultiplied(18, 18, 18, 18);

/// The type of a control's name and of its value, before a face's own scale.
pub const NAME: f32 = 11.8;
const VALUE: f32 = 10.6;
/// A control's plate: its height, its words' baseline, the room at both ends
/// together, and how far down its shadow lies.
const PLATE_TALL: f32 = 14.2;
const BASE: f32 = 10.8;
pub const ENDS: f32 = 10.0;
const DROP: f32 = 1.3;
/// The plates' and a control's corners.
const CORNERS: [f32; 2] = [3.0, 3.0];
/// A title: its name's type, height and baseline, its kind's, and the room
/// before their words.
const TITLE: [f32; 3] = [14.6, 17.2, 0.78];
const KIND: [f32; 3] = [11.6, 15.0, 0.755];
const TITLE_PAD: f32 = 5.5;
const TITLE_GAP: f32 = 4.0;
/// The letters of the name plates, a little closer than they come: the face
/// brings no table of pairs.
const CLOSER: f32 = -0.035;
/// The picture of the parts: its cells in a row and in a column.
const CELLS: [f32; 2] = [4.0, 3.0];

/// `#rrggbb`.
pub const fn hex(rgb: u32) -> Color32 {
    Color32::from_rgb((rgb >> 16) as u8, (rgb >> 8) as u8, rgb as u8)
}

/// White at `strong`.
pub fn white(strong: f32) -> Color32 {
    Color32::from_white_alpha(round8(strong))
}

/// Black at `strong`.
pub fn black(strong: f32) -> Color32 {
    Color32::from_black_alpha(round8(strong))
}

fn round8(share: f32) -> u8 {
    (share * 255.0).round() as u8
}

/// What reads on `fill`: ink on a light colour, ivory on a dark one.
pub fn reads_on(fill: Color32) -> Color32 {
    let [r, g, b, _] = egui::Rgba::from(fill).to_array();
    if 0.2126 * r + 0.7152 * g + 0.0722 * b > 0.21 {
        INK
    } else {
        IVORY
    }
}

/// The type of names.
pub fn words(size: f32) -> FontId {
    FontId::new(size, FontFamily::Proportional)
}

/// The type of values.
pub fn figures(size: f32) -> FontId {
    FontId::new(size, FontFamily::Monospace)
}

/// How much of `size` the type of `words` keeps to fit in `room`.
pub fn fit(painter: &Painter, text: &str, (size, room): (f32, f32)) -> f32 {
    let drawn = painter.layout_no_wrap(text.to_owned(), words(size), INK);
    (room / drawn.size().x).min(1.0)
}

/// Where a face is drawn, and how many points its unit is.
#[derive(Clone, Copy)]
pub struct Pen<'a> {
    pub painter: &'a Painter,
    pub u: f32,
}

impl Pen<'_> {
    /// The corners of a box: three of `r` units, and `big` bottom right.
    pub fn corners(self, [r, big]: [f32; 2]) -> CornerRadius {
        CornerRadius {
            se: round(big * self.u),
            ..CornerRadius::same(round(r * self.u))
        }
    }

    /// A box filled with `ink`.
    pub fn fill(self, rect: Rect, corners: [f32; 2], ink: Color32) {
        (self.painter).rect_filled(rect, self.corners(corners), ink);
    }

    /// A line `wide` units inside a box's edge.
    pub fn edge(self, rect: Rect, corners: [f32; 2], (wide, ink): (f32, Color32)) {
        let line = Stroke::new(wide * self.u, ink);
        (self.painter).rect_stroke(rect, self.corners(corners), line, StrokeKind::Inside);
    }

    /// A light that falls over a box, from its top's tint over its middle's
    /// to its foot's.
    pub fn sheen(self, rect: Rect, corners: [f32; 2], [top, middle, foot]: [Color32; 3]) {
        let tint = |at: Pos2| {
            let down = ((at.y - rect.top()) / rect.height() * 2.0).clamp(0.0, 2.0);
            if down < 1.0 {
                top.lerp_to_gamma(middle, down)
            } else {
                middle.lerp_to_gamma(foot, down - 1.0)
            }
        };
        paint::shaded(self.painter, rect, self.corners(corners), tint);
    }

    /// A disc.
    pub fn disc(self, at: Pos2, r: f32, ink: Color32) {
        self.painter.circle_filled(at, r * self.u, ink);
    }

    /// `galley` with its baseline at `at`, which is its left, its middle or
    /// its right.
    pub fn set(self, at: Pos2, from: Align, galley: Arc<Galley>) {
        let base =
            (galley.rows.first()).and_then(|row| Some(row.pos.y + row.glyphs.first()?.pos.y));
        let left = at.x - galley.size().x * from.to_factor();
        let at = pos2(left, at.y - base.unwrap_or(0.0));
        self.painter.galley(at, galley, INK);
    }

    /// `text` with its baseline at `at`.
    pub fn say(
        self,
        at: Pos2,
        from: Align,
        (text, font): (impl Into<String>, FontId),
        ink: Color32,
    ) {
        let galley = self.painter.layout_no_wrap(text.into(), font, ink);
        self.set(at, from, galley);
    }

    /// `text` in the middle of `rect`, `size` units high.
    pub fn centred(self, rect: Rect, (text, size): (&str, f32), ink: Color32) {
        let base = rect.center() + vec2(0.0, size * 0.35 * self.u);
        self.say(base, Align::Center, (text, words(size * self.u)), ink);
    }

    /// A plate in its shadow.
    pub fn plate(self, rect: Rect, ink: Color32) {
        self.fill(
            rect.translate(vec2(0.0, DROP * self.u)),
            CORNERS,
            black(0.4),
        );
        self.fill(rect, CORNERS, ink);
    }

    /// A sunk screen of glass.
    pub fn glass(self, rect: Rect) {
        self.fill(rect, [4.0, 14.0], GLASS);
        self.edge(rect, [4.0, 14.0], (1.0, white(0.14)));
    }

    /// A raised plate of light metal, for lamps and keys.
    pub fn raised(self, rect: Rect) {
        let u = self.u;
        let under = rect
            .translate(vec2(0.0, 4.0 * u))
            .expand2(vec2(0.5 * u, 0.0));
        self.fill(under, [5.0, 16.0], black(0.38));
        self.fill(rect.translate(vec2(0.0, 2.6 * u)), [4.0, 15.0], PEBBLE);
        self.fill(rect, [4.0, 15.0], CONSOLE);
        let light = [white(0.35), Color32::TRANSPARENT, black(0.08)];
        self.sheen(rect, [4.0, 15.0], light);
        self.edge(rect, [4.0, 15.0], (1.1, white(0.75)));
    }

    /// The edge of a face in the console's metal, `corners` round, lit from
    /// the top left.
    pub fn shell(self, rect: Rect, corners: [f32; 2], tokens: &Tokens) {
        let line = 1.2 * self.u;
        let p = &tokens.pedal;
        self.fill(rect, corners, colour(p.metal_lo));
        let lit = Rect::from_min_max(rect.min, rect.max - vec2(line, line));
        self.fill(lit, corners, colour(p.metal_hi));
        self.fill(rect.shrink(line), corners, colour(p.metal));
    }

    /// A screw of radius `r`, its slot `turned` degrees.
    pub fn screw(self, at: Pos2, r: f32, turned: f32) {
        self.disc(at + vec2(0.0, 0.6 * self.u), r, black(0.4));
        self.disc(at, r, SOCKET);
        let way = egui::Vec2::angled(turned.to_radians()) * r * 0.7 * self.u;
        let slot = Stroke::new(r * 0.36 * self.u, SHADE);
        self.painter.line_segment([at - way, at + way], slot);
    }

    /// The picture of the part `cell` over a knob `across` points wide at
    /// `at`, turned by `angle`.
    pub fn part(self, cell: Cell, (at, across): (Pos2, f32), angle: f32) {
        let side = across * cell::REACH;
        let rect = Rect::from_center_size(at, vec2(side, side));
        let n = cell as usize;
        let first = vec2((n % 4) as f32, (n / 4) as f32);
        let share = vec2(1.0 / CELLS[0], 1.0 / CELLS[1]);
        let uv = Rect::from_min_size((first * share).to_pos2(), share);
        prints::turned(self.painter, (rect, angle), ("parts", uv));
    }

    /// A light of radius `r` in its dark hole, `on` from none to whole.
    pub fn light(self, at: Pos2, [r, hole]: [f32; 2], (light, on): (Color32, f32)) {
        self.disc(at, hole, GLASS);
        if on > 0.0 {
            self.disc(at, r * 2.1, light.gamma_multiply(0.3 * on));
        }
        self.disc(at, r, UNLIT.lerp_to_gamma(light, on));
    }

    /// The lamp that says a pedal is on, in `light` if it is.
    pub fn lamp(self, at: Pos2, light: Option<Color32>) {
        self.disc(at, 8.75, GLASS);
        if let Some(light) = light {
            self.disc(at, 15.0, light.gamma_multiply(0.28));
            self.disc(at, 6.6, light);
            self.disc(at - vec2(1.8, 2.0) * self.u, 2.0, white(0.75));
        } else {
            self.disc(at, 6.6, UNLIT);
        }
    }

    /// The foot switch, `across` wide.
    pub fn foot(self, at: Pos2, across: f32) {
        let r = across / 2.0 * self.u;
        let nut = (0..6)
            .map(|n| at + egui::Vec2::angled((60.0 * n as f32).to_radians()) * r)
            .collect();
        let nut = Shape::convex_polygon(nut, hex(0xba_b8b5), Stroke::new(0.8 * self.u, SHADE));
        self.painter.add(nut);
        self.disc(at, across * 0.355, SHADE);
        self.disc(at, across * 0.327, hex(0xc0_bdb9));
        self.part(Cell::Foot, (at, across * self.u * cell::KNOB / 60.0), 0.0);
    }

    /// The title of a face: `name` on `fill` and what it is on ink, under it
    /// at `under` or, if none, beside it, or neither if it is empty; `scale`
    /// times the type.
    pub fn title(
        self,
        (at, under, scale): (Pos2, Option<f32>, f32),
        [name, kind]: [&str; 2],
        fill: Option<Color32>,
    ) {
        let k = scale * self.u;
        let back = fill.unwrap_or(CREAM);
        let look = |[size, ..]: [f32; 3], family, ink| TextFormat {
            extra_letter_spacing: 0.0,
            ..TextFormat::simple(FontId::new(size * k, family), ink)
        };
        let mut tight = look(TITLE, FontFamily::Name(PLATE.into()), reads_on(back));
        tight.extra_letter_spacing = CLOSER * TITLE[0] * k;
        let plain = look(KIND, FontFamily::Proportional, IVORY);
        let set = |text: &str, look| {
            let job = LayoutJob::single_section(text.to_uppercase(), look);
            self.painter.layout_job(job)
        };
        let print = |at: Pos2, galley: Arc<Galley>, [_, tall, base]: [f32; 3], back| {
            let size = vec2(galley.size().x + 2.0 * TITLE_PAD * k, tall * k);
            let rect = Rect::from_min_size(at, size);
            self.plate(rect, back);
            let base = rect.min + vec2(TITLE_PAD, tall * base) * k;
            (rect, base, galley)
        };
        let (rect, base, galley) = print(at, set(name, tight), TITLE, back);
        if fill.is_some() {
            let line = Color32::from_rgba_unmultiplied(0xff, 0xf6, 0xdc, 158);
            self.edge(rect.shrink(0.5 * self.u), [2.6, 2.6], (1.0, line));
        }
        self.set(base, Align::Min, galley);
        let at = match under {
            Some(y) => pos2(at.x, y),
            None => {
                let middle = (TITLE[1] - KIND[1]) / 2.0 * k;
                rect.right_top() + vec2(TITLE_GAP * self.u, middle)
            }
        };
        if !kind.is_empty() {
            let (_, base, galley) = print(at, set(kind, plain), KIND, INK);
            self.set(base, Align::Min, galley);
        }
    }
}

/// How a control's name stands under it, and its value in its place while
/// the control is in use.
#[derive(Clone, Copy, Debug)]
pub struct Name<'a> {
    /// The words.
    pub words: &'a str,
    /// Its ink where it stands on the print itself; on a cream plate if none.
    pub ink: Option<Color32>,
    /// Its scale.
    pub scale: f32,
    /// How wide it may be, in units.
    pub room: Option<f32>,
    /// Closer to its knob, where another stands right under it.
    pub near: bool,
}

impl<'a> Name<'a> {
    /// `words` at `scale`, in `ink` or on a plate.
    pub const fn new(words: &'a str, ink: Option<Color32>, scale: f32) -> Self {
        Self {
            words,
            ink,
            scale,
            room: None,
            near: false,
        }
    }

    /// How wide it is, in units.
    pub fn wide(&self, pen: Pen<'_>) -> f32 {
        let set = (self.words.to_owned(), words(NAME * self.scale * pen.u), INK);
        pen.painter.layout_no_wrap(set.0, set.1, set.2).size().x / pen.u
    }

    /// Where it begins under the knob `across` points wide at `at`.
    pub fn under(&self, (at, across): (Pos2, f32), u: f32) -> Pos2 {
        let by = if self.near {
            across * 0.385
        } else {
            across * 0.395 + 1.4 * u
        };
        at + vec2(0.0, by)
    }

    /// Draws it under `top`, its middle there; `value` in its place, and
    /// `held` on ink: the held scene has a lock on it.
    pub fn show(&self, pen: Pen<'_>, top: Pos2, (value, wide): (Option<&str>, f32), held: bool) {
        let k = self.scale * pen.u;
        let base = top + vec2(0.0, BASE * k);
        let on = |width: f32| {
            let size = vec2(width, PLATE_TALL * k);
            Rect::from_min_size(top - vec2(width / 2.0, 0.0), size)
        };
        if let Some(value) = value {
            let set = (pen.painter).layout_no_wrap(value.to_owned(), figures(VALUE * k), IVORY);
            let rect = on(wide.max(set.size().x * 0.93 + 9.0 * k));
            pen.fill(rect, CORNERS, GLASS);
            pen.edge(rect, CORNERS, (0.8, white(0.2)));
            return pen.set(base, Align::Center, set);
        }
        let ink = match self.ink {
            _ if held => IVORY,
            Some(ink) => ink,
            None => INK,
        };
        let look = (words(NAME * k), ink);
        let room = self.room.map_or(f32::INFINITY, |room| room * pen.u);
        let set = paint::fitted(pen.painter, self.words.to_owned(), look, room);
        if held || self.ink.is_none() {
            let rect = on(set.size().x + ENDS * k);
            pen.plate(rect, if held { INK } else { CREAM });
        }
        pen.set(base, Align::Center, set);
    }
}

pub use cell::Cell;

/// The picture of the parts, which `cargo xtask art` draws in this order.
pub mod cell {
    /// A cell's side for a knob [`KNOB`] units across, as a share of it.
    pub const REACH: f32 = 84.0 / KNOB;
    /// The knob a cell is drawn for, across, in units.
    pub const KNOB: f32 = 80.0;

    /// A part.
    #[derive(Clone, Copy, Debug, PartialEq, Eq)]
    pub enum Cell {
        /// The light on a pedal's cap and its edge.
        Shade,
        /// The grey cap in two storeys.
        Silver,
        /// The toothed skirt of a brass knob, which turns.
        BrassSkirt,
        /// Its ivory top.
        Brass,
        /// The fluted skirt, which turns.
        FlutedSkirt,
        /// The light on it and its silver cap.
        Fluted,
        /// The two for a knob in steps.
        LobedSkirt,
        /// The light on it and its silver cap.
        Lobed,
        /// The dark toothed skirt, which turns.
        StepSkirt,
        /// Its dark cap.
        Step,
        /// The pointed cap of a knob in steps, which turns.
        Beak,
        /// The foot switch.
        Foot,
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use confu_widgets::tokens::STUDIO;

    #[test]
    fn the_prints_inks_are_the_palettes() {
        let tokens = Tokens::built_in(STUDIO).expect("the built-in tokens read");
        for (name, ink) in [
            ("pal-ink", INK),
            ("pal-glass", GLASS),
            ("pal-shade", SHADE),
            ("pal-socket", SOCKET),
            ("pal-pebble", PEBBLE),
            ("pal-console", CONSOLE),
            ("pal-linen", LINEN),
            ("pal-milk", MILK),
            ("pal-cream", CREAM),
            ("pal-screen-ink", IVORY),
            ("pal-honey", HONEY),
        ] {
            assert_eq!(tokens.colour(name).map(colour), Some(ink), "{name}");
        }
    }
}
