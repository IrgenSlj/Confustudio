//! Stereo playback of recordings: a piece a pad, or one piece over the keys.
//!
//! Each data entry is a [`Region`]: the key of a recording as sixteen words,
//! then, for a piece of it, its pad, first and end frame, tune and gain.

use crate::bends::{self, Bends};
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
const START: usize = 4;
const LENGTH: usize = 5;
const ATTACK: usize = 6;
const REVERSE: usize = 7;
const VOICES: usize = 8;
const CHARACTER: usize = 9;
const LOOP: usize = 10;
const LOOP_FROM: usize = 11;
const BLEND: usize = 12;

/// Pieces a sampler holds: four banks of sixteen pads.
pub const REGIONS: usize = 64;
/// The pitch, in octaves, past every key's: from here on a note plays the
/// whole recording of the piece in that place, so `WHOLE + 2.0` the third's,
/// for someone who cuts it by ear.
pub const WHOLE: f32 = 64.0;
/// Notes that sound together.
const POLY: usize = 8;
/// Those, and what a cut one still fades out in.
const CURSORS: usize = 2 * POLY;
/// Frames between two looks at how far a note is bent.
const CONTROL_RATE: u32 = 16;
/// How long a note that is cut takes to fall silent, in seconds.
const CUT: f32 = 0.001;
/// Samples a second that HARD and CRUNCH keep of a recording.
const HARD_RATE: f32 = 40_000.0;
const CRUNCH_RATE: f32 = 26_040.0;
/// The shortest loop, in frames of the recording.
const LEAST_LOOP: u32 = 64;
/// Words of a recording's key, and of an entry that says which piece.
const KEY_WORDS: usize = 16;
const ENTRY_WORDS: usize = KEY_WORDS + 7;

const fn plain(
    id: &'static str,
    name: &'static str,
    unit: Unit,
    (min, max, default): (f32, f32, f32),
    curve: Curve,
    labels: &'static [&'static str],
) -> ParamDescriptor {
    ParamDescriptor {
        id,
        name,
        unit,
        min,
        max,
        default,
        curve,
        smoothing: Smoothing::None,
        labels,
    }
}

/// The recordings of one song sound, on the pads or over the keys.
pub static DESCRIPTOR: ModuleDescriptor = ModuleDescriptor {
    id: "confu.sampler",
    name: "Sampler",
    version: 4,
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
        plain(
            "start",
            "Start",
            Unit::Percent,
            (0.0, 1.0, 0.0),
            Curve::Linear,
            &[],
        ),
        plain(
            "length",
            "Length",
            Unit::Percent,
            (0.0, 1.0, 1.0),
            Curve::Linear,
            &[],
        ),
        plain(
            "attack",
            "Attack",
            Unit::Ms,
            (0.0, 500.0, 0.0),
            Curve::Linear,
            &[],
        ),
        plain(
            "reverse",
            "Reverse",
            Unit::None,
            (0.0, 1.0, 0.0),
            Curve::Stepped(2),
            &["Off", "On"],
        ),
        plain(
            "voices",
            "Voices",
            Unit::None,
            (0.0, 1.0, 0.0),
            Curve::Stepped(2),
            &["Many", "One"],
        ),
        plain(
            "character",
            "Character",
            Unit::None,
            (0.0, 2.0, 0.0),
            Curve::Stepped(3),
            &["Clean", "Hard", "Crunch"],
        ),
        plain(
            "loop",
            "Loop",
            Unit::None,
            (0.0, 2.0, 0.0),
            Curve::Stepped(3),
            &["Off", "Round", "Back"],
        ),
        plain(
            "loop_from",
            "Loop from",
            Unit::Percent,
            (0.0, 1.0, 0.0),
            Curve::Linear,
            &[],
        ),
        plain(
            "blend",
            "Blend",
            Unit::Percent,
            (0.0, 1.0, 0.1),
            Curve::Linear,
            &[],
        ),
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
        pages: &[
            Page {
                name: "Sound",
                params: &["start", "length", "tune", "reverse", "character"],
            },
            Page {
                name: "Playback",
                params: &["gate", "attack", "release", "voices", "level"],
            },
            Page {
                name: "Loop",
                params: &["loop", "loop_from", "blend"],
            },
        ],
    },
};

/// A piece of a recording.
#[derive(Debug, Default, Clone, Copy)]
struct Region {
    /// Its recording's place in [`Sampler::keys`].
    recording: u8,
    /// The semitone above C4 that plays it at its own pitch; none plays it
    /// over the keys.
    pad: Option<u8>,
    start: u32,
    /// The frame after its last; 0 is the recording's end.
    end: u32,
    /// In octaves.
    tune: f32,
    gain: f32,
}

/// How a note reads its recording.
#[derive(Debug, Default, Clone, Copy)]
enum Character {
    /// As it was recorded.
    #[default]
    Clean,
    /// A top that closes at 40 kHz's, and 12 bits on an uneven scale: the
    /// noise follows the sound.
    Hard,
    /// 26 kHz and 12 even bits, tuned by dropping or repeating samples.
    Crunch(Crunch),
}

/// Where a note is among the samples a crunchy machine keeps, all but
/// `grid` 32.32 fixed point.
#[derive(Debug, Default, Clone, Copy)]
struct Crunch {
    /// Frames of the recording to one of the machine's.
    grid: u64,
    /// The machine's sample that sounds next, and how far each goes.
    at: u64,
    speed: u64,
    /// How far the output is into the sample that sounds, and how much of
    /// one each output frame lasts.
    clock: u64,
    tick: u64,
    /// The sample last read, and what it holds.
    read: Option<u64>,
    held: [f32; 2],
    /// The output frame before: an edge rounds the frame on either side.
    last: [f32; 2],
}

impl Crunch {
    fn new(recorded: f32, rate: f32, ratio: f32) -> Self {
        let fixed = |x: f64| (x * sinc::FRAME as f64) as u64;
        Self {
            grid: fixed(f64::from(recorded) / f64::from(CRUNCH_RATE)),
            speed: fixed(f64::from(ratio)),
            clock: sinc::FRAME,
            tick: fixed(f64::from(CRUNCH_RATE) / f64::from(rate)).min(sinc::FRAME),
            ..Self::default()
        }
    }

    /// The next output frame, one late. `read` gives the recording so many
    /// 32.32 frames on. The machine holds each sample until the next; an
    /// edge between two output frames is rounded over both, or it would
    /// alias into tones no such machine makes.
    #[inline]
    fn tick(&mut self, read: impl FnOnce(u64) -> [f32; 2]) -> [f32; 2] {
        self.clock += self.tick;
        let (before, mut out) = (self.held, self.last);
        self.last = before;
        if self.clock < sinc::FRAME {
            return out;
        }
        self.clock -= sinc::FRAME;
        let sample = self.at >> 32;
        self.at += self.speed;
        if self.read != Some(sample) {
            self.read = Some(sample);
            let even = |x: f32| math::floor(f64::from(x) * 2048.0 + 0.5) as f32 / 2048.0;
            self.held = read(sample.saturating_mul(self.grid)).map(|x| even(x.clamp(-1.0, 1.0)));
            let since = self.clock as f32 / self.tick as f32;
            let until = 1.0 - since;
            for side in 0..2 {
                let edge = 0.5 * (self.held[side] - before[side]);
                out[side] += edge * since * since;
                self.last[side] = self.held[side] - edge * until * until;
            }
        }
        out
    }
}

/// `x` in 12 bits on an uneven scale: a sign, three bits that say how loud
/// and eight that say where, in 128ths of full scale at its quietest.
#[inline]
fn uneven(x: f32) -> f32 {
    let x = x.clamp(-1.0, 1.0);
    if math::abs(x) < 1.0 / 128.0 {
        let step = 32_768.0;
        return math::floor(f64::from(x * step) + 0.5) as f32 / step;
    }
    f32::from_bits((x.to_bits() + (1 << 14)) & !((1 << 15) - 1))
}

/// Where a note reads its recording, in 32.32 frames.
#[derive(Debug, Default, Clone, Copy)]
struct Path {
    /// The first frame of the piece and its last, and how long it is.
    from: u64,
    last: u64,
    length: u64,
    reverse: bool,
    /// How far on its loop begins, and how long that is; 0 for none.
    turn: u64,
    round: u64,
    /// Whether every other round goes backwards.
    back: bool,
    /// The end of a round that fades: into what comes before the loop, or
    /// out where there is nothing.
    fade: u64,
    fade_step: f32,
    blends: bool,
}

impl Path {
    /// What sounds so `far` on, as `read` has it of a place.
    #[inline]
    fn heard(&self, far: u64, read: impl Fn(u64) -> [f32; 2]) -> [f32; 2] {
        let read = |far: u64| {
            read(match self.reverse {
                true => self.last.saturating_sub(far),
                false => self.from + far,
            })
        };
        if self.round == 0 || far < self.turn {
            return read(far);
        }
        let on = far - self.turn;
        if self.back {
            // The first and the last frame of the loop sound once a turn.
            let way = self.round - sinc::FRAME;
            let on = on % (2 * way);
            return read(self.turn + on.min(2 * way - on));
        }
        let at = self.turn + on % self.round;
        let left = self.length - at;
        if left >= self.fade {
            return read(at);
        }
        let out = left as f32 * self.fade_step;
        let end = read(at).map(|x| x * out);
        if !self.blends {
            return end;
        }
        let start = read(at - self.round);
        [0, 1].map(|c| end[c] + start[c] * (1.0 - out))
    }
}

/// How fast a note plays while its key is not bent.
#[derive(Debug, Default, Clone, Copy)]
struct Straight {
    increment: u64,
    /// Frames of the recording to one of the output, and the least its
    /// kernel is stretched for.
    speed: f32,
    least: f32,
    /// A crunchy machine's own speed.
    crunch: u64,
}

/// One note.
#[derive(Debug, Default, Clone, Copy)]
struct Cursor {
    recording: u8,
    path: Path,
    /// How far it is.
    phase: u64,
    increment: u64,
    /// Kernel stretch for the playback speed (see `confu_dsp::sinc`).
    stretch: f32,
    straight: Straight,
    /// How far its key has bent it, in octaves, and the frames until that
    /// is looked at again.
    bent: Option<f32>,
    control: usize,
    character: Character,
    gain: f32,
    rise: f32,
    peak: f32,
    release: f32,
    note: f32,
    gated: bool,
    /// Its key or pad is still down.
    down: bool,
    /// Starts since the sampler began, to find the oldest.
    age: u32,
}

impl Cursor {
    fn sounds(&self) -> bool {
        self.peak > 0.0
    }

    fn holds(&self) -> bool {
        self.sounds() && self.release == 0.0
    }

    fn mute_in(&mut self, frames: f32) {
        if self.sounds() {
            let step = self.gain.max(self.rise) / frames.max(1.0);
            // A step that rounds to nothing would let the note sound on for ever.
            self.release = self.release.max(step).max(f32::MIN_POSITIVE);
        }
    }

    /// Plays `octaves` away from where its key was struck.
    #[inline(never)]
    fn bend(&mut self, octaves: f32) {
        if self.bent.replace(octaves).unwrap_or(0.0) == octaves {
            return;
        }
        let Straight {
            increment,
            speed,
            least,
            crunch,
        } = self.straight;
        let ratio = math::exp2(octaves);
        let faster = |x: u64| ((x as f64 * f64::from(ratio)).round() as u64).max(1);
        self.increment = faster(increment);
        self.stretch = sinc::stretch_for((speed * ratio).max(least));
        if let Character::Crunch(machine) = &mut self.character {
            machine.speed = faster(crunch);
        }
    }

    #[inline]
    fn tick(&mut self, channels: [&[f32]; 2], draft: bool) -> [f32; 2] {
        let path = self.path;
        let mut edge = 1.0;
        if path.round == 0 {
            if self.phase >= path.length {
                self.peak = 0.0;
                return [0.0; 2];
            }
            let left = (path.length - self.phase).saturating_sub(self.increment);
            if left < path.fade {
                edge = left as f32 * path.fade_step;
            }
        }
        if self.release > 0.0 {
            self.gain -= self.release;
            if self.gain <= 0.0 {
                self.peak = 0.0;
                return [0.0; 2];
            }
        }
        let gain = self.gain * edge;
        let (far, stretch, increment) = (self.phase, self.stretch, self.increment);
        // A step of 0 keeps the kernel's top closed on a whole frame too.
        let closed = |at| sinc::read_fixed(channels, at, 0, stretch, draft);
        let open = |at| sinc::read_fixed(channels, at, increment, stretch, draft);
        let [l, r] = match &mut self.character {
            Character::Clean => path.heard(far, open),
            Character::Hard => path.heard(far, closed).map(uneven),
            Character::Crunch(machine) => machine.tick(|far| path.heard(far, closed)),
        };
        self.phase = self.phase.saturating_add(self.increment);
        if self.release == 0.0 {
            self.gain = (self.gain + self.rise).min(self.peak);
        }
        [l * gain, r * gain]
    }
}

/// A sampler is given its recordings before rendering, or as they arrive.
pub struct Sampler {
    /// Each recording once.
    keys: [Key; REGIONS],
    recordings: [Option<Arc<Sample>>; REGIONS],
    held: usize,
    regions: [Option<Region>; REGIONS],
    cursors: [Cursor; CURSORS],
    starts: u32,
    /// The keys' own bends.
    bends: Bends,
    rate: f32,
    level: Smoother,
    quality: Quality,
}

impl Default for Sampler {
    fn default() -> Self {
        Self {
            keys: [[0; 32]; REGIONS],
            recordings: [const { None }; REGIONS],
            held: 0,
            regions: [None; REGIONS],
            cursors: [Cursor::default(); CURSORS],
            starts: 0,
            bends: Bends::NONE,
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

impl Sampler {
    /// Cuts notes until `most` sound: those let go first, the oldest of them.
    fn leave(&mut self, most: usize) {
        while self.cursors.iter().filter(|c| c.holds()).count() > most {
            let holding = self.cursors.iter_mut().filter(|c| c.holds());
            let next = holding.min_by_key(|c| (c.down, c.age)).expect("one holds");
            next.mute_in(self.rate * CUT);
        }
    }

    /// The piece `pitch` plays, and the octaves it is moved by: its pad's,
    /// or else the one over the keys. From [`WHOLE`] on it is all of a
    /// piece's recording.
    fn region(&self, pitch: f32) -> Option<(Region, f32)> {
        if pitch >= WHOLE {
            let piece = (*self.regions.get((pitch - WHOLE) as usize)?)?;
            let (start, end) = (0, 0);
            return Some((
                Region {
                    start,
                    end,
                    ..piece
                },
                0.0,
            ));
        }
        let pad = math::floor(f64::from(pitch) * 12.0 + 0.5) as f32;
        let regions = || self.regions.iter().flatten();
        let own = regions().find(|r| r.pad.is_some_and(|p| f32::from(p) == pad));
        let own = own.map(|r| (*r, 0.0));
        own.or_else(|| regions().find(|r| r.pad.is_none()).map(|r| (*r, pitch)))
    }

    fn start(&mut self, pitch: f32, velocity: f32, params: &[f32]) {
        let Some((region, moved)) = self.region(pitch) else {
            return;
        };
        // All of a recording: forwards, once, and no longer than it is held.
        let mut all = [0.0; DESCRIPTOR.params.len()];
        let params = if pitch >= WHOLE {
            all.copy_from_slice(params);
            for (id, value) in [
                (GATE, 1.0),
                (START, 0.0),
                (LENGTH, 1.0),
                (REVERSE, 0.0),
                (LOOP, 0.0),
            ] {
                all[id] = value;
            }
            &all
        } else {
            params
        };
        let Some(sample) = self.recordings[usize::from(region.recording)].as_deref() else {
            return;
        };
        let header = sample.header();
        let last = match region.end {
            0 => header.frames,
            end => end.min(header.frames),
        };
        let whole = last.saturating_sub(region.start);
        let skipped = (f64::from(whole) * f64::from(params[START])) as u32;
        let left = f64::from(whole - skipped) * f64::from(params[LENGTH]);
        let frames = (math::ceil(left) as u32).min(whole - skipped);
        let gain = velocity * region.gain;
        if frames == 0 || gain <= 0.0 {
            return;
        }
        let reverse = params[REVERSE] >= 0.5;
        let from = if reverse {
            last - skipped - frames
        } else {
            region.start + skipped
        };
        let ratio = math::exp2(moved + region.tune + params[TUNE] / 12.0);
        let increment =
            f64::from(header.rate) / f64::from(self.rate) * f64::from(ratio) * sinc::FRAME as f64;
        let increment = increment.round().max(1.0) as u64;
        let length = u64::from(frames) << 32;
        // The part of it that goes round, and the end of each round that
        // blends into what comes before.
        let looped = params[LOOP] >= 0.5;
        let turn = (f64::from(frames) * f64::from(params[LOOP_FROM])) as u32;
        let turn = turn.min(frames.saturating_sub(LEAST_LOOP));
        let round = if looped && frames > 1 {
            frames - turn
        } else {
            0
        };
        let blend = (f64::from(round) * f64::from(params[BLEND])) as u32;
        let blend = u64::from(blend.min(turn)) << 32;
        // A piece that ends on a sound ends in a short fade; one that ends
        // in silence plays as it is.
        let at = if reverse { from } else { from + frames - 1 } as usize;
        let short = (f64::from(self.rate) * f64::from(CUT) * increment as f64) as u64;
        let loud = || (0..2).any(|c| sample.channel(c)[at].abs() > 0.001);
        let fade = if blend > 0 {
            blend
        } else if frames > 1 && loud() {
            short.min(length / 2)
        } else {
            0
        };
        let recorded = header.rate as f32;
        let speed = (increment as f64 / sinc::FRAME as f64) as f32;
        let mut straight = Straight {
            increment,
            speed,
            ..Straight::default()
        };
        let character = match params[CHARACTER] as u8 {
            0 => Character::Clean,
            1 => {
                straight.least = recorded / HARD_RATE;
                Character::Hard
            }
            _ => {
                let machine = Crunch::new(recorded, self.rate, ratio);
                // It reads its own samples, as far apart at any speed.
                straight.speed = 0.0;
                straight.least = recorded / CRUNCH_RATE;
                straight.crunch = machine.speed;
                Character::Crunch(machine)
            }
        };
        let cut = self.rate * CUT;
        let one = params[VOICES] >= 0.5;
        for cursor in &mut self.cursors {
            if one || cursor.note == pitch {
                cursor.mute_in(cut);
            }
        }
        self.leave(POLY - 1);
        self.starts = self.starts.wrapping_add(1);
        let rise = if params[ATTACK] > 0.0 {
            gain / (self.rate * params[ATTACK] * 0.001).max(1.0)
        } else {
            0.0
        };
        let cursor = Cursor {
            recording: region.recording,
            path: Path {
                from: u64::from(from) << 32,
                last: u64::from(from + frames - 1) << 32,
                length,
                reverse,
                turn: u64::from(turn) << 32,
                round: u64::from(round) << 32,
                back: params[LOOP] >= 1.5,
                fade,
                fade_step: 1.0 / fade.max(1) as f32,
                blends: blend > 0,
            },
            phase: 0,
            increment,
            stretch: sinc::stretch_for(straight.speed.max(straight.least)),
            straight,
            bent: None,
            control: 0,
            character,
            gain: if rise > 0.0 { 0.0 } else { gain },
            rise,
            peak: gain,
            release: 0.0,
            note: pitch,
            // One that goes round ends when it is let go.
            gated: params[GATE] >= 0.5 || round > 0,
            down: true,
            age: self.starts,
        };
        // A free place, else that of the quietest one fading out.
        let quiet = |c: &Cursor| if c.sounds() { c.gain } else { -1.0 };
        let place = (self.cursors.iter_mut().filter(|c| !c.holds()))
            .min_by(|a, b| quiet(a).total_cmp(&quiet(b)));
        *place.expect("fewer hold than there are places") = cursor;
    }

    fn hear(&mut self, event: EventKind, params: &[f32]) {
        self.bends.hear(&event);
        match event {
            EventKind::NoteOn {
                pitch, velocity, ..
            } if velocity > 0.0 => self.start(pitch, velocity, params),
            EventKind::NoteOn { pitch, .. } | EventKind::NoteOff { pitch, .. } => {
                let frames = self.rate * params[RELEASE] * 0.001;
                for cursor in &mut self.cursors {
                    if cursor.note == pitch {
                        cursor.down = false;
                        if cursor.gated {
                            cursor.mute_in(frames);
                        }
                    }
                }
            }
            EventKind::AllNotesOff => {
                let cut = self.rate * CUT;
                self.cursors.iter_mut().for_each(|c| c.mute_in(cut));
            }
            _ => {}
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
        self.cursors = [Cursor::default(); CURSORS];
        self.bends = Bends::NONE;
        self.level.reset(params[LEVEL]);
    }

    fn write_data(&mut self, offset: usize, data: &[f32]) -> bool {
        if self.regions.get(offset).is_none_or(Option::is_some) {
            return false;
        }
        let whole = [-1.0, 0.0, 0.0, 0.0, 0.0, 0.0, 1.0];
        let (key, piece) = match data.len() {
            KEY_WORDS => (data, &whole[..]),
            ENTRY_WORDS => data.split_at(KEY_WORDS),
            _ => return false,
        };
        let Some(key) = confu_assets::key_from_words(key) else {
            return false;
        };
        let word = |i: usize| {
            let v = piece[i];
            ((0.0..65_536.0).contains(&v) && v == (v as u32) as f32).then_some(v as u32)
        };
        let (Some(a), Some(b), Some(c), Some(d)) = (word(1), word(2), word(3), word(4)) else {
            return false;
        };
        let (pad, tune, gain) = (piece[0], piece[5], piece[6]);
        let known =
            pad == -1.0 || (0.0..REGIONS as f32).contains(&pad) && pad == (pad as u8) as f32;
        let (start, end) = (a | b << 16, c | d << 16);
        if !known || !(-48.0..=48.0).contains(&tune) || !(0.0..=4.0).contains(&gain) {
            return false;
        }
        if end != 0 && end <= start {
            return false;
        }
        let held = self.keys[..self.held].iter().position(|k| *k == key);
        let recording = held.unwrap_or_else(|| {
            self.keys[self.held] = key;
            self.held += 1;
            self.held - 1
        });
        self.regions[offset] = Some(Region {
            recording: recording as u8,
            pad: (pad >= 0.0).then_some(pad as u8),
            start,
            end,
            tune: tune / 12.0,
            gain,
        });
        true
    }

    fn sample_keys(&self) -> &[Key] {
        &self.keys[..self.held]
    }

    fn set_quality(&mut self, quality: Quality) {
        self.quality = quality;
    }

    fn bind_sample(&mut self, key: &Key, sample: Arc<Sample>) {
        if let Some(i) = self.sample_keys().iter().position(|k| k == key) {
            self.recordings[i] = Some(sample);
        }
    }

    fn at_rest(&self) -> bool {
        self.level.settled() && !self.cursors.iter().any(Cursor::sounds)
    }

    fn voices(&self) -> (usize, usize) {
        (self.cursors.iter().filter(|c| c.holds()).count(), POLY)
    }

    fn process(&mut self, ctx: &mut ProcessContext<'_, '_>) {
        let [left, right, ..] = &mut ctx.outputs else {
            return;
        };
        let (left, right) = (&mut left[..ctx.frames], &mut right[..ctx.frames]);
        left.fill(0.0);
        right.fill(0.0);
        self.level.set_target(ctx.params[LEVEL]);
        let draft = self.quality == Quality::Draft;
        let follow = bends::follow(self.rate, CONTROL_RATE);
        let mut events = ctx.events.iter().peekable();
        let mut at = 0;
        while at < ctx.frames {
            while let Some(event) = events.next_if(|e| e.offset as usize <= at) {
                self.hear(event.kind, ctx.params);
            }
            let next = events.peek().map_or(ctx.frames, |e| e.offset as usize);
            let to = next.min(ctx.frames);
            for cursor in self.cursors.iter_mut().filter(|c| c.sounds()) {
                let Some(sample) = self.recordings[usize::from(cursor.recording)].as_deref() else {
                    continue;
                };
                let channels = [sample.channel(0), sample.channel(1)];
                for i in at..to {
                    if cursor.control == 0 {
                        cursor.control = CONTROL_RATE as usize;
                        cursor.bend(self.bends.follow(cursor.note, cursor.bent, follow));
                    }
                    cursor.control -= 1;
                    let [l, r] = cursor.tick(channels, draft);
                    left[i] += l;
                    right[i] += r;
                    if !cursor.sounds() {
                        break;
                    }
                }
            }
            at = to;
        }
        for (l, r) in left.iter_mut().zip(right) {
            let level = self.level.tick();
            *l *= level;
            *r *= level;
        }
    }
}
