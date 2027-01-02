//! Controls the gesture kernel moves (D2). A view records each control as
//! it draws it: where it takes fingers, what a second finger does there and
//! what its travel moves. The next touches land on what was drawn.

use confu_sdk::{Curve, FADER_OFF_DB, ParamDescriptor, Unit};
use confu_session::Session;
use confu_song::{
    ACCENT_PARAM, BlockId, Chain, Command, DEFAULT_TEMPO, PatternId, Project, SongId, StepEdit,
    Track,
};
use confu_surface::{Point, Policy};
use confu_widgets::strings::Text;
use egui::Rect;

use crate::chains;
use crate::locks::{self, Lock};
use crate::seq::Focus;

/// How far one arrow key or assistive step moves a smooth param: a
/// hundredth of its travel, half a dB near unity on a fader.
const KEY_STEP: f64 = 0.01;

/// A control as the last frame drew it.
#[derive(Clone, Debug, PartialEq)]
pub struct Control {
    /// Its egui ID's value: the kernel's key for it.
    pub owner: u64,
    /// Where it takes fingers.
    pub rect: Rect,
    /// What a second finger does.
    pub policy: Policy,
    /// Travel gained per point a finger moves right, and down: per pixel
    /// once [`Control::scaled`]. A fader's is its own length, so its thumb
    /// keeps pace with the finger.
    pub per_point: [f64; 2],
    /// What its travel moves.
    pub target: Target,
    /// What else the finger moves: a handle on a curve goes both ways.
    pub also: Option<Also>,
    /// What a finger going sideways on it does.
    pub sideways: Sideways,
    /// Whether two quick taps put it back to its default: not where taps
    /// have another use.
    pub resets: bool,
    /// The layer it is drawn on.
    pub layer: egui::LayerId,
}

/// The second setting of a control that moves two, both of one block, so
/// that one gesture holds them.
#[derive(Clone, Copy, Debug, PartialEq)]
pub struct Also {
    /// Travel gained per point, as [`Control::per_point`].
    pub per_point: [f64; 2],
    /// What it moves.
    pub target: Target,
}

/// What a finger going sideways on an upright control does.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum Sideways {
    /// Moves the value too, which follows the finger from the start: a
    /// handle on a curve.
    Turns,
    /// Turns the screen's banks of sliders.
    Banks,
    /// Scrolls what the control stands on, a row of pedals or the view, and
    /// leaves the value alone.
    Scrolls,
    /// Slides the rail of track keys, which the control stands on, as the
    /// wheel's sideways turn does.
    Slides,
}

impl Control {
    /// The control as it shows at `scale` pixels a point, in the page's
    /// pixels: where the kernel meets the fingers, whatever the zoom.
    #[must_use]
    pub fn scaled(mut self, scale: f32) -> Self {
        self.rect = Rect::from_min_max(self.rect.min * scale, self.rect.max * scale);
        let scaled = |by: [f64; 2]| by.map(|p| p / f64::from(scale));
        self.per_point = scaled(self.per_point);
        if let Some(also) = &mut self.also {
            also.per_point = scaled(also.per_point);
        }
        self
    }

    /// The control as it is while `scene` is held: what it moves locks
    /// into that scene.
    #[must_use]
    pub fn within(mut self, scene: Option<usize>) -> Self {
        self.target = self.target.within(scene);
        if let Some(also) = &mut self.also {
            also.target = also.target.within(scene);
        }
        self
    }

    /// The locks on what it moves.
    pub fn locks(&self, project: &Project) -> [Option<f64>; 2] {
        let also = self.also.and_then(|also| also.target.locked(project));
        [self.target.locked(project), also]
    }

    /// The edit that puts `locks` back on what it moves.
    pub fn relock(&self, locks: [Option<f64>; 2]) -> Command {
        let targets = [Some(self.target), self.also.map(|also| also.target)];
        let put = |(target, lock): (Option<Target>, Option<f64>)| {
            let target = target?;
            Some(target.param()?.put(lock))
        };
        Command::Batch(targets.into_iter().zip(locks).filter_map(put).collect())
    }

    /// The edit that puts it back to its default, or lets the held step's
    /// lock go.
    pub fn unset(&self) -> Command {
        match &self.also {
            Some(also) => Command::Batch(vec![self.target.unset(), also.target.unset()]),
            None => self.target.unset(),
        }
    }

    /// Whether a finger on it moves `target`, held step or not.
    pub fn moves(&self, target: &Target) -> bool {
        let same = |own: &Target| match (own.param(), target.param()) {
            (Some(a), Some(b)) => a.block == b.block && a.descriptor.id == b.descriptor.id,
            (None, None) => own == target,
            _ => false,
        };
        same(&self.target) || self.also.is_some_and(|also| same(&also.target))
    }

    /// How far along its travels are in `project`.
    pub fn from(&self, project: &Project) -> [f64; 2] {
        let also = self.also.map_or(0.0, |also| also.target.travel(project));
        [self.target.travel(project), also]
    }

    /// The edit that moves it to where it is once the finger that took over
    /// at `start`, with its travels at `from`, has moved to `at`.
    pub fn to(&self, from: [f64; 2], start: Point, at: Point) -> Command {
        let moved = |per_point: [f64; 2], from: f64| {
            let way = [at.x - start.x, at.y - start.y].map(f64::from);
            // Its range is wide and one beat counts.
            let way = match self.target {
                Target::Song(Dial::Tempo(_)) => way.map(eased),
                _ => way,
            };
            let gone = way[0] * per_point[0] + way[1] * per_point[1];
            (from + gone).clamp(0.0, 1.0)
        };
        let first = self.target.to(moved(self.per_point, from[0]));
        match &self.also {
            Some(also) => {
                let second = also.target.to(moved(also.per_point, from[1]));
                Command::Batch(vec![first, second])
            }
            None => first,
        }
    }
}

/// The share of its way a finger's first pixel moves the tempo, and after
/// how many pixels it moves the whole: a beat is about seven pixels at
/// first on a phone.
const FINE: f64 = 0.15;
const WHOLE: f64 = 120.0;

/// How far a finger that has gone `by` pixels moves the tempo.
fn eased(by: f64) -> f64 {
    by * (FINE + (1.0 - FINE) * by.abs() / WHOLE).min(1.0)
}

/// What a control moves: a block's param, a held step's own value, or a
/// song's.
#[derive(Clone, Copy, Debug, PartialEq)]
pub enum Target {
    /// A block's param.
    Param(Param),
    /// The held step's velocity, timing, chance and the rest.
    Step(Field),
    /// A song's tempo or swing, or a track's fine tuning.
    Song(Dial),
}

impl Target {
    /// Its value in `project`.
    pub fn value(&self, project: &Project) -> f64 {
        match self {
            Target::Param(p) => p.value(project),
            Target::Step(f) => f64::from(f.value(project)),
            Target::Song(d) => d.value(project),
        }
    }

    /// It, locking into `scene` while that is held.
    #[must_use]
    pub fn within(self, scene: Option<usize>) -> Self {
        match self {
            Target::Param(p) => Target::Param(p.within(scene)),
            other => other,
        }
    }

    /// The held step's or scene's lock on it, if it is a param and locked.
    pub fn locked(&self, project: &Project) -> Option<f64> {
        match self {
            Target::Param(p) => p.locked(project),
            Target::Step(_) | Target::Song(_) => None,
        }
    }

    /// Its travel `0..=1` in `project`.
    pub fn travel(&self, project: &Project) -> f64 {
        match self {
            Target::Param(p) => p.travel(project),
            Target::Step(f) => f.travel(f.value(project)),
            Target::Song(d) => d.travel(project),
        }
    }

    /// The edit that moves it to `travel`.
    pub fn to(&self, travel: f64) -> Command {
        match self {
            Target::Param(p) => p.to(travel),
            Target::Step(f) => f.to(travel),
            Target::Song(d) => d.to(travel),
        }
    }

    /// The edit that sets it to `value`, within its range.
    pub fn set(&self, value: f64) -> Command {
        let (min, max) = self.range();
        match self {
            Target::Param(p) => p.set(value.clamp(min, max)),
            Target::Step(f) => f.set(value.round().clamp(min, max) as i32),
            Target::Song(d) => d.set(value),
        }
    }

    /// The edit that takes its value away: back to the default.
    pub fn unset(&self) -> Command {
        match self {
            Target::Param(p) => p.unset(),
            Target::Step(f) => f.set(f.lock.rest()),
            Target::Song(d) => d.set(d.rest()),
        }
    }

    /// Its least and greatest values.
    pub fn range(&self) -> (f64, f64) {
        match self {
            Target::Param(p) => (f64::from(p.descriptor.min), f64::from(p.descriptor.max)),
            Target::Step(f) => (f64::from(f.range.0), f64::from(f.range.1)),
            Target::Song(d) => d.range(),
        }
    }

    /// Travel a key press moves it: a stop when it has stops.
    pub fn key_step(&self) -> f64 {
        match self {
            Target::Param(p) => match p.descriptor.curve {
                Curve::Stepped(n) if n > 1 => 1.0 / f64::from(n - 1),
                _ => KEY_STEP,
            },
            Target::Step(f) => 1.0 / f64::from((f.range.1 - f.range.0).max(1)),
            Target::Song(d) => d.step(),
        }
    }

    /// Its full name and `value`, as the screen reads them.
    pub fn says(&self, project: &Project, value: f64) -> String {
        let name = match self {
            Target::Param(p) => p.descriptor.name,
            Target::Step(f) => f.lock.held().name(),
            Target::Song(d) => d.name().name(),
        };
        format!("{name} {}", self.reads(project, value))
    }

    /// `value` as the screen reads it.
    pub fn reads(&self, project: &Project, value: f64) -> String {
        match self {
            Target::Param(p) => p.reads(value),
            Target::Step(f) => match f.track(project) {
                Some(track) => f.lock.shown(track, value.round() as i32).0,
                None => String::new(),
            },
            Target::Song(d) => d.reads(value),
        }
    }

    /// Whether its travel runs both ways from a centre.
    pub fn bipolar(&self) -> bool {
        match self {
            Target::Param(p) => p.bipolar(),
            Target::Step(f) => f.range.0 < 0 && f.range.1 > 0,
            Target::Song(d) => matches!(d, Dial::Fine(_)),
        }
    }

    /// The block param it moves, if it moves one.
    pub fn param(&self) -> Option<&Param> {
        match self {
            Target::Param(p) => Some(p),
            Target::Step(_) | Target::Song(_) => None,
        }
    }
}

/// A knob on a song: its tempo, a whole beat a minute at a time, a level
/// of its swing, a hundredth, or a track's tuning, a cent.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum Dial {
    /// The song's tempo.
    Tempo(SongId),
    /// The swing of the song, a group or a track.
    Swing(Swing),
    /// How far a track is tuned off its pitch, by its sequencer.
    Fine(BlockId),
}

/// Whose swing: the three add up.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum Swing {
    /// The song's, under every track.
    Song(SongId),
    /// A group's, by its strip.
    Group(BlockId),
    /// A track's own.
    Track(BlockId),
}

impl Swing {
    /// The level in hand: the selected track's or group's, else the song's.
    pub fn in_hand(session: &Session) -> Self {
        match chains::current(session) {
            Some(Chain::Voice(_)) => Focus::of(session).map(|f| Self::Track(f.track.seq)),
            Some(Chain::Group(strip)) => Some(Self::Group(strip)),
            Some(Chain::Return(_) | Chain::Master) | None => None,
        }
        .unwrap_or(Self::Song(session.cue().song))
    }

    fn value(self, project: &Project) -> Option<f64> {
        match self {
            Self::Song(song) => project.song(song).map(|s| s.swing),
            Self::Group(strip) => project.topology().group(strip).map(|g| g.swing),
            Self::Track(track) => project
                .tracks()
                .iter()
                .find(|t| t.seq == track)
                .map(|t| t.swing),
        }
    }

    fn set(self, swing: f64) -> Command {
        match self {
            Self::Song(song) => Command::SetSwing { song, swing },
            Self::Group(group) => Command::SetGroupSwing { group, swing },
            Self::Track(track) => Command::SetTrackSwing { track, swing },
        }
    }
}

/// The tempos the knob reaches: a song may be saved outside them.
const TEMPOS: (f64, f64) = (40.0, 240.0);

impl Dial {
    /// What the interface calls it.
    pub fn name(self) -> Text {
        match self {
            Dial::Tempo(_) => Text::Tempo,
            Dial::Swing(Swing::Song(_)) => Text::Swing,
            Dial::Swing(Swing::Group(_)) => Text::GroupSwing,
            Dial::Swing(Swing::Track(_)) => Text::TrackSwing,
            Dial::Fine(_) => Text::TrackFine,
        }
    }

    /// The edit that sets it to the nearest value it takes.
    pub fn set(self, value: f64) -> Command {
        let (min, max) = self.range();
        match self {
            Dial::Tempo(song) => Command::SetTempo {
                song,
                tempo: value.round().clamp(min, max),
            },
            Dial::Swing(of) => of.set(((value * 100.0).round() / 100.0).clamp(min, max)),
            Dial::Fine(track) => Command::SetTrackFine {
                track,
                cents: value.round().clamp(min, max),
            },
        }
    }

    fn rest(self) -> f64 {
        match self {
            Dial::Tempo(_) => DEFAULT_TEMPO,
            Dial::Swing(_) | Dial::Fine(_) => 0.0,
        }
    }

    fn value(self, project: &Project) -> f64 {
        match self {
            Dial::Tempo(song) => project.song(song).map(|s| s.tempo),
            Dial::Swing(of) => of.value(project),
            Dial::Fine(track) => crate::banks::track(project, track).map(|t| t.fine),
        }
        .unwrap_or(self.rest())
    }

    fn range(self) -> (f64, f64) {
        match self {
            Dial::Tempo(_) => TEMPOS,
            Dial::Swing(_) => (0.0, 1.0),
            Dial::Fine(_) => (-confu_song::FINE, confu_song::FINE),
        }
    }

    fn step(self) -> f64 {
        match self {
            Dial::Tempo(_) => 1.0 / (TEMPOS.1 - TEMPOS.0),
            Dial::Swing(_) => KEY_STEP,
            Dial::Fine(_) => 0.5 / confu_song::FINE,
        }
    }

    fn travel(self, project: &Project) -> f64 {
        let (min, max) = self.range();
        ((self.value(project) - min) / (max - min)).clamp(0.0, 1.0)
    }

    fn to(self, travel: f64) -> Command {
        let (min, max) = self.range();
        self.set(min + travel * (max - min))
    }

    fn reads(self, value: f64) -> String {
        match self {
            // To a tenth, where the song has one.
            Dial::Tempo(_) => format!("{} BPM", (value * 10.0).round() / 10.0),
            Dial::Swing(_) => format!("{:.0}%", value * 100.0),
            Dial::Fine(_) if value > 0.0 => Text::CentsUp.with(value.round()),
            Dial::Fine(_) => (value.round() + 0.0).to_string(),
        }
    }
}

/// One of a held step's own values, a whole number across `range`: each
/// edit sets that step alone, as a lock does.
#[derive(Clone, Copy, Debug, PartialEq)]
pub struct Field {
    /// The step.
    pub held: Held,
    /// Which value.
    pub lock: Lock,
    /// Its least and greatest, on this track.
    pub range: (i32, i32),
}

impl Field {
    /// `lock` on `held`, a step of `track`.
    pub fn of(track: &Track, held: Held, lock: Lock) -> Self {
        let range = lock.range(track);
        Self {
            held,
            lock,
            range: (*range.start(), *range.end()),
        }
    }

    /// The track it belongs to.
    fn track<'a>(&self, project: &'a Project) -> Option<&'a Track> {
        project.tracks().iter().find(|t| t.seq == self.held.track)
    }

    /// Where the step stands, or a new step's place.
    pub fn value(&self, project: &Project) -> i32 {
        let held = self.held;
        let step = (project.sequence(held.track, held.pattern))
            .and_then(|s| s.steps.get(held.step)?.as_ref());
        match (self.track(project), step) {
            (Some(track), Some(step)) => self.lock.value(project, track, step),
            _ => self.lock.rest(),
        }
    }

    fn travel(&self, value: i32) -> f64 {
        let (lo, hi) = self.range;
        f64::from(value - lo) / f64::from((hi - lo).max(1))
    }

    fn to(&self, travel: f64) -> Command {
        let (lo, hi) = self.range;
        self.set(lo + (travel.clamp(0.0, 1.0) * f64::from(hi - lo)).round() as i32)
    }

    fn set(&self, value: i32) -> Command {
        let Held {
            track,
            pattern,
            step,
        } = self.held;
        let value = value.clamp(self.range.0, self.range.1);
        locks::edit(track, pattern, step, self.lock.edit(value))
    }
}

/// One block's param, moved along its own curve: a fader's travel follows
/// the console law, fine near unity.
#[derive(Clone, Copy, Debug, PartialEq)]
pub struct Param {
    /// The block.
    pub block: BlockId,
    /// The param.
    pub descriptor: &'static ParamDescriptor,
    /// What is held, whose lock its edits set instead, if anything is.
    pub lock: Option<Locks>,
}

/// What takes the locks while it is held.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum Locks {
    /// A step: the change plays only there.
    Step(Held),
    /// A scene, by its index: the change plays as the fader nears it.
    Scene(usize),
}

/// A held step: while one is held, its instrument's params edit its
/// locks, so the change plays only on that step.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub struct Held {
    /// The track's sequencer.
    pub track: BlockId,
    /// The pattern.
    pub pattern: PatternId,
    /// The step.
    pub step: usize,
}

impl Held {
    /// `step` of the track and pattern in focus, if it plays: only a step
    /// that plays takes locks.
    pub fn of(session: &Session, step: usize) -> Option<Self> {
        let focus = Focus::of(session)?;
        focus.step(step)?;
        Some(Self {
            track: focus.track.seq,
            pattern: focus.pattern,
            step,
        })
    }
}

impl Param {
    /// `block`'s param `id`, if it has one.
    pub fn of(project: &Project, block: BlockId, id: &str) -> Option<Self> {
        let descriptor = project.block_descriptor(block)?;
        let descriptor = descriptor.params.iter().find(|p| p.id == id)?;
        let lock = None;
        Some(Self {
            block,
            descriptor,
            lock,
        })
    }

    /// It, locking into `scene` while that is held.
    #[must_use]
    pub fn within(self, scene: Option<usize>) -> Self {
        let lock = scene.map(Locks::Scene);
        // Drawn under a hold that is over, it is the song's again.
        let lock = lock.or(self.lock.filter(|l| matches!(l, Locks::Step(_))));
        Self { lock, ..self }
    }

    /// Whether the held scene has a lock on it: it shows inverted.
    pub fn in_scene(&self, project: &Project) -> bool {
        matches!(self.lock, Some(Locks::Scene(_))) && self.locked(project).is_some()
    }

    /// What a screen reader says of its lock, if it has one.
    pub fn lock_said(&self, project: &Project) -> Option<&'static str> {
        self.locked(project)?;
        Some(match self.lock? {
            Locks::Step(_) => Text::StepLocked.name(),
            Locks::Scene(_) => Text::SceneLocked.name(),
        })
    }

    /// The edit a press on a key that sets it to `value` makes: while a
    /// scene is held, a press on what is locked there lets it go.
    pub fn press(&self, project: &Project, value: f64) -> Command {
        let two = self.descriptor.max - self.descriptor.min <= 1.0;
        let again = |lock: f64| two || (lock - value).abs() < 0.5;
        if self.in_scene(project) && self.locked(project).is_some_and(again) {
            return self.unset();
        }
        self.set(value)
    }

    /// Its value in `project`: the held step's or scene's lock, the song's,
    /// or its default when unset.
    pub fn value(&self, project: &Project) -> f64 {
        (self.locked(project))
            .or_else(|| project.param(self.block, self.descriptor.id))
            .unwrap_or_else(|| project.parameter_default(self.block, self.descriptor))
    }

    /// The held step's or scene's lock on it, if it has one.
    pub fn locked(&self, project: &Project) -> Option<f64> {
        let held = match self.lock? {
            Locks::Step(held) => held,
            Locks::Scene(scene) => {
                let scene = project.scenes().get(scene)?;
                return scene.lock(self.block, self.descriptor.id);
            }
        };
        let sequence = project.sequence(held.track, held.pattern)?;
        let step = sequence.steps.get(held.step)?.as_ref()?;
        let id = self.descriptor.id;
        if id == ACCENT_PARAM {
            return Some(f64::from(step.accent));
        }
        step.locks.iter().find(|(k, _)| k == id).map(|&(_, v)| v)
    }

    /// Its travel `0..=1` in `project`.
    pub fn travel(&self, project: &Project) -> f64 {
        f64::from(self.descriptor.to_normalized(self.value(project) as f32))
    }

    /// The edit that sets it to `value`: the held step's or scene's lock,
    /// if one is held.
    pub fn set(&self, value: f64) -> Command {
        self.put(Some(value))
    }

    /// The edit that takes its value away: the held step's or scene's lock
    /// goes, or else the param goes back to its default.
    pub fn unset(&self) -> Command {
        self.put(None)
    }

    fn put(&self, value: Option<f64>) -> Command {
        let id = self.descriptor.id.into();
        match self.lock {
            Some(Locks::Step(held)) => Command::EditStep {
                track: held.track,
                pattern: held.pattern,
                step: held.step,
                edit: if id == ACCENT_PARAM {
                    StepEdit::Accent(value.is_some_and(|v| v >= 0.5))
                } else {
                    StepEdit::Lock(id, value)
                },
            },
            Some(Locks::Scene(index)) => Command::LockScene {
                index,
                block: self.block,
                id,
                value,
            },
            None => Command::SetParam {
                block: self.block,
                id,
                value,
            },
        }
    }

    /// `value` as the screen reads it: in its unit, a stepped param by
    /// its label, a fader in dB with off at the bottom.
    pub fn reads(&self, value: f64) -> String {
        let d = self.descriptor;
        if let Curve::Stepped(steps) = d.curve {
            let at = (value - f64::from(d.min)).round();
            if let Some(label) = d.labels.get(at as usize).filter(|_| at >= 0.0) {
                return (*label).to_owned();
            }
            if steps == 2 {
                return (if value >= 0.5 { "on" } else { "off" }).to_owned();
            }
        }
        if d.curve == Curve::Fader {
            let db = if d.unit == Unit::Db {
                value
            } else if value <= 0.0 {
                f64::NEG_INFINITY
            } else {
                20.0 * value.log10()
            };
            if db <= f64::from(FADER_OFF_DB) {
                return "−∞ dB".to_owned();
            }
            return signed(db);
        }
        match d.unit {
            Unit::Hz if value >= 10_000.0 => format!("{:.1} kHz", value / 1000.0),
            Unit::Hz if value >= 1000.0 => format!("{:.2} kHz", value / 1000.0),
            Unit::Hz => format!("{value:.0} Hz"),
            Unit::Db => signed(value),
            Unit::Ms if value >= 1000.0 => format!("{:.2} s", value / 1000.0),
            Unit::Ms if value < 10.0 => format!("{value:.1} ms"),
            Unit::Ms => format!("{value:.0} ms"),
            Unit::Percent => format!("{:.0}%", value * 100.0),
            Unit::Semitones => format!("{value:.2} st"),
            Unit::Midi if value < 0.0 => Text::Off.name().to_owned(),
            _ if value.fract() == 0.0 => format!("{value}"),
            _ => format!("{value:.2}"),
        }
    }

    /// Whether its travel runs both ways from a centre: a pan, an EQ gain;
    /// not a level, whose zero is no middle.
    pub fn bipolar(&self) -> bool {
        let (min, max) = (self.descriptor.min, self.descriptor.max);
        min < 0.0 && self.descriptor.from_normalized(0.5).abs() < (max - min) * 1e-3
    }

    /// The edit that moves it to `travel`.
    pub fn to(&self, travel: f64) -> Command {
        self.set(f64::from(self.descriptor.from_normalized(travel as f32)))
    }
}

/// Decibels to a tenth, signed when above zero.
fn signed(db: f64) -> String {
    let r = (db * 10.0).round() / 10.0;
    let sign = if r > 0.0 { "+" } else { "" };
    format!("{sign}{:.1} dB", r + 0.0)
}
