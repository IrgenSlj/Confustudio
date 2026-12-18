//! DSP load and the overload policy (B10).
//!
//! Load is a block's processing time over its period: 1.0 spends the whole
//! period, which drops out. [`Load`] rises at once and falls toward the
//! present load with a 5 s time constant, so a spike stays readable; its
//! steady load is the mean over about the last 2 s, which a spike moves
//! little, so the two together say what plays and what peaked. A time
//! over four periods is a timer error (the thread was descheduled outside
//! the engine, the device paused) and is ignored. A host that learns of
//! dropouts only afterwards (a browser's playback statistics) reports each
//! as [`Load::underrun`], a full load.
//!
//! A host whose clock steps coarsely (a browser's audio worklet mostly has
//! only the date clock, in whole milliseconds or coarser, against a 2.7 ms
//! block) times its blocks through [`Timing`], which sums them into windows
//! long enough for the clock to resolve.
//!
//! [`Overload`] turns the load into a [`Step`] that the host hands to
//! [`Engine::set_step`](crate::Engine::set_step). Resting modules sleep at
//! every step (B11). A step is a pure function of the loads observed, and a
//! render never observes any, so offline output never depends on time.

use confu_dsp::math;

/// Seconds for the load to fall 1/e of the way to the present load.
const FALL_SECONDS: f32 = 5.0;
/// Seconds the steady load averages over: its time constant either way.
const STEADY_SECONDS: f32 = 2.0;
/// Times past this many periods are timer errors.
pub const TIMER_ERROR: f32 = 4.0;
/// The spread a [`Timing`] window allows its load: one standard deviation
/// of the clock's rounding, as a share of the period. Eight of these fit
/// between [`LOW`] and [`HIGH`].
const SPREAD: f32 = 0.05;
/// Load at which the engine gives up the next thing.
pub const HIGH: f32 = 0.9;
/// Load below which it takes the last one back.
pub const LOW: f32 = 0.5;
/// Seconds a step holds before the next one up, so the relief it brings
/// shows in the load first.
pub const SETTLE_SECONDS: f32 = 1.0;
/// Seconds a step holds before one back down.
pub const RECOVER_SECONDS: f32 = 10.0;

/// The DSP load meter.
#[derive(Clone, Copy, Debug, Default, PartialEq)]
pub struct Load {
    value: f32,
    steady: f32,
}

impl Load {
    /// One block took `elapsed` seconds of a `period` (its frames over the
    /// sample rate).
    pub fn observe(&mut self, elapsed: f32, period: f32) {
        if !(period > 0.0 && elapsed >= 0.0 && elapsed <= TIMER_ERROR * period) {
            return;
        }
        let now = elapsed / period;
        let keep = math::exp(-period / STEADY_SECONDS);
        self.steady = now + (self.steady - now) * keep;
        self.value = if now >= self.value {
            now
        } else {
            let keep = math::exp(-period / FALL_SECONDS);
            now + (self.value - now) * keep
        };
    }

    /// The device dropped out: a full load.
    pub fn underrun(&mut self) {
        self.value = self.value.max(1.0);
    }

    /// The load: 1.0 spends the whole period.
    pub fn value(&self) -> f32 {
        self.value
    }

    /// The steady load: the mean of about the last 2 s, rising and falling
    /// alike.
    pub fn steady(&self) -> f32 {
        self.steady
    }
}

/// Sums blocks timed on a coarse clock into windows that clock resolves.
///
/// A clock that steps every `q` seconds reads a block as a whole number of
/// steps: right on average (where the block starts between two steps is
/// arbitrary) but off by up to `q / 2` in deviation. Over `n` blocks of
/// period `p` the load's deviation is at most `q / (2 p √n)`, so a window of
/// at least `q² / (4 p SPREAD²)` seconds holds it to [`SPREAD`]. With a
/// fine clock (a native host's, or a page's high-resolution one at 100 µs or
/// better) that is under one block and every block is its own window. With
/// whole milliseconds it is about 40 ms at 128 frames and 48 kHz; with
/// 16.7 ms steps (a browser hiding its timing) it is seconds, and underruns
/// are what shed.
///
/// The step is learned: the smallest positive reading, or difference
/// between two readings, so far. Readings in whole steps differ by whole
/// steps, so it is never below the true step and soon equals it. Until the
/// first positive one each block is its own window, of zero work.
#[derive(Clone, Copy, Debug, Default, PartialEq)]
pub struct Timing {
    /// The clock's step in seconds as learned; zero before any.
    step: f32,
    /// The last usable reading.
    last: f32,
    elapsed: f32,
    period: f32,
}

/// What one block's reading gave.
#[derive(Clone, Copy, Debug, PartialEq)]
pub enum Timed {
    /// The window is still filling.
    Waiting,
    /// A window closed: `elapsed` seconds of work in `period` seconds of
    /// audio, for [`Overload::observe`].
    Window {
        /// Seconds of work read in the window.
        elapsed: f32,
        /// Seconds of audio the window's blocks play for.
        period: f32,
    },
    /// The reading cannot be the block's work: negative (the clock was set
    /// back) or past [`TIMER_ERROR`] periods by more than a step (the
    /// thread was descheduled). It is left out of the window.
    TimerError,
}

impl Timing {
    /// One block read `elapsed` seconds on the clock and plays for `period`.
    pub fn block(&mut self, elapsed: f32, period: f32) -> Timed {
        let usable = elapsed.is_finite() && elapsed >= 0.0;
        if usable {
            for step in [elapsed, (elapsed - self.last).abs()] {
                if step > 0.0 && (self.step == 0.0 || step < self.step) {
                    self.step = step;
                }
            }
        }
        if !(usable && period > 0.0 && elapsed <= TIMER_ERROR * period + self.step) {
            return Timed::TimerError;
        }
        self.last = elapsed;
        self.elapsed += elapsed;
        self.period += period;
        if self.period * 4.0 * period * SPREAD * SPREAD < self.step * self.step {
            return Timed::Waiting;
        }
        let window = Timed::Window {
            elapsed: self.elapsed,
            period: self.period,
        };
        (self.elapsed, self.period) = (0.0, 0.0);
        window
    }

    /// The clock's step as learned so far, in seconds; zero before any.
    pub fn step(&self) -> f32 {
        self.step
    }
}

/// What the engine gives up to keep time, in order of what is heard least.
#[derive(Clone, Copy, Debug, Default, PartialEq, Eq, PartialOrd, Ord)]
pub enum Step {
    /// Nothing.
    #[default]
    Full,
    /// Instruments cap their voices at half: release tails past the cap
    /// fade, a note past it steals, held notes stay.
    Shed,
    /// Also, modules switch to draft algorithms with the same latency and
    /// level ([`Quality::Draft`](confu_sdk::Quality::Draft)).
    Draft,
}

impl Step {
    fn up(self) -> Self {
        match self {
            Self::Full => Self::Shed,
            Self::Shed | Self::Draft => Self::Draft,
        }
    }

    fn down(self) -> Self {
        match self {
            Self::Full | Self::Shed => Self::Full,
            Self::Draft => Self::Shed,
        }
    }
}

/// Picks the [`Step`] from the load, one step at a time: up at [`HIGH`]
/// once the current step has held [`SETTLE_SECONDS`], down below [`LOW`]
/// once it has held [`RECOVER_SECONDS`]. The gap between the two keeps a
/// step whose relief drops the load from flapping.
#[derive(Clone, Copy, Debug, PartialEq)]
pub struct Overload {
    load: Load,
    step: Step,
    /// Seconds at the current step.
    held: f32,
}

impl Default for Overload {
    fn default() -> Self {
        Self {
            load: Load::default(),
            step: Step::Full,
            held: SETTLE_SECONDS,
        }
    }
}

impl Overload {
    /// One block took `elapsed` seconds of a `period`; returns the step for
    /// the next block.
    pub fn observe(&mut self, elapsed: f32, period: f32) -> Step {
        self.load.observe(elapsed, period);
        if period > 0.0 {
            self.held += period;
        }
        self.decide()
    }

    /// The device dropped out; returns the step for the next block.
    pub fn underrun(&mut self) -> Step {
        self.load.underrun();
        self.decide()
    }

    /// The load meter.
    pub fn load(&self) -> f32 {
        self.load.value()
    }

    /// The steady load ([`Load::steady`]).
    pub fn steady(&self) -> f32 {
        self.load.steady()
    }

    /// The current step.
    pub fn step(&self) -> Step {
        self.step
    }

    fn decide(&mut self) -> Step {
        let load = self.load.value();
        let next = if load >= HIGH && self.held >= SETTLE_SECONDS {
            self.step.up()
        } else if load < LOW && self.held >= RECOVER_SECONDS {
            self.step.down()
        } else {
            self.step
        };
        if next != self.step {
            self.step = next;
            self.held = 0.0;
        }
        self.step
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    const PERIOD: f32 = 128.0 / 48_000.0;

    /// Blocks at `load` for `seconds`; returns the last step.
    fn run(o: &mut Overload, load: f32, seconds: f32) -> Step {
        let mut step = o.step();
        for _ in 0..(seconds / PERIOD) as usize {
            step = o.observe(load * PERIOD, PERIOD);
        }
        step
    }

    #[test]
    fn load_rises_at_once_and_falls_toward_the_present_load() {
        let mut l = Load::default();
        l.observe(PERIOD / 2.0, PERIOD);
        assert_eq!(l.value(), 0.5);
        l.observe(PERIOD, PERIOD);
        assert_eq!(l.value(), 1.0);
        // One time constant later it has fallen 1/e of the way to 0.25.
        for _ in 0..(FALL_SECONDS / PERIOD) as usize {
            l.observe(0.25 * PERIOD, PERIOD);
        }
        let expected = 0.25 + 0.75 * (-1.0_f32).exp();
        assert!((l.value() - expected).abs() < 2e-3, "{}", l.value());
        // A timer error is ignored; an underrun reads as a full load.
        l.observe(5.0 * PERIOD, PERIOD);
        assert!(l.value() < 0.6);
        l.underrun();
        assert_eq!(l.value(), 1.0);
    }

    #[test]
    fn a_spike_holds_the_peak_and_barely_moves_the_steady_load() {
        let mut l = Load::default();
        for _ in 0..(10.0 / PERIOD) as usize {
            l.observe(0.1 * PERIOD, PERIOD);
        }
        assert!((l.steady() - 0.1).abs() < 1e-3, "{}", l.steady());
        // One block at 0.9, as an edit or a load can cost.
        l.observe(0.9 * PERIOD, PERIOD);
        for _ in 0..(1.0 / PERIOD) as usize {
            l.observe(0.1 * PERIOD, PERIOD);
        }
        assert!(l.value() > 0.6, "the peak holds: {}", l.value());
        assert!((l.steady() - 0.1).abs() < 1e-3, "{}", l.steady());
        // A load that stays moves it within a few time constants.
        for _ in 0..(3.0 * STEADY_SECONDS / PERIOD) as usize {
            l.observe(0.4 * PERIOD, PERIOD);
        }
        assert!((l.steady() - 0.4).abs() < 0.02, "{}", l.steady());
    }

    #[test]
    fn the_time_constant_does_not_depend_on_the_block_size() {
        let fall = |frames: f32| {
            let period = frames / 48_000.0;
            let mut l = Load::default();
            l.observe(period, period);
            // About two seconds: 96 blocks of 1024 frames.
            for _ in 0..(96.0 * 1024.0 / frames) as usize {
                l.observe(0.0, period);
            }
            l.value()
        };
        assert!((fall(128.0) - fall(1024.0)).abs() < 1e-3);
    }

    #[test]
    fn steps_up_one_at_a_time_and_recovers_after_the_hold() {
        let mut o = Overload::default();
        assert_eq!(run(&mut o, 0.5, 2.0), Step::Full);
        // A spike sheds at once; the next step waits for the first to settle.
        assert_eq!(o.observe(0.95 * PERIOD, PERIOD), Step::Shed);
        assert_eq!(run(&mut o, 0.95, 0.5), Step::Shed);
        assert_eq!(run(&mut o, 0.95, 0.6), Step::Draft);
        assert_eq!(run(&mut o, 1.0, 5.0), Step::Draft, "nothing past draft");
        // Relief: back down one step per hold, once the load is low.
        assert_eq!(
            run(&mut o, 0.6, 30.0),
            Step::Draft,
            "between the thresholds"
        );
        // The load falls below LOW after about 1.4 s, and the step has long
        // held: down one. The next waits for its own hold.
        assert_eq!(run(&mut o, 0.2, 1.0), Step::Draft);
        assert_eq!(run(&mut o, 0.2, 1.0), Step::Shed);
        assert_eq!(run(&mut o, 0.2, 9.0), Step::Shed);
        assert_eq!(run(&mut o, 0.2, 2.0), Step::Full);
        // A reported dropout sheds even when the measured load looks fine.
        assert_eq!(o.underrun(), Step::Shed);
    }

    /// What a clock stepping every `q` seconds reads for blocks that take
    /// `load` of their period, each starting at an arbitrary point between
    /// two steps.
    fn readings(q: f32, load: f32, seconds: f32) -> impl Iterator<Item = f32> {
        let mut seed = 0x2545_f491_u32;
        (0..(seconds / PERIOD) as usize).map(move |_| {
            seed = seed.wrapping_mul(1_664_525).wrapping_add(1_013_904_223);
            let start = (seed >> 8) as f32 / (1 << 24) as f32 * q;
            ((start + load * PERIOD) / q).floor() * q
        })
    }

    #[test]
    fn a_millisecond_clock_reads_the_load_in_windows_without_false_spikes() {
        // At 0.76 a block takes 2.03 ms and now and then reads 3 ms: one
        // block at a time, that is a spike past HIGH.
        let (mut naive, mut windowed, mut timing) =
            (Overload::default(), Overload::default(), Timing::default());
        let (mut work, mut audio, mut last) = (0.0, 0.0, 0.0);
        for reading in readings(0.001, 0.76, 10.0) {
            naive.observe(reading, PERIOD);
            if let Timed::Window { elapsed, period } = timing.block(reading, PERIOD) {
                assert!(period > 0.0375 - 1e-6, "{period}");
                windowed.observe(elapsed, period);
                (work, audio, last) = (work + elapsed, audio + period, period);
            }
        }
        assert!((timing.step() - 0.001).abs() < 1e-6, "{}", timing.step());
        assert!(last < 0.0375 + PERIOD, "a window spans 15 blocks: {last}");
        assert!((work / audio - 0.76).abs() < 0.01, "{}", work / audio);
        assert_eq!(windowed.step(), Step::Full);
        assert_ne!(naive.step(), Step::Full, "rounding alone sheds");
    }

    #[test]
    fn a_fine_clock_times_each_block_and_a_hidden_one_takes_seconds() {
        let mut fine = Timing::default();
        let windows: Vec<_> = readings(1e-7, 0.4, 0.1)
            .map(|reading| (reading, fine.block(reading, PERIOD)))
            .collect();
        // Once two readings differ the step is known, and it is tiny.
        for (reading, window) in &windows[8..] {
            let (elapsed, period) = (*reading, PERIOD);
            assert_eq!(*window, Timed::Window { elapsed, period });
        }
        // A browser hiding its timing steps 16.7 ms: windows of 10 s.
        let mut hidden = Timing::default();
        let (mut work, mut audio, mut long) = (0.0, 0.0, 0);
        for reading in readings(1.0 / 60.0, 0.5, 60.0) {
            if let Timed::Window { elapsed, period } = hidden.block(reading, PERIOD) {
                assert!(elapsed == 0.0 || period > 10.0, "{elapsed} in {period}");
                long += usize::from(period > 10.0);
                (work, audio) = (work + elapsed, audio + period);
            }
        }
        assert!(
            long >= 4 && (work / audio - 0.5).abs() < 0.05,
            "{long}, {work}/{audio}"
        );
    }

    #[test]
    fn readings_the_block_cannot_have_taken_are_timer_errors() {
        // Two readings 1 µs apart: a fine clock.
        let mut t = Timing::default();
        t.block(0.5 * PERIOD, PERIOD);
        t.block(0.5 * PERIOD + 1e-6, PERIOD);
        for bad in [-1e-6, 4.01 * PERIOD, f32::NAN, f32::INFINITY] {
            assert_eq!(t.block(bad, PERIOD), Timed::TimerError, "{bad}");
        }
        assert_eq!(t.block(0.0, 0.0), Timed::TimerError, "no period");
        assert!(matches!(
            t.block(4.0 * PERIOD, PERIOD),
            Timed::Window { .. }
        ));
        // A clock that reads in 16.7 ms steps reads a short block as one.
        let mut coarse = Timing::default();
        assert_eq!(coarse.block(1.0 / 60.0, PERIOD), Timed::Waiting);
        assert_eq!(coarse.block(2.0 / 60.0, PERIOD), Timed::TimerError);
    }

    #[test]
    fn the_same_loads_give_the_same_steps() {
        let loads: Vec<f32> = (0..20_000)
            .map(|k| ((k * 7919) % 1000) as f32 / 900.0)
            .collect();
        let steps = |loads: &[f32]| {
            let mut o = Overload::default();
            loads
                .iter()
                .map(|&l| o.observe(l * PERIOD, PERIOD))
                .collect::<Vec<_>>()
        };
        assert_eq!(steps(&loads), steps(&loads));
    }
}
