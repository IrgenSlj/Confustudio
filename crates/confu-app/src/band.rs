//! The Band, the screensaver's cast: one pixel character a track, drawn
//! in solid cells of white, grey and the track's light, a drawing a pose
//! from `assets/band/band.txt`. Pure drawing: [`crate::saver`] decides the
//! poses.

use std::sync::OnceLock;

use confu_song::{Track, TrackKind};
use confu_widgets::style::colour;
use confu_widgets::tokens::Rgba;
use egui::emath::Rot2;
use egui::epaint::Mesh;
use egui::{Color32, Painter, Pos2, pos2, vec2};

/// The words' warm white, the names' sand, a resting member's grey, and
/// the ember of sparks and the tips.
pub const WARM: Rgba = Rgba::hex(0xff_f3_e0_ff);
pub const SAND: Rgba = Rgba::hex(0xf2_c4_8d_ff);
pub const DIM: Rgba = Rgba::hex(0xb8_ad_9f_ff);
pub const EMBER: Rgba = Rgba::hex(0xff_44_22_ff);

/// The drawings, member by member, pose by pose.
const DRAWINGS: &str = include_str!("../../../assets/band/band.txt");
/// The members, in the drawings' order.
const MEMBERS: [&str; 12] = [
    "kick",
    "snare",
    "clap",
    "hat",
    "open-hat",
    "bass",
    "lead",
    "acidlove",
    "monoceros",
    "polypragmon",
    "piano",
    "sampler",
];
/// The member that hops on a hit as well as squashing.
const HAT: usize = 3;
/// Drum notes (kick, snare, hat, open hat, clap) to members.
const DRUM_MEMBER: [usize; 5] = [0, 1, 3, 4, 2];
/// A hit's energy halves and more in this many seconds.
const HIT_DECAY: f32 = 0.16;
/// Hit energy over which a member shows a hit, and a strong one.
const HIT: f32 = 0.2;
const STRONG: f32 = 0.5;
/// A resting member's fade.
const RESTING: f32 = 0.45;

/// The member a track plays as: its drum voice, its instrument, or on the
/// synth bass below C4 and lead from it up.
pub fn member_of(track: &Track) -> usize {
    match track.kind {
        TrackKind::Drum { note } => (DRUM_MEMBER.get(note as usize).copied()).unwrap_or(0),
        TrackKind::Kit => 0,
        TrackKind::Melodic { root, .. } => match track.target_descriptor().id {
            "confu.acid" => 7,
            "confu.mono" => 8,
            "confu.poly" => 9,
            "confu.piano" => 10,
            "confu.sampler" => 11,
            _ if root < 0.0 => 5,
            _ => 6,
        },
    }
}

/// A pose a member is drawn in, in the drawings' order.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum Frame {
    Rest,
    Blink,
    LookLeft,
    LookRight,
    /// Its note sounds: mouth open.
    Sound,
    /// A hit lands: squashed.
    Hit,
    /// A strong hit: the snare's sparks, the clap's hands, the open hat's
    /// hair.
    Strong,
    Hop,
    /// Dips on the beat.
    Nod,
    /// Resting: eyes shut, a z.
    Doze,
    Yawn,
    Stretch,
    Wave,
    /// Talks to its right-hand neighbour.
    Chat,
    /// Struck by the bolt.
    Zapped,
    /// Leapt over: ducks and shuts its eyes.
    Duck,
}

const FRAMES: usize = 16;
const FRAME_NAMES: [&str; FRAMES] = [
    "rest",
    "blink",
    "look-left",
    "look-right",
    "sound",
    "hit",
    "strong",
    "hop",
    "nod",
    "doze",
    "yawn",
    "stretch",
    "wave",
    "chat",
    "zapped",
    "duck",
];

/// A member's mouth.
#[derive(Clone, Copy, Debug, Default, PartialEq)]
pub enum Mouth {
    #[default]
    Shut,
    /// While its note sounds or it talks.
    Open,
    /// Round: a yawn or a gasp.
    Round,
}

/// How a member stands this frame.
#[derive(Clone, Copy, Debug, Default)]
pub struct Pose {
    /// Hit energy 0–1.
    pub k: f32,
    pub muted: bool,
    /// Points above the ground.
    pub lift: f32,
    /// No hits drawn: reduced motion, or a member that holds still.
    pub still: bool,
    /// Eyes: −1 left … 1 right.
    pub look: f32,
    pub blink: bool,
    pub mouth: Mouth,
    /// Dipping on the beat.
    pub nod: bool,
    /// Radians, about its feet.
    pub tilt: f32,
    /// A pose an act or a gag holds, over every other.
    pub act: Option<Frame>,
}

impl Pose {
    /// The drawing this pose shows; `calm` draws no hits.
    pub fn frame(&self, calm: bool) -> Frame {
        let moving = !calm && !self.still;
        if self.muted {
            Frame::Doze
        } else if let Some(act) = self.act {
            act
        } else if moving && self.k > STRONG {
            Frame::Strong
        } else if moving && self.k > HIT {
            Frame::Hit
        } else if self.blink {
            Frame::Blink
        } else if self.mouth == Mouth::Open {
            Frame::Sound
        } else if self.mouth == Mouth::Round {
            Frame::Yawn
        } else if self.nod {
            Frame::Nod
        } else if self.look < -0.5 {
            Frame::LookLeft
        } else if self.look > 0.5 {
            Frame::LookRight
        } else {
            Frame::Rest
        }
    }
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

/// A cell's ink: white, grey or the track's light.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
enum Ink {
    White,
    Grey,
    Light,
}

/// One drawing as runs of like cells: (column, row from the ground up,
/// cells wide, ink), columns counted from the feet.
#[derive(Debug, Default)]
struct Drawing {
    runs: Vec<(i16, i16, i16, Ink)>,
}

/// The drawings, `member * FRAMES + frame`, read once.
fn drawings() -> &'static [Drawing] {
    static READ: OnceLock<Vec<Drawing>> = OnceLock::new();
    READ.get_or_init(|| read(DRAWINGS))
}

/// Reads the drawings file: `# ` starts a note; a head line names a member, a pose, the feet's
/// column and the rows above the ground; rows of cells follow.
fn read(text: &str) -> Vec<Drawing> {
    let mut out: Vec<Drawing> = (0..MEMBERS.len() * FRAMES)
        .map(|_| Drawing::default())
        .collect();
    let mut at: Option<(usize, i16, i16)> = None;
    let mut row = 0;
    for line in text.lines() {
        if line.starts_with("# ") || line.is_empty() {
            at = None;
            continue;
        }
        let head: Vec<&str> = line.split(' ').collect();
        if let [member, frame, feet, tall] = head[..] {
            let m = MEMBERS.iter().position(|n| *n == member);
            let f = FRAME_NAMES.iter().position(|n| *n == frame);
            at = m
                .zip(f)
                .and_then(|(m, f)| Some((m * FRAMES + f, feet.parse().ok()?, tall.parse().ok()?)));
            row = 0;
            continue;
        }
        let Some((i, feet, tall)) = at else { continue };
        let up = tall - 1 - row;
        let mut cells = line.bytes().enumerate().peekable();
        while let Some((x, b)) = cells.next() {
            let ink = match b {
                b'#' => Ink::White,
                b'g' => Ink::Grey,
                b'L' => Ink::Light,
                _ => continue,
            };
            let mut wide = 1;
            while cells.next_if(|&(_, n)| n == b).is_some() {
                wide += 1;
            }
            out[i].runs.push((x as i16 - feet, up, wide, ink));
        }
        row += 1;
    }
    out
}

/// Draws `member` standing on `ground` at `x` in cells `c` wide, in
/// `white`, `grey` and the track's `light`; `calm` draws no hits.
pub fn draw(
    painter: &Painter,
    (member, x, ground, c): (usize, f32, f32, f32),
    [white, grey, light]: [Rgba; 3],
    pose: &Pose,
    calm: bool,
) {
    let frame = pose.frame(calm);
    let Some(drawing) = drawings().get(member.min(MEMBERS.len() - 1) * FRAMES + frame as usize)
    else {
        return;
    };
    let mut lift = pose.lift;
    if member == HAT && matches!(frame, Frame::Hit | Frame::Strong) {
        lift += 3.0 * pose.k * c;
    }
    let fade = if pose.muted { RESTING } else { 1.0 };
    let inks = [white, grey, light].map(|i| colour(i).gamma_multiply(fade));
    // The chat faces right: the right-hand one of the pair turns it round.
    let side = if frame == Frame::Chat && pose.look < 0.0 {
        -1.0
    } else {
        1.0
    };
    let feet = pos2(x, ground - lift);
    let turn = Rot2::from_angle(pose.tilt);
    let mut mesh = Mesh::default();
    for &(col, up, wide, ink) in &drawing.runs {
        let ink = inks[ink as usize];
        let (left, right) = (f32::from(col) - 0.5, f32::from(col + wide) - 0.5);
        let (bottom, top) = (-f32::from(up), -f32::from(up) - 1.0);
        quad(
            &mut mesh,
            (feet, turn),
            [left * side, right * side],
            [top, bottom],
            c,
            ink,
        );
    }
    painter.add(mesh);
}

/// A cell run from `xs` across and `ys` down, in cells off the feet.
fn quad(
    mesh: &mut Mesh,
    (feet, turn): (Pos2, Rot2),
    xs: [f32; 2],
    ys: [f32; 2],
    c: f32,
    ink: Color32,
) {
    let first = u32::try_from(mesh.vertices.len()).unwrap_or(u32::MAX);
    for (x, y) in [
        (xs[0], ys[0]),
        (xs[1], ys[0]),
        (xs[1], ys[1]),
        (xs[0], ys[1]),
    ] {
        mesh.colored_vertex(feet + turn * vec2(x * c, y * c), ink);
    }
    mesh.add_triangle(first, first + 1, first + 2);
    mesh.add_triangle(first, first + 2, first + 3);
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

    #[test]
    fn every_member_has_every_pose_standing_on_the_ground() {
        let all = drawings();
        assert_eq!(all.len(), MEMBERS.len() * FRAMES);
        for (i, drawing) in all.iter().enumerate() {
            let name = (MEMBERS[i / FRAMES], FRAME_NAMES[i % FRAMES]);
            assert!(!drawing.runs.is_empty(), "{name:?}");
            assert_eq!(
                drawing.runs.iter().map(|r| r.1).min(),
                Some(0),
                "{name:?} on the ground"
            );
            let rest = i % FRAMES == Frame::Rest as usize;
            assert!(
                !rest || drawing.runs.iter().any(|r| r.3 == Ink::Light),
                "{name:?} wears its light"
            );
        }
    }

    #[test]
    fn a_pose_picks_its_drawing() {
        let pose = |f: fn(&mut Pose)| {
            let mut p = Pose::default();
            f(&mut p);
            p
        };
        assert_eq!(Pose::default().frame(false), Frame::Rest);
        assert_eq!(pose(|p| p.k = 0.9).frame(false), Frame::Strong);
        assert_eq!(pose(|p| p.k = 0.3).frame(false), Frame::Hit);
        assert_eq!(pose(|p| p.k = 0.9).frame(true), Frame::Rest, "calm");
        assert_eq!(pose(|p| p.muted = true).frame(false), Frame::Doze);
        assert_eq!(pose(|p| p.look = -1.0).frame(false), Frame::LookLeft);
        assert_eq!(pose(|p| p.mouth = Mouth::Round).frame(false), Frame::Yawn);
        let act = pose(|p| {
            p.act = Some(Frame::Wave);
            p.k = 1.0;
        });
        assert_eq!(act.frame(false), Frame::Wave);
    }
}
