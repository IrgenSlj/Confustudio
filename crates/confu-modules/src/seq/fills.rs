//! The fills a pattern plays by itself: the steps FILL was held over in a
//! take, over the loop of the pattern's longest track; and those a song's
//! rows play over them.

use super::{SONG_FILLS, STEPS};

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

/// Where the song's rows change FILL, in order.
#[derive(Clone, Copy, Debug)]
pub(super) struct SongFills {
    /// The row, the sixteenth of it, and the state from there on.
    changes: [(u8, f32, State); SONG_FILLS],
    count: usize,
}

#[derive(Clone, Copy, Debug)]
enum State {
    Off,
    On,
    Pattern,
}

impl Default for SongFills {
    fn default() -> Self {
        Self {
            changes: [(0, 0.0, State::Off); SONG_FILLS],
            count: 0,
        }
    }
}

impl SongFills {
    pub fn is_empty(&self) -> bool {
        self.count == 0
    }

    /// Reads `[row, sixteenth, state, ...]`; too many are refused.
    pub fn write(&mut self, data: &[f32]) -> bool {
        let changes = data.chunks_exact(3);
        if changes.len() > SONG_FILLS {
            return false;
        }
        self.count = changes.len();
        for (to, change) in self.changes.iter_mut().zip(changes) {
            let state = match change[2] as i32 {
                0 => State::Off,
                1 => State::On,
                _ => State::Pattern,
            };
            *to = (change[0] as u8, change[1], state);
        }
        true
    }

    /// Whether `row` holds FILL `at` sixteenths in; none as its pattern does.
    /// What a row says first counts from its start.
    pub fn at(&self, row: usize, at: f32) -> Option<bool> {
        let mut row = (self.changes[..self.count].iter())
            .filter(|c| usize::from(c.0) == row)
            .peekable();
        let first = row.peek()?.2;
        match row.take_while(|c| c.1 <= at).last().map_or(first, |c| c.2) {
            State::Off => Some(false),
            State::On => Some(true),
            State::Pattern => None,
        }
    }
}
