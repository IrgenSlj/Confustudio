//! The live document: the song, its undo history and the revisioned log that
//! every view, protocol watch and journal reads.

use alloc::boxed::Box;
use alloc::collections::VecDeque;
use alloc::string::String;
use alloc::vec::Vec;

use confu_song::{BlockId, Command, Cue, Project, ProjectError, Target};

use crate::cue::Cued;
use crate::{Clip, Effect, History, Input, Mutes, Select, Selection, Transport};

/// Changes the log keeps. A watcher further behind re-reads the song.
pub const LOG_LIMIT: usize = 1024;
/// How long a gesture holds its target after its last value or hold: a
/// lost finger or a closed connection lets go by itself.
pub const LEASE_MS: f64 = 2000.0;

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
    /// Another gesture holds a place this edit writes.
    Held {
        /// Who drives that gesture.
        holder: Actor,
    },
    /// A gesture's value names no single target to hold.
    Untargeted,
    /// A gesture's value names another target than its first one.
    Retargeted,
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
            Self::Held { holder } => write!(f, "a gesture of {holder:?} holds this target"),
            Self::Untargeted => {
                f.write_str("a gesture edits one target, and this command names none")
            }
            Self::Retargeted => f.write_str("a gesture keeps to the target it began on"),
        }
    }
}

/// A gesture under way (D2): a run of values one caller experiences as
/// one action, such as a fader drag.
#[derive(Clone, Debug)]
struct Gesture {
    actor: Actor,
    id: u64,
    /// What it holds: nobody else edits this while the lease runs.
    target: Target,
    /// Host time of its last value or hold, in ms.
    last: f64,
    /// The undo step it writes: none until it changes the song, and none
    /// again after an edit it does not commute with sealed the step.
    step: Option<u64>,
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
    cued: Cued,
    /// The last copy. It outlives a load, since pasting checks it against
    /// whatever song it lands in.
    clipboard: Option<Clip>,
    mutes: Mutes,
    gestures: Vec<Gesture>,
}

impl Session {
    /// A session on `song`, at revision 0.
    pub fn new(project: Project) -> Self {
        Self {
            selection: Selection::new(&project),
            cued: Cued::new(&project),
            clipboard: None,
            mutes: Mutes::default(),
            project,
            history: History::new(),
            rev: 0,
            log: VecDeque::new(),
            transport: Transport::new(),
            take: None,
            takes: 0,
            gestures: Vec::new(),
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

    /// Sets how many bars count in a recording, 0 for none.
    pub fn set_count_in(&mut self, bars: u16) {
        self.transport.set_count_in(bars);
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
            return self.apply(actor, None, command, now_ms);
        };
        let places = self.admit(actor, &command, now_ms)?;
        let logged = command.clone();
        let changed = self.history.record(&mut self.project, command, take)?;
        if changed {
            self.seal(places.as_deref());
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

    /// The song and the pattern the engine plays, apart from the ones the
    /// selection edits (see the `cue` module).
    pub fn cue(&self) -> Cue {
        self.cued.cue()
    }

    /// Cues `cue`'s song and pattern, each if the project has it. A
    /// performance: no undo step, never saved. Returns whether the cue
    /// changed.
    pub fn cue_to(&mut self, cue: Cue) -> bool {
        self.cued.set(&self.project, cue)
    }

    /// The tracks the player silenced.
    pub fn mutes(&self) -> &Mutes {
        &self.mutes
    }

    /// Mutes the sequencers of `tracks`, or lets them play (see
    /// [`Mutes::mute`]). A performance: no undo step, never saved.
    pub fn mute(&mut self, tracks: &[BlockId]) {
        self.mutes.mute(tracks);
    }

    /// Solos the sequencers of `tracks`, or takes them out of the solo
    /// (see [`Mutes::solo`]).
    pub fn solo(&mut self, tracks: &[BlockId]) {
        self.mutes.solo(tracks);
    }

    /// Lets every track play: no mute and no solo is left.
    pub fn unmute(&mut self) {
        self.mutes.clear();
    }

    /// Copies what the selection holds ([`Clip::copy`]) and returns it as
    /// JSON for the system clipboard.
    pub fn copy(&mut self) -> Option<String> {
        let clip = Clip::copy(&self.project, &self.selection)?;
        let json = clip.to_json();
        self.clipboard = Some(clip);
        Some(json)
    }

    /// Copies scene `index` ([`Clip::Scene`]), if there is one, and returns
    /// it as [`Self::copy`] does.
    pub fn copy_scene(&mut self, index: usize) -> Option<String> {
        let clip = Clip::Scene(self.project.scenes().get(index)?.clone());
        let json = clip.to_json();
        self.clipboard = Some(clip);
        Some(json)
    }

    /// The last copy, if any.
    pub fn clip(&self) -> Option<&Clip> {
        self.clipboard.as_ref()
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
            Some(command) => self.apply(actor, None, command, now_ms),
            None => Ok(false),
        }
    }

    /// Empties the picked steps, else the edited pattern of every track
    /// ([`crate::clear`]).
    pub fn clear(&mut self, actor: Actor, now_ms: f64) -> Result<bool, SessionError> {
        match crate::clear(&self.project, &self.selection) {
            Some(command) => self.apply(actor, None, command, now_ms),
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

    /// Applies `command` for `actor` as one undo step. With `base`, the
    /// command is refused unless the song is still at that revision: a
    /// client never edits a song it has not seen. An edit to a target
    /// another caller's gesture holds is refused. `now_ms` is the host's
    /// clock (this crate cannot read one).
    ///
    /// Returns whether the song changed; an edit that changes nothing makes
    /// no revision.
    pub fn apply(
        &mut self,
        actor: Actor,
        base: Option<u64>,
        command: Command,
        now_ms: f64,
    ) -> Result<bool, SessionError> {
        self.check(base)?;
        let places = self.admit(actor, &command, now_ms)?;
        let logged = command.clone();
        let changed = self.history.apply(&mut self.project, command)?;
        if changed {
            self.seal(places.as_deref());
            self.append(actor, logged);
        }
        Ok(changed)
    }

    /// Starts gesture `id` of `actor` with its first value: however many
    /// values follow, the gesture is one undo step, and it holds the
    /// command's target until it ends or its lease runs out ([`LEASE_MS`]).
    /// `base` is checked as in [`Self::apply`]; a gesture already open
    /// under `id` ends first. Returns whether the song changed.
    pub fn begin(
        &mut self,
        actor: Actor,
        id: u64,
        base: Option<u64>,
        command: Command,
        now_ms: f64,
    ) -> Result<bool, SessionError> {
        self.check(base)?;
        self.expire(now_ms);
        self.end(actor, id);
        self.drive(actor, id, command, now_ms)
    }

    /// Opens gesture `id` of `actor` on `target` before its first value, as
    /// a finger that lands on a control and has not moved yet: it holds the
    /// target as [`Self::begin`] does and changes nothing. A gesture already
    /// open under `id` ends first.
    pub fn grab(
        &mut self,
        actor: Actor,
        id: u64,
        target: Target,
        now_ms: f64,
    ) -> Result<(), SessionError> {
        self.expire(now_ms);
        self.end(actor, id);
        if let Some(g) = self.gestures.iter().find(|g| g.target.overlaps(&target)) {
            return Err(SessionError::Held { holder: g.actor });
        }
        self.gestures.push(Gesture {
            actor,
            id,
            target,
            last: now_ms,
            step: None,
        });
        Ok(())
    }

    /// The next value of gesture `id`, on the target it began on. A gesture
    /// not open begins here, so a caller with no natural begin (a MIDI
    /// knob) only sends values and lets the lease end it.
    pub fn update(
        &mut self,
        actor: Actor,
        id: u64,
        command: Command,
        now_ms: f64,
    ) -> Result<bool, SessionError> {
        self.expire(now_ms);
        self.drive(actor, id, command, now_ms)
    }

    /// Ends gesture `id`: one that ends where it started leaves no step.
    /// Returns whether it was open.
    pub fn end(&mut self, actor: Actor, id: u64) -> bool {
        match self.find(actor, id) {
            Some(at) => {
                self.close(at);
                true
            }
            None => false,
        }
    }

    /// Cancels gesture `id`: its target goes back to where the gesture's
    /// step began and no step remains. (An edit that sealed the step keeps
    /// what came before it.) Returns whether the song changed.
    pub fn cancel(&mut self, actor: Actor, id: u64) -> Result<bool, SessionError> {
        let Some(at) = self.find(actor, id) else {
            return Ok(false);
        };
        let gesture = self.gestures.remove(at);
        let Some(step) = gesture.step else {
            return Ok(false);
        };
        match self.history.discard(&mut self.project, step)? {
            Some(undo) => {
                self.append(actor, undo);
                Ok(true)
            }
            None => Ok(false),
        }
    }

    /// Renews gesture `id`'s lease while its finger rests. Returns whether
    /// it is still open.
    pub fn hold(&mut self, actor: Actor, id: u64, now_ms: f64) -> bool {
        self.expire(now_ms);
        match self.find(actor, id) {
            Some(at) => {
                self.gestures[at].last = now_ms;
                true
            }
            None => false,
        }
    }

    /// Ends every gesture whose lease ran out by `now_ms`, as [`Self::end`].
    pub fn expire(&mut self, now_ms: f64) {
        let mut at = 0;
        while at < self.gestures.len() {
            if now_ms - self.gestures[at].last >= LEASE_MS {
                self.close(at);
            } else {
                at += 1;
            }
        }
    }

    /// The gestures under way: who drives each and what it holds.
    pub fn held(&self) -> impl Iterator<Item = (Actor, u64, &Target)> {
        self.gestures.iter().map(|g| (g.actor, g.id, &g.target))
    }

    /// Undoes the newest step. Returns whether there was one. Open
    /// gestures go on, each in a new step.
    pub fn undo(&mut self, actor: Actor) -> Result<bool, SessionError> {
        let Some(applied) = self.history.next_undo().cloned() else {
            return Ok(false);
        };
        self.seal(None);
        self.history.undo(&mut self.project)?;
        self.append(actor, applied);
        Ok(true)
    }

    /// Redoes the newest undone step. Returns whether there was one.
    pub fn redo(&mut self, actor: Actor) -> Result<bool, SessionError> {
        let Some(applied) = self.history.next_redo().cloned() else {
            return Ok(false);
        };
        self.seal(None);
        self.history.redo(&mut self.project)?;
        self.append(actor, applied);
        Ok(true)
    }

    fn check(&self, base: Option<u64>) -> Result<(), SessionError> {
        match base {
            Some(base) if base != self.rev => Err(SessionError::Stale {
                base,
                rev: self.rev,
            }),
            _ => Ok(()),
        }
    }

    /// Lets the leases that ran out go, then refuses `command` if it writes
    /// a place another caller's gesture holds. Returns its places.
    fn admit(
        &mut self,
        actor: Actor,
        command: &Command,
        now_ms: f64,
    ) -> Result<Option<Vec<Target>>, SessionError> {
        self.expire(now_ms);
        let places = command.places();
        if let Some(places) = &places
            && let Some(g) = self
                .gestures
                .iter()
                .find(|g| g.actor != actor && places.iter().any(|p| p.overlaps(&g.target)))
        {
            return Err(SessionError::Held { holder: g.actor });
        }
        Ok(places)
    }

    /// After an edit to `places` (`None`: the song's structure), the
    /// gestures whose targets it reaches start a new step with their next
    /// value. A gesture extends its step in place, which is exact only
    /// while every later step commutes with it.
    fn seal(&mut self, places: Option<&[Target]>) {
        for g in &mut self.gestures {
            if places.is_none_or(|p| p.iter().any(|p| p.overlaps(&g.target))) {
                g.step = None;
            }
        }
    }

    fn find(&self, actor: Actor, id: u64) -> Option<usize> {
        self.gestures
            .iter()
            .position(|g| g.actor == actor && g.id == id)
    }

    fn close(&mut self, at: usize) {
        if let Some(step) = self.gestures.remove(at).step {
            self.history.close(&self.project, step);
        }
    }

    fn drive(
        &mut self,
        actor: Actor,
        id: u64,
        command: Command,
        now_ms: f64,
    ) -> Result<bool, SessionError> {
        let target = command.target().ok_or(SessionError::Untargeted)?;
        let at = self.find(actor, id);
        if let Some(at) = at
            && self.gestures[at].target != target
        {
            return Err(SessionError::Retargeted);
        }
        // One gesture per place, whoever drives it: their steps interleave,
        // so they must commute.
        if let Some(g) = (self.gestures.iter().enumerate())
            .find(|&(n, g)| Some(n) != at && g.target.overlaps(&target))
        {
            return Err(SessionError::Held { holder: g.1.actor });
        }
        let logged = command.clone();
        let open = at.and_then(|at| self.gestures[at].step);
        let extended = match open {
            Some(step) => self
                .history
                .extend(&mut self.project, step, command.clone())?,
            None => None,
        };
        let (changed, step) = match extended {
            Some(changed) => (changed, open),
            // New, sealed, or dropped by the history's limit.
            None => {
                let step = self.history.step(&mut self.project, command)?;
                (step.is_some(), step)
            }
        };
        match at {
            Some(at) => {
                let g = &mut self.gestures[at];
                g.last = now_ms;
                g.step = step;
            }
            None => self.gestures.push(Gesture {
                actor,
                id,
                target,
                last: now_ms,
                step,
            }),
        }
        if changed {
            self.append(actor, logged);
        }
        Ok(changed)
    }

    /// Replaces the song (opening another one). Its history starts empty;
    /// the log carries on, so watchers see the new song as one change.
    pub fn load(&mut self, actor: Actor, project: Project) {
        self.history.clear();
        self.gestures.clear();
        self.take = None;
        self.project = project.clone();
        self.selection = Selection::new(&self.project);
        self.cued = Cued::new(&self.project);
        self.mutes.clear();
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
        self.cued.fit(&self.project);
        self.mutes.keep(&self.project);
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
                    0.0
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

    fn set_tempo(bpm: f64) -> Command {
        Command::SetTempo {
            song: SongId(0),
            tempo: bpm,
        }
    }

    fn set_swing(amount: f64) -> Command {
        Command::SetSwing {
            song: SongId(0),
            swing: amount,
        }
    }

    /// D2: a gesture is one step and holds its target; the other caller is
    /// refused until it ends, or until its lease runs out unrenewed.
    #[test]
    fn a_gesture_holds_its_target_for_one_step() {
        let mut s = Session::new(Project::factory());
        let start = s.project().clone();
        let (user, client) = (Actor::User, Actor::Client(1));
        assert!(s.begin(user, 1, Some(0), set_tempo(100.0), 0.0).unwrap());
        assert!(s.update(user, 1, set_tempo(101.0), 50.0).unwrap());
        let rev = s.rev();
        assert_eq!(
            s.apply(client, None, set_tempo(90.0), 60.0),
            Err(SessionError::Held { holder: user })
        );
        assert_eq!(
            s.begin(client, 1, None, set_tempo(90.0), 60.0),
            Err(SessionError::Held { holder: user })
        );
        assert_eq!(s.rev(), rev, "a refusal changes nothing");
        assert!(s.apply(client, None, set_swing(0.3), 60.0).unwrap());
        assert_eq!(
            s.update(user, 1, set_swing(0.1), 70.0),
            Err(SessionError::Retargeted)
        );
        assert_eq!(
            s.begin(user, 2, None, Command::RemoveSong(SongId(0)), 70.0),
            Err(SessionError::Untargeted)
        );

        // A still finger renews the lease; a lost one lets go by itself.
        assert!(s.hold(user, 1, 1_500.0));
        assert!(s.apply(client, None, set_tempo(90.0), 3_000.0).is_err());
        assert!(s.apply(client, None, set_tempo(90.0), 3_500.0).unwrap());
        assert!(!s.end(user, 1), "the lease ended it");
        s.undo(client).unwrap();
        s.undo(client).unwrap();
        assert_eq!(s.project().songs()[0].tempo, 101.0);
        s.undo(client).unwrap();
        assert_eq!(s.project(), &start, "the drag was one step");
        assert!(!s.history().can_undo());
    }

    /// A finger that lands holds its control before it moves; lifting it
    /// unmoved leaves no step.
    /// A handle on a curve moves two of its block's params with one
    /// finger: one step, and both are held while it does.
    #[test]
    fn a_gesture_may_hold_several_params_of_one_block() {
        let mut session = Session::new(Project::factory());
        let limiter = session.project().topology().limiter;
        let mixer = session.project().topology().mixer;
        let set = |block, id: &str, value| Command::SetParam {
            block,
            id: id.into(),
            value: Some(value),
        };
        let was = session.project().clone();
        let both = |a, b| {
            Command::Batch(alloc::vec![
                set(mixer, "ch1_gain", a),
                set(mixer, "ch1_pan", b)
            ])
        };
        for (a, b) in [(0.5, 0.4), (0.6, 0.3)] {
            assert_eq!(session.update(Actor::User, 7, both(a, b), 0.0), Ok(true));
        }
        for (block, id, held) in [
            (mixer, "ch1_pan", true),
            (mixer, "ch2_pan", false),
            (limiter, "ceiling", false),
        ] {
            let other = session.apply(Actor::Client(1), None, set(block, id, -0.5), 1.0);
            assert_eq!(other.is_err(), held, "{id}");
        }
        session.end(Actor::User, 7);
        assert_eq!(session.project().param(mixer, "ch1_gain"), Some(0.6));
        let steps = (0..)
            .take_while(|_| session.undo(Actor::User).unwrap())
            .count();
        assert_eq!(steps, 3, "one for the handle, and the client's two");
        assert_eq!(*session.project(), was);
        let apart = Command::Batch(alloc::vec![
            set(mixer, "ch1_gain", 0.5),
            set(limiter, "ceiling", 0.5)
        ]);
        let refused = session.update(Actor::User, 9, apart, 2.0);
        assert_eq!(refused, Err(SessionError::Untargeted), "two blocks");
    }

    #[test]
    fn a_grab_holds_before_the_first_value() {
        let mut s = Session::new(Project::factory());
        let (user, client) = (Actor::User, Actor::Client(1));
        let tempo = Target::Tempo(SongId(0));
        s.grab(user, 1, tempo.clone(), 0.0).unwrap();
        assert_eq!(
            s.apply(client, None, set_tempo(90.0), 10.0),
            Err(SessionError::Held { holder: user })
        );
        assert_eq!(
            s.grab(client, 1, tempo.clone(), 10.0),
            Err(SessionError::Held { holder: user })
        );
        assert!(s.end(user, 1));
        assert_eq!(s.rev(), 0, "an unmoved finger changes nothing");
        assert!(!s.history().can_undo());

        s.grab(user, 2, tempo, 20.0).unwrap();
        assert_eq!(
            s.update(user, 2, set_swing(0.2), 30.0),
            Err(SessionError::Retargeted)
        );
        assert!(s.update(user, 2, set_tempo(100.0), 30.0).unwrap());
        assert!(s.update(user, 2, set_tempo(101.0), 40.0).unwrap());
        s.end(user, 2);
        s.undo(user).unwrap();
        assert!(!s.history().can_undo(), "the whole drag was one step");
    }

    /// Edits the gesture's step does not commute with seal it: the values
    /// after go to a new step, so undo stays exact. Values alone (a MIDI
    /// knob) begin a gesture by themselves.
    #[test]
    fn an_edit_in_the_way_seals_the_gestures_step() {
        let mut s = Session::new(Project::factory());
        let user = Actor::User;
        s.update(user, 7, set_tempo(100.0), 0.0).unwrap();
        s.update(user, 7, set_tempo(110.0), 10.0).unwrap();
        tempo(&mut s, 90.0);
        s.update(user, 7, set_tempo(95.0), 20.0).unwrap();
        s.undo(user).unwrap();
        assert_eq!(s.project().songs()[0].tempo, 90.0);
        s.redo(user).unwrap();

        // Undo seals too: the next value is a step of its own.
        s.update(user, 7, set_tempo(96.0), 30.0).unwrap();
        s.undo(user).unwrap();
        assert_eq!(s.project().songs()[0].tempo, 95.0);
        s.update(user, 7, set_tempo(97.0), 40.0).unwrap();
        s.undo(user).unwrap();
        assert_eq!(s.project().songs()[0].tempo, 95.0);

        // Cancel takes back only what the gesture wrote since its seal.
        s.update(user, 7, set_tempo(140.0), 50.0).unwrap();
        assert!(s.cancel(user, 7).unwrap());
        assert_eq!(s.project().songs()[0].tempo, 95.0);
        assert!(!s.cancel(user, 7).unwrap());
        assert!(s.held().next().is_none());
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
