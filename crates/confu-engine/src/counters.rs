//! Counters (G3): what went wrong and how often, for a debug panel and
//! telemetry.
//!
//! The engine counts what only it sees ([`Counters`]). The host counts what
//! only it sees ([`HostCounters`]): how long each block took to render
//! ([`LoadHistogram`]) and how long each whole callback took, the device's
//! underruns and the frames it played without audio. Every count only rises, so a reader shows the change between two
//! reads and never misses one. Nothing here allocates, so a host records on
//! the audio thread.

use crate::load::{TIMER_ERROR, Timed};

/// The engine's counts since it was made ([`Engine::counters`]).
///
/// [`Engine::counters`]: crate::Engine::counters
#[derive(Clone, Copy, Debug, Default, PartialEq, Eq)]
pub struct Counters {
    /// Frames rendered.
    pub frames: u64,
    /// Live events stamped with a frame already rendered: they played at
    /// the start of the next block instead.
    pub late_events: u64,
    /// Events lost to full per-block queues.
    pub dropped_events: u64,
    /// MIDI messages for host ports that missed their frame.
    pub dropped_midi: u64,
    /// Note starts from host MIDI ports lost to a full table.
    pub lost_midi: u64,
    /// Times the guard silenced a slot (wrapping).
    pub trips: u32,
}

/// Bins in a [`LoadHistogram`]: twenty of 5 % up to the whole budget, then 100–150 %,
/// 150–200 % and 200–400 %.
pub const LOAD_BINS: usize = 23;

/// The first [`LoadHistogram`] bin at or past the whole budget.
const OVER: usize = 20;

/// The upper edge of each [`LoadHistogram`] bin, as a share of the budget; the last
/// is open, and closed in practice by [`TIMER_ERROR`].
pub const LOAD_EDGES: [f32; LOAD_BINS] = [
    0.05,
    0.10,
    0.15,
    0.20,
    0.25,
    0.30,
    0.35,
    0.40,
    0.45,
    0.50,
    0.55,
    0.60,
    0.65,
    0.70,
    0.75,
    0.80,
    0.85,
    0.90,
    0.95,
    1.0,
    1.5,
    2.0,
    f32::INFINITY,
];

/// How long blocks took to render, each as a share of the time it plays
/// for: 1.0 is the whole budget, and a block at or past it risked an
/// underrun. A host measures around `process` with its own clock; one on a
/// coarse clock records windows of blocks
/// ([`Timing`](crate::load::Timing)) instead.
#[derive(Clone, Copy, Debug, PartialEq)]
pub struct LoadHistogram {
    bins: [u64; LOAD_BINS],
    worst: f32,
    timer_errors: u64,
}

impl Default for LoadHistogram {
    fn default() -> Self {
        Self {
            bins: [0; LOAD_BINS],
            worst: 0.0,
            timer_errors: 0,
        }
    }
}

impl LoadHistogram {
    /// Records one block that took `seconds` to render `frames` at
    /// `sample_rate`. An empty block is not a block and is ignored.
    pub fn record(&mut self, seconds: f64, frames: usize, sample_rate: f32) {
        if frames == 0 || sample_rate.partial_cmp(&0.0) != Some(core::cmp::Ordering::Greater) {
            return;
        }
        let share = seconds * f64::from(sample_rate) / frames as f64;
        self.record_share(share as f32);
    }

    /// Records what [`Timing::block`](crate::load::Timing::block) gave: a window's share, or a timer
    /// error.
    pub fn record_timed(&mut self, timed: Timed) {
        match timed {
            Timed::Waiting => {}
            Timed::Window { elapsed, period } => self.record_share(elapsed / period),
            Timed::TimerError => self.timer_errors = self.timer_errors.saturating_add(1),
        }
    }

    /// Records one block that used `share` of its budget. A negative or
    /// NaN share (a clock that stepped back) counts as none; one over
    /// [`TIMER_ERROR`] counts only as a timer error.
    pub fn record_share(&mut self, share: f32) {
        let share = if share >= 0.0 { share } else { 0.0 };
        if share > TIMER_ERROR {
            self.timer_errors = self.timer_errors.saturating_add(1);
            return;
        }
        let bin = LOAD_EDGES
            .iter()
            .position(|&edge| share < edge)
            .unwrap_or(LOAD_BINS - 1);
        self.bins[bin] = self.bins[bin].saturating_add(1);
        self.worst = self.worst.max(share);
    }

    /// Blocks recorded.
    #[must_use]
    pub fn blocks(&self) -> u64 {
        self.bins.iter().fold(0, |sum, &n| sum.saturating_add(n))
    }

    /// Blocks that used their whole budget or more.
    #[must_use]
    pub fn over(&self) -> u64 {
        self.bins[OVER..]
            .iter()
            .fold(0, |sum, &n| sum.saturating_add(n))
    }

    /// The longest block, as a share of its budget.
    #[must_use]
    pub fn worst(&self) -> f32 {
        self.worst
    }

    /// Blocks measured past [`TIMER_ERROR`], left out of every other count.
    #[must_use]
    pub fn timer_errors(&self) -> u64 {
        self.timer_errors
    }

    /// The count in each bin ([`LOAD_EDGES`]).
    #[must_use]
    pub fn bins(&self) -> &[u64; LOAD_BINS] {
        &self.bins
    }

    /// A share at least `q` (0–1) of the blocks stayed under: the upper
    /// edge of the bin that holds the quantile, or the worst block when
    /// that bin is the open one. 0 with no blocks.
    #[must_use]
    pub fn quantile(&self, q: f64) -> f32 {
        let blocks = self.blocks();
        if blocks == 0 {
            return 0.0;
        }
        // The rank of the quantile block, counted from 1.
        let rank = ((q.clamp(0.0, 1.0) * blocks as f64).ceil() as u64).max(1);
        let mut seen = 0u64;
        for (bin, &n) in self.bins.iter().enumerate() {
            seen += n;
            if seen >= rank {
                return LOAD_EDGES[bin].min(self.worst);
            }
        }
        self.worst
    }
}

/// The host's counts since its engine started.
#[derive(Clone, Copy, Debug, Default, PartialEq)]
pub struct HostCounters {
    /// Render time per block.
    pub load: LoadHistogram,
    /// Time per whole callback: edits applied, the load staged, the blocks
    /// rendered and collected, the status sent. A callback that renders
    /// in time can still overrun here.
    pub callback: LoadHistogram,
    /// Times the device ran out of audio, as the platform reports them.
    pub xruns: u64,
    /// Frames the device played without the engine's audio: underruns,
    /// and blocks the host skipped or cut short.
    pub dropped_frames: u64,
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn pattern_g3_load_bins_each_block_by_its_share_of_the_budget() {
        let mut load = LoadHistogram::default();
        // 128 frames at 48 kHz play for 2.667 ms.
        load.record(0.000_9, 128, 48_000.0); // 33.75 %
        load.record(0.002_6, 128, 48_000.0); // 97.5 %
        load.record(0.002_7, 128, 48_000.0); // 101 %
        load.record(0.010, 128, 48_000.0); // 375 %
        let mut want = [0; LOAD_BINS];
        want[6] = 1;
        want[19] = 1;
        want[20] = 1;
        want[22] = 1;
        assert_eq!(load.bins(), &want);
        assert_eq!(load.blocks(), 4);
        assert_eq!(load.over(), 2);
        assert!((load.worst() - 3.75).abs() < 1e-5);

        // Edges belong to the bin above them.
        let mut edges = LoadHistogram::default();
        for share in [0.0, 0.05, 1.0, 1.5, 2.0, TIMER_ERROR] {
            edges.record_share(share);
        }
        let mut want = [0; LOAD_BINS];
        want[0] = 1;
        want[1] = 1;
        want[20] = 1;
        want[21] = 1;
        want[22] = 2;
        assert_eq!(edges.bins(), &want);
        assert_eq!(edges.timer_errors(), 0);
    }

    #[test]
    fn pattern_g3_a_block_past_four_budgets_is_a_timer_error() {
        let mut load = LoadHistogram::default();
        load.record_share(0.5);
        load.record(0.0107, 128, 48_000.0); // 401 %
        load.record_share(f32::INFINITY);
        assert_eq!(load.timer_errors(), 2);
        assert_eq!((load.blocks(), load.over(), load.worst()), (1, 0, 0.5));
        assert_eq!(load.quantile(1.0), 0.5);
    }

    #[test]
    fn pattern_g3_nothing_odd_is_counted_as_load() {
        let mut load = LoadHistogram::default();
        load.record(0.001, 0, 48_000.0);
        load.record(0.001, 128, 0.0);
        load.record(0.001, 128, f32::NAN);
        assert_eq!(load.blocks(), 0);
        assert_eq!(load.quantile(0.5), 0.0);
        // A clock that stepped back reads as no load, never as a negative.
        load.record(-0.001, 128, 48_000.0);
        load.record_share(f32::NAN);
        assert_eq!(load.bins()[0], 2);
        assert_eq!(load.worst(), 0.0);
    }

    #[test]
    fn pattern_g3_quantiles_read_the_bin_edges() {
        let mut load = LoadHistogram::default();
        for _ in 0..98 {
            load.record_share(0.12);
        }
        load.record_share(0.62);
        load.record_share(2.5);
        assert_eq!(load.quantile(0.0), 0.15);
        assert_eq!(load.quantile(0.5), 0.15);
        assert_eq!(load.quantile(0.98), 0.15);
        assert_eq!(load.quantile(0.99), 0.65);
        // The open bin reads as the worst block.
        assert_eq!(load.quantile(1.0), 2.5);
        // A bin's edge never reads past the worst block in it.
        let mut one = LoadHistogram::default();
        one.record_share(0.51);
        assert_eq!(one.quantile(1.0), 0.51);
    }
}
