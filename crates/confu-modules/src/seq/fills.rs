//! The fills a pattern plays by itself: the steps FILL was held over in a
//! take, over the loop of the pattern's longest track.

use super::STEPS;

/// The steps of one pattern's loop that play as if FILL were held.
#[derive(Clone, Copy, Debug, Default)]
pub(super) struct Fills {
    /// Steps the loop has; 0 without fills.
    pub steps: u8,
    held: u64,
}

impl Fills {
    /// Reads `[steps in the loop, each step held...]`; anything else is none.
    pub fn decode(data: &[f32]) -> Self {
        let within = |v: f32| (0.0..STEPS as f32).contains(&v);
        let [steps, held @ ..] = data else {
            return Self::default();
        };
        if !within(*steps - 1.0) {
            return Self::default();
        }
        let held = held.iter().filter(|&&v| within(v));
        Self {
            steps: *steps as u8,
            held: held.fold(0, |all, &v| all | 1 << v as u32),
        }
    }

    /// Whether the step `since` the loop began is held.
    pub fn at(self, since: u64) -> bool {
        self.steps > 0 && self.held >> (since % u64::from(self.steps)) & 1 == 1
    }
}
