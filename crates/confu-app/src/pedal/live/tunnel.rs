//! The Reverb's print: a tunnel, each bay of it one reflection. How deep a
//! bay is is Size, how far in the light reaches is Decay, how round the
//! walls are is Damping. A note sends a wave through it, and the whole
//! tunnel is a little darker the longer nothing sounds.

use core::f32::consts::FRAC_PI_2;

use egui::{Color32, Pos2, pos2};

use super::sheet::Sheet;
use super::{hex, ramp, strong};
use crate::pedal::Form;

/// From the lit concrete to the dark, in the house's inks.
const CONCRETE: [Color32; 13] = [
    hex(0xf3e9d3),
    hex(0xdbd5c5),
    hex(0xc4c2b7),
    hex(0xacada5),
    hex(0x8c8e8a),
    hex(0x717271),
    hex(0x5c5f61),
    hex(0x464b4f),
    hex(0x27272f),
    hex(0x1f1e25),
    hex(0x17151c),
    hex(0x131118),
    hex(0x0f0d13),
];
/// The ground: the dark.
pub const GROUND: Color32 = CONCRETE[12];
/// The light tubes, the near ones paler, and the light at the end.
const TUBE: Color32 = hex(0xd7f241);
const PALE: Color32 = hex(0xf7f2a9);
const END: Color32 = hex(0xe7f15f);
const WAVE: Color32 = hex(0xfdf3df);
const NIGHT: Color32 = hex(0x0b090f);
/// Parts of a round corner, and the points round a section.
const ARC: usize = 9;
const ROUND: usize = 2 * ARC + 4;
/// How much darker each plane is than the floor, by the corners' parts, the
/// ceiling and the walls.
const CEILING: f32 = 0.5;
const WALLS: [f32; 2] = [0.25, 0.18];
/// How dark it gets when nothing sounds, of 36 dB.
const DARK: f32 = 0.16;
const RANGE: f32 = 36.0;

/// The tunnel of one pedal, as its knobs have it.
pub struct Tunnel {
    form: Form,
    middle: Pos2,
    /// From the middle to the sides, the ceiling and the floor of the
    /// end, and how fast each goes out nearer by.
    half: [f32; 3],
    out: [f32; 3],
    height: f32,
    step: f32,
    size: f32,
    /// The bays the light reaches.
    reach: f32,
    damping: f32,
    /// Seconds to silence.
    decay: f32,
    mix: f32,
}

impl Tunnel {
    /// With how far `size`, `decay`, `damping` and `mix` are turned up, and
    /// the decay in `seconds`.
    pub fn new(
        form: Form,
        height: f32,
        [size, decay, damping, mix]: [f32; 4],
        seconds: f32,
    ) -> Self {
        let (y, half, unit, out) = match form {
            Form::Tall => (379.0, [58.0, 58.0, 58.0], 9.5, [0.52, 1.72, 0.72]),
            Form::Short => (86.8, [47.0, 47.0, 49.0], 8.0, [0.66, 0.5, 1.05]),
        };
        Self {
            form,
            middle: pos2(141.3, y),
            half,
            out,
            height,
            step: unit * (1.1 + 3.1 * size),
            size,
            reach: 2.2 + decay.max(0.0).powf(1.35) * 15.0,
            damping,
            decay: seconds,
            mix,
        }
    }

    /// How round the corners are `m` out from the end.
    fn round(&self, m: f32) -> f32 {
        3.0 + (1.0 - self.damping) * (self.half[0] * 0.8 + m * 0.5)
    }

    /// The section `m` out from the end, clockwise from the left, its
    /// corners rounded by `round`.
    fn section(&self, m: f32, round: f32) -> [Pos2; ROUND] {
        let [a, up, down] = [0, 1, 2].map(|n| self.half[n] + m * self.out[n]);
        let round = round.min(a * 0.98).min((up + down) * 0.6);
        let Pos2 { x, y } = self.middle;
        let top = y - up + round;
        let turn = |n: usize| (n as f32 / ARC as f32 * FRAC_PI_2).sin_cos();
        core::array::from_fn(|n| {
            if n <= ARC {
                let (sin, cos) = turn(n);
                pos2(x - a + round - round * cos, top - round * sin)
            } else if n <= 2 * ARC + 1 {
                let (sin, cos) = turn(n - ARC - 1);
                pos2(x + a - round + round * sin, top - round * cos)
            } else if n == 2 * ARC + 2 {
                pos2(x + a, y + down)
            } else {
                pos2(x - a, y + down)
            }
        })
    }

    /// Each bay's light and where it begins.
    fn bays(&self) -> impl Iterator<Item = (f32, f32)> + '_ {
        (0..39u8)
            .map(|n| {
                let n = f32::from(n);
                (1.0 - n / self.reach, (n + 0.45) * self.step)
            })
            .take_while(|&(light, m)| light > 0.04 && m <= self.height * 1.3)
    }

    /// Draws the walls, their ribs and tubes, and the light at the end.
    pub fn draw(&self, sheet: &mut Sheet) {
        let fade = sheet.fade;
        let rib = (self.step * 0.2).min(7.0);
        for (light, m) in self.bays() {
            // A bay ends where the next begins; its rib is the end of it.
            let edges = [
                m,
                m + self.step - rib - fade,
                m + self.step - rib + fade,
                m + self.step,
            ];
            let rows = edges.map(|m| self.section(m, self.round(m)));
            let far = (1.0 - light) * 0.86;
            for n in 0..ROUND {
                let shade = far + shade(n) * (1.05 - far);
                let ink = |more: f32| {
                    let ink = ramp(&CONCRETE, (shade + more).min(1.0));
                    GROUND.lerp_to_gamma(ink, strong(self.mix))
                };
                let (wall, rib) = (ink(0.0), ink(0.2));
                let next = (n + 1) % ROUND;
                sheet.cloth(&[wall, wall, rib, rib], (2, false), |row, side| {
                    rows[row][[n, next][side]]
                });
            }
        }
        for (light, m) in self.bays() {
            let line = self.section(m, self.round(m));
            let glow = TUBE.gamma_multiply(0.26 * light * strong(self.mix));
            sheet.line(&line, (3.6 + 3.0 * light) * 1.5, glow);
            let ink = TUBE.lerp_to_gamma(PALE, light);
            let seen = (0.25 + 0.75 * light) * strong(self.mix);
            sheet.line(&line, 1.0 + 1.5 * light, ink.gamma_multiply(seen));
        }
        let end = match self.form {
            Form::Tall => GROUND.lerp_to_gamma(END, strong(self.mix)),
            Form::Short => GROUND,
        };
        let m = 0.45 * self.step;
        sheet.fill(self.middle, &self.section(m - 1.4, self.round(m)), end);
    }

    /// Draws the waves of the notes `heard`, seconds ago and how loud.
    pub fn waves(&self, sheet: &mut Sheet, heard: &[(f64, f32)]) {
        // A bay is as far as sound goes in 8 ms to 58.
        let bay = 0.008 + 0.05 * self.size;
        for &(ago, loud) in heard {
            let m = ago as f32 / bay * self.step;
            let left = loud * 10f32.powf(-3.0 * ago as f32 / self.decay);
            if m < self.height && left > 0.05 {
                let line = self.section(m, self.round(m));
                sheet.line(&line, 3.0, WAVE.gamma_multiply(0.2 * left * self.mix));
            }
        }
    }

    /// How dark the notes `heard` leave it.
    pub fn dark(&self, heard: &[(f64, f32)]) -> f32 {
        let left =
            |&(ago, loud): &(f64, f32)| loud * loud * 10f32.powf(-6.0 * ago as f32 / self.decay);
        let energy: f32 = heard.iter().map(left).sum();
        let level = 1.0 + 10.0 * (energy + 1e-6).log10() / RANGE;
        DARK * (1.0 - level.clamp(0.0, 1.0)) * self.mix
    }

    /// Draws the night over it, so `dark`.
    pub fn night(sheet: &mut Sheet, height: f32, dark: f32) {
        let ink = NIGHT.gamma_multiply(dark);
        sheet.cloth(&[ink; 2], (2, false), |row, n| {
            pos2(n as f32 * crate::pedal::WIDTH, row as f32 * height)
        });
    }
}

/// How much darker than the floor the plane is from a section's point `n`.
fn shade(n: usize) -> f32 {
    let part = |n: usize| (n as f32 + 0.5) / ARC as f32;
    match n {
        _ if n < ARC => 0.2 + 0.3 * part(n),
        ARC => CEILING,
        _ if n <= 2 * ARC => 0.52 - 0.26 * part(n - ARC - 1),
        _ if n == 2 * ARC + 1 => WALLS[0],
        _ if n == 2 * ARC + 2 => 0.0,
        _ => WALLS[1],
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn a_section_is_the_designs() {
        // The light at the end, from the package's part: 77.45 to 205.15
        // across, 301.64 to 445.1 down.
        let tunnel = Tunnel::new(Form::Tall, 563.2, [0.6, 0.586, 0.62, 1.0], 2.2);
        let m = 0.45 * tunnel.step - 1.4;
        let points = tunnel.section(m, tunnel.round(m + 1.4));
        let least = |of: fn(&Pos2) -> f32| points.iter().map(of).fold(f32::MAX, f32::min);
        let most = |of: fn(&Pos2) -> f32| points.iter().map(of).fold(f32::MIN, f32::max);
        for (is, want) in [
            (least(|p| p.x), 77.45),
            (most(|p| p.x), 205.15),
            (least(|p| p.y), 301.64),
            (most(|p| p.y), 445.1),
        ] {
            assert!((is - want).abs() < 0.05, "{is} {want}");
        }
    }

    #[test]
    fn it_is_darkest_in_silence_and_light_as_a_note_sounds() {
        let tunnel = Tunnel::new(Form::Tall, 563.2, [0.6, 0.5, 0.6, 1.0], 2.0);
        assert_eq!(tunnel.dark(&[]), DARK);
        assert_eq!(tunnel.dark(&[(0.0, 1.0)]), 0.0);
        assert!(tunnel.dark(&[(1.0, 1.0)]) < tunnel.dark(&[(1.8, 1.0)]));
    }

    #[test]
    fn a_longer_decay_lights_more_bays() {
        let bays = |decay| {
            let knobs = [0.0, decay, 0.6, 1.0];
            Tunnel::new(Form::Tall, 563.2, knobs, 1.0).bays().count()
        };
        assert!(bays(0.2) < bays(0.6) && bays(0.6) < bays(1.0));
    }
}
