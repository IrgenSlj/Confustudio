//! A paused-by-default deck for a resident canonical PCM asset.

use std::sync::Arc;

use confu_assets::{Key, Sample};
use confu_dsp::{sinc, smooth::LinearRamp};
use confu_sdk::{
    Block, Curve, Family, Module, ModuleDescriptor, ModuleKind, Notch, Page, ParamDescriptor,
    PortDescriptor, PortKind, PrepareContext, ProcessContext, Quality, Smoothing, Unit,
};

use crate::punch::MAX_TAPE_SECONDS;

mod playhead;
#[cfg(test)]
mod tests;

use playhead::Playhead;
/// What a write does by its offset; one to zero binds the source.
pub use playhead::{
    CUES, GO, JUMP, LOOP, LOOP_EXIT, LOOP_IN, LOOP_OUT, MARK, RELEASE, RESTORE, SEEK, TELEMETRY,
};

const PLAY: usize = 0;
const RATE: usize = 1;
const SLIP: usize = 2;
const BRAKE: usize = 3;
const FADE_MS: f32 = 5.0;

/// A PL-1 source uses its own play state independently of song transport.
pub static DESCRIPTOR: ModuleDescriptor = ModuleDescriptor {
    id: "confu.deck",
    name: "PL-1",
    version: 2,
    kind: ModuleKind::Instrument,
    params: &[
        ParamDescriptor {
            id: "play",
            name: "Play",
            unit: Unit::None,
            min: 0.0,
            max: 1.0,
            default: 0.0,
            curve: Curve::Stepped(2),
            smoothing: Smoothing::None,
            labels: &["Paused", "Playing"],
        },
        ParamDescriptor {
            id: "rate",
            name: "Speed",
            unit: Unit::None,
            min: 0.5,
            max: 2.0,
            default: 1.0,
            curve: Curve::Linear,
            smoothing: Smoothing::Linear { ms: FADE_MS },
            labels: &[],
        },
        ParamDescriptor {
            id: "slip",
            name: "Slip",
            unit: Unit::None,
            min: 0.0,
            max: 1.0,
            default: 0.0,
            curve: Curve::Stepped(2),
            smoothing: Smoothing::None,
            labels: &["Off", "On"],
        },
        ParamDescriptor {
            id: "brake",
            name: "Brake",
            unit: Unit::Ms,
            min: 0.0,
            max: 1000.0 * MAX_TAPE_SECONDS,
            default: 0.0,
            curve: Curve::Linear,
            smoothing: Smoothing::None,
            labels: &[],
        },
    ],
    inputs: &[],
    outputs: &[
        PortDescriptor {
            id: "l",
            name: "Left",
            kind: PortKind::Audio,
            channels: 1,
        },
        PortDescriptor {
            id: "r",
            name: "Right",
            kind: PortKind::Audio,
            channels: 1,
        },
    ],
    block: Block {
        family: Family::Sound,
        input: None,
        output: Some(Notch::Sound),
        controls: &["play", "rate", "slip", "brake"],
        pages: &[Page {
            name: "Playback",
            params: &["play", "rate", "slip", "brake"],
        }],
    },
};

/// A position belongs to the source file. Rendering advances it from the
/// engine's frames, alongside any playing groovebox.
pub struct Deck {
    key: Option<Key>,
    sample: Option<Arc<Sample>>,
    /// Bound to a sound since it last ran, so not at rest: it may be told to
    /// play already.
    unheard: bool,
    at: Playhead,
    fade_frames: u32,
    playing: bool,
    /// Its speed follows its level: down after a pause, as the groovebox's
    /// tape stop does, and up again.
    braked: bool,
    sample_rate: f64,
    level: LinearRamp,
    speed: LinearRamp,
    quality: Quality,
}

impl Default for Deck {
    fn default() -> Self {
        Self {
            key: None,
            sample: None,
            unheard: false,
            at: Playhead::default(),
            fade_frames: 240,
            playing: false,
            braked: false,
            sample_rate: 48_000.0,
            level: LinearRamp::new(0.0),
            speed: LinearRamp::new(1.0),
            quality: Quality::Full,
        }
    }
}

struct Read<'a> {
    pcm: [&'a [f32]; 2],
    end: u64,
    increment: u64,
    stretch: f32,
    fade_phase: f32,
    draft: bool,
}

impl Read<'_> {
    fn next(&self, head: &mut u64) -> [f32; 2] {
        if *head >= self.end {
            return [0.0; 2];
        }
        let audio = sinc::read_fixed(self.pcm, *head, self.increment, self.stretch, self.draft);
        let edge = (self.end - *head).saturating_sub(self.increment) as f32;
        let level = (edge / self.fade_phase).min(1.0);
        *head = (*head + self.increment).min(self.end);
        audio.map(|x| x * level)
    }
}

impl Module for Deck {
    fn descriptor(&self) -> &'static ModuleDescriptor {
        &DESCRIPTOR
    }

    fn prepare(&mut self, ctx: &PrepareContext) {
        sinc::init();
        self.sample_rate = f64::from(ctx.sample_rate);
        self.fade_frames = (ctx.sample_rate * FADE_MS * 0.001).round().max(1.0) as u32;
        self.level.set_time(FADE_MS, ctx.sample_rate);
        self.speed.set_time(FADE_MS, ctx.sample_rate);
    }

    fn reset(&mut self, params: &[f32]) {
        self.at.reset();
        (self.playing, self.braked) = (false, false);
        self.level.reset(0.0);
        self.speed.reset(params[RATE]);
    }

    fn write_data(&mut self, offset: usize, data: &[f32]) -> bool {
        match (offset, data) {
            (0, words) if self.key.is_none() => {
                let Some(key) = confu_assets::key_from_words(words) else {
                    return false;
                };
                self.key = Some(key);
            }
            (LOOP | JUMP, &[seconds]) => {
                let Some(sample) = &self.sample else {
                    return false;
                };
                let frames = (seconds * sample.header().rate as f32).round();
                return self.at.write(offset, &[frames]);
            }
            _ => return self.at.write(offset, data),
        }
        true
    }

    fn sample_keys(&self) -> &[Key] {
        self.key.as_slice()
    }

    fn bind_sample(&mut self, _key: &Key, sample: Arc<Sample>) {
        self.sample = Some(sample);
        self.unheard = true;
        self.at.rewind();
        self.level.reset(0.0);
    }

    fn set_quality(&mut self, quality: Quality) {
        self.quality = quality;
    }

    fn process(&mut self, ctx: &mut ProcessContext<'_, '_>) {
        let [left, right] = &mut ctx.outputs else {
            return;
        };
        let Some(sample) = self.sample.as_deref() else {
            left[..ctx.frames].fill(0.0);
            right[..ctx.frames].fill(0.0);
            return;
        };
        self.unheard = false;
        let format = sample.header();
        let end = u64::from(format.frames) * sinc::FRAME;
        let pcm = [sample.channel(0), sample.channel(1)];
        let scale = f64::from(format.rate) / self.sample_rate * sinc::FRAME as f64;
        let playing = ctx.params[PLAY] >= 0.5;
        if playing && !self.playing && self.at.head == end && !self.at.waits() {
            self.at.head = 0;
        }
        self.at.set_slip(ctx.params[SLIP] >= 0.5);
        let rate = self.sample_rate as f32;
        if playing != self.playing {
            // A pause that also jumps, as CUE does, is at once.
            let brake = ctx.params[BRAKE];
            let slows = !playing && brake > FADE_MS && !self.at.waits();
            self.braked |= slows;
            self.level
                .set_time(if slows { brake } else { FADE_MS }, rate);
        } else if !playing && self.braked && self.at.waits() {
            self.level.set_time(FADE_MS, rate);
            self.level.set_target(self.level.value());
        }
        self.playing = playing;
        self.level.set_target(if playing { 1.0 } else { 0.0 });
        self.speed.set_target(ctx.params[RATE]);
        let fade_time = self.fade_frames as f32;
        for i in 0..ctx.frames {
            let heard = self.level.value() > 0.0;
            self.at.turn_over(end, heard, self.fade_frames);
            let level = self.level.tick();
            if level == 0.0 {
                (self.at.fade, self.braked) = (None, false);
                left[i] = 0.0;
                right[i] = 0.0;
                continue;
            }
            let mut speed = self.speed.tick();
            if self.braked {
                speed *= level;
                self.braked = level < 1.0;
            }
            let increment = (scale * f64::from(speed)).round().max(1.0) as u64;
            let reader = Read {
                pcm,
                end,
                increment,
                stretch: sinc::stretch_for(increment as f32 / sinc::FRAME as f32),
                fade_phase: fade_time * increment as f32,
                draft: self.quality == Quality::Draft,
            };
            self.at.slide(increment, end);
            let [mut l, mut r] = reader.next(&mut self.at.head);
            if let Some(fade) = self.at.fade.as_mut() {
                let mix = fade.remaining as f32 / fade_time;
                let [old_l, old_r] = reader.next(&mut fade.head);
                l += mix * (old_l - l);
                r += mix * (old_r - r);
                fade.remaining -= 1;
                if fade.remaining == 0 {
                    self.at.fade = None;
                }
            }
            left[i] = l * level;
            right[i] = r * level;
        }
    }

    fn telemetry(&self, out: &mut [f32]) -> usize {
        self.at.report(out)
    }

    fn at_rest(&self) -> bool {
        if self.unheard || self.at.waits() || self.at.fade.is_some() || !self.level.settled() {
            return false;
        }
        let ended = self
            .sample
            .as_ref()
            .is_some_and(|sample| self.at.head >= u64::from(sample.header().frames) * sinc::FRAME);
        self.level.value() == 0.0 || (ended && !self.at.loops() && self.speed.settled())
    }
}
