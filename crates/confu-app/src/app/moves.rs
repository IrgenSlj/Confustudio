//! Controls turned while a take is on (A5): what the hand did is written as
//! automation, one curve a control, when it lets go.
//!
//! A turn is the gesture it always was, so every view shows it. The engine
//! holds its value over the curve and the step locks that are there, and
//! each frame notes where the song is and where the control stands. Let go,
//! the control returns to the value it had and the curve joins the take:
//! one undo step. The hold ends once the engine has the curve, so the sound
//! never falls back between the two.

use super::*;
use confu_engine::status::PLAYING;
use confu_modules::seq::step_ticks;
use confu_sdk::{Curve, PPQ, ParamDescriptor};
use confu_song::automation::{Breakpoint, LANES, Lane, lane_at, overdub};
use confu_song::{PatternId, slot_of};

/// The longest a report of where the song is still says it, in
/// milliseconds.
const REPORT_MS: f64 = 500.0;
/// Readings closer than this, in steps, are one.
const CLOSE: f64 = 1.0 / 64.0;
/// Standing still for longer than this, in steps, is a rest.
const REST: f64 = 0.5;

/// Where a sequencer is.
#[derive(Clone, Copy, Debug)]
struct Place {
    pattern: PatternId,
    /// Steps into its loop.
    at: f64,
    /// Steps the loop has.
    length: f64,
}

/// One param a hand is turning.
#[derive(Debug)]
struct Turn {
    gesture: u64,
    /// The sequencer whose pattern the curve belongs to.
    track: BlockId,
    block: BlockId,
    param: &'static ParamDescriptor,
    /// Its value before, of its range.
    rest: f64,
    /// Where it stands, in its unit.
    value: f64,
    pattern: PatternId,
    length: f64,
    /// Where it stood, in steps that run on past the loop's end.
    path: Vec<Breakpoint>,
    /// The newest place it was noted at, in the same steps.
    until: f64,
}

/// What the hands do to the controls during a take.
#[derive(Debug, Default)]
pub(super) struct Moves {
    turns: Vec<Turn>,
    /// Let go, and held till the engine has their curves.
    settling: Vec<(BlockId, &'static str, f64)>,
}

impl Moves {
    fn has(&self, gesture: u64) -> bool {
        self.turns.iter().any(|t| t.gesture == gesture)
    }

    /// The params the hands hold, each at its value.
    pub(super) fn held(&self) -> impl Iterator<Item = ((BlockId, &'static str), f32)> {
        let settling = self.settling.iter().map(|&(b, id, v)| ((b, id), v as f32));
        let turning = self.turns.iter();
        settling.chain(turning.map(|t| ((t.block, t.param.id), t.value as f32)))
    }

    /// Forgets what `gesture` did: it was called off.
    pub(super) fn drop(&mut self, gesture: u64) {
        self.turns.retain(|t| t.gesture != gesture);
    }
}

impl Turn {
    fn share(&self) -> f64 {
        f64::from(self.param.to_normalized(self.value as f32))
    }

    /// Notes where it stands at `place`, of the same pattern. Frames come
    /// faster than a finger moves, so what stands still is noted once more
    /// only as a rest ends: a slide is a line and no staircase.
    fn note(&mut self, place: Place) {
        let value = self.share();
        self.length = place.length;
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
    /// Where the sequencer `track` is, as heard at `now_ms`: the engine's
    /// last report, and the time since at the song's tempo.
    fn place(&self, track: BlockId, now_ms: f64) -> Option<Place> {
        let (status, at) = self.engine.as_ref()?;
        let since = now_ms - at;
        if status.flags & PLAYING == 0 || since > REPORT_MS {
            return None;
        }
        let project = self.session.project();
        let head = (status.playheads).of(u16::try_from(slot_of(project, track)?).ok()?)?;
        let pattern = PatternId(head.pattern.into());
        let length = f64::from(project.sequence(track, pattern)?.length);
        let rate = project.param(track, "rate").unwrap_or(1.0);
        let step = step_ticks(rate as f32);
        // The report names the step the last frame was on; the position is
        // the next frame's, so a hair before it.
        let within = (status.ticks / step - 1e-3).rem_euclid(1.0);
        let gone = since.max(0.0) / 60_000.0 * self.tempo() * PPQ / step;
        Some(Place {
            pattern,
            at: (f64::from(head.step) + within + gone).rem_euclid(length),
            length,
        })
    }

    /// The params `command` turns whose moves a take can keep, each with
    /// its value; none unless it can keep them all. Says so when the
    /// pattern has no curve left for one.
    fn kept(&mut self, command: &Command, now_ms: f64) -> Vec<Turn> {
        if !self.session.transport().recording() {
            return Vec::new();
        }
        let project = self.session.project();
        let track = self.session.selection().track();
        let track = track.and_then(|seq| project.tracks().iter().find(|t| t.seq == seq));
        let (Some(track), Some(params)) = (track, params(command)) else {
            return Vec::new();
        };
        let Some(place) = self.place(track.seq, now_ms) else {
            return Vec::new();
        };
        let lanes = (project.sequence(track.seq, place.pattern)).map_or(&[][..], |s| &s.lanes);
        let descriptor = track.target_descriptor();
        let mut room = LANES - lanes.len();
        let mut turns = Vec::new();
        for (block, id, value) in params {
            let Some(index) = descriptor.param_index(id).filter(|_| block == track.target) else {
                return Vec::new();
            };
            let param = &descriptor.params[index];
            if matches!(param.curve, Curve::Stepped(_)) {
                return Vec::new();
            }
            if !lanes.iter().any(|l| l.param == id) {
                let Some(left) = room.checked_sub(1) else {
                    let said = Text::CurvesFull.name();
                    if self.speaker.status(now_ms) != Some(said) {
                        self.speaker.say(said, now_ms);
                    }
                    return Vec::new();
                };
                room = left;
            }
            let was = (project.param(block, id))
                .unwrap_or_else(|| project.parameter_default(block, param));
            turns.push(Turn {
                gesture: 0,
                track: track.seq,
                block,
                param,
                rest: f64::from(param.to_normalized(was as f32)),
                value,
                pattern: place.pattern,
                length: place.length,
                path: Vec::new(),
                until: 0.0,
            });
        }
        turns
    }

    /// Moves `gesture` to `command`. The first move of one a take keeps
    /// starts from where the curve that plays has the control, so the sound
    /// does not jump. Returns whether the song changed, and whether the
    /// control went elsewhere than `command` says.
    pub(super) fn drive(
        &mut self,
        gesture: u64,
        mut command: Command,
        now_ms: f64,
    ) -> (bool, bool) {
        let mut picked = false;
        if !self.moves.has(gesture) {
            let mut turns = self.kept(&command, now_ms);
            for turn in &mut turns {
                turn.gesture = gesture;
                let place = self.place(turn.track, now_ms);
                let lane = self.lane(turn);
                let plays = place.and_then(|p| lane_at(&lane?.points, p.at));
                if let Some(plays) = plays {
                    let share = (plays + turn.share() - turn.rest).clamp(0.0, 1.0);
                    turn.value = f64::from(turn.param.from_normalized(share as f32));
                    picked = true;
                }
            }
            if picked {
                let sets = turns.iter().map(|t| Command::SetParam {
                    block: t.block,
                    id: t.param.id.into(),
                    value: Some(t.value),
                });
                let mut sets: Vec<_> = sets.collect();
                command = match command {
                    Command::Batch(_) => Command::Batch(sets),
                    _ => sets.remove(0),
                };
            }
            self.moves.turns.extend(turns);
        }
        let values = params(&command).unwrap_or_default();
        for turn in self.moves.turns.iter_mut().filter(|t| t.gesture == gesture) {
            let to = values
                .iter()
                .find(|v| (v.0, v.1) == (turn.block, turn.param.id));
            turn.value = to.map_or(turn.value, |v| v.2);
        }
        let done = (self.session).update(Actor::User, gesture, command, now_ms);
        if done.is_err() {
            self.moves.drop(gesture);
        }
        if !self.moves.turns.is_empty() {
            self.mark(now_ms);
            self.perform();
        }
        (done.unwrap_or(false), picked)
    }

    /// The curve `turn`'s pattern has for its param.
    fn lane(&self, turn: &Turn) -> Option<&Lane> {
        let sequence = (self.session.project()).sequence(turn.track, turn.pattern)?;
        sequence.lanes.iter().find(|l| l.param == turn.param.id)
    }

    /// Ends `gesture`: its one undo step, or the take's.
    pub(super) fn finish(&mut self, gesture: u64, now_ms: f64) -> bool {
        if !self.moves.has(gesture) {
            self.session.end(Actor::User, gesture);
            return false;
        }
        if self.session.transport().recording() {
            self.mark(now_ms);
        }
        let turns = core::mem::take(&mut self.moves.turns).into_iter();
        let (done, rest): (Vec<_>, _) = turns.partition(|t| t.gesture == gesture);
        self.moves.turns = rest;
        self.session.cancel(Actor::User, gesture).ok();
        for turn in &done {
            self.write(turn, now_ms);
            let held = (turn.block, turn.param.id, turn.value);
            self.moves.settling.push(held);
        }
        true
    }

    /// Writes what `turn` noted over the curve of its pattern.
    fn write(&mut self, turn: &Turn, now_ms: f64) {
        let project = self.session.project();
        let Some(sequence) = project.sequence(turn.track, turn.pattern) else {
            return;
        };
        let mut lanes = sequence.lanes.clone();
        let at = lanes.iter().position(|l| l.param == turn.param.id);
        let old = at.map_or(&[][..], |at| &lanes[at].points);
        let points = overdub(old, &turn.path(), turn.length, turn.rest);
        if points.is_empty() {
            return;
        }
        match at {
            Some(at) => lanes[at].points = points,
            None => lanes.push(Lane {
                param: turn.param.id.into(),
                points,
            }),
        }
        let command = Command::SetLanes {
            track: turn.track,
            pattern: turn.pattern,
            lanes,
        };
        if let Err(e) = self.session.trace(Actor::User, command, now_ms) {
            self.refused(&e, now_ms);
        }
    }

    /// Notes where the controls under a hand stand now, or ends their
    /// moves with the take. Returns whether the song changed.
    pub(super) fn trace(&mut self, now_ms: f64) -> bool {
        if self.session.transport().recording() {
            return self.mark(now_ms);
        }
        let mut changed = false;
        while let Some(gesture) = self.moves.turns.first().map(|t| t.gesture) {
            changed |= self.leave(gesture, now_ms);
        }
        changed
    }

    /// Notes where the controls stand. One that stood into another pattern
    /// leaves its curve in the one before and goes on; a pattern the person
    /// cued begins another take, as it does for notes. Returns whether the
    /// song changed.
    fn mark(&mut self, now_ms: f64) -> bool {
        let mut changed = false;
        let mut turns = core::mem::take(&mut self.moves.turns);
        for turn in &mut turns {
            let Some(place) = self.place(turn.track, now_ms) else {
                continue;
            };
            if place.pattern != turn.pattern {
                self.write(turn, now_ms);
                turn.path.clear();
                turn.pattern = place.pattern;
                changed = true;
            }
            turn.note(place);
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
