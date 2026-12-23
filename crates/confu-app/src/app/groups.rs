//! What the strip's keys do to groups: picking tracks, gathering them in a
//! group, folding it, and landing a dragged key. Each edit is one undo
//! step; picks and folds are the device's own.

use super::*;
use crate::strip::{Place, places};
use confu_song::Chain;

impl App {
    /// What a finger on the strip asked for as it let go.
    pub(super) fn strip_ask(&mut self, ask: Option<strip::Ask>, now_ms: f64) -> bool {
        // With Ctrl or the command key a tap picks.
        let flips = self.ctx.input(|i| i.modifiers.command);
        match ask {
            None => false,
            Some(strip::Ask::Select(track) | strip::Ask::Mute { track, .. }) if flips => {
                self.pick(track)
            }
            Some(strip::Ask::Pick(track, held)) => {
                // The held one is in, whatever it was.
                let held = held.filter(|held| !self.strip.picked.contains(held));
                held.is_some_and(|held| self.pick(held)) | self.pick(track)
            }
            Some(strip::Ask::Select(track)) => {
                let dropped = self.strip.unpick();
                self.session.select(Select::Track(track)) | dropped
            }
            Some(strip::Ask::Mix(key)) => self.mix_key(key, now_ms),
            Some(strip::Ask::Mute { track, now }) => self.mute(&[track], false, now, now_ms),
            Some(strip::Ask::Move { from, to }) => {
                let places = places::places(self.session.project(), &self.strip.folded);
                let Some(command) = places::land(self.session.project(), &places, from, to) else {
                    self.speaker.say(Text::KitStays.name(), now_ms);
                    return true;
                };
                (self.session)
                    .apply(Actor::User, None, command, now_ms)
                    .unwrap_or(false)
            }
        }
    }

    /// The master's key held throws the Band a party on the whole glass,
    /// and held again ends it. Returns whether it did.
    pub(super) fn party(&mut self, now_ms: f64) -> bool {
        if !self.strip.parties(now_ms) {
            return false;
        }
        let on = self.saver.party(now_ms);
        let say = if on { Text::Party } else { Text::PartyOver };
        self.speaker.say(say.name(), now_ms);
        true
    }

    /// Picks the track, with those that share its instrument, or lets them
    /// go.
    fn pick(&mut self, track: BlockId) -> bool {
        let all = places::together(self.session.project(), track);
        let picked = &mut self.strip.picked;
        if picked.contains(&track) {
            picked.retain(|seq| !all.contains(seq));
        } else {
            picked.extend(all);
        }
        true
    }

    /// The picked tracks, or else the one in hand, into a new group, which
    /// is in hand then.
    pub(super) fn gather(&mut self, now_ms: f64) -> bool {
        let project = self.session.project();
        let mut tracks = self.strip.picked.clone();
        if tracks.is_empty() {
            let track = self.session.selection().track();
            tracks = track.map_or(Vec::new(), |track| places::together(project, track));
        }
        let Some((command, strip, name)) = places::gather(project, &tracks) else {
            self.speaker.say(Text::GroupsFull.name(), now_ms);
            return true;
        };
        if let Outcome::Refused(e) = self.apply(Action::Edit(command), now_ms) {
            return self.refused(&e, now_ms);
        }
        self.strip.unpick();
        self.views.effects.leave();
        self.session.select(Select::Block(strip));
        self.speaker.say(&Text::GroupMade.with(name), now_ms);
        true
    }

    /// A tap on the key of the group `strip`: it takes the group in hand,
    /// and another folds its tracks away or shows them.
    pub(super) fn group_key(&mut self, strip: BlockId, now_ms: f64) -> bool {
        if chains::current(&self.session) == Some(Chain::Group(strip)) {
            return self.fold(strip, now_ms);
        }
        let Some(group) = self.session.project().topology().group(strip) else {
            return false;
        };
        self.speaker.say(&group.name, now_ms);
        self.views.effects.leave();
        self.session.select(Select::Block(strip));
        true
    }

    /// Folds the tracks of the group `strip` away, or shows them.
    pub(super) fn fold(&mut self, strip: BlockId, now_ms: f64) -> bool {
        let folded = &mut self.strip.folded;
        let was = folded.len();
        folded.retain(|&shut| shut != strip);
        let said = if folded.len() < was {
            Text::GroupOpen
        } else {
            folded.push(strip);
            Text::GroupShut
        };
        self.speaker.say(said.name(), now_ms);
        true
    }

    /// One place along the rail, for the key that has the focus or else
    /// what is in hand; past a group it cannot join, a track goes on to
    /// its other side.
    pub(super) fn step_key(&self, right: bool) -> Option<Action> {
        let project = self.session.project();
        let places = places::places(project, &self.strip.folded);
        let focused = self.ctx.memory(|m| m.focused());
        let hand = match chains::current(&self.session) {
            Some(Chain::Group(strip)) => Some(strip),
            _ => self.session.selection().track(),
        };
        let at = (places
            .iter()
            .position(|p| focused == Some(strip::id(p.id()))))
        .or_else(|| places.iter().position(|p| Some(p.id()) == hand))?;
        if let Place::Group(group, _) = places[at] {
            let step = if right { 1 } else { -1 };
            let end = if right {
                project.tracks().last()
            } else {
                project.tracks().first()
            };
            let there = end.and_then(|t| places::group_of(project, t)) == Some(group);
            let edit = confu_song::TopologyEdit::MoveGroup { group, step };
            return (!there).then_some(Action::Edit(Command::Topology(edit)));
        }
        let land = |to| places::land(project, &places, at, to);
        let edit = if right {
            (at + 1..places.len()).find_map(land)
        } else {
            (0..at).rev().find_map(land)
        };
        edit.map(Action::Edit)
    }
}
