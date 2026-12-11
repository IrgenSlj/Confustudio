//! Fractional reads between samples.

/// 4-point, 3rd-order Hermite (Catmull-Rom) between `x0` (`t = 0`) and `x1`
/// (`t = 1`), with neighbours `xm1` before and `x2` after. Exact for
/// quadratics, continuous slope, far less high-frequency loss than linear
/// when a read position moves (a modulated delay, a pitched sample).
#[inline]
pub fn hermite(xm1: f32, x0: f32, x1: f32, x2: f32, t: f32) -> f32 {
    let c1 = 0.5 * (x1 - xm1);
    let c2 = xm1 - 2.5 * x0 + 2.0 * x1 - 0.5 * x2;
    let c3 = 0.5 * (x2 - xm1) + 1.5 * (x0 - x1);
    ((c3 * t + c2) * t + c1) * t + x0
}

/// The value `delay` samples behind `write` (the slot written next) in the
/// circular buffer `line`, by [`hermite`]. `delay` must be in
/// `2.0..line.len() - 2`. The whole and fractional parts are split before
/// indexing, so the fraction keeps full precision however long the line is.
#[inline]
pub fn read_delay(line: &[f32], write: usize, delay: f32) -> f32 {
    let len = line.len();
    let whole = delay as usize;
    let frac = delay - whole as f32;
    // `ago(k)`: the sample written k samples ago (k >= 1).
    let ago = |k: usize| line[(write + 2 * len - k) % len];
    hermite(
        ago(whole + 2),
        ago(whole + 1),
        ago(whole),
        ago(whole - 1),
        1.0 - frac,
    )
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn hits_the_samples_and_is_exact_for_quadratics() {
        assert_eq!(hermite(1.0, 2.0, 3.0, 4.0, 0.0), 2.0);
        assert_eq!(hermite(1.0, 2.0, 3.0, 4.0, 1.0), 3.0);
        let q = |x: f32| 0.5 * x * x - x + 2.0;
        for i in 0..=10 {
            let t = i as f32 / 10.0;
            let y = hermite(q(-1.0), q(0.0), q(1.0), q(2.0), t);
            assert!((y - q(t)).abs() < 1.0e-5, "{t}: {y} vs {}", q(t));
        }
    }

    #[test]
    fn reads_a_ramp_at_fractional_delays() {
        // line[i] = i, written up to slot 63, so `write` is 64 % len.
        let mut line = [0.0f32; 64];
        for (i, x) in line.iter_mut().enumerate() {
            *x = i as f32;
        }
        let write = 0;
        for delay in [2.0, 2.25, 10.5, 30.75] {
            let y = read_delay(&line, write, delay);
            assert!((y - (64.0 - delay)).abs() < 1.0e-4, "{delay}: {y}");
        }
    }
}
