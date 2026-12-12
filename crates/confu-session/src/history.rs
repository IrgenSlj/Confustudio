//! Undo and redo over command/inverse pairs.

use alloc::collections::VecDeque;
use alloc::vec;
use alloc::vec::Vec;

use confu_song::{BlockId, Command, PatternId, Project, ProjectError, Steps};

/// Most undo steps kept.
pub const LIMIT: usize = 200;
/// Edits to the same target closer together than this (a slider drag)
/// become one undo step.
pub const COALESCE_MS: f64 = 800.0;

#[derive(Clone, Debug)]
struct Entry {
    redo: Command,
    undo: Command,
    /// Host time of the last edit merged into this entry, in ms.
    at: f64,
    /// The live take this entry records, if any: then `undo` and `redo`
    /// are batches of whole patterns, one per pattern the take wrote.
    take: Option<u64>,
}

/// Undo/redo for one song. The song itself is owned by the caller and
/// passed in, so the history never holds a stale copy.
#[derive(Clone, Debug, Default)]
pub struct History {
    past: VecDeque<Entry>,
    future: Vec<Entry>,
    /// Whether the newest past entry may absorb the next edit (false right
    /// after an undo or redo, so an edit after undo starts a new step).
    open: bool,
}

impl History {
    /// An empty history.
    pub fn new() -> Self {
        Self::default()
    }

    /// Admits `command` to `song` (see [`Command::admit`]: a new edit is
    /// a client's) and records it. With `coalesce`, an edit
    /// to the same target as the previous one within [`COALESCE_MS`] joins
    /// its undo step; a drag that ends where it started leaves no step at
    /// all. `now_ms` is the host's clock (this crate cannot read one).
    ///
    /// Returns whether the song changed. On error nothing changes.
    pub fn apply(
        &mut self,
        project: &mut Project,
        command: Command,
        now_ms: f64,
        coalesce: bool,
    ) -> Result<bool, ProjectError> {
        // A step exists exactly when the song changed: a setter assigning the
        // value already there, a batch of those, or a batch that cancels
        // itself records nothing. Patterns are shared, so the snapshot and
        // the comparison cost only the song's small parts.
        let before = project.clone();
        let undo = command.clone().admit(project)?;
        if *project == before {
            return Ok(false);
        }
        self.future.clear();
        let target = command.target();
        match self.past.back_mut() {
            Some(last)
                if coalesce
                    && self.open
                    && last.take.is_none()
                    && target.is_some()
                    && last.redo.target() == target
                    && now_ms - last.at < COALESCE_MS =>
            {
                last.redo = command;
                last.at = now_ms;
                if last.redo == last.undo {
                    self.past.pop_back();
                    self.open = false;
                }
            }
            _ => {
                self.push(Entry {
                    redo: command,
                    undo,
                    at: now_ms,
                    take: None,
                });
            }
        }
        checked(project);
        Ok(true)
    }

    /// Records `command`, a step written by live take `take`: everything one
    /// take writes is one undo step, which puts back each pattern it touched
    /// as it was before. However long the take, the step holds two copies
    /// of each pattern at most, and patterns are shared, so it costs little.
    /// A command that is not a step edit is an ordinary one.
    pub fn record(
        &mut self,
        project: &mut Project,
        command: Command,
        take: u64,
        now_ms: f64,
    ) -> Result<bool, ProjectError> {
        let (Command::SetStep { track, pattern, .. } | Command::EditStep { track, pattern, .. }) =
            command
        else {
            return self.apply(project, command, now_ms, false);
        };
        let before = pattern_of(project, track, pattern);
        command.admit(project)?;
        let (Some(before), Some(after)) = (before, pattern_of(project, track, pattern)) else {
            unreachable!("an admitted step edit names a pattern");
        };
        if before == after {
            return Ok(false);
        }
        self.future.clear();
        let whole = |steps| Command::SetSteps {
            track,
            pattern,
            steps,
        };
        let open = self.open;
        match self.past.back_mut() {
            Some(Entry {
                undo: Command::Batch(undo),
                redo: Command::Batch(redo),
                at,
                take: Some(last),
            }) if open && *last == take => {
                let same = |c: &Command| {
                    matches!(c, Command::SetSteps { track: t, pattern: p, .. }
                        if *t == track && *p == pattern)
                };
                match redo.iter_mut().find(|c| same(c)) {
                    Some(newest) => *newest = whole(after),
                    None => {
                        undo.push(whole(before));
                        redo.push(whole(after));
                    }
                }
                *at = now_ms;
            }
            _ => self.push(Entry {
                redo: Command::Batch(vec![whole(after)]),
                undo: Command::Batch(vec![whole(before)]),
                at: now_ms,
                take: Some(take),
            }),
        }
        checked(project);
        Ok(true)
    }

    fn push(&mut self, entry: Entry) {
        self.past.push_back(entry);
        if self.past.len() > LIMIT {
            self.past.pop_front();
        }
        self.open = true;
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

fn pattern_of(project: &Project, track: BlockId, pattern: PatternId) -> Option<Steps> {
    Some(project.sequence(track, pattern)?.steps.clone())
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

    #[test]
    fn a_drag_is_one_step_and_a_round_trip_drag_is_none() {
        let mut project = Project::factory();
        let mut h = History::new();
        for (n, bpm) in [100.0, 110.0, 120.0].into_iter().enumerate() {
            h.apply(
                &mut project,
                Command::SetTempo {
                    song: SongId(0),
                    tempo: bpm,
                },
                n as f64 * 100.0,
                true,
            )
            .unwrap();
        }
        assert!(h.undo(&mut project).unwrap());
        assert_eq!(project.songs()[0].tempo, 122.0);
        assert!(!h.can_undo());

        h.redo(&mut project).unwrap();
        h.clear();
        let t0 = 10_000.0;
        h.apply(
            &mut project,
            Command::SetTempo {
                song: SongId(0),
                tempo: 90.0,
            },
            t0,
            true,
        )
        .unwrap();
        h.apply(
            &mut project,
            Command::SetTempo {
                song: SongId(0),
                tempo: 120.0,
            },
            t0 + 50.0,
            true,
        )
        .unwrap();
        assert!(!h.can_undo(), "dragged back to the start: nothing to undo");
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
        for (n, velocity) in [0.5, 0.4, 0.3].into_iter().enumerate() {
            h.apply(
                &mut project,
                batch(velocity, &[0, 4]),
                n as f64 * 100.0,
                true,
            )
            .unwrap();
        }
        // Other steps are another gesture.
        h.apply(&mut project, batch(0.3, &[8]), 300.0, true)
            .unwrap();
        assert!(h.undo(&mut project).unwrap());
        assert!(h.undo(&mut project).unwrap());
        assert_eq!(project, before);
        assert!(!h.can_undo());
    }

    #[test]
    fn edits_far_apart_or_after_undo_are_separate_steps() {
        let mut project = Project::factory();
        let mut h = History::new();
        h.apply(
            &mut project,
            Command::SetTempo {
                song: SongId(0),
                tempo: 100.0,
            },
            0.0,
            true,
        )
        .unwrap();
        h.apply(
            &mut project,
            Command::SetTempo {
                song: SongId(0),
                tempo: 101.0,
            },
            COALESCE_MS,
            true,
        )
        .unwrap();
        h.undo(&mut project).unwrap();
        h.apply(
            &mut project,
            Command::SetTempo {
                song: SongId(0),
                tempo: 102.0,
            },
            COALESCE_MS + 1.0,
            true,
        )
        .unwrap();
        h.undo(&mut project).unwrap();
        assert_eq!(project.songs()[0].tempo, 100.0);
        h.undo(&mut project).unwrap();
        assert_eq!(project.songs()[0].tempo, 122.0);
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
                0.0,
                false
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
                0.0,
                false,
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
            assert!(h.record(&mut project, hit(step), 1, 0.0).unwrap());
        }
        h.apply(
            &mut project,
            Command::SetTempo {
                song: SongId(0),
                tempo: 90.0,
            },
            0.0,
            true,
        )
        .unwrap();
        h.record(&mut project, hit(3), 1, 0.0).unwrap();
        h.undo(&mut project).unwrap();
        h.record(&mut project, hit(4), 1, 0.0).unwrap();
        h.record(&mut project, hit(5), 1, 0.0).unwrap();
        h.record(
            &mut project,
            Command::SetTempo {
                song: SongId(0),
                tempo: 100.0,
            },
            1,
            0.0,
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
            h.record(&mut project, hit(pattern, step, velocity), 7, 0.0)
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
        assert!(h.apply(&mut project, set(500.0), 0.0, false).is_err());
        assert_eq!(project, before);
        assert!(!h.can_undo());

        set(500.0).apply(&mut project).unwrap();
        assert!(h.apply(&mut project, set(60.0), 0.0, false).unwrap());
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
