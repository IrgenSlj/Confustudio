//! The trimming of a loop: IN or OUT, pressed while one plays, gives the
//! wheel to that end of it, until pressed again or left alone.

use confu_modules::deck;

use super::{Key, TURN};

/// How long it waits for a hand, and how long its key's light is on, then
/// off, in milliseconds.
pub(super) const IDLE: f64 = 10_000.0;
pub(super) const FLASH: f64 = 170.0;

/// An end of a loop, by the key that sets it.
#[derive(Clone, Copy, Debug, PartialEq)]
pub(super) enum End {
    In,
    Out,
}

impl End {
    pub fn of(key: Key) -> Option<Self> {
        match key {
            Key::LoopIn => Some(Self::In),
            Key::LoopOut => Some(Self::Out),
            _ => None,
        }
    }
}

/// The end that is trimmed.
#[derive(Clone, Copy, Debug)]
pub(super) struct Trim {
    end: End,
    /// How far the hand on the wheel had turned, in radians.
    way: f32,
    /// When a hand last moved it, in milliseconds.
    at: f64,
}

impl Trim {
    pub fn new(end: End, now: f64) -> Self {
        Self {
            end,
            way: 0.0,
            at: now,
        }
    }

    pub fn is(&self, end: End) -> bool {
        self.end == end
    }

    /// Whether no hand has moved it for too long.
    pub fn idle(&self, now: f64) -> bool {
        now - self.at > IDLE
    }

    /// Whether the key of `end` is lit: that of the end it trims flashes,
    /// or stays lit when nothing may; the other is out.
    pub fn lights(&self, end: End, now: f64, still: bool) -> bool {
        let on = still || (((now - self.at) / FLASH) as u64).is_multiple_of(2);
        on && self.is(end)
    }

    /// The hand on the wheel has turned `way` since it landed, none if it
    /// left: how many seconds that moves the end on.
    pub fn turn(&mut self, way: Option<f32>) -> f32 {
        let was = core::mem::replace(&mut self.way, way.unwrap_or(0.0));
        way.map_or(0.0, |way| (way - was) / std::f32::consts::TAU * TURN)
    }

    /// Moves the end on by `seconds`, as the last of `presses` or after it.
    pub fn move_by(&mut self, seconds: f32, now: f64, presses: &mut super::Presses) {
        if seconds == 0.0 {
            return;
        }
        self.at = now;
        let end = f32::from(u8::from(self.end == End::Out));
        match presses.last_mut() {
            Some((deck::TRIM, data)) if data[1] == end => data[0] += seconds,
            _ => presses.push((deck::TRIM, vec![seconds, end])),
        }
    }
}
