//! Allocation-free waveform and spectral analysis for instrument displays.

use crate::math;

const HISTORY: usize = 4096;
const FFT: usize = 2048;
/// Min/max pairs across the oscilloscope display.
pub const SCOPE_COLUMNS: usize = 160;
/// Logarithmic display bands between 20 Hz and 20 kHz.
pub const SPECTRUM_BANDS: usize = 64;
/// Display floor in dBFS.
pub const FLOOR_DB: f32 = -96.0;

/// One mono history. A stereo tap presents its left channel so opposite
/// polarities cannot cancel on the scope or spectrum.
pub struct Scope {
    samples: [f32; HISTORY],
    end: usize,
    len: usize,
}

impl Default for Scope {
    fn default() -> Self {
        Self::new()
    }
}

impl Scope {
    /// An empty waveform.
    pub const fn new() -> Self {
        Self {
            samples: [0.0; HISTORY],
            end: 0,
            len: 0,
        }
    }

    /// Discard samples after switching the monitored signal.
    pub fn clear(&mut self) {
        self.end = 0;
        self.len = 0;
    }

    /// Feed samples in render order.
    pub fn push(&mut self, samples: &[f32]) {
        for &sample in samples {
            self.samples[self.end] = sample;
            self.end = (self.end + 1) & (HISTORY - 1);
        }
        self.len = self.len.saturating_add(samples.len()).min(HISTORY);
    }

    /// Sample at a chronological offset from the oldest retained sample.
    fn at(&self, index: usize) -> f32 {
        self.samples[(self.end + HISTORY - self.len + index) & (HISTORY - 1)]
    }

    /// Two note cycles where possible, aligned to the newest rising zero
    /// crossing that has a complete window. Aperiodic material uses a 30 ms
    /// time base. Each column keeps both extrema of its sample interval.
    pub fn columns(&self, rate: f32, hz: f32, out: &mut [f32; SCOPE_COLUMNS * 2]) {
        if self.len < 2 {
            out.fill(0.0);
            return;
        }

        let period = if hz > 0.0 { rate / hz } else { rate * 0.015 };
        let period = (period as usize).clamp(16, 1024);
        let width = (period * 2).max(SCOPE_COLUMNS).min(self.len);
        let latest = self.len - width;
        let earliest = latest.saturating_sub(period * 2);
        let crossing = (earliest..=latest).rev().find(|&index| {
            let previous = self.at(index);
            previous <= 0.0
                && self.at(index + 1) > 0.0
                && (index.saturating_sub(4)..=index).any(|a| self.at(a) < -0.0001)
        });
        let start = crossing.unwrap_or(latest);
        let phase = crossing.map_or(0.0, |index| {
            let a = self.at(index);
            -a / (self.at(index + 1) - a)
        });
        for (column, pair) in out.chunks_exact_mut(2).enumerate() {
            let first = column * width / SCOPE_COLUMNS;
            let end = ((column + 1) * width / SCOPE_COLUMNS).max(first + 1);
            let mut min = f32::INFINITY;
            let mut max = f32::NEG_INFINITY;
            for index in first..end {
                let pos = start + index;
                let sample = self.at(pos);
                let value = sample + (self.at((pos + 1).min(self.len - 1)) - sample) * phase;
                min = min.min(value);
                max = max.max(value);
            }
            pair.copy_from_slice(&[min, max]);
        }
    }
}

/// Hann-windowed FFT, with reusable complex workspace and precomputed roots.
pub struct Spectrum {
    window: [f32; FFT],
    roots: [[f32; 2]; FFT / 2],
    work: [[f32; 2]; FFT],
    power: [f32; FFT / 2 + 1],
    rate: f32,
}

impl Spectrum {
    /// Prepare a spectrum for this sample rate.
    pub fn new(rate: f32) -> Self {
        Self {
            window: core::array::from_fn(|i| {
                0.5 - 0.5 * math::cos(math::TAU * i as f32 / (FFT - 1) as f32)
            }),
            roots: core::array::from_fn(|i| {
                let angle = -math::TAU * i as f32 / FFT as f32;
                [math::cos(angle), math::sin(angle)]
            }),
            work: [[0.0; 2]; FFT],
            power: [0.0; FFT / 2 + 1],
            rate,
        }
    }

    /// The display band of a frequency between 20 Hz and 20 kHz.
    pub fn band_of(hz: f32) -> usize {
        (math::log10(hz / 20.0) * (SPECTRUM_BANDS as f32 / 3.0)) as usize
    }

    /// Peak amplitude per log band in dBFS. Three-bin interpolation
    /// compensates Hann scalloping for tones between FFT bins.
    pub fn bands(&mut self, scope: &Scope, out: &mut [f32; SPECTRUM_BANDS]) {
        out.fill(FLOOR_DB);
        if scope.len < FFT {
            return;
        }
        for i in 0..FFT {
            let reverse = i.reverse_bits() >> (usize::BITS - FFT.trailing_zeros());
            self.work[reverse] = [scope.at(scope.len - FFT + i) * self.window[i], 0.0];
        }
        let mut size = 2;
        while size <= FFT {
            let half = size / 2;
            for chunk in self.work.chunks_exact_mut(size) {
                for j in 0..half {
                    let [wr, wi] = self.roots[j * FFT / size];
                    let [re, im] = chunk[j + half];
                    let b = [re * wr - im * wi, re * wi + im * wr];
                    let a = chunk[j];
                    chunk[j] = [a[0] + b[0], a[1] + b[1]];
                    chunk[j + half] = [a[0] - b[0], a[1] - b[1]];
                }
            }
            size *= 2;
        }
        let scale = 4.0 / (FFT - 1) as f32;
        for (value, [re, im]) in self.power.iter_mut().zip(self.work.iter().copied()) {
            *value = (re * re + im * im) * scale * scale;
        }
        let hz_per_bin = self.rate / FFT as f32;
        let db = |p: f32| 10.0 * math::log10(p.max(1e-16));
        for (i, &[left, mid, right]) in self.power.array_windows::<3>().enumerate() {
            let i = i + 1;
            let mut estimate = db(mid);
            let mut offset = 0.0;
            if mid > 1e-12 && mid >= left && mid >= right {
                let (l, r) = (db(left), db(right));
                let curvature = l - 2.0 * estimate + r;
                if curvature < -1e-5 {
                    offset = (0.5 * (l - r) / curvature).clamp(-0.5, 0.5);
                    estimate -= 0.25 * (l - r) * offset;
                }
            }
            let hz = (i as f32 + offset) * hz_per_bin;
            if (20.0..20_000.0).contains(&hz) {
                let band = Self::band_of(hz).min(SPECTRUM_BANDS - 1);
                out[band] = out[band].max(estimate);
            }
        }
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn rising_trigger_is_stable_across_blocks_and_output_phases() {
        let rate = 48_000.0;
        let hz = 60.0;
        let signal: [f32; 8192] =
            core::array::from_fn(|i| math::sin(math::TAU * hz * i as f32 / rate));
        let render = |size, finish| {
            let mut scope = Scope::new();
            for block in signal[..finish].chunks(size) {
                scope.push(block);
            }
            let mut frame = [0.0; SCOPE_COLUMNS * 2];
            scope.columns(rate, hz, &mut frame);
            frame
        };
        let expected = render(128, 8000);
        assert!(expected[0].abs() < 1e-5);
        assert!(expected[1] > 0.0);
        for size in [1, 17, 128, 512] {
            assert_eq!(render(size, 8000), expected);
            for (a, b) in render(size, 8192).into_iter().zip(expected) {
                assert!((a - b).abs() < 1e-5);
            }
        }
    }

    #[test]
    fn hann_bands_locate_and_measure_off_bin_tones() {
        for rate in [44_100.0, 48_000.0, 96_000.0] {
            let mut spectrum = Spectrum::new(rate);
            for bin in [9.27, 45.49, 310.81] {
                let hz = bin * rate / FFT as f32;
                let mut scope = Scope::new();
                let signal: [f32; FFT] = core::array::from_fn(|i| {
                    0.5 * math::sin(math::TAU * bin * i as f32 / FFT as f32)
                });
                scope.push(&signal);
                let mut bands = [0.0; SPECTRUM_BANDS];
                spectrum.bands(&scope, &mut bands);
                let band = Spectrum::band_of(hz);
                assert!(
                    (bands[band] + 6.0206).abs() < 0.5,
                    "{rate} Hz, band {band}: {}",
                    bands[band]
                );
                assert_eq!(bands[band], bands.into_iter().fold(FLOOR_DB, f32::max));
            }
        }
    }
}
