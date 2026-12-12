//! The live document: the song, its undo history and the revisioned log that
//! every view, protocol watch and journal reads.

use alloc::boxed::Box;
use alloc::collections::VecDeque;
use alloc::string::String;
use alloc::vec::Vec;

use confu_song::{Command, Project, ProjectError};

use crate::{Clip, Effect, History, Input, Select, Selection, Transport};

/// Changes the log keeps. A watcher further behind re-reads the song.
pub const LOG_LIMIT: usize = 1024;

/// Who made a change.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum Actor {
    /// The person at this device, through its own interface.
    User,
    /// A protocol connection (an agent, a script, another screen), by the
    /// number its transport gave it.
    Client(u32),
}

/// One change to the song.
#[derive(Clone, Debug, PartialEq)]
pub struct Change {
    /// The revision this change produced.
    pub rev: u64,
    /// Who made it.
    pub actor: Actor,
    /// The command as applied: on the song at `rev - 1` it gives the song
    /// at `rev`. An undo logs the inverse it applied, a load the new song.
    pub command: Command,
}

/// Why the session refused a command. A refused command changes nothing.
#[derive(Clone, Debug, PartialEq)]
pub enum SessionError {
    /// The command was written against revision `base`, but the song has
    /// moved on to `rev`: re-read and decide again.
    Stale {
        /// The revision the sender last saw.
        base: u64,
        /// The current revision.
        rev: u64,
    },
    /// The command itself is invalid for this song.
    Project(ProjectError),
}

impl From<ProjectError> for SessionError {
    fn from(e: ProjectError) -> Self {
        Self::Project(e)
    }
}

impl core::fmt::Display for SessionError {
    fn fmt(&self, f: &mut core::fmt::Formatter<'_>) -> core::fmt::Result {
        match self {
            Self::Stale { base, rev } => {
                write!(f, "stale: written against revision {base}, now {rev}")
            }
            Self::Project(e) => e.fmt(f),
        }
    }
}

/// The song being edited, its history, its log, its transport and its
/// selection. Every change goes through here, so the revision counts every
/// change exactly once and the selection is fitted after each.
#[derive(Clone, Debug)]
pub struct Session {
    project: Project,
    history: History,
    rev: u64,
    /// The newest changes, oldest first; revisions are consecutive and the
    /// last one is `rev`.
    log: VecDeque<Change>,
    transport: Transport,
    /// The take being recorded, numbered from 1.
    take: Option<u64>,
    takes: u64,
    selection: Selection,
    /// The last copy. It outlives a load, since pasting checks it against
    /// whatever song it lands in.
    clipboard: Option<Clip>,
}

impl Session {
    /// A session on `song`, at revision 0.
    pub fn new(project: Project) -> Self {
        Self {
            selection: Selection::new(&project),
            clipboard: None,
            project,
            history: History::new(),
            rev: 0,
            log: VecDeque::new(),
            transport: Transport::new(),
            take: None,
            takes: 0,
        }
    }

    /// The transport and record state.
    pub fn transport(&self) -> &Transport {
        &self.transport
    }

    /// Sets the tape stop Stop uses (see [`Transport::set_tape`]).
    pub fn set_tape(&mut self, tape: Option<crate::Tape>) {
        self.transport.set_tape(tape);
    }

    /// Feeds a press or a clock report to the transport and returns what
    /// the engine must do. A take opens when recording starts and closes
    /// when it stops.
    pub fn transport_step(&mut self, input: Input) -> Vec<Effect> {
        let effects = self.transport.step(input);
        match (self.take, self.transport.recording()) {
            (None, true) => {
                self.takes += 1;
                self.take = Some(self.takes);
            }
            (Some(_), false) => self.take = None,
            _ => {}
        }
        effects
    }

    /// Writes a played note: while recording, into the open take, which is
    /// one undo step however many notes it holds; otherwise as an ordinary
    /// edit (step recording while stopped).
    pub fn record(
        &mut self,
        actor: Actor,
        command: Command,
        now_ms: f64,
    ) -> Result<bool, SessionError> {
        let Some(take) = self.take else {
            return self.apply(actor, None, command, now_ms, false);
        };
        let logged = command.clone();
        let changed = self
            .history
            .record(&mut self.project, command, take, now_ms)?;
        if changed {
            self.append(actor, logged);
        }
        Ok(changed)
    }

    /// What the person is working on.
    pub fn selection(&self) -> &Selection {
        &self.selection
    }

    /// Changes the selection (see [`Selection::apply`]).
    pub fn select(&mut self, change: Select) -> bool {
        self.selection.apply(&self.project, change)
    }

    /// Copies what the selection holds ([`Clip::copy`]) and returns it as
    /// JSON for the system clipboard.
    pub fn copy(&mut self) -> Option<String> {
        let clip = Clip::copy(&self.project, &self.selection)?;
        let json = clip.to_json();
        self.clipboard = Some(clip);
        Some(json)
    }

    /// Pastes `text`, a clip from the system clipboard, or else the last
    /// copy, where the selection points ([`Clip::paste`]). Returns whether
    /// the song changed.
    pub fn paste(
        &mut self,
        actor: Actor,
        text: Option<&str>,
        now_ms: f64,
    ) -> Result<bool, SessionError> {
        let command = match text {
            Some(text) => Clip::from_json(text)?.paste(&self.project, &self.selection),
            None => (self.clipboard.as_ref()).and_then(|c| c.paste(&self.project, &self.selection)),
        };
        match command {
            Some(command) => self.apply(actor, None, command, now_ms, false),
            None => Ok(false),
        }
    }

    /// Empties the picked steps, else the edited pattern of every track
    /// ([`crate::clear`]).
    pub fn clear(&mut self, actor: Actor, now_ms: f64) -> Result<bool, SessionError> {
        match crate::clear(&self.project, &self.selection) {
            Some(command) => self.apply(actor, None, command, now_ms, false),
            None => Ok(false),
        }
    }

    /// The song as of [`Self::rev`].
    pub fn project(&self) -> &Project {
        &self.project
    }

    /// The revision: how many changes the session has made.
    pub fn rev(&self) -> u64 {
        self.rev
    }

    /// The undo history.
    pub fn history(&self) -> &History {
        &self.history
    }

    /// Applies `command` for `actor` and records it for undo (see
    /// [`History::apply`] for `now_ms` and `coalesce`). With `base`, the
    /// command is refused unless the song is still at that revision: a
    /// client never edits a song it has not seen.
    ///
    /// Returns whether the song changed; an edit that changes nothing makes
    /// no revision.
    pub fn apply(
        &mut self,
        actor: Actor,
        base: Option<u64>,
        command: Command,
        now_ms: f64,
        coalesce: bool,
    ) -> Result<bool, SessionError> {
        if let Some(base) = base
            && base != self.rev
        {
            return Err(SessionError::Stale {
                base,
                rev: self.rev,
            });
        }
        let logged = command.clone();
        let changed = self
            .history
            .apply(&mut self.project, command, now_ms, coalesce)?;
        if changed {
            self.append(actor, logged);
        }
        Ok(changed)
    }

    /// Undoes the newest step. Returns whether there was one.
    pub fn undo(&mut self, actor: Actor) -> Result<bool, SessionError> {
        let Some(applied) = self.history.next_undo().cloned() else {
            return Ok(false);
        };
        self.history.undo(&mut self.project)?;
        self.append(actor, applied);
        Ok(true)
    }

    /// Redoes the newest undone step. Returns whether there was one.
    pub fn redo(&mut self, actor: Actor) -> Result<bool, SessionError> {
        let Some(applied) = self.history.next_redo().cloned() else {
            return Ok(false);
        };
        self.history.redo(&mut self.project)?;
        self.append(actor, applied);
        Ok(true)
    }

    /// Replaces the song (opening another one). Its history starts empty;
    /// the log carries on, so watchers see the new song as one change.
    pub fn load(&mut self, actor: Actor, project: Project) {
        self.history.clear();
        self.take = None;
        self.project = project.clone();
        self.selection = Selection::new(&self.project);
        self.append(actor, Command::RestoreProject(Box::new(project)));
    }

    /// The changes after revision `rev`, oldest first: replayed on the song
    /// at `rev`, they give the current song. `None` when `rev` is older than
    /// the log keeps or newer than the song: re-read the song instead.
    pub fn changes_since(&self, rev: u64) -> Option<impl Iterator<Item = &Change>> {
        let oldest = self.rev - self.log.len() as u64;
        if rev < oldest || rev > self.rev {
            return None;
        }
        Some(self.log.iter().skip((rev - oldest) as usize))
    }

    fn append(&mut self, actor: Actor, command: Command) {
        self.selection.fit(&self.project);
        self.rev += 1;
        if self.log.len() == LOG_LIMIT {
            self.log.pop_front();
        }
        self.log.push_back(Change {
            rev: self.rev,
            actor,
            command,
        });
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use confu_song::{PatternId, SongId};

    fn tempo(session: &mut Session, bpm: f64) -> bool {
        session
            .apply(
                Actor::User,
                None,
                Command::SetTempo {
                    song: SongId(0),
                    tempo: bpm,
                },
                0.0,
                false,
            )
            .unwrap()
    }

    #[test]
    fn the_log_keeps_its_newest_changes_and_says_when_a_watcher_is_too_far_behind() {
        let mut session = Session::new(Project::factory());
        assert_eq!(session.changes_since(0).unwrap().count(), 0);
        let same = session.project().songs()[0].tempo;
        assert!(!tempo(&mut session, same), "no change, no revision");
        assert_eq!(session.rev(), 0);

        let total = LOG_LIMIT as u64 + 10;
        for n in 0..total {
            assert!(tempo(&mut session, 60.0 + (n % 2) as f64));
        }
        assert_eq!(session.rev(), total);
        assert!(session.changes_since(9).is_none(), "older than the log");
        let kept: alloc::vec::Vec<_> = session.changes_since(10).unwrap().map(|c| c.rev).collect();
        assert_eq!(kept, (11..=total).collect::<alloc::vec::Vec<_>>());
        assert_eq!(session.changes_since(total).unwrap().count(), 0);
        assert!(
            session.changes_since(total + 1).is_none(),
            "newer than the song"
        );
    }

    #[test]
    fn a_stale_write_is_refused_and_a_current_one_applies() {
        let mut session = Session::new(Project::factory());
        tempo(&mut session, 90.0);
        let stale = session.apply(
            Actor::Client(7),
            Some(0),
            Command::SetTempo {
                song: SongId(0),
                tempo: 100.0,
            },
            0.0,
            false,
        );
        assert_eq!(stale, Err(SessionError::Stale { base: 0, rev: 1 }));
        assert_eq!(session.project().songs()[0].tempo, 90.0);
        assert!(
            session
                .apply(
                    Actor::Client(7),
                    Some(1),
                    Command::SetTempo {
                        song: SongId(0),
                        tempo: 100.0
                    },
                    0.0,
                    false
                )
                .unwrap()
        );
        let last = session.changes_since(1).unwrap().next().unwrap();
        assert_eq!(last.actor, Actor::Client(7));
        assert_eq!(
            last.command,
            Command::SetTempo {
                song: SongId(0),
                tempo: 100.0
            }
        );
    }

    #[test]
    fn undo_logs_the_inverse_it_applied() {
        let mut session = Session::new(Project::factory());
        let before = session.project().songs()[0].tempo;
        tempo(&mut session, 90.0);
        assert!(session.undo(Actor::User).unwrap());
        let undo = session.changes_since(1).unwrap().next().unwrap();
        assert_eq!(
            undo.command,
            Command::SetTempo {
                song: SongId(0),
                tempo: before
            }
        );
        assert!(session.redo(Actor::User).unwrap());
        let redo = session.changes_since(2).unwrap().next().unwrap();
        assert_eq!(
            redo.command,
            Command::SetTempo {
                song: SongId(0),
                tempo: 90.0
            }
        );
        assert!(!session.redo(Actor::User).unwrap());
        assert_eq!(session.rev(), 3);
    }

    /// C8: a live take is one undo step, however many notes and patterns
    /// it writes. It opens when recording starts (after the count-in) and
    /// closes when it stops; notes outside it are steps of their own.
    #[test]
    fn pattern_c8_a_take_is_one_undo_step() {
        use crate::{Clock, Input};
        use confu_song::StepEdit;
        let mut project = Project::factory();
        for id in 1..3 {
            let add = Command::AddPattern {
                pattern: PatternId(id),
                name: "New".into(),
                copy: None,
                at: id as usize,
            };
            add.apply(&mut project).unwrap();
        }
        let mut session = Session::new(project);
        let original = session.project().clone();
        let track = original.tracks()[0].seq;
        let hit = |pattern, step| Command::EditStep {
            track,
            pattern: PatternId(pattern),
            step,
            edit: StepEdit::Velocity(0.5),
        };
        let play = |session: &mut Session, frame| {
            session.transport_step(Input::Clock(Clock {
                frame,
                rate: 48_000.0,
                tempo: 120.0,
                playing: true,
            }))
        };

        session.transport_step(Input::Arm(true));
        session.transport_step(Input::PlayPause);
        assert!(!session.transport().recording());
        assert!(session.record(Actor::User, hit(0, 1), 0.0).unwrap());
        let counted = session.project().clone();
        play(&mut session, 1);
        assert!(session.transport().recording());
        for (n, (pattern, step)) in [(0, 2), (0, 3), (1, 0), (0, 5)].into_iter().enumerate() {
            assert!(
                session
                    .record(Actor::User, hit(pattern, step), n as f64)
                    .unwrap()
            );
        }
        assert!(!session.record(Actor::User, hit(0, 2), 9.0).unwrap());
        let taken = session.project().clone();
        session.transport_step(Input::Stop);
        assert!(!session.transport().recording() && session.transport().armed());
        assert!(session.record(Actor::User, hit(0, 7), 10.0).unwrap());
        assert_eq!(session.rev(), 6, "the log keeps every note");

        session.undo(Actor::User).unwrap();
        assert_eq!(session.project(), &taken);
        session.undo(Actor::User).unwrap();
        assert_eq!(session.project(), &counted, "the whole take at once");
        session.undo(Actor::User).unwrap();
        assert_eq!(session.project(), &original);
        assert!(!session.history().can_undo());
        session.redo(Actor::User).unwrap();
        session.redo(Actor::User).unwrap();
        assert_eq!(session.project(), &taken);

        session.transport_step(Input::PlayPause);
        play(&mut session, 2);
        session.record(Actor::User, hit(2, 0), 20.0).unwrap();
        session.undo(Actor::User).unwrap();
        assert_eq!(session.project(), &taken, "a new take is a step of its own");
    }
}
