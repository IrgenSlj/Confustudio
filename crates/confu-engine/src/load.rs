//! DSP load and the overload policy (B10).
//!
//! Load is a block's processing time over its period: 1.0 spends the whole
//! period, which drops out. [`Load`] rises at once and falls toward the
//! present load with a 5 s time constant, so a spike stays readable; a time
//! over four periods is a timer error (the thread was descheduled outside
//! the engine, the device paused) and is ignored. A host that learns of
//! dropouts only afterwards (a browser's playback statistics) reports each
//! as [`Load::underrun`], a full load.
//!
//! [`Overload`] turns the load into a [`Step`] that the host hands to
//! [`Engine::set_step`](crate::Engine::set_step). Resting modules sleep at
//! every step (B11). A step is a pure function of the loads observed, and a
//! render never observes any, so offline output never depends on time.

use confu_dsp::math;

/// Seconds for the load to fall 1/e of the way to the present load.
const FALL_SECONDS: f32 = 5.0;
/// Times past this many periods are timer errors.
const OUTLIER: f32 = 4.0;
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
}

impl Load {
    /// One block took `elapsed` seconds of a `period` (its frames over the
    /// sample rate).
    pub fn observe(&mut self, elapsed: f32, period: f32) {
        if !(period > 0.0 && elapsed >= 0.0 && elapsed <= OUTLIER * period) {
            return;
        }
        let now = elapsed / period;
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
