//! The tape of the saturator: a narrow loop of hysteresis, and the curve that
//! ideal bias records onto.

use confu_dsp::{math, saturate::Antiderivative};

use super::flush;

/// The field clamp, the reversible fraction, the mean-field coupling and the
/// loop width (the bench's narrow loop; see `docs/INSTRUMENTS.md`).
const FIELD_LIMIT: f32 = 8.0;
const REVERSIBLE: f32 = 0.35;
const COUPLING: f32 = 0.06;
const LOOP_WIDTH: f32 = 0.35;
/// The largest field step per 4× sample integrated by RK2 (see
/// [`Magnetization::tick`]).
const RK2_STEP: f32 = 0.02;
/// The largest field step one RK4 stage takes; bigger moves are split.
const MAX_STEP: f32 = 0.25;
/// Bounds the split: a full-scale swing (2 × `FIELD_LIMIT`) at `MAX_STEP`.
const MAX_SUBSTEPS: usize = (2.0 * FIELD_LIMIT / MAX_STEP) as usize;

/// L(x) = coth(x) − 1/x and its derivative, from the continued fraction
/// through denominator 11: no cancellation or singularity near zero.
#[inline]
fn langevin(x: f32) -> (f32, f32) {
    let z = x * x;
    let n = 3465.0 + z * (189.0 + z);
    let d = 10395.0 + z * (1260.0 + 21.0 * z);
    let ratio = n / d;
    let derivative = ratio + 2.0 * z * ((189.0 + 2.0 * z) - ratio * (1260.0 + 42.0 * z)) / d;
    (x * ratio, derivative)
}

/// Normalized Jiles–Atherton magnetization (Chowdhury, DAFx 2019, Eq. 18):
/// saturation magnetization and the shape parameter are unity.
#[derive(Clone, Copy, Debug, Default, PartialEq)]
pub(super) struct Magnetization {
    field: f32,
    value: f32,
}

impl Magnetization {
    #[inline]
    fn slope(field: f32, value: f32, direction: f32) -> f32 {
        let (target, reversible) = langevin(field + COUPLING * value);
        let gap = target - value;
        let irreversible = if gap * direction > 0.0 {
            let weight = 1.0 - REVERSIBLE;
            weight * gap / (weight * direction * LOOP_WIDTH - COUPLING * gap)
        } else {
            0.0
        };
        (irreversible + REVERSIBLE * reversible) / (1.0 - REVERSIBLE * COUPLING * reversible)
    }

    /// Integrates over the linear field segment since the last sample; the
    /// segment's direction holds for every stage. Small steps (quiet or low
    /// material, most of a mix) take midpoint RK2, whose error against RK4
    /// stays below −70 dB of the signal under [`RK2_STEP`]; larger steps take RK4. The two
    /// agree at the switch, so crossing it is seamless.
    #[inline]
    pub(super) fn tick(&mut self, field: f32) -> f32 {
        let field = field.clamp(-FIELD_LIMIT, FIELD_LIMIT);
        let delta = field - self.field;
        if delta != 0.0 {
            let size = math::abs(delta);
            if size <= MAX_STEP {
                self.step(field, delta);
            } else {
                // Loud high material at full drive moves the field by up to
                // two units a sample; one RK4 stage over that is unstable on
                // the steep part of the loop. Equal substeps (at most
                // `MAX_SUBSTEPS`, since the field is clamped) keep it exact.
                let n = (size / MAX_STEP) as usize + 1;
                let n = n.min(MAX_SUBSTEPS);
                let part = delta / n as f32;
                let start = self.field;
                for i in 1..n {
                    self.step(start + part * i as f32, part);
                }
                self.step(field, field - self.field);
            }
        }
        self.value
    }

    /// One solver step to `field`, `delta` from the current field.
    #[inline]
    fn step(&mut self, field: f32, delta: f32) {
        let direction = delta.signum();
        let half = self.field + delta * 0.5;
        let m = self.value;
        let k1 = delta * Self::slope(self.field, m, direction);
        let k2 = delta * Self::slope(half, m + 0.5 * k1, direction);
        let next = if math::abs(delta) < RK2_STEP {
            m + k2
        } else {
            let k3 = delta * Self::slope(half, m + 0.5 * k2, direction);
            let k4 = delta * Self::slope(field, m + k3, direction);
            m + (k1 + 2.0 * (k2 + k3) + k4) / 6.0
        }
        .clamp(-1.0, 1.0);
        // A non-finite step (never seen, but cheap to rule out) restarts
        // from the anhysteretic curve rather than poisoning the state.
        self.value = if next.is_finite() {
            flush(next)
        } else {
            langevin(field).0
        };
        self.field = field;
    }
}

/// The Langevin function as an anti-aliased curve: L(x) = coth x − 1/x, the
/// anhysteretic magnetization (normalized, shape parameter one). Ideal AC
/// bias drives recorded tape onto this curve, so it is the biased core of
/// the tape voice. Its antiderivative is ln(sinh x / x).
#[derive(Clone, Copy, Debug, Default, PartialEq)]
pub(super) struct Anhysteretic;

impl Antiderivative for Anhysteretic {
    fn f(x: f64) -> f64 {
        if x.abs() < 0.1 {
            // x/3 − x³/45 + 2x⁵/945: below 1e-12 off at the switch.
            let z = x * x;
            x * (1.0 / 3.0 - z * (1.0 / 45.0 - z * (2.0 / 945.0)))
        } else {
            1.0 / libm::tanh(x) - 1.0 / x
        }
    }
    fn big_f(x: f64) -> f64 {
        let a = x.abs();
        if a < 0.1 {
            // x²/6 − x⁴/180 + x⁶/2835.
            let z = a * a;
            z * (1.0 / 6.0 - z * (1.0 / 180.0 - z * (1.0 / 2835.0)))
        } else {
            // ln(sinh a / a) = a + ln(1 − e^{−2a}) − ln 2 − ln a.
            a + libm::log(-libm::expm1(-2.0 * a)) - core::f64::consts::LN_2 - libm::log(a)
        }
    }
}

#[cfg(test)]
mod tests {
    use super::super::{DRIVE_DB, TAPE_FIELD};
    use super::*;

    const SR: f32 = 48_000.0;

    #[test]
    fn adaptive_steps_track_rk4() {
        // A reference RK4 in sixteen substeps per sample; the adaptive
        // solver stays within −70 dB of it on quiet and loud, low and high
        // material.
        fn reference(m: &mut Magnetization, field: f32) -> f32 {
            let field = field.clamp(-FIELD_LIMIT, FIELD_LIMIT);
            let start = m.field;
            let part = (field - start) / 16.0;
            if part != 0.0 {
                for i in 1..=16 {
                    let to = if i == 16 {
                        field
                    } else {
                        start + part * i as f32
                    };
                    let delta = to - m.field;
                    let d = delta.signum();
                    let half = m.field + delta * 0.5;
                    let v = m.value;
                    let k1 = delta * Magnetization::slope(m.field, v, d);
                    let k2 = delta * Magnetization::slope(half, v + 0.5 * k1, d);
                    let k3 = delta * Magnetization::slope(half, v + 0.5 * k2, d);
                    let k4 = delta * Magnetization::slope(to, v + k3, d);
                    m.value = (v + (k1 + 2.0 * (k2 + k3) + k4) / 6.0).clamp(-1.0, 1.0);
                    m.field = to;
                }
            }
            m.value
        }
        for (amp, drive) in [(0.05f32, 0.25f32), (0.2, 0.5), (0.5, 0.8), (0.9, 1.0)] {
            for f in [100.0f32, 1_000.0, 8_000.0] {
                let gain = math::db_to_gain(DRIVE_DB * drive) * TAPE_FIELD;
                let (mut a, mut b) = (Magnetization::default(), Magnetization::default());
                let (mut e, mut p) = (0.0f64, 0.0f64);
                for i in 0..96_000 {
                    let x = amp * math::sin(core::f32::consts::TAU * f * i as f32 / (4.0 * SR));
                    let ya = reference(&mut a, gain * x);
                    let yb = b.tick(gain * x);
                    if i > 48_000 {
                        e += ((ya - yb) as f64).powi(2);
                        p += (ya as f64).powi(2);
                    }
                }
                let err = 10.0 * libm::log10(e / p + 1e-30);
                assert!(err < -70.0, "{amp} at drive {drive}, {f} Hz: {err:.1} dB");
            }
        }
    }
}
