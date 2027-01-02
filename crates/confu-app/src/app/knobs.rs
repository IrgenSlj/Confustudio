//! The knobs of MIDI gear: one moved while a finger holds a control learns
//! it, and from then on it turns that control as a finger would.
//!
//! A knob seldom stands where its control does, so a turn takes the control
//! on from where it is: the two meet at the end the knob turns to, and go
//! together from there. A control with stops follows the knob at once.

use std::collections::BTreeMap;

use super::*;
use crate::control::{Dial, Param, Swing, Target};
use confu_sdk::Curve;
use confu_song::{CONTROLLERS, Chain, Knob, Turned};

/// How far along its way a knob goes before a held control learns it: gear
/// that lies still may send a step up and down.
const MOVED: f64 = 4.0 / 127.0;
/// Nearer than this a knob and its control stand at the same place.
const MET: f64 = 1.0 / 127.0;

/// The knobs of the gear plugged in.
#[derive(Debug, Default)]
pub(super) struct Knobs {
    /// Where each was last.
    stand: BTreeMap<Knob, Stand>,
    /// The turns under way.
    turns: Vec<Turn>,
    /// The hold the last knobs moved under, whether it has learned one, and
    /// where each was first.
    under: Option<(Hold, bool, BTreeMap<Knob, f64>)>,
}

#[derive(Clone, Copy, Debug)]
struct Stand {
    at: f64,
    /// The travel its last turn asked for, and the travel its control had
    /// then: one that moves in whole steps lags behind.
    asked: Option<(f64, f64)>,
}

#[derive(Debug)]
struct Turn {
    knob: Knob,
    target: Target,
    gesture: u64,
    /// When it last moved.
    at: f64,
}

impl Knobs {
    /// When the next turn ends if its knob rests, in milliseconds from `now_ms`.
    pub fn due(&self, now_ms: f64) -> Option<f64> {
        let left = |t: &Turn| (t.at + wheel::REST_MS - now_ms).max(0.0);
        self.turns.iter().map(left).reduce(f64::min)
    }

    /// Forgets the turn `gesture` is of.
    pub fn leave(&mut self, gesture: u64) {
        self.turns.retain(|t| t.gesture != gesture);
    }
}

impl App {
    /// Controller `controller` of `channel`, 1 to 16, moved to `value`, 0 to
    /// 127. Returns whether the song has that knob: the message is then not
    /// for an instrument.
    pub fn knob(&mut self, channel: u8, controller: u8, value: u8, now_ms: f64) -> bool {
        if controller >= CONTROLLERS {
            return false;
        }
        let knob = Knob {
            channel,
            controller,
        };
        let to = f64::from(value.min(127)) / 127.0;
        let from = self.knobs.stand.get(&knob).copied();
        let asked = from.and_then(|s| s.asked);
        self.knobs.stand.insert(knob, Stand { at: to, asked });
        let Some(turned) = self.session.project().knobs().get(&knob).cloned() else {
            return self.learn(knob, to, now_ms);
        };
        // A finger on the control has it.
        if let Some(target) = self.target_of(&turned)
            && !self.grips.iter().any(|g| g.control.moves(&target))
        {
            self.turn_knob(knob, target, (from, to), now_ms);
        }
        true
    }

    /// Ties `knob` to the control the last finger to land holds, once it has
    /// moved. A hold learns one knob, as gear may send two controllers for
    /// one: a rough value, then a fine one.
    fn learn(&mut self, knob: Knob, to: f64, now_ms: f64) -> bool {
        let Some(grip) = self.grips.last() else {
            return false;
        };
        let control = &grip.control;
        if control.also.is_some() || insert::moves(control) {
            return false;
        }
        let turned = match control.target {
            Target::Param(p) => (Some(p.block), p.descriptor.id),
            Target::Song(Dial::Tempo(_)) => (None, "tempo"),
            Target::Song(Dial::Swing(Swing::Song(_))) => (None, "swing"),
            Target::Song(Dial::Swing(Swing::Group(of) | Swing::Track(of))) => (Some(of), "swing"),
            Target::Song(Dial::Fine(track)) => (Some(track), "fine"),
            Target::Step(_) => return false,
        };
        let hold = grip.hold;
        let under = (self.knobs.under.take()).filter(|(on, ..)| *on == hold);
        let (_, learned, mut first) = under.unwrap_or((hold, false, BTreeMap::new()));
        let moved = (to - *first.entry(knob).or_insert(to)).abs() >= MOVED;
        let learns = moved && !learned;
        self.knobs.under = Some((hold, learned || learns, first));
        if !learns {
            return false;
        }
        let to = Some(Turned {
            block: turned.0,
            param: turned.1.to_owned(),
        });
        let tie = Command::MapKnob { knob, to };
        match self.session.apply(Actor::User, None, tie, now_ms) {
            Ok(_) => {
                let said = Text::KnobLearned.with(knob.controller);
                self.messages.say(&said, now_ms);
                true
            }
            Err(e) => {
                self.refused(&e, now_ms);
                false
            }
        }
    }

    /// The control `turned` names, as it is now: with a step or a scene held
    /// it locks there, as under a finger.
    fn target_of(&self, turned: &Turned) -> Option<Target> {
        let project = self.session.project();
        let target = match (turned.block, turned.param.as_str()) {
            (None, "tempo") => Target::Song(Dial::Tempo(self.session.cue().song)),
            (None, _) => Target::Song(Dial::Swing(Swing::Song(self.session.cue().song))),
            (Some(of), "swing") if project.topology().group(of).is_some() => {
                Target::Song(Dial::Swing(Swing::Group(of)))
            }
            (Some(of), "swing") if project.tracks().iter().any(|t| t.seq == of) => {
                Target::Song(Dial::Swing(Swing::Track(of)))
            }
            (Some(of), "fine") if project.tracks().iter().any(|t| t.seq == of) => {
                Target::Song(Dial::Fine(of))
            }
            (Some(block), param) => Target::Param(Param::of(project, block, param)?),
        };
        let shown = (self.controls.iter())
            .filter(|c| c.target.param().is_some() && c.also.is_none())
            .find(|c| c.moves(&target));
        let target = shown.map_or(target, |c| c.target);
        Some(target.within(self.locking.map(|(scene, _)| scene)))
    }

    /// Turns `target` as `knob` went from where it stood to `to`.
    fn turn_knob(
        &mut self,
        knob: Knob,
        target: Target,
        (from, to): (Option<Stand>, f64),
        now_ms: f64,
    ) {
        let stops = |p: &Param| matches!(p.descriptor.curve, Curve::Stepped(_));
        let now = target.travel(self.session.project());
        let travel = if target.param().is_some_and(stops) {
            to
        } else {
            // Where a knob was before its first message, no one knows.
            let Some(from) = from else { return };
            let lags = from.asked.filter(|&(_, had)| had == now);
            meet(lags.map_or(now, |(asked, _)| asked), from.at, to)
        };
        let command = target.to(travel);
        if let Some(hold) = self.joins(&command) {
            let done = self.session.update(Actor::User, hold, command, now_ms);
            done.unwrap_or(false);
        } else {
            let gesture = self.knob_gesture(knob, target, now_ms);
            let done = self.drive(gesture, command, now_ms).0;
            done.unwrap_or_else(|e| self.refused(&e, now_ms));
        }
        let had = target.travel(self.session.project());
        let asked = Some((travel, had));
        self.knobs.stand.insert(knob, Stand { at: to, asked });
    }

    /// The gesture of the turn under way, or of a new one.
    fn knob_gesture(&mut self, knob: Knob, target: Target, now_ms: f64) -> u64 {
        let on = |t: &&mut Turn| t.knob == knob && t.target == target;
        if let Some(turn) = self.knobs.turns.iter_mut().find(on) {
            turn.at = now_ms;
            return turn.gesture;
        }
        self.rest();
        self.rest_knobs(now_ms, |t| t.knob == knob || t.target == target);
        let gesture = self.next_gesture();
        self.knobs.turns.push(Turn {
            knob,
            target,
            gesture,
            at: now_ms,
        });
        gesture
    }

    /// Ends the turns whose knobs rest: each is one undo step.
    pub(super) fn settle_knobs(&mut self, now_ms: f64) {
        self.rest_knobs(now_ms, |t| now_ms - t.at >= wheel::REST_MS);
    }

    /// Frees `control` for a finger.
    pub(super) fn yield_knobs(&mut self, control: &Control, now_ms: f64) {
        self.rest_knobs(now_ms, |t| control.moves(&t.target));
    }

    fn rest_knobs(&mut self, now_ms: f64, ends: impl Fn(&Turn) -> bool) {
        while let Some(at) = self.knobs.turns.iter().position(&ends) {
            let turn = self.knobs.turns.swap_remove(at);
            self.finish(turn.gesture, now_ms.min(turn.at + wheel::REST_MS));
        }
    }
}

/// Where a control at `travel` goes as its knob goes from `from` to `to`: the
/// same share of what is left that way.
fn meet(travel: f64, from: f64, to: f64) -> f64 {
    let share = if to > from {
        (to - from) / (1.0 - from)
    } else if to < from {
        (from - to) / from
    } else {
        return travel;
    };
    let end = if to > from { 1.0 } else { 0.0 };
    let next = travel + (end - travel) * share;
    if (next - to).abs() < MET { to } else { next }
}

/// What the knob that turns `to` is said to turn: `Bass Cutoff`.
pub(crate) fn called(project: &Project, to: &Turned) -> String {
    let Some(of) = to.block else {
        let tempo = to.param == "tempo";
        return if tempo { Text::Tempo } else { Text::Swing }
            .name()
            .to_owned();
    };
    let topology = project.topology();
    let voice = |channel: usize| topology.voices.iter().find(|v| v.channel == channel);
    // A mixer channel's own: `ch3_gain` is the third's.
    let (channel, _) = to.param.split_once('_').unwrap_or_default();
    let channel =
        (channel.strip_prefix("ch")).and_then(|n| n.parse::<usize>().ok()?.checked_sub(1));
    let instrument = match (of == topology.mixer, topology.chain_of(of)) {
        (true, _) => channel.and_then(voice).map(|v| v.instrument.id),
        (_, Some(Chain::Voice(instrument))) => Some(instrument),
        _ => None,
    };
    let plays = |t: &&confu_song::Track| t.seq == of || Some(t.target) == instrument;
    let mut said = Vec::new();
    if let Some(track) = project.tracks().iter().find(plays) {
        said.push(track.name.clone());
    } else if let Some(group) = topology.group(of) {
        said.push(group.name.clone());
    } else if of == topology.bus || of == topology.mixer {
        said.push(Text::Master.name().to_owned());
    }
    let inner = |b: &confu_song::Block| b.id == of && Some(of) != instrument;
    if ![topology.mixer, topology.bus].contains(&of)
        && topology.group(of).is_none()
        && let Some(block) = topology.blocks().find(inner)
    {
        said.push(crate::pedal::called(topology, &block));
    }
    let param = Param::of(project, of, &to.param).map(|p| p.descriptor.name);
    let param = param.unwrap_or_else(|| Text::Swing.name());
    let own = param.strip_prefix("Ch ").and_then(|n| n.split_once(' '));
    said.push(own.map_or(param, |(_, name)| name).to_owned());
    said.join(" ")
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn a_knob_and_its_control_meet_at_the_end_it_turns_to() {
        for (travel, from) in [(0.9_f64, 0.2), (0.1, 0.7), (0.5, 0.0), (0.5, 1.0)] {
            // At its end already, a knob has no way to turn there.
            for end in [0.0, 1.0].into_iter().filter(|&end| end != from) {
                let (mut at, mut knob) = (travel, from);
                while knob != end {
                    let next = f64::clamp(knob + f64::signum(end - knob) / 127.0, 0.0, 1.0);
                    let moved = meet(at, knob, next);
                    let back = (at - moved) * (end - at).signum();
                    assert!(back < MET, "it turns back by {back}");
                    assert!((moved - at).abs() < 0.12, "nor jumps: {at} to {moved}");
                    (at, knob) = (moved, next);
                }
                assert_eq!(at, end, "from {travel} with the knob at {from}");
            }
        }
        assert_eq!(meet(0.3, 0.5, 0.5), 0.3);
    }
}
