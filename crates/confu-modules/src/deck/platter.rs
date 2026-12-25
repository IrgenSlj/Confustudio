//! The platter under a hand: how fast the deck turns while one holds it,
//! nudges it or has just let it go. 1 is a track's own speed forwards. It
//! runs frame by frame, so a render is the same in blocks of any size.

use confu_dsp::math;

/// A hand on the platter: `[how, seconds]`, how it works it, 0 let go, 1 a
/// hold and 2 a nudge, and how much of the track it has gone through since it
/// landed, back below 0. The whole way each time, so a lost move is no harm.
pub const HAND: usize = 12;

/// Paused, a nudge goes on by whole steps of the track.
const STEP: f64 = 1.0 / 150.0;
/// The speed a nudge of a second of the track adds, and the most of it.
const PUSH: f64 = 0.5;
const MOST: f64 = 0.5;
/// Close enough to the speed it goes to.
const NEAR: f64 = 1.0e-4;
/// Below this speed the sound fades, so that a still platter is silent.
pub const FAINT: f64 = 0.05;
/// Seconds that takes at least: a flick starts without a click.
const SWELL: f64 = 0.002;

#[derive(Clone, Copy, PartialEq)]
enum Hand {
    /// The track goes where the hand does.
    Hold,
    /// The same, by whole steps.
    Step,
    /// The deck plays on, faster or slower.
    Bend,
}

/// Its times, in frames, at one weight.
#[derive(Clone, Copy, Default)]
struct Pace {
    weight: f32,
    rate: f64,
    /// Following the hand, a frame's share and what is left after it.
    follow: f64,
    left: f64,
    /// Back to speed while the deck plays, and down while it does not.
    pull: f64,
    coast: f64,
    drag: f64,
    leak: f64,
}

impl Pace {
    /// `weight` from 0, light, to 1, heavy.
    fn new(weight: f32, rate: f64) -> Self {
        let w = f64::from(weight.clamp(0.0, 1.0));
        let share = |seconds: f64| -math::exp_m1(-1.0 / (seconds * rate));
        let follow = 2.0 / ((0.012 + 0.07 * w) * rate);
        Self {
            weight,
            rate,
            follow,
            left: math::exp_m1(-follow) + 1.0,
            pull: share(0.05 + 0.3 * w),
            coast: share(0.1 + 1.5 * w),
            drag: 0.25 / ((0.1 + w) * rate),
            leak: share(0.15 + 0.45 * w),
        }
    }
}

#[derive(Default)]
pub(super) struct Platter {
    hand: Option<Hand>,
    /// It turns by itself: a hand has held it, and it is not back to the
    /// deck's speed yet.
    free: bool,
    speed: f64,
    /// What a nudge adds to the deck's speed.
    bend: f64,
    /// Frames the hand has gone since it landed, and how many of them the
    /// platter is ahead.
    way: f64,
    ahead: f64,
    loud: f64,
    pace: Pace,
}

impl Platter {
    /// Its weight, at a deck of `rate` frames a second.
    pub fn weigh(&mut self, weight: f32, rate: f64) {
        if (weight, rate) != (self.pace.weight, self.pace.rate) {
            self.pace = Pace::new(weight, rate);
        }
    }

    /// Whether it moves the deck otherwise than the deck would itself.
    pub fn works(&self) -> bool {
        self.held() || self.free || self.bend != 0.0
    }

    /// Whether a hand takes the track along.
    pub fn held(&self) -> bool {
        matches!(self.hand, Some(Hand::Hold | Hand::Step))
    }

    /// It turns by itself from `speed`, back to the deck's own.
    pub fn run(&mut self, speed: f64) {
        if !self.free {
            (self.free, self.speed, self.bend) = (true, speed, 0.0);
        }
    }

    /// The deck stops: what a nudge added goes with it.
    pub fn straighten(&mut self) {
        self.bend = 0.0;
    }

    /// What a hand does, on a deck that goes at `speed`: whether it was
    /// understood.
    pub fn touch(&mut self, data: &[f32], speed: f64, playing: bool) -> bool {
        let &[how, seconds] = data else {
            return false;
        };
        let hand = match how {
            0.0 => None,
            1.0 => Some(Hand::Hold),
            2.0 if playing => Some(Hand::Bend),
            2.0 => Some(Hand::Step),
            _ => return false,
        };
        if !seconds.is_finite() {
            return false;
        }
        let Some(hand) = hand else {
            self.hand = None;
            return true;
        };
        let mut way = f64::from(seconds);
        if hand == Hand::Step {
            way = math::floor(way / STEP + 0.5) * STEP;
        }
        let way = way * self.pace.rate;
        if self.hand != Some(hand) {
            // It lands, or PLAY turns a nudge into steps and back.
            self.way = if self.hand.is_none() { 0.0 } else { way };
            self.ahead = 0.0;
            if hand != Hand::Bend {
                self.run(speed);
            }
            self.hand = Some(hand);
        }
        let by = way - self.way;
        self.way = way;
        match hand {
            Hand::Bend => {
                self.bend = (self.bend + PUSH * by / self.pace.rate).clamp(-MOST, MOST);
            }
            Hand::Hold | Hand::Step => self.ahead -= by,
        }
        true
    }

    /// The speed of the next frame, for a deck that goes at `own` by itself.
    pub fn tick(&mut self, own: f64, playing: bool) -> f64 {
        let pace = &self.pace;
        if self.held() {
            // Critically damped: it catches the hand up and never swings past.
            let pull = self.speed + pace.follow * self.ahead;
            let ahead = (self.ahead + pull) * pace.left;
            self.speed = (self.speed - pace.follow * pull) * pace.left;
            return ahead - core::mem::replace(&mut self.ahead, ahead);
        }
        self.bend -= self.bend * pace.leak;
        if self.bend.abs() < NEAR {
            self.bend = 0.0;
        }
        if !self.free {
            return own + self.bend;
        }
        let ease = if playing { pace.pull } else { pace.coast };
        self.speed += (own - self.speed) * ease;
        if !playing {
            self.speed -= self.speed.signum() * pace.drag.min(self.speed.abs());
        }
        if (own - self.speed).abs() < NEAR {
            self.speed = own;
            self.free = false;
        }
        self.speed
    }

    /// How loud the next frame is at `speed`: silent on a still platter.
    pub fn level(&mut self, speed: f64) -> f32 {
        let to = (speed.abs() / FAINT).min(1.0);
        let most = 1.0 / (SWELL * self.pace.rate);
        self.loud += (to - self.loud).clamp(-most, most);
        self.loud as f32
    }

    /// The deck is silent: what moves the track next starts from nothing.
    pub fn hush(&mut self) {
        self.loud = 0.0;
    }

    /// The deck moves the track again, not the platter.
    pub fn settle(&mut self) {
        (self.free, self.loud) = (false, 1.0);
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    const RATE: f64 = 48_000.0;

    fn platter(weight: f32) -> Platter {
        let mut p = Platter::default();
        p.weigh(weight, RATE);
        p
    }

    /// Frames of the track that `n` frames go through.
    fn run(p: &mut Platter, n: usize, own: f64, playing: bool) -> f64 {
        (0..n).map(|_| p.tick(own, playing)).sum()
    }

    #[test]
    fn pl1_jog_a_held_platter_goes_where_the_hand_does() {
        for weight in [0.0, 0.5, 1.0] {
            let mut p = platter(weight);
            // Half a turn back, then still.
            for i in 1..=30 {
                assert!(p.touch(&[1.0, -0.03 * i as f32], 1.0, true));
                run(&mut p, 800, 1.0, true);
            }
            let rest = run(&mut p, 48_000, 1.0, true);
            assert!(rest.abs() < 0.15 * RATE, "{rest}");
            assert!(run(&mut p, 4_800, 1.0, true).abs() < 0.01, "it holds");
        }
        // As far in all as the hand: what it ran on at first comes back.
        let mut p = platter(0.0);
        p.touch(&[1.0, -0.9], 1.0, true);
        let gone = run(&mut p, 48_000, 1.0, true);
        assert!((gone + 0.9 * RATE).abs() < 1.0, "{gone}");
    }

    #[test]
    fn pl1_jog_let_go_it_plays_on_or_coasts_longer_the_heavier() {
        let coast = |weight| {
            let mut p = platter(weight);
            for i in 1..=10 {
                p.touch(&[1.0, 0.1 * i as f32], 0.0, false);
                run(&mut p, 800, 0.0, false);
            }
            p.touch(&[0.0, 0.0], 0.0, false);
            let far = run(&mut p, 480_000, 0.0, false);
            assert!(!p.works(), "it comes to rest");
            far
        };
        assert!(
            coast(1.0) > 2.0 * coast(0.0),
            "{} {}",
            coast(1.0),
            coast(0.0)
        );
        let mut p = platter(0.5);
        p.touch(&[1.0, 0.0], 1.0, true);
        run(&mut p, 9_600, 1.0, true);
        p.touch(&[0.0, 0.0], 1.0, true);
        run(&mut p, 240_000, 1.0, true);
        assert!(!p.works() && p.tick(1.0, true) == 1.0, "back to speed");
    }

    #[test]
    fn pl1_jog_a_nudge_bends_the_speed_and_leaks_away() {
        let mut p = platter(0.5);
        p.touch(&[2.0, 0.2], 1.0, true);
        let bent = p.tick(1.0, true);
        assert!(bent > 1.05 && bent < 1.15, "{bent}");
        p.touch(&[0.0, 0.0], 1.0, true);
        run(&mut p, 480_000, 1.0, true);
        assert!(!p.works());
        // Paused it goes by whole steps.
        p.touch(&[2.0, 0.0085], 0.0, false);
        let gone = run(&mut p, 48_000, 0.0, false);
        assert!((gone - STEP * RATE).abs() < 0.5, "{gone}");
    }
}
