//! The player's hand on a control that has a curve (A5). The hand has the
//! last word: what it sets is heard at once, from where the curve had the
//! control, and the curve waits, as drawn. It goes on with BACK, with the
//! next PLAY, when the turn is undone and when the curve is edited. None of
//! it is saved, and a render plays the curves.

use super::*;
use crate::curved::{Curved, Curves};
use confu_sdk::{Curve, ParamDescriptor};
use confu_song::PatternId;
use confu_song::automation::{Breakpoint, lane_at};

/// A block's param.
type Place = (BlockId, &'static str);
/// A curve's points in one pattern.
type Drawn<'a> = (PatternId, &'a [Breakpoint]);

/// A control that has a curve, and was turned.
#[derive(Debug)]
pub(super) struct Over {
    control: Place,
    /// Its own value before, none for the default.
    before: Option<f64>,
    /// Its curves then.
    curves: Vec<(PatternId, Vec<Breakpoint>)>,
    /// The gesture that turns it now, and whether its curve waited before
    /// that.
    turning: Option<(u64, bool)>,
    /// Its curve waits. Else no curve has come under the finger yet, or the
    /// turn is undone and may be redone.
    waits: bool,
}

/// The controls the hand took over from their curves.
#[derive(Debug, Default)]
pub(super) struct Hands(Vec<Over>);

impl Hands {
    /// The controls whose curves the engine holds back: under a finger even
    /// before one comes, so that none is heard for a moment.
    pub(super) fn all(&self) -> impl Iterator<Item = Place> {
        let on = self.0.iter().filter(|o| o.waits || o.turning.is_some());
        on.map(|o| o.control)
    }

    /// Lets the curves go on, but where a finger is on the control. Returns
    /// whether one waited.
    pub(super) fn back(&mut self) -> bool {
        let was = self.0.len();
        self.0.retain(|o| o.turning.is_some());
        self.0.len() != was
    }

    /// `gesture` let go: what it took over stays the hand's.
    pub(super) fn end(&mut self, gesture: u64) {
        for over in self.by(gesture) {
            over.turning = None;
        }
    }

    /// `gesture` was called off: what it took over is as it was before.
    fn drop(&mut self, gesture: u64) {
        for over in self.by(gesture) {
            over.waits = over.turning.take().is_some_and(|(_, was)| was);
        }
    }

    fn by(&mut self, gesture: u64) -> impl Iterator<Item = &mut Over> {
        let on = move |o: &&mut Over| o.turning.is_some_and(|t| t.0 == gesture);
        self.0.iter_mut().filter(on)
    }

    fn turns(&self, gesture: Option<u64>, control: Place) -> bool {
        let on = |o: &Over| o.control == control && o.turning.map(|t| t.0) == gesture;
        gesture.is_some() && self.0.iter().any(on)
    }

    fn waits(&self, control: Place) -> bool {
        self.0.iter().any(|o| o.control == control && o.waits)
    }

    /// Takes `new` over.
    pub(super) fn take(&mut self, new: Vec<Over>) {
        for new in new {
            match self.0.iter_mut().find(|o| o.control == new.control) {
                Some(old) if old.waits => old.turning = new.turning.map(|(g, _)| (g, true)),
                Some(old) => *old = new,
                None => self.0.push(new),
            }
        }
    }
}

/// Each param `command` sets, and what to.
fn sets(command: &mut Command) -> Vec<(BlockId, &str, &mut Option<f64>)> {
    match command {
        Command::SetParam { block, id, value } => vec![(*block, id, value)],
        Command::Batch(all) => all.iter_mut().flat_map(sets).collect(),
        _ => Vec::new(),
    }
}

/// `block`'s param `id`.
fn param(project: &Project, block: BlockId, id: &str) -> Option<&'static ParamDescriptor> {
    let descriptor = project.block_descriptor(block)?;
    Some(&descriptor.params[descriptor.param_index(id)?])
}

/// The curves on a control, by their patterns, and whose they are: the first
/// track's that has any there, as the engine plays them, or the mix's own.
fn curves(project: &Project, (block, id): Place) -> Option<(BlockId, Vec<Drawn<'_>>)> {
    let tracks = project.tracks().iter().filter(|t| t.target == block);
    tracks.map(|t| t.seq).chain([block]).find_map(|owner| {
        let on = project.patterns().iter().filter_map(|pattern| {
            let mut lanes = project.lanes(owner, pattern.id)?.iter();
            let lane = lanes.find(|l| l.param == id)?;
            Some((pattern.id, &lane.points[..]))
        });
        let on: Vec<_> = on.collect();
        (!on.is_empty()).then_some((owner, on))
    })
}

impl App {
    /// Where of its range a curve has `param` of `block` now; none where
    /// nothing is drawn, or while the hand has it.
    fn curve(&self, block: BlockId, param: &ParamDescriptor, now_ms: f64) -> Option<f64> {
        if self.hands.waits((block, param.id)) {
            return None;
        }
        let (owner, on) = curves(self.session.project(), (block, param.id))?;
        let place = self.stands(owner, now_ms)?;
        let points = on.iter().find(|c| c.0 == place.pattern)?.1;
        // What is drawn past the loop's end never plays.
        let points = &points[..points.partition_point(|p| p.at < place.length)];
        if owner == block && matches!(param.curve, Curve::Stepped(_)) {
            // A mix holds a switch or a choice till the next point.
            let held = points.iter().rfind(|p| p.at <= place.at);
            return held.or(points.first()).map(|p| p.value);
        }
        lane_at(points, place.at)
    }

    /// Has what `gesture` begins to turn with `command` start from where the
    /// curve that moves it has it, so that the sound does not jump. Returns
    /// whether that changed `command`.
    pub(super) fn pick_up(&self, gesture: u64, command: &mut Command, now_ms: f64) -> bool {
        let project = self.session.project();
        let mut picked = false;
        for (block, id, value) in sets(command) {
            let Some((param, to)) = param(project, block, id).zip(*value) else {
                continue;
            };
            if self.hands.turns(Some(gesture), (block, param.id)) {
                continue;
            }
            let Some(plays) = self.curve(block, param, now_ms) else {
                continue;
            };
            let own = (project.param(block, id))
                .unwrap_or_else(|| project.parameter_default(block, param));
            let share = |value: f64| f64::from(param.to_normalized(value as f32));
            let share = (plays + share(to) - share(own)).clamp(0.0, 1.0);
            *value = Some(param.from_normalized(share as f32).into());
            picked = true;
        }
        picked
    }

    /// What the hand takes over with `command`, as things stand before it:
    /// what a curve moves now and, for `gesture`, what has one in another
    /// pattern too, as that may come under the finger.
    pub(super) fn takes(
        &self,
        gesture: Option<u64>,
        command: &mut Command,
        now_ms: f64,
    ) -> Vec<Over> {
        let project = self.session.project();
        let mut all = Vec::new();
        for (block, id, _) in sets(command) {
            let Some(param) = param(project, block, id) else {
                continue;
            };
            let control = (block, param.id);
            if self.hands.turns(gesture, control) {
                continue;
            }
            let Some((_, on)) = curves(project, control) else {
                continue;
            };
            let waits = self.curve(block, param, now_ms).is_some();
            if waits || gesture.is_some() {
                all.push(Over {
                    control,
                    before: project.param(block, id),
                    curves: on.iter().map(|&(p, c)| (p, c.to_vec())).collect(),
                    turning: gesture.map(|gesture| (gesture, false)),
                    waits,
                });
            }
        }
        all
    }

    /// Calls `gesture` off: what it set comes back, and the curves with it.
    pub(super) fn call_off(&mut self, gesture: u64) -> Result<bool, SessionError> {
        self.moves.drop(gesture);
        self.hands.drop(gesture);
        self.session.cancel(Actor::User, gesture)
    }

    /// Undoes or redoes a step. A control it sets is the hand's while it
    /// stands elsewhere than before the hand took it.
    pub(super) fn history(
        &mut self,
        step: fn(&mut Session, Actor) -> Result<bool, SessionError>,
    ) -> Result<bool, SessionError> {
        let own = |session: &Session, (block, id)| session.project().param(block, id);
        let was: Vec<_> = (self.hands.0.iter())
            .map(|o| own(&self.session, o.control))
            .collect();
        let done = step(&mut self.session, Actor::User);
        for (over, was) in self.hands.0.iter_mut().zip(was) {
            let now = own(&self.session, over.control);
            if now != was {
                over.waits = now != over.before;
            }
        }
        done
    }

    /// Follows the song: a curve that comes under a finger waits, one that
    /// was edited goes on, and what is let go of and cannot come back is
    /// forgotten. Returns whether what shows changed.
    pub(super) fn yield_to(&mut self, now_ms: f64) -> bool {
        if self.hands.0.is_empty() {
            return false;
        }
        let mut hands = core::mem::take(&mut self.hands);
        let project = self.session.project();
        let redo = self.session.history().can_redo();
        let was = hands.0.iter().filter(|o| o.waits).count();
        hands.0.retain_mut(|over| {
            let same = curves(project, over.control).is_some_and(|(_, on)| {
                let mut both = on.iter().zip(&over.curves);
                on.len() == over.curves.len() && both.all(|(a, b)| a.0 == b.0 && a.1 == b.1)
            });
            if over.turning.is_some() && !over.waits {
                let param = param(project, over.control.0, over.control.1);
                over.waits = param.is_some_and(|p| self.curve(over.control.0, p, now_ms).is_some());
            }
            same && (over.waits || over.turning.is_some() || redo)
        });
        let waits = hands.0.iter().filter(|o| o.waits).count();
        self.hands = hands;
        waits != was
    }

    /// What the curves do to the controls now, for the views.
    pub(super) fn curved(&self, now_ms: f64) -> Curves {
        let project = self.session.project();
        let mut all = Curves::default();
        for over in self.hands.0.iter().filter(|o| o.waits) {
            all.add(over.control.0, over.control.1, Curved::Waits);
        }
        // What a take keeps is the curve to be.
        for ((block, id), value) in self.moves.held() {
            if let Some(param) = param(project, block, id) {
                all.add(block, id, Curved::Moves(param.to_normalized(value).into()));
            }
        }
        let tracks = project.tracks().iter().map(|t| (t.seq, t.target));
        let mut mixes = Vec::new();
        for &mix in project.patterns().iter().flat_map(|p| p.mixes.keys()) {
            if !mixes.contains(&(mix, mix)) {
                mixes.push((mix, mix));
            }
        }
        for (owner, block) in tracks.chain(mixes) {
            let lanes = (self.stands(owner, now_ms))
                .and_then(|place| project.lanes(owner, place.pattern))
                .unwrap_or_default();
            for lane in lanes {
                if let Some(param) = param(project, block, &lane.param)
                    && let Some(at) = self.curve(block, param, now_ms)
                {
                    all.add(block, param.id, Curved::Moves(at));
                }
            }
        }
        all
    }
}
