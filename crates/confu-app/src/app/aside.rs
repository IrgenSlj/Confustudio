//! The bench's keys step aside: zoomed in they lie over the device, so
//! they go while a finger plays the pads.

use confu_surface::{Phase, Touch};

/// How long after the last finger lifts they come back, in milliseconds:
/// longer than the gap between two hits.
const BACK_MS: f64 = 1000.0;

/// The fingers that landed on the pads, and when the last one lifted.
#[derive(Debug, Default)]
pub(super) struct Aside {
    on: Vec<u64>,
    lifted: Option<f64>,
}

impl Aside {
    /// Follows `touch`; `pads` tells whether it lands on a pad.
    pub(super) fn follow(&mut self, touch: Touch, pads: bool, now_ms: f64) {
        match touch.phase {
            Phase::Down if pads => self.on.push(touch.contact),
            Phase::Down | Phase::Move => {}
            Phase::Up | Phase::Cancel => {
                let before = self.on.len();
                self.on.retain(|&c| c != touch.contact);
                if self.on.len() < before {
                    self.lifted = Some(now_ms);
                }
            }
        }
    }

    /// How long until the keys come back, in milliseconds; endless while a
    /// finger holds, none while they are there.
    pub(super) fn left(&self, now_ms: f64) -> Option<f64> {
        if !self.on.is_empty() {
            return Some(f64::INFINITY);
        }
        (self.lifted.map(|at| at + BACK_MS - now_ms)).filter(|&left| left > 0.0)
    }
}
