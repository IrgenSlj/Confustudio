//! Three aligned bands from two fourth-order Linkwitz–Riley crossovers.

use crate::filter::{Svf, SvfMode};

#[derive(Default)]
struct Crossover {
    first: Svf,
    low: Svf,
    high: Svf,
}

impl Crossover {
    #[cfg_attr(target_arch = "wasm32", inline(never))]
    fn set(&mut self, hz: f32, sample_rate: f32) {
        for section in [&mut self.first, &mut self.low, &mut self.high] {
            section.set(hz, core::f32::consts::FRAC_1_SQRT_2, sample_rate);
        }
    }

    fn reset(&mut self) {
        self.first.reset();
        self.low.reset();
        self.high.reset();
    }

    fn is_silent(&self) -> bool {
        [&self.first, &self.low, &self.high]
            .into_iter()
            .all(Svf::is_silent)
    }

    #[cfg_attr(target_arch = "wasm32", inline(never))]
    fn split(&mut self, sample: f32) -> [f32; 2] {
        let first = self.first.process(sample);
        [
            self.low.tick(first.low, SvfMode::Lowpass),
            self.high.tick(first.high, SvfMode::Highpass),
        ]
    }
}

/// Splits one signal into aligned low, mid and high bands. The recombined
/// response has unity magnitude and the crossovers' all-pass phase.
#[derive(Default)]
pub struct Isolator {
    low: Crossover,
    high: Crossover,
    align_low: Svf,
}

impl Isolator {
    /// Set the two crossover frequencies.
    pub fn set(&mut self, low: f32, high: f32, sample_rate: f32) {
        self.low.set(low, sample_rate);
        self.high.set(high, sample_rate);
        self.align_low
            .set(high, core::f32::consts::FRAC_1_SQRT_2, sample_rate);
    }

    /// Clear all crossover histories.
    pub fn reset(&mut self) {
        self.low.reset();
        self.high.reset();
        self.align_low.reset();
    }

    /// Every filter is silent.
    pub fn is_silent(&self) -> bool {
        self.low.is_silent() && self.high.is_silent() && self.align_low.is_silent()
    }

    /// Return the aligned bands, in ascending frequency order.
    #[cfg_attr(target_arch = "wasm32", inline(never))]
    pub fn split(&mut self, sample: f32) -> [f32; 3] {
        let [low, upper] = self.low.split(sample);
        let [mid, high] = self.high.split(upper);
        // A Linkwitz–Riley pair sums to a second-order Butterworth
        // all-pass. Match that phase on the low branch.
        let low = low - core::f32::consts::SQRT_2 * self.align_low.process(low).band;
        [low, mid, high]
    }
}
