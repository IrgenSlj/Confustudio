//! `confu.strings`: a violin, viola, cello or bass, bowed or plucked, alone
//! or as a section. Every player has a string of their own (`bowed`), in
//! the motion a bow keeps it in; all of a track's strings share one wooden
//! body (`body`). There are no recordings in it.
//!
//! **Players.** A note has up to six, each a little off in tuning, time and
//! vibrato, as Drift says. All notes together share [`STRINGS`] strings: a
//! chord divides the section, as an orchestra's does.
//!
//! **Expression.** Velocity is the bow's speed, louder and brighter. A
//! note's own pitch bends it, its gain is the bow's speed again and its
//! pressure adds to Pressure.

mod body;
mod bowed;
mod voice;

use confu_dsp::{
    filter::OnePole,
    math,
    smooth::Smoother,
    voice::{Fade, Start, Voices},
};
use confu_sdk::{
    Block, Curve, Event, EventKind, Expr, Family, Module, ModuleDescriptor, ModuleKind, Notch,
    NoteId, Page, ParamDescriptor, PortDescriptor, PortKind, PrepareContext, ProcessContext,
    Segment, Smoothing, Unit, segments,
};

use body::Body;
use voice::{CONTROL, Hand, Note, PLAYERS, Voice};

const VOICES: usize = 8;
/// Strings that sound at once, before a chord divides the players.
const STRINGS: usize = 18;
/// How fast a note follows its own bend, level and pressure.
const EXPRESSION_MS: f32 = 8.0;
/// The bare string beside the body, and the whole: at full level a chord of
/// six stays below full scale.
const BARE: f32 = 0.35;
const OUTPUT_GAIN: f32 = 0.42;

const INSTRUMENT: usize = 0;
const PRESSURE: usize = 1;
const PLACE: usize = 2;
const BODY: usize = 3;
const LEVEL: usize = 4;
const STROKE: usize = 5;
const ATTACK: usize = 6;
const RELEASE: usize = 7;
const GLIDE: usize = 8;
const PLAYERS_ON: usize = 9;
const DRIFT: usize = 10;
const WIDTH: usize = 11;
const VIBRATO: usize = 12;
const SPEED: usize = 13;
const SMOOTHED: [usize; 2] = [BODY, LEVEL];

/// The wood, the bridge and how sharply they ring, against a violin's, and
/// how fast the hand shakes: a longer string takes a slower one.
const INSTRUMENTS: [([f32; 3], f32); 4] = [
    ([1.0, 1.0, 0.8], 1.0),
    ([0.76, 0.86, 0.7], 0.95),
    ([0.4, 0.62, 0.45], 0.88),
    ([0.25, 0.48, 0.4], 0.78),
];

/// The sounds that come with it: a name, and what differs from a new one.
pub static SOUNDS: [(&str, &[(&str, f32)]); 9] = [
    ("Solo Violin", &[]),
    ("Solo Viola", &[("instrument", 1.0)]),
    ("Solo Cello", &[("instrument", 2.0), ("vibrato", 0.7)]),
    (
        "Double Bass",
        &[("instrument", 3.0), ("vibrato", 0.3), ("attack", 120.0)],
    ),
    (
        "Violins",
        &[("players", 5.0), ("attack", 140.0), ("width", 1.0)],
    ),
    (
        "Cellos",
        &[
            ("instrument", 2.0),
            ("players", 5.0),
            ("attack", 160.0),
            ("width", 1.0),
        ],
    ),
    (
        "Slow Section",
        &[
            ("instrument", 1.0),
            ("players", 5.0),
            ("attack", 400.0),
            ("release", 900.0),
            ("drift", 0.6),
            ("width", 1.0),
        ],
    ),
    (
        "Slurred",
        &[("glide", 90.0), ("vibrato", 0.75), ("pressure", 0.35)],
    ),
    (
        "Plucked",
        &[("stroke", 1.0), ("players", 2.0), ("release", 1_200.0)],
    ),
];

const fn param(
    id: &'static str,
    name: &'static str,
    unit: Unit,
    (min, max, default): (f32, f32, f32),
    curve: Curve,
    smoothing: Smoothing,
) -> ParamDescriptor {
    ParamDescriptor {
        id,
        name,
        unit,
        min,
        max,
        default,
        curve,
        smoothing,
        labels: &[],
    }
}

const fn amount(id: &'static str, name: &'static str, default: f32) -> ParamDescriptor {
    let range = (0.0, 1.0, default);
    param(
        id,
        name,
        Unit::Percent,
        range,
        Curve::Linear,
        Smoothing::None,
    )
}

const fn time(
    id: &'static str,
    name: &'static str,
    range: (f32, f32, f32),
    curve: Curve,
) -> ParamDescriptor {
    param(id, name, Unit::Ms, range, curve, Smoothing::None)
}

const fn choice(
    id: &'static str,
    name: &'static str,
    labels: &'static [&'static str],
) -> ParamDescriptor {
    let n = labels.len();
    ParamDescriptor {
        labels,
        ..param(
            id,
            name,
            Unit::None,
            (0.0, (n - 1) as f32, 0.0),
            Curve::Stepped(n as u16),
            Smoothing::None,
        )
    }
}

const PARAMS: [ParamDescriptor; 14] = [
    choice(
        "instrument",
        "Instrument",
        &["Violin", "Viola", "Cello", "Bass"],
    ),
    amount("pressure", "Bow Pressure", 0.5),
    amount("place", "Bow Place", 0.5),
    ParamDescriptor {
        smoothing: Smoothing::Linear { ms: 18.0 },
        ..amount("body", "Body", 0.8)
    },
    ParamDescriptor {
        smoothing: Smoothing::Linear { ms: 12.0 },
        ..amount("level", "Level", 0.75)
    },
    choice("stroke", "Stroke", &["Bow", "Pluck"]),
    time(
        "attack",
        "Attack",
        (10.0, 1_000.0, 90.0),
        Curve::Exponential,
    ),
    time(
        "release",
        "Release",
        (30.0, 3_000.0, 320.0),
        Curve::Exponential,
    ),
    time("glide", "Glide", (0.0, 1_000.0, 0.0), Curve::Cubic),
    choice("players", "Players", &["1", "2", "3", "4", "5", "6"]),
    amount("drift", "Drift", 0.4),
    amount("width", "Stereo Width", 0.7),
    amount("vibrato", "Vibrato", 0.6),
    param(
        "vibrato_speed",
        "Vibrato Speed",
        Unit::Hz,
        (3.0, 9.0, 5.7),
        Curve::Linear,
        Smoothing::None,
    ),
];

const fn audio(id: &'static str, name: &'static str) -> PortDescriptor {
    PortDescriptor {
        id,
        name,
        kind: PortKind::Audio,
        channels: 1,
    }
}

/// The modelled strings.
pub static DESCRIPTOR: ModuleDescriptor = ModuleDescriptor {
    id: "confu.strings",
    name: "Strings",
    version: 1,
    kind: ModuleKind::Instrument,
    params: &PARAMS,
    inputs: &[],
    outputs: &[audio("l", "Left"), audio("r", "Right")],
    block: Block {
        family: Family::Sound,
        input: Some(Notch::Events),
        output: Some(Notch::Sound),
        controls: &[
            "instrument",
            "pressure",
            "place",
            "body",
            "players",
            "vibrato",
        ],
        pages: &[
            Page {
                name: "Tone",
                params: &["instrument", "pressure", "place", "body", "level"],
            },
            Page {
                name: "Bow",
                params: &["stroke", "attack", "release", "glide"],
            },
            Page {
                name: "Players",
                params: &["players", "drift", "width"],
            },
            Page {
                name: "Hand",
                params: &["vibrato", "vibrato_speed"],
            },
        ],
    },
};

/// Eight notes, their players and the body they share.
#[derive(Debug)]
pub struct Strings {
    voices: [Voice; VOICES],
    allocation: Voices<VOICES>,
    ids: [Option<NoteId>; VOICES],
    /// The notes stolen voices play next: each starts as its fade ends.
    waiting: [Option<Note>; VOICES],
    hand: Hand,
    follow: f32,
    /// The newest note's pitch, the newest before this moment's, and the
    /// samples since: a chord's notes do not slide from one another. Not a
    /// number until there was one.
    newest: f32,
    before: f32,
    since: usize,
    body: Body,
    instrument: usize,
    dc: [OnePole; 2],
    rate: f32,
    values: [f32; PARAMS.len()],
    smoothers: [Smoother; SMOOTHED.len()],
}

impl Default for Strings {
    fn default() -> Self {
        Self::new()
    }
}

impl Strings {
    /// Silent strings at default params.
    pub fn new() -> Self {
        let values = PARAMS.map(|p| p.default);
        let mut strings = Self {
            voices: core::array::from_fn(|i| Voice::new(i as u32)),
            allocation: Voices::default(),
            ids: [None; VOICES],
            waiting: [None; VOICES],
            hand: Hand::default(),
            follow: 1.0,
            newest: f32::NAN,
            before: f32::NAN,
            since: 0,
            body: Body::default(),
            instrument: usize::MAX,
            dc: [OnePole::default(); 2],
            rate: 48_000.0,
            values,
            smoothers: SMOOTHED.map(|i| Smoother::new(PARAMS[i].smoothing, values[i], 48_000.0)),
        };
        strings.read();
        strings
    }

    /// Reads the controls.
    fn read(&mut self) {
        let v = &self.values;
        let instrument = (v[INSTRUMENT] as usize).min(INSTRUMENTS.len() - 1);
        let (size, shakes) = INSTRUMENTS[instrument];
        if instrument != self.instrument {
            self.instrument = instrument;
            self.body.shape(size, self.rate);
        }
        self.hand = Hand {
            plucks: v[STROKE] >= 0.5,
            pressure: v[PRESSURE],
            place: v[PLACE],
            drift: v[DRIFT],
            width: v[WIDTH],
            vibrato: v[VIBRATO],
            vibrato_hz: v[SPEED] * shakes,
            attack_ms: v[ATTACK],
            release_ms: v[RELEASE],
        };
    }

    fn note_on(&mut self, id: NoteId, pitch: f32, velocity: f32) {
        if self.since > 0 {
            (self.before, self.since) = (self.newest, 0);
        }
        self.newest = pitch;
        let glide_ms = self.values[GLIDE];
        // One stroke from the last note, where the hand still holds it.
        let slides = glide_ms > 0.0
            && (0..VOICES)
                .any(|i| self.allocation.held(i) && self.allocation.pitch(i) == self.before);
        let mut note = Note {
            pitch,
            from: if slides { self.before } else { pitch },
            glide_ms,
            velocity,
            players: PLAYERS,
        };
        let voices = &self.voices;
        let start = (self.allocation).note_on(
            pitch,
            velocity,
            |i| voices[i].active(),
            |i| voices[i].level(),
        );
        let (Start::Fresh(i) | Start::Retrigger(i) | Start::Stealing(i)) = start;
        self.ids[i] = Some(id);
        // The players divide among the notes that sound with this one.
        let sounds = |k: &usize| *k == i || self.voices[*k].active();
        let notes = (0..VOICES).filter(sounds).count();
        let asked = self.values[PLAYERS_ON] as usize + 1;
        note.players = asked.min((STRINGS / notes).max(1));
        for (k, voice) in self.voices.iter_mut().enumerate() {
            if k != i {
                voice.share(note.players);
            }
        }
        for waiting in self.waiting.iter_mut().flatten() {
            waiting.players = waiting.players.min(note.players);
        }
        if let Start::Stealing(_) = start {
            self.waiting[i] = Some(note);
        } else {
            self.voices[i].play(note, &self.hand);
        }
    }

    /// Shapes the note `id` as it sounds.
    fn express(&mut self, id: NoteId, expr: Expr, value: f32) {
        for (voice, _) in (self.voices.iter_mut().zip(&self.ids)).filter(|(_, n)| **n == Some(id)) {
            match expr {
                Expr::Pitch => voice.bend[0] = value,
                Expr::Gain => voice.gain[0] = value.clamp(0.0, 2.0),
                Expr::Pressure => voice.press[0] = value.clamp(0.0, 1.0),
                _ => {}
            }
        }
    }

    fn event(&mut self, event: &Event) {
        let voices = &mut self.voices;
        match event.kind {
            EventKind::NoteOn {
                id,
                pitch,
                velocity,
            } if velocity > 0.0 => self.note_on(id, pitch, velocity),
            EventKind::NoteOn { pitch, .. } | EventKind::NoteOff { pitch, .. } => {
                self.allocation.note_off(pitch, |i| voices[i].release());
            }
            EventKind::AllNotesOff => self.allocation.all_off(|i| voices[i].release()),
            EventKind::NoteExpr { id, expr, value } => self.express(id, expr, value),
            // Params are applied by the host.
            _ => {}
        }
    }

    fn render(&mut self, left: &mut [f32], right: &mut [f32]) {
        self.since = self.since.saturating_add(left.len());
        for (left, right) in left.iter_mut().zip(right) {
            let [body, level] = self.smoothers.each_mut().map(Smoother::tick);
            let mut bridge = [0.0; 2];
            for (i, voice) in self.voices.iter_mut().enumerate() {
                let fade = self.allocation.fade(i);
                if voice.active() {
                    let gain = if let Fade::Gain(gain) = fade {
                        gain
                    } else {
                        0.0
                    };
                    let [l, r] = voice.tick(&self.hand, self.follow);
                    bridge[0] += gain * l;
                    bridge[1] += gain * r;
                }
                match fade {
                    Fade::Start(..) => {
                        if let Some(note) = self.waiting[i].take() {
                            voice.stop();
                            voice.play(note, &self.hand);
                        }
                    }
                    Fade::Stop => voice.stop(),
                    Fade::Gain(_) => {}
                }
            }
            let wood = self.body.tick(bridge);
            let gain = OUTPUT_GAIN * level;
            let mix = |c: usize| gain * (wood[c] * body + BARE * bridge[c] * (1.0 - body));
            *left = self.dc[0].highpass(mix(0));
            *right = self.dc[1].highpass(mix(1));
        }
    }
}

impl Module for Strings {
    fn descriptor(&self) -> &'static ModuleDescriptor {
        &DESCRIPTOR
    }

    fn prepare(&mut self, ctx: &PrepareContext) {
        self.rate = ctx.sample_rate;
        self.instrument = usize::MAX;
        self.allocation.set_sample_rate(self.rate);
        let ticks = EXPRESSION_MS * 0.001 * self.rate / CONTROL as f32;
        self.follow = 1.0 - math::exp(-1.0 / ticks);
        for voice in &mut self.voices {
            voice.prepare(self.rate);
        }
        for channel in &mut self.dc {
            channel.set(18.0, self.rate);
        }
        self.smoothers =
            SMOOTHED.map(|i| Smoother::new(PARAMS[i].smoothing, self.values[i], self.rate));
        self.read();
    }

    fn reset(&mut self, params: &[f32]) {
        self.values.copy_from_slice(params);
        self.read();
        self.allocation.reset();
        self.body.reset();
        self.dc.iter_mut().for_each(OnePole::reset);
        self.voices.iter_mut().for_each(Voice::reset);
        (self.ids, self.waiting) = ([None; VOICES], [None; VOICES]);
        (self.newest, self.before, self.since) = (f32::NAN, f32::NAN, 0);
        for (smoother, i) in self.smoothers.iter_mut().zip(SMOOTHED) {
            smoother.reset(params[i]);
        }
    }

    fn voices(&self) -> (usize, usize) {
        let sounding = self.allocation.sounding(|i| self.voices[i].active());
        (sounding, VOICES)
    }

    fn display_pitch(&self) -> f32 {
        (self.voices.iter().filter(|v| v.active()))
            .max_by(|a, b| a.level().total_cmp(&b.level()))
            .map_or(0.0, Voice::hz)
    }

    fn process(&mut self, ctx: &mut ProcessContext<'_, '_>) {
        self.values.copy_from_slice(ctx.params);
        self.read();
        for (smoother, i) in self.smoothers.iter_mut().zip(SMOOTHED) {
            smoother.set_target(self.values[i]);
        }
        let [left, right] = &mut ctx.outputs[..] else {
            return;
        };
        segments(ctx.frames, ctx.events, |segment| match segment {
            Segment::Render { start, end } => {
                self.render(&mut left[start..end], &mut right[start..end]);
            }
            Segment::Event(event) => self.event(event),
        });
    }

    fn at_rest(&self) -> bool {
        (0..VOICES).all(|i| !self.voices[i].active() && !self.allocation.stealing(i))
            && self.body.is_silent()
            && self.dc.iter().all(OnePole::is_silent)
            && self.smoothers.iter().all(Smoother::settled)
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn a_chord_divides_the_players_and_no_note_goes_without() {
        let mut strings = Strings::new();
        strings.prepare(&PrepareContext {
            sample_rate: 48_000.0,
            max_block: 128,
        });
        let mut values = PARAMS.map(|p| p.default);
        values[PLAYERS_ON] = (PLAYERS - 1) as f32;
        strings.reset(&values);
        let mut buffers = [[0.0; 512]; 2];
        for notes in 1..=VOICES + 3 {
            strings.note_on(NoteId(notes as u32), notes as f32 / 12.0, 0.8);
            let [left, right] = &mut buffers;
            strings.render(left, right);
            let seated = strings.voices.each_ref().map(Voice::seated);
            let sounding = notes.min(VOICES);
            assert!(
                seated.iter().sum::<usize>() <= STRINGS,
                "{notes} notes: {seated:?}"
            );
            assert_eq!(
                seated.iter().filter(|n| **n > 0).count(),
                sounding,
                "{seated:?}"
            );
            assert!(
                *seated.iter().max().unwrap() <= (STRINGS / sounding).max(1),
                "{seated:?}"
            );
        }
    }

    #[test]
    fn every_sound_sets_what_the_strings_have() {
        for (n, (name, knobs)) in SOUNDS.iter().enumerate() {
            assert!(SOUNDS[..n].iter().all(|(_, k)| k != knobs), "{name} twice");
            for (id, value) in *knobs {
                let param = &PARAMS[DESCRIPTOR.param_index(id).expect(id)];
                assert!((param.min..=param.max).contains(value), "{name}: {id}");
                assert_ne!(*value, param.default, "{name}: {id} says nothing");
            }
        }
    }
}
