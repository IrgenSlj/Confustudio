//! Controls turned while a take is on (A5): what the hand did is written as
//! automation, one curve a control, when it lets go.
//!
//! A turn is the gesture it always was, so every view shows it. The engine
//! holds its value over the curve and the step locks that are there, and
//! each frame notes where the song is and where the control stands. Let go,
//! the control returns to the value it had and the curve joins the take:
//! one undo step. The hold ends once the engine has the curve, so the sound
//! never falls back between the two.
//!
//! While the song plays, a section's own curve takes the moves; else the
//! pattern's does. Where the hand lets go in a section, the pattern's curve
//! goes on, or without one the control stays till the section ends.
//!
//! What the performance strip does is kept as well: the stick on a track is
//! a push off what plays there, and what is held on a mix is the value its
//! Punch FX have for that time, with FILL one on the mixer.

use super::*;
use confu_engine::status::PLAYING;
use confu_modules::seq::step_ticks;
use confu_sdk::curve::REST as LET_GO;
use confu_sdk::{Curve, PPQ, ParamDescriptor};
use confu_song::automation::{
    self, Breakpoint, Drawing, Every, lane_at, overdub, overdub_held, traced,
};
use confu_song::{PatternId, Span, slot_of};

/// The longest a report of where the song is still says it, in
/// milliseconds.
const REPORT_MS: f64 = 500.0;
/// Readings closer than this, in steps, are one.
const CLOSE: f64 = 1.0 / 64.0;
/// Standing still for longer than this, in steps, is a rest.
const REST: f64 = 0.5;
/// Steps the stick takes to spring back: under 4 ms at 120 BPM.
const SPRING: f64 = 1.0 / 32.0;

/// Where a sequencer is.
#[derive(Clone, Copy, Debug)]
pub(super) struct Place {
    pub(super) pattern: PatternId,
    /// Steps into its loop.
    pub(super) at: f64,
    /// Steps the loop has.
    pub(super) length: f64,
    /// The song's section it plays, if it is in one.
    pub(super) section: Option<Section>,
}

/// Where the song is in its section.
#[derive(Clone, Copy, Debug)]
pub(super) struct Section {
    /// Its row.
    pub(super) row: usize,
    /// Sixteenths since it began.
    pub(super) at: f64,
    /// Sixteenths it has.
    pub(super) length: f64,
}

/// Where every track is.
#[derive(Debug)]
pub(super) struct Places {
    tracks: Vec<(BlockId, Place)>,
    /// The section that plays, and the pattern it gives every track.
    given: Option<(PatternId, Section)>,
}

impl Places {
    /// Whether `pattern` plays, for a track or for the mixes.
    pub(super) fn play(&self, pattern: PatternId) -> bool {
        let given = self.given.is_some_and(|(p, _)| p == pattern);
        given
            || self
                .tracks
                .iter()
                .any(|(_, place)| place.pattern == pattern)
    }

    /// The section that plays.
    pub(super) fn section(&self) -> Option<Section> {
        Some(self.given?.1)
    }

    /// Where the loop of the curve of `block`'s `param` is, in the pattern
    /// that plays for it.
    pub(super) fn of(&self, project: &Project, block: BlockId, param: &str) -> Option<Place> {
        let clocks = |(track, place): &&(BlockId, Place)| {
            project.clock(block, param, place.pattern) == Some(*track)
        };
        self.astray(project, block, param)
            .or_else(|| Some(self.tracks.iter().find(clocks)?.1))
    }

    /// The same in `pattern`, if it plays for that curve.
    pub(super) fn within(
        &self,
        project: &Project,
        block: BlockId,
        param: &str,
        pattern: PatternId,
    ) -> Option<Place> {
        if let Some(place) = self.astray(project, block, param) {
            return (place.pattern == pattern).then_some(place);
        }
        let clock = project.clock(block, param, pattern)?;
        let mut here = self.tracks.iter().filter(|(_, p)| p.pattern == pattern);
        Some(here.find(|(track, _)| *track == clock)?.1)
    }

    /// Where a mix's curve is while some track plays a pattern of its own:
    /// it goes by the section's.
    fn astray(&self, project: &Project, block: BlockId, param: &str) -> Option<Place> {
        let (pattern, section) = self.given?;
        let own = self.tracks.iter().any(|(_, p)| p.pattern != pattern);
        let owned = || {
            project
                .tracks()
                .iter()
                .any(|t| project.owns(t, block, param))
        };
        if !own || owned() {
            return None;
        }
        let clock = project.clock(block, param, pattern)?;
        let rate = project.param(clock, "rate").unwrap_or(1.0);
        let length = f64::from(project.sequence(clock, pattern)?.length);
        let steps = section.at * step_ticks(1.0) / step_ticks(rate as f32);
        Some(Place {
            pattern,
            at: steps.rem_euclid(length),
            length,
            section: Some(section),
        })
    }
}

/// What turns a param.
#[derive(Clone, Copy, Debug, PartialEq)]
enum Hand {
    /// A gesture on its control.
    Gesture(u64),
    /// The strip's stick, which pushes it off what plays.
    Push,
    /// What the strip holds on a mix.
    Hold,
}

/// One param a hand is turning.
#[derive(Debug)]
struct Turn {
    hand: Hand,
    /// What has the control: an instrument, a mix's Punch FX or the mixer.
    block: BlockId,
    param: &'static ParamDescriptor,
    /// Its value before, of its range.
    rest: f64,
    /// Where it stands, in its unit; how far the stick pushes it, of its
    /// range.
    value: f64,
    on: On,
    /// Where it stood, in steps that run on past the loop's end.
    path: Vec<Breakpoint>,
    /// The newest place it was noted at, in the same steps.
    until: f64,
}

/// What a turn is written on.
#[derive(Clone, Debug)]
struct On {
    over: Span,
    /// Where on it the control is, and how long it is, in its steps.
    at: f64,
    length: f64,
    /// The pattern's curve under a section's.
    under: Option<Under>,
}

/// A pattern's curve under a section's: its points, its loop, the steps
/// after which it starts over in that, and its steps in a sixteenth.
#[derive(Clone, Debug)]
struct Under {
    points: Vec<Breakpoint>,
    length: f64,
    round: f64,
    rate: f64,
}

impl On {
    /// What plays at `at`, `old` being drawn there; none where nothing is.
    fn plays(&self, old: &[Breakpoint], at: f64) -> Option<f64> {
        lane_at(old, at.rem_euclid(self.length)).or_else(|| {
            let under = self.under.as_ref()?;
            let at = at.rem_euclid(self.length) * under.rate;
            lane_at(
                &under.points,
                at.rem_euclid(under.length).rem_euclid(under.round),
            )
        })
    }
}

/// What the hands do to the controls during a take.
#[derive(Debug, Default)]
pub(super) struct Moves {
    turns: Vec<Turn>,
    /// Let go, and held till the engine has their curves.
    settling: Vec<(BlockId, &'static str, f64)>,
    /// What the stick pushes now.
    pub(super) pushes: Vec<((BlockId, &'static str), f32)>,
    /// What the strip holds on the mixes now.
    pub(super) holds: Vec<((BlockId, &'static str), f32)>,
}

impl Moves {
    fn has(&self, gesture: u64) -> bool {
        self.turns.iter().any(|t| t.hand == Hand::Gesture(gesture))
    }

    /// The params the hands hold, each at its value.
    pub(super) fn held(&self) -> impl Iterator<Item = ((BlockId, &'static str), f32)> {
        let settling = self.settling.iter().map(|&(b, id, v)| ((b, id), v as f32));
        let turning = self.turns.iter().filter(|t| t.gesture().is_some());
        settling.chain(turning.map(|t| ((t.block, t.param.id), t.value as f32)))
    }

    /// How far the stick pushes what `turn` turns, of its range, or the
    /// value the strip holds it at; none once it is let go.
    fn stands(&self, turn: &Turn) -> Option<f64> {
        let all = match turn.hand {
            Hand::Gesture(_) => return Some(turn.value),
            Hand::Push => &self.pushes,
            Hand::Hold => &self.holds,
        };
        let at = all.iter().find(|p| p.0 == (turn.block, turn.param.id));
        at.map(|p| p.1.into())
    }

    /// Forgets what `gesture` did: it was called off.
    pub(super) fn drop(&mut self, gesture: u64) {
        self.turns.retain(|t| t.hand != Hand::Gesture(gesture));
    }
}

impl Turn {
    fn gesture(&self) -> Option<u64> {
        match self.hand {
            Hand::Gesture(gesture) => Some(gesture),
            Hand::Push | Hand::Hold => None,
        }
    }

    fn share(&self) -> f64 {
        match self.hand {
            Hand::Push => self.value,
            _ => self.param.to_normalized(self.value as f32).into(),
        }
    }

    /// Notes where it stands at `now` on what it is written on. Frames come
    /// faster than a finger moves, so what stands still is noted once more
    /// only as a rest ends: a slide is a line and no staircase.
    fn note(&mut self, now: On) {
        let value = self.share();
        let place = now.clone();
        self.on = now;
        let Some(last) = self.path.last_mut() else {
            self.path.push(flat(place.at, value));
            self.until = place.at;
            return;
        };
        // The shorter way round: a report a moment early turns nothing back.
        let half = place.length / 2.0;
        let on = (place.at - self.until + half).rem_euclid(place.length) - half;
        let at = self.until + on.max(0.0);
        if value == last.value {
            self.until = at;
            return;
        }
        if at - last.at < CLOSE {
            last.value = value;
            return;
        }
        if self.until - last.at > REST {
            let rested = flat(self.until, last.value);
            self.path.push(rested);
        }
        self.path.push(flat(at, value));
        self.until = at;
        // Of more than one time round, the newest counts.
        if self.path.len() > 4_096 {
            let old = self.path.partition_point(|p| p.at < at - place.length);
            self.path.drain(..old);
        }
    }

    /// The path up to now, its last rest and all.
    fn path(&self) -> Vec<Breakpoint> {
        let mut path = self.path.clone();
        if let Some(last) = path.last().filter(|p| self.until - p.at >= CLOSE) {
            path.push(flat(self.until, last.value));
        }
        path
    }
}

fn flat(at: f64, value: f64) -> Breakpoint {
    Breakpoint {
        at,
        value,
        tension: 0.0,
    }
}

/// The path of a param that `pushes` moved off what plays `on` a pattern or
/// a section with the curve `old`, or off `rest` where nothing does: the
/// newest loop of it.
fn over(old: &[Breakpoint], pushes: &[Breakpoint], on: &On, rest: f64) -> Vec<Breakpoint> {
    let length = on.length;
    let (Some(first), Some(last)) = (pushes.first(), pushes.last()) else {
        return Vec::new();
    };
    let (from, to) = (first.at.max(last.at - length), last.at);
    // Where either turns, with the jump as the loop comes round; a bend is
    // followed in quarters of a step.
    let mut at: Vec<f64> = pushes.iter().map(|p| p.at).collect();
    at.push(from);
    if !old.is_empty() || on.under.is_some() {
        let laps = (from / length).floor() as i32..=(to / length).floor() as i32;
        for lap in laps.map(|lap| f64::from(lap) * length) {
            at.push(lap - SPRING);
            at.extend(old.iter().map(|p| lap + p.at));
        }
        at.extend((0..=(4.0 * (to - from)) as u32).map(|n| from + f64::from(n) / 4.0));
    }
    at.retain(|at| (from..=to).contains(at));
    confu_json::few::sort_by(&mut at, f64::total_cmp);
    at.dedup();
    let value = |at: f64| {
        let under = on.plays(old, at).unwrap_or(rest);
        (under + lane_at(pushes, at).unwrap_or(0.0)).clamp(0.0, 1.0)
    };
    at.into_iter().map(|at| flat(at, value(at))).collect()
}

/// Each `SetParam` in `command`, if it holds nothing else.
fn params(command: &Command) -> Option<Vec<(BlockId, &str, f64)>> {
    match command {
        Command::SetParam {
            block,
            id,
            value: Some(value),
        } => Some(vec![(*block, id, *value)]),
        Command::Batch(all) => {
            let all: Option<Vec<_>> = all.iter().map(params).collect();
            all.map(|all| all.concat())
        }
        _ => None,
    }
}

impl App {
    /// Where the loop of the curve of `block`'s `param` is while the song
    /// plays; see [`Self::stands`].
    fn place(&self, block: BlockId, param: &str, now_ms: f64) -> Option<Place> {
        let (status, at) = self.engine.as_ref()?;
        let plays = status.flags & PLAYING != 0 && now_ms - at <= REPORT_MS;
        self.stands(block, param, now_ms).filter(|_| plays)
    }

    /// Where a take writes `block`'s `param` now: over the section that
    /// plays, or else over its pattern.
    fn writes_on(
        &self,
        block: BlockId,
        param: &'static ParamDescriptor,
        now_ms: f64,
    ) -> Option<On> {
        let project = self.session.project();
        let id = param.id;
        let place = self.place(block, id, now_ms)?;
        let drawing = project.curve(place.pattern.into(), block, id);
        let every = drawing.map_or(Every::Loop, |d| d.every);
        let here = (place.at, place.length);
        let (at, round) = self.goes(place.pattern, every, here);
        let Some(section) = place.section else {
            return Some(On {
                over: place.pattern.into(),
                at,
                length: round,
                under: None,
            });
        };
        let under = drawing.filter(|d| !d.off).map(|drawing| {
            let clock = project.clock(block, id, place.pattern);
            let rate = clock.and_then(|c| project.param(c, "rate")).unwrap_or(1.0);
            let knots = &drawing.points;
            let knots = &knots[..knots.partition_point(|k| k.at < round)];
            Under {
                points: traced(param, knots),
                length: place.length,
                round,
                rate: step_ticks(1.0) / step_ticks(rate as f32),
            }
        });
        let song = self.session.cue().song;
        Some(On {
            over: Span::Section {
                song,
                row: section.row,
            },
            at: section.at,
            length: section.length,
            under: under.filter(|u| !u.points.is_empty()),
        })
    }

    /// Where the loop of the curve of `block`'s `param` is, as heard at
    /// `now_ms`, or parked: that of its [`Project::clock`].
    pub(super) fn stands(&self, block: BlockId, param: &str, now_ms: f64) -> Option<Place> {
        self.places(now_ms).of(self.session.project(), block, param)
    }

    /// Where every track is.
    pub(super) fn places(&self, now_ms: f64) -> Places {
        let project = self.session.project();
        let tracks = project.tracks().iter();
        let places = tracks.filter_map(|t| Some((t.seq, self.track_stands(t.seq, now_ms)?)));
        let tracks: Vec<_> = places.collect();
        let song = project.song(self.session.cue().song);
        let given = tracks.iter().find_map(|(_, place)| {
            let section = place.section?;
            Some((song?.rows.get(section.row)?.pattern, section))
        });
        Places { tracks, given }
    }

    /// Where the sequencer `track` is: the engine's last report, and the
    /// time since at the song's tempo while it plays; or, before the first,
    /// the start of what is cued.
    pub(super) fn track_stands(&self, track: BlockId, now_ms: f64) -> Option<Place> {
        let project = self.session.project();
        let slot = u16::try_from(slot_of(project, track)?).ok()?;
        let report = self.engine.as_ref().and_then(|(status, at)| {
            let head = status.playheads.of(slot)?;
            Some((status, head, now_ms - at))
        });
        let (pattern, at) = match report {
            Some((status, head, since)) => {
                let rate = project.param(track, "rate").unwrap_or(1.0);
                let step = step_ticks(rate as f32);
                let within = if status.flags & PLAYING != 0 {
                    // The report names the step the last frame was on; the
                    // position is the next frame's, so a hair before it.
                    let gone = since.clamp(0.0, REPORT_MS) / 60_000.0 * self.tempo();
                    (status.ticks / step - 1e-3).rem_euclid(1.0) + gone * PPQ / step
                } else {
                    (status.ticks / step).rem_euclid(1.0)
                };
                let pattern = PatternId(head.pattern.into());
                (pattern, f64::from(head.step) + within)
            }
            None => (self.session.cue().starts(project), 0.0),
        };
        let length = f64::from(project.sequence(track, pattern)?.length);
        Some(Place {
            pattern,
            at: at.rem_euclid(length),
            length,
            section: self.section(track, pattern, now_ms),
        })
    }

    /// Where the song is in its section, if `track` plays `pattern` for one:
    /// joining the song waits for the loop's end.
    fn section(&self, track: BlockId, pattern: PatternId, now_ms: f64) -> Option<Section> {
        let (project, cue) = (self.session.project(), self.session.cue());
        let ticks = self.engine.as_ref().map_or(0.0, |(status, at)| {
            let playing = status.flags & PLAYING != 0;
            let since = if playing { now_ms - at } else { 0.0 };
            status.ticks + since.clamp(0.0, REPORT_MS) / 60_000.0 * self.tempo() * PPQ
        });
        let (row, at) = cue.section(project, ticks)?;
        let song = project.song(cue.song)?;
        let length = song.rows[row].ticks(song) / step_ticks(1.0);
        (song.rows[row].plays(track) == pattern).then_some(Section { row, at, length })
    }

    /// The turns of `params` that a take keeps, each with its value: knobs
    /// and faders that can have a curve; none unless it can keep them all.
    fn kept(&self, params: Option<Vec<(BlockId, &str, f64)>>, now_ms: f64) -> Vec<Turn> {
        if !self.session.transport().recording() {
            return Vec::new();
        }
        let turn = |(block, id, value)| {
            let turn = self.taken(Hand::Push, block, id, now_ms)?;
            let knob = !matches!(turn.param.curve, Curve::Stepped(_));
            knob.then_some(Turn { value, ..turn })
        };
        let turns: Option<Vec<_>> =
            params.map_or(Some(Vec::new()), |all| all.into_iter().map(turn).collect());
        turns.unwrap_or_default()
    }

    /// `block`'s param `id` as it stands, in `hand`.
    fn taken(&self, hand: Hand, block: BlockId, id: &str, now_ms: f64) -> Option<Turn> {
        let project = self.session.project();
        let param = project.drawable(block, id)?;
        let was =
            (project.param(block, id)).unwrap_or_else(|| project.parameter_default(block, param));
        Some(Turn {
            hand,
            block,
            param,
            rest: param.to_normalized(was as f32).into(),
            value: was,
            on: self.writes_on(block, param, now_ms)?,
            path: Vec::new(),
            until: 0.0,
        })
    }

    /// Moves `gesture` to `command`. The first move of a control a curve has
    /// starts from there ([`Self::pick_up`]); a take keeps the moves, or else
    /// the hand takes the control over. Returns whether the song changed, and
    /// whether the control went elsewhere than `command` says.
    pub(super) fn drive(
        &mut self,
        gesture: u64,
        mut command: Command,
        now_ms: f64,
    ) -> (Result<bool, SessionError>, bool) {
        if insert::owns(&command) {
            let pedals = self.insert.session();
            return (pedals.update(Actor::User, gesture, command, now_ms), false);
        }
        let mut picked = false;
        let mut hands = Vec::new();
        if !self.moves.has(gesture) {
            picked = self.pick_up(gesture, &mut command, now_ms);
            let mut turns = self.kept(params(&command), now_ms);
            for turn in &mut turns {
                turn.hand = Hand::Gesture(gesture);
            }
            if turns.is_empty() {
                hands = self.takes(Some(gesture), &mut command, now_ms);
            }
            self.moves.turns.extend(turns);
        }
        let values = params(&command).unwrap_or_default();
        for turn in self
            .moves
            .turns
            .iter_mut()
            .filter(|t| t.hand == Hand::Gesture(gesture))
        {
            let to = values
                .iter()
                .find(|v| (v.0, v.1) == (turn.block, turn.param.id));
            turn.value = to.map_or(turn.value, |v| v.2);
        }
        let done = (self.session).update(Actor::User, gesture, command, now_ms);
        match done {
            Ok(_) => self.hands.take(hands),
            Err(_) => self.moves.drop(gesture),
        }
        if !self.moves.turns.is_empty() {
            self.mark(now_ms);
            self.perform();
        }
        (done, picked)
    }

    /// The curve that `turn` is written over.
    fn lane(&self, turn: &Turn) -> Vec<Breakpoint> {
        let project = self.session.project();
        let drawing = project.curve(turn.on.over, turn.block, turn.param.id);
        drawing.map_or(Vec::new(), |d| traced(turn.param, &d.points))
    }

    /// Ends `gesture`: its one undo step, or the take's.
    pub(super) fn finish(&mut self, gesture: u64, now_ms: f64) -> bool {
        if !self.moves.has(gesture) {
            self.hands.end(gesture);
            self.session.end(Actor::User, gesture);
            self.insert.end(gesture);
            return false;
        }
        if self.session.transport().recording() {
            self.mark(now_ms);
        }
        let turns = core::mem::take(&mut self.moves.turns).into_iter();
        let (done, rest): (Vec<_>, _) = turns.partition(|t| t.hand == Hand::Gesture(gesture));
        self.moves.turns = rest;
        self.call_off(gesture).ok();
        for turn in &done {
            self.write(turn, now_ms);
            let held = (turn.block, turn.param.id, turn.value);
            self.moves.settling.push(held);
        }
        true
    }

    /// Writes what `turn` noted over the curve that is there.
    fn write(&mut self, turn: &Turn, now_ms: f64) {
        let old = self.lane(turn);
        // A throw sets two params and may leave one where it was. A choice
        // is kept all the same: the rate a repeat was held at.
        let stepped = matches!(turn.param.curve, Curve::Stepped(_));
        let rests = !stepped && turn.path.iter().all(|p| p.value == turn.rest);
        if turn.hand == Hand::Hold && old.is_empty() && rests {
            return;
        }
        let path = match turn.hand {
            Hand::Push => over(&old, &turn.path(), &turn.on, turn.rest),
            _ => turn.path(),
        };
        let write = if stepped { overdub_held } else { overdub };
        // Round the hand a new curve of a section lets go: what plays there
        // goes on.
        let section = matches!(turn.on.over, Span::Section { .. });
        let fresh = section && old.is_empty();
        let bare = [Breakpoint {
            tension: LET_GO.into(),
            ..flat(0.0, 0.0)
        }];
        let old = if fresh { &bare[..] } else { &old };
        let mut points = write(old, &path, turn.on.length, turn.rest);
        // Where nothing plays, a knob stays as it was left.
        let stays = fresh && turn.on.under.is_none() && turn.gesture().is_some();
        if stays && points.last().is_some_and(|p| p.tension as f32 == LET_GO) {
            points.pop();
        }
        if points.is_empty() {
            return;
        }
        // One that was off plays again.
        let project = self.session.project();
        let was = project.curve(turn.on.over, turn.block, turn.param.id);
        let command = Command::SetCurve {
            block: turn.block,
            param: turn.param.id.into(),
            over: turn.on.over,
            points: Some(Drawing {
                points: automation::kept(turn.param, &points),
                every: was.map_or(Every::Loop, |d| d.every),
                off: false,
            }),
        };
        if let Err(e) = self.session.trace(Actor::User, command, now_ms) {
            self.refused(&e, now_ms);
        }
    }

    /// Notes where the controls under a hand stand now, or ends their
    /// moves with the take. Returns whether the song changed.
    pub(super) fn trace(&mut self, now_ms: f64) -> bool {
        let mut changed = self.lean(now_ms);
        if self.session.transport().recording() {
            return self.mark(now_ms) || changed;
        }
        while let Some(gesture) = self.moves.turns.iter().find_map(Turn::gesture) {
            changed |= self.leave(gesture, now_ms);
        }
        changed
    }

    /// Follows the strip: writes what it pushed or held and does no more, or
    /// no longer in a take, and takes up what is new. Returns whether the
    /// song changed.
    fn lean(&mut self, now_ms: f64) -> bool {
        let recording = self.session.transport().recording();
        if recording {
            // What a key took hold of in this very frame.
            self.perform();
        }
        let moves = &self.moves;
        let idle = moves.pushes.is_empty() && moves.holds.is_empty();
        if moves.turns.is_empty() && (!recording || idle) {
            return false;
        }
        let track = self.session.selection().track();
        let tracks = self.session.project().tracks().iter();
        let played = tracks
            .clone()
            .find(|t| Some(t.seq) == track)
            .map(|t| t.target);
        let turns = core::mem::take(&mut self.moves.turns);
        let (stay, gone): (Vec<_>, Vec<_>) = turns.into_iter().partition(|t| match t.hand {
            Hand::Gesture(_) => true,
            hand => {
                let on = hand == Hand::Hold || played == Some(t.block);
                recording && on && self.moves.stands(t).is_some()
            }
        });
        self.moves.turns = stay;
        let mut changed = false;
        for mut turn in gone.into_iter().filter(|t| !t.path.is_empty()) {
            changed = true;
            let on = self.writes_on(turn.block, turn.param, now_ms);
            if let Some(on) = on.filter(|on| on.over == turn.on.over) {
                turn.note(on);
            }
            // It springs back to what plays there.
            turn.path = turn.path();
            turn.until += SPRING;
            let plays = match turn.hand {
                Hand::Push => Some(0.0),
                _ => turn.on.plays(&self.lane(&turn), turn.until),
            };
            // A switch is let go where its path ends.
            if !matches!(turn.param.curve, Curve::Stepped(_)) {
                turn.path.push(flat(turn.until, plays.unwrap_or(turn.rest)));
            }
            self.write(&turn, now_ms);
        }
        if recording {
            for (at, by) in self.moves.pushes.clone() {
                let mut turns = self.moves.turns.iter();
                if by != 0.0 && !turns.any(|t| (t.block, t.param.id) == at) {
                    let turns = self.kept(Some(vec![(at.0, at.1, 0.0)]), now_ms);
                    self.moves.turns.extend(turns);
                }
            }
            for ((block, id), _) in self.moves.holds.clone() {
                let mut turns = self.moves.turns.iter();
                if !turns.any(|t| (t.block, t.param.id) == (block, id)) {
                    let turn = self.taken(Hand::Hold, block, id, now_ms);
                    self.moves.turns.extend(turn);
                }
            }
        }
        changed
    }

    /// Notes where the controls stand. One that stood into another pattern
    /// or section leaves its curve in the one before and goes on; a pattern the person
    /// cued begins another take, as it does for notes. Returns whether the
    /// song changed.
    fn mark(&mut self, now_ms: f64) -> bool {
        let mut changed = false;
        let mut turns = core::mem::take(&mut self.moves.turns);
        for turn in &mut turns {
            let Some(on) = self.writes_on(turn.block, turn.param, now_ms) else {
                continue;
            };
            if on.over != turn.on.over {
                // From one section into the next no moment is lost.
                let through = matches!(on.over, Span::Section { .. })
                    && on.at < 1.0
                    && turn.on.length - turn.until < 1.0;
                if through {
                    turn.until = turn.on.length - SPRING;
                }
                self.write(turn, now_ms);
                turn.path.clear();
                changed = true;
                if through {
                    turn.note(On {
                        at: 0.0,
                        ..on.clone()
                    });
                }
            }
            turn.value = self.moves.stands(turn).unwrap_or(turn.value);
            turn.note(on);
        }
        self.moves.turns = turns;
        if changed && !self.session.cue().song_mode {
            self.session.cut_take();
        }
        changed
    }

    /// The hand's control is let go for it, as its take ended.
    fn leave(&mut self, gesture: u64, now_ms: f64) -> bool {
        self.grips.retain(|g| g.gesture != gesture);
        self.turning = self.turning.filter(|t| t.1 != gesture);
        self.knobs.leave(gesture);
        self.finish(gesture, now_ms)
    }

    /// Lets go of what the engine has the curves of by now.
    pub(super) fn settle(&mut self) {
        if !self.moves.settling.is_empty() {
            self.moves.settling.clear();
            self.perform();
        }
    }
}
