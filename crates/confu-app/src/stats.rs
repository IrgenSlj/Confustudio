//! The device's stats, for the stats sheet: the engine's load as its host
//! reports it, and how the interface keeps up. Only the device's own
//! figures are measured; a page cannot read the whole computer's load.

/// Samples a graph keeps: four seconds of a host reporting thirty times a
/// second, and two of a display drawing sixty.
pub const KEPT: usize = 120;

/// Frames apart, in milliseconds, past which the interface was resting,
/// not drawing late: a gap like that starts the next run of frames.
const RESTING_MS: f64 = 250.0;

/// The last [`KEPT`] samples, oldest first.
#[derive(Clone, Debug)]
pub struct Ring {
    values: [f32; KEPT],
    next: usize,
    len: usize,
}

impl Default for Ring {
    fn default() -> Self {
        Self {
            values: [0.0; KEPT],
            next: 0,
            len: 0,
        }
    }
}

impl Ring {
    /// Keeps `value`, letting the oldest go once full.
    pub fn push(&mut self, value: f32) {
        self.values[self.next] = value;
        self.next = (self.next + 1) % KEPT;
        self.len = (self.len + 1).min(KEPT);
    }

    /// The samples, oldest first.
    pub fn iter(&self) -> impl DoubleEndedIterator<Item = f32> + '_ {
        let start = (self.next + KEPT - self.len) % KEPT;
        (0..self.len).map(move |i| self.values[(start + i) % KEPT])
    }

    /// The mean of the newest `n`, or of all it holds if fewer.
    #[must_use]
    pub fn mean(&self, n: usize) -> Option<f32> {
        let n = n.min(self.len);
        let skip = self.len - n;
        (n > 0).then(|| self.iter().skip(skip).sum::<f32>() / n as f32)
    }

    /// Forgets every sample.
    pub fn clear(&mut self) {
        self.len = 0;
    }
}

/// What the stats sheet shows.
#[derive(Clone, Debug, Default)]
pub struct Stats {
    /// The engine's load, a sample a report.
    pub load: Ring,
    /// Milliseconds between the interface's frames while they run on.
    pub frames: Ring,
    /// Milliseconds the page spent running and painting a frame.
    pub work: Ring,
    /// When the last frame ran, in milliseconds.
    last_frame: Option<f64>,
    /// Milliseconds from a press to its sound, the newest [`PRESSES`].
    pub presses: Ring,
    /// Whether the presses are whole: false where the browser hides its
    /// output latency, so each is a floor.
    pub whole: bool,
}

/// The presses the stats read: enough to see the spread, few enough that
/// a change of headphones shows within a bar or two.
pub const PRESSES: usize = 8;

impl Stats {
    /// Takes the load from the engine's report.
    pub fn load(&mut self, load: f32) {
        if load.is_finite() {
            self.load.push(load.max(0.0));
        }
    }

    /// Takes a frame that ran at `now_ms`. Frames a rest apart start a new
    /// run, so a quiet interface never reads as a slow one.
    pub fn frame(&mut self, now_ms: f64) {
        if let Some(gap) = self.last_frame.map(|last| now_ms - last)
            && (0.0..RESTING_MS).contains(&gap)
        {
            self.frames.push(gap as f32);
        }
        self.last_frame = Some(now_ms);
    }

    /// Takes how long the page spent on the last frame.
    pub fn work(&mut self, ms: f32) {
        if ms.is_finite() && ms >= 0.0 {
            self.work.push(ms);
        }
    }

    /// Takes a press that sounded `ms` after it; one of another kind
    /// (whole, or a floor) starts afresh, since the two cannot be mixed.
    pub fn press(&mut self, ms: f32, whole: bool) {
        if !ms.is_finite() || ms < 0.0 {
            return;
        }
        if whole != self.whole {
            self.presses.clear();
            self.whole = whole;
        }
        self.presses.push(ms);
    }

    /// The newest presses' mean, fastest and slowest, in milliseconds.
    #[must_use]
    pub fn pressed(&self) -> Option<(f32, f32, f32)> {
        let mean = self.presses.mean(PRESSES)?;
        let skip = self.presses.iter().count().saturating_sub(PRESSES);
        let (low, high) = self
            .presses
            .iter()
            .skip(skip)
            .fold((f32::INFINITY, f32::NEG_INFINITY), |(low, high), v| {
                (low.min(v), high.max(v))
            });
        Some((mean, low, high))
    }

    /// Frames a second over the newest second's worth of frames.
    #[must_use]
    pub fn fps(&self) -> Option<f32> {
        let mean = self.frames.mean(60)?;
        (mean > 0.0).then(|| 1000.0 / mean)
    }

    /// Starts the interface's figures afresh, as the sheet opens.
    pub fn restart(&mut self) {
        self.frames.clear();
        self.work.clear();
        self.last_frame = None;
    }
}

/// Bytes the interface's memory holds, where it can tell.
#[must_use]
pub fn memory() -> Option<usize> {
    #[cfg(target_arch = "wasm32")]
    {
        Some(core::arch::wasm32::memory_size::<0>() * 65_536)
    }
    #[cfg(not(target_arch = "wasm32"))]
    {
        None
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn stats_presses_read_the_newest_and_a_floor_starts_afresh() {
        let mut stats = Stats::default();
        assert_eq!(stats.pressed(), None);
        for ms in [100.0, 100.0, 40.0, 30.0, 35.0, 44.0, 38.0, 41.0, 36.0, 32.0] {
            stats.press(ms, true);
        }
        stats.press(f32::NAN, true);
        let (mean, low, high) = stats.pressed().expect("presses");
        assert_eq!((low, high), (30.0, 44.0), "the two oldest are gone");
        assert!((mean - 37.0).abs() < 1e-4, "{mean}");
        stats.press(8.0, false);
        assert_eq!(stats.pressed(), Some((8.0, 8.0, 8.0)));
        assert!(!stats.whole);
    }

    #[test]
    fn stats_ring_keeps_the_newest_oldest_first() {
        let mut ring = Ring::default();
        assert_eq!(ring.iter().last(), None);
        assert_eq!(ring.mean(4), None);
        for v in 0..KEPT + 3 {
            ring.push(v as f32);
        }
        assert_eq!(ring.iter().count(), KEPT);
        let kept: Vec<f32> = ring.iter().collect();
        assert_eq!(kept.first(), Some(&3.0));
        assert_eq!(ring.iter().last(), Some((KEPT + 2) as f32));
        assert_eq!(ring.mean(2), Some((KEPT + 1) as f32 + 0.5));
        ring.clear();
        assert_eq!(ring.iter().count(), 0);
    }

    #[test]
    fn stats_count_frames_only_while_they_run_on() {
        let mut stats = Stats::default();
        for i in 0..10 {
            stats.frame(f64::from(i) * 1000.0 / 60.0);
        }
        // A rest, then frames again: the rest is no slow frame.
        stats.frame(5_000.0);
        stats.frame(5_000.0 + 1000.0 / 60.0);
        assert_eq!(stats.frames.iter().count(), 10);
        let fps = stats.fps().unwrap();
        assert!((fps - 60.0).abs() < 0.01, "{fps}");
        stats.restart();
        assert_eq!(stats.fps(), None);
    }

    #[test]
    fn stats_keep_the_engines_load_a_report() {
        let mut stats = Stats::default();
        stats.load(0.25);
        stats.load(f32::NAN);
        stats.load(0.5);
        assert_eq!(stats.load.iter().collect::<Vec<_>>(), [0.25, 0.5]);
        stats.work(f32::NAN);
        stats.work(1.5);
        assert_eq!(stats.work.iter().last(), Some(1.5));
        assert_eq!(stats.work.iter().count(), 1);
    }
}
