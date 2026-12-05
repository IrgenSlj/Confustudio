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

/// Match the fundamental and one upper partial using a small allpass cascade.
/// A first-order loss pole adds phase delay too, so both fits include it.
pub(super) fn dispersion(hz: f32, rate: f32, stiffness: f32, loss: f32) -> f32 {
    let partial = libm::floorf((rate * 0.30 / hz).clamp(2.0, 7.0));
    let stretch = math::sqrt((1.0 + stiffness * partial * partial) / (1.0 + stiffness));
    let fundamental = math::TAU * hz / rate;
    let upper = fundamental * partial * stretch;
    let required = rate / hz * (1.0 - 1.0 / stretch);
    let loss_difference = loss_delay(loss, fundamental) - loss_delay(loss, upper);
    let mut lo = 1.0;
    let mut hi = (rate / hz / (DISPERSION_STAGES as f32 * 2.0)).clamp(1.0, 24.0);
    for _ in 0..16 {
        let mid = 0.5 * (lo + hi);
        let difference =
            DISPERSION_STAGES as f32 * (phase_delay(mid, fundamental) - phase_delay(mid, upper));
        if difference + loss_difference < required {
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
        let short = period
            - DISPERSION_STAGES as f32 * phase_delay(dispersion, omega)
            - loss_delay(loss, omega);
        self.delay = (short as usize).clamp(1, self.line.len() - 1);
        let fraction = (short - self.delay as f32).clamp(0.0, 1.0);
        // Solve the first-order allpass phase delay at the note frequency.
        self.fraction = (fraction >= 0.001).then(|| {
            Allpass::new(
                math::sin((1.0 - fraction) * omega * 0.5)
                    / math::sin((1.0 + fraction) * omega * 0.5),
            )
        });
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
