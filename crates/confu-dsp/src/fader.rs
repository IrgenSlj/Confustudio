//! Fader and crossfader gains for DJ mixing.

use crate::math;

/// Gain at a channel fader position from zero to one. The curve index
/// selects long (0), middle (1), or fast (2).
#[inline]
pub fn channel(position: f32, curve: u8) -> f32 {
    let x = position.clamp(0.0, 1.0);
    match curve {
        0 => x * x * x,
        2 => {
            let tail = 1.0 - x;
            1.0 - tail * tail * tail
        }
        _ => x * x,
    }
}

/// Gains for sides A and B at a crossfader position from zero to one.
/// The curve index selects smooth (0), middle (1), or cut (2).
#[inline]
pub fn crossfade(position: f32, curve: u8) -> [f32; 2] {
    let x = position.clamp(0.0, 1.0);
    let tail = 1.0 - x;
    match curve {
        1 => [(2.0 * tail).min(1.0), (2.0 * x).min(1.0)],
        2 => [(tail / 0.03).min(1.0), (x / 0.03).min(1.0)],
        _ if x == 0.0 => [1.0, 0.0],
        _ if x == 1.0 => [0.0, 1.0],
        _ => {
            let angle = core::f32::consts::FRAC_PI_2 * x;
            [math::cos(angle), math::sin(angle)]
        }
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn mx1_core_curves_keep_their_ends_and_change_monotonically() {
        for curve in 0..3 {
            assert_eq!(channel(0.0, curve), 0.0);
            assert_eq!(channel(1.0, curve), 1.0);
            assert_eq!(crossfade(0.0, curve), [1.0, 0.0]);
            assert_eq!(crossfade(1.0, curve), [0.0, 1.0]);
            for i in 1..=1000 {
                let x = i as f32 / 1000.0;
                let before = (i - 1) as f32 / 1000.0;
                assert!(channel(x, curve) >= channel(before, curve));
                let [a, b] = crossfade(x, curve);
                let [prior_a, prior_b] = crossfade(before, curve);
                assert!(a <= prior_a && b >= prior_b);
                if curve == 0 {
                    assert!((a * a + b * b - 1.0).abs() < 1e-6);
                }
            }
        }
        assert_eq!(crossfade(0.03, 2), [1.0, 1.0]);
        assert!((crossfade(0.015, 2)[1] - 0.5).abs() < 1e-6);
        assert_eq!(crossfade(0.5, 1), [1.0, 1.0]);
        assert_eq!(
            [channel(0.5, 0), channel(0.5, 1), channel(0.5, 2)],
            [0.125, 0.25, 0.875]
        );
    }
}
