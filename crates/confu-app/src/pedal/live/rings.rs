//! The Delay's print: a ring a repeat round the sun. How far apart they are
//! is Time, how soon they sink into the dark is Feedback, how bright their
//! lines are is Tone. A note sends a wave out that passes each ring as its
//! repeat sounds.

use core::f32::consts::TAU;

use egui::{Color32, Pos2, Vec2, pos2, vec2};

use super::sheet::Sheet;
use super::{hex, ramp, strong};
use crate::pedal::{Form, WIDTH};

/// From loud to silent, in the house's inks.
const FLAME: [Color32; 13] = [
    hex(0xfecd36),
    hex(0xfcb52a),
    hex(0xf9a11d),
    hex(0xf37a26),
    hex(0xec512a),
    hex(0xdb412b),
    hex(0xb72e3a),
    hex(0x9d2548),
    hex(0x5c277b),
    hex(0x43236b),
    hex(0x242157),
    hex(0x171a45),
    hex(0x0e122f),
];
/// The ground: silence.
pub const GROUND: Color32 = FLAME[12];
const SHADOW: Color32 = hex(0x130a13);
const LINE: Color32 = hex(0xfdf3df);
const STAR: Color32 = hex(0xfcebc9);
const WAVE: Color32 = hex(0xfdeece);
/// Points round a ring.
const ROUND: usize = 96;
/// How deep the shadow of a ring is on the next, and how far it falls:
/// round it, and down.
const DARK: f32 = 0.42;
const FALL: [f32; 2] = [1.5, 3.4];
/// The quietest repeat that shows, of the 48 dB from loud to silent.
const LEAST: f32 = 0.05;
const RANGE: f32 = 48.0;
/// Sixteenths a repeat takes, by Time's step.
const TIMES: [f32; 6] = [1.0, 2.0, 3.0, 4.0, 6.0, 8.0];

/// The planets: each on a ring, at an angle, so large. The picture has them
/// in this order, turned by so much and its tile this much wider.
type Planet = (usize, f32, f32);
const PADS: [Planet; 3] = [(0, 47.0, 9.0), (1, -63.0, 25.0), (2, 17.0, 16.0)];
const SIDE: [Planet; 2] = [(0, 140.0, 8.0), (1, -133.0, 17.0)];
const TURNED: [f32; 3] = [-45.2, -134.4, -68.0];
const TILE: f32 = 1.3;
/// The least between a planet and the pedal's side.
const ASIDE: f32 = 7.0;

/// The rings of one pedal, as its knobs have them.
pub struct Rings {
    height: f32,
    /// The sun's middle and size, and how the rings lean as they grow.
    sun: Pos2,
    size: f32,
    lean: Vec2,
    step: f32,
    /// What a repeat loses, of the range.
    drop: f32,
    tone: f32,
    mix: f32,
    sixteenths: f32,
}

impl Rings {
    /// With `time`'s step, the `feedback`, and how far `tone` and `mix` are
    /// turned up.
    pub fn new(form: Form, height: f32, [time, feedback, tone, mix]: [f32; 4]) -> Self {
        let sixteenths = TIMES[(time.round().max(0.0) as usize).min(TIMES.len() - 1)];
        let (y, size, unit, lean) = match form {
            Form::Tall => (269.0, 52.0, 15.0, -0.42),
            Form::Short => (86.8, 47.0, 12.0, 0.42),
        };
        let drop = if feedback > 0.0 {
            -20.0 * feedback.log10() / RANGE
        } else {
            9.0
        };
        Self {
            height,
            sun: pos2(141.3, y),
            size,
            lean: vec2(0.3, lean),
            step: sixteenths * unit,
            drop,
            tone,
            mix,
            sixteenths,
        }
    }

    /// The middle of the ring with the radius `r`.
    fn middle(&self, r: f32) -> Pos2 {
        self.sun + self.lean * (r - self.size)
    }

    /// How loud each repeat is, and its ring's outer radius.
    fn repeats(&self) -> impl Iterator<Item = (f32, f32)> + '_ {
        (0..70u8)
            .map(|n| {
                let n = f32::from(n);
                let r = self.size + (n + 0.45) * self.step;
                (1.0 - n * self.drop, r)
            })
            .take_while(|&(loud, r)| loud > LEAST && r <= self.height * 1.9)
            .map(|(loud, r)| (loud, r + self.step * 0.98))
    }

    /// How dark it is at `at`: 0 on a loud repeat, 1 past the last.
    fn dark(&self, at: Pos2) -> f32 {
        let (mut near, mut far) = (0.0, 1600.0);
        for _ in 0..18 {
            let r = f32::midpoint(near, far);
            if self.middle(r).distance(at) < r {
                far = r;
            } else {
                near = r;
            }
        }
        (self.repeats().find(|q| far < q.1)).map_or(1.0, |(loud, _)| 1.0 - loud)
    }

    /// Draws the rings and the stars in the dark round them.
    pub fn draw(&self, sheet: &mut Sheet) {
        let repeats: Vec<(f32, f32)> = self.repeats().collect();
        let fills: Vec<Color32> = (repeats.iter().enumerate())
            .map(|(n, (loud, _))| {
                let every = if n % 2 == 0 { 0.0 } else { 0.045 };
                let ink = ramp(&FLAME, (1.0 - loud) * 0.93 + every);
                GROUND.lerp_to_gamma(ink, strong(self.mix))
            })
            .collect();
        let fade = sheet.fade;
        let wide = 0.7 + 1.5 * self.tone;
        // Two rows a ring's edge, side by side: its line's, and its
        // shadow's on the next. Each row is a ring's radius and how far
        // from it the row lies, on every side and downwards.
        let mut rows = Vec::with_capacity(1 + 6 * repeats.len());
        let mut inks = Vec::with_capacity(rows.capacity());
        if let Some(first) = fills.first() {
            rows.push((self.size * 0.7, 0.0, 0.0));
            inks.push(*first);
        }
        for (n, &(loud, r)) in repeats.iter().enumerate() {
            let (own, next) = (fills[n], *fills.get(n + 1).unwrap_or(&GROUND));
            let line = own.lerp_to_gamma(LINE, 0.12 + 0.78 * self.tone * loud);
            let shade = next.lerp_to_gamma(SHADOW, DARK);
            let inner = -0.9 - wide / 2.0;
            rows.extend([
                (r, inner - fade, 0.0),
                (r, inner + fade, 0.0),
                (r, -fade, 0.0),
                (r, fade, 0.0),
                (r, FALL[0] - fade, FALL[1]),
                (r, FALL[0] + fade, FALL[1]),
            ]);
            inks.extend([own, line, line, shade, shade, next]);
        }
        let ways: Vec<Vec2> = way_round().collect();
        sheet.cloth(&inks, (ROUND, true), |row, n| {
            let (r, out, down) = rows[row];
            let away = if down > 0.0 {
                (out + down * ways[n].y).max(fade + (out - FALL[0]).max(0.0))
            } else {
                out
            };
            self.middle(r) + ways[n] * (r + away)
        });
        self.stars(sheet);
    }

    fn stars(&self, sheet: &mut Sheet) {
        let mut last: i64 = 11;
        let mut next = || {
            last = last * 16_807 % 2_147_483_647;
            last as f32 / 2_147_483_647.0
        };
        for n in 0..110 {
            let at = pos2(next() * WIDTH, next() * self.height);
            let r = if n % 9 == 0 { 1.9 } else { 0.5 + next() * 0.6 };
            if self.dark(at) <= 0.5 {
                continue;
            }
            let (points, r, dent) = if r > 1.2 {
                (8, r * 2.1, 0.31)
            } else {
                (6, r, 1.0)
            };
            let edge: Vec<Pos2> = (0..points)
                .map(|n| {
                    let r = if n % 2 == 1 { r * dent } else { r };
                    at + Vec2::angled(n as f32 / points as f32 * TAU) * r
                })
                .collect();
            sheet.fill(at, &edge, STAR);
        }
    }

    /// The planets that show: each one's tile in the picture, its middle and
    /// half its width, and how far it is turned.
    pub fn planets(&self, form: Form) -> Vec<(usize, Pos2, f32, f32)> {
        let places: &[Planet] = match form {
            Form::Tall => &PADS,
            Form::Short => &SIDE,
        };
        let repeats: Vec<(f32, f32)> = self.repeats().collect();
        (places.iter().enumerate())
            .filter_map(|(tile, &(ring, angle, size))| {
                let &(loud, _) = repeats.get(ring)?;
                let r = self.size + (ring as f32 + 0.95) * self.step;
                let half = size * (0.4 + 0.6 * loud);
                let way = Vec2::angled((angle - 90.0).to_radians());
                let mut at = self.middle(r) + way * r;
                at.x = at.x.clamp(half + ASIDE, WIDTH - half - ASIDE);
                let seen = at.y >= -half && at.y <= self.height + half;
                let turned = (at - self.sun).angle() - TURNED[tile].to_radians();
                seen.then_some((tile, at, half * TILE, turned))
            })
            .collect()
    }

    /// Draws the waves of the notes `heard`, seconds ago and how loud, at
    /// `tempo`.
    pub fn waves(&self, sheet: &mut Sheet, heard: &[(f64, f32)], tempo: f64) {
        let sixteenth = 15.0 / tempo.max(1.0);
        let repeat = (f64::from(self.sixteenths) * sixteenth)
            .min(f64::from(confu_modules::delay::MAX_SECONDS));
        for &(ago, loud) in heard {
            let n = (ago / repeat) as f32 - 1.0;
            let r = self.size + (n + 0.45) * self.step;
            let left = 1.0 - n.max(0.0) * self.drop + 20.0 * loud.log10() / RANGE;
            if r < self.size * 0.8 || left <= 0.03 || r > self.height * 1.9 {
                continue;
            }
            let middle = self.middle(r);
            let ring: Vec<Pos2> = way_round().map(|way| middle + way * r).collect();
            let ink = WAVE.gamma_multiply(0.05 + 0.27 * left.min(1.0) * self.mix);
            sheet.line(&ring, 0.8 + 1.4 * left.min(1.0), ink);
        }
    }
}

/// The ways round a ring.
fn way_round() -> impl Iterator<Item = Vec2> {
    (0..ROUND).map(|n| Vec2::angled(n as f32 / ROUND as f32 * TAU))
}

#[cfg(test)]
mod tests {
    use super::*;

    /// The design's own drawing at the settings a new pedal has.
    fn new() -> Rings {
        Rings::new(Form::Tall, 563.2, [2.0, 0.45, 0.6, 1.0])
    }

    #[test]
    fn a_new_pedals_rings_are_the_designs() {
        let rings = new();
        // Its first ring's circle, from the package's part.
        let (loud, r) = rings.repeats().next().expect("a ring");
        assert_eq!(loud, 1.0);
        assert!((r - 116.35).abs() < 0.01, "{r}");
        let middle = rings.middle(r);
        assert!(
            (middle - pos2(160.61, 241.97)).length() < 0.02,
            "{middle:?}"
        );
        // And its first planet, where the package has it.
        let (_, at, half, turned) = rings.planets(Form::Tall)[0];
        assert!((at - pos2(223.42, 186.43)).length() < 0.02, "{at:?}");
        assert!((half - 11.7).abs() < 0.01 && turned.abs() < 0.01);
    }

    #[test]
    fn a_wave_is_on_a_ring_when_its_repeat_sounds() {
        // At 120 beats a minute a dotted eighth is 375 ms; the wave of a
        // note 750 ms ago is on the second repeat, at 1.45 steps.
        let mut sheet = Sheet::new(563.2, 0.01);
        new().waves(&mut sheet, &[(0.75, 1.0)], 120.0);
        let mesh = sheet.finish(Pos2::ZERO, 1.0);
        let r = 52.0 + 1.45 * 45.0;
        let middle = new().middle(r);
        let lines = mesh.vertices.iter().filter(|v| v.color.a() > 40);
        let far = lines.map(|v| (v.pos.distance(middle) - r).abs());
        assert!(far.fold(0.0, f32::max) < 1.2);
    }

    #[test]
    fn a_quiet_repeat_ends_the_rings_and_no_feedback_leaves_one() {
        let count = |feedback| {
            Rings::new(Form::Tall, 563.2, [0.0, feedback, 0.5, 1.0])
                .repeats()
                .count()
        };
        assert_eq!(count(0.0), 1);
        assert!(count(0.3) < count(0.6));
    }
}
