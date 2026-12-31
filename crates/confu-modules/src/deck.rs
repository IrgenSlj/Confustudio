//! A paused-by-default deck for a canonical PCM asset, resident or in pages.

use std::sync::Arc;

use confu_assets::pages::{Pages, Want};
use confu_assets::{Header, Key, Sample};
use confu_dsp::{sinc, smooth::LinearRamp};
use confu_sdk::track::Track;
use confu_sdk::{
    Block, CONTROL_GRID, Curve, Family, Module, ModuleDescriptor, ModuleKind, Notch, PPQ, Page,
    ParamDescriptor, PortDescriptor, PortKind, PrepareContext, ProcessContext, Quality, Smoothing,
    Transport, Unit,
};

use crate::punch::MAX_TAPE_SECONDS;

mod beats;
mod needs;
mod platter;
mod playhead;
mod source;
#[cfg(test)]
mod tests;

pub use beats::GRID;
pub use platter::HAND;
use platter::{FAINT, Platter};
/// What a write does by its offset; one to zero binds the source.
pub use playhead::{
    GO, JUMP, LOOP, LOOP_EXIT, LOOP_IN, LOOP_OUT, MARK, RELEASE, RESTORE, SEEK, TRIM, parts,
};
use playhead::{Playhead, along, nearest};
use source::Source;

const PLAY: usize = 0;
const RATE: usize = 1;
const SLIP: usize = 2;
const BRAKE: usize = 3;
const SYNC: usize = 4;
const QUANTIZE: usize = 5;
const MASTER: usize = 6;
const WEIGHT: usize = 7;
const DIRECTION: usize = 8;
const SEARCH: usize = 9;
const FADE_MS: f32 = 5.0;
/// The speeds a deck plays at.
pub const SPEEDS: core::ops::RangeInclusive<f64> = 0.5..=2.0;
/// Beats a synced deck may be off before it jumps into the beat: 31 ms at 120.
/// Within them it leans: by half of what it is off, [`LEAN`] at most.
const OFF: f64 = 1.0 / 16.0;
const LEAN: f64 = 0.02;
/// How fast SEARCH goes through a track.
const SCAN: f64 = 8.0;
/// Faster than this a track is read by the draft kernel.
const FAST: f64 = 2.0;
/// Beats SLIP REV plays backwards, half a second each without a take's own.
const BACK: f64 = 8.0;

/// A PL-1 source uses its own play state independently of song transport.
pub static DESCRIPTOR: ModuleDescriptor = ModuleDescriptor {
    id: "confu.deck",
    name: "PL-1",
    version: 5,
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
            min: 0.0,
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
        ParamDescriptor {
            id: "weight",
            name: "Jog weight",
            unit: Unit::None,
            min: 0.0,
            max: 1.0,
            default: 0.5,
            curve: Curve::Linear,
            smoothing: Smoothing::None,
            labels: &[],
        },
        ParamDescriptor {
            id: "direction",
            name: "Direction",
            unit: Unit::None,
            min: 0.0,
            max: 2.0,
            default: 0.0,
            curve: Curve::Stepped(3),
            smoothing: Smoothing::None,
            labels: &["Forward", "Reverse", "Slip reverse"],
        },
        ParamDescriptor {
            id: "search",
            name: "Search",
            unit: Unit::None,
            min: 0.0,
            max: 2.0,
            default: 0.0,
            curve: Curve::Stepped(3),
            smoothing: Smoothing::None,
            labels: &["Off", "Back", "On"],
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
            "play",
            "rate",
            "slip",
            "brake",
            "sync",
            "quantize",
            "master",
            "direction",
        ],
        pages: &[
            Page {
                name: "Playback",
                params: &["play", "rate", "slip", "brake"],
            },
            Page {
                name: "Beat",
                params: &["sync", "quantize", "master"],
            },
            Page {
                name: "Jog",
                params: &["weight", "direction", "search"],
            },
        ],
    },
};

/// A position belongs to the source file. Rendering advances it from the
/// engine's frames, alongside any playing groovebox.
pub struct Deck {
    key: Option<Key>,
    source: Option<Source>,
    /// Bound to a sound or given a page since it last ran, so not at rest: it
    /// may be told to play already.
    unheard: bool,
    /// Other decks may follow it, so it says where it is while it stands too.
    leads: bool,
    /// Its tempo and beat, as it last said them.
    says: [f32; 2],
    at: Playhead,
    fade_frames: u32,
    playing: bool,
    /// Its speed follows its level: down after a pause, as the groovebox's
    /// tape stop does, and up again.
    braked: bool,
    sample_rate: f64,
    level: LinearRamp,
    /// Down where the page under the head is not there yet: the deck keeps its
    /// time, unheard.
    gate: LinearRamp,
    speed: LinearRamp,
    platter: Platter,
    /// The speed of the last frame, below 0 backwards.
    now: f64,
    /// Paused, it goes only where the platter does.
    led: bool,
    /// PLAY has it begin in the beat it follows, once its sound is there.
    falls_in: bool,
    direction: f32,
    back: bool,
    /// Frames SLIP REV has left.
    back_for: u32,
    /// The speed of SEARCH, 0 without.
    search: f64,
    quality: Quality,
}

impl Default for Deck {
    fn default() -> Self {
        Self {
            key: None,
            source: None,
            unheard: false,
            leads: false,
            says: [0.0; 2],
            at: Playhead::new(),
            fade_frames: 240,
            playing: false,
            braked: false,
            sample_rate: 48_000.0,
            level: LinearRamp::new(0.0),
            gate: LinearRamp::new(1.0),
            speed: LinearRamp::new(1.0),
            platter: Platter::default(),
            now: 0.0,
            led: false,
            falls_in: false,
            direction: 0.0,
            back: false,
            back_for: 0,
            search: 0.0,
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
    /// leaning into its beat unless something else moves it, or the deck's
    /// `own`.
    fn pace(&self, at: &mut Playhead, frame: u64, own: f32, loose: bool) -> f32 {
        let Some((beat, length)) = at.beats.at(at.head) else {
            return own;
        };
        let Some(speed) = self.speed(frame, length) else {
            return own;
        };
        // A loop keeps its own length, and a jump under way lands in the beat.
        let steady = !loose && !at.loops() && !at.waits() && at.fade.is_none();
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
    source: &'a Source,
    end: u64,
    /// Below 0 backwards.
    increment: i64,
    stretch: f32,
    fade_phase: f32,
    draft: bool,
}

impl Read<'_> {
    fn next(&self, head: &mut u64) -> [f32; 2] {
        let step = self.increment.unsigned_abs();
        let left = if self.increment < 0 {
            *head
        } else {
            self.end - *head
        };
        if left == 0 {
            return [0.0; 2];
        }
        let audio = (self.source.around(*head)).map_or([0.0; 2], |(pcm, at)| {
            sinc::read_fixed(pcm, at, step, self.stretch, self.draft)
        });
        let level = (left.saturating_sub(step) as f32 / self.fade_phase).min(1.0);
        *head = along(*head, self.increment, self.end);
        audio.map(|x| x * level)
    }
}

impl Deck {
    /// Something else than the deck's motor moves it.
    fn moved(&self) -> bool {
        self.platter.works() || self.search != 0.0
    }

    /// It neither keeps a beat nor gives one.
    fn loose(&self) -> bool {
        self.moved() || self.back
    }

    /// Takes in the settings at the start of a block.
    fn set(&mut self, params: &[f32], lead: &Lead<'_>) {
        let (playing, rate) = (lead.playing, self.sample_rate as f32);
        self.platter.weigh(params[WEIGHT], self.sample_rate);
        self.at.set_slip(params[SLIP] >= 0.5);
        self.at.quantize = playing && params[QUANTIZE] >= 0.5;
        let search = [0.0, -SCAN, SCAN][(params[SEARCH] as usize).min(2)];
        if search != self.search {
            self.search = search;
            self.platter.run(self.now);
        }
        if params[DIRECTION] != self.direction {
            self.direction = params[DIRECTION];
            self.turn(lead.rate);
        }
        if lead.on && playing && !self.playing && !self.at.loops() && !self.loose() {
            self.falls_in = true;
        }
        self.falls_in &= lead.on && playing;
        if playing != self.playing {
            // A pause that also jumps, as CUE does, is at once.
            let brake = params[BRAKE];
            self.platter.straighten();
            if playing && self.level.value() == 0.0 {
                self.platter.settle();
            }
            self.led = self.moved();
            let slows = !playing && brake > FADE_MS && !self.at.waits() && !self.moved();
            self.braked |= slows;
            self.level
                .set_time(if slows { brake } else { FADE_MS }, rate);
        } else if !playing && self.braked && self.at.waits() {
            self.level.set_time(FADE_MS, rate);
            self.level.set_target(self.level.value());
        }
        self.playing = playing;
        if !lead.on {
            self.speed.set_target(params[RATE]);
        }
    }

    /// The direction lever has moved, over a track of `rate` frames a second.
    fn turn(&mut self, rate: f64) {
        let returns = self.back_for > 0 && self.at.let_go();
        self.back_for = 0;
        if self.direction == 2.0 && self.playing {
            let beat = self.at.beats.at(self.at.head);
            let beat = beat.map_or(0.5, |(_, length)| length / rate);
            self.back_for = (BACK * beat * self.sample_rate) as u32;
            self.at.grab();
        }
        self.face(self.direction == 1.0 || self.back_for > 0);
        if returns {
            self.platter.settle();
        }
    }

    fn face(&mut self, back: bool) {
        if back != self.back {
            self.back = back;
            // One that waits to start has nothing to slow down from.
            if self.playing && self.level.value() > 0.0 {
                self.platter.run(self.now);
            }
        }
    }

    /// The speed of the next frame at `level`, and how fast the track would
    /// go on under a hold.
    fn motion(&mut self, level: f32) -> (f64, f64) {
        if self.back_for > 0 {
            self.back_for -= 1;
            if self.back_for == 0 {
                let returns = self.at.let_go();
                self.face(false);
                if returns {
                    self.platter.settle();
                }
            }
        }
        let motor = f64::from(self.speed.tick());
        let moved = self.moved();
        self.led = moved || self.led && !self.playing;
        let own = if self.search != 0.0 {
            self.search
        } else if self.led && !self.playing {
            0.0
        } else if self.back {
            -motor
        } else {
            motor
        };
        let runs = self.playing || self.search != 0.0;
        let mut speed = self.platter.tick(own, runs);
        if self.braked {
            speed *= f64::from(level);
            self.braked = level < 1.0;
        }
        self.now = speed;
        let track = match (self.playing, self.led) {
            (true, _) => motor,
            (false, true) => 0.0,
            (false, false) => speed.abs(),
        };
        (speed, track)
    }

    fn bind(&mut self, source: Source) {
        self.source = Some(source);
        self.unheard = true;
        self.at.rewind();
        self.level.reset(0.0);
        self.gate.reset(1.0);
    }

    /// A hand on the platter: whether it was understood.
    fn touch(&mut self, data: &[f32]) -> bool {
        let &[how, seconds] = data else {
            return false;
        };
        let held = self.platter.held();
        let seconds = if self.back { -seconds } else { seconds };
        if !(self.platter).touch(&[how, seconds], self.now, self.playing) {
            return false;
        }
        if self.platter.held() {
            self.braked = false;
            self.level.set_time(FADE_MS, self.sample_rate as f32);
        }
        match (held, self.platter.held()) {
            (false, true) if self.playing => self.at.grab(),
            (true, false) if self.at.let_go() => self.platter.settle(),
            _ => {}
        }
        true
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
        self.gate.set_time(FADE_MS, ctx.sample_rate);
        self.speed.set_time(FADE_MS, ctx.sample_rate);
    }

    fn reset(&mut self, params: &[f32]) {
        self.at.reset();
        (self.playing, self.braked, self.led) = (false, false, false);
        self.falls_in = false;
        (self.platter, self.now) = (Platter::default(), 0.0);
        self.direction = params[DIRECTION];
        (self.back, self.back_for) = (self.direction == 1.0, 0);
        self.search = 0.0;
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
            (LOOP | JUMP | TRIM, &[seconds, ref beats @ ..]) if beats.len() < 2 => {
                let Some(source) = &self.source else {
                    return false;
                };
                let frames = (seconds * source.header().rate as f32).round();
                return match *beats {
                    [beats] => self.at.write(offset, &[frames, beats]),
                    _ => self.at.write(offset, &[frames]),
                };
            }
            (HAND, hand) => return self.touch(hand),
            (GRID.., words) => return self.at.beats.write(offset - GRID, words),
            _ => return self.at.write(offset, data),
        }
        true
    }

    fn sample_keys(&self) -> &[Key] {
        self.key.as_slice()
    }

    fn bind_sample(&mut self, _key: &Key, sample: Arc<Sample>) {
        self.bind(Source::Whole(sample));
    }

    fn bind_pages(&mut self, _key: &Key, header: Header) {
        // Without the memory for it the deck stays silent, and is asked again.
        if !matches!(self.source, Some(Source::Paged(_)))
            && let Ok(pages) = Pages::new(header)
        {
            self.bind(Source::Paged(Box::new(pages)));
        }
    }

    fn wants_page(&self, asked: &dyn Fn(&Key, u32) -> bool) -> Option<Want> {
        let (Some(Source::Paged(pages)), Some(key)) = (&self.source, self.key) else {
            return None;
        };
        let needs = self.at.needs(pages);
        let mut needs = needs.pages().iter().copied().enumerate();
        needs
            .find(|&(_, page)| !pages.has(page) && !asked(&key, page))
            .map(|(rank, page)| Want { key, page, rank })
    }

    fn put_page(&mut self, key: &Key, page: u32, pcm: &[u8]) -> bool {
        let Some(Source::Paged(pages)) = &mut self.source else {
            return false;
        };
        if self.key.as_ref() != Some(key) || !pages.put(page, pcm, self.at.spare(pages, page)) {
            return false;
        }
        self.unheard = true;
        true
    }

    fn set_quality(&mut self, quality: Quality) {
        self.quality = quality;
    }

    fn process(&mut self, ctx: &mut ProcessContext<'_, '_>) {
        let leads = ctx.params[MASTER] >= 0.5;
        if self.source.is_none() {
            self.says = [0.0; 2];
            for said in &mut ctx.outputs[2..] {
                said[..ctx.frames].fill(0.0);
            }
        }
        let [left, right, tempo, beat] = &mut ctx.outputs else {
            return;
        };
        // Out of the deck while the deck moves, and back at the end.
        let Some(source) = self.source.take() else {
            left[..ctx.frames].fill(0.0);
            right[..ctx.frames].fill(0.0);
            return;
        };
        self.unheard = false;
        self.leads = leads;
        let format = source.header();
        let end = u64::from(format.frames) * sinc::FRAME;
        let scale = f64::from(format.rate) / self.sample_rate * sinc::FRAME as f64;
        let playing = ctx.params[PLAY] >= 0.5;
        if playing && !self.playing && self.at.head == end && !self.at.waits() {
            self.at.head = 0;
        }
        let lead = Lead {
            song: ctx.transport,
            deck: (ctx.connected_inputs == 3).then(|| [ctx.inputs[0], ctx.inputs[1]]),
            rate: f64::from(format.rate),
            on: ctx.params[SYNC] >= 0.5,
            playing,
        };
        self.set(ctx.params, &lead);
        let fade_time = self.fade_frames as f32;
        for i in 0..ctx.frames {
            let frame = ctx.transport.frame + i as u64;
            let loose = self.loose();
            // A deck that waits for its sound stays where it is to start.
            let stands = self.level.value() == 0.0;
            let there = !stands || source.has(self.at.head);
            if there && core::mem::take(&mut self.falls_in) && !self.at.loops() {
                self.at.fall_in();
                if stands {
                    let speed = lead.pace(&mut self.at, frame, ctx.params[RATE], false);
                    self.speed.reset(speed);
                }
            }
            if lead.on && there && frame.is_multiple_of(CONTROL_GRID) {
                let speed = lead.pace(&mut self.at, frame, ctx.params[RATE], loose);
                self.speed.set_target(speed);
            }
            let fade = (self.level.value() > 0.0, self.fade_frames);
            self.at.back = self.now < 0.0;
            let follow = |length| lead.beat(frame, length).filter(|_| !loose);
            if (self.at).turn_over(end, fade, |at| source.has(at), follow) {
                if let Some(fade) = &mut self.at.fade {
                    fade.gate = self.gate;
                }
                self.gate
                    .reset(if source.has(self.at.head) { 1.0 } else { 0.0 });
            }
            // Its tempo for the effects on its channel; its beat, frame by
            // frame, for the decks that follow it.
            if leads || frame.is_multiple_of(CONTROL_GRID) {
                let own = self.at.beats.at(self.at.head);
                self.says = own.map_or([0.0; 2], |(at, length)| {
                    let tempo = 60.0 * lead.rate / length * f64::from(self.speed.target());
                    let at = if leads && playing && !loose {
                        at.rem_euclid(1.0)
                    } else {
                        -1.0
                    };
                    [tempo as f32, at as f32]
                });
            }
            [tempo[i], beat[i]] = self.says;
            // From standing it starts where there is something to hear, and
            // not before a jump that waits.
            let ready = source.has(self.at.head) && !self.at.waits();
            let starts = self.level.value() > 0.0 || ready;
            let runs = playing && starts || self.moved();
            self.level.set_target(if runs { 1.0 } else { 0.0 });
            let level = self.level.tick();
            if level == 0.0 {
                (self.at.fade, self.braked, self.led) = (None, false, false);
                self.now = 0.0;
                self.gate.reset(1.0);
                if playing {
                    self.platter.settle(); // it waits, ready to start
                } else {
                    self.platter.hush();
                }
                left[i] = 0.0;
                right[i] = 0.0;
                continue;
            }
            let (speed, track) = self.motion(level);
            let increment = (scale * speed).round() as i64;
            let pace = increment.unsigned_abs().max(1) as f32;
            let reader = Read {
                source: &source,
                end,
                increment,
                stretch: sinc::stretch_for(pace / sinc::FRAME as f32),
                fade_phase: fade_time * pace,
                draft: self.quality == Quality::Draft || speed.abs() > FAST,
            };
            self.at.slide((scale * track).round() as u64, end);
            let ahead = increment.saturating_mul(i64::from(self.fade_frames) + 1);
            let gate = source.opens(&mut self.gate, self.at.head, ahead, end);
            let [mut l, mut r] = reader.next(&mut self.at.head).map(|x| x * gate);
            if let Some(fade) = self.at.fade.as_mut() {
                let mix = fade.remaining as f32 / fade_time;
                let gate = source.opens(&mut fade.gate, fade.head, ahead, end);
                let [old_l, old_r] = reader.next(&mut fade.head).map(|x| x * gate);
                l += mix * (old_l - l);
                r += mix * (old_r - r);
                fade.remaining -= 1;
                if fade.remaining == 0 {
                    self.at.fade = None;
                }
            }
            // A fader all the way down stands still too.
            let crawls = playing && speed.abs() < FAINT;
            let loud = if self.led || crawls { speed } else { 1.0 };
            let level = level * self.platter.level(loud);
            left[i] = l * level;
            right[i] = r * level;
        }
        self.source = Some(source);
    }

    fn track(&self) -> Option<Track> {
        let mut track = self.at.track();
        if let Some(source) = &self.source {
            let away = |at: u32| !source.has(u64::from(at) * sinc::FRAME);
            track.away = track.cues.map(|cue| cue.is_some_and(|cue| away(cue.at)));
            track.waits = [self.at.here(), self.at.head]
                .iter()
                .any(|&at| !source.has(at));
        }
        Some(track)
    }

    fn at_rest(&self) -> bool {
        if self.leads
            || self.unheard
            || self.moved()
            || self.at.waits()
            || self.at.fade.is_some()
            || !self.level.settled()
        {
            return false;
        }
        let ended = self
            .source
            .as_ref()
            .is_some_and(|source| self.at.head >= u64::from(source.header().frames) * sinc::FRAME);
        self.level.value() == 0.0 || (ended && !self.at.loops() && self.speed.settled())
    }
}
