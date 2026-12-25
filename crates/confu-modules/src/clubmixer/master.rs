//! Program, booth and headphone routing after the channel strips.

use confu_dsp::{
    eq::{Band, Coefs, Shape},
    filter::OnePole,
    isolator::Isolator,
    math,
    smooth::LinearRamp,
};

use super::{
    FADE_MS,
    eq::{Colour, Filter, HIGH_HZ, LOW_HZ, blend, set},
};

const TALK_THRESHOLD: f32 = 0.316_227_76;

struct Mic {
    mode: u8,
    gain: LinearRamp,
    low_cut: OnePole,
    cut: bool,
    eq: [Band; 2],
    coefs: [Coefs; 2],
    db: [f32; 2],
    duck: LinearRamp,
    depth: f32,
    peak: f32,
    release: f32,
    mids_only: bool,
    mids: [Isolator; 2],
}

impl Default for Mic {
    fn default() -> Self {
        Self {
            mode: 0,
            gain: LinearRamp::new(0.0),
            low_cut: OnePole::default(),
            cut: true,
            eq: [Band::ZERO; 2],
            coefs: [Coefs::FLAT; 2],
            db: [0.0; 2],
            duck: LinearRamp::new(1.0),
            depth: math::db_to_gain(-18.0),
            peak: 0.0,
            release: 0.0,
            mids_only: true,
            mids: Default::default(),
        }
    }
}

impl Mic {
    fn prepare(&mut self, rate: f32) {
        self.low_cut.set(80.0, rate);
        self.gain.set_time(FADE_MS, rate);
        self.duck.set_time(FADE_MS, rate);
        // Keep talk-over engaged between successive peaks.
        self.release = math::exp(-1.0 / (0.15 * rate));
        for split in &mut self.mids {
            split.set(LOW_HZ, HIGH_HZ, rate);
        }
    }

    fn set(&mut self, params: &[f32], rate: f32, immediate: bool) {
        self.mode = params[0].round() as u8;
        let level = if self.mode == 0 { 0.0 } else { params[1] };
        set(&mut self.gain, level, immediate);
        self.cut = params[2] >= 0.5;
        let db = [params[3], params[4]];
        if db != self.db {
            self.coefs = [
                Coefs::new(
                    Shape::LowShelf,
                    100.0,
                    core::f32::consts::FRAC_1_SQRT_2,
                    db[0],
                    rate,
                ),
                Coefs::new(
                    Shape::HighShelf,
                    10_000.0,
                    core::f32::consts::FRAC_1_SQRT_2,
                    db[1],
                    rate,
                ),
            ];
            self.db = db;
        }
        self.mids_only = params[5] < 0.5;
        self.depth = math::db_to_gain(params[6]);
        if immediate {
            self.peak = 0.0;
            self.low_cut.reset();
            self.eq = [Band::ZERO; 2];
            self.duck.reset(1.0);
            for split in &mut self.mids {
                split.reset();
            }
        }
    }

    #[cfg_attr(target_arch = "wasm32", inline(never))]
    fn add(&mut self, mut music: [f32; 2], mic: f32) -> [f32; 2] {
        let level = self.gain.tick();
        let mut voice = mic * level;
        let peak = voice.abs().max(self.peak * self.release);
        self.peak = if peak < 1e-20 { 0.0 } else { peak };
        let duck = self.mode == 2 && self.peak >= TALK_THRESHOLD;
        self.duck.set_target(if duck { self.depth } else { 1.0 });
        let last = self.duck.value();
        let gain = self.duck.tick();
        if gain != 1.0 {
            for (channel, split) in music.iter_mut().zip(&mut self.mids) {
                if self.mids_only {
                    let mid = split.split(*channel)[1];
                    *channel += mid * (gain - 1.0);
                } else {
                    *channel *= gain;
                }
            }
        } else if last != 1.0 {
            for split in &mut self.mids {
                split.reset();
            }
        }
        if level == 0.0 {
            return music;
        }
        if self.cut {
            voice = self.low_cut.highpass(voice);
        }
        for (band, coefs) in self.eq.iter_mut().zip(self.coefs) {
            if !coefs.is_flat() {
                voice = band.tick(voice, &coefs);
            }
        }
        [music[0] + voice, music[1] + voice]
    }

    fn active(&self, connected: bool) -> bool {
        (connected && self.mode != 0) || self.gain.value() > 0.0 || self.duck.value() < 1.0
    }
}

pub(super) struct Master {
    gain: LinearRamp,
    booth: LinearRamp,
    cue: LinearRamp,
    phones_level: LinearRamp,
    phones_mix: LinearRamp,
    /// How far cue and master are split, 1 with the cue on the left, −1 with
    /// it on the right: a turn from ear to ear passes through both.
    split: LinearRamp,
    mic: Mic,
    filter: Filter,
}

impl Default for Master {
    fn default() -> Self {
        Self {
            gain: LinearRamp::new(1.0),
            booth: LinearRamp::new(1.0),
            cue: LinearRamp::new(0.0),
            phones_level: LinearRamp::new(0.0),
            phones_mix: LinearRamp::new(0.0),
            split: LinearRamp::new(0.0),
            mic: Mic::default(),
            filter: Filter::default(),
        }
    }
}

impl Master {
    pub(super) fn prepare(&mut self, rate: f32) {
        for ramp in [
            &mut self.gain,
            &mut self.booth,
            &mut self.cue,
            &mut self.phones_level,
            &mut self.phones_mix,
            &mut self.split,
        ] {
            ramp.set_time(FADE_MS, rate);
        }
        self.mic.prepare(rate);
        self.filter.prepare(rate);
    }

    pub(super) fn set(&mut self, params: &[f32], rate: f32, immediate: bool) {
        // The channel and crossfader curve choices are the first two
        // controls in this bank.
        set(
            &mut self.gain,
            params[2] * math::db_to_gain(params[3]),
            immediate,
        );
        self.filter.set(params[4], Colour::default(), immediate);
        set(&mut self.booth, params[5], immediate);
        set(&mut self.cue, params[6], immediate);
        self.mic.set(&params[7..14], rate, immediate);
        set(&mut self.phones_level, params[14], immediate);
        set(&mut self.phones_mix, params[15], immediate);
        let split = [0.0, 1.0, -1.0][(params[16].round() as usize).min(2)];
        set(&mut self.split, split, immediate);
    }

    /// Adds the microphone to the music in `outputs`.
    pub(super) fn speak(
        &mut self,
        frames: usize,
        outputs: &mut [&mut [f32]; 8],
        mic: &[f32],
        connected: bool,
    ) {
        let [left, right, ..] = outputs;
        if self.mic.active(connected) {
            for i in 0..frames {
                [left[i], right[i]] = self.mic.add([left[i], right[i]], mic[i]);
            }
        }
    }

    pub(super) fn process(&mut self, frames: usize, outputs: &mut [&mut [f32]; 8]) {
        let [
            left,
            right,
            cue_left,
            cue_right,
            booth_left,
            booth_right,
            phones_left,
            phones_right,
        ] = outputs;
        for i in 0..frames {
            let mix = self.filter.tick([left[i], right[i]]);
            let booth = self.booth.tick();
            booth_left[i] = mix[0] * booth;
            booth_right[i] = mix[1] * booth;
            let gain = self.gain.tick();
            left[i] = mix[0] * gain;
            right[i] = mix[1] * gain;
            let cue = self.cue.tick();
            if cue != 0.0 {
                cue_left[i] += left[i] * cue;
                cue_right[i] += right[i] * cue;
            }
            let level = self.phones_level.tick();
            let position = self.phones_mix.tick();
            let split = self.split.tick();
            let phones = if level == 0.0 {
                [0.0; 2]
            } else {
                let stereo = [
                    blend(cue_left[i], left[i], position),
                    blend(cue_right[i], right[i], position),
                ];
                let mut mono = [
                    (cue_left[i] + cue_right[i]) * 0.5,
                    (left[i] + right[i]) * 0.5,
                ];
                if split < 0.0 {
                    mono.reverse();
                }
                let split = split.abs();
                core::array::from_fn(|side| clip(blend(stereo[side], mono[side], split) * level))
            };
            [phones_left[i], phones_right[i]] = phones;
        }
    }
}

/// Unity through the useful range, with a continuous knee at −2.5 dBFS.
fn clip(x: f32) -> f32 {
    let extra = (x.abs() - 0.75).max(0.0);
    if extra == 0.0 {
        x
    } else {
        x.signum() * (0.75 + 0.25 * (extra / (0.25 + extra)))
    }
}
