//! The take's own beats, which SYNC and QUANTIZE read. The host sends the
//! bar lines the file brought with it; a take without them has no beats.

use confu_assets::grid::{Line, bar, pace};

use super::playhead::fixed;

/// Its bar lines: `[ticks a beat, frame, ticks, frame, ticks…]`, as
/// `confu_assets::grid` keeps them.
pub const GRID: usize = 11;

/// The lines a deck keeps: a take has 64 bars at most, and a last line. A
/// longer file goes on at the pace of the last bar kept.
const LINES: usize = 65;

pub(super) struct Beats {
    beat: f64,
    lines: [Line; LINES],
    count: usize,
}

impl Default for Beats {
    fn default() -> Self {
        Self {
            beat: 0.0,
            lines: [Line { frame: 0, ticks: 0 }; LINES],
            count: 0,
        }
    }
}

impl Beats {
    /// Takes in the lines a host sent: whether they tell a tempo.
    pub fn write(&mut self, words: &[f32]) -> bool {
        self.count = 0;
        let Some((&beat, lines)) = words.split_first() else {
            return false;
        };
        let (lines, _) = lines.as_chunks();
        for (to, &[frame, ticks]) in self.lines.iter_mut().zip(lines) {
            *to = Line {
                frame: frame as u32,
                ticks: ticks as u32,
            };
        }
        let count = lines.len().min(LINES);
        let kept = &self.lines[..count];
        let steps = |w: &[Line]| w[0].frame < w[1].frame && w[0].ticks > 0;
        if beat < 1.0 || count < 2 || !kept.windows(2).all(steps) {
            return false;
        }
        (self.beat, self.count) = (f64::from(beat), count);
        true
    }

    fn lines(&self) -> Option<&[Line]> {
        (self.count > 0).then(|| &self.lines[..self.count])
    }

    /// The beat a place is on, counted from the first line, and the frames a
    /// beat lasts there.
    pub fn at(&self, head: u64) -> Option<(f64, f64)> {
        let lines = self.lines()?;
        let frame = head as f64 / fixed(1) as f64;
        let i = bar(lines, frame);
        let pace = pace(lines, i);
        let before: u32 = lines[..i].iter().map(|line| line.ticks).sum();
        let ticks = f64::from(before) + (frame - f64::from(lines[i].frame)) / pace;
        Some((ticks / self.beat, pace * self.beat))
    }
}
