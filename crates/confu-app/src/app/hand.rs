//! The player's hand on a control that has a curve (A5). The hand has the
//! last word: what it sets is heard at once, from where the curve had the
//! control, and the curve waits, as drawn. It goes on with BACK, with the
//! next PLAY, when the turn is undone and when the curve is edited. None of
//! it is saved, and a render plays the curves.

use super::*;
use crate::curved::{Curved, Curves};
use confu_sdk::ParamDescriptor;
use confu_song::automation::{Drawing, Every, lane_at, traced};
use confu_song::{PatternId, Span};

/// A block's param.
type Place = (BlockId, &'static str);
/// A curve's points in one pattern or section.
type Drawn<'a> = (Span, &'a Drawing);

/// A control that has a curve, and was turned.
#[derive(Debug)]
pub(super) struct Over {
    control: Place,
    /// Its own value before, none for the default.
    before: Option<f64>,
    /// Its curves then.
    curves: Vec<(Span, Drawing)>,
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

/// The curves on a control, by what they are drawn over.
fn curves(project: &Project, (block, id): Place) -> Vec<Drawn<'_>> {
    let patterns = project.patterns().iter().map(|p| p.id.into());
    let sections = project.songs().iter().flat_map(|song| {
        let rows = 0..song.rows.len();
        rows.map(|row| Span::Section { song: song.id, row })
    });
    patterns
        .chain(sections)
        .filter_map(|over| Some((over, project.curve(over, block, id)?)))
        .collect()
}

/// Where of `param`'s range the curve `drawing` has it `at` steps into the
/// `length` it plays for, or starts over after.
fn reaches(param: &ParamDescriptor, drawing: &Drawing, (at, length): (f64, f64)) -> Option<f64> {
    if drawing.off {
        return None;
    }
    // What is drawn past the end never plays.
    let knots = &drawing.points;
    let at = at.rem_euclid(length);
    let knots = &knots[..knots.partition_point(|k| k.at < length)];
    lane_at(&traced(param, knots), at)
}

impl App {
    /// Where a pattern's curve that goes round `every` so often is, and how
    /// long it is, of what is at `at` in a loop of `length` steps.
    pub(super) fn goes(
        &self,
        pattern: PatternId,
        every: Every,
        (at, length): (f64, f64),
    ) -> (f64, f64) {
        let project = self.session.project();
        let song = project.song(self.session.cue().song);
        let round = song.and_then(|song| song.round(pattern, every));
        round.map_or((at, length), |steps| {
            let steps = f64::from(steps).min(length);
            (at.rem_euclid(steps), steps)
        })
    }

    /// Where of its range a curve has `param` of `block` now; none where
    /// nothing is drawn, or while the hand has it.
    fn curve(&self, block: BlockId, param: &ParamDescriptor, now_ms: f64) -> Option<f64> {
        if self.hands.waits((block, param.id)) {
            return None;
        }
        let place = self.stands(block, param.id, now_ms)?;
        let project = self.session.project();
        let on = |over: Span| project.curve(over, block, param.id);
        // The section's plays over the pattern's, which goes on where it lets
        // go.
        let song = self.session.cue().song;
        let section = place.section.and_then(|s| {
            let row = s.row;
            reaches(param, on(Span::Section { song, row })?, (s.at, s.length))
        });
        let pattern = || {
            let (pattern, drawing) = (place.pattern, on(place.pattern.into())?);
            let place = (place.at, place.length);
            let place = self.goes(pattern, drawing.every, place);
            reaches(param, drawing, place)
        };
        section.or_else(pattern)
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
            let on = curves(project, control);
            if on.is_empty() {
                continue;
            }
            let waits = self.curve(block, param, now_ms).is_some();
            if waits || gesture.is_some() {
                all.push(Over {
                    control,
                    before: project.param(block, id),
                    curves: on.iter().map(|&(p, c)| (p, c.clone())).collect(),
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
        Ok(self.session.cancel(Actor::User, gesture)? | self.insert.cancel(gesture)?)
    }

    /// Undoes or redoes a step. A control it sets is the hand's while it
    /// stands elsewhere than before the hand took it.
    pub(super) fn history(
        &mut self,
        step: fn(&mut Session, Actor) -> Result<bool, SessionError>,
    ) -> Result<bool, SessionError> {
        if self.views.panels.pedals {
            return step(self.insert.session(), Actor::User);
        }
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
            let on = curves(project, over.control);
            let mut both = on.iter().zip(&over.curves);
            let same =
                on.len() == over.curves.len() && both.all(|(a, b)| a.0 == b.0 && *a.1 == b.1);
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
        // Where each track is, asked once: a song may have hundreds of curves.
        let places = self.places(now_ms);
        let mut add = |block, id: &str, drawing: &Drawing, place| {
            if let Some(param) = param(project, block, id)
                && !self.hands.waits((block, param.id))
                && let Some(at) = reaches(param, drawing, place)
            {
                all.add(block, param.id, Curved::Moves(at));
            }
        };
        // The section's come first, and are what counts.
        let song = self.session.cue().song;
        if let Some(s) = places.section()
            && let Some(on) = project.curves(Span::Section { song, row: s.row })
        {
            for (&block, on) in on {
                for (id, drawing) in on {
                    add(block, id, drawing, (s.at, s.length));
                }
            }
        }
        for pattern in project.patterns().iter().filter(|p| places.play(p.id)) {
            for (&block, on) in &pattern.curves {
                for (id, drawing) in on {
                    if let Some(place) = places.within(project, block, id, pattern.id) {
                        let place = (place.at, place.length);
                        let place = self.goes(pattern.id, drawing.every, place);
                        add(block, id, drawing, place);
                    }
                }
            }
        }
        all
    }
}
