//! Undo and redo over command/inverse pairs.

use alloc::collections::VecDeque;
use alloc::vec;
use alloc::vec::Vec;

use confu_song::{BlockId, Command, PatternId, Project, ProjectError};

/// Most undo steps kept.
pub const LIMIT: usize = 200;

#[derive(Clone, Debug)]
struct Entry {
    /// Names the step while a gesture extends it.
    serial: u64,
    redo: Command,
    undo: Command,
    /// The live take this entry records, if any: then `undo` and `redo`
    /// are batches of whole patterns' steps and curves, one of each that the
    /// take wrote.
    take: Option<u64>,
}

impl Entry {
    /// Takes in what its take did next: `before` and `after` are all the
    /// steps of one pattern, or a curve in it.
    fn absorb(&mut self, before: Command, after: Command) {
        let (Command::Batch(undo), Command::Batch(redo)) = (&mut self.undo, &mut self.redo) else {
            return;
        };
        let place = after.target();
        match redo.iter_mut().find(|c| c.target() == place) {
            Some(newest) => *newest = after,
            None => {
                undo.push(before);
                redo.push(after);
            }
        }
    }
}

/// What a change did to the history, as the journal tells it (C10).
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub(crate) enum Mark {
    /// A new step, of the live take named here if any.
    Step(Option<u64>),
    /// A gesture's next value, in the step it opened, or that take's next
    /// note in its step.
    More(Option<u64>),
    /// The step was undone.
    Undo,
    /// The step was redone.
    Redo,
    /// The step was taken back as if never made. The two around it are one
    /// again when `joined`.
    Drop { joined: bool },
}

/// Undo/redo for one song. The song itself is owned by the caller and
/// passed in, so the history never holds a stale copy.
#[derive(Clone, Debug, Default)]
pub struct History {
    past: VecDeque<Entry>,
    future: Vec<Entry>,
    /// Whether the newest past entry may absorb the next note of its take
    /// (false right after an undo or redo, so a note after undo starts a
    /// new step).
    open: bool,
    /// The serial of the next step.
    next: u64,
}

impl History {
    /// An empty history.
    pub fn new() -> Self {
        Self::default()
    }

    /// Admits `command` to `project` (see [`Command::admit`]: a new edit
    /// is a client's) and records it as one step.
    ///
    /// Returns whether the song changed. On error nothing changes.
    pub fn apply(&mut self, project: &mut Project, command: Command) -> Result<bool, ProjectError> {
        Ok(self.step(project, command)?.is_some())
    }

    /// As [`Self::apply`], and returns the new step's serial for a gesture
    /// to [`extend`](Self::extend). A step exists exactly when the song
    /// changed: a setter assigning the value already there, a batch of
    /// those, or a batch that cancels itself records nothing.
    pub(crate) fn step(
        &mut self,
        project: &mut Project,
        command: Command,
    ) -> Result<Option<u64>, ProjectError> {
        // Patterns are shared, so the snapshot and the comparison cost only
        // the song's small parts.
        let before = project.clone();
        let undo = match &command {
            // The device's own, for a song started afresh: the registry
            // knows no client command for it.
            Command::RestoreProject(_) => command.clone().apply(project)?,
            _ => command.clone().admit(project)?,
        };
        if *project == before {
            return Ok(None);
        }
        self.future.clear();
        let serial = self.push(Entry {
            serial: 0,
            redo: command,
            undo,
            take: None,
        });
        checked(project);
        Ok(Some(serial))
    }

    /// Admits `command`, a gesture's next value, into step `serial`, which
    /// the gesture's first value opened: the step's undo already restores
    /// what this one assigns, since a gesture keeps to one target. Returns
    /// whether the song changed, or `None`, changing nothing, when the
    /// step is no longer kept.
    pub(crate) fn extend(
        &mut self,
        project: &mut Project,
        serial: u64,
        command: Command,
    ) -> Result<Option<bool>, ProjectError> {
        let Some(at) = self.find(serial) else {
            return Ok(None);
        };
        let before = project.clone();
        command.clone().admit(project)?;
        if *project == before {
            return Ok(Some(false));
        }
        self.future.clear();
        self.past[at].redo = command;
        checked(project);
        Ok(Some(true))
    }

    /// Ends the gesture writing step `serial`: a gesture that ends where it
    /// started leaves no step. Returns whether it removed one.
    pub(crate) fn close(&mut self, project: &Project, serial: u64) -> bool {
        let Some(at) = self.find(serial) else {
            return false;
        };
        let mut probe = project.clone();
        let idle = self.past[at].undo.clone().apply(&mut probe).is_ok() && probe == *project;
        if idle {
            self.past.remove(at);
        }
        idle
    }

    /// Removes step `serial`, which a gesture closed where it began.
    pub(crate) fn forget(&mut self, serial: u64) {
        if let Some(at) = self.find(serial) {
            self.past.remove(at);
        }
    }

    /// Does again what a journal says was done: `command`, as it was
    /// applied, to step `serial`. Every inverse is computed afresh. A step
    /// made before the journal began is unknown here: its command still
    /// brings the song along, and once it is undone, what stood on it can no
    /// longer be redone.
    pub(crate) fn replay(
        &mut self,
        project: &mut Project,
        serial: u64,
        mark: Mark,
        command: Command,
    ) -> Result<(), ProjectError> {
        let known = |entry: Option<&Entry>| entry.is_some_and(|e| e.serial == serial);
        match mark {
            Mark::Step(take) => {
                let changed = match take {
                    Some(take) => self.record(project, command, take)?,
                    None => self.apply(project, command)?,
                };
                if changed && let Some(entry) = self.past.back_mut() {
                    entry.serial = serial;
                    self.next = self.next.max(serial + 1);
                }
                return Ok(());
            }
            Mark::More(Some(take)) if known(self.past.back()) => {
                self.open = true;
                self.record(project, command, take)?;
                return Ok(());
            }
            Mark::More(None) if self.find(serial).is_some() => {
                self.extend(project, serial, command)?;
                return Ok(());
            }
            Mark::More(_) => {
                command.admit(project)?;
            }
            Mark::Undo => {
                let redo = command.apply(project)?;
                if known(self.past.back()) {
                    self.future
                        .extend(self.past.pop_back().map(|e| Entry { redo, ..e }));
                } else {
                    self.future.clear();
                }
                self.open = false;
            }
            Mark::Redo => {
                let undo = command.apply(project)?;
                if known(self.future.last()) {
                    self.past
                        .extend(self.future.pop().map(|e| Entry { undo, ..e }));
                }
                self.open = false;
            }
            Mark::Drop { joined } => {
                command.apply(project)?;
                let at = self.find(serial);
                if let Some(at) = at {
                    self.past.remove(at);
                    self.join(at);
                }
                // The older half of the two is unknown, and so is the whole.
                if joined && at.unwrap_or(0) == 0 {
                    self.past.pop_front();
                }
            }
        }
        checked(project);
        Ok(())
    }

    /// The serial of the newest step.
    pub(crate) fn newest(&self) -> Option<u64> {
        self.past.back().map(|e| e.serial)
    }

    /// Takes back step `serial` as if it never happened, and returns the
    /// command that did so and whether the steps around it became one, or
    /// `None` when the step is no longer kept.
    pub(crate) fn discard(
        &mut self,
        project: &mut Project,
        serial: u64,
    ) -> Result<Option<(Command, bool)>, ProjectError> {
        let Some(at) = self.find(serial) else {
            return Ok(None);
        };
        let undo = self.past[at].undo.clone();
        undo.clone().apply(project)?;
        self.past.remove(at);
        let joined = self.join(at);
        checked(project);
        Ok(Some((undo, joined)))
    }

    /// Joins the step at `at` to the one before when one take wrote both and
    /// only a step since discarded stood between them. Returns whether it did.
    fn join(&mut self, at: usize) -> bool {
        let take = |at: usize| self.past.get(at).and_then(|e| e.take);
        if at == 0 || take(at).is_none() || take(at) != take(at - 1) {
            return false;
        }
        let Some(newer) = self.past.remove(at) else {
            return false;
        };
        if let (Command::Batch(undo), Command::Batch(redo)) = (newer.undo, newer.redo) {
            for (before, after) in undo.into_iter().zip(redo) {
                self.past[at - 1].absorb(before, after);
            }
        }
        true
    }

    fn find(&self, serial: u64) -> Option<usize> {
        self.past.iter().rposition(|e| e.serial == serial)
    }

    /// Records `command`, a step written by live take `take`: everything one
    /// take writes is one undo step, which puts back each pattern it touched
    /// as it was before. However long the take, the step holds two copies
    /// of each pattern at most, and patterns are shared, so it costs little.
    /// A command that edits neither steps nor a curve is an ordinary one.
    pub fn record(
        &mut self,
        project: &mut Project,
        command: Command,
        take: u64,
    ) -> Result<bool, ProjectError> {
        let whole = |project: &Project| match &command {
            Command::SetStep { track, pattern, .. } | Command::EditStep { track, pattern, .. } => {
                steps_of(project, *track, *pattern)
            }
            Command::SetCurve {
                block,
                param,
                pattern,
                ..
            } => curve_of(project, *block, param, *pattern),
            _ => None,
        };
        let Some(before) = whole(project) else {
            return self.apply(project, command);
        };
        command.clone().admit(project)?;
        let Some(after) = whole(project) else {
            unreachable!("an admitted edit names a pattern");
        };
        if before == after {
            return Ok(false);
        }
        self.future.clear();
        let open = self.open;
        match self.past.back_mut() {
            Some(entry) if open && entry.take == Some(take) => entry.absorb(before, after),
            _ => {
                self.push(Entry {
                    serial: 0,
                    redo: Command::Batch(vec![after]),
                    undo: Command::Batch(vec![before]),
                    take: Some(take),
                });
            }
        }
        checked(project);
        Ok(true)
    }

    /// Keeps `entry` as the newest step and returns its serial.
    fn push(&mut self, mut entry: Entry) -> u64 {
        entry.serial = self.next;
        self.next += 1;
        self.past.push_back(entry);
        if self.past.len() > LIMIT {
            self.past.pop_front();
        }
        self.open = true;
        self.next - 1
    }

    /// Whether there is something to undo.
    pub fn can_undo(&self) -> bool {
        !self.past.is_empty()
    }

    /// Whether there is something to redo.
    pub fn can_redo(&self) -> bool {
        !self.future.is_empty()
    }

    /// The command the next undo applies.
    pub fn next_undo(&self) -> Option<&Command> {
        self.past.back().map(|e| &e.undo)
    }

    /// The command the next redo applies.
    pub fn next_redo(&self) -> Option<&Command> {
        self.future.last().map(|e| &e.redo)
    }

    /// Undoes the newest step. Returns whether there was one.
    ///
    /// The redo is the inverse this undo returns, not the command first
    /// applied: redo restores exactly what undo took away.
    pub fn undo(&mut self, project: &mut Project) -> Result<bool, ProjectError> {
        let Some(mut entry) = self.past.pop_back() else {
            return Ok(false);
        };
        match entry.undo.clone().apply(project) {
            Ok(redo) => entry.redo = redo,
            Err(e) => {
                self.past.push_back(entry);
                return Err(e);
            }
        }
        self.future.push(entry);
        self.open = false;
        checked(project);
        Ok(true)
    }

    /// Redoes the newest undone step. Returns whether there was one.
    pub fn redo(&mut self, project: &mut Project) -> Result<bool, ProjectError> {
        let Some(mut entry) = self.future.pop() else {
            return Ok(false);
        };
        match entry.redo.clone().apply(project) {
            Ok(undo) => entry.undo = undo,
            Err(e) => {
                self.future.push(entry);
                return Err(e);
            }
        }
        self.past.push_back(entry);
        self.open = false;
        checked(project);
        Ok(true)
    }

    /// Forgets everything (after loading another song).
    pub fn clear(&mut self) {
        *self = Self::default();
    }
}

/// All the steps of a pattern, as the command that sets them.
fn steps_of(project: &Project, track: BlockId, pattern: PatternId) -> Option<Command> {
    Some(Command::SetSteps {
        track,
        pattern,
        steps: project.sequence(track, pattern)?.steps.clone(),
    })
}

/// A control's curve in a pattern, as the command that draws it.
fn curve_of(project: &Project, block: BlockId, id: &str, pattern: PatternId) -> Option<Command> {
    let points = project.pattern(pattern)?.curve(block, id);
    Some(Command::SetCurve {
        block,
        param: id.into(),
        pattern,
        points: points.map(<[_]>::to_vec),
    })
}

/// Every transition leaves a valid song. Debug builds check it after each
/// one; release builds trust the commands, which validate their own input.
fn checked(project: &Project) {
    if cfg!(debug_assertions)
        && let Err(e) = project.validate()
    {
        panic!("an edit left the song invalid: {e}");
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use confu_song::SongId;

    fn tempo(bpm: f64) -> Command {
        Command::SetTempo {
            song: SongId(0),
            tempo: bpm,
        }
    }

    fn swing(amount: f64) -> Command {
        Command::SetSwing {
            song: SongId(0),
            swing: amount,
        }
    }

    /// A gesture's values extend its one step; one that ends where it
    /// started leaves none, and a discarded one puts its start back.
    #[test]
    fn a_gesture_step_extends_closes_and_discards() {
        let mut project = Project::factory();
        let start = project.clone();
        let mut h = History::new();
        let s = h.step(&mut project, tempo(100.0)).unwrap().unwrap();
        for bpm in [110.0, 120.0] {
            assert_eq!(h.extend(&mut project, s, tempo(bpm)).unwrap(), Some(true));
        }
        assert_eq!(
            h.extend(&mut project, s, tempo(120.0)).unwrap(),
            Some(false)
        );
        h.close(&project, s);
        assert!(h.undo(&mut project).unwrap());
        assert_eq!(project, start);
        assert!(!h.can_undo());

        let s = h.step(&mut project, tempo(90.0)).unwrap().unwrap();
        assert!(!h.can_redo(), "a new step drops the undone ones");
        h.extend(&mut project, s, tempo(122.0)).unwrap();
        h.close(&project, s);
        assert!(!h.can_undo(), "back where it started: no step");
        assert_eq!(h.extend(&mut project, s, tempo(80.0)).unwrap(), None);

        let s = h.step(&mut project, tempo(90.0)).unwrap().unwrap();
        h.extend(&mut project, s, tempo(95.0)).unwrap();
        assert_eq!(
            h.discard(&mut project, s).unwrap(),
            Some((tempo(122.0), false))
        );
        assert_eq!(project, start);
        assert!(!h.can_undo());
    }

    /// Two gestures on separate targets at once (a finger on each) are a
    /// step each, however their values interleave.
    #[test]
    fn interleaved_gestures_keep_a_step_each() {
        let mut project = Project::factory();
        let start = project.clone();
        let mut h = History::new();
        let t = h.step(&mut project, tempo(100.0)).unwrap().unwrap();
        let w = h.step(&mut project, swing(0.05)).unwrap().unwrap();
        for n in 1..5 {
            h.extend(&mut project, t, tempo(100.0 + f64::from(n)))
                .unwrap();
            h.extend(&mut project, w, swing(0.05 + f64::from(n) / 10.0))
                .unwrap();
        }
        let end = project.clone();
        assert!(h.undo(&mut project).unwrap());
        assert_eq!(project.songs()[0].tempo, 104.0, "the swing step alone");
        assert!(h.undo(&mut project).unwrap());
        assert_eq!(project, start);
        assert!(!h.can_undo());
        h.redo(&mut project).unwrap();
        h.redo(&mut project).unwrap();
        assert_eq!(project, end);

        // Discarding the older step leaves the newer one exact.
        let t = h.step(&mut project, tempo(60.0)).unwrap().unwrap();
        let w = h.step(&mut project, swing(0.0)).unwrap().unwrap();
        h.discard(&mut project, t).unwrap();
        h.close(&project, w);
        h.undo(&mut project).unwrap();
        assert_eq!(project, end);
    }

    #[test]
    fn a_lock_dragged_across_picked_steps_is_one_undo_step() {
        use confu_song::StepEdit;
        let mut project = Project::factory();
        let kick = project.tracks()[0].seq;
        let before = project.clone();
        let mut h = History::new();
        let batch = |velocity: f64, steps: &[usize]| {
            Command::Batch(
                steps
                    .iter()
                    .map(|&step| Command::EditStep {
                        track: kick,
                        pattern: PatternId(0),
                        step,
                        edit: StepEdit::Velocity(velocity),
                    })
                    .collect(),
            )
        };
        let s = h.step(&mut project, batch(0.5, &[0, 4])).unwrap().unwrap();
        for velocity in [0.4, 0.3] {
            h.extend(&mut project, s, batch(velocity, &[0, 4])).unwrap();
        }
        h.close(&project, s);
        h.apply(&mut project, batch(0.3, &[8])).unwrap();
        assert!(h.undo(&mut project).unwrap());
        assert!(h.undo(&mut project).unwrap());
        assert_eq!(project, before);
        assert!(!h.can_undo());
    }

    /// A step the limit dropped can no longer be extended: the gesture's
    /// next value starts a step of its own.
    #[test]
    fn a_step_past_the_limit_is_gone() {
        let mut project = Project::factory();
        let mut h = History::new();
        let s = h.step(&mut project, swing(0.5)).unwrap().unwrap();
        for n in 0..LIMIT {
            h.apply(&mut project, tempo(60.0 + (n % 2) as f64)).unwrap();
        }
        assert_eq!(h.extend(&mut project, s, swing(0.1)).unwrap(), None);
        assert_eq!(project.songs()[0].swing, 0.5, "nothing changed");
    }

    #[test]
    fn no_op_edits_are_not_recorded_and_the_limit_holds() {
        let mut project = Project::factory();
        let mut h = History::new();
        assert!(
            !h.apply(
                &mut project,
                Command::SetTempo {
                    song: SongId(0),
                    tempo: 122.0
                },
            )
            .unwrap()
        );
        assert!(!h.can_undo());
        for n in 0..LIMIT + 10 {
            let bpm = 60.0 + (n % 2) as f64;
            h.apply(
                &mut project,
                Command::SetTempo {
                    song: SongId(0),
                    tempo: bpm,
                },
            )
            .unwrap();
        }
        let mut undone = 0;
        while h.undo(&mut project).unwrap() {
            undone += 1;
        }
        assert_eq!(undone, LIMIT);
    }

    /// A take's notes join one step only while nothing else happens in
    /// between: an edit or an undo during the take starts a new step.
    #[test]
    fn a_take_splits_around_other_edits_and_undo() {
        use confu_song::StepEdit;
        let mut project = Project::factory();
        let mut h = History::new();
        let track = project.tracks()[0].seq;
        let hit = |step| Command::EditStep {
            track,
            pattern: PatternId(0),
            step,
            edit: StepEdit::Velocity(0.5),
        };
        let original = project.clone();
        for step in 0..3 {
            assert!(h.record(&mut project, hit(step), 1).unwrap());
        }
        h.apply(
            &mut project,
            Command::SetTempo {
                song: SongId(0),
                tempo: 90.0,
            },
        )
        .unwrap();
        h.record(&mut project, hit(3), 1).unwrap();
        h.undo(&mut project).unwrap();
        h.record(&mut project, hit(4), 1).unwrap();
        h.record(&mut project, hit(5), 1).unwrap();
        h.record(
            &mut project,
            Command::SetTempo {
                song: SongId(0),
                tempo: 100.0,
            },
            1,
        )
        .unwrap();
        let mut steps = 0;
        while h.undo(&mut project).unwrap() {
            steps += 1;
        }
        assert_eq!(steps, 4, "take, tempo, take, tempo");
        assert_eq!(project, original);
    }

    /// A take's step holds both directions exactly: its redo turns the song
    /// before the take into the song after it, and its undo the reverse,
    /// even where the take wrote one step twice.
    #[test]
    fn a_take_step_replays_both_ways() {
        use confu_song::StepEdit;
        let mut project = Project::factory();
        let add = Command::AddPattern {
            pattern: PatternId(1),
            name: "P2".into(),
            copy: None,
            at: 1,
        };
        add.apply(&mut project).unwrap();
        let original = project.clone();
        let mut h = History::new();
        let track = project.tracks()[0].seq;
        let hit = |pattern, step, velocity| Command::EditStep {
            track,
            pattern: PatternId(pattern),
            step,
            edit: StepEdit::Velocity(velocity),
        };
        for (pattern, step, velocity) in [(0, 0, 0.5), (0, 1, 0.5), (1, 0, 0.5), (0, 0, 0.25)] {
            h.record(&mut project, hit(pattern, step, velocity), 7)
                .unwrap();
        }
        assert_eq!(h.past.len(), 1);
        let entry = h.past.back().unwrap();
        let mut replay = original.clone();
        entry.redo.clone().apply(&mut replay).unwrap();
        assert_eq!(replay, project);
        entry.undo.clone().apply(&mut replay).unwrap();
        assert_eq!(replay, original);
    }

    /// D1: history admits new edits through the registry, so a client
    /// cannot bring a value outside its range; undo and redo apply the
    /// inverses unchecked, so a value the song already held comes back.
    #[test]
    fn pattern_d1_history_admits_edits_and_restores_what_it_took() {
        let mut project = Project::factory();
        let mut h = History::new();
        let set = |v: f64| Command::SetParam {
            block: confu_song::Slot::DRUMS,
            id: "kick_tune".into(),
            value: Some(v),
        };
        let before = project.clone();
        assert!(h.apply(&mut project, set(500.0)).is_err());
        assert_eq!(project, before);
        assert!(!h.can_undo());

        set(500.0).apply(&mut project).unwrap();
        assert!(h.apply(&mut project, set(60.0)).unwrap());
        h.undo(&mut project).unwrap();
        assert_eq!(
            project.param(confu_song::Slot::DRUMS, "kick_tune"),
            Some(500.0)
        );
        h.redo(&mut project).unwrap();
        h.undo(&mut project).unwrap();
        assert_eq!(
            project.param(confu_song::Slot::DRUMS, "kick_tune"),
            Some(500.0)
        );
    }
}
