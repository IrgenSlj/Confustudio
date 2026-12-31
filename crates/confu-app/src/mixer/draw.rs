//! How a strip draws (the mixer's sheet): its body, screen, knob, keys,
//! fader and lights. The knob, the caps and the lit keys come from the
//! sheet's own paint list; the rest is plain boxes and words.
//!
//! A strip is wider than the sheet's, to stand over its track's key: its
//! screen and its keys reach as near its edges as the sheet's do, and the
//! other parts keep the sheet's size and stand in its middle.

use std::ops::RangeInclusive;

use confu_modules::mixer::{EQ_RANGE_DB, EqSettings};
use confu_sdk::{ParamDescriptor, Unit};
use confu_widgets::paint;
use confu_widgets::strings::Text;
use confu_widgets::style::colour;
use confu_widgets::tokens::{Layer, Rgba, Tokens};
use egui::emath::GuiRounding as _;
use egui::epaint::{CornerRadius, Shape, StrokeKind};
use egui::text::{LayoutJob, TextWrapping};
use egui::{Color32, FontFamily, Painter, Pos2, Rect, Stroke, Ui, Vec2, pos2, vec2};

use super::meters::{self, Lights};
use crate::bar::{centred, word};
use crate::caps::{self, Place};
use crate::chassis;
use crate::fittings::knob::SWEEP;
use crate::fittings::plain::against;
use crate::parts::Parts;
use crate::seq::mix;
use crate::strip::{self, SPACE};

/// The sheet's paint list, less its plain parts.
pub static LIST: &str = include_str!("../../../../assets/boards/gb1-mixer.json");

/// The corners of the well, of a strip and its keys, and of the screen.
pub const WELL: CornerRadius = CornerRadius::same(10);
pub const KEY: CornerRadius = CornerRadius {
    nw: 8,
    ne: 8,
    sw: 8,
    se: 16,
};
const STRIP: CornerRadius = KEY;
pub const SCREEN: CornerRadius = CornerRadius::same(4);
/// How far a strip's body goes from the faceplate to the well.
const SUNK: f32 = 0.45;
/// The current track's strip: a line outside it in its track's light.
/// Half the gap wide, so it stays clear of the next strip.
const CURRENT: f32 = SPACE / 2.0;
/// The focus ring and its gap.
const FOCUS: f32 = 3.0;

/// The knob's radius, its box in the paint list, and its lights: how many
/// round it, how far out and how wide.
const KNOB: f32 = 22.0;
const KNOB_BOX: f32 = 68.0;
const DOTS: usize = 21;
const DOTS_OUT: f32 = 9.0;
const DOT: f32 = 3.8;
/// Its pointer, from the middle, and how wide.
const POINTER: [f32; 2] = [2.2, 19.0];
const POINTER_WIDTH: f32 = 3.08;
/// A held knob's size.
pub const HELD: f32 = 0.97;
/// How far under a knob's middle its only line stands.
const CLOSE: f32 = 32.5;
/// The smallest type under a small knob.
const LEAST_TYPE: f32 = 9.0;

/// The fader's cap, and the slot's end past the cap's middle.
const CAP: Vec2 = vec2(48.0, 30.0);
const END: f32 = 15.0;
/// The name screen's line, in from its sides and down from the strip's top:
/// 0 dB of a channel's EQ, in the middle of what the number leaves. How far
/// the curve goes up from it for the most a band gives, and its points.
const ZERO: [f32; 2] = [4.0, 45.0];
const CURVE: f32 = 18.0;
const POINTS: usize = 51;
/// What the curve is worked out for: the sound's rate, and the lowest and
/// highest notes heard.
const RATE: f32 = 48_000.0;
const HEARD: [f32; 2] = [20.0, 20_000.0];
/// The mark where a fader reads 0 dB: its left, its length and how thick.
const MARK: [f32; 3] = [3.0, 14.0, 4.0];
/// The fader's ticks, and how wide a light beside it is.
const TICKS: usize = 9;
const LIGHT: f32 = 6.5;
/// How far the unlit light to mix at goes from its socket to milk.
const AIM: f32 = 0.45;

const WHITE: Rgba = Rgba::hex(0xffff_ffff);
const BLACK: Rgba = Rgba::hex(0x0000_00ff);

/// Where a knob stands, and its size against the sheet's.
#[derive(Clone, Copy)]
pub struct Dial {
    pub centre: Pos2,
    pub scale: f32,
}

impl Dial {
    /// The knob itself.
    pub fn rect(&self) -> Rect {
        Rect::from_center_size(self.centre, Vec2::splat(2.0 * KNOB * self.scale))
    }

    /// The knob with the ring of dots round it.
    pub fn ringed(&self) -> Rect {
        self.rect().expand(12.0 * self.scale)
    }
}

/// How wide a strip's screen and its keys are: the gap between strips is
/// left at their sides too. A strip over several keys has them as wide.
const WIDE: f32 = strip::width(chassis::MIDDLE.x) - 2.0 * SPACE;

/// Where a strip's parts lie: the sheet's places, from the strip's top
/// and its middle.
pub struct Sheet {
    /// The top of the strip, at the sheet's left edge.
    at: Pos2,
    foot: f32,
}

impl Sheet {
    /// The strip in `rect`: the sheet's is 74 points wide.
    pub fn of(rect: Rect) -> Self {
        Self {
            at: pos2(rect.center().x - 37.0, rect.top()),
            foot: rect.bottom(),
        }
    }

    fn part(&self, x: f32, y: f32, w: f32, h: f32) -> Rect {
        Rect::from_min_size(self.at + vec2(x, y), vec2(w, h))
    }

    /// A part as wide as the strip has room for, `y` down.
    fn across(&self, y: f32, h: f32) -> Rect {
        self.part(37.0 - WIDE / 2.0, y, WIDE, h)
    }

    /// The name screen.
    pub fn screen(&self) -> Rect {
        self.across(SPACE, 64.0)
    }

    /// The knob, or a return's `second`.
    pub fn knob(&self, second: bool) -> Dial {
        Dial {
            centre: self.at + vec2(37.0, if second { 196.0 } else { 106.0 }),
            scale: 1.0,
        }
    }

    /// The mute key's face, or the solo key's.
    pub fn key(&self, solo: bool) -> Rect {
        self.across(if solo { 212.0 } else { 175.0 }, 30.0)
    }

    /// The fader's slot: a taller strip has a longer one.
    fn slot(&self) -> Rect {
        Rect::from_min_max(
            self.at + vec2(33.5, 258.0),
            pos2(self.at.x + 40.5, self.foot - 29.0),
        )
    }

    /// Where the ticks and the lights start, from the strip's top, and
    /// how far down they go.
    fn scale(&self) -> (f32, f32) {
        let slot = self.slot();
        (slot.top() - self.at.y, slot.height() - 16.0)
    }

    /// The line under the fader that reads its level.
    pub fn reading(&self) -> Rect {
        let y = self.foot - self.at.y - 15.0;
        self.part(0.0, y, READING.x, READING.y)
    }

    /// How far the cap goes, in points.
    pub fn throw(&self) -> f32 {
        self.slot().height() - 2.0 * END
    }

    /// The height of the cap's middle at `travel`.
    fn stop(&self, travel: f32) -> f32 {
        self.slot().bottom() - END - travel * self.throw()
    }
}

fn faint(rgb: Rgba, alpha: f32) -> Rgba {
    Rgba {
        a: (alpha * 255.0).round() as u8,
        ..rgb
    }
}

/// A line round the inside of a box.
fn inside(width: f32, colour: Rgba) -> Layer {
    Layer {
        inset: true,
        offset: [0.0, 0.0],
        blur: 0.0,
        spread: width,
        colour,
    }
}

/// The well the strips stand in.
pub fn well(painter: &Painter, rect: Rect, tokens: &Tokens) {
    let (c, shadow) = (&tokens.colours, &tokens.shadows.well);
    paint::rounded_box(painter, rect, WELL, c.well, shadow);
}

/// A light strip's body, with the line `ring` outside it while it is
/// in hand.
pub fn body(painter: &Painter, rect: Rect, ring: Option<Rgba>, tokens: &Tokens) {
    let c = &tokens.colours;
    let edge = inside(1.0, faint(BLACK, 0.063));
    paint::rounded_box(
        painter,
        rect,
        STRIP,
        mix(c.faceplate, c.well, SUNK),
        &[edge],
    );
    if let Some(light) = ring {
        around(painter, rect, light);
    }
}

/// The line outside the strip in hand.
fn around(painter: &Painter, rect: Rect, light: Rgba) {
    let stroke = Stroke::new(CURRENT, colour(light));
    painter.rect_stroke(rect, STRIP, stroke, StrokeKind::Outside);
}

/// The master's dark body, its top edge caught by the light, with the
/// line `ring` outside it while it is in hand.
pub fn dark(painter: &Painter, rect: Rect, ring: Option<Rgba>, tokens: &Tokens) {
    let edge = inside(1.0, faint(WHITE, 0.078));
    paint::rounded_box(painter, rect, STRIP, tokens.colours.strip_dark, &[edge]);
    let across = rect.x_range().shrink(f32::from(STRIP.nw));
    let light = Stroke::new(1.0, colour(faint(WHITE, 0.122)));
    painter.hline(across, rect.top() + 0.5, light);
    if let Some(light) = ring {
        around(painter, rect, light);
    }
}

/// What a name screen shows under a strip's number.
pub enum Under<'a> {
    /// The line alone.
    Nothing,
    /// The line and words below it.
    Words(&'a str),
    /// The channel's EQ: the line is 0 dB.
    Eq(EqSettings),
}

/// The curve of a channel's EQ across its screen, lows to highs, or `None`
/// where it is flat. A cut runs on down, out of the screen.
fn curve(sheet: &Sheet, eq: EqSettings) -> Option<Vec<Pos2>> {
    let along = |i: usize| i as f32 / (POINTS - 1) as f32;
    let [low, high] = HEARD;
    let heard = (0..POINTS).map(|i| low * (high / low).powf(along(i)));
    let levels: Vec<f32> = eq.response_curve(heard, RATE).collect();
    if levels.iter().all(|&db| db == 0.0) {
        return None;
    }
    let screen = sheet.screen().x_range().shrink(ZERO[0]);
    let at = |(i, db): (usize, f32)| {
        let up = db.min(EQ_RANGE_DB) / EQ_RANGE_DB * CURVE;
        let x = screen.min + screen.span() * along(i);
        pos2(x, sheet.at.y + ZERO[1] - up)
    };
    Some(levels.into_iter().enumerate().map(at).collect())
}

/// The name screen: a strip's number, and what is under it.
pub fn screen(
    painter: &Painter,
    sheet: &Sheet,
    (number, under): (&str, Under<'_>),
    tokens: &Tokens,
) {
    let c = &tokens.colours;
    let rect = sheet.screen();
    paint::rounded_box(painter, rect, SCREEN, c.screen, &[inside(2.0, BLACK)]);
    let led = colour(c.led);
    let job = word(number, FontFamily::Monospace, 15.0, 0.0, led);
    centred(painter, sheet.across(8.0, 15.0), job, led);
    let curve = match under {
        Under::Eq(eq) => curve(sheet, eq),
        _ => None,
    };
    let line = sheet.across(ZERO[1] - 0.5, 1.0);
    let line = line.shrink2(vec2(ZERO[0], 0.0));
    let dim = if curve.is_some() { 0.35 } else { 0.55 };
    painter.rect_filled(line, 0.0, led.gamma_multiply(dim));
    if let Some(curve) = curve {
        let glass = painter.with_clip_rect(painter.clip_rect().intersect(rect.shrink(2.0)));
        glass.add(Shape::line(curve, Stroke::new(2.0, led)));
    }
    let Under::Words(name) = under else {
        return;
    };
    let label = &tokens.styles.label_11;
    let sans = FontFamily::Proportional;
    let mut job = word(&name.to_uppercase(), sans, label.size, label.tracking, led);
    job.wrap = TextWrapping {
        max_width: rect.width() - 6.0,
        max_rows: 1,
        break_anywhere: true,
        overflow_character: Some('…'),
    };
    centred(painter, sheet.across(45.0, 22.0), job, led);
}

/// The lights on round a knob at `travel`: the one it starts from, the
/// middle where it goes `both` ways, and each one the pointer has reached.
pub fn lit(travel: f32, both: bool) -> RangeInclusive<usize> {
    if !both {
        return 0..=(travel * (DOTS - 1) as f32 + 1e-3) as usize;
    }
    let middle = DOTS / 2;
    let turned = (2.0 * travel - 1.0) * middle as f32;
    // A hair more, for a pan that reaches a dot exactly.
    let reached = (turned.abs() + 1e-3) as usize;
    if turned < 0.0 {
        middle - reached..=middle
    } else {
        middle..=middle + reached
    }
}

/// Where a fader's travel meets 0 dB: a level in decibels, or a gain.
pub fn unity(level: &ParamDescriptor) -> f32 {
    level.to_normalized(if level.unit == Unit::Db { 0.0 } else { 1.0 })
}

/// The knob turned to `travel`, its lights on from the middle to there, or
/// from the first where it does not go `both` ways.
pub fn knob(
    ui: &Ui,
    dial: Dial,
    (travel, both, held): (f32, bool, bool),
    (tokens, parts): (&Tokens, &Parts),
) {
    let Dial { centre, scale } = dial;
    let way = |travel: f32| {
        let angle = SWEEP * (2.0 * travel - 1.0);
        vec2(angle.sin(), -angle.cos())
    };
    for i in lit(travel, both) {
        let at = centre + way(i as f32 / (DOTS - 1) as f32) * (KNOB + DOTS_OUT) * scale;
        parts.stand(ui, "dot", at - Vec2::splat(DOT / 2.0 * scale), scale);
    }
    let size = if held { HELD } else { 1.0 } * scale;
    if caps::wear(ui.painter(), Place::Mixer, (centre, KNOB * size), travel) {
        return;
    }
    let corner = centre - Vec2::splat(KNOB_BOX / 2.0 * size);
    parts.stand(ui, if held { "knob-held" } else { "knob" }, corner, size);
    let [from, end] = POINTER.map(|r| centre + way(travel) * r * size);
    let (ink, width) = (colour(tokens.colours.milk_50), POINTER_WIDTH * size);
    let painter = ui.painter();
    painter.line_segment([from, end], Stroke::new(width, ink));
    for tip in [from, end] {
        painter.circle_filled(tip, width / 2.0, ink);
    }
}

/// A knob's name and its value under it, inverted while `locked` in the
/// held scene.
pub fn under(
    painter: &Painter,
    dial: Dial,
    (name, value, locked): (&str, &str, bool),
    look: (&Tokens, bool),
) {
    line(painter, dial, (35.5, name, false, false), look);
    line(painter, dial, (49.5, value, true, locked), look);
}

/// One line under a knob that has no room for two: its name, or its value.
pub fn close(
    painter: &Painter,
    dial: Dial,
    (words, value, locked): (&str, bool, bool),
    look: (&Tokens, bool),
) {
    line(painter, dial, (CLOSE, words, value, locked), look);
}

/// The pill of `fill` under `job`'s words centred at `at`.
fn pill(painter: &Painter, at: Pos2, job: LayoutJob, fill: Color32) {
    let size = painter.layout_job(job).size() + vec2(6.0, 2.0);
    painter.rect_filled(Rect::from_center_size(at, size), 2.0, fill);
}

/// What is written on a strip, light on a `dark` one.
pub fn ink((tokens, dark): (&Tokens, bool)) -> Color32 {
    let c = &tokens.colours;
    colour(if dark { c.milk_50 } else { c.ink })
}

/// `words` centred `y` under a knob's middle, a value in the digits' type,
/// light on a `dark` strip.
fn line(
    painter: &Painter,
    dial: Dial,
    (y, words, value, locked): (f32, &str, bool, bool),
    (tokens, dark): (&Tokens, bool),
) {
    let fill = ink((tokens, dark));
    let ink = if locked { against(fill, tokens) } else { fill };
    let size = (10.5 * dial.scale).max(LEAST_TYPE);
    let job = if value {
        word(words, FontFamily::Monospace, size, 0.0, ink)
    } else {
        let sans = FontFamily::Proportional;
        word(&words.to_uppercase(), sans, size, 0.07, ink)
    };
    let at = dial.centre + vec2(0.0, y) * dial.scale;
    if locked {
        pill(painter, at, job.clone(), fill);
    }
    centred(
        painter,
        Rect::from_center_size(at, vec2(74.0, 17.0)),
        job,
        ink,
    );
}

/// The mute or the solo key: raised, lit while it is on, and down under a
/// finger.
pub fn key(
    ui: &Ui,
    sheet: &Sheet,
    (solo, on, held): (bool, bool, bool),
    (tokens, parts): (&Tokens, &Parts),
) {
    let (raise, press) = (&tokens.shadows.raise, &tokens.shadows.press);
    let face = sheet.key(solo);
    let slot = Rect::from_min_max(face.min, face.max + vec2(0.0, paint::hang(raise)));
    let stands = if held { press } else { raise };
    let face = paint::face_in(slot, stands, raise);
    if on {
        let lit = match (solo, held) {
            (true, false) => "solo",
            (true, true) => "solo-held",
            (false, false) => "mute",
            (false, true) => "mute-held",
        };
        parts.stand(ui, lit, face.min, 1.0);
        return;
    }
    let c = &tokens.colours;
    paint::rounded_box(ui.painter(), face, KEY, c.raised, stands);
    let name = if solo { Text::Solo } else { Text::Mute }.name();
    let ink = colour(c.ink);
    let sans = FontFamily::Proportional;
    let job = word(&name.to_uppercase(), sans, 12.5, 0.08, ink);
    centred(ui.painter(), face, job, ink);
}

/// A key on the master's strip.
pub struct Face {
    /// Its place, from the top.
    place: usize,
    word: Text,
    /// A smaller word under it, on a key that takes the next place too.
    pub under: Option<Text>,
    fill: Rgba,
    ink: Rgba,
    /// Down, its word glowing.
    pub lit: bool,
}

impl Face {
    pub fn new(place: usize, word: Text, (fill, ink): (Rgba, Rgba)) -> Self {
        Self {
            place,
            word,
            under: None,
            fill,
            ink,
            lit: false,
        }
    }
}

/// A key on the master's strip, faint while it is off; returns its place.
pub fn plain(
    painter: &Painter,
    sheet: &Sheet,
    face: &Face,
    (enabled, held): (bool, bool),
    tokens: &Tokens,
) -> Rect {
    let rows = [80.0, 132.0, 183.0];
    let top = rows[face.place];
    let last = rows[face.place + usize::from(face.under.is_some())];
    let rect = sheet.across(top, last + 42.0 - top);
    let outside = |y: f32, blur: f32, spread: f32, alpha: f32| Layer {
        inset: false,
        offset: [0.0, y],
        blur,
        spread,
        colour: faint(BLACK, alpha),
    };
    let shine = Layer {
        offset: [0.0, 1.0],
        ..inside(0.0, faint(WHITE, 0.251))
    };
    let raise = [
        shine,
        outside(3.0, 0.0, 0.0, 0.251),
        outside(6.0, 8.0, -4.0, 0.376),
    ];
    let mut stands = if held || face.lit {
        tokens.shadows.press.to_vec()
    } else {
        raise.to_vec()
    };
    if face.lit {
        stands.push(Layer {
            colour: face.ink,
            ..outside(0.0, 10.0, -2.0, 1.0)
        });
    }
    let slot = Rect::from_min_max(rect.min, rect.max + vec2(0.0, paint::hang(&raise)));
    let down = paint::face_in(slot, &stands, &raise);
    let mut painter = painter.clone();
    if !enabled {
        painter.multiply_opacity(0.4);
    }
    paint::rounded_box(&painter, down, KEY, face.fill, &stands);
    let ink = colour(face.ink);
    let write = |text: Text, size: f32, at: Rect| {
        let mono = FontFamily::Monospace;
        let job = word(&text.name().to_uppercase(), mono, size, 0.0, ink);
        centred(&painter, at, job, ink);
    };
    match face.under {
        Some(under) => {
            let (upper, lower) = down.split_top_bottom_at_fraction(0.5);
            write(face.word, 13.0, upper.with_min_y(upper.bottom() - 20.0));
            write(under, LEAST_TYPE, lower.with_max_y(lower.top() + 16.0));
        }
        None => write(face.word, 11.5, down),
    }
    rect
}

/// Where a knob stands in a row `high` points from `top` down the strip,
/// with one line under it: full size where the row and `rect`'s width have
/// the room, as the pan and the returns' knobs are.
pub fn row(rect: Rect, top: f32, high: f32) -> Dial {
    // From a knob's lights down to the foot of its line, and across.
    const OVER: f32 = KNOB + DOTS_OUT + DOT / 2.0;
    const FOOT: f32 = CLOSE + 4.0;
    let scale = (high / (OVER + FOOT))
        .min(rect.width() / (2.0 * OVER))
        .min(1.0);
    let spare = (high - (OVER + FOOT) * scale) / 2.0;
    let y = rect.top() + top + spare + OVER * scale;
    Dial {
        centre: pos2(rect.center().x, y),
        scale,
    }
}

/// Where a fader's ticks stand for its cap, but for the one at `unity`,
/// where the red mark is.
fn ticks(unity: f32) -> impl Iterator<Item = f32> {
    (0..TICKS)
        .map(|i| i as f32 / (TICKS - 1) as f32)
        .filter(move |at| (at - unity).abs() * (TICKS - 1) as f32 >= 0.5)
}

/// The fader's slot, its ticks and the red one at `unity`.
pub fn slot(painter: &Painter, sheet: &Sheet, (unity, dark): (f32, bool), tokens: &Tokens) {
    let c = &tokens.colours;
    let slot = sheet.slot();
    let deep = Layer {
        offset: [0.0, 1.0],
        blur: 2.0,
        ..inside(0.0, BLACK)
    };
    paint::rounded_box(painter, slot, SCREEN, c.screen, &[deep]);
    let tick = if dark {
        colour(c.grey_500)
    } else {
        colour(c.ink_muted).gamma_multiply(0.6)
    };
    for at in ticks(unity) {
        let y = sheet.stop(at) - sheet.at.y - 0.7;
        painter.rect_filled(sheet.part(9.0, y, 6.0, 1.39), 0.0, tick);
    }
    let zero = sheet.stop(unity) - sheet.at.y;
    // On whole pixels, so it is as bold on every strip.
    let mark = sheet.part(MARK[0], zero - MARK[2] / 2.0, MARK[1], MARK[2]);
    let mark = mark.round_to_pixels(painter.pixels_per_point());
    painter.rect_filled(mark, 1.0, colour(c.zero_mark));
}

/// The lights beside a fader, the clip's at the top: lit in `led`, or in
/// the warning colour where the level runs out of room.
pub fn lights(
    painter: &Painter,
    sheet: &Sheet,
    (lights, led, dark): (Lights, Rgba, bool),
    tokens: &Tokens,
) {
    let c = &tokens.colours;
    let off = if dark { c.ink_600 } else { c.led_socket };
    let (top, long) = sheet.scale();
    for i in 0..=meters::LEVELS {
        // From 1 at the foot.
        let n = meters::LEVELS + 1 - i;
        let look = match i {
            0 if lights.clip => c.led_red,
            0 => off,
            _ if lights.on(n) && meters::warns(n) => c.orange_led,
            _ if lights.on(n) => led,
            _ if meters::aims(n) => mix(off, c.milk_50, AIM),
            _ => off,
        };
        let y = top + 5.0 + long * i as f32 / meters::LEVELS as f32;
        let light = sheet.part(64.0, y, LIGHT, LIGHT);
        painter.circle_filled(light.center(), LIGHT / 2.0, colour(look));
    }
}

/// The fader's cap at `travel`, a `dark` strip's the light one: where it
/// stands.
pub fn cap(ui: &Ui, sheet: &Sheet, (travel, dark, held): (f32, bool, bool), parts: &Parts) -> Rect {
    let centre = pos2(sheet.slot().center().x, sheet.stop(travel));
    let cap = Rect::from_center_size(centre, CAP);
    let look = match (dark, held) {
        (true, false) => "master",
        (true, true) => "master-held",
        (false, false) => "cap",
        (false, true) => "cap-held",
    };
    parts.stand(ui, look, cap.min, 1.0);
    cap
}

/// A cap's corners, the light one's rounder at the lower right.
pub fn cap_corners(dark: bool) -> CornerRadius {
    CornerRadius {
        se: if dark { 9 } else { 5 },
        ..CornerRadius::same(5)
    }
}

/// The line under a fader that reads its level.
const READING: Vec2 = vec2(74.0, 13.0);

/// The words of a level that reads `value`.
fn reading(value: &str, ink: Color32) -> LayoutJob {
    word(value, FontFamily::Monospace, 11.0, 0.0, ink)
}

/// The level at a strip's foot, inverted while `locked` in the held scene.
pub fn level(
    painter: &Painter,
    sheet: &Sheet,
    (value, dark, locked): (&str, bool, bool),
    tokens: &Tokens,
) {
    let fill = ink((tokens, dark));
    let ink = if locked { against(fill, tokens) } else { fill };
    let line = sheet.reading();
    if locked {
        pill(painter, line.center(), reading(value, ink), fill);
    }
    centred(painter, line, reading(value, ink), ink);
}

/// The focus ring round a part with `corners`.
pub fn ring(painter: &Painter, part: Rect, corners: CornerRadius, tokens: &Tokens) {
    let stroke = Stroke::new(FOCUS, colour(tokens.colours.focus));
    let rect = part.expand(FOCUS);
    painter.rect_stroke(rect, corners + FOCUS as u8, stroke, StrokeKind::Outside);
}

/// The corners that make `rect` round.
pub fn round(rect: Rect) -> CornerRadius {
    CornerRadius::same((rect.width() / 2.0) as u8)
}

/// A value with a true minus sign, as wide as the plus.
pub fn minus(value: String) -> String {
    value.replace('-', "−")
}

#[cfg(test)]
mod tests {
    use super::*;

    /// Against the light behind it, from the key's middle out to its edge.
    #[test]
    fn a_lit_mute_or_solo_keeps_its_word_readable() {
        use confu_widgets::board::{Board, Fill, Look};
        use confu_widgets::tokens::{STAGE, STUDIO};
        for theme in [STUDIO, STAGE] {
            let tokens = Tokens::built_in(theme).unwrap();
            let board = Board::parse(LIST, &tokens).unwrap();
            for name in ["mute", "mute-held", "solo", "solo-held"] {
                let own = board.control(name);
                let looks = board.looks.iter().filter(|p| p.control == own);
                let (mut light, mut ink) = (Vec::new(), None);
                for p in looks {
                    match &p.look {
                        Look::Box(b) => {
                            if let Some(Fill::Radial { ramp, .. }) = b.fills.first() {
                                light.clone_from(&board.ramps[usize::from(*ramp)].stops);
                            }
                        }
                        Look::Text(t) => ink = Some(t.ink),
                        _ => {}
                    }
                }
                assert!(light.len() > 1, "{name} is lit");
                for &(_, behind) in &light[..2] {
                    let reads = ink.unwrap().contrast(behind);
                    assert!(reads >= 4.5, "{name}: {reads} on {behind:?}");
                }
            }
        }
    }

    /// The drawn pans: −0.08, 0.18, −0.12, 0.20, and both ends.
    #[test]
    fn a_pan_lights_each_dot_its_pointer_has_reached() {
        let at = |pan: f32| lit(f32::midpoint(pan, 1.0), true);
        assert_eq!(at(0.0), 10..=10);
        assert_eq!(at(-0.08), 10..=10);
        assert_eq!(at(0.18), 10..=11);
        assert_eq!(at(-0.12), 9..=10);
        assert_eq!(at(0.2), 10..=12);
        assert_eq!((at(-1.0), at(1.0)), (0..=10, 10..=20));
    }

    /// The drawn returns: feedback at 40 %, size at 70 %, and both ends.
    #[test]
    fn a_return_lights_every_dot_up_to_its_pointer() {
        let at = |travel| lit(travel, false);
        assert_eq!((at(0.4), at(0.7)), (0..=8, 0..=14));
        assert_eq!((at(0.0), at(1.0)), (0..=0, 0..=20));
    }

    /// The curve lies along the drawn line where the EQ does nothing, goes
    /// up a band's most and no more, and out of the screen with a filter.
    #[test]
    fn the_name_screen_draws_the_eq() {
        let sheet = Sheet::of(Rect::from_min_size(Pos2::ZERO, vec2(74.0, 533.0)));
        let flat = EqSettings::FLAT;
        assert_eq!(curve(&sheet, flat), None);
        let ends = |eq| {
            let curve = curve(&sheet, eq).expect("a curve");
            let (first, last) = (curve[0], curve[POINTS - 1]);
            let screen = sheet.screen().x_range().shrink(ZERO[0]);
            let near = |a: f32, b: f32| (a - b).abs() < 1e-3;
            assert_eq!(curve.len(), POINTS);
            assert!(near(first.x, screen.min) && near(last.x, screen.max));
            [first.y, last.y]
        };
        let [low, high] = ends(EqSettings { low: 15.0, ..flat });
        assert!((low - 27.0).abs() < 0.1 && (high - 45.0).abs() < 0.1);
        let both = EqSettings {
            low: 15.0,
            mid: 15.0,
            mid_freq: 100.0,
            ..flat
        };
        let top = curve(&sheet, both).expect("a curve");
        assert!(top.iter().all(|p| p.y >= 27.0), "clear of the number");
        let [low, high] = ends(EqSettings {
            filter: -1.0,
            ..flat
        });
        assert!((low - 45.0).abs() < 0.5 && high > sheet.screen().bottom());
    }

    /// Four knobs in a strip's lower part are as large as its pan, each
    /// one's line clear of the lights of the next.
    #[test]
    fn a_column_of_knobs_is_as_large_as_the_pan() {
        let strip = Rect::from_min_size(Pos2::ZERO, vec2(98.2, 541.0));
        let high = (541.0 - 4.0 - 250.0) / 4.0;
        let [first, next] = [0.0, 1.0].map(|n| row(strip, 250.0 + n * high, high));
        assert_eq!(first.scale, Sheet::of(strip).knob(false).scale);
        assert_eq!(first.centre.x, strip.center().x);
        let lights = next.centre.y - KNOB - DOTS_OUT - DOT / 2.0;
        assert!(first.centre.y + CLOSE + 5.0 < lights);
        // Two columns fit two knobs side by side.
        let half = strip.with_max_x(47.0);
        let small = row(half, 250.0, high);
        assert!(small.scale > 0.7 && small.scale < 0.75);
    }

    /// The red mark stands where the level reads 0 dB, on a return too,
    /// whose level is a gain.
    #[test]
    fn every_fader_marks_the_place_it_reads_nought() {
        let find = |of: &'static [ParamDescriptor], id: &str| {
            let at = of.iter().find(|p| p.id == id).expect("a level");
            unity(at)
        };
        let master = confu_modules::master::DESCRIPTOR.params;
        assert_eq!(
            find(confu_modules::mixer::DESCRIPTOR.params, "ch1_gain"),
            0.75
        );
        assert_eq!(find(master, "gain"), 0.75);
        assert_eq!(find(master, "return_a"), 1.0);
    }

    /// Nor does a grey tick stand beside the red mark: it takes its place.
    #[test]
    fn the_red_mark_stands_in_place_of_a_tick() {
        for unity in [0.75, 1.0] {
            let left: Vec<f32> = ticks(unity).collect();
            assert_eq!(left.len(), TICKS - 1);
            assert!(left.iter().all(|at| (at - unity).abs() > 0.12), "{left:?}");
        }
    }

    /// A return's two knobs are the size and stand on the middle of a
    /// track's pan, and the widest level fits its line under the fader.
    #[test]
    fn returns_match_the_pan_and_a_level_keeps_to_one_line() {
        let sheet = Sheet::of(Rect::from_min_size(pos2(0.0, 0.0), vec2(74.0, 500.0)));
        let [pan, second] = [false, true].map(|n| sheet.knob(n).rect());
        assert_eq!(
            (pan.size(), pan.center().x),
            (second.size(), second.center().x)
        );
        assert!(second.top() > pan.bottom());

        let ctx = egui::Context::default();
        ctx.set_fonts(crate::fonts::fonts());
        let mut drawn = ctx.run_ui(egui::RawInput::default(), |ui| {
            for value in ["−∞ dB", "−10.5 dB", "+12.0 dB"] {
                let galley = ui.painter().layout_job(reading(value, Color32::BLACK));
                assert_eq!(galley.rows.len(), 1, "{value}");
                assert!(galley.size().x <= READING.x, "{value}: {}", galley.size().x);
            }
        });
        drawn.textures_delta.clear();
    }
}
