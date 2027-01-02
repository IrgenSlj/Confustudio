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

    /// What 95 in 100 of the samples stay at or under.
    #[must_use]
    pub fn p95(&self) -> Option<f32> {
        let mut sorted = self.values;
        let held = sorted.get_mut(..self.len)?;
        held.sort_unstable_by(f32::total_cmp);
        held.get((self.len * 95).div_ceil(100).checked_sub(1)?)
            .copied()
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
    /// Whether the presses are floors ([`Timing::floor`]).
    floor: bool,
}

/// What the page says of one press and its sound, on the browser's own
/// clocks. A figure the browser does not give is not a number.
#[derive(Clone, Copy, Debug, PartialEq)]
pub struct Timing {
    /// The event's time stamp, in milliseconds.
    pub pressed: f64,
    /// The context's frame that plays the press.
    pub frame: f64,
    /// The context's frames a second.
    pub rate: f64,
    /// The context's time now leaving for the device, in seconds.
    pub context: f64,
    /// When that was, in milliseconds on the clock of `pressed`; 0 until
    /// the audio runs.
    pub performance: f64,
    /// The delay the browser reports for its output, in seconds.
    pub latency: f64,
}

impl Timing {
    /// Milliseconds from the press to when its frame leaves the device;
    /// none where the browser cannot say.
    #[must_use]
    pub fn ms(&self) -> Option<f32> {
        let leaves = self.performance + (self.frame / self.rate - self.context) * 1000.0;
        let ms = (leaves - self.pressed) as f32;
        (self.performance > 0.0 && ms.is_finite() && ms >= 0.0).then_some(ms)
    }

    /// Whether that is the least it takes: a browser that does not report
    /// its output's delay times only to its own output, and the device's
    /// (wireless headphones above all) comes on top.
    #[must_use]
    pub fn floor(&self) -> bool {
        !self.latency.is_finite()
    }
}

/// The newest presses, in milliseconds.
#[derive(Clone, Copy, Debug, PartialEq)]
pub struct Pressed {
    /// Their mean.
    pub mean: f32,
    /// The fastest.
    pub low: f32,
    /// The slowest.
    pub high: f32,
    /// Whether they are the least it takes.
    pub floor: bool,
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

    /// Takes a press; one of another kind (whole, or a floor) starts
    /// afresh, since the two cannot be mixed.
    pub fn press(&mut self, timing: &Timing) {
        let Some(ms) = timing.ms() else { return };
        if timing.floor() != self.floor {
            self.presses.clear();
            self.floor = timing.floor();
        }
        self.presses.push(ms);
    }

    /// The newest [`PRESSES`], once there is one.
    #[must_use]
    pub fn pressed(&self) -> Option<Pressed> {
        let mean = self.presses.mean(PRESSES)?;
        let skip = self.presses.iter().count().saturating_sub(PRESSES);
        let (low, high) = self
            .presses
            .iter()
            .skip(skip)
            .fold((f32::INFINITY, f32::NEG_INFINITY), |(low, high), v| {
                (low.min(v), high.max(v))
            });
        Some(Pressed {
            mean,
            low,
            high,
            floor: self.floor,
        })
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

    /// A press at 990 ms whose sound, at half a second of the context's
    /// time, leaves `ms` after it, by a browser that reports its output's
    /// delay.
    fn timed(ms: f64) -> Timing {
        Timing {
            pressed: 990.0,
            frame: 24_000.0,
            rate: 48_000.0,
            context: 0.25,
            performance: 990.0 + ms - 250.0,
            latency: 0.012,
        }
    }

    #[test]
    fn audio_host_press_to_sound_in_rust() {
        let mut stats = Stats::default();
        assert_eq!(stats.pressed(), None);
        for ms in [100.0, 100.0, 40.0, 30.0, 35.0, 44.0, 38.0, 41.0, 36.0, 32.0] {
            stats.press(&timed(ms));
        }
        // What cannot be timed is let go: a browser without the clocks, a
        // context that has not run yet, a sound before its press.
        let bare = Timing {
            context: f64::NAN,
            performance: f64::NAN,
            ..timed(5.0)
        };
        let waiting = Timing {
            context: 0.0,
            performance: 0.0,
            pressed: 0.0,
            ..timed(5.0)
        };
        for timing in [bare, waiting, timed(-3.0)] {
            assert_eq!(timing.ms(), None, "{timing:?}");
            stats.press(&timing);
        }
        let of = |low, high, mean, floor| Pressed {
            mean,
            low,
            high,
            floor,
        };
        // The two oldest are gone.
        assert_eq!(stats.pressed(), Some(of(30.0, 44.0, 37.0, false)));
        // Without the output's delay the same times are the least it takes,
        // and the two kinds never mix.
        let hidden = |ms| Timing {
            latency: f64::NAN,
            ..timed(ms)
        };
        stats.press(&hidden(8.0));
        assert_eq!(stats.pressed(), Some(of(8.0, 8.0, 8.0, true)));
        stats.press(&hidden(0.0));
        assert_eq!(stats.pressed(), Some(of(0.0, 8.0, 4.0, true)));
        let say = |stats: &Stats| crate::card::pressed(&stats.pressed().expect("presses"));
        assert_eq!(
            say(&stats),
            "Press to sound: at least 4 ms. This browser hides its output delay; \
             wireless headphones add more."
        );
        stats.press(&timed(20.0));
        assert_eq!(say(&stats), "Press to sound: 20 ms.");
        assert_eq!(stats.pressed(), Some(of(20.0, 20.0, 20.0, false)));
    }

    #[test]
    fn stats_ring_keeps_the_newest_oldest_first() {
        let mut ring = Ring::default();
        assert_eq!(ring.iter().last(), None);
        assert_eq!((ring.mean(4), ring.p95()), (None, None));
        for v in 0..KEPT + 3 {
            ring.push(v as f32);
        }
        assert_eq!(ring.iter().count(), KEPT);
        let kept: Vec<f32> = ring.iter().collect();
        assert_eq!(kept.first(), Some(&3.0));
        assert_eq!(ring.iter().last(), Some((KEPT + 2) as f32));
        assert_eq!(ring.mean(2), Some((KEPT + 1) as f32 + 0.5));
        // 3 to 122: 114 of the 120 are at most 116.
        assert_eq!(ring.p95(), Some(116.0));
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
