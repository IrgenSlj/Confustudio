//! Band-limited reads of stored audio at any position and speed: the
//! sampler's interpolator.
//!
//! A Kaiser-windowed sinc, 64 taps at unity, read from a table with linear
//! interpolation between its points. Played faster than the source rate
//! (`stretch > 1`), the kernel widens and its cutoff follows `1 / stretch`,
//! so partials that would pass the output's Nyquist are removed instead of
//! folding back. The stretch is capped at [`MAX_STRETCH`] (256 taps); above
//! that the cutoff stays put. Positions outside the audio read as silence.

mod tables {
    include!(concat!(env!("OUT_DIR"), "/sinc_table.rs"));
}

/// The widest kernel: two octaves above the source rate.
pub const MAX_STRETCH: f32 = 4.0;

/// The stretch for a playback speed (source frames per output frame).
#[inline]
pub fn stretch_for(speed: f32) -> f32 {
    speed.clamp(1.0, MAX_STRETCH)
}

/// Smallest integer >= `x`, for `x >= 0`.
#[inline]
fn ceil(x: f32) -> isize {
    let i = x as isize;
    if (i as f32) < x { i + 1 } else { i }
}

/// Last table point a tap can reach (one past it is the zero pad).
const LAST: usize = tables::ZERO_CROSSINGS * tables::PHASES;

/// The kernel at `units` = |tau| · PHASES, linearly interpolated; zero at
/// and beyond the kernel's edge.
#[inline]
fn kernel(units: f32) -> f32 {
    let i = (units as usize).min(LAST);
    let f = units - i as f32;
    let a = tables::KERNEL[i];
    a + (tables::KERNEL[i + 1] - a) * f
}

/// Both channels at `index + frac` (`frac` in `0..1`), band-limited to the
/// source's Nyquist divided by `stretch` (from [`stretch_for`]). The
/// coefficients are normalized to unity gain at DC, so a constant reads back
/// exactly, and a read on a sample at unity stretch returns that sample.
/// Frames outside `pcm` read as silence.
#[inline]
pub fn read2(pcm: [&[f32]; 2], index: usize, frac: f32, stretch: f32) -> [f32; 2] {
    let len = pcm[0].len().min(pcm[1].len());
    let reach = tables::ZERO_CROSSINGS as f32 * stretch;
    let scale = tables::PHASES as f32 / stretch;
    // Taps at `index - m` (m = 1..=before) and `index + m` (m = 0..=after)
    // whose distance from the read position is inside the kernel.
    let before = ceil(reach - frac) - 1;
    let after = ceil(reach + frac) - 1;
    let (mut sum, mut l, mut r) = (0.0_f32, 0.0_f32, 0.0_f32);
    // Right side, from the tap at `index`: distance m - frac.
    let mut units = -frac * scale;
    for m in 0..=after {
        let c = kernel(crate::math::abs(units));
        sum += c;
        if let (Some(&a), Some(&b)) = (
            pcm[0].get(index + m as usize),
            pcm[1].get(index + m as usize),
        ) {
            l += c * a;
            r += c * b;
        }
        units += scale;
    }
    // Left side: distance m + frac.
    let mut units = (1.0 + frac) * scale;
    for m in 1..=before {
        let c = kernel(units);
        sum += c;
        if let Some(j) = index.checked_sub(m as usize)
            && j < len
        {
            l += c * pcm[0][j];
            r += c * pcm[1][j];
        }
        units += scale;
    }
    let g = if sum > 0.0 { 1.0 / sum } else { 0.0 };
    [l * g, r * g]
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn a_read_on_a_sample_at_unity_returns_it_exactly() {
        let a: [f32; 100] = core::array::from_fn(|i| (i as f32 * 0.37).sin());
        let b: [f32; 100] = core::array::from_fn(|i| (i as f32 * 0.11).cos());
        for i in [0, 1, 31, 50, 98, 99] {
            assert_eq!(read2([&a, &b], i, 0.0, 1.0), [a[i], b[i]], "frame {i}");
        }
    }

    #[test]
    fn a_constant_reads_back_at_any_position_and_stretch() {
        let x = [0.25_f32; 600];
        for stretch in [1.0, 1.5, 2.0, MAX_STRETCH] {
            for frac in [0.0, 0.1, 0.5, 0.93] {
                let [l, r] = read2([&x, &x], 300, frac, stretch);
                assert!(
                    (l - 0.25).abs() < 1e-6 && (r - 0.25).abs() < 1e-6,
                    "{stretch} {frac}: {l}"
                );
            }
        }
    }

    #[test]
    fn a_tone_below_the_cutoff_passes_and_one_above_it_is_removed() {
        // Read a sine at fractional positions; compare with the true value.
        let tone = |hz: f32| -> [f32; 4096] {
            core::array::from_fn(|i| (core::f32::consts::TAU * hz * i as f32).sin())
        };
        let low = tone(0.2); // 0.4 of Nyquist
        let mut worst = 0.0_f32;
        for k in 0..200 {
            let t = 1000.0 + k as f32 * 0.37;
            let i = t as usize;
            let y = read2([&low, &low], i, t - i as f32, 1.0)[0];
            worst = worst.max((y - (core::f32::consts::TAU * 0.2 * t).sin()).abs());
        }
        assert!(worst < 3e-4, "passband error {worst}");
        // 0.35 cycles per sample is above the cutoff of an octave-up read.
        let high = tone(0.35);
        let mut peak = 0.0_f32;
        for k in 0..200 {
            let t = 1000.0 + k as f32 * 2.0 + 0.5;
            let i = t as usize;
            peak = peak.max(read2([&high, &high], i, t - i as f32, 2.0)[0].abs());
        }
        assert!(peak < 1e-3, "stopband leak {peak}");
    }
}
