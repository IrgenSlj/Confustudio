//! Stereo sample playback with a fixed-point cursor and a declicking choke.

use confu_assets::{Key, Sample};
use confu_dsp::{math, sinc, smooth::Smoother};
use confu_sdk::{
    Block, Curve, EventKind, Family, Module, ModuleDescriptor, ModuleKind, Notch, Page,
    ParamDescriptor, PortDescriptor, PortKind, PrepareContext, ProcessContext, Quality, Smoothing,
    Unit,
};
use std::sync::Arc;

const TUNE: usize = 0;
const GATE: usize = 1;
const RELEASE: usize = 2;
const LEVEL: usize = 3;
const PHASE_UNIT: f64 = 4294967296.0;

/// One mono-choke or gated sample voice.
pub static DESCRIPTOR: ModuleDescriptor = ModuleDescriptor {
    id: "confu.sampler",
    name: "Sampler",
    version: 1,
    kind: ModuleKind::Instrument,
    params: &[
        ParamDescriptor {
            id: "tune",
            name: "Tune",
            unit: Unit::Semitones,
            min: -24.0,
            max: 24.0,
            default: 0.0,
            curve: Curve::Linear,
            smoothing: Smoothing::None,
            labels: &[],
        },
        ParamDescriptor {
            id: "gate",
            name: "Playback",
            unit: Unit::None,
            min: 0.0,
            max: 1.0,
            default: 0.0,
            curve: Curve::Stepped(2),
            smoothing: Smoothing::None,
            labels: &["One shot", "Gate"],
        },
        ParamDescriptor {
            id: "release",
            name: "Release",
            unit: Unit::Ms,
            min: 1.0,
            max: 500.0,
            default: 16.0,
            curve: Curve::Exponential,
            smoothing: Smoothing::None,
            labels: &[],
        },
        ParamDescriptor {
            id: "level",
            name: "Level",
            unit: Unit::Percent,
            min: 0.0,
            max: 1.0,
            default: 0.8,
            curve: Curve::Linear,
            smoothing: Smoothing::Linear { ms: 12.0 },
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
        input: Some(Notch::Events),
        output: Some(Notch::Sound),
        controls: &["tune", "gate", "release", "level"],
        pages: &[Page {
            name: "Playback",
            params: &["tune", "gate", "release", "level"],
        }],
    },
};

#[derive(Debug, Default, Clone, Copy)]
struct Cursor {
    phase: u64,
    increment: u64,
    /// Kernel stretch for the playback speed (see `confu_dsp::sinc`).
    stretch: f32,
    fade_phase: u64,
    fade_step: f32,
    gain: f32,
    release: f32,
    note: f32,
    gated: bool,
}

impl Cursor {
    fn start(
        sample: &Sample,
        rate: f32,
        note: f32,
        velocity: f32,
        params: &[f32],
        fade: f64,
    ) -> Self {
        let ratio = math::exp2(note + params[TUNE] / 12.0);
        let increment =
            f64::from(sample.header().rate) / f64::from(rate) * f64::from(ratio) * PHASE_UNIT;
        let increment = increment.round().max(1.0) as u64;
        let fade_phase =
            ((fade * increment as f64) as u64).min(u64::from(sample.header().frames) << 31);
        Self {
            increment,
            stretch: sinc::stretch_for((increment as f64 / PHASE_UNIT) as f32),
            fade_phase,
            fade_step: 1.0 / fade_phase.max(1) as f32,
            gain: velocity,
            note,
            gated: params[GATE] >= 0.5,
            ..Self::default()
        }
    }

    fn mute_in(&mut self, frames: f32) {
        self.release = self.release.max(self.gain / frames.max(1.0));
    }

    #[inline]
    fn tick(&mut self, channels: [&[f32]; 2], end_phase: u64, draft: bool) -> [f32; 2] {
        if self.gain == 0.0 || self.phase >= end_phase {
            self.gain = 0.0;
            return [0.0; 2];
        }
        let index = (self.phase >> 32) as usize;
        let fraction = (self.phase as u32) as f32 * (1.0 / PHASE_UNIT as f32);
        let remaining = (end_phase - self.phase).saturating_sub(self.increment);
        let edge = if remaining < self.fade_phase {
            remaining as f32 * self.fade_step
        } else {
            1.0
        };
        let gain = self.gain * edge;
        // At unity speed every read lands on a frame: the stored samples,
        // bit for bit. Otherwise a band-limited read, or a cubic one in draft.
        let [l, r] = if fraction == 0.0 && self.increment == 1 << 32 {
            let at = |pcm: &[f32]| pcm[index.min(pcm.len() - 1)];
            [at(channels[0]), at(channels[1])]
        } else if draft {
            sinc::read2_draft(channels, index, fraction)
        } else {
            sinc::read2(channels, index, fraction, self.stretch)
        };
        let out = [l * gain, r * gain];
        self.phase = self.phase.saturating_add(self.increment);
        self.gain = (self.gain - self.release).max(0.0);
        out
    }
}

/// A sampler binds its immutable source before rendering.
pub struct Sampler {
    key: Option<Key>,
    sample: Option<Arc<Sample>>,
    main: Cursor,
    tail: Cursor,
    rate: f32,
    level: Smoother,
    quality: Quality,
}

impl Default for Sampler {
    fn default() -> Self {
        Self {
            key: None,
            sample: None,
            main: Cursor::default(),
            tail: Cursor::default(),
            rate: 48000.0,
            level: Smoother::new(
                DESCRIPTOR.params[LEVEL].smoothing,
                DESCRIPTOR.params[LEVEL].default,
                48000.0,
            ),
            quality: Quality::Full,
        }
    }
}

impl Module for Sampler {
    fn descriptor(&self) -> &'static ModuleDescriptor {
        &DESCRIPTOR
    }

    fn prepare(&mut self, ctx: &PrepareContext) {
        sinc::init();
        self.rate = ctx.sample_rate;
        self.level = Smoother::new(
            DESCRIPTOR.params[LEVEL].smoothing,
            DESCRIPTOR.params[LEVEL].default,
            self.rate,
        );
    }

    fn reset(&mut self, params: &[f32]) {
        self.main = Cursor::default();
        self.tail = Cursor::default();
        self.level.reset(params[LEVEL]);
    }

    fn write_data(&mut self, offset: usize, data: &[f32]) -> bool {
        if self.key.is_some()
            || offset != 0
            || data.len() != 16
            || data
                .iter()
                .any(|&v| !(0.0..=65535.0).contains(&v) || v != (v as u16) as f32)
        {
            return false;
        }
        let mut key = [0; 32];
        for (pair, &word) in key.chunks_exact_mut(2).zip(data) {
            pair.copy_from_slice(&(word as u16).to_le_bytes());
        }
        self.key = Some(key);
        true
    }

    fn sample_key(&self) -> Option<Key> {
        self.key
    }

    fn set_quality(&mut self, quality: Quality) {
        self.quality = quality;
    }

    fn bind_sample(&mut self, sample: Arc<Sample>) {
        self.sample = Some(sample);
        self.main = Cursor::default();
        self.tail = Cursor::default();
    }

    fn process(&mut self, ctx: &mut ProcessContext<'_, '_>) {
        let [left, right, ..] = &mut ctx.outputs else {
            return;
        };
        let Some(sample) = self.sample.as_deref() else {
            left[..ctx.frames].fill(0.0);
            right[..ctx.frames].fill(0.0);
            return;
        };
        let params = ctx.params;
        self.level.set_target(params[LEVEL]);
        let channels = [sample.channel(0), sample.channel(1)];
        let header = sample.header();
        let end = u64::from(header.frames) << 32;
        let fade =
            if header.frames > 1 && channels.iter().any(|pcm| pcm[pcm.len() - 1].abs() > 0.001) {
                f64::from(self.rate) * 0.001
            } else {
                0.0
            };
        let draft = self.quality == Quality::Draft;
        let mut events = ctx.events.iter().peekable();
        for i in 0..ctx.frames {
            let mut trig = None;
            while let Some(event) = events.next_if(|e| e.offset as usize == i) {
                match event.kind {
                    EventKind::NoteOn {
                        pitch, velocity, ..
                    } if velocity > 0.0 => {
                        trig = Some((pitch, velocity));
                    }
                    EventKind::NoteOn { pitch, .. } | EventKind::NoteOff { pitch, .. }
                        if self.main.gated && self.main.note == pitch =>
                    {
                        self.main.mute_in(self.rate * params[RELEASE] * 0.001);
                    }
                    EventKind::AllNotesOff => {
                        self.main.mute_in(self.rate * 0.001);
                        self.tail.mute_in(self.rate * 0.001);
                    }
                    _ => {}
                }
            }
            if let Some((pitch, velocity)) = trig {
                if self.main.gain > 0.0 {
                    self.tail = self.main;
                    self.tail.mute_in(self.rate * 0.001);
                }
                self.main = Cursor::start(sample, self.rate, pitch, velocity, params, fade);
            }
            let level = self.level.tick();
            let a = self.main.tick(channels, end, draft);
            let b = self.tail.tick(channels, end, draft);
            left[i] = (a[0] + b[0]) * level;
            right[i] = (a[1] + b[1]) * level;
        }
    }
}
