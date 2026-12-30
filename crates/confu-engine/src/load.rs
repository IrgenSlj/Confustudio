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
//! [`Overload`] reads the load by the player's [`Mode`]: when the host
//! should ease what nobody hears (its pictures, its buffer), and when the
//! instrument must take a break. It never lowers the sound by itself: only
//! [`Mode::Light`], which the player picks, runs the engine at a lighter
//! [`Step`]. All of it is a pure function of the loads observed, and a render
//! never observes any, so offline output never depends on time.

use confu_dsp::math;

/// Seconds for the load to fall 1/e of the way to the present load.
const FALL_SECONDS: f32 = 5.0;
/// Seconds the steady load averages over: its time constant either way.
const STEADY_SECONDS: f32 = 2.0;
/// Times past this many periods are timer errors.
pub const TIMER_ERROR: f32 = 4.0;
/// The spread a [`Timing`] window allows its load: one standard deviation
/// of the clock's rounding, as a share of the period. Five of these fit
/// between Auto's two limits.
const SPREAD: f32 = 0.05;
/// Load from which the meters warn: a block this long leaves little room.
pub const HIGH: f32 = 0.9;
/// Seconds the steady load stays low before the host stops easing.
pub const RECOVER_SECONDS: f32 = 10.0;
/// Seconds of steady full load, or of blocks too long to time, that call
/// for a break.
pub const BREAK_SECONDS: f32 = 2.0;
/// Dropouts within [`BREAK_SECONDS`] that call for one too: a lone click
/// never stops a performance.
pub const BREAK_DROPOUTS: usize = 3;
/// Seconds after a break, or after a host moved the engine, in which
/// dropouts call for no break: a browser tells them up to a second late,
/// and one stumble as dozens.
pub const SETTLE_SECONDS: f32 = 4.0;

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
/// are what count.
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

/// What the engine gives up: never a note.
#[derive(Clone, Copy, Debug, Default, PartialEq, Eq, PartialOrd, Ord)]
pub enum Step {
    /// Nothing.
    #[default]
    Full,
    /// Modules switch to draft algorithms with the same notes, latency and
    /// level ([`Quality::Draft`](confu_sdk::Quality::Draft)).
    Draft,
}

/// How much of the device the player lets the instrument use.
#[derive(Clone, Copy, Debug, Default, PartialEq, Eq)]
pub enum Mode {
    /// The full sound; what nobody hears is eased early, so a small device
    /// stays cool.
    #[default]
    Auto,
    /// The full sound; eased only near the device's limit.
    Full,
    /// Always eased, with draft algorithms; every note plays.
    Light,
}

impl Mode {
    /// The steady load the host eases at, and the one it recovers below.
    fn limits(self) -> (f32, f32) {
        match self {
            Self::Auto => (0.6, 0.35),
            Self::Full => (0.85, 0.6),
            Self::Light => (0.0, 0.0),
        }
    }

    /// What the engine gives up in this mode, whatever the load.
    #[must_use]
    pub fn step(self) -> Step {
        match self {
            Self::Auto | Self::Full => Step::Full,
            Self::Light => Step::Draft,
        }
    }
}

/// Reads the load by the player's [`Mode`]; see the module docs.
#[derive(Clone, Copy, Debug, PartialEq)]
pub struct Overload {
    load: Load,
    mode: Mode,
    eased: bool,
    /// Seconds the steady load has been low while easing.
    low: f32,
    /// Seconds without room: a full steady load, or blocks too long to time.
    full: f32,
    /// Seconds since each of the last dropouts, newest first.
    dropouts: [f32; BREAK_DROPOUTS - 1],
    /// Seconds left to settle.
    settling: f32,
    needs_break: bool,
}

impl Default for Overload {
    fn default() -> Self {
        Self::new(Mode::default())
    }
}

impl Overload {
    /// A fresh meter in `mode`.
    #[must_use]
    pub fn new(mode: Mode) -> Self {
        Self {
            load: Load::default(),
            mode,
            eased: mode == Mode::Light,
            low: 0.0,
            full: 0.0,
            dropouts: [f32::INFINITY; BREAK_DROPOUTS - 1],
            settling: 0.0,
            needs_break: false,
        }
    }

    /// One block took `elapsed` seconds of a `period`.
    pub fn observe(&mut self, elapsed: f32, period: f32) {
        self.load.observe(elapsed, period);
        self.pass(period, self.steady() >= 1.0);
        let (high, low) = self.mode.limits();
        if self.steady() >= high {
            (self.eased, self.low) = (true, 0.0);
        } else if self.eased {
            self.low = if self.steady() < low {
                self.low + period.max(0.0)
            } else {
                0.0
            };
            self.eased = self.low < RECOVER_SECONDS;
        }
    }

    /// A block of `period` seconds took too long to be believed
    /// ([`Timed::TimerError`]). One is the thread put aside; a run of them
    /// is a device far past its limit.
    pub fn timer_error(&mut self, period: f32) {
        self.pass(period, true);
    }

    /// The host starts it again, or somewhere new: for [`SETTLE_SECONDS`]
    /// dropouts only show.
    pub fn settle(&mut self) {
        self.settling = SETTLE_SECONDS;
    }

    /// The device dropped out while the instrument played.
    pub fn underrun(&mut self) {
        self.load.underrun();
        if self.settling > 0.0 {
            return;
        }
        self.needs_break |= self.dropouts[BREAK_DROPOUTS - 2] <= BREAK_SECONDS;
        self.dropouts.rotate_right(1);
        self.dropouts[0] = 0.0;
    }

    /// The player picks a mode, which ends a break: the count toward the
    /// next starts again, and so does the meter if one was on.
    pub fn set_mode(&mut self, mode: Mode) {
        let load = if self.needs_break {
            Load::default()
        } else {
            self.load
        };
        *self = Self {
            load,
            settling: self.settling,
            ..Self::new(mode)
        };
    }

    /// Time passes, with room to spare or `full`.
    fn pass(&mut self, period: f32, full: bool) {
        let period = period.max(0.0);
        self.settling = (self.settling - period).max(0.0);
        for since in &mut self.dropouts {
            *since += period;
        }
        self.full = if full { self.full + period } else { 0.0 };
        self.needs_break |= self.full >= BREAK_SECONDS;
    }

    /// The load meter.
    pub fn load(&self) -> f32 {
        self.load.value()
    }

    /// The steady load ([`Load::steady`]).
    pub fn steady(&self) -> f32 {
        self.load.steady()
    }

    /// The player's mode.
    pub fn mode(&self) -> Mode {
        self.mode
    }

    /// Whether the host should ease what nobody hears.
    pub fn eased(&self) -> bool {
        self.eased
    }

    /// Whether the instrument can't keep time and must stop, until
    /// [`Self::set_mode`].
    pub fn needs_break(&self) -> bool {
        self.needs_break
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    const PERIOD: f32 = 128.0 / 48_000.0;

    /// Blocks at `load` for `seconds`.
    fn run(o: &mut Overload, load: f32, seconds: f32) {
        for _ in 0..(seconds / PERIOD) as usize {
            o.observe(load * PERIOD, PERIOD);
        }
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
    fn auto_and_full_ease_at_their_limits_and_never_lower_the_sound() {
        for (mode, below, above, low) in
            [(Mode::Auto, 0.55, 0.65, 0.3), (Mode::Full, 0.8, 0.9, 0.55)]
        {
            let mut o = Overload::new(mode);
            run(&mut o, below, 20.0);
            assert!(!o.eased(), "{mode:?} at {below}");
            run(&mut o, above, 10.0);
            assert!(o.eased(), "{mode:?} at {above}");
            run(&mut o, below, 60.0);
            assert!(o.eased(), "{mode:?} between its limits");
            // The steady load falls under the lower limit, then holds.
            run(&mut o, low, 9.0);
            assert!(o.eased(), "{mode:?} not yet");
            run(&mut o, low, 10.0);
            assert!(!o.eased(), "{mode:?} has room again");
            run(&mut o, 0.97, 60.0);
            assert_eq!(o.mode().step(), Step::Full);
            assert!(!o.needs_break(), "{mode:?} plays on just under full");
        }
    }

    #[test]
    fn a_spike_neither_eases_nor_stops() {
        let mut o = Overload::default();
        run(&mut o, 0.3, 10.0);
        o.observe(3.9 * PERIOD, PERIOD);
        o.timer_error(PERIOD);
        assert!(!o.eased() && !o.needs_break());
        run(&mut o, 0.3, 10.0);
        assert!(!o.eased() && !o.needs_break());
    }

    #[test]
    fn light_is_always_eased_and_lighter() {
        let mut o = Overload::new(Mode::Light);
        run(&mut o, 0.05, 60.0);
        assert!(o.eased());
        assert_eq!(o.mode().step(), Step::Draft);
    }

    #[test]
    fn two_seconds_of_full_steady_load_need_a_break_in_every_mode() {
        for mode in [Mode::Auto, Mode::Full, Mode::Light] {
            let mut o = Overload::new(mode);
            run(&mut o, 0.5, 20.0);
            run(&mut o, 1.2, 60.0);
            assert!(o.needs_break(), "{mode:?}");
            // It stays needed until taken, then everything starts afresh.
            run(&mut o, 0.1, 60.0);
            assert!(o.needs_break(), "{mode:?}");
            o.set_mode(mode);
            assert_eq!(o, Overload::new(mode));
        }
        // From a standing full load, two seconds and no less.
        let mut o = Overload::default();
        run(&mut o, 1.5, 2.0);
        assert!(!o.needs_break(), "the steady load takes time to fill");
        run(&mut o, 1.5, 3.0);
        assert!(o.needs_break());
    }

    #[test]
    fn blocks_too_long_to_time_need_a_break_when_they_go_on() {
        let mut o = Overload::default();
        run(&mut o, 0.3, 5.0);
        let blocks = (BREAK_SECONDS / PERIOD) as usize;
        for _ in 0..blocks - 2 {
            o.timer_error(PERIOD);
        }
        assert!(!o.needs_break());
        run(&mut o, 0.3, 0.1);
        for _ in 0..blocks - 2 {
            o.timer_error(PERIOD);
        }
        assert!(!o.needs_break(), "a good block between them starts again");
        for _ in 0..4 {
            o.timer_error(PERIOD);
        }
        assert!(o.needs_break());
    }

    #[test]
    fn three_dropouts_within_two_seconds_need_a_break_and_fewer_do_not() {
        let mut o = Overload::default();
        for _ in 0..20 {
            o.underrun();
            run(&mut o, 0.3, 1.1);
        }
        assert!(!o.needs_break(), "one every 1.1 s");
        run(&mut o, 0.3, 5.0);
        o.underrun();
        run(&mut o, 0.3, 0.9);
        o.underrun();
        run(&mut o, 0.3, 0.9);
        assert!(!o.needs_break());
        o.underrun();
        assert!(o.needs_break());
    }

    #[test]
    fn while_it_settles_dropouts_are_no_break_but_a_full_load_is() {
        let late = |o: &mut Overload| (0..40).for_each(|_| o.underrun());
        let mut o = Overload::default();
        late(&mut o);
        assert!(o.needs_break());
        // What the device tells late is of the time before the pick.
        o.set_mode(Mode::Light);
        o.settle();
        run(&mut o, 0.3, 1.0);
        late(&mut o);
        assert!(!o.needs_break() && o.load() >= 1.0, "shown, not acted on");
        o.set_mode(Mode::Light);
        run(&mut o, 0.3, SETTLE_SECONDS - 1.1);
        late(&mut o);
        assert!(!o.needs_break(), "the same mode again changes nothing");
        run(&mut o, 0.3, 0.2);
        late(&mut o);
        assert!(o.needs_break(), "settled");
        let mut o = Overload::default();
        o.settle();
        run(&mut o, 3.0, SETTLE_SECONDS);
        assert!(o.needs_break(), "a device past its limit stops at once");
    }

    #[test]
    fn a_new_mode_keeps_the_meter_and_starts_the_count_again() {
        let mut o = Overload::default();
        run(&mut o, 1.2, 4.0);
        assert!(!o.needs_break());
        let steady = o.steady();
        o.set_mode(Mode::Light);
        assert!(!o.needs_break() && o.eased());
        assert_eq!((o.steady(), o.mode()), (steady, Mode::Light));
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
        assert!(windowed.load() < HIGH, "{}", windowed.load());
        assert!(naive.load() >= HIGH, "rounding alone reads as a spike");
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
    fn the_same_loads_give_the_same_answers() {
        let answers = || {
            let mut o = Overload::default();
            (0..20_000)
                .map(|k| {
                    o.observe(((k * 7919) % 1000) as f32 / 900.0 * PERIOD, PERIOD);
                    (o.load(), o.steady(), o.eased(), o.needs_break())
                })
                .collect::<Vec<_>>()
        };
        assert_eq!(answers(), answers());
    }
}
