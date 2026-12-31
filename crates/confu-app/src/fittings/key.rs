//! The keys and faders of the faces, by the make of their caps.

use egui::{Color32, Rect, Stroke, pos2, vec2};

use super::knob::Make;
use super::{CONSOLE, GLASS, INK, IVORY, LINEN, OFF, Pen, black, hex, white};

const CLEAR: Color32 = Color32::TRANSPARENT;
/// The glass round a row of keys.
pub const ROUND: f32 = 1.6;
/// A fader longer than this has the large cap.
const LONG: f32 = 150.0;

/// The glass a group of keys sits in.
pub fn bed(pen: Pen<'_>, keys: Rect) {
    pen.fill(keys.expand(ROUND * pen.u), [4.0, 8.0], GLASS);
}

/// One key of `make` over `rect` with `text` on it, in `fill` and `ink`
/// while it is on; `size` is the largest type.
pub fn key(
    pen: Pen<'_>,
    (rect, make): (Rect, Make),
    (text, size): (&str, f32),
    on: Option<(Color32, Color32)>,
) {
    let u = pen.u;
    let tall = rect.height() / u;
    let size = size.min(tall * 0.72);
    let low = tall < 20.0;
    let say = |ink, by: f32| {
        let at = rect.translate(vec2(0.0, by * u));
        pen.centred(at, (text, size), ink);
    };
    let part =
        |[x, y, w, h]: [f32; 4]| Rect::from_min_size(rect.min + vec2(x, y) * u, vec2(w, h) * u);
    let wide = rect.width() / u;
    match make {
        Make::Plain(_) | Make::Pedal => {
            let corners = [2.5, (tall * 0.4).min(7.0)];
            let (fill, ink) = on.unwrap_or((OFF, CONSOLE));
            pen.fill(rect, corners, fill);
            if on.is_some() {
                pen.edge(rect, corners, (0.9, white(0.3)));
            }
            say(ink, 0.0);
        }
        Make::Silver => {
            let corners = [2.0, 2.4];
            let down = if on.is_some() { 1.6 } else { 0.0 };
            let face = part([0.6, down, wide - 1.2, tall - 3.0]);
            pen.fill(rect, corners, hex(0x0c_0b0c));
            pen.fill(face, corners, on.map_or(hex(0xc9_cbcc), |on| on.0));
            let foot = if on.is_some() { 0.2 } else { 0.12 };
            pen.sheen(face, corners, [white(0.35), CLEAR, black(foot)]);
            pen.edge(face, corners, (0.8, white(0.55)));
            say(INK, if on.is_some() { 0.1 } else { -1.5 });
        }
        Make::Step => {
            let corners = [2.0, 2.4];
            let lift = if low { 1.6 } else { 3.4 };
            let down = if on.is_some() { lift * 0.4 } else { 0.0 };
            let face = part([0.0, down, wide, tall - lift]);
            let under = on.map_or(hex(0x0c_0b0c), |on| {
                on.0.lerp_to_gamma(Color32::BLACK, 0.42)
            });
            pen.fill(rect, corners, under);
            pen.fill(face, corners, on.map_or(hex(0x3a_393d), |on| on.0));
            pen.sheen(face, corners, [white(0.22), CLEAR, black(0.2)]);
            pen.edge(face, corners, (0.8, white(0.28)));
            match on {
                Some(_) => say(INK, -0.6),
                None => say(LINEN, -lift / 2.0),
            }
        }
        Make::Fluted => {
            let corners = [2.5, 4.0];
            pen.fill(rect, corners, on.map_or(hex(0x2d_2c2e), |on| on.0));
            let light = match on {
                Some(_) => [black(0.3), CLEAR, white(0.25)],
                None => [white(0.16), CLEAR, black(0.35)],
            };
            pen.sheen(rect, corners, light);
            let ridged = !low && wide >= 45.0;
            if ridged {
                let (tops, ink) = match on {
                    Some(_) => ([tall - 5.0, tall - 7.6], black(0.28)),
                    None => ([4.4, 7.0], black(0.6)),
                };
                for y in tops {
                    let [a, b] = [0.3, 0.7].map(|x| rect.min + vec2(x * wide, y) * u);
                    (pen.painter).line_segment([a, b], Stroke::new(1.1 * u, ink));
                }
            }
            let by = f32::from(u8::from(ridged)) * 2.0;
            match on {
                Some(_) => say(INK, -by),
                None => say(CONSOLE, by),
            }
        }
        // Ivory for the key that is down, ebony for the others.
        Make::Brass => match on {
            Some(_) => {
                let face = part([0.0, 0.0, wide, tall - 3.2]);
                pen.fill(rect, [1.5, 4.5], hex(0xa5_8a5c));
                pen.fill(face, [1.5, 4.0], IVORY);
                pen.sheen(face, [1.5, 4.0], [white(0.5), CLEAR, black(0.1)]);
                say(INK, -1.4);
            }
            None => {
                pen.fill(rect, [1.5, 4.5], Color32::BLACK);
                let face = part([2.4, 0.6, wide - 4.8, tall - 6.0]);
                pen.fill(face, [1.5, 3.4], hex(0x26_2329));
                let shine = part([4.4, 1.6, wide - 8.8, tall * 0.3]);
                pen.fill(shine, [1.4, 2.6], white(0.13));
                say(IVORY, -2.0);
            }
        },
    }
}

/// A fader's cap, in units: its width and height.
pub fn slider(rect: Rect, u: f32) -> [f32; 2] {
    if rect.height() > LONG * u {
        [40.0, 24.0]
    } else {
        [28.0, 15.0]
    }
}

/// How far a fader's cap goes over `rect`, in points.
pub fn run(rect: Rect, u: f32) -> f32 {
    rect.height() - (slider(rect, u)[1] + 2.0) * u
}

/// A fader over `rect` with its cap at `travel`, its line in `ink`, and its
/// lights beside it.
pub fn fader(pen: Pen<'_>, (rect, travel): (Rect, f32), ink: Color32, light: Color32) {
    let u = pen.u;
    let [wide, tall] = slider(rect, u);
    let big = wide > 30.0;
    let x = rect.center().x;
    let top = rect.top() + (tall / 2.0 + 1.0) * u;
    let run = run(rect, u);
    let reach = if big { 20.0 } else { 13.0 } * u;
    let rung = Stroke::new(0.8 * u, LINEN.gamma_multiply(0.42));
    for n in 0..5 {
        let y = top + run * n as f32 / 4.0;
        (pen.painter).line_segment([pos2(x - reach, y), pos2(x + reach, y)], rung);
    }
    let slot = Rect::from_center_size(rect.center(), vec2(5.2 * u, rect.height() - 2.0 * u));
    pen.fill(slot, [2.6, 2.6], hex(0x0b_0a0b));

    let count = if rect.height() > 80.0 * u { 11 } else { 7 };
    let [r, hole, dot, aside] = if big {
        [2.2, 3.1, 1.5, 30.0]
    } else {
        [1.7, 2.4, 1.1, 19.5]
    };
    for n in 0..count {
        let share = n as f32 / (count - 1) as f32;
        let at = pos2(x - aside * u, top + run * (1.0 - share));
        if travel < share - 0.04 {
            pen.disc(at, dot, hex(0x77_736f));
        } else {
            pen.light(at, [r, hole], (light, 1.0));
        }
    }

    let middle = pos2(x, top + (1.0 - travel) * run);
    let cap = Rect::from_center_size(middle, vec2(wide, tall) * u);
    let corners = [2.5, 7.0];
    pen.fill(cap.translate(vec2(0.6, 2.2) * u), corners, black(0.47));
    pen.fill(cap, corners, hex(0x17_151a));
    pen.sheen(cap, corners, [white(0.22), CLEAR, black(0.2)]);
    pen.edge(cap, corners, (1.0, white(0.35)));
    let across = |y: f32, inset: f32, tall: f32, ink| {
        let size = vec2(wide - 2.0 * inset, tall) * u;
        let line = Rect::from_center_size(middle + vec2(0.0, y * u), size);
        pen.painter.rect_filled(line, 0.0, ink);
    };
    across(-0.33 * tall, 3.0, 0.9, white(0.2));
    across(0.33 * tall, 3.0, 0.9, white(0.2));
    let line = if big { [6.0, 2.8] } else { [4.4, 2.2] };
    across(0.0, 0.0, line[0], hex(0x0f_0e10));
    across(0.0, 1.0, line[1], ink);
}

/// Where the plate of a fader's name begins, in units under its foot.
pub fn under(rect: Rect, u: f32, scale: f32) -> f32 {
    let base = if rect.height() > LONG * u {
        17.0
    } else if scale < 1.0 {
        13.6
    } else {
        14.6
    };
    base - super::BASE * scale
}
