//! Channel isolator and shared stereo filter processing.

use confu_dsp::{
    eq::{self, Band, Coefs},
    isolator::Isolator,
    math,
    smooth::LinearRamp,
};

use super::FADE_MS;

// Starting points for the listening pass.
pub(super) const LOW_HZ: f32 = 250.0;
pub(super) const HIGH_HZ: f32 = 2_500.0;

#[cfg_attr(target_arch = "wasm32", inline(never))]
pub(super) fn set(ramp: &mut LinearRamp, value: f32, immediate: bool) {
    if immediate {
        ramp.reset(value);
    } else {
        ramp.set_target(value);
    }
}

pub(super) fn blend(dry: f32, wet: f32, mix: f32) -> f32 {
    if mix == 1.0 {
        wet
    } else {
        dry * (1.0 - mix) + wet * mix
    }
}

pub(super) struct Filter {
    band: [Band; 2],
    coefs: Coefs,
    position: f32,
    mix: LinearRamp,
}

impl Default for Filter {
    fn default() -> Self {
        Self {
            band: [Band::ZERO; 2],
            coefs: Coefs::FLAT,
            position: 0.0,
            mix: LinearRamp::new(0.0),
        }
    }
}

impl Filter {
    #[cfg_attr(target_arch = "wasm32", inline(never))]
    pub(super) fn prepare(&mut self, rate: f32) {
        self.mix.set_time(FADE_MS, rate);
        self.coefs = eq::sweep(self.position, rate);
    }

    #[cfg_attr(target_arch = "wasm32", inline(never))]
    pub(super) fn set(&mut self, position: f32, rate: f32, immediate: bool) {
        if immediate {
            self.band = [Band::ZERO; 2];
        }
        let active = position.abs() > eq::FILTER_DEAD;
        if active && position != self.position {
            self.coefs = eq::sweep(position, rate);
        }
        if active {
            self.position = position;
        }
        set(&mut self.mix, f32::from(active), immediate);
    }

    #[cfg_attr(target_arch = "wasm32", inline(never))]
    pub(super) fn tick(&mut self, stereo: [f32; 2]) -> [f32; 2] {
        let before = self.mix.value();
        let mix = self.mix.tick();
        if mix == 0.0 {
            if before > 0.0 {
                self.band = [Band::ZERO; 2];
            }
            return stereo;
        }
        core::array::from_fn(|i| blend(stereo[i], self.band[i].tick(stereo[i], &self.coefs), mix))
    }
}

pub(super) struct ChannelEq {
    split: [Isolator; 2],
    gain: [LinearRamp; 3],
    db: [f32; 3],
    mix: LinearRamp,
    filter: Filter,
}

impl Default for ChannelEq {
    fn default() -> Self {
        Self {
            split: Default::default(),
            gain: [LinearRamp::new(1.0); 3],
            db: [0.0; 3],
            mix: LinearRamp::new(0.0),
            filter: Filter::default(),
        }
    }
}

impl ChannelEq {
    #[cfg_attr(target_arch = "wasm32", inline(never))]
    pub(super) fn prepare(&mut self, rate: f32) {
        for split in &mut self.split {
            split.set(LOW_HZ, HIGH_HZ, rate);
        }
        for ramp in self.gain.iter_mut().chain([&mut self.mix]) {
            ramp.set_time(FADE_MS, rate);
        }
        self.filter.prepare(rate);
    }

    pub(super) fn set(&mut self, controls: &[f32], rate: f32, immediate: bool) {
        let db = [controls[0], controls[1], controls[2]];
        let dry = db == [0.0; 3];
        if immediate {
            for split in &mut self.split {
                split.reset();
            }
        }
        if immediate || db != self.db {
            for (ramp, db) in self.gain.iter_mut().zip(db) {
                let gain = if db <= -27.0 {
                    0.0
                } else {
                    math::db_to_gain(db.max(-26.0))
                };
                set(ramp, gain, immediate);
            }
            self.db = db;
        }
        set(&mut self.mix, f32::from(!dry), immediate);
        self.filter.set(controls[3], rate, immediate);
    }

    #[cfg_attr(target_arch = "wasm32", inline(never))]
    pub(super) fn tick(&mut self, mut stereo: [f32; 2]) -> [f32; 2] {
        let before = self.mix.value();
        let mix = self.mix.tick();
        if mix > 0.0 {
            let [lo, mid, hi] = self.gain.each_mut().map(LinearRamp::tick);
            for (sample, split) in stereo.iter_mut().zip(&mut self.split) {
                let [l, m, h] = split.split(*sample);
                *sample = blend(*sample, l * lo + m * mid + h * hi, mix);
            }
        } else if before > 0.0 {
            for split in &mut self.split {
                split.reset();
            }
            for gain in &mut self.gain {
                gain.reset(1.0);
            }
        }
        self.filter.tick(stereo)
    }
}
