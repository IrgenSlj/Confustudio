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
}
