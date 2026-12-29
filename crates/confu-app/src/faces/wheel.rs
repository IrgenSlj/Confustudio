//! PL-1's wheel: a platter that turns as the record plays and under a
//! hand. A hand on top in vinyl mode holds it and scratches; a hand on
//! the side, or on top in the other mode, nudges it as it plays. Its
//! weight sets how closely it follows a hand and how long it coasts
//! once let go.

use std::f32::consts::TAU;

use egui::{Pos2, Rect};

use confu_widgets::board::{Board, Kind, Look, Placed};

/// The platter's speed at normal pitch, 33⅓ turns a minute, in radians a
/// second.
pub const NORMAL: f32 = TAU * 100.0 / 3.0 / 60.0;

/// The speed below which a coasting wheel stops, in radians a second:
/// friction at the end of a throw, too slow to see.
const REST: f32 = 0.05;

/// The bearing's dry friction on a free wheel, in radians a second each
/// second for a wheel of no weight; a heavier one slows less.
const DRAG: f32 = 0.5;

/// The longest step the wheel takes at once, in seconds, so that a
/// stalled frame does not throw it.
const STEP: f32 = 0.05;

/// The wheel as its board draws it, in the board's points.
#[derive(Debug)]
pub struct Plan {
    pub centre: Pos2,
    /// The radius inside which a finger is on top.
    pub top: f32,
    /// The wheel's outer radius.
    pub edge: f32,
    /// The board's looks of its grip ring, which turns.
    pub ring: Vec<usize>,
    /// The angle after which the grip ring repeats, in radians.
    pub period: f32,
}

/// The control of `kind` as a wheel, if it is one. Its outer ring is its
/// largest box; its grip ring, its item of most looks, a ring of like
/// dimples; its top, the largest box after the grip ring.
pub fn plan(board: &Board, kind: &Kind) -> Option<Plan> {
    if &*kind.kind != "jog" {
        return None;
    }
    let own: Vec<(usize, &Placed)> = (board.looks.iter().enumerate())
        .filter(|(_, p)| p.control == Some(kind.control) && p.state == 0)
        .collect();
    // A look's bounds are its item's; a box's own rect is its own.
    let rect = |p: &Placed| match &p.look {
        Look::Box(b) => Some(b.rect),
        _ => None,
    };
    let largest = |looks: &mut dyn Iterator<Item = &(usize, &Placed)>| {
        looks
            .filter_map(|(_, p)| rect(p))
            .max_by(|a, b| a.area().total_cmp(&b.area()))
    };
    let outer = largest(&mut own.iter())?;
    let looks_of = |item| own.iter().filter(|(_, p)| p.item == item).count();
    let grip = (own.iter().map(|(_, p)| p.item)).max_by_key(|&i| looks_of(i))?;
    let ring: Vec<usize> = (own.iter())
        .filter(|(_, p)| p.item == grip)
        .map(|&(i, _)| i)
        .collect();
    let top = largest(&mut own.iter().filter(|(_, p)| p.item > grip))?;
    let dimple = largest(&mut own.iter().filter(|(_, p)| p.item == grip))?;
    let dimples = (own.iter())
        .filter(|(_, p)| p.item == grip)
        .filter_map(|(_, p)| rect(p))
        .filter(|r| (r.size() - dimple.size()).length() < 0.1)
        .count();
    Some(Plan {
        centre: outer.center(),
        top: top.width() / 2.0,
        edge: outer.width() / 2.0,
        ring,
        period: TAU / dimples as f32,
    })
}

/// How a hand works the wheel.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum Touch {
    /// It holds the platter: the record goes where the hand takes it.
    Hold,
    /// It nudges the platter as it plays.
    Nudge,
}

/// A hand on the wheel.
#[derive(Clone, Copy, Debug)]
struct Hand {
    hold: u64,
    touch: Touch,
    /// The finger's angle about the centre when last moved.
    last: f32,
    /// How far it has turned since it landed, in radians.
    way: f32,
}

/// The wheel as it turns.
#[derive(Clone, Debug, Default)]
pub struct Spin {
    /// The platter's angle, radians clockwise, kept within a turn.
    pub angle: f32,
    /// Its speed, radians a second.
    speed: f32,
    /// Where a hand has taken it to.
    aim: f32,
    hand: Option<Hand>,
}

/// The angle of `at` about `centre`, radians clockwise from the right.
pub fn bearing(centre: Pos2, at: Pos2) -> f32 {
    let v = at - centre;
    v.y.atan2(v.x)
}

/// `a` brought within half a turn of 0.
fn wrapped(a: f32) -> f32 {
    a - TAU * (a / TAU).round()
}

impl Spin {
    /// Places the platter after a keyboard or assistive adjustment.
    pub(super) fn set_angle(&mut self, angle: f32) {
        *self = Self {
            angle,
            aim: angle,
            ..Self::default()
        };
    }

    /// A finger `hold` lands at `bearing`, working the wheel by `touch`;
    /// it takes the wheel from any other.
    pub fn grab(&mut self, hold: u64, touch: Touch, bearing: f32) {
        self.aim = self.angle;
        self.hand = Some(Hand {
            hold,
            touch,
            last: bearing,
            way: 0.0,
        });
    }

    /// The finger `hold` moves to `bearing`.
    pub fn drag(&mut self, hold: u64, bearing: f32) {
        if let Some(h) = self.hand.as_mut().filter(|h| h.hold == hold) {
            let by = wrapped(bearing - h.last);
            h.last = bearing;
            self.push(hold, by);
        }
    }

    /// The finger `hold` takes it `by` radians on.
    pub fn push(&mut self, hold: u64, by: f32) {
        if let Some(h) = self.hand.as_mut().filter(|h| h.hold == hold) {
            self.aim += by;
            h.way += by;
        }
    }

    /// The finger `hold` lets go.
    pub fn free(&mut self, hold: u64) {
        if self.hand.is_some_and(|h| h.hold == hold) {
            self.hand = None;
        }
    }

    /// Whatever hand is on it lets go.
    pub fn release(&mut self) {
        self.hand = None;
    }

    /// How the hand on it works it, and how far it has turned it since it
    /// landed, in radians.
    pub fn hand(&self) -> Option<(Touch, f32)> {
        self.hand.map(|h| (h.touch, h.way))
    }

    /// Whether it still moves.
    pub fn moving(&self) -> bool {
        self.hand.is_some() || self.speed != 0.0
    }

    /// Turns the wheel through `dt` seconds at its `weight`, from 0, light, to
    /// 1, heavy, its deck going `whirl` times as fast as the record. Held, it follows the hand,
    /// later the heavier it is; nudged, it plays on under the hand; let
    /// go, it returns to playing speed, or a throw coasts to a stop,
    /// longer the heavier it is.
    pub fn step(&mut self, dt: f32, whirl: f32, weight: f32) {
        let playing = whirl != 0.0;
        let dt = dt.clamp(0.0, STEP);
        if dt == 0.0 {
            return;
        }
        let base = NORMAL * whirl;
        let weight = weight.clamp(0.0, 1.0);
        match self.hand {
            Some(h) => {
                if h.touch == Touch::Nudge {
                    self.aim += base * dt;
                }
                let follow = 0.002 + 0.08 * weight;
                let to = self.angle + (self.aim - self.angle) * (1.0 - (-dt / follow).exp());
                self.speed = (to - self.angle) / dt;
                self.angle = to;
            }
            None => {
                let ease = if playing {
                    0.05 + 0.3 * weight
                } else {
                    0.1 + 1.5 * weight
                };
                self.speed += (base - self.speed) * (1.0 - (-dt / ease).exp());
                if !playing {
                    let drag = DRAG / (0.1 + weight) * dt;
                    self.speed -= self.speed.signum() * drag.min(self.speed.abs());
                    if self.speed.abs() < REST {
                        self.speed = 0.0;
                    }
                }
                self.angle += self.speed * dt;
            }
        }
        // Keep the angles small, the hand's aim with them.
        let turns = (self.angle / TAU).floor() * TAU;
        self.angle -= turns;
        self.aim -= turns;
    }
}

/// The rect a finger takes the wheel in, as `plan` places it, in its
/// board's points.
pub fn rect(plan: &Plan) -> Rect {
    Rect::from_center_size(plan.centre, egui::Vec2::splat(2.0 * plan.edge))
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::product::Product;

    const FRAME: f32 = 1.0 / 60.0;

    fn run(spin: &mut Spin, seconds: f32, playing: bool, weight: f32) {
        for _ in 0..(seconds / FRAME) as usize {
            spin.step(FRAME, f32::from(u8::from(playing)), weight);
        }
    }

    #[test]
    fn the_wheel_is_found_in_its_drawing() {
        let board = crate::product::board(Product::Pl1, false).unwrap();
        let kind = board.kind(board.control("jog").unwrap()).unwrap();
        let plan = plan(&board, kind).unwrap();
        assert!((plan.centre - Pos2::new(485.95, 934.95)).length() < 0.5);
        assert!((plan.edge - 310.75).abs() < 0.5, "{}", plan.edge);
        assert!(plan.top > 240.0 && plan.top < 260.0, "{}", plan.top);
        assert_eq!(plan.ring.len(), 320);
        assert!((plan.period - TAU / 32.0).abs() < 1e-5);
    }

    #[test]
    fn a_held_platter_stops_with_the_hand_and_a_nudged_one_plays_on() {
        let mut spin = Spin::default();
        run(&mut spin, 2.0, true, 0.5);
        assert!((spin.speed - NORMAL).abs() < 0.01);
        spin.grab(1, Touch::Hold, 0.0);
        spin.drag(1, 0.5);
        run(&mut spin, 1.0, true, 0.5);
        assert!(spin.speed.abs() < 1e-3, "{}", spin.speed);
        spin.free(1);
        spin.grab(2, Touch::Nudge, 0.0);
        run(&mut spin, 1.0, true, 0.5);
        assert!((spin.speed - NORMAL).abs() < 0.01, "{}", spin.speed);
        spin.free(2);
        assert!(spin.hand.is_none());
    }

    #[test]
    fn a_heavier_wheel_coasts_longer_after_a_throw() {
        let coast = |weight| {
            let mut spin = Spin::default();
            spin.grab(1, Touch::Hold, 0.0);
            for k in 1..=6 {
                spin.drag(1, 0.2 * k as f32);
                spin.step(FRAME, 0.0, weight);
            }
            spin.free(1);
            let thrown = spin.speed;
            run(&mut spin, 0.25, false, weight);
            spin.speed / thrown
        };
        assert!(
            coast(1.0) > 2.0 * coast(0.0),
            "{} {}",
            coast(1.0),
            coast(0.0)
        );
        let mut spin = Spin {
            speed: 10.0,
            ..Spin::default()
        };
        run(&mut spin, 4.0, false, 0.5);
        assert!(!spin.moving());
    }
}
