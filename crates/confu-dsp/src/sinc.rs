//! Band-limited reads of stored audio at any position and speed: the
//! sampler's interpolator.
//!
//! A Kaiser-windowed sinc, 64 taps at unity, read from a table with linear
//! interpolation between its points. Played faster than the source rate
//! (`stretch > 1`), the kernel widens and its cutoff follows `1 / stretch`,
//! so partials that would pass the output's Nyquist are removed instead of
//! folding back. The stretch is capped at [`MAX_STRETCH`] (256 taps); above
//! that the cutoff stays put. Positions outside the audio read as silence.
//! Call [`init`] before the first read.

use core::sync::atomic::{AtomicBool, AtomicU32, Ordering};

/// Kernel half-width in source samples at unity stretch (64 taps).
const ZERO_CROSSINGS: usize = 32;
/// Table points per source sample (linearly interpolated).
const PHASES: usize = 512;
/// Kaiser shape: about 90 dB of stopband.
const BETA: f64 = 9.0;

/// One half (tau >= 0) of the kernel, as `f32` bits, plus a zero pad. It is
/// computed by [`init`] into zeroed memory rather than shipped as data, which
/// keeps 64 KB out of the WASM download. Integer points are exact (1 at 0,
/// 0 elsewhere), so a read on a sample returns that sample.
static KERNEL: [AtomicU32; ZERO_CROSSINGS * PHASES + 2] =
    [const { AtomicU32::new(0) }; ZERO_CROSSINGS * PHASES + 2];
static READY: AtomicBool = AtomicBool::new(false);

fn bessel_i0(x: f64) -> f64 {
    let (mut sum, mut term, half) = (1.0, 1.0, x / 2.0);
    for k in 1..64 {
        term *= half / k as f64;
        sum += term * term;
        if term * term < 1e-21 * sum {
            break;
        }
    }
    sum
}

/// Builds the kernel table once (with `libm`, so it is identical on every
/// platform). Call outside the render path, e.g. in `prepare`; later calls
/// return at once.
pub fn init() {
    if READY.load(Ordering::Acquire) {
        return;
    }
    let z = ZERO_CROSSINGS as f64;
    let norm = bessel_i0(BETA);
    for (i, slot) in KERNEL.iter().enumerate().take(ZERO_CROSSINGS * PHASES + 1) {
        let value = if i % PHASES == 0 {
            if i == 0 { 1.0 } else { 0.0 }
        } else {
            let tau = i as f64 / PHASES as f64;
            let x = core::f64::consts::PI * tau;
            let r = tau / z;
            (libm::sin(x) / x * bessel_i0(BETA * libm::sqrt((1.0 - r * r).max(0.0))) / norm) as f32
        };
        slot.store(value.to_bits(), Ordering::Relaxed);
    }
    READY.store(true, Ordering::Release);
}

#[inline]
fn point(i: usize) -> f32 {
    f32::from_bits(KERNEL[i].load(Ordering::Relaxed))
}

/// The widest kernel: two octaves above the source rate.
pub const MAX_STRETCH: f32 = 4.0;

/// The stretch for a playback speed (source frames per output frame).
#[inline]
pub fn stretch_for(speed: f32) -> f32 {
    speed.clamp(1.0, MAX_STRETCH)
}

/// One source frame in a 32.32 playback position.
pub const FRAME: u64 = 1 << 32;

/// A stereo read at a fixed-point position. At unity speed and an exact
/// frame it preserves the source sample. Both source slices must be nonempty.
#[inline]
pub fn read_fixed(
    pcm: [&[f32]; 2],
    phase: u64,
    increment: u64,
    stretch: f32,
    draft: bool,
) -> [f32; 2] {
    let index = (phase >> 32) as usize;
    let fraction = (phase as u32) as f32 * (1.0 / FRAME as f32);
    if increment == FRAME && fraction == 0.0 {
        pcm.map(|side| side[index.min(side.len() - 1)])
    } else if draft {
        read2_draft(pcm, index, fraction)
    } else {
        read2(pcm, index, fraction, stretch)
    }
}

/// Smallest integer >= `x`, for `x >= 0`.
#[inline]
fn ceil(x: f32) -> isize {
    let i = x as isize;
    if (i as f32) < x { i + 1 } else { i }
}

/// Last table point a tap can reach (one past it is the zero pad).
const LAST: usize = ZERO_CROSSINGS * PHASES;

/// The kernel at `units` = |tau| · PHASES, linearly interpolated; zero at
/// and beyond the kernel's edge.
#[inline]
fn kernel(units: f32) -> f32 {
    let i = (units as usize).min(LAST);
    let f = units - i as f32;
    let a = point(i);
    a + (point(i + 1) - a) * f
}

/// Both channels at `index + frac` by 4-point Hermite: the draft read
/// under overload, a sixteenth of [`read2`]'s taps at unity stretch and less
/// above it. Same position and level, but no band limit, so a sample played
/// faster than its rate may alias. Frames outside `pcm` read as silence.
#[inline]
pub fn read2_draft(pcm: [&[f32]; 2], index: usize, frac: f32) -> [f32; 2] {
    let at = |pcm: &[f32], k: Option<usize>| k.and_then(|k| pcm.get(k)).copied().unwrap_or(0.0);
    pcm.map(|pcm| {
        crate::interp::hermite(
            at(pcm, index.checked_sub(1)),
            at(pcm, Some(index)),
            at(pcm, index.checked_add(1)),
            at(pcm, index.checked_add(2)),
            frac,
        )
    })
}

/// Both channels at `index + frac` (`frac` in `0..1`), band-limited to the
/// source's Nyquist divided by `stretch` (from [`stretch_for`]). The
/// coefficients are normalized to unity gain at DC, so a constant reads back
/// exactly, and a read on a sample at unity stretch returns that sample.
/// Frames outside `pcm` read as silence.
#[inline]
pub fn read2(pcm: [&[f32]; 2], index: usize, frac: f32, stretch: f32) -> [f32; 2] {
    debug_assert!(READY.load(Ordering::Relaxed), "sinc::init was not called");
    let len = pcm[0].len().min(pcm[1].len());
    let reach = ZERO_CROSSINGS as f32 * stretch;
    let scale = PHASES as f32 / stretch;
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
        init();
        let a: [f32; 100] = core::array::from_fn(|i| (i as f32 * 0.37).sin());
        let b: [f32; 100] = core::array::from_fn(|i| (i as f32 * 0.11).cos());
        for i in [0, 1, 31, 50, 98, 99] {
            assert_eq!(read2([&a, &b], i, 0.0, 1.0), [a[i], b[i]], "frame {i}");
        }
    }

    #[test]
    fn a_constant_reads_back_at_any_position_and_stretch() {
        init();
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
        init();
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
