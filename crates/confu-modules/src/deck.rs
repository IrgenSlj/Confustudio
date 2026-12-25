//! A paused-by-default deck for a resident canonical PCM asset.

use std::sync::Arc;

use confu_assets::{Key, Sample};
use confu_dsp::{sinc, smooth::LinearRamp};
use confu_sdk::track::Track;
use confu_sdk::{
    Block, CONTROL_GRID, Curve, Family, Module, ModuleDescriptor, ModuleKind, Notch, PPQ, Page,
    ParamDescriptor, PortDescriptor, PortKind, PrepareContext, ProcessContext, Quality, Smoothing,
    Transport, Unit,
};

use crate::punch::MAX_TAPE_SECONDS;

mod beats;
mod playhead;
#[cfg(test)]
mod tests;

pub use beats::GRID;
/// What a write does by its offset; one to zero binds the source.
pub use playhead::{GO, JUMP, LOOP, LOOP_EXIT, LOOP_IN, LOOP_OUT, MARK, RELEASE, RESTORE, SEEK};
use playhead::{Playhead, nearest};

const PLAY: usize = 0;
const RATE: usize = 1;
const SLIP: usize = 2;
const BRAKE: usize = 3;
const SYNC: usize = 4;
const QUANTIZE: usize = 5;
const MASTER: usize = 6;
const FADE_MS: f32 = 5.0;
/// The speeds a deck plays at.
pub const SPEEDS: core::ops::RangeInclusive<f64> = 0.5..=2.0;
/// Beats a synced deck may be off before it jumps into the beat: 31 ms at 120.
/// Within them it leans: by half of what it is off, [`LEAN`] at most.
const OFF: f64 = 1.0 / 16.0;
const LEAN: f64 = 0.02;

/// A PL-1 source uses its own play state independently of song transport.
pub static DESCRIPTOR: ModuleDescriptor = ModuleDescriptor {
    id: "confu.deck",
    name: "PL-1",
    version: 4,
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
        ParamDescriptor {
            id: "sync",
            name: "Sync",
            unit: Unit::None,
            min: 0.0,
            max: 1.0,
            default: 0.0,
            curve: Curve::Stepped(2),
            smoothing: Smoothing::None,
            labels: &["Off", "On"],
        },
        ParamDescriptor {
            id: "quantize",
            name: "Quantize",
            unit: Unit::None,
            min: 0.0,
            max: 1.0,
            default: 0.0,
            curve: Curve::Stepped(2),
            smoothing: Smoothing::None,
            labels: &["Off", "On"],
        },
        ParamDescriptor {
            id: "master",
            name: "Master",
            unit: Unit::None,
            min: 0.0,
            max: 1.0,
            default: 0.0,
            curve: Curve::Stepped(2),
            smoothing: Smoothing::None,
            labels: &["Off", "On"],
        },
    ],
    // Where the deck that leads is in its beat, if one does.
    inputs: &[
        PortDescriptor {
            id: "tempo",
            name: "Tempo",
            kind: PortKind::Control,
            channels: 1,
        },
        PortDescriptor {
            id: "beat",
            name: "Beat",
            kind: PortKind::Control,
            channels: 1,
        },
    ],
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
        // Under MASTER: its beats a minute, 0 for none, and how far it is
        // through one, below 0 while it stands.
        PortDescriptor {
            id: "tempo",
            name: "Tempo",
            kind: PortKind::Control,
            channels: 1,
        },
        PortDescriptor {
            id: "beat",
            name: "Beat",
            kind: PortKind::Control,
            channels: 1,
        },
    ],
    block: Block {
        family: Family::Sound,
        input: None,
        output: Some(Notch::Sound),
        controls: &[
            "play", "rate", "slip", "brake", "sync", "quantize", "master",
        ],
        pages: &[Page {
            name: "Playback",
            params: &[
                "play", "rate", "slip", "brake", "sync", "quantize", "master",
            ],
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
    /// Other decks may follow it, so it says where it is while it stands too.
    leads: bool,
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
            leads: false,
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

/// The speed at which a deck whose beat lasts `own` seconds keeps the tempo
/// `tempo`; none that it can play at.
#[must_use]
pub fn synced(own: f64, tempo: f64) -> Option<f64> {
    Some(own * tempo / 60.0).filter(|speed| SPEEDS.contains(speed))
}

/// What a synced deck follows: the deck that leads, or else the song.
struct Lead<'a> {
    song: &'a Transport,
    /// The leading deck's tempo and beat, frame by frame of this block.
    deck: Option<[&'a [f32]; 2]>,
    /// Frames a second of the deck's source.
    rate: f64,
    on: bool,
    playing: bool,
}

impl Lead<'_> {
    fn tempo(&self, frame: u64) -> f64 {
        let song = || self.song.tempo_at(frame);
        (self.deck).map_or_else(song, |[tempo, _]| self.here(tempo, frame))
    }

    fn here(&self, of: &[f32], frame: u64) -> f64 {
        f64::from(of[(frame - self.song.frame) as usize])
    }

    /// The deck's speed at an engine frame, its own beat so many frames long.
    fn speed(&self, frame: u64, length: f64) -> Option<f64> {
        synced(length / self.rate, self.tempo(frame)).filter(|_| self.on)
    }

    /// The beat what leads is on, while both play.
    fn beat(&self, frame: u64, length: f64) -> Option<f64> {
        self.speed(frame, length).filter(|_| self.playing)?;
        if let Some([_, beat]) = self.deck {
            return Some(self.here(beat, frame)).filter(|&beat| beat >= 0.0);
        }
        (self.song.playing).then(|| self.song.tick_at(frame) / PPQ)
    }

    /// The speed to play at from an engine frame on: the one that leads,
    /// leaning into its beat, or the deck's `own`.
    fn pace(&self, at: &mut Playhead, frame: u64, own: f32) -> f32 {
        let Some((beat, length)) = at.beats.at(at.head) else {
            return own;
        };
        let Some(speed) = self.speed(frame, length) else {
            return own;
        };
        // A loop keeps its own length, and a jump under way lands in the beat.
        let steady = !at.loops() && !at.waits() && at.fade.is_none();
        let miss = (self.beat(frame, length).filter(|_| steady)).map_or(0.0, |led| {
            let miss = led - beat;
            miss - nearest(miss)
        });
        if miss.abs() > OFF {
            at.fall_in();
            return speed as f32;
        }
        (speed * (1.0 + (0.5 * miss).clamp(-LEAN, LEAN))) as f32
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
            (GRID, words) => return self.at.beats.write(words),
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
        let leads = ctx.params[MASTER] >= 0.5;
        if !leads || self.sample.is_none() {
            for said in &mut ctx.outputs[2..] {
                said[..ctx.frames].fill(0.0);
            }
        }
        let [left, right, tempo, beat] = &mut ctx.outputs else {
            return;
        };
        let Some(sample) = self.sample.as_deref() else {
            left[..ctx.frames].fill(0.0);
            right[..ctx.frames].fill(0.0);
            return;
        };
        self.unheard = false;
        self.leads = leads;
        let format = sample.header();
        let end = u64::from(format.frames) * sinc::FRAME;
        let pcm = [sample.channel(0), sample.channel(1)];
        let scale = f64::from(format.rate) / self.sample_rate * sinc::FRAME as f64;
        let playing = ctx.params[PLAY] >= 0.5;
        if playing && !self.playing && self.at.head == end && !self.at.waits() {
            self.at.head = 0;
        }
        self.at.set_slip(ctx.params[SLIP] >= 0.5);
        self.at.quantize = playing && ctx.params[QUANTIZE] >= 0.5;
        let lead = Lead {
            song: ctx.transport,
            deck: (ctx.connected_inputs == 3).then(|| [ctx.inputs[0], ctx.inputs[1]]),
            rate: f64::from(format.rate),
            on: ctx.params[SYNC] >= 0.5,
            playing,
        };
        if lead.on && playing && !self.playing && !self.at.loops() {
            self.at.fall_in();
            if self.level.value() == 0.0 {
                let speed = lead.pace(&mut self.at, ctx.transport.frame, ctx.params[RATE]);
                self.speed.reset(speed);
            }
        }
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
        if !lead.on {
            self.speed.set_target(ctx.params[RATE]);
        }
        let fade_time = self.fade_frames as f32;
        for i in 0..ctx.frames {
            let frame = ctx.transport.frame + i as u64;
            if lead.on && frame.is_multiple_of(CONTROL_GRID) {
                let speed = lead.pace(&mut self.at, frame, ctx.params[RATE]);
                self.speed.set_target(speed);
            }
            let fade = (self.level.value() > 0.0, self.fade_frames);
            (self.at).turn_over(end, fade, |length| lead.beat(frame, length));
            if leads {
                let own = self.at.beats.at(self.at.head);
                let says = own.map(|(at, length)| {
                    let tempo = 60.0 * lead.rate / length * f64::from(self.speed.target());
                    (tempo, if playing { at.rem_euclid(1.0) } else { -1.0 })
                });
                let (bpm, at) = says.unwrap_or_default();
                (tempo[i], beat[i]) = (bpm as f32, at as f32);
            }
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

    fn track(&self) -> Option<Track> {
        Some(self.at.track())
    }

    fn at_rest(&self) -> bool {
        if self.leads
            || self.unheard
            || self.at.waits()
            || self.at.fade.is_some()
            || !self.level.settled()
        {
            return false;
        }
        let ended = self
            .sample
            .as_ref()
            .is_some_and(|sample| self.at.head >= u64::from(sample.header().frames) * sinc::FRAME);
        self.level.value() == 0.0 || (ended && !self.at.loops() && self.speed.settled())
    }
}
