//! Exact spectral measurements on bin-aligned signals.
//!
//! The trick that makes these exact: measure an `N`-sample window that holds a
//! whole number of cycles of the fundamental. Then every harmonic sits exactly
//! on a DFT bin and nothing leaks. If additionally the fundamental bin `m` and
//! `N` are coprime, no aliased (folded) component can land on a harmonic bin,
//! so the energy outside the harmonic bins is exactly aliasing plus noise.
//!
//! With `N = sample_rate` (one second) the bin width is 1 Hz, so a prime
//! fundamental such as 1009 Hz at 48 kHz satisfies both conditions.
//!
//! Everything is accumulated in `f64`.

use std::f64::consts::TAU;

/// Squared magnitude `|X_k|^2` of DFT bin `k` over the whole buffer (Goertzel).
pub fn bin_power(x: &[f32], k: usize) -> f64 {
    let n = x.len() as f64;
    let coeff = 2.0 * (TAU * k as f64 / n).cos();
    let (mut s1, mut s2) = (0.0_f64, 0.0_f64);
    for &sample in x {
        let s = f64::from(sample) + coeff * s1 - s2;
        s2 = s1;
        s1 = s;
    }
    (s1 * s1 + s2 * s2 - coeff * s1 * s2).max(0.0)
}

/// Peak amplitude of the sinusoid at bin `k` (exact for bin-aligned tones).
pub fn bin_amplitude(x: &[f32], k: usize) -> f64 {
    2.0 * bin_power(x, k).sqrt() / x.len() as f64
}

/// Mean power contributed by positive-frequency bin `k` (Parseval-normalized,
/// so the powers of all bins sum to the mean square of the signal).
pub fn bin_mean_power(x: &[f32], k: usize) -> f64 {
    let n = x.len() as f64;
    let p = bin_power(x, k) / (n * n);
    if k == 0 || 2 * k == x.len() {
        p
    } else {
        2.0 * p
    }
}

/// Mean square of the signal.
pub fn mean_power(x: &[f32]) -> f64 {
    x.iter().map(|&s| f64::from(s) * f64::from(s)).sum::<f64>() / x.len().max(1) as f64
}

/// Energy split of a periodic signal into fundamental, harmonics and the rest.
#[derive(Clone, Copy, Debug, PartialEq)]
pub struct HarmonicReport {
    /// Mean power at the fundamental bin.
    pub fundamental: f64,
    /// Mean power at harmonic bins 2, 3, … below Nyquist.
    pub harmonics: f64,
    /// Mean power at DC.
    pub dc: f64,
    /// Everything else: aliasing and noise.
    pub other: f64,
}

impl HarmonicReport {
    /// Aliasing (and noise) relative to the wanted harmonic content, in dB.
    /// Lower is better.
    pub fn aliasing_db(&self) -> f64 {
        10.0 * (self.other.max(1e-30) / (self.fundamental + self.harmonics)).log10()
    }

    /// Total harmonic distortion, in dB relative to the fundamental.
    pub fn thd_db(&self) -> f64 {
        10.0 * (self.harmonics.max(1e-30) / self.fundamental).log10()
    }
}

/// Splits `x` (bin-aligned, see module docs) by harmonics of `fundamental_bin`.
///
/// # Panics
/// If `fundamental_bin` is zero or at/above Nyquist.
pub fn harmonic_analysis(x: &[f32], fundamental_bin: usize) -> HarmonicReport {
    let nyquist = x.len() / 2;
    assert!(fundamental_bin > 0 && fundamental_bin < nyquist);
    let total = mean_power(x);
    let dc = bin_mean_power(x, 0);
    let fundamental = bin_mean_power(x, fundamental_bin);
    let harmonics: f64 = (2..)
        .map(|h| h * fundamental_bin)
        .take_while(|&k| k <= nyquist)
        .map(|k| bin_mean_power(x, k))
        .sum();
    HarmonicReport {
        fundamental,
        harmonics,
        dc,
        other: (total - dc - fundamental - harmonics).max(0.0),
    }
}

/// Mean power per positive-frequency bin `0..=N/2` (Parseval-normalized, like
/// [`bin_mean_power`]), via an in-place radix-2 FFT.
///
/// # Panics
/// If the length is not a power of two.
pub fn power_spectrum(x: &[f32]) -> Vec<f64> {
    let n = x.len();
    assert!(n.is_power_of_two(), "FFT length must be a power of two");
    let mut re: Vec<f64> = x.iter().map(|&s| f64::from(s)).collect();
    let mut im = vec![0.0_f64; n];

    // Bit-reversal permutation.
    let bits = n.trailing_zeros();
    for i in 0..n {
        let j = i.reverse_bits() >> (usize::BITS - bits);
        if j > i {
            re.swap(i, j);
        }
    }
    // Butterflies.
    let mut len = 2;
    while len <= n {
        let angle = -TAU / len as f64;
        for start in (0..n).step_by(len) {
            for k in 0..len / 2 {
                let (sin, cos) = (angle * k as f64).sin_cos();
                let (a, b) = (start + k, start + k + len / 2);
                let tr = re[b] * cos - im[b] * sin;
                let ti = re[b] * sin + im[b] * cos;
                re[b] = re[a] - tr;
                im[b] = im[a] - ti;
                re[a] += tr;
                im[a] += ti;
            }
        }
        len <<= 1;
    }

    let scale = 1.0 / (n as f64 * n as f64);
    (0..=n / 2)
        .map(|k| {
            let p = (re[k] * re[k] + im[k] * im[k]) * scale;
            if k == 0 || k == n / 2 { p } else { 2.0 * p }
        })
        .collect()
}

/// Aliasing (and noise) at non-harmonic bins strictly between DC and
/// `max_bin`, relative to the harmonic content, in dB. Use it to measure only
/// the audible band: content folded to just below Nyquist is far less
/// audible than the same energy at 2 kHz.
pub fn aliasing_below_db(x: &[f32], fundamental_bin: usize, max_bin: usize) -> f64 {
    let spectrum = power_spectrum(x);
    let mut wanted = 0.0;
    let mut other = 0.0;
    for (k, p) in spectrum.iter().enumerate().skip(1) {
        if k % fundamental_bin == 0 {
            wanted += p;
        } else if k < max_bin {
            other += p;
        }
    }
    db(other / wanted)
}

/// Average mean power per bin over the inclusive bin range `lo..=hi`.
pub fn band_power(x: &[f32], lo: usize, hi: usize) -> f64 {
    let count = (hi - lo + 1) as f64;
    (lo..=hi).map(|k| bin_mean_power(x, k)).sum::<f64>() / count
}

/// Power ratio in decibels.
pub fn db(power_ratio: f64) -> f64 {
    10.0 * power_ratio.max(1e-30).log10()
}

#[cfg(test)]
mod tests {
    use super::*;

    const N: usize = 48_000;

    fn sine(freq: usize, amp: f64) -> Vec<f32> {
        (0..N)
            .map(|i| (amp * (TAU * freq as f64 * i as f64 / N as f64).sin()) as f32)
            .collect()
    }

    #[test]
    fn measures_a_pure_tone_exactly() {
        let x = sine(1009, 0.5);
        assert!((bin_amplitude(&x, 1009) - 0.5).abs() < 1e-5);
        let r = harmonic_analysis(&x, 1009);
        assert!((r.fundamental - 0.125).abs() < 1e-6, "{r:?}");
        assert!(r.aliasing_db() < -100.0, "{r:?}");
        assert!(r.thd_db() < -100.0, "{r:?}");
    }

    #[test]
    fn separates_harmonics_from_inharmonic_content() {
        let h = sine(1009, 0.5);
        let third = sine(3027, 0.05); // harmonic: -20 dB amplitude
        let alias = sine(1500, 0.005); // not a harmonic: -40 dB amplitude
        let x: Vec<f32> = (0..N).map(|i| h[i] + third[i] + alias[i]).collect();
        let r = harmonic_analysis(&x, 1009);
        assert!((r.thd_db() + 20.0).abs() < 0.01, "thd {}", r.thd_db());
        let expected_alias = db(0.005f64.powi(2) / (0.5f64.powi(2) + 0.05f64.powi(2)));
        assert!(
            (r.aliasing_db() - expected_alias).abs() < 0.1,
            "aliasing {} vs {expected_alias}",
            r.aliasing_db()
        );
    }

    #[test]
    fn fft_matches_goertzel_and_parseval() {
        let n = 4_096;
        let x: Vec<f32> = (0..n)
            .map(|i| {
                let t = i as f64 / n as f64;
                (0.4 * (TAU * 37.0 * t).sin() + 0.1 * (TAU * 900.0 * t).cos() + 0.05) as f32
            })
            .collect();
        let spectrum = power_spectrum(&x);
        for k in [0, 37, 900, 1_234] {
            assert!(
                (spectrum[k] - bin_mean_power(&x, k)).abs() < 1e-9,
                "bin {k}"
            );
        }
        assert!((spectrum.iter().sum::<f64>() - mean_power(&x)).abs() < 1e-9);
    }

    #[test]
    fn audible_band_aliasing_ignores_content_above_the_limit() {
        let n = 65_536;
        let tone = |bin: usize, amp: f64| -> Vec<f32> {
            (0..n)
                .map(|i| (amp * (TAU * bin as f64 * i as f64 / n as f64).sin()) as f32)
                .collect()
        };
        let (f, low, high) = (tone(1_001, 0.5), tone(3_000, 0.005), tone(30_000, 0.05));
        let x: Vec<f32> = (0..n).map(|i| f[i] + low[i] + high[i]).collect();
        // Only the -40 dB component lies below bin 20000.
        let a = aliasing_below_db(&x, 1_001, 20_000);
        assert!((a + 40.0).abs() < 0.05, "{a}");
    }

    #[test]
    fn bin_powers_sum_to_the_signal_power() {
        let a = sine(100, 0.3);
        let b = sine(7000, 0.2);
        let x: Vec<f32> = (0..N).map(|i| a[i] + b[i] + 0.1).collect();
        let parts = bin_mean_power(&x, 0) + bin_mean_power(&x, 100) + bin_mean_power(&x, 7000);
        assert!((parts - mean_power(&x)).abs() < 1e-6);
    }
}
