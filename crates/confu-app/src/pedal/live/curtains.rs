//! The Ensemble's print: northern lights over the line of the dry sound.
//! Every curtain is one delay line: how high it hangs is its delay, how it
//! sways the slow sweep (Rate, Depth), the ripple on its hem the fast one
//! (Shimmer).

use core::f32::consts::TAU;

use confu_modules::ensemble::MODES;
use egui::{Color32, Pos2, pos2};

use super::hex;
use super::sheet::Sheet;
use crate::pedal::{Form, WIDTH};

/// Each curtain's inks from its hem up.
const INKS: [[Color32; 5]; 3] = [
    [
        hex(0xc3d4c0),
        hex(0x3ebcae),
        hex(0x36a39d),
        hex(0x2d7182),
        hex(0x1d4b67),
    ],
    [
        hex(0xdfbfb8),
        hex(0xec4a8c),
        hex(0xd33f80),
        hex(0x954268),
        hex(0x342e59),
    ],
    [
        hex(0xede5a1),
        hex(0xb9db2c),
        hex(0x99c02c),
        hex(0x4c9341),
        hex(0x4f5751),
    ],
];
/// How much of each ink there is, and where on the way up it ends.
const SEEN: [f32; 5] = [0.95, 0.95, 0.92, 0.85, 0.6];
const CUTS: [f32; 6] = [0.0, 0.05, 0.26, 0.52, 0.78, 1.0];
/// The sky, the upper of it, and the stars.
pub const GROUND: Color32 = hex(0x14224b);
const HIGH: Color32 = hex(0x111b3a);
const STAR: Color32 = hex(0xf4e2c0);
/// Between two points across, and how many there are.
const ACROSS: f32 = 4.72;
const COUNT: usize = 61;
/// Where the sway stands when nothing moves.
pub const REST: f32 = 0.13;

/// The lights of one pedal, as its knobs have them.
pub struct Curtains {
    /// Where the line is, how far a millisecond hangs above it, how tall
    /// the light is, and how large the land.
    line: f32,
    ms: f32,
    tall: f32,
    land: f32,
    mode: usize,
    rate: f32,
    depth: f32,
    shimmer: f32,
    mix: f32,
}

impl Curtains {
    /// In `mode`, with the `rate` in hertz and how far the others are turned
    /// up.
    pub fn new(form: Form, [mode, rate, depth, shimmer, mix]: [f32; 5]) -> Self {
        let (line, ms, tall, land) = match form {
            Form::Tall => (322.0, 25.0, 300.0, 1.75),
            Form::Short => (176.0, 13.0, 190.0, 1.15),
        };
        Self {
            line,
            ms,
            tall,
            land,
            mode: (mode.round().max(0.0) as usize).min(MODES.len() - 1),
            rate,
            depth,
            shimmer,
            mix,
        }
    }

    /// How fast the sway goes on, a second.
    pub fn speed(&self) -> f32 {
        0.014 + 0.026 * self.rate.sqrt()
    }

    /// Draws the sky and its stars, which stand still.
    pub fn sky(&self, sheet: &mut Sheet) {
        let low = self.line * 0.55;
        sheet.cloth(&[HIGH; 2], (2, false), |row, n| {
            pos2(n as f32 * WIDTH, row as f32 * low)
        });
        for n in 0..22u8 {
            let n = f32::from(n);
            let wide = 1.0 + scatter(n + 60.0) * 1.1;
            let at = pos2(scatter(n) * WIDTH, scatter(n + 200.0) * self.line * 0.92);
            sheet.cloth(&[STAR.gamma_multiply(0.85); 2], (2, false), |row, n| {
                at + egui::vec2(n as f32, row as f32) * wide
            });
        }
    }

    /// Curtain `v` with the sway at `phase`: its hem's points, and how tall
    /// it is at each.
    fn hem(&self, v: usize, phase: f32) -> [(Pos2, f32); COUNT] {
        let mode = &MODES[self.mode];
        let sin = |turns: f32| (TAU * turns).sin();
        let (lines, v) = (f32::from(mode.lines as u8), v as f32);
        let waves = (0.6 + 0.22 * self.rate) * 0.6;
        core::array::from_fn(|n| {
            let x = n as f32 * ACROSS;
            let q = x / WIDTH;
            let slow = self.depth * mode.slow * 1.25 * sin(q * waves + v / lines - phase);
            let fast = self.shimmer * mode.fast * 4.0 * sin(q * 3.5 + v / lines);
            let hangs = (mode.centre + slow + fast) * self.ms * 0.62
                + (v - (lines - 1.0) / 2.0) * self.ms * 1.5;
            // It never comes down to the line.
            let over = f32::midpoint(hangs, (hangs * hangs + self.ms * self.ms * 2.0).sqrt());
            let fold = 0.5 + 0.5 * (TAU * (q * 1.25 - phase * 0.18) + v * 2.09).cos();
            let ray = 0.5 + 0.3 * sin(q * 1.9 + v * 0.37) + 0.12 * sin(q * 5.1 + v * 0.61);
            let tall = self.tall * (0.12 + 0.42 * ray + 0.5 * fold) * (0.52 + 0.24 * v);
            (pos2(x, self.line - over), tall)
        })
    }

    /// Draws the curtains with the sway at `phase`, their light at `lift`,
    /// and their glow on the lake.
    pub fn draw(&self, sheet: &mut Sheet, phase: f32, lift: f32) {
        let light = lift * (0.12 + 0.88 * self.mix);
        let fade = sheet.fade;
        for v in (0..MODES[self.mode].lines).rev() {
            let hem = self.hem(v, phase);
            // Two rows an ink, and one of nothing at both ends.
            let mut rows = [(0.0, -fade, Color32::TRANSPARENT); 12];
            for n in 0..5 {
                let ink = INKS[v][n].gamma_multiply(SEEN[n] * light);
                rows[2 * n + 1] = (CUTS[n], fade, ink);
                rows[2 * n + 2] = (CUTS[n + 1], -fade, ink);
            }
            rows[11] = (1.0, fade, Color32::TRANSPARENT);
            sheet.cloth(&rows.map(|r| r.2), (COUNT, false), |row, n| {
                let ((at, tall), (up, more, _)) = (hem[n], rows[row]);
                pos2(at.x, at.y - tall * up - more)
            });
            let ink = INKS[v][1].gamma_multiply(0.26 * light);
            let clear = Color32::TRANSPARENT;
            let rows = [(0.0, -fade), (0.0, fade), (0.13, -fade), (0.13, fade)];
            sheet.cloth(&[clear, ink, ink, clear], (COUNT, false), |row, n| {
                let ((at, tall), (down, more)) = (hem[n], rows[row]);
                let top = self.line + ((self.line - at.y) * 0.34 + 5.0) * self.land;
                pos2(at.x, top + tall * down + more)
            });
        }
    }
}

/// A number from 0 to 1 that looks like chance, the same for the same `n`.
fn scatter(n: f32) -> f32 {
    let v = (f64::from(n) * 127.1 + 11.7).sin() * 43_758.545_3;
    (v - v.floor()) as f32
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn the_curtains_hang_over_the_line_and_only_the_sway_moves_them() {
        for mode in [0.0, 1.0, 2.0] {
            let lights = Curtains::new(Form::Tall, [mode, 0.6, 1.0, 1.0, 1.0]);
            for v in 0..MODES[lights.mode].lines {
                let hem = lights.hem(v, REST);
                assert!(hem.iter().all(|(at, _)| at.y < lights.line));
                assert_ne!(hem, lights.hem(v, REST + 0.3));
            }
        }
        let still = Curtains::new(Form::Tall, [0.0, 0.6, 0.0, 0.0, 1.0]);
        let at = |phase| still.hem(0, phase).map(|(at, _)| at);
        assert_eq!(at(0.0), at(0.4), "without depth the hem hangs still");
    }
}
