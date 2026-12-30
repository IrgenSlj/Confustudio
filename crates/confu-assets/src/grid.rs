//! Where the bars of a take begin, as the groovebox that made it knew them.
//! A WAV keeps them in a chunk of our own, [`CHUNK`]: the ticks of a beat,
//! then each bar line's frame and the ticks its bar lasts, 0 for a line that
//! only ends the last one. All words are little-endian `u32`s.

use alloc::vec::Vec;

/// The chunk's name in a WAV.
pub const CHUNK: [u8; 4] = *b"bars";

/// A bar line.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub struct Line {
    /// The frame its first sound is at.
    pub frame: u32,
    /// Ticks to the next line; 0 when the take ends on this one.
    pub ticks: u32,
}

/// A take's bar lines: two or more, so that its tempo is known.
#[derive(Clone, Debug, PartialEq, Eq)]
pub struct Grid {
    /// Ticks of a beat, a quarter note.
    beat: u32,
    lines: Vec<Line>,
}

/// The bar of `lines` that plays at `frame`; the first before it, the last
/// after.
#[must_use]
pub fn bar(lines: &[Line], frame: f64) -> usize {
    let begun = lines.partition_point(|l| f64::from(l.frame) <= frame);
    let ends = lines.last().is_some_and(|line| line.ticks == 0);
    let last = lines.len() - 1 - usize::from(ends);
    begun.saturating_sub(1).min(last)
}

/// Frames of a tick in bar `i` of two `lines` or more; one without an end
/// goes on as the last that had one.
#[must_use]
pub fn pace(lines: &[Line], i: usize) -> f64 {
    let i = i.min(lines.len() - 2);
    let [from, to] = [lines[i], lines[i + 1]];
    f64::from(to.frame - from.frame) / f64::from(from.ticks)
}

impl Grid {
    /// The grid of `lines` in ascending order, `beat` ticks a beat; none when
    /// they tell no tempo.
    #[must_use]
    pub fn new(beat: u32, lines: Vec<Line>) -> Option<Self> {
        let ascend = lines.windows(2).all(|w| w[0].frame < w[1].frame);
        let (_, bars) = lines.split_last()?;
        let last = bars.iter().all(|line| line.ticks > 0) && !bars.is_empty();
        (beat > 0 && ascend && last).then_some(Self { beat, lines })
    }

    /// The ticks of a beat, then each line's frame and ticks.
    pub fn words(&self) -> impl Iterator<Item = u32> + '_ {
        let lines = self.lines.iter().flat_map(|l| [l.frame, l.ticks]);
        core::iter::once(self.beat).chain(lines)
    }

    /// The ticks of a beat and the first line's frame, then of each bar its
    /// ticks and the frames it lasts: small enough for a float to be exact.
    pub fn steps(&self) -> impl Iterator<Item = u32> + '_ {
        let lengths = (self.lines.windows(2)).map(|w| Some(w[1].frame - w[0].frame));
        let bars = self.lines.iter().zip(lengths.chain([None]));
        let bars = bars.flat_map(|(line, length)| [Some(line.ticks), length]);
        [self.beat, self.lines[0].frame]
            .into_iter()
            .chain(bars.flatten())
    }

    /// What the chunk holds.
    #[must_use]
    pub fn bytes(&self) -> Vec<u8> {
        self.words().flat_map(u32::to_le_bytes).collect()
    }

    /// The grid the chunk's `bytes` hold.
    #[must_use]
    pub fn parse(bytes: &[u8]) -> Option<Self> {
        let (words, rest) = bytes.as_chunks();
        let mut words = words.iter().copied().map(u32::from_le_bytes);
        let beat = words.next()?;
        let mut lines = Vec::with_capacity(words.len() / 2);
        while let Some(frame) = words.next() {
            let ticks = words.next()?;
            lines.push(Line { frame, ticks });
        }
        Self::new(beat, lines).filter(|_| rest.is_empty())
    }

    /// The grid `file`, a WAV, brings.
    #[must_use]
    pub fn of_wav(file: &[u8]) -> Option<Self> {
        Self::parse(crate::Wave::read(file).ok()?.bars?)
    }

    /// Frames of a beat at `frame`.
    #[must_use]
    pub fn beat(&self, frame: f64) -> f64 {
        pace(&self.lines, bar(&self.lines, frame)) * f64::from(self.beat)
    }

    /// The frames bars begin at. The last line only ends the last bar.
    pub fn bars(&self) -> impl Iterator<Item = u32> + '_ {
        let bars = self.lines.iter().filter(|line| line.ticks > 0);
        bars.map(|line| line.frame)
    }

    /// The beats from `from` up to `to`, in frames, and the number of the bar
    /// each begins, from 1.
    pub fn beats(&self, from: f64, to: f64) -> impl Iterator<Item = (f64, Option<usize>)> + '_ {
        let bars = bar(&self.lines, from)..=bar(&self.lines, to);
        bars.flat_map(|i| {
            let Line { frame, ticks } = self.lines[i];
            let pace = pace(&self.lines, i);
            let beats = (0..ticks).step_by(self.beat as usize);
            beats.map(move |tick| {
                let at = f64::from(frame) + f64::from(tick) * pace;
                (at, (tick == 0).then_some(i + 1))
            })
        })
        .filter(move |(at, _)| (from..to).contains(at))
    }
}

#[cfg(test)]
mod tests {
    use alloc::vec;

    use super::*;

    fn lines(lines: &[(u32, u32)]) -> Vec<Line> {
        (lines.iter().map(|&(frame, ticks)| Line { frame, ticks })).collect()
    }

    /// Two bars of four beats, then one of three, twice as fast.
    fn grid() -> Grid {
        Grid::new(960, lines(&[(0, 3840), (400, 3840), (800, 2880), (950, 0)])).unwrap()
    }

    #[test]
    fn studio_take_tempo_a_bar_tells_its_beat() {
        let grid = grid();
        assert_eq!(
            [0.0, 799.0, 800.0].map(|at| grid.beat(at)),
            [100.0, 100.0, 50.0]
        );
        assert_eq!([-5.0, 5_000.0].map(|at| grid.beat(at)), [100.0, 50.0]);
        let beats: Vec<_> = grid.beats(650.0, 900.0).collect();
        assert_eq!(beats, [(700.0, None), (800.0, Some(3)), (850.0, None)]);
        // A bar that was cut goes on as the one before it.
        let cut = Grid::new(960, lines(&[(0, 3840), (400, 3840)])).unwrap();
        assert_eq!(cut.beat(500.0), 100.0);
        assert_eq!(cut.beats(401.0, 650.0).count(), 2);
        let steps: Vec<_> = grid.steps().collect();
        assert_eq!(steps, [960, 0, 3840, 400, 3840, 400, 2880, 150, 0]);
    }

    #[test]
    fn studio_take_tempo_reads_back_exactly_and_nonsense_does_not() {
        let bytes = grid().bytes();
        assert_eq!(Grid::parse(&bytes), Some(grid()));
        assert_eq!(Grid::parse(&bytes[..bytes.len() - 1]), None);
        assert_eq!(Grid::parse(&bytes[..bytes.len() - 4]), None);
        assert_eq!(Grid::parse(&[]), None);
        let bad: [&[(u32, u32)]; 4] = [&[(0, 960)], &[(0, 0), (9, 0)], &[(9, 960), (9, 0)], &[]];
        assert!(bad.iter().all(|l| Grid::new(960, lines(l)).is_none()));
        assert!(Grid::new(0, vec![]).is_none());
    }
}
