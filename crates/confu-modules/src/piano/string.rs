//! One stiff string represented by a travelling-wave feedback loop.

use confu_dsp::math;

const DISPERSION_STAGES: usize = 4;
pub(super) const LOWEST_HZ: f32 = 27.5;

#[derive(Clone, Copy, Debug, Default)]
struct Allpass {
    coefficient: f32,
    state: f32,
}

impl Allpass {
    fn new(coefficient: f32) -> Self {
        Self {
            coefficient,
            state: 0.0,
        }
    }

    #[inline]
    fn tick(&mut self, input: f32) -> f32 {
        let output = self.coefficient * input + self.state;
        let next = input - self.coefficient * output;
        self.state = if next.abs() < 1e-20 { 0.0 } else { next };
        output
    }
}

#[derive(Debug, Default)]
pub(super) struct StringLoop {
    line: Box<[f32]>,
    write: usize,
    written: usize,
    delay: usize,
    fraction: Option<Allpass>,
    dispersion: [Allpass; DISPERSION_STAGES],
    loss: f32,
    low: f32,
    gain: f32,
    damper_loss: f32,
}

fn phase_delay(dc_delay: f32, omega: f32) -> f32 {
    let half = omega * 0.5;
    2.0 * libm::atan2f(dc_delay * math::sin(half), math::cos(half)) / omega
}

fn loss_delay(loss: f32, omega: f32) -> f32 {
    libm::atan2f(loss * math::sin(omega), 1.0 - loss * math::cos(omega)) / omega
}

/// Highest partial frequency the dispersion fit targets: 0.3 of the lowest
/// supported rate, where a first-order cascade still follows a stiff
/// string. A fixed frequency fits the same partial at every rate, so a
/// note's partials do not depend on the rate.
const FIT_HZ: f32 = 13_230.0;

/// Phase delay at `omega` of the allpass `(a + z⁻¹) / (1 + a·z⁻¹)`.
fn allpass_delay(coefficient: f32, omega: f32) -> f32 {
    phase_delay((1.0 - coefficient) / (1.0 + coefficient), omega)
}

/// The rest of a loop `period` samples long at `omega`: whole samples of
/// line, and the coefficient of the first-order allpass that adds the
/// fraction exactly at `omega` (none below a thousandth of a sample).
fn line_delay(period: f32, omega: f32, dispersion: f32, loss: f32) -> (f32, Option<f32>) {
    let short = period
        - DISPERSION_STAGES as f32 * phase_delay(dispersion, omega)
        - loss_delay(loss, omega);
    let whole = libm::floorf(short).max(1.0);
    let fraction = (short - whole).clamp(0.0, 1.0);
    let coefficient = (fraction >= 0.001).then(|| {
        math::sin((1.0 - fraction) * omega * 0.5) / math::sin((1.0 + fraction) * omega * 0.5)
    });
    (whole, coefficient)
}

/// Match the fundamental and one upper partial using a small allpass cascade.
/// The loss pole and the fractional allpass add phase delay too, and the
/// fraction's is exact only at the fundamental, so the fit includes both.
/// The search spans every cascade whose delay fits in half the period, so
/// the loop's own delay stays positive and the fit holds at any rate.
pub(super) fn dispersion(hz: f32, rate: f32, stiffness: f32, loss: f32) -> f32 {
    let partial = libm::floorf((FIT_HZ.min(0.3 * rate) / hz).clamp(2.0, 7.0));
    let stretch = math::sqrt((1.0 + stiffness * partial * partial) / (1.0 + stiffness));
    let period = rate / hz;
    let fundamental = math::TAU / period;
    let upper = fundamental * partial * stretch;
    let required = period * (1.0 - 1.0 / stretch);
    let loss_difference = loss_delay(loss, fundamental) - loss_delay(loss, upper);
    let mut lo = 1.0;
    let mut hi = (period / (DISPERSION_STAGES as f32 * 2.0)).max(1.0);
    for _ in 0..16 {
        let mid = 0.5 * (lo + hi);
        let (_, fraction) = line_delay(period, fundamental, mid, loss);
        let fraction_difference = fraction.map_or(0.0, |a| {
            allpass_delay(a, fundamental) - allpass_delay(a, upper)
        });
        let difference =
            DISPERSION_STAGES as f32 * (phase_delay(mid, fundamental) - phase_delay(mid, upper));
        if difference + loss_difference + fraction_difference < required {
            lo = mid;
        } else {
            hi = mid;
        }
    }
    0.5 * (lo + hi)
}

impl StringLoop {
    pub(super) fn prepare(&mut self, rate: f32) {
        let size = ((rate / (LOWEST_HZ * 0.99)) as usize + 8).next_power_of_two();
        self.line = vec![0.0; size].into_boxed_slice();
    }

    pub(super) fn tune(&mut self, hz: f32, rate: f32, dispersion: f32, loss: f32, decay: f32) {
        let period = rate / hz;
        let omega = math::TAU / period;
        let (whole, fraction) = line_delay(period, omega, dispersion, loss);
        self.delay = (whole as usize).clamp(1, self.line.len() - 1);
        self.fraction = fraction.map(Allpass::new);
        self.dispersion =
            [Allpass::new((1.0 - dispersion) / (1.0 + dispersion)); DISPERSION_STAGES];
        self.loss = loss;
        let pole_gain =
            (1.0 - loss) / math::sqrt(1.0 + loss * loss - 2.0 * loss * math::cos(omega));
        let target = math::pow(0.001, period / (rate * decay));
        // A passive loop cannot amplify DC or any other frequency.
        self.gain = (target / pole_gain).min(0.9999);
        let closed_gain = math::pow(0.001, period / (rate * 0.26));
        self.damper_loss = 1.0 - closed_gain;
        self.write = 0;
        self.written = 0;
        self.low = 0.0;
    }

    #[inline]
    pub(super) fn tick(&mut self, strike: f32, closed: f32) -> f32 {
        let next = strike + self.return_wave(closed);
        self.write_wave(next);
        next
    }

    #[inline]
    pub(super) fn return_wave(&mut self, closed: f32) -> f32 {
        let mask = self.line.len() - 1;
        // A stolen voice can reuse its ring immediately. The unwritten part
        // belongs to the old note and reads as silence until overwritten.
        let mut reflected = if self.written < self.delay {
            self.written += 1;
            0.0
        } else {
            self.line[self.write.wrapping_sub(self.delay) & mask]
        };
        if let Some(allpass) = &mut self.fraction {
            reflected = allpass.tick(reflected);
        }
        for allpass in &mut self.dispersion {
            reflected = allpass.tick(reflected);
        }
        self.low += (1.0 - self.loss) * (reflected - self.low);
        self.gain * (1.0 - self.damper_loss * closed) * self.low
    }

    #[inline]
    pub(super) fn write_wave(&mut self, next: f32) {
        self.line[self.write] = next;
        self.write = (self.write + 1) & (self.line.len() - 1);
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::piano::{inharmonicity, register};
    use core::f64::consts::TAU;

    /// One second of a lone string's ring after an impulse, Hann windowed.
    fn ring(note: f32, rate: f32) -> (f64, f64, Vec<f64>) {
        let hz = math::pitch_to_hz((note - 60.0) / 12.0);
        let stiffness = inharmonicity(register(note));
        let loss = 0.13 - 0.09 * register(note);
        let mut string = StringLoop::default();
        string.prepare(rate);
        string.tune(hz, rate, dispersion(hz, rate, stiffness, loss), loss, 8.0);
        let size = rate as usize;
        let ring = (0..size)
            .map(|n| {
                let window = 0.5 - 0.5 * (TAU * n as f64 / size as f64).cos();
                window * f64::from(string.tick(if n == 0 { 1.0 } else { 0.0 }, 0.0))
            })
            .collect();
        (f64::from(hz), f64::from(stiffness), ring)
    }

    /// Spectral magnitude at `hz`, with a rotating phasor for the sines.
    fn magnitude(x: &[f64], rate: f64, hz: f64) -> f64 {
        let (step_sin, step_cos) = (TAU * hz / rate).sin_cos();
        let (mut c, mut s) = (1.0_f64, 0.0_f64);
        let (mut re, mut im) = (0.0, 0.0);
        for v in x {
            re += v * c;
            im -= v * s;
            (c, s) = (c * step_cos - s * step_sin, s * step_cos + c * step_sin);
        }
        re.hypot(im)
    }

    /// The spectral peak within 4 Hz of `guess`: a grid at a sixteenth of
    /// the main lobe, then a golden-section climb.
    fn peak(x: &[f64], rate: f64, guess: f64) -> f64 {
        let at = |hz| magnitude(x, rate, hz);
        let best = (-16..=16)
            .map(|k| guess + 0.25 * f64::from(k))
            .max_by(|a, b| at(*a).total_cmp(&at(*b)))
            .unwrap();
        let (mut lo, mut hi) = (best - 0.25, best + 0.25);
        for _ in 0..30 {
            let (a, b) = (lo + 0.382 * (hi - lo), lo + 0.618 * (hi - lo));
            if at(a) > at(b) {
                hi = b;
            } else {
                lo = a;
            }
        }
        0.5 * (lo + hi)
    }

    #[test]
    fn a_lone_string_follows_the_stiffness_law_at_every_rate() {
        // The fundamental is tuned exactly and the fit lands one partial on
        // n·f1·√((1 + B·n²) / (1 + B)); the cascade's shape keeps the rest
        // within a cent and a half, the same at every rate.
        for rate in [44_100.0, 48_000.0, 96_000.0] {
            for note in (21..=105).step_by(6).map(|n| n as f32) {
                let (hz, b, ring) = ring(note, rate);
                let rate = f64::from(rate);
                for n in (1..=8).map(f64::from) {
                    let law = n * hz * ((1.0 + b * n * n) / (1.0 + b)).sqrt();
                    if law > 0.45 * rate {
                        break;
                    }
                    let cents = 1200.0 * (peak(&ring, rate, law) / law).log2();
                    let bound = if n == 1.0 { 0.02 } else { 1.5 };
                    assert!(
                        cents.abs() <= bound,
                        "{rate} Hz, note {note}, partial {n}: {cents:+.2} cents"
                    );
                }
            }
        }
    }
}
