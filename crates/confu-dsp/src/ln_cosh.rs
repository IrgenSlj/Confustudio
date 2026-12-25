//! `ln cosh`, the antiderivative of `tanh`, from a table.
//!
//! `ln cosh x = |x| − ln 2 + ln(1 + e^{−2|x|})`. The last term is a quintic
//! per eighth of `|x|`, which meets the true value, slope and curvature at
//! both ends. An antiderivative is only ever used as a difference over a
//! step, so what counts is the slope between two points: it is within 4e-8
//! of `tanh` (−148 dB), and no seam between two pieces shows, as both have
//! the same value there to the last bits. Each piece holds the `− ln 2` too.

use core::f64::consts::LN_2;

/// Pieces per unit.
const PER: usize = 8;
/// From here on `ln(1 + e^{−2|x|})` is under half an ulp of `|x|`.
const END: usize = 17;

/// Each piece's coefficients, the constant first, for `0..1` across it. A
/// `static`: read in place.
static PIECES: [[f64; 6]; PER * END] = pieces();

/// `ln cosh x`.
#[inline]
pub fn ln_cosh(x: f64) -> f64 {
    let a = x.abs();
    let at = a * PER as f64;
    // Out of the table for a large `a`, and for no number, which stays one.
    let Some(c) = PIECES.get(at as usize) else {
        return a - LN_2;
    };
    let t = at - (at as usize) as f64;
    let below = c[0] + t * (c[1] + t * (c[2] + t * (c[3] + t * (c[4] + t * c[5]))));
    a + below
}

/// `tanh x`, the slope of [`ln_cosh`]: within 1e-7 (−140 dB).
#[inline]
pub fn tanh(x: f64) -> f64 {
    let a = x.abs();
    let at = a * PER as f64;
    let Some(c) = PIECES.get(at as usize) else {
        // 1 on its side, and no number stays one.
        return x.signum();
    };
    let t = at - (at as usize) as f64;
    let slope = c[1] + t * (2.0 * c[2] + t * (3.0 * c[3] + t * (4.0 * c[4] + t * 5.0 * c[5])));
    (1.0 + slope * PER as f64).copysign(x)
}

const fn pieces() -> [[f64; 6]; PER * END] {
    let h = 1.0 / PER as f64;
    // e^{−2h}, by its series.
    let (mut step, mut term, mut n) = (1.0, 1.0, 1);
    while n < 20 {
        term *= -2.0 * h / n as f64;
        step += term;
        n += 1;
    }
    let mut out = [[0.0; 6]; PER * END];
    let (mut y, mut i) = (1.0, 0);
    let mut from = node(y, h);
    while i < out.len() {
        y *= step;
        let to = node(y, h);
        // The quintic through value, slope and curvature at both ends.
        let [p, v, w] = from;
        let (dp, dv, dw) = (to[0] - p - v - w / 2.0, to[1] - v - w, to[2] - w);
        out[i] = [
            p,
            v,
            w / 2.0,
            10.0 * dp - 4.0 * dv + dw / 2.0,
            -15.0 * dp + 7.0 * dv - dw,
            6.0 * dp - 3.0 * dv + dw / 2.0,
        ];
        from = to;
        i += 1;
    }
    out
}

/// `ln(1 + y) − ln 2` for `y = e^{−2a}`, with its first two derivatives by
/// `a`, in pieces of `h`.
const fn node(y: f64, h: f64) -> [f64; 3] {
    // 2 artanh(y / (2 + y)), by its series.
    let z = y / (2.0 + y);
    let (mut power, mut ln, mut n) = (z, 0.0, 1);
    while n < 40 {
        ln += 2.0 * power / n as f64;
        power *= z * z;
        n += 2;
    }
    // The series ends a bit off at 1, where silence is: exactly 0.
    let ln = if y == 1.0 { 0.0 } else { ln - LN_2 };
    let s = 1.0 + y;
    [ln, -2.0 * y / s * h, 4.0 * y / (s * s) * h * h]
}

#[cfg(test)]
mod tests {
    use super::*;

    fn exact(x: f64) -> f64 {
        let a = x.abs();
        a + libm::log1p(libm::exp(-2.0 * a)) - LN_2
    }

    /// The mean slope between two points is what a stage hears: within
    /// −140 dB of the exact one, for steps from a millionth, the least one
    /// that is divided, to 3, across every seam.
    #[test]
    fn ln_cosh_slopes_are_exact_to_140_db() {
        let mut worst = 0.0f64;
        for step in [1e-6, 1e-4, 0.01, 0.3, 3.0] {
            for i in -40_000..40_000 {
                let x = f64::from(i) * 18.0 / 40_000.0 - step / 2.0;
                let slope = (ln_cosh(x + step) - ln_cosh(x)) / step;
                let want = if step < 0.01 {
                    libm::tanh(x + step / 2.0)
                } else {
                    (exact(x + step) - exact(x)) / step
                };
                worst = worst.max((slope - want).abs());
            }
        }
        assert!(worst < 1e-7, "{worst:e}");
    }

    #[test]
    fn ln_cosh_values_and_edges() {
        assert_eq!(ln_cosh(0.0), 0.0);
        assert_eq!(ln_cosh(1e9), 1e9 - LN_2);
        assert_eq!(ln_cosh(f64::INFINITY), f64::INFINITY);
        for i in 0..200_000 {
            let x = f64::from(i) * 1e-4;
            assert_eq!(ln_cosh(x), ln_cosh(-x));
            assert!((ln_cosh(x) - exact(x)).abs() < 2e-9, "{x}");
        }
    }

    #[test]
    fn tanh_is_the_curve_to_140_db() {
        let mut worst = 0.0f64;
        for i in -200_000..=200_000 {
            let x = f64::from(i) * 1e-4;
            worst = worst.max((tanh(x) - libm::tanh(x)).abs());
        }
        assert!(worst < 1e-7, "{worst:e}");
        assert_eq!((tanh(0.0), tanh(f64::NEG_INFINITY)), (0.0, -1.0));
        assert!(tanh(f64::NAN).is_nan());
    }
}
