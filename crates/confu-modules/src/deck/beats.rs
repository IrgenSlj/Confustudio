//! The take's own beats, which SYNC, QUANTIZE and the beat jumps read. The
//! host sends the bar lines the file brought with it; a take without them has
//! no beats.

use confu_assets::grid::{Line, bar, pace};

use super::playhead::fixed;

/// Its bar lines, a word at each offset from here on: what
/// `confu_assets::grid::Grid::steps` tells. A long list may come in runs, in
/// order.
pub const GRID: usize = 1024;

/// The lines a deck keeps: twenty minutes of four beats, 240 a minute. A
/// longer file goes on at the pace of the last bar kept.
const LINES: usize = 1_201;

#[derive(Default)]
pub(super) struct Beats {
    beat: f64,
    /// Never more than [`LINES`], for which [`Beats::roomy`] has room.
    lines: Vec<Line>,
    /// The ticks before each.
    before: Vec<u32>,
    /// The words taken in; none after one that made no sense.
    words: Option<usize>,
    /// The frame of the next line.
    frame: u32,
}

impl Beats {
    /// None yet, with room for all a deck keeps: made once, as the audio
    /// thread may not ask for memory.
    pub fn roomy() -> Self {
        Self {
            lines: Vec::with_capacity(LINES),
            before: Vec::with_capacity(LINES),
            ..Self::default()
        }
    }

    /// Takes in the words from the `from`th on that a host sent: whether they
    /// tell a tempo.
    pub fn write(&mut self, from: usize, words: &[f32]) -> bool {
        if from == 0 {
            (self.words, self.frame) = (Some(0), 0);
            self.lines.clear();
            self.before.clear();
        }
        let follows = self.words == Some(from);
        if !(follows && words.iter().all(|&word| self.take(word))) {
            self.words = None;
            self.lines.clear();
        }
        self.lines().is_some()
    }

    /// Takes in the next word: whether it makes sense.
    fn take(&mut self, word: f32) -> bool {
        let Some(at) = self.words else {
            return false;
        };
        self.words = Some(at + 1);
        match at {
            0 => self.beat = f64::from(word),
            1 => self.frame = word as u32,
            // The ticks of a bar: only the last line may have none.
            _ if at % 2 == 0 => {
                let last = self.lines.last().zip(self.before.last());
                let ticks = last.map_or(0, |(line, before)| before.saturating_add(line.ticks));
                if self.lines.len() < LINES {
                    self.before.push(ticks);
                    self.lines.push(Line {
                        frame: self.frame,
                        ticks: word as u32,
                    });
                }
            }
            // The frames it lasts.
            _ => {
                self.frame = self.frame.saturating_add(word as u32);
                return word >= 1.0 && self.lines.last().is_some_and(|line| line.ticks > 0);
            }
        }
        at > 0 || word >= 1.0
    }

    fn lines(&self) -> Option<&[Line]> {
        (self.lines.len() > 1).then_some(&self.lines)
    }

    /// The beat a place is on, counted from the first line, and the frames a
    /// beat lasts there.
    pub fn at(&self, head: u64) -> Option<(f64, f64)> {
        let lines = self.lines()?;
        let frame = head as f64 / fixed(1) as f64;
        let i = bar(lines, frame);
        let pace = pace(lines, i);
        let ticks = f64::from(self.before[i]) + (frame - f64::from(lines[i].frame)) / pace;
        Some((ticks / self.beat, pace * self.beat))
    }

    /// The frames from a place to that so many `beats` on.
    pub fn frames(&self, head: u64, beats: f64) -> Option<f64> {
        let lines = self.lines()?;
        let ticks = (self.at(head)?.0 + beats) * self.beat;
        let begun = (self.before).partition_point(|&before| f64::from(before) <= ticks);
        let ends = usize::from(lines[lines.len() - 1].ticks == 0);
        let i = begun.saturating_sub(1).min(lines.len() - 1 - ends);
        let past = (ticks - f64::from(self.before[i])) * pace(lines, i);
        let to = f64::from(lines[i].frame) + past;
        Some(to - head as f64 / fixed(1) as f64)
    }
}
