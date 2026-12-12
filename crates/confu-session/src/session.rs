//! The live document: the song, its undo history and the revisioned log that
//! every view, protocol watch and journal reads.

use alloc::boxed::Box;
use alloc::collections::VecDeque;

use confu_song::{Command, Song, SongError};

use crate::History;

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
    Song(SongError),
}

impl From<SongError> for SessionError {
    fn from(e: SongError) -> Self {
        Self::Song(e)
    }
}

impl core::fmt::Display for SessionError {
    fn fmt(&self, f: &mut core::fmt::Formatter<'_>) -> core::fmt::Result {
        match self {
            Self::Stale { base, rev } => {
                write!(f, "stale: written against revision {base}, now {rev}")
            }
            Self::Song(e) => e.fmt(f),
        }
    }
}

/// The song being edited, its history and its log. Every change goes
/// through here, so the revision counts every change exactly once.
#[derive(Clone, Debug)]
pub struct Session {
    song: Song,
    history: History,
    rev: u64,
    /// The newest changes, oldest first; revisions are consecutive and the
    /// last one is `rev`.
    log: VecDeque<Change>,
}

impl Session {
    /// A session on `song`, at revision 0.
    pub fn new(song: Song) -> Self {
        Self {
            song,
            history: History::new(),
            rev: 0,
            log: VecDeque::new(),
        }
    }

    /// The song as of [`Self::rev`].
    pub fn song(&self) -> &Song {
        &self.song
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
            .apply(&mut self.song, command, now_ms, coalesce)?;
        if changed {
            self.record(actor, logged);
        }
        Ok(changed)
    }

    /// Undoes the newest step. Returns whether there was one.
    pub fn undo(&mut self, actor: Actor) -> Result<bool, SessionError> {
        let Some(applied) = self.history.next_undo().cloned() else {
            return Ok(false);
        };
        self.history.undo(&mut self.song)?;
        self.record(actor, applied);
        Ok(true)
    }

    /// Redoes the newest undone step. Returns whether there was one.
    pub fn redo(&mut self, actor: Actor) -> Result<bool, SessionError> {
        let Some(applied) = self.history.next_redo().cloned() else {
            return Ok(false);
        };
        self.history.redo(&mut self.song)?;
        self.record(actor, applied);
        Ok(true)
    }

    /// Replaces the song (opening another one). Its history starts empty;
    /// the log carries on, so watchers see the new song as one change.
    pub fn load(&mut self, actor: Actor, song: Song) {
        self.history.clear();
        self.song = song.clone();
        self.record(actor, Command::RestoreSong(Box::new(song)));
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

    fn record(&mut self, actor: Actor, command: Command) {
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

    fn tempo(session: &mut Session, bpm: f64) -> bool {
        session
            .apply(Actor::User, None, Command::SetTempo(bpm), 0.0, false)
            .unwrap()
    }

    #[test]
    fn the_log_keeps_its_newest_changes_and_says_when_a_watcher_is_too_far_behind() {
        let mut session = Session::new(Song::factory());
        assert_eq!(session.changes_since(0).unwrap().count(), 0);
        let same = session.song().tempo();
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
        let mut session = Session::new(Song::factory());
        tempo(&mut session, 90.0);
        let stale = session.apply(
            Actor::Client(7),
            Some(0),
            Command::SetTempo(100.0),
            0.0,
            false,
        );
        assert_eq!(stale, Err(SessionError::Stale { base: 0, rev: 1 }));
        assert_eq!(session.song().tempo(), 90.0);
        assert!(
            session
                .apply(
                    Actor::Client(7),
                    Some(1),
                    Command::SetTempo(100.0),
                    0.0,
                    false
                )
                .unwrap()
        );
        let last = session.changes_since(1).unwrap().next().unwrap();
        assert_eq!(last.actor, Actor::Client(7));
        assert_eq!(last.command, Command::SetTempo(100.0));
    }

    #[test]
    fn undo_logs_the_inverse_it_applied() {
        let mut session = Session::new(Song::factory());
        let before = session.song().tempo();
        tempo(&mut session, 90.0);
        assert!(session.undo(Actor::User).unwrap());
        let undo = session.changes_since(1).unwrap().next().unwrap();
        assert_eq!(undo.command, Command::SetTempo(before));
        assert!(session.redo(Actor::User).unwrap());
        let redo = session.changes_since(2).unwrap().next().unwrap();
        assert_eq!(redo.command, Command::SetTempo(90.0));
        assert!(!session.redo(Actor::User).unwrap());
        assert_eq!(session.rev(), 3);
    }
}
