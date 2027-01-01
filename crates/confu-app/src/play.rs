//! The pads as an instrument (S1): the function column's modes, and the
//! keyboard the pads become in Chromatic. All of it the player's, none of
//! it the song's. A group's pads play its tracks and a kit's its sounds (see [`crate::kit`]).
//!
//! In Chromatic the sixteen pads are keys a semitone apart from C3 plus
//! the octave keys' offset, low notes at the bottom left, the same on every
//! track. A key on the song's scale glows softly, its key note brighter;
//! with no scale chosen all of them do. Every key plays. With Chords a key plays the chord picked: the scale's
//! triad or seventh on it, a power chord off it, or one chord on every key.
//! Each finger holds its own notes, and Hold keeps
//! them sounding after it lifts, until Hold goes off.
//!
//! A held key is played on as it sounds: up and down bend it, a tone at
//! most either way, so a rocking finger sings a vibrato; left and right
//! play it softer and harder.

use confu_song::{BlockId, Scale, Shape as Of, Step, Track, TrackKind};
use confu_widgets::strings::Text;
use core::ops::RangeInclusive;
use std::borrow::Cow;

use crate::kit::rise;
use crate::locks::CHORDS;

/// The lowest key's MIDI note until the octave keys move it: C3.
const LOWEST: i32 = 48;
/// The keyboard's reach either way from there, in semitones.
pub const REACH: i32 = 24;
/// The level the velocity key's 90 gives new steps and played notes.
pub const FIXED: f64 = 0.9;
/// How hard a note plays with the velocity key off.
pub const PLAYED: f64 = 0.8;
/// A key pressed from the keyboard sounds this long: no release comes.
pub const TAP_MS: f64 = 160.0;
/// A held key's bend: none within the first points of a press's wobble,
/// then a semitone for each further [`BEND_DRAG`], to [`BEND_REACH`].
const BEND_STILL: f32 = 3.0;
const BEND_DRAG: f32 = 30.0;
const BEND_REACH: f32 = 2.0;
/// Points across a held key from silent to full velocity.
const VELOCITY_DRAG: f32 = 160.0;
/// The softest a drag plays a held key.
const SOFTEST: f32 = 0.05;
/// The notes a key can play: the MIDI range.
const NOTES: RangeInclusive<i32> = 0..=127;
/// MIDI's C4, where the engine's pitch is 0.
const C4: f64 = 60.0;
const NAMES: [&str; 12] = [
    "C", "C#", "D", "D#", "E", "F", "F#", "G", "G#", "A", "A#", "B",
];

/// The velocity key's positions but off.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum Velocity {
    /// New steps accented at full velocity, played notes at full.
    Accent,
    /// New steps and played notes at [`FIXED`].
    Fixed,
}

/// A key of the function column.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum Function {
    /// The bar before, or in Chromatic an octave up.
    Up,
    /// The next bar, or in Chromatic an octave down.
    Down,
    /// Played notes sound until Hold goes off.
    Hold,
    /// The pads play notes.
    Chromatic,
    /// A key plays a chord.
    Chords,
    /// The Chords key turned to the chord `at`, among [`VOICINGS`].
    Voicing {
        /// Which.
        at: usize,
        /// Chords are on.
        on: bool,
    },
    /// The velocity key's next position.
    Velocity,
    /// What the track rolls in the pattern.
    Dice,
    /// The ribbon's fold key.
    Fold {
        /// It was held rather than tapped.
        held: bool,
    },
}

/// How the song's scale guides the notes on show.
#[derive(Clone, Copy, Debug, Default, PartialEq, Eq)]
pub enum Guide {
    /// Its notes are lit.
    #[default]
    On,
    /// Nothing is lit.
    Off,
    /// Its notes are lit and the others hidden.
    Folded,
}

impl Guide {
    /// What the fold key makes of it: held, off; a tap turns it on, then
    /// folds and unfolds.
    pub fn next(self, held: bool) -> Self {
        match self {
            _ if held => Self::Off,
            Self::On => Self::Folded,
            Self::Off | Self::Folded => Self::On,
        }
    }
}

/// The function column's state.
#[derive(Clone, Copy, Debug, Default, PartialEq, Eq)]
pub struct Modes {
    /// The pads are keys, on a melodic track.
    pub chromatic: bool,
    /// A key plays a chord.
    pub chords: bool,
    /// Which chord, among [`VOICINGS`].
    pub voicing: usize,
    /// Played notes sound until Hold goes off.
    pub hold: bool,
    /// The keys' offset from C3 in semitones: whole octaves within
    /// [`REACH`].
    pub base: i32,
    /// Which sixteen of a kit the pads play (see [`crate::kit`]).
    pub kit: usize,
    /// The pad last struck on a kit track: the steps show and write it.
    pub hand: Option<(BlockId, i32)>,
    /// Where the velocity key is, unless off.
    pub velocity: Option<Velocity>,
    /// How the scale guides the pads' keys and the roll.
    pub guide: Guide,
}

impl Modes {
    /// Whether the pads play the notes of `track`: a drum has none.
    pub fn keys(&self, track: &Track) -> bool {
        self.chromatic && track.kind.notes().is_some()
    }

    /// The pad of a kit `track` its steps show and write, the first until
    /// one was struck; none on another kind of track.
    pub fn in_hand(&self, track: &Track) -> Option<i32> {
        let struck = self.hand.filter(|(on, _)| *on == track.seq);
        (track.kind == TrackKind::Kit).then(|| struck.map_or(0, |(_, pad)| pad))
    }

    /// `track` as its knobs and its sound's picture take it: a kit of drums
    /// stands as the drum in hand.
    pub fn sounding<'a>(&self, track: &'a Track) -> Cow<'a, Track> {
        let pad = self.in_hand(track).and_then(|pad| u32::try_from(pad).ok());
        match pad {
            Some(note) if matches!(track.target_descriptor().id, "confu.drums" | "confu.kit") => {
                let mut drum = track.clone();
                drum.kind = TrackKind::Drum { note };
                Cow::Owned(drum)
            }
            _ => Cow::Borrowed(track),
        }
    }

    /// `scale`, if its notes are lit: every note always is.
    pub fn lit(&self, scale: Scale) -> Option<Scale> {
        (self.guide != Guide::Off || scale.shape == Of::Chromatic).then_some(scale)
    }

    /// Whether only the notes of `scale` show.
    pub fn folded(&self, scale: Scale) -> bool {
        self.guide == Guide::Folded && scale.shape != Of::Chromatic
    }

    /// The semitone from the root of `track` that the `pad`th key plays,
    /// counted from the top left: rows of four rising from the bottom, by
    /// semitones or, folded, by the notes of `scale`.
    pub fn key(&self, track: &Track, scale: Scale, pad: usize) -> i32 {
        let up = rise(pad);
        let low = LOWEST + self.base - midi(track, 0).unwrap_or(LOWEST);
        let plain = low + up as i32;
        if !self.folded(scale) {
            return plain;
        }
        // Sixteen notes of the sparsest scale lie within four octaves.
        (low..low + 48)
            .filter(|&semis| on_scale(track, scale, semis))
            .nth(up)
            .unwrap_or(plain)
    }

    /// The notes a key `semis` from `track`'s root plays, its own first: a
    /// chord with Chords.
    pub fn notes(&self, track: &Track, scale: Scale, semis: i32) -> Vec<i32> {
        match self.voicing.checked_sub(SCALED) {
            _ if !self.chords || track.kind == TrackKind::Kit => vec![semis],
            None => chord(track, scale, semis, 2 + self.voicing),
            Some(at) => {
                let above = CHORDS.get(at).map_or(&[][..], |c| c.2);
                (core::iter::once(semis).chain(above.iter().map(|by| semis + by))).collect()
            }
        }
    }

    /// Moves the keys an octave up or down; false at the end of the reach.
    pub fn octave(&mut self, up: bool) -> bool {
        let to = (self.base + if up { 12 } else { -12 }).clamp(-REACH, REACH);
        let moved = to != self.base;
        self.base = to;
        moved
    }

    /// Taps the velocity key: from off to accent, to 90% and off again.
    pub fn next_velocity(&mut self) {
        self.velocity = match self.velocity {
            None => Some(Velocity::Accent),
            Some(Velocity::Accent) => Some(Velocity::Fixed),
            Some(Velocity::Fixed) => None,
        };
    }

    /// How hard a played note sounds.
    pub fn played(&self) -> f64 {
        match self.velocity {
            Some(Velocity::Accent) => 1.0,
            Some(Velocity::Fixed) => FIXED,
            None => PLAYED,
        }
    }

    /// A new step from the track's `plain` one as the velocity key stamps
    /// it, else at `velocity` when a gesture gave one.
    pub fn stamp(&self, plain: Step, velocity: Option<f64>) -> Step {
        match self.velocity {
            Some(Velocity::Accent) => Step {
                velocity: 1.0,
                accent: true,
                ..plain
            },
            Some(Velocity::Fixed) => Step {
                velocity: FIXED,
                ..plain
            },
            None => Step {
                velocity: velocity.unwrap_or(plain.velocity),
                ..plain
            },
        }
    }
}

/// Whether `semis` from `track`'s root lies on `scale`, at any octave.
pub fn on_scale(track: &Track, scale: Scale, semis: i32) -> bool {
    midi(track, semis).is_some_and(|m| scale.contains(m))
}

/// Whether `semis` from `track`'s root is the key of `scale`, at any
/// octave.
pub fn is_key(track: &Track, scale: Scale, semis: i32) -> bool {
    midi(track, semis).is_some_and(|m| scale.is_key(m))
}

/// The chords that follow the scale: its triad and its seventh.
const SCALED: usize = 2;
/// The chords the Chords key turns through: those, then each of [`CHORDS`]
/// on any key.
pub const VOICINGS: usize = SCALED + CHORDS.len();

/// The chord `at` among [`VOICINGS`], short for its key and as it is read
/// out.
pub fn voicing(at: usize) -> (&'static str, String) {
    let scaled = |text: Text| text.name().to_owned();
    match (at.checked_sub(SCALED)).and_then(|at| CHORDS.get(at)) {
        Some(&(short, name, _)) => (short, Text::ChordSaid.with(name)),
        None if at == 0 => ("TRIAD", scaled(Text::ScaleTriad)),
        None => ("SEVENTH", scaled(Text::ScaleSeventh)),
    }
}

/// The chord of the scale on a key `semis` from the root, `thirds` stacked
/// on it, every second note of the scale or of the one it is part of; the root
/// and fifth off them.
pub fn chord(track: &Track, scale: Scale, semis: i32, thirds: usize) -> Vec<i32> {
    let stack = scale.shape.stack();
    let own = midi(track, semis).map_or(0, |m| scale.degree(m));
    let Some(degree) = stack.iter().position(|&n| n == own) else {
        return vec![semis, semis + 7];
    };
    let up = |by: usize| {
        let at = degree + by;
        stack[at % stack.len()] - own + 12 * (at / stack.len()) as i32
    };
    (0..=thirds).map(|n| semis + up(2 * n)).collect()
}

/// The track's root in octaves from C4. None for a drum track.
fn root(track: &Track) -> Option<f64> {
    track.kind.notes().map(|(root, _)| root)
}

/// The MIDI note `semis` from the track's root, if melodic.
pub fn midi(track: &Track, semis: i32) -> Option<i32> {
    Some((C4 + root(track)? * 12.0).round() as i32 + semis)
}

/// The place of the roll's key for the MIDI note `midi` among the keys that
/// sound: past the pads'.
pub fn roll_key(midi: i32) -> usize {
    crate::pads::PAGE + midi.max(0) as usize
}

/// The notes, in semitones from the root, a step of `track` reaches. None
/// for a drum track.
pub fn reach(track: &Track) -> Option<RangeInclusive<i32>> {
    let (_, (low, high)) = track.kind.notes()?;
    Some(low.ceil() as i32..=high.floor() as i32)
}

/// `from` moved `by` notes along `scale`, from the scale note
/// nearest it, within reach. A walk of none stays put.
pub fn walk(track: &Track, scale: Scale, from: i32, by: i32) -> Option<i32> {
    if by == 0 {
        return Some(from);
    }
    let notes: Vec<i32> = reach(track)?
        .filter(|&n| on_scale(track, scale, n))
        .collect();
    let nearest = (0..notes.len()).min_by_key(|&i| (notes[i] - from).abs())?;
    let at = nearest
        .saturating_add_signed(by as isize)
        .min(notes.len() - 1);
    Some(notes[at])
}

/// The name of the note `class` semitones above C.
pub fn letter(class: i32) -> &'static str {
    NAMES[class.rem_euclid(12) as usize]
}

/// The note `semis` from the track's root, named as C4 is middle C.
pub fn name(track: &Track, semis: i32) -> Option<String> {
    let midi = midi(track, semis)?;
    Some(called(midi))
}

/// What the MIDI key `key` is called, as C4 is middle C.
pub fn called(key: i32) -> String {
    format!("{}{}", letter(key), key.div_euclid(12) - 1)
}

/// What a key plays on `track`: the engine's pitches, in octaves from C4,
/// of the notes within MIDI's range. None when the key's own note lies
/// outside it, or the track is a drum track.
pub fn pitches(track: &Track, notes: &[i32]) -> Option<Vec<f32>> {
    let root = root(track)?;
    let first = *notes.first()?;
    NOTES.contains(&midi(track, first)?).then_some(())?;
    let within = notes
        .iter()
        .filter(|&&n| midi(track, n).is_some_and(|m| NOTES.contains(&m)));
    Some(
        within
            .map(|&n| (root + f64::from(n) / 12.0) as f32)
            .collect(),
    )
}

/// A live note for the engine: a start or a release on an instrument.
#[derive(Clone, Copy, Debug, PartialEq)]
pub struct Live {
    /// The instrument's slot.
    pub slot: u16,
    /// A start, else a release.
    pub on: bool,
    /// Octaves from C4.
    pub pitch: f32,
    /// `0..=1`; a release's is 0.
    pub velocity: f32,
}

/// How a held note sounds now, for the engine.
#[derive(Clone, Copy, Debug, PartialEq)]
pub struct Shape {
    /// The instrument's slot.
    pub slot: u16,
    /// The note's start pitch, which names it.
    pub pitch: f32,
    /// Octaves it bends.
    pub bend: f32,
    /// The scale on its velocity: 1.0 as it started.
    pub gain: f32,
}

/// What a press sounds: notes on one instrument.
#[derive(Clone, Debug, PartialEq)]
pub struct Sound {
    /// The instrument's slot.
    pub slot: u16,
    /// The notes, in octaves from C4.
    pub pitches: Vec<f32>,
}

/// What holds a sound: a finger, or a key from the keyboard until a time.
#[derive(Clone, Copy, Debug, PartialEq)]
enum By {
    Finger(u64),
    Tap { until: f64 },
}

#[derive(Clone, Debug)]
struct Press {
    by: By,
    /// The key, or none for an audition.
    pad: Option<usize>,
    sound: Sound,
    /// Where the finger came down and how hard the notes started.
    origin: [f32; 2],
    velocity: f32,
}

/// The notes the keys hold. A note sounds while any press or the latch
/// holds it: a second press on a sounding note strikes it again, and only
/// the last to let go releases it.
#[derive(Debug, Default)]
pub struct Sounding {
    presses: Vec<Press>,
    /// Sounds whose presses lifted while Hold was on.
    latched: Vec<Sound>,
}

impl Sounding {
    /// `finger` struck the `pad`th key at `at`, which sounds `sound` at
    /// `velocity`.
    pub fn press(
        &mut self,
        (finger, at): (u64, [f32; 2]),
        pad: usize,
        sound: Sound,
        velocity: f32,
        out: &mut Vec<Live>,
    ) {
        self.start(By::Finger(finger), Some(pad), sound, velocity, out);
        if let Some(p) = self.presses.last_mut() {
            p.origin = at;
        }
    }

    /// `finger`, holding a key, moved to `at`: its notes bend with the
    /// rise and play harder to the right.
    pub fn bend(&self, finger: u64, at: [f32; 2], out: &mut Vec<Shape>) {
        let Some(p) = self
            .presses
            .iter()
            .find(|p| p.by == By::Finger(finger) && p.pad.is_some())
        else {
            return;
        };
        let (across, rise) = (at[0] - p.origin[0], p.origin[1] - at[1]);
        let semis = ((rise.abs() - BEND_STILL).max(0.0) / BEND_DRAG).min(BEND_REACH);
        let bend = semis.copysign(rise) / 12.0;
        let velocity = (p.velocity + across / VELOCITY_DRAG).clamp(SOFTEST, 1.0);
        let gain = velocity / p.velocity.max(SOFTEST);
        out.extend(p.sound.pitches.iter().map(|&pitch| Shape {
            slot: p.sound.slot,
            pitch,
            bend,
            gain,
        }));
    }

    /// The keyboard struck the `pad`th key at `now_ms`: it sounds for
    /// [`TAP_MS`].
    pub fn tap(
        &mut self,
        pad: usize,
        sound: Sound,
        velocity: f32,
        now_ms: f64,
        out: &mut Vec<Live>,
    ) {
        let until = now_ms + TAP_MS;
        self.start(By::Tap { until }, Some(pad), sound, velocity, out);
    }

    /// The track was auditioned at `now_ms`: `sound` plays for a tap's
    /// length, at [`PLAYED`], whatever the velocity key and Hold say.
    pub fn audition(&mut self, sound: Sound, now_ms: f64, out: &mut Vec<Live>) {
        let until = now_ms + TAP_MS;
        self.start(By::Tap { until }, None, sound, PLAYED as f32, out);
    }

    /// Holds a track pad's default note until its finger lifts.
    pub fn press_track(&mut self, finger: u64, sound: Sound, out: &mut Vec<Live>) {
        self.start(By::Finger(finger), None, sound, PLAYED as f32, out);
    }

    fn start(
        &mut self,
        by: By,
        pad: Option<usize>,
        sound: Sound,
        velocity: f32,
        out: &mut Vec<Live>,
    ) {
        out.extend(sound.pitches.iter().map(|&pitch| Live {
            slot: sound.slot,
            on: true,
            pitch,
            velocity,
        }));
        self.presses.push(Press {
            by,
            pad,
            sound,
            origin: [0.0; 2],
            velocity,
        });
    }

    /// `finger` lifted: its notes stay latched under `hold`, else go
    /// unless another press holds them.
    pub fn lift(&mut self, finger: u64, hold: bool, out: &mut Vec<Live>) {
        if let Some(at) = self.presses.iter().position(|p| p.by == By::Finger(finger)) {
            let press = self.presses.remove(at);
            self.end(press.sound, hold && press.pad.is_some(), out);
        }
    }

    /// Ends the keyboard's presses due by `now_ms`.
    pub fn tick(&mut self, now_ms: f64, hold: bool, out: &mut Vec<Live>) {
        while let Some(at) =
            (self.presses.iter()).position(|p| matches!(p.by, By::Tap { until } if until <= now_ms))
        {
            let press = self.presses.remove(at);
            // Hold keeps what keys play; an audition is no key.
            self.end(press.sound, hold && press.pad.is_some(), out);
        }
    }

    /// Lets the latched notes go.
    pub fn unlatch(&mut self, out: &mut Vec<Live>) {
        for sound in core::mem::take(&mut self.latched) {
            self.release(&sound, out);
        }
    }

    fn end(&mut self, sound: Sound, hold: bool, out: &mut Vec<Live>) {
        if hold {
            self.latched.push(sound);
        } else {
            self.release(&sound, out);
        }
    }

    /// Releases each of `sound`'s notes nothing else holds.
    fn release(&self, sound: &Sound, out: &mut Vec<Live>) {
        let held = |pitch: f32| {
            let holds = |s: &Sound| s.slot == sound.slot && s.pitches.contains(&pitch);
            self.presses.iter().any(|p| holds(&p.sound)) || self.latched.iter().any(holds)
        };
        for &pitch in &sound.pitches {
            if !held(pitch) {
                out.push(Live {
                    slot: sound.slot,
                    on: false,
                    pitch,
                    velocity: 0.0,
                });
            }
        }
    }

    /// Whether `finger` holds a key.
    pub fn has(&self, finger: u64) -> bool {
        self.presses.iter().any(|p| p.by == By::Finger(finger))
    }

    /// Whether a press holds the `pad`th key.
    pub fn struck(&self, pad: usize) -> bool {
        self.presses.iter().any(|p| p.pad == Some(pad))
    }

    /// Whether a press plays the track on `slot`.
    pub fn plays(&self, slot: u16) -> bool {
        self.presses.iter().any(|p| p.sound.slot == slot)
    }

    /// When the first keyboard press or audition ends, if one sounds.
    pub fn due(&self) -> Option<f64> {
        (self.presses.iter())
            .filter_map(|p| match p.by {
                By::Tap { until } => Some(until),
                By::Finger(_) => None,
            })
            .reduce(f64::min)
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use confu_song::Project;

    const A_MINOR: Scale = Scale {
        key: 9,
        shape: Of::Minor,
    };

    fn bass() -> Track {
        let project = Project::legacy_factory();
        let track = project.tracks().iter().find(|t| t.name == "Bass");
        track.expect("the factory's bass").clone()
    }

    #[test]
    fn the_keys_rise_from_the_bottom_left_and_move_by_octaves() {
        let (mut modes, bass) = (Modes::default(), bass());
        let note = |modes: &Modes, pad| {
            let semis = modes.key(&bass, Scale::default(), pad);
            name(&bass, semis).unwrap_or_default()
        };
        assert_eq!(note(&modes, 12), "C3", "the bottom left, on every track");
        assert_eq!(note(&modes, 15), "D#3");
        assert_eq!(note(&modes, 0), "C4", "the top left an octave up");
        assert_eq!(note(&modes, 3), "D#4");
        assert!(modes.octave(true) && modes.octave(true));
        assert!(!modes.octave(true), "two octaves is the reach");
        assert_eq!((modes.base, &*note(&modes, 12)), (24, "C5"));
        for _ in 0..4 {
            modes.octave(false);
        }
        assert!(!modes.octave(false));
        assert_eq!(modes.base, -REACH);
    }

    #[test]
    fn the_keys_name_their_notes_and_light_the_scale() {
        let bass = bass();
        // The factory's bass is in A minor from A1.
        assert_eq!(name(&bass, 0).as_deref(), Some("A1"));
        assert_eq!(name(&bass, 3).as_deref(), Some("C2"));
        assert_eq!(name(&bass, -10).as_deref(), Some("B0"));
        let lit: Vec<i32> = (0..12).filter(|&s| on_scale(&bass, A_MINOR, s)).collect();
        assert_eq!(lit, [0, 2, 3, 5, 7, 8, 10]);
        assert!(on_scale(&bass, A_MINOR, 14) && on_scale(&bass, A_MINOR, -2));
        let key = |semis| is_key(&bass, A_MINOR, semis);
        assert!(key(12) && key(-24) && !key(7));
    }

    #[test]
    fn a_chord_is_a_triad_of_the_scale_or_a_power_chord_off_it() {
        let track = bass();
        let on = |shape, semis| chord(&track, Scale { key: 9, shape }, semis, 2);
        assert_eq!(on(Of::Minor, 0), [0, 3, 7], "the minor scale's i");
        assert_eq!(on(Of::Minor, 3), [3, 7, 10], "III");
        assert_eq!(on(Of::Minor, 10), [10, 14, 17], "VII wraps the octave");
        assert_eq!(on(Of::Minor, 14), [14, 17, 20], "ii° an octave up");
        assert_eq!(on(Of::Minor, 1), [1, 8], "off the scale");
        // A scale of other than seven notes chords in the one it is part of.
        assert_eq!(on(Of::MinorPentatonic, 0), [0, 3, 7]);
        assert_eq!(on(Of::MajorPentatonic, 0), [0, 4, 7]);
        assert_eq!(on(Of::Chromatic, 2), [2, 5, 9]);
        assert_eq!(on(Of::Chromatic, 3), [3, 10], "off the major scale");
        // Six and eight notes stack their own way, and a scale of five from
        // the east stays in the one it is part of.
        assert_eq!(on(Of::WholeTone, 2), [2, 6, 10], "augmented");
        assert_eq!(on(Of::DiminishedWhole, 0), [0, 3, 6]);
        assert_eq!(on(Of::DiminishedHalf, 10), [10, 13, 16], "wraps the octave");
        assert_eq!(on(Of::InSen, 0), [0, 3, 7]);
        assert_eq!(on(Of::PhrygianDominant, 0), [0, 4, 7]);
        // The key is the song's, wherever the track's root lies.
        let c = Scale {
            key: 0,
            shape: Of::Major,
        };
        assert_eq!(chord(&track, c, 0, 2), [0, 3, 7], "vi of C major on A");
    }

    #[test]
    fn a_key_plays_within_midi_and_only_from_its_own_note() {
        let bass = bass();
        // A1 is MIDI 33: 33 semitones below is the lowest note.
        assert_eq!(pitches(&bass, &[0]), Some(vec![-2.25]));
        assert_eq!(pitches(&bass, &[-33]).map(|p| p.len()), Some(1));
        assert_eq!(pitches(&bass, &[-34, -30]), None, "its own note is out");
        let top = 127 - 33;
        assert_eq!(pitches(&bass, &[top, top + 4]).map(|p| p.len()), Some(1));
    }

    #[test]
    fn the_velocity_key_goes_round_and_stamps_new_steps() {
        let plain = bass().default_step();
        let mut modes = Modes::default();
        assert_eq!(modes.stamp(plain.clone(), Some(0.62)).velocity, 0.62);
        assert_eq!(modes.stamp(plain.clone(), None), plain);
        assert_eq!(modes.played(), PLAYED);
        modes.next_velocity();
        assert_eq!(modes.velocity, Some(Velocity::Accent));
        let accented = modes.stamp(plain.clone(), Some(0.62));
        assert_eq!((accented.velocity, accented.accent), (1.0, true));
        assert_eq!(modes.played(), 1.0);
        modes.next_velocity();
        let fixed = modes.stamp(plain, Some(0.62));
        assert_eq!((fixed.velocity, fixed.accent), (FIXED, false));
        assert_eq!(modes.played(), FIXED);
        modes.next_velocity();
        assert_eq!(modes.velocity, None);
    }

    fn sound(pitches: &[f32]) -> Sound {
        Sound {
            slot: 3,
            pitches: pitches.to_vec(),
        }
    }

    fn offs(out: &[Live]) -> Vec<f32> {
        out.iter().filter(|n| !n.on).map(|n| n.pitch).collect()
    }

    #[test]
    fn each_finger_holds_its_notes_and_the_last_lets_a_shared_one_go() {
        let mut s = Sounding::default();
        let mut out = Vec::new();
        s.press((1, [0.0; 2]), 12, sound(&[0.0, 0.25, 0.5]), 0.8, &mut out);
        s.press((2, [0.0; 2]), 13, sound(&[0.25, 0.5, 0.75]), 0.8, &mut out);
        assert_eq!(
            out.iter().filter(|n| n.on).count(),
            6,
            "every press strikes"
        );
        assert!(s.struck(12) && s.struck(13) && !s.struck(14));
        out.clear();
        s.lift(1, false, &mut out);
        assert_eq!(offs(&out), [0.0], "the shared notes sound on");
        out.clear();
        s.lift(2, false, &mut out);
        assert_eq!(offs(&out), [0.25, 0.5, 0.75]);
        assert!(!s.has(2));
    }

    #[test]
    fn hold_latches_lifted_notes_until_it_goes_off() {
        let mut s = Sounding::default();
        let mut out = Vec::new();
        s.press((1, [0.0; 2]), 0, sound(&[0.0]), 0.8, &mut out);
        s.lift(1, true, &mut out);
        s.tap(1, sound(&[0.5]), 0.8, 100.0, &mut out);
        assert_eq!(s.due(), Some(100.0 + TAP_MS));
        s.tick(200.0, true, &mut out);
        assert!(s.struck(1), "a tap sounds its time");
        s.tick(100.0 + TAP_MS, true, &mut out);
        assert!(offs(&out).is_empty(), "both latched");
        s.press((2, [0.0; 2]), 0, sound(&[0.0]), 0.8, &mut out);
        s.unlatch(&mut out);
        assert_eq!(offs(&out), [0.5], "a finger still holds the other");
        out.clear();
        s.lift(2, false, &mut out);
        assert_eq!(offs(&out), [0.0]);
        assert_eq!(s.due(), None);
    }

    #[test]
    fn an_audition_plays_its_time_under_hold_and_lights_no_key() {
        let mut s = Sounding::default();
        let mut out = Vec::new();
        s.press((1, [0.0; 2]), 0, sound(&[0.0]), 0.5, &mut out);
        s.audition(sound(&[0.0]), 100.0, &mut out);
        assert_eq!(out[1].velocity, PLAYED as f32, "a strike of its own");
        assert!(s.struck(0) && !s.struck(1));
        assert_eq!(s.due(), Some(100.0 + TAP_MS));
        out.clear();
        s.tick(100.0 + TAP_MS, true, &mut out);
        assert!(out.is_empty(), "the finger holds the note on");
        s.lift(1, false, &mut out);
        assert_eq!(offs(&out), [0.0], "Hold kept no audition");
        assert_eq!(s.due(), None);
    }

    #[test]
    fn a_held_key_bends_with_the_rise_and_plays_harder_to_the_right() {
        let mut s = Sounding::default();
        let mut out = Vec::new();
        s.press((1, [100.0, 100.0]), 0, sound(&[0.0, 0.25]), 0.5, &mut out);
        let shaped = |at| {
            let mut shapes = Vec::new();
            s.bend(1, at, &mut shapes);
            shapes
        };
        let still = shaped([100.0, 98.0]);
        assert_eq!(still.len(), 2, "each of its notes");
        assert_eq!(
            (still[0].bend, still[0].gain),
            (0.0, 1.0),
            "a wobble is still"
        );
        let up = shaped([100.0, 100.0 - BEND_STILL - BEND_DRAG]);
        assert_eq!(up[1].pitch, 0.25);
        assert!((up[0].bend - 1.0 / 12.0).abs() < 1e-6, "a semitone up");
        let down = shaped([100.0, 900.0]);
        assert_eq!(down[0].bend, -BEND_REACH / 12.0, "a tone down at most");
        let right = shaped([100.0 + VELOCITY_DRAG / 2.0, 100.0]);
        assert_eq!(right[0].gain, 2.0, "full from half");
        let left = shaped([-900.0, 100.0]);
        assert_eq!(left[0].gain, SOFTEST / 0.5, "softest, never silent");
        assert!(shaped([0.0, 0.0]).len() == 2);
        let mut none = Vec::new();
        s.bend(2, [0.0, 0.0], &mut none);
        assert!(none.is_empty(), "another finger holds nothing");
    }
}
