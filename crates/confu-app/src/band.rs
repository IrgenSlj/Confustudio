//! The Band, the screensaver's cast: one dot character a track. Each
//! member is an ellipse of square dots with the track's light on its head,
//! two eyes, ember cheeks and a mouth that opens while its note sounds.
//! Pure drawing: [`crate::saver`] decides the poses.

use confu_song::{Track, TrackKind};
use confu_widgets::style::colour;
use confu_widgets::tokens::Rgba;
use egui::emath::Rot2;
use egui::epaint::Mesh;
use egui::{Align2, Color32, FontFamily, FontId, Painter, Pos2, Vec2, pos2, vec2};

/// The glass, the dots' warm white, the names' sand, a resting member's
/// grey, and the ember of cheeks and sparks.
pub const GLASS: Rgba = Rgba::hex(0x0f_0c_0b_ff);
pub const WARM: Rgba = Rgba::hex(0xff_f3_e0_ff);
pub const SAND: Rgba = Rgba::hex(0xf2_c4_8d_ff);
pub const DIM: Rgba = Rgba::hex(0xb8_ad_9f_ff);
pub const EMBER: Rgba = Rgba::hex(0xff_44_22_ff);

/// Member shapes in dots, wide by tall: kick, snare, clap, hat, open hat,
/// bass, lead.
const DIMS: [(f32, f32); 7] = [
    (13.0, 11.0),
    (11.0, 11.0),
    (9.0, 12.0),
    (9.0, 6.0),
    (9.0, 9.0),
    (15.0, 9.0),
    (7.0, 10.0),
];
/// The members that hop on a hit rather than squash, and that get
/// sparks, hands or hair on a strong one.
const HAT: usize = 3;
const SNARE: usize = 1;
const CLAP: usize = 2;
const OPEN_HAT: usize = 4;
/// Drum notes (kick, snare, hat, open hat, clap) to member shapes.
const DRUM_MEMBER: [usize; 5] = [0, 1, 3, 4, 2];
/// A hit's energy halves and more in this many seconds.
const HIT_DECAY: f32 = 0.16;

/// The member a track plays as: its drum voice, or bass below C4 and
/// lead from it up.
pub fn member_of(track: &Track) -> usize {
    match track.kind {
        TrackKind::Drum { note } => (DRUM_MEMBER.get(note as usize).copied()).unwrap_or(0),
        TrackKind::Melodic { root, .. } if root < 0.0 => 5,
        TrackKind::Melodic { .. } => 6,
    }
}

/// A member's mouth.
#[derive(Clone, Copy, Debug, Default, PartialEq)]
pub enum Mouth {
    #[default]
    Shut,
    /// A line, while its note sounds or it talks.
    Open,
    /// Round: a yawn or a gasp.
    Round,
}

/// How a member stands this frame.
#[derive(Clone, Copy, Debug, Default)]
pub struct Pose {
    /// Hit energy 0–1: squash, hop and sparks.
    pub k: f32,
    pub muted: bool,
    /// Points above the ground.
    pub lift: f32,
    /// Taller by a quarter at 1, shorter below 0.
    pub stretch: f32,
    /// No squash: reduced motion, or a member that holds still.
    pub still: bool,
    /// Eyes: −1 left … 1 right.
    pub look: f32,
    pub blink: bool,
    pub mouth: Mouth,
    /// Radians, about its feet.
    pub tilt: f32,
}

/// Hit energy from a hit's age in seconds: 1 as it lands, decaying.
pub fn hit_energy(age: f64) -> f32 {
    if age < 0.0 {
        0.0
    } else {
        (-(age as f32) / HIT_DECAY).exp()
    }
}

/// Every 5.3 s each member blinks once, out of step with the others.
pub fn idle_blink(member: usize, seconds: f64) -> bool {
    (seconds + member as f64 * 1.7) % 5.3 < 0.14
}

/// Squares in a mesh, turned about a member's feet.
struct Pen {
    mesh: Mesh,
    at: Pos2,
    turn: Rot2,
    fade: f32,
}

impl Pen {
    /// A `w` by `h` square from (`x`, `y`) off the feet, in `ink`.
    fn fill(&mut self, (x, y): (f32, f32), (w, h): (f32, f32), ink: Color32) {
        let ink = ink.gamma_multiply(self.fade);
        let first = u32::try_from(self.mesh.vertices.len()).unwrap_or(u32::MAX);
        for (dx, dy) in [(x, y), (x + w, y), (x + w, y + h), (x, y + h)] {
            let p = self.at + self.turn * vec2(dx, dy);
            self.mesh.colored_vertex(p, ink);
        }
        self.mesh.add_triangle(first, first + 1, first + 2);
        self.mesh.add_triangle(first, first + 2, first + 3);
    }
}

/// Draws `member` standing on `ground` at `x`, its dots `c` apart, the
/// track's `light` on its head; `calm` holds it still; `seconds` drifts a
/// resting member's z.
pub fn draw(
    painter: &Painter,
    (member, x, ground, c): (usize, f32, f32, f32),
    light: Rgba,
    pose: &Pose,
    (calm, seconds): (bool, f64),
) {
    let (mut w, mut h) = DIMS.get(member).copied().unwrap_or(DIMS[0]);
    let mut lift = pose.lift;
    if pose.stretch != 0.0 {
        h *= 1.0 + pose.stretch * 0.25;
    }
    let k = pose.k;
    if !calm && !pose.muted && !pose.still {
        if member == HAT {
            lift += 3.0 * k * c;
        } else {
            w *= 1.0 + 0.28 * k;
            h *= 1.0 - 0.28 * k;
        }
    }
    if pose.muted {
        h *= 0.82;
    }
    let mut pen = Pen {
        mesh: Mesh::default(),
        at: pos2(x, ground - lift),
        turn: Rot2::from_angle(pose.tilt),
        fade: if pose.muted { 0.45 } else { 1.0 },
    };
    let top = -h * c;
    let (rx, ry) = (w / 2.0, h / 2.0);
    let dot = c - 0.8;
    // The body: rows of dots inside the ellipse.
    let warm = colour(WARM);
    for r in 0..h.ceil() as i32 {
        let dy = (r as f32 + 0.5 - ry) / ry;
        if !(-1.0..=1.0).contains(&dy) {
            continue;
        }
        // Halves round up, as the first version's did.
        let half = rx * (1.0 - dy * dy).sqrt();
        let round = |v: f32| (v + 0.5).floor() as i32;
        for q in round(-half)..round(half) {
            pen.fill(
                (q as f32 * c + 0.4, top + r as f32 * c + 0.4),
                (dot, dot),
                warm,
            );
        }
    }
    // The track's light on the head.
    pen.fill((-c / 2.0, top - c * 1.6), (c, c), colour(light));
    // The eyes, shut as two lines when it blinks or rests.
    let eyes = top + (h * 0.36).round() * c;
    let apart = (w * 0.22).round().max(1.0);
    let look = pose.look.clamp(-1.0, 1.0).round();
    let glass = colour(GLASS);
    if pose.muted || pose.blink {
        for side in [-apart - 1.0, apart - 1.0] {
            pen.fill(
                ((side + look) * c, eyes + c * 0.3),
                (c * 2.0, c * 0.5),
                glass,
            );
        }
    } else {
        for side in [-apart, apart - 1.0] {
            pen.fill(((side + look) * c, eyes), (c, c), glass);
        }
    }
    // The mouth while its note sounds, or a yawn.
    if !pose.muted && (k > 0.4 || pose.mouth != Mouth::Shut) {
        let tall = if pose.mouth == Mouth::Round { 1.4 } else { 1.0 };
        pen.fill(
            (-c, top + (h * 0.66).round() * c),
            (c * 2.0, c * tall),
            glass,
        );
    }
    // The cheeks.
    let cheeks = colour(EMBER).gamma_multiply(if pose.muted { 0.5 } else { 0.9 });
    let cheek = top + (h * 0.55).round() * c;
    for side in [-rx + 1.0, rx - 2.0] {
        pen.fill((side * c, cheek), (c, c * 0.7), cheeks);
    }
    // A strong hit: the snare's sparks, the clap's hands, the open hat's
    // hair.
    if !pose.muted && !calm && k > 0.3 {
        let spark = colour(EMBER).gamma_multiply(0.8);
        match member {
            SNARE => {
                for (sx, sy) in [
                    (-rx - 1.0, 1.0),
                    (rx, 1.0),
                    (-rx - 2.0, 2.0),
                    (rx + 1.0, 2.0),
                ] {
                    pen.fill((sx * c, top - sy * c), (c, c), spark);
                }
            }
            CLAP => {
                for sx in [-rx - 3.0, rx + 1.0] {
                    pen.fill((sx * c, -h * c / 2.0), (c * 2.0, c), spark);
                }
            }
            OPEN_HAT => {
                let tall = (2.0 + 3.0 * k).round();
                for dx in [-2.0, 0.0, 2.0] {
                    pen.fill((dx * c, top - tall * c), (c * 0.8, tall * c), warm);
                }
            }
            _ => {}
        }
    }
    let at = pen.at;
    painter.add(pen.mesh);
    // A resting member's z drifts up.
    if pose.muted {
        let drift = if calm {
            0.0
        } else {
            (seconds / 1.4).fract() as f32
        };
        let z = at + Vec2::new((rx + 1.0) * c, top - (2.0 + drift * 4.0) * c);
        let font = FontId::new((c * 3.0).max(11.0), FontFamily::Monospace);
        painter.text(
            z,
            Align2::LEFT_BOTTOM,
            "z",
            font,
            colour(DIM).gamma_multiply(0.7),
        );
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn a_hit_fades_and_every_member_blinks_out_of_step() {
        assert!((hit_energy(0.0) - 1.0).abs() < 1e-6);
        assert!(hit_energy(0.16) < 0.37 && hit_energy(-1.0) == 0.0);
        let blinks = |m| {
            (0..530)
                .filter(|&t| idle_blink(m, f64::from(t) / 100.0))
                .count()
        };
        assert!((13..=15).contains(&blinks(0)), "{}", blinks(0));
        assert!(idle_blink(0, 0.05) && !idle_blink(1, 0.05));
    }
}
