//! The joystick on the bench: pushed, it glides the view while the device
//! is zoomed in. The first finger on it owns it and the others play on; it
//! changes no sound.

use confu_surface::{Hold, Out, Point};
use egui::{Id, Vec2, vec2};

/// The push for full speed and the part of it that does nothing yet, in
/// window pixels; how far the ball leans for it.
const PUSH: f32 = 40.0;
const DEAD: f32 = 0.1;
const LEAN: f32 = 12.5;
/// Full speed, in window pixels a second, and how it grows with the push.
const SPEED: f32 = 1100.0;
const POWER: f32 = 1.8;
/// How soon the view takes on the speed asked for, in seconds, and the
/// speed that counts as none.
const EASE: f32 = 0.06;
const STOPPED: f32 = 4.0;
/// The longest a frame counts for, in seconds: a late one makes no leap.
const FRAME: f64 = 0.05;

/// The joystick's key among the zones.
pub(crate) fn id() -> Id {
    Id::unique("bench joystick")
}

/// The finger on the joystick and how fast the view goes.
#[derive(Debug, Default)]
pub(super) struct Glide {
    /// Its hold, where it landed and how far it has pushed.
    on: Option<(Hold, Point, Vec2)>,
    speed: Vec2,
    /// When it last moved the view, in milliseconds.
    at_ms: Option<f64>,
}

impl Glide {
    /// Follows a finger that landed on the joystick. Whether `out` was its.
    pub(super) fn follow(&mut self, out: &Out) -> bool {
        match *out {
            Out::Begin { hold, owner, at } if owner == id().value() => {
                self.on = Some((hold, at, Vec2::ZERO));
                true
            }
            Out::Move { hold, at } => match &mut self.on {
                Some((on, from, push)) if *on == hold => {
                    *push = vec2(at.x - from.x, at.y - from.y);
                    true
                }
                _ => false,
            },
            Out::End { hold } | Out::Cancel { hold } => {
                let ours = self.on.is_some_and(|(on, ..)| on == hold);
                self.on = self.on.filter(|_| !ours);
                ours
            }
            _ => false,
        }
    }

    /// How far the ball leans, in window pixels, and whether it is held.
    pub(super) fn lean(&self) -> (Vec2, bool) {
        let push = self.on.map_or(Vec2::ZERO, |(.., push)| push);
        let by = LEAN * (push.length() / PUSH).min(1.0);
        (push.normalized() * by, self.on.is_some())
    }

    pub(super) fn held(&self) -> bool {
        self.on.is_some()
    }

    /// Stops at once: nothing is left to move.
    pub(super) fn stop(&mut self) {
        (self.speed, self.at_ms) = (Vec2::ZERO, None);
    }

    /// How far the device moves by `now_ms`, in window pixels: pushed to
    /// the right the view looks right, so the device goes left. It takes
    /// its speed on, and off, softly, but at once where things hold `still`.
    /// None while it rests.
    pub(super) fn step(&mut self, now_ms: f64, still: bool) -> Option<Vec2> {
        let push = self.on.map_or(Vec2::ZERO, |(.., push)| push);
        let part = ((push.length() / PUSH - DEAD) / (1.0 - DEAD)).clamp(0.0, 1.0);
        let asked = push.normalized() * SPEED * part.powf(POWER);
        let from = self.at_ms.unwrap_or(now_ms);
        let dt = ((now_ms - from) / 1000.0).clamp(0.0, FRAME) as f32;
        let ease = if still { 1.0 } else { 1.0 - (-dt / EASE).exp() };
        self.speed += (asked - self.speed) * ease;
        if asked == Vec2::ZERO && self.speed.length() < STOPPED {
            self.stop();
            return None;
        }
        self.at_ms = Some(now_ms);
        Some(-self.speed * dt)
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    fn pushed(by: Vec2) -> Glide {
        let mut glide = Glide::default();
        let (hold, at) = (Hold(3), Point::new(100.0, 500.0));
        let owner = id().value();
        assert!(glide.follow(&Out::Begin { hold, owner, at }));
        let at = Point::new(at.x + by.x, at.y + by.y);
        assert!(glide.follow(&Out::Move { hold, at }));
        glide
    }

    /// Runs `glide` for `ms` at 60 frames a second from `from`; how far it
    /// moved the device.
    fn run(glide: &mut Glide, from: f64, ms: f64) -> Vec2 {
        let frames = (ms * 0.06).round() as usize;
        (0..=frames)
            .filter_map(|n| glide.step(from + n as f64 / 0.06, false))
            .fold(Vec2::ZERO, |sum, by| sum + by)
    }

    /// Pushed all the way it goes 1,100 pixels a second, a little push far
    /// less and a tremble nothing; let go, it is under a twentieth of its
    /// speed in 180 ms and then rests.
    #[test]
    fn it_glides_by_the_push_and_stops_soon_after() {
        let mut glide = pushed(vec2(60.0, 0.0));
        run(&mut glide, 0.0, 600.0);
        let second = run(&mut glide, 600.0, 1000.0);
        assert!((second.x + 1100.0).abs() < 5.0, "{second:?}");
        assert_eq!(glide.lean(), (vec2(LEAN, 0.0), true));

        assert!(glide.follow(&Out::End { hold: Hold(3) }));
        assert_eq!(glide.lean(), (Vec2::ZERO, false));
        run(&mut glide, 1600.0, 180.0);
        assert!(glide.speed.length() < 0.05 * SPEED, "{:?}", glide.speed);
        run(&mut glide, 1780.0, 300.0);
        assert_eq!(glide.step(2080.0, false), None);

        let mut half = pushed(vec2(0.0, 20.0));
        run(&mut half, 0.0, 600.0);
        let second = run(&mut half, 600.0, 1000.0);
        assert!(second.y < -200.0 && second.y > -300.0, "{second:?}");
        assert_eq!(pushed(vec2(3.0, 2.0)).step(0.0, false), None);
    }

    /// A second finger on it, or one elsewhere, is not its own; a late
    /// frame makes no leap; where things hold still it neither eases in
    /// nor out.
    #[test]
    fn only_its_finger_moves_it() {
        let mut glide = pushed(vec2(40.0, 0.0));
        let at = Point::new(0.0, 0.0);
        assert!(!glide.follow(&Out::Move { hold: Hold(4), at }));
        assert!(!glide.follow(&Out::End { hold: Hold(4) }));
        assert!(glide.held());
        glide.step(0.0, true);
        let leap = glide.step(5000.0, true).expect("held");
        assert!((leap.x + 55.0).abs() < 0.1, "{leap:?}");
        glide.follow(&Out::Cancel { hold: Hold(3) });
        assert_eq!(glide.step(5016.0, true), None);
    }
}
