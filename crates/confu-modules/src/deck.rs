//! A paused-by-default deck for a resident canonical PCM asset.

use std::sync::Arc;

use confu_assets::{Key, Sample};
use confu_dsp::{sinc, smooth::LinearRamp};
use confu_sdk::{
    Block, Curve, Family, Module, ModuleDescriptor, ModuleKind, Notch, Page, ParamDescriptor,
    PortDescriptor, PortKind, PrepareContext, ProcessContext, Quality, Smoothing, Unit,
};

const PLAY: usize = 0;
const RATE: usize = 1;
const FADE_MS: f32 = 5.0;

/// A source-frame seek. Writes to zero bind the asset on preparation.
pub const SEEK: usize = 1;

/// A PL-1 source uses its own play state independently of song transport.
pub static DESCRIPTOR: ModuleDescriptor = ModuleDescriptor {
    id: "confu.deck",
    name: "PL-1",
    version: 1,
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
        controls: &["play", "rate"],
        pages: &[Page {
            name: "Playback",
            params: &["play", "rate"],
        }],
    },
};

struct Fade {
    head: u64,
    remaining: u32,
}

/// A position belongs to the source file. Rendering advances it from the
/// engine's frames, alongside any playing groovebox.
pub struct Deck {
    key: Option<Key>,
    sample: Option<Arc<Sample>>,
    /// Bound to a sound since it last ran, so not at rest: it may be told to
    /// play already.
    unheard: bool,
    head: u64,
    pending: Option<u32>,
    fade: Option<Fade>,
    fade_frames: u32,
    playing: bool,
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
            head: 0,
            pending: None,
            fade: None,
            fade_frames: 240,
            playing: false,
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
        self.head = 0;
        self.pending = None;
        self.fade = None;
        self.playing = false;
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
            (SEEK, &[frame])
                if (0.0..=(confu_assets::MAX_SAMPLE_BYTES / 4) as f32).contains(&frame)
                    && frame == (frame as u32) as f32 =>
            {
                self.pending = Some(frame as u32);
            }
            _ => return false,
        }
        true
    }

    fn sample_keys(&self) -> &[Key] {
        self.key.as_slice()
    }

    fn bind_sample(&mut self, _key: &Key, sample: Arc<Sample>) {
        self.sample = Some(sample);
        self.unheard = true;
        self.head = 0;
        self.fade = None;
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
        if playing && !self.playing && self.head == end && self.pending.is_none() {
            self.head = 0;
        }
        self.playing = playing;
        self.level.set_target(if playing { 1.0 } else { 0.0 });
        self.speed.set_target(ctx.params[RATE]);
        let fade_time = self.fade_frames as f32;
        for i in 0..ctx.frames {
            if self.fade.is_none()
                && let Some(frame) = self.pending.take()
            {
                let to = u64::from(frame.min(format.frames)) * sinc::FRAME;
                if self.level.value() > 0.0 && self.head != to {
                    self.fade = Some(Fade {
                        head: self.head,
                        remaining: self.fade_frames,
                    });
                }
                self.head = to;
            }
            let level = self.level.tick();
            if level == 0.0 {
                self.fade = None;
                left[i] = 0.0;
                right[i] = 0.0;
                continue;
            }
            let increment = (scale * f64::from(self.speed.tick())).round().max(1.0) as u64;
            let reader = Read {
                pcm,
                end,
                increment,
                stretch: sinc::stretch_for(increment as f32 / sinc::FRAME as f32),
                fade_phase: fade_time * increment as f32,
                draft: self.quality == Quality::Draft,
            };
            let [mut l, mut r] = reader.next(&mut self.head);
            if let Some(fade) = self.fade.as_mut() {
                let mix = fade.remaining as f32 / fade_time;
                let [old_l, old_r] = reader.next(&mut fade.head);
                l += mix * (old_l - l);
                r += mix * (old_r - r);
                fade.remaining -= 1;
                if fade.remaining == 0 {
                    self.fade = None;
                }
            }
            left[i] = l * level;
            right[i] = r * level;
        }
    }

    fn telemetry(&self, out: &mut [f32]) -> usize {
        let Some(first) = out.first_mut() else {
            return 0;
        };
        *first = (self.head >> 32) as f32;
        1
    }

    fn at_rest(&self) -> bool {
        if self.unheard || self.pending.is_some() || self.fade.is_some() || !self.level.settled() {
            return false;
        }
        let ended = self
            .sample
            .as_ref()
            .is_some_and(|sample| self.head >= u64::from(sample.header().frames) * sinc::FRAME);
        self.level.value() == 0.0 || (ended && self.speed.settled())
    }
}
