//! The two signs on the device's right edge, drawn in lit LEDs on a black
//! body: beside the performance strip a loop, or an arrow on as the song
//! plays on, and beside the track pads a play sign.

use std::f32::consts::FRAC_PI_2;

use confu_widgets::strings::Text;
use confu_widgets::style::colour;
use confu_widgets::tokens::{Rgba, Tokens};
use egui::{Color32, CornerRadius, Painter, Pos2, Rect, Sense, Stroke, Ui, Vec2, WidgetInfo, vec2};

use super::{CAST, CORNERS, LINED, OUT, SHADE, past, ring, slide, thumb};
use crate::action::Action;
use crate::asks::{pressed, tip};
use crate::chassis::Chassis;

/// The sign beside the track pads: whether a track key selects its track
/// or plays it too, lit as it plays.
pub fn track_pads(
    ui: &Ui,
    chassis: &Chassis,
    play: bool,
    tokens: &Tokens,
    actions: &mut Vec<Action>,
) {
    let name = Text::PlayTrackPads;
    let r = sign(ui, ("track pads", chassis.strip), (chassis, tokens));
    r.widget_info(|| WidgetInfo::selected(egui::Role::Button, true, play, name.name()));
    let rect = plate_of(chassis, chassis.strip).translate(vec2(slide(ui, &r), 0.0));
    let c = &tokens.colours;
    let painter = &past(ui, chassis.device.right());
    let leds = Leds::new(c.sign_go, if play { 1.0 } else { 0.0 }, tokens);
    let body = |(less, x, nose): (f32, f32, f32), fill: Color32, line: f32, to: Vec2| {
        let points = wedge(rect.height(), less, x, nose)
            .into_iter()
            .map(|p| rect.left_center() + p.to_vec2() + to);
        egui::epaint::PathShape::convex_polygon(points.collect(), fill, Stroke::new(line, fill))
    };
    let whole = (0.0, -12.0, 5.0);
    for more in [0.0, 2.0] {
        painter.add(body(whole, SHADE, more, CAST));
    }
    let dots = wedges(rect.height());
    leds.glow(painter, rect.left_center(), &dots);
    painter.add(body(whole, RIM, 1.6, Vec2::ZERO));
    painter.add(body(whole, colour(c.ink_950), 0.0, Vec2::ZERO));
    painter.add(body((LINED, JOIN, 2.4), leds.bed(), 0.0, Vec2::ZERO));
    leds.light(painter, rect.left_center(), &dots);
    ring(ui, &r, (rect, CornerRadius::same(4)), tokens);
    if pressed(ui, &r) {
        actions.push(Action::TrackPadMode);
    }
}

/// The sign beside the performance strip: whether the pattern loops or the
/// song plays on, the one bent into the other. True once pressed.
pub fn looping(ui: &Ui, chassis: &Chassis, on: bool, tokens: &Tokens) -> bool {
    let c = &tokens.colours;
    let name = Text::LoopPattern;
    let r = sign(ui, ("loop", chassis.under), (chassis, tokens));
    r.widget_info(|| WidgetInfo::selected(egui::Role::Button, true, on, name.name()));
    let rect = plate_of(chassis, chassis.under).translate(vec2(slide(ui, &r), 0.0));
    let time = if ui.style().animation_time > 0.0 {
        0.22
    } else {
        0.0
    };
    let bent = ui.ctx().animate_bool_with_time(r.id, on, time);
    // No part of it shows over the device.
    let painter = &past(ui, chassis.device.right());
    // The one fades as the other comes on.
    let signs = [
        (falls(rect.height()), c.sign_go, 1.0 - bent),
        (turns(rect.height()), c.sign_loop, bent),
    ];
    for (arrow, ink, by) in signs {
        if by > 0.0 {
            let leds = Leds::new(ink, by, tokens);
            arrow.paint(painter, rect.min, colour(c.ink_950), leds);
        }
    }
    ring(ui, &r, (rect, CORNERS), tokens);
    pressed(ui, &tip(r, name))
}

/// Takes a finger beside `band`, as wide as a side tab's.
fn sign(
    ui: &Ui,
    (id, band): (&str, Rect),
    (chassis, tokens): (&Chassis, &Tokens),
) -> egui::Response {
    let x = chassis.device.right();
    let at = Rect::from_x_y_ranges(x..=x + thumb(chassis, tokens), band.y_range());
    ui.interact(at, egui::Id::unique(("side sign", id)), Sense::click())
}

/// A sign's place beside `band`, as tall.
fn plate_of(chassis: &Chassis, band: Rect) -> Rect {
    let x = chassis.device.right();
    Rect::from_x_y_ranges(x..=x + OUT, band.y_range())
}

/// From one of a sign's LEDs to the next, and how much room one takes
/// inside the black outline.
const DOT: f32 = 2.5;
const ROOM: f32 = 0.9;
/// The light hairline round a piece, so its outline shows on a dark bench.
const RIM: Color32 = Color32::from_rgba_premultiplied(0x46, 0x46, 0x46, 0x46);

/// The LEDs of a sign: their light, how far it is on, and what they and
/// the bed between them are without it.
#[derive(Clone, Copy)]
struct Leds {
    ink: Color32,
    by: f32,
    off: Color32,
    bed: Color32,
}

impl Leds {
    fn new(ink: Rgba, by: f32, tokens: &Tokens) -> Self {
        let c = &tokens.colours;
        Self {
            ink: colour(ink),
            by,
            off: colour(c.sign_off),
            bed: colour(c.sign_bed),
        }
    }

    /// The bed they stand in, in half their light.
    fn bed(self) -> Color32 {
        let [r, g, b] = [self.ink.r(), self.ink.g(), self.ink.b()].map(|v| v / 2);
        let lit = Color32::from_rgb(r, g, b);
        self.bed.lerp_to_gamma(lit, self.by)
    }

    /// The soft light they throw round the sign.
    fn glow(self, painter: &Painter, at: Pos2, dots: &[Vec2]) {
        if self.by > 0.0 {
            for dot in dots {
                for (radius, strong) in [(8.0, 0.014), (5.5, 0.016)] {
                    let ink = self.ink.gamma_multiply(strong * self.by);
                    painter.circle_filled(at + *dot, radius, ink);
                }
            }
        }
    }

    /// The LEDs themselves, each with a white heart when lit.
    fn light(self, painter: &Painter, at: Pos2, dots: &[Vec2]) {
        let ink = self.off.lerp_to_gamma(self.ink, self.by);
        for dot in dots {
            painter.circle_filled(at + *dot, 0.9 + 0.1 * self.by, ink);
            if self.by > 0.0 {
                let heart = Color32::WHITE.gamma_multiply(0.55 * self.by);
                painter.circle_filled(at + *dot, 0.5, heart);
            }
        }
    }
}

/// A sign cut out as an arrow: a band some lines of LEDs wide, straight or
/// closed on itself, and the head upon it, all in one outline.
struct Arrow {
    way: Vec<Pos2>,
    closed: bool,
    lines: usize,
    /// The middle of the head's base; it points down.
    base: Pos2,
    /// Half the head's width, and its length.
    size: Vec2,
    dots: Vec<Vec2>,
}

/// How wide a band of so many `lines` is, outline and all.
fn band(lines: usize) -> f32 {
    (lines - 1) as f32 * DOT + 2.0 * (ROOM + LINED)
}

/// Where the lines of a band lie about its middle.
fn across(lines: usize) -> impl Iterator<Item = f32> {
    (0..lines).map(move |i| (i as f32 - (lines - 1) as f32 / 2.0) * DOT)
}

/// The loop: two straight sides and two half circles, closed, the head
/// down its right side.
fn turns(high: f32) -> Arrow {
    let (lines, size) = (3, vec2(12.6, 16.5));
    let outer = 13.2;
    let r = outer - band(lines) / 2.0;
    let middle = egui::pos2(outer, high / 2.0);
    // The sides' LEDs lie on one grid with the head's.
    let rows = ((high - 2.0 * outer) / DOT).floor();
    let half = (high / 2.0) - outer;
    let step = 2.0 * half / rows;
    let mut way = Vec::new();
    let mut dots = Vec::new();
    for (from, y) in [(0.0, half), (2.0 * FRAC_PI_2, -half)] {
        way.extend((0..=40).map(|i| {
            middle + vec2(0.0, y) + Vec2::angled(from + 2.0 * FRAC_PI_2 * i as f32 / 40.0) * r
        }));
        for by in across(lines) {
            let r = r + by;
            let n = (2.0 * FRAC_PI_2 * r / DOT).round();
            dots.extend((1..n as usize).map(|i| {
                let turn = Vec2::angled(from + 2.0 * FRAC_PI_2 * i as f32 / n);
                (middle + vec2(0.0, y) + turn * r).to_vec2()
            }));
        }
    }
    for side in [-r, r] {
        for by in across(lines) {
            let x = middle.x + side + by;
            dots.extend((0..=rows as usize).map(|i| vec2(x, middle.y - half + i as f32 * step)));
        }
    }
    let base = egui::pos2(middle.x + r, middle.y - half + (rows * 0.34).round() * step);
    Arrow {
        way,
        closed: true,
        lines,
        base,
        size,
        dots,
    }
    .headed(step)
}

/// The song goes on: straight down.
fn falls(high: f32) -> Arrow {
    let (lines, size) = (5, vec2(15.0, 16.0));
    let base = egui::pos2(OUT / 2.0, high - size.y);
    let way = vec![egui::pos2(OUT / 2.0, 0.0), base + vec2(0.0, 1.0)];
    let mut dots = Vec::new();
    let long = base.y - LINED - ROOM;
    let rows = (long / DOT).round();
    let step = long / rows;
    for by in across(lines) {
        dots.extend((0..=rows as usize).map(|i| vec2(base.x + by, base.y - i as f32 * step)));
    }
    Arrow {
        way,
        closed: false,
        lines,
        base,
        size,
        dots,
    }
    .headed(step)
}

impl Arrow {
    fn head(&self) -> [Pos2; 3] {
        let (b, s) = (self.base, self.size);
        [b - vec2(s.x, 0.0), b + vec2(s.x, 0.0), b + vec2(0.0, s.y)]
    }

    /// Clears the band's LEDs from under the head and sets the head's own,
    /// in rows `step` apart that carry on the band's.
    fn headed(mut self, step: f32) -> Self {
        let (base, size) = (self.base, self.size);
        // How far inside the nearer slanted edge a place is.
        let long = size.length();
        let deep = |p: Vec2| {
            let at = p - base.to_vec2();
            ((size.y - at.y) * size.x - at.x.abs() * size.y) / long
        };
        let near = |p: Vec2| (p.x - base.x).abs() < size.x + 1.0;
        self.dots
            .retain(|p| !near(*p) || p.y < base.y + 0.1 || deep(*p) < -ROOM * 0.8);
        let shaft = (self.lines - 1) as f32 * DOT / 2.0 + 0.1;
        for row in 1..=(size.y / step) as usize {
            for col in -8..=8 {
                let p = vec2(base.x + col as f32 * DOT, base.y + row as f32 * step);
                let under = p.y - base.y >= LINED + ROOM * 0.6 || (p.x - base.x).abs() < shaft;
                if under && deep(p) >= LINED + ROOM * 0.6 {
                    self.dots.push(p);
                }
            }
        }
        self
    }

    /// Draws it with its top left at `at`, its `leds` outlined in
    /// `black`.
    fn paint(&self, painter: &Painter, at: Pos2, black: Color32, leds: Leds) {
        let by = leds.by;
        let wide = band(self.lines);
        let strip = |move_by: Vec2, wide: f32, fill: Color32, short: f32| {
            let mut way: Vec<_> = self.way.iter().map(|p| *p + move_by).collect();
            let line = Stroke::new(wide, fill);
            painter.add(if self.closed {
                egui::epaint::PathShape::closed_line(way, line)
            } else {
                way[0].y += short;
                egui::epaint::PathShape::line(way, line)
            });
        };
        let head = |move_by: Vec2, more: f32, fill: Color32| {
            let corners = self.head().map(|p| p + move_by);
            let line = Stroke::new(more, fill);
            let cut = blunt(corners, [1.8; 3]);
            painter.add(egui::epaint::PathShape::convex_polygon(cut, fill, line));
        };
        let to = at.to_vec2();
        // Its black body runs on into the console, the loop's middle with it.
        let (low, high) = self
            .way
            .iter()
            .fold((f32::MAX, 0.0_f32), |(l, h), p| (l.min(p.x), h.max(p.y)));
        let body = |move_by: Vec2, more: f32, fill: Color32| {
            let (x, tall) = if self.closed {
                ((low + self.base.x) / 2.0, high + wide / 2.0)
            } else {
                (self.base.x, self.base.y + self.size.y)
            };
            let mut blocks = vec![Rect::from_min_max(
                egui::pos2(-12.0, -more),
                egui::pos2(x, tall + more),
            )];
            if self.closed {
                blocks.push(Rect::from_x_y_ranges(
                    x - 1.0..=self.base.x,
                    wide - 1.0..=tall - wide + 1.0,
                ));
            }
            for block in blocks {
                let block = block.translate(move_by);
                let corners = vec![
                    block.left_top(),
                    block.right_top(),
                    block.right_bottom(),
                    block.left_bottom(),
                ];
                painter.add(egui::epaint::PathShape::convex_polygon(
                    corners,
                    fill,
                    Stroke::NONE,
                ));
            }
        };
        for more in [0.0, 1.0] {
            body(to + CAST, more, SHADE.gamma_multiply(by));
        }
        for more in [0.0, 2.0] {
            strip(to + CAST, wide + more, SHADE.gamma_multiply(by), 0.0);
            head(to + CAST, more, SHADE.gamma_multiply(by));
        }
        leds.glow(painter, at, &self.dots);
        let (rim, black, bed) = (
            RIM.gamma_multiply(by),
            black.gamma_multiply(by),
            Leds { by: 1.0, ..leds }.bed().gamma_multiply(by),
        );
        strip(to, wide + 1.6, rim, -0.8);
        head(to, 1.6, rim);
        body(to, 0.8, rim);
        body(to, 0.0, black);
        strip(to, wide, black, 0.0);
        strip(to, wide - 2.0 * LINED, bed, LINED);
        head(to, 0.0, black);
        if let Some(inside) = shrunk(self.head(), LINED) {
            let inside = blunt(inside.map(|p| p + to), [0.6; 3]);
            painter.add(egui::epaint::PathShape::convex_polygon(
                inside,
                bed,
                Stroke::NONE,
            ));
        }
        // The band runs on into the head.
        let neck = Rect::from_x_y_ranges(
            self.base.x - wide / 2.0 + LINED..=self.base.x + wide / 2.0 - LINED,
            self.base.y - 2.0..=self.base.y + LINED + 0.6,
        );
        painter.rect_filled(neck.translate(to), 0, bed);
        leds.light(painter, at, &self.dots);
    }
}

/// How far the play sign's nose comes out.
const NOSE: f32 = OUT + 2.0;

/// The play sign's outline about the middle of its base, `less` in all
/// round, from `x` out, its nose cut round.
fn wedge(high: f32, less: f32, x: f32, nose: f32) -> Vec<Pos2> {
    let half = high / 2.0;
    let tip = NOSE - less * vec2(NOSE, half).length() / half;
    let far = (tip - x) * half / NOSE;
    let corners = [
        egui::pos2(x, -far),
        egui::pos2(tip, 0.0),
        egui::pos2(x, far),
    ];
    blunt(corners, [0.0, nose, 0.0])
}

/// The black down the play sign's inner side, where it joins the console.
const JOIN: f32 = 3.0;

/// Its LEDs, in rows that step with its edges.
fn wedges(high: f32) -> Vec<Vec2> {
    let half = high / 2.0;
    let tip = NOSE - (LINED + ROOM * 0.8) * vec2(NOSE, half).length() / half;
    let across = DOT * NOSE / half;
    let first = JOIN + ROOM;
    let n = ((tip - 0.4 - first) / across).floor() as i32;
    // What is left over goes evenly to either side.
    let first = first + (tip - 0.4 - first - n as f32 * across) / 2.0;
    (0..=n)
        .flat_map(|i| (i - n..=n - i).map(move |j| vec2(first + i as f32 * across, j as f32 * DOT)))
        .collect()
}

/// The triangle `corners` with each side `less` in, if any of it is left.
fn shrunk(corners: [Pos2; 3], less: f32) -> Option<[Pos2; 3]> {
    let side = |i: usize| (corners[(i + 1) % 3] - corners[(i + 2) % 3]).length();
    let sides = [side(0), side(1), side(2)];
    let round = sides.iter().sum::<f32>();
    let middle = (0..3)
        .map(|i| corners[i].to_vec2() * sides[i])
        .fold(Vec2::ZERO, |a, b| a + b)
        / round;
    let (a, b) = (corners[1] - corners[0], corners[2] - corners[0]);
    let inner = (a.x * b.y - a.y * b.x).abs() / round;
    (less < inner).then(|| {
        corners.map(|p| (middle + (p.to_vec2() - middle) * (1.0 - less / inner)).to_pos2())
    })
}

/// A triangle's corners, each cut a little round.
fn blunt(corners: [Pos2; 3], cuts: [f32; 3]) -> Vec<Pos2> {
    let mut out = Vec::new();
    for i in 0..3 {
        let (from, at, to) = (corners[(i + 2) % 3], corners[i], corners[(i + 1) % 3]);
        let cut = cuts[i];
        let (a, b) = (
            at + (from - at).normalized() * cut,
            at + (to - at).normalized() * cut,
        );
        for k in 0..=4 {
            let t = k as f32 / 4.0;
            let (p, q) = (a + (at - a) * t, at + (b - at) * t);
            if cut > 0.0 || k == 0 {
                out.push(p + (q - p) * t);
            }
        }
    }
    out
}
