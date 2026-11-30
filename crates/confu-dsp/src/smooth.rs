//! Parameter smoothing.

use crate::math;

/// Below this distance from its target a smoother snaps to the target. This
/// stops the exponential tail from decaying into denormals.
const SNAP_EPSILON: f32 = 1.0e-6;

/// One-pole exponential smoother.
///
/// `time_ms` is the time constant: after `time_ms` the value has covered about
/// 63% of the distance to the target, after five time constants about 99.3%.
#[derive(Clone, Copy, Debug)]
pub struct OnePole {
    value: f32,
    target: f32,
    /// Per-sample step factor in `(0, 1]`; `1` means no smoothing.
    k: f32,
}

impl Default for OnePole {
    /// At rest at zero, jumping immediately until `set_time` is called.
    fn default() -> Self {
        Self::new(0.0)
    }
}

impl OnePole {
    /// A smoother resting at `initial`, with smoothing disabled until
    /// [`set_time`](Self::set_time) is called.
    pub const fn new(initial: f32) -> Self {
        Self {
            value: initial,
            target: initial,
            k: 1.0,
        }
    }

    /// Sets the time constant. Zero or negative disables smoothing.
    pub fn set_time(&mut self, time_ms: f32, sample_rate: f32) {
        let samples = time_ms * 0.001 * sample_rate;
        self.k = if samples <= 0.0 {
            1.0
        } else {
            1.0 - math::exp(-1.0 / samples)
        };
    }

    /// Sets the value to move towards.
    #[inline]
    pub fn set_target(&mut self, target: f32) {
        self.target = target;
    }

    /// Jumps to `value` immediately, with no smoothing.
    pub fn reset(&mut self, value: f32) {
        self.value = value;
        self.target = value;
    }

    /// Advances one sample and returns the new value.
    #[inline]
    pub fn tick(&mut self) -> f32 {
        let distance = self.target - self.value;
        if math::abs(distance) < SNAP_EPSILON {
            self.value = self.target;
        } else {
            self.value += distance * self.k;
        }
        self.value
    }

    /// Current value.
    pub fn value(&self) -> f32 {
        self.value
    }

    /// Target value.
    pub fn target(&self) -> f32 {
        self.target
    }
}

/// Linear ramp: reaches each new target in exactly the configured time.
///
/// Suits params where a constant rate sounds right (pan, mix, gain in dB);
/// a new target mid-ramp starts a fresh ramp from the current value.
#[derive(Clone, Copy, Debug)]
pub struct LinearRamp {
    value: f32,
    target: f32,
    step: f32,
    remaining: u32,
    ramp_samples: u32,
}

impl LinearRamp {
    /// A ramp resting at `initial`, jumping instantly until
    /// [`set_time`](Self::set_time) is called.
    pub const fn new(initial: f32) -> Self {
        Self {
            value: initial,
            target: initial,
            step: 0.0,
            remaining: 0,
            ramp_samples: 0,
        }
    }

    /// Sets the ramp duration. Zero jumps immediately.
    pub fn set_time(&mut self, time_ms: f32, sample_rate: f32) {
        self.ramp_samples = (time_ms * 0.001 * sample_rate).max(0.0) as u32;
    }

    /// Sets the value to ramp towards.
    #[inline]
    pub fn set_target(&mut self, target: f32) {
        if target == self.target {
            return;
        }
        self.target = target;
        if self.ramp_samples == 0 {
            self.value = target;
            self.remaining = 0;
        } else {
            self.remaining = self.ramp_samples;
            self.step = (target - self.value) / self.ramp_samples as f32;
        }
    }

    /// Jumps to `value` immediately.
    pub fn reset(&mut self, value: f32) {
        self.value = value;
        self.target = value;
        self.remaining = 0;
    }

    /// Advances one sample and returns the new value.
    #[inline]
    pub fn tick(&mut self) -> f32 {
        if self.remaining > 0 {
            self.remaining -= 1;
            self.value = if self.remaining == 0 {
                self.target
            } else {
                self.value + self.step
            };
        }
        self.value
    }

    /// Current value.
    pub fn value(&self) -> f32 {
        self.value
    }
}

/// How a param approaches a new value.
#[derive(Clone, Copy, Debug, PartialEq)]
pub enum SmoothingKind {
    /// Jumps immediately (discrete params).
    None,
    /// One-pole exponential with this time constant.
    Exponential {
        /// Time constant in milliseconds.
        ms: f32,
    },
    /// Linear ramp of this duration.
    Linear {
        /// Ramp duration in milliseconds.
        ms: f32,
    },
}

/// A smoother of either kind, chosen at runtime (typically from a param's
/// descriptor).
#[derive(Clone, Copy, Debug)]
pub enum Smoother {
    /// Exponential (also used, with zero time, for `None`).
    Exponential(OnePole),
    /// Linear.
    Linear(LinearRamp),
}

impl Smoother {
    /// A smoother of `kind` resting at `initial`.
    pub fn new(kind: SmoothingKind, initial: f32, sample_rate: f32) -> Self {
        match kind {
            SmoothingKind::None => {
                let mut s = OnePole::new(initial);
                s.set_time(0.0, sample_rate);
                Self::Exponential(s)
            }
            SmoothingKind::Exponential { ms } => {
                let mut s = OnePole::new(initial);
                s.set_time(ms, sample_rate);
                Self::Exponential(s)
            }
            SmoothingKind::Linear { ms } => {
                let mut s = LinearRamp::new(initial);
                s.set_time(ms, sample_rate);
                Self::Linear(s)
            }
        }
    }

    /// Sets the value to move towards.
    #[inline]
    pub fn set_target(&mut self, target: f32) {
        match self {
            Self::Exponential(s) => s.set_target(target),
            Self::Linear(s) => s.set_target(target),
        }
    }

    /// Jumps to `value` immediately.
    pub fn reset(&mut self, value: f32) {
        match self {
            Self::Exponential(s) => s.reset(value),
            Self::Linear(s) => s.reset(value),
        }
    }

    /// Advances one sample and returns the new value.
    #[inline]
    pub fn tick(&mut self) -> f32 {
        match self {
            Self::Exponential(s) => s.tick(),
            Self::Linear(s) => s.tick(),
        }
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    const SR: f32 = 48_000.0;

    #[test]
    fn covers_99_percent_after_five_time_constants() {
        let mut s = OnePole::new(0.0);
        s.set_time(10.0, SR);
        s.set_target(1.0);
        let five_tau = (5.0 * 0.010 * SR) as usize;
        for _ in 0..five_tau {
            s.tick();
        }
        assert!(s.value() > 0.99 && s.value() <= 1.0, "value {}", s.value());
    }

    #[test]
    fn approaches_monotonically_without_overshoot() {
        let mut s = OnePole::new(-2.0);
        s.set_time(5.0, SR);
        s.set_target(3.0);
        let mut previous = s.value();
        for _ in 0..10_000 {
            let v = s.tick();
            assert!(v >= previous && v <= 3.0);
            previous = v;
        }
    }

    #[test]
    fn zero_time_jumps_on_the_first_sample() {
        let mut s = OnePole::new(0.0);
        s.set_time(0.0, SR);
        s.set_target(0.7);
        assert_eq!(s.tick(), 0.7);
    }

    #[test]
    fn settles_exactly_on_the_target() {
        let mut s = OnePole::new(1.0);
        s.set_time(1.0, SR);
        s.set_target(0.0);
        for _ in 0..48_000 {
            s.tick();
        }
        assert_eq!(s.value(), 0.0, "decays to exact zero, not a denormal tail");
    }

    #[test]
    fn linear_ramp_arrives_exactly_on_time() {
        let mut r = LinearRamp::new(0.0);
        r.set_time(10.0, SR);
        r.set_target(1.0);
        let samples: std::vec::Vec<f32> = (0..480).map(|_| r.tick()).collect();
        assert_eq!(samples[479], 1.0);
        assert!(samples[478] < 1.0);
        let steps: std::vec::Vec<f32> = samples.windows(2).map(|w| w[1] - w[0]).collect();
        assert!(
            steps.iter().all(|d| (d - 1.0 / 480.0).abs() < 1e-5),
            "constant rate"
        );
    }

    #[test]
    fn linear_ramp_retargets_from_where_it_is() {
        let mut r = LinearRamp::new(0.0);
        r.set_time(10.0, SR);
        r.set_target(1.0);
        for _ in 0..240 {
            r.tick();
        }
        let mid = r.value();
        r.set_target(0.0);
        assert!((r.tick() - mid).abs() < 0.01, "no jump");
        for _ in 0..479 {
            r.tick();
        }
        assert_eq!(r.value(), 0.0);
    }

    #[test]
    fn smoother_follows_its_kind() {
        let mut none = Smoother::new(SmoothingKind::None, 0.0, SR);
        none.set_target(1.0);
        assert_eq!(none.tick(), 1.0);

        let mut linear = Smoother::new(SmoothingKind::Linear { ms: 1.0 }, 0.0, SR);
        linear.set_target(1.0);
        let v: std::vec::Vec<f32> = (0..48).map(|_| linear.tick()).collect();
        assert_eq!(v[47], 1.0);

        let mut exp = Smoother::new(SmoothingKind::Exponential { ms: 1.0 }, 0.0, SR);
        exp.set_target(1.0);
        let first = exp.tick();
        assert!(first > 0.0 && first < 0.1);
    }
}
