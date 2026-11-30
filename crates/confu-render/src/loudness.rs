//! Loudness per ITU-R BS.1770-4 / EBU R 128.
//!
//! K-weighting (a high shelf, then a high-pass), mean square over 400 ms
//! blocks with 75% overlap, then:
//!
//! - **momentary**: 400 ms window;
//! - **short-term**: 3 s window;
//! - **integrated**: blocks gated at −70 LUFS absolute, then at 10 LU below
//!   the mean of the surviving blocks.
//!
//! Channels are weighted 1.0 (correct for mono and L/R stereo; surround
//! weights are not needed yet). Ported from the prototype's K-weighting kernel
//! and completed with gating.

/// Reported instead of negative infinity for silence.
pub const SILENCE_LUFS: f64 = -70.0;

/// Direct-form I biquad coefficients (`a0 = 1`).
#[derive(Clone, Copy, Debug, PartialEq)]
pub struct Biquad {
    /// Feed-forward coefficients.
    pub b: [f64; 3],
    /// Feedback coefficients `a1`, `a2`.
    pub a: [f64; 2],
}

/// K-weighting coefficients for a sample rate, derived from the BS.1770
/// analog prototype. At 48 kHz they reproduce the standard's reference table.
pub fn k_weighting(sample_rate: f64) -> [Biquad; 2] {
    use std::f64::consts::PI;

    // Stage 1: high shelf, about +4 dB above ~1.7 kHz.
    let (f0, gain_db, q) = (
        1_681.974_450_955_532,
        3.999_843_853_97,
        0.707_175_236_955_419_3,
    );
    let k = (PI * f0 / sample_rate).tan();
    let vh = 10f64.powf(gain_db / 20.0);
    let vb = vh.powf(0.499_666_774_155);
    let a0 = 1.0 + k / q + k * k;
    let shelf = Biquad {
        b: [
            (vh + vb * k / q + k * k) / a0,
            2.0 * (k * k - vh) / a0,
            (vh - vb * k / q + k * k) / a0,
        ],
        a: [2.0 * (k * k - 1.0) / a0, (1.0 - k / q + k * k) / a0],
    };

    // Stage 2: high-pass at ~38 Hz (the "RLB" curve), unity numerator.
    let (fh, qh) = (38.135_470_876_139_82, 0.500_327_037_325_395_3);
    let k = (PI * fh / sample_rate).tan();
    let a0 = 1.0 + k / qh + k * k;
    let highpass = Biquad {
        b: [1.0, -2.0, 1.0],
        a: [2.0 * (k * k - 1.0) / a0, (1.0 - k / qh + k * k) / a0],
    };
    [shelf, highpass]
}

fn filter(x: &[f32], c: &Biquad) -> Vec<f64> {
    let (mut x1, mut x2, mut y1, mut y2) = (0.0, 0.0, 0.0, 0.0);
    x.iter()
        .map(|&s| {
            let x0 = f64::from(s);
            let y0 = c.b[0] * x0 + c.b[1] * x1 + c.b[2] * x2 - c.a[0] * y1 - c.a[1] * y2;
            (x2, x1, y2, y1) = (x1, x0, y1, y0);
            y0
        })
        .collect()
}

fn filter_f64(x: &[f64], c: &Biquad) -> Vec<f64> {
    let (mut x1, mut x2, mut y1, mut y2) = (0.0, 0.0, 0.0, 0.0);
    x.iter()
        .map(|&x0| {
            let y0 = c.b[0] * x0 + c.b[1] * x1 + c.b[2] * x2 - c.a[0] * y1 - c.a[1] * y2;
            (x2, x1, y2, y1) = (x1, x0, y1, y0);
            y0
        })
        .collect()
}

fn to_lufs(mean_square: f64) -> f64 {
    if mean_square > 0.0 {
        (-0.691 + 10.0 * mean_square.log10()).max(SILENCE_LUFS)
    } else {
        SILENCE_LUFS
    }
}

/// Loudness measurements of a signal.
#[derive(Clone, Copy, Debug, PartialEq)]
pub struct Loudness {
    /// Gated integrated loudness, LUFS.
    pub integrated: f64,
    /// Loudest 400 ms window, LUFS.
    pub momentary_max: f64,
    /// Loudest 3 s window, LUFS (or the whole signal if shorter).
    pub short_term_max: f64,
}

/// Measures loudness of equally long channels (1 = mono, 2 = stereo).
///
/// # Panics
/// If there are no channels or their lengths differ.
pub fn measure(channels: &[&[f32]], sample_rate: f64) -> Loudness {
    assert!(!channels.is_empty(), "at least one channel");
    let len = channels[0].len();
    assert!(channels.iter().all(|c| c.len() == len), "equal lengths");

    // K-weighted squared samples, summed over channels.
    let [shelf, highpass] = k_weighting(sample_rate);
    let mut power = vec![0.0_f64; len];
    for channel in channels {
        let weighted = filter_f64(&filter(channel, &shelf), &highpass);
        for (p, y) in power.iter_mut().zip(&weighted) {
            *p += y * y;
        }
    }

    // Prefix sums make any window's mean square O(1).
    let mut prefix = Vec::with_capacity(len + 1);
    prefix.push(0.0_f64);
    for p in &power {
        prefix.push(prefix.last().unwrap() + p);
    }
    let window_ms =
        |start: usize, width: usize| (prefix[start + width] - prefix[start]) / width as f64;

    let block = (0.4 * sample_rate).round() as usize;
    let hop = block / 4;
    let short = (3.0 * sample_rate).round() as usize;

    let blocks: Vec<f64> = if len >= block {
        (0..=(len - block) / hop)
            .map(|i| window_ms(i * hop, block))
            .collect()
    } else {
        Vec::new()
    };

    let momentary_max = blocks
        .iter()
        .copied()
        .fold(SILENCE_LUFS, |m, b| m.max(to_lufs(b)));
    let short_term_max = if len >= short {
        (0..=(len - short) / hop)
            .map(|i| to_lufs(window_ms(i * hop, short)))
            .fold(SILENCE_LUFS, f64::max)
    } else if len > 0 {
        to_lufs(window_ms(0, len))
    } else {
        SILENCE_LUFS
    };

    // Absolute gate at -70 LUFS, then relative gate 10 LU below the mean.
    let absolute: Vec<f64> = blocks
        .iter()
        .copied()
        .filter(|&b| to_lufs(b) > SILENCE_LUFS)
        .collect();
    let integrated = if absolute.is_empty() {
        SILENCE_LUFS
    } else {
        let mean = absolute.iter().sum::<f64>() / absolute.len() as f64;
        let threshold = to_lufs(mean) - 10.0;
        let gated: Vec<f64> = absolute
            .into_iter()
            .filter(|&b| to_lufs(b) > threshold)
            .collect();
        to_lufs(gated.iter().sum::<f64>() / gated.len().max(1) as f64)
    };

    Loudness {
        integrated,
        momentary_max,
        short_term_max,
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    const SR: f64 = 48_000.0;

    fn sine(dbfs: f64, seconds: f64) -> Vec<f32> {
        let amp = 10f64.powf(dbfs / 20.0);
        (0..(seconds * SR) as usize)
            .map(|i| (amp * (std::f64::consts::TAU * 1_000.0 * i as f64 / SR).sin()) as f32)
            .collect()
    }

    #[test]
    fn derived_coefficients_match_the_bs1770_reference_at_48k() {
        let [shelf, highpass] = k_weighting(48_000.0);
        let reference_shelf = [
            1.535_124_859_586_97,
            -2.691_696_189_406_38,
            1.198_392_810_852_85,
        ];
        let reference_shelf_a = [-1.690_659_293_182_41, 0.732_480_774_215_85];
        let reference_hp_a = [-1.990_047_454_833_98, 0.990_072_250_366_21];
        for (got, want) in shelf.b.iter().zip(reference_shelf) {
            assert!((got - want).abs() < 1e-8, "{got} vs {want}");
        }
        for (got, want) in shelf.a.iter().zip(reference_shelf_a) {
            assert!((got - want).abs() < 1e-8, "{got} vs {want}");
        }
        for (got, want) in highpass.a.iter().zip(reference_hp_a) {
            assert!((got - want).abs() < 1e-8, "{got} vs {want}");
        }
    }

    // EBU Tech 3341, test case 1: stereo 1 kHz sine at -23 dBFS → -23.0 LUFS.
    #[test]
    fn ebu_3341_case_1() {
        let s = sine(-23.0, 20.0);
        let l = measure(&[&s, &s], SR);
        assert!((l.integrated + 23.0).abs() < 0.1, "{l:?}");
    }

    // EBU Tech 3341, test case 2: -33 dBFS → -33.0 LUFS.
    #[test]
    fn ebu_3341_case_2() {
        let s = sine(-33.0, 20.0);
        let l = measure(&[&s, &s], SR);
        assert!((l.integrated + 33.0).abs() < 0.1, "{l:?}");
    }

    // EBU Tech 3341, test case 3: -36 / -23 / -36 dBFS for 10 / 60 / 10 s →
    // -23.0 LUFS; the relative gate removes the quiet parts.
    #[test]
    fn ebu_3341_case_3_relative_gate() {
        let s: Vec<f32> = [sine(-36.0, 10.0), sine(-23.0, 60.0), sine(-36.0, 10.0)].concat();
        let l = measure(&[&s, &s], SR);
        assert!((l.integrated + 23.0).abs() < 0.1, "{l:?}");
    }

    // EBU Tech 3341, test case 5: -26 / -20 / -26 dBFS for 20 / 20.1 / 20 s →
    // -23.0 LUFS (all blocks pass the relative gate).
    #[test]
    fn ebu_3341_case_5() {
        let s: Vec<f32> = [sine(-26.0, 20.0), sine(-20.0, 20.1), sine(-26.0, 20.0)].concat();
        let l = measure(&[&s, &s], SR);
        assert!((l.integrated + 23.0).abs() < 0.1, "{l:?}");
    }

    #[test]
    fn silence_is_gated_out() {
        let tone = sine(-23.0, 10.0);
        let silence = vec![0.0_f32; (10.0 * SR) as usize];
        let s: Vec<f32> = [silence.clone(), tone, silence].concat();
        let l = measure(&[&s, &s], SR);
        // Pure silence is gated out. Blocks straddling the edges are partly
        // silent (~-29 LUFS), clear both gates, and correctly pull the result
        // slightly below the tone's -23.0.
        assert!(l.integrated < -23.0 && l.integrated > -23.2, "{l:?}");
        assert_eq!(measure(&[&[0.0; 48_000]], SR).integrated, SILENCE_LUFS);
    }

    #[test]
    fn mono_full_scale_sine_reads_minus_three() {
        // BS.1770: a 0 dBFS 1 kHz sine in one channel is -3.01 LUFS.
        let s = sine(0.0, 5.0);
        let l = measure(&[&s], SR);
        assert!((l.integrated + 3.01).abs() < 0.1, "{l:?}");
        assert!((l.momentary_max - l.integrated).abs() < 0.1);
    }
}
