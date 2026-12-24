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
//! What the performance strip does is kept as well: the stick on a track is
//! a push off what plays there, and what is held on a mix is the value its
//! Punch FX have for that time, with FILL one on the mixer.

use super::*;
use confu_engine::status::PLAYING;
use confu_modules::seq::step_ticks;
use confu_sdk::{Curve, PPQ, ParamDescriptor};
use confu_song::automation::{Breakpoint, LANES, Lane, lane_at, overdub, overdub_held};
use confu_song::{FILL, PatternId, slot_of};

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
    /// Whose curve it is: a track, by its sequencer, or a mix, by its
    /// Punch FX or the mixer.
    owner: BlockId,
    block: BlockId,
    param: &'static ParamDescriptor,
    /// Its value before, of its range.
    rest: f64,
    /// Where it stands, in its unit; how far the stick pushes it, of its
    /// range.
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

/// The path of a param that `pushes` moved off the curve `old`, or off
/// `rest` without one: the newest loop of `length` steps of it.
fn over(old: &[Breakpoint], pushes: &[Breakpoint], length: f64, rest: f64) -> Vec<Breakpoint> {
    let (Some(first), Some(last)) = (pushes.first(), pushes.last()) else {
        return Vec::new();
    };
    let (from, to) = (first.at.max(last.at - length), last.at);
    // Where either turns, with the jump as the loop comes round; a bend is
    // followed in quarters of a step.
    let mut at: Vec<f64> = pushes.iter().map(|p| p.at).collect();
    at.push(from);
    if !old.is_empty() {
        let laps = (from / length).floor() as i32..=(to / length).floor() as i32;
        for lap in laps.map(|lap| f64::from(lap) * length) {
            at.push(lap - SPRING);
            at.extend(old.iter().map(|p| lap + p.at));
        }
        at.extend((0..=(4.0 * (to - from)) as u32).map(|n| from + f64::from(n) / 4.0));
    }
    at.retain(|at| (from..=to).contains(at));
    at.sort_by(f64::total_cmp);
    at.dedup();
    let value = |at: f64| {
        let under = lane_at(old, at.rem_euclid(length)).unwrap_or(rest);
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
    /// Where the loop of `owner`'s curves is while the song plays; see
    /// [`Self::stands`].
    fn place(&self, owner: BlockId, now_ms: f64) -> Option<Place> {
        let (status, at) = self.engine.as_ref()?;
        let plays = status.flags & PLAYING != 0 && now_ms - at <= REPORT_MS;
        self.stands(owner, now_ms).filter(|_| plays)
    }

    /// Where the loop of `owner`'s curves is, as heard at `now_ms`, or
    /// parked: a track's own, and for a mix that of the longest track in
    /// the pattern it plays.
    pub(super) fn stands(&self, owner: BlockId, now_ms: f64) -> Option<Place> {
        let project = self.session.project();
        if project.tracks().iter().any(|t| t.seq == owner) {
            return self.track_stands(owner, now_ms);
        }
        project.tracks().iter().find_map(|track| {
            let place = self.track_stands(track.seq, now_ms)?;
            let clock = project.pattern(place.pattern)?.clock();
            (clock == Some(track.seq)).then_some(place)
        })
    }

    /// Where the sequencer `track` is: the engine's last report, and the
    /// time since at the song's tempo while it plays; or, before the first,
    /// the start of what is cued.
    fn track_stands(&self, track: BlockId, now_ms: f64) -> Option<Place> {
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
        })
    }

    /// The params `command` turns whose moves a take can keep, each with
    /// its value; none unless it can keep them all. Says so when the
    /// pattern has no curve left for one.
    fn kept(&mut self, params: Option<Vec<(BlockId, &str, f64)>>, now_ms: f64) -> Vec<Turn> {
        if !self.session.transport().recording() {
            return Vec::new();
        }
        let project = self.session.project();
        let track = self.session.selection().track();
        let track = track.and_then(|seq| project.tracks().iter().find(|t| t.seq == seq));
        let (Some(track), Some(params)) = (track, params) else {
            return Vec::new();
        };
        let Some(place) = self.place(track.seq, now_ms) else {
            return Vec::new();
        };
        let lanes = (project.sequence(track.seq, place.pattern)).map_or(&[][..], |s| &s.lanes);
        let descriptor = track.target_descriptor();
        // A control under a hand has its curve to come.
        let coming = self.moves.turns.iter().filter(|t| {
            let here = (t.owner, t.pattern) == (track.seq, place.pattern);
            here && !lanes.iter().any(|l| l.param == t.param.id)
        });
        let mut room = LANES.saturating_sub(lanes.len() + coming.count());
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
                hand: Hand::Push,
                owner: track.seq,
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

    /// The turn of `param`, which the strip holds on the mix `block`: any
    /// param of its Punch FX, as a mix has a curve for each.
    fn holding(&self, block: BlockId, id: &'static str, now_ms: f64) -> Option<Turn> {
        let project = self.session.project();
        let place = self.place(block, now_ms)?;
        let descriptor = match id {
            FILL => &confu_modules::seq::DESCRIPTOR,
            _ => project.block_descriptor(block)?,
        };
        let param = &descriptor.params[descriptor.param_index(id)?];
        let was = project.param(block, id).unwrap_or(param.default.into());
        Some(Turn {
            hand: Hand::Hold,
            owner: block,
            block,
            param,
            rest: param.to_normalized(was as f32).into(),
            value: was,
            pattern: place.pattern,
            length: place.length,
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

    /// The curve `turn`'s pattern has for its param.
    fn lane(&self, turn: &Turn) -> Option<&Lane> {
        let lanes = (self.session.project()).lanes(turn.owner, turn.pattern)?;
        lanes.iter().find(|l| l.param == turn.param.id)
    }

    /// Ends `gesture`: its one undo step, or the take's.
    pub(super) fn finish(&mut self, gesture: u64, now_ms: f64) -> bool {
        if !self.moves.has(gesture) {
            self.hands.end(gesture);
            self.session.end(Actor::User, gesture);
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

    /// Writes what `turn` noted over the curve of its pattern.
    fn write(&mut self, turn: &Turn, now_ms: f64) {
        let project = self.session.project();
        let Some(lanes) = project.lanes(turn.owner, turn.pattern) else {
            return;
        };
        let mut lanes = lanes.to_vec();
        let at = lanes.iter().position(|l| l.param == turn.param.id);
        let old = at.map_or(&[][..], |at| &lanes[at].points);
        // A throw sets two params and may leave one where it was. A choice
        // is kept all the same: the rate a repeat was held at.
        let stepped = matches!(turn.param.curve, Curve::Stepped(_));
        let rests = !stepped && turn.path.iter().all(|p| p.value == turn.rest);
        if turn.hand == Hand::Hold && old.is_empty() && rests {
            return;
        }
        let path = match turn.hand {
            Hand::Push => over(old, &turn.path(), turn.length, turn.rest),
            _ => turn.path(),
        };
        let write = if stepped { overdub_held } else { overdub };
        let points = write(old, &path, turn.length, turn.rest);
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
            track: turn.owner,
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
        let turns = core::mem::take(&mut self.moves.turns);
        let (stay, gone): (Vec<_>, Vec<_>) = turns.into_iter().partition(|t| match t.hand {
            Hand::Gesture(_) => true,
            hand => {
                let on = hand == Hand::Hold || track == Some(t.owner);
                recording && on && self.moves.stands(t).is_some()
            }
        });
        self.moves.turns = stay;
        let mut changed = false;
        for mut turn in gone.into_iter().filter(|t| !t.path.is_empty()) {
            changed = true;
            let place = self.place(turn.owner, now_ms);
            if let Some(place) = place.filter(|p| p.pattern == turn.pattern) {
                turn.note(place);
            }
            // It springs back to what plays there.
            turn.path = turn.path();
            turn.until += SPRING;
            let plays = match turn.hand {
                Hand::Push => Some(0.0),
                _ => (self.lane(&turn))
                    .and_then(|l| lane_at(&l.points, turn.until.rem_euclid(turn.length))),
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
                    let turn = self.holding(block, id, now_ms);
                    self.moves.turns.extend(turn);
                }
            }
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
            let Some(place) = self.place(turn.owner, now_ms) else {
                continue;
            };
            if place.pattern != turn.pattern {
                self.write(turn, now_ms);
                turn.path.clear();
                turn.pattern = place.pattern;
                changed = true;
            }
            turn.value = self.moves.stands(turn).unwrap_or(turn.value);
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
