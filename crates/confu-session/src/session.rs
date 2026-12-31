//! The live document: the song, its undo history and the revisioned log that
//! every view, protocol watch and journal reads.

use alloc::boxed::Box;
use alloc::collections::VecDeque;
use alloc::string::String;
use alloc::vec::Vec;

use confu_song::{BlockId, Command, Cue, PatternId, Project, ProjectError, Target};

use crate::State;
use crate::capture::Capture;
use crate::cue::Cued;
use crate::follow::Follow;
use crate::history::Mark;
use crate::journal::Journal;
use crate::recorder::{Heard, Recorder};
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
    /// The song is only looked at here ([`Session::read_only`]).
    ReadOnly,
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
            Self::ReadOnly => f.write_str("this song is open for reading only"),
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
    pub(crate) project: Project,
    pub(crate) history: History,
    rev: u64,
    /// The newest changes, oldest first; revisions are consecutive and the
    /// last one is `rev`.
    log: VecDeque<Change>,
    transport: Transport,
    /// The take being recorded, numbered from 1.
    take: Option<u64>,
    pub(crate) takes: u64,
    /// The notes heard in the newest take.
    recorder: Recorder,
    /// What was played outside any take.
    capture: Capture,
    selection: Selection,
    cued: Cued,
    follow: Follow,
    /// The last copy. It outlives a load, since pasting checks it against
    /// whatever song it lands in.
    clipboard: Option<Clip>,
    mutes: Mutes,
    gestures: Vec<Gesture>,
    /// What the host has yet to store, once it asked for a journal.
    pub(crate) journal: Option<Journal>,
    read_only: bool,
}

impl Session {
    /// A session on `song`, at revision 0.
    pub fn new(project: Project) -> Self {
        Self {
            selection: Selection::new(&project),
            cued: Cued::new(&project),
            follow: Follow::default(),
            clipboard: None,
            mutes: Mutes::default(),
            project,
            history: History::new(),
            rev: 0,
            log: VecDeque::new(),
            transport: Transport::new(),
            take: None,
            takes: 0,
            recorder: Recorder::default(),
            capture: Capture::default(),
            gestures: Vec::new(),
            journal: None,
            read_only: false,
        }
    }

    /// This session's song, history and take count, and all else as new:
    /// what a journal gives back.
    pub(crate) fn reopened(self) -> Self {
        Self {
            history: self.history,
            takes: self.takes,
            ..Self::new(self.project)
        }
    }

    /// Whether every edit is refused from here on: another writer has the
    /// song. It plays on, and gestures under way end where they are.
    pub fn read_only(&mut self, on: bool) {
        self.read_only = on;
        while on && !self.gestures.is_empty() {
            self.close(0);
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
        let moving = |t: &Transport| t.state() == State::Playing;
        let was = moving(&self.transport);
        let effects = self.transport.step(input);
        if moving(&self.transport) != was {
            self.capture.turn();
        }
        match (self.take, self.transport.recording()) {
            (None, true) => {
                self.takes += 1;
                self.take = Some(self.takes);
                self.recorder = Recorder::open(self.takes);
                self.capture.clear();
            }
            (Some(_), false) => self.take = None,
            _ => {}
        }
        effects
    }

    /// Ends the take being recorded: what is played from here on is another
    /// one, and another undo step. The record key stays as it is.
    pub fn cut_take(&mut self) {
        if self.take.is_some() {
            self.takes += 1;
            self.take = Some(self.takes);
            self.recorder = Recorder::open(self.takes);
        }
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
        match self.take {
            Some(take) => self.write(actor, command, take, now_ms),
            None => self.apply(actor, None, command, now_ms),
        }
    }

    /// Writes a note the engine heard on the track of sequencer `track`
    /// into the newest take, which stays open to its last notes after
    /// recording stops, until an undo or another song. The first note on
    /// another pattern the person cued cuts the take; the song's own way
    /// from pattern to pattern does not.
    pub fn hear(
        &mut self,
        actor: Actor,
        track: BlockId,
        heard: Heard,
        now_ms: f64,
    ) -> Result<bool, SessionError> {
        if heard.free {
            return Ok(false);
        }
        if self.recorder.moves(&heard) && !self.cue().song_mode {
            self.cut_take();
        }
        let Some(take) = self.recorder.take() else {
            return Ok(false);
        };
        match self.recorder.write(&self.project, track, heard) {
            Some(command) => self.write(actor, command, take, now_ms),
            None => Ok(false),
        }
    }

    /// Writes what a hand did to a control while the newest take was on into
    /// that take, which stays open to it as it does to its last notes
    /// ([`Self::hear`]).
    pub fn trace(
        &mut self,
        actor: Actor,
        command: Command,
        now_ms: f64,
    ) -> Result<bool, SessionError> {
        match self.recorder.take() {
            Some(take) => self.write(actor, command, take, now_ms),
            None => Ok(false),
        }
    }

    /// Keeps a note heard on `track` while nothing records, for
    /// [`Session::capture`].
    pub fn keep(&mut self, track: BlockId, heard: Heard) {
        self.capture.keep(track, heard);
    }

    /// Whether [`Session::capture`] has a phrase to write: the selected
    /// track was the last one played, and not into a take.
    pub fn can_capture(&self) -> bool {
        let track = self.capture.track();
        self.take.is_none() && track.is_some() && track == self.selection.track()
    }

    /// Writes the last phrase played while nothing recorded, as a take
    /// would have: on the steps it was played over, or, played while the
    /// song stood, from the first step of the selected pattern. One undo
    /// step. The phrase is then forgotten. Returns whether that changed the
    /// song.
    pub fn capture(&mut self, actor: Actor, now_ms: f64) -> Result<bool, SessionError> {
        let Some(track) = self.capture.track().filter(|_| self.can_capture()) else {
            return Ok(false);
        };
        let phrase = (self.capture).phrase(&self.project, self.selection.pattern());
        self.capture.clear();
        self.takes += 1;
        let mut recorder = Recorder::open(self.takes);
        let mut changed = false;
        for heard in phrase {
            if let Some(command) = recorder.write(&self.project, track, heard) {
                changed |= self.write(actor, command, self.takes, now_ms)?;
            }
        }
        Ok(changed)
    }

    /// Applies `command` as part of `take`.
    fn write(
        &mut self,
        actor: Actor,
        command: Command,
        take: u64,
        now_ms: f64,
    ) -> Result<bool, SessionError> {
        let places = self.admit(actor, &command, now_ms)?;
        let logged = command.clone();
        let before = self.history.newest();
        let changed = self.history.record(&mut self.project, command, take)?;
        if changed {
            self.seal(places.as_deref());
            let step = self.history.newest();
            let mark = if step == before {
                Mark::More
            } else {
                Mark::Step
            };
            self.append(actor, logged, step, mark(Some(take)));
        }
        Ok(changed)
    }

    /// What the person is working on.
    pub fn selection(&self) -> &Selection {
        &self.selection
    }

    /// Changes the selection (see [`Selection::apply`]).
    pub fn select(&mut self, change: Select) -> bool {
        if matches!(change, Select::Pattern(_)) {
            self.follow = Follow::Stays;
        }
        self.selection.apply(&self.project, change)
    }

    /// Takes the pattern in hand along with the song (see the `follow`
    /// module): `plays` is what the song's section plays now, none unless
    /// one does. Picked steps hold it. Returns whether the selection changed.
    pub fn follow(&mut self, plays: Option<PatternId>) -> bool {
        if !self.selection.picks().is_empty() {
            return false;
        }
        let next = self.follow.next(self.selection.pattern(), plays);
        next.is_some_and(|id| (self.selection).apply(&self.project, Select::Pattern(id)))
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
        let step = self.history.step(&mut self.project, command)?;
        if step.is_some() {
            self.seal(places.as_deref());
            self.append(actor, logged, step, Mark::Step(None));
        }
        Ok(step.is_some())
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
            Some((undo, joined)) => {
                self.append(actor, undo, Some(step), Mark::Drop { joined });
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
        self.writable()?;
        let Some(applied) = self.history.next_undo().cloned() else {
            return Ok(false);
        };
        self.seal(None);
        self.recorder.turn(self.take);
        let step = self.history.newest();
        self.history.undo(&mut self.project)?;
        self.append(actor, applied, step, Mark::Undo);
        Ok(true)
    }

    /// Redoes the newest undone step. Returns whether there was one.
    pub fn redo(&mut self, actor: Actor) -> Result<bool, SessionError> {
        self.writable()?;
        let Some(applied) = self.history.next_redo().cloned() else {
            return Ok(false);
        };
        self.seal(None);
        self.recorder.turn(self.take);
        self.history.redo(&mut self.project)?;
        let step = self.history.newest();
        self.append(actor, applied, step, Mark::Redo);
        Ok(true)
    }

    fn writable(&self) -> Result<(), SessionError> {
        if self.read_only {
            return Err(SessionError::ReadOnly);
        }
        Ok(())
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
        self.writable()?;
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
        if let Some(step) = self.gestures.remove(at).step
            && self.history.close(&self.project, step)
            && let Some(journal) = &mut self.journal
        {
            journal.close(step);
        }
    }

    fn drive(
        &mut self,
        actor: Actor,
        id: u64,
        command: Command,
        now_ms: f64,
    ) -> Result<bool, SessionError> {
        self.writable()?;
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
        let mut mark = Mark::More(None);
        let (changed, step) = match extended {
            Some(changed) => (changed, open),
            // New, sealed, or dropped by the history's limit.
            None => {
                let step = self.history.step(&mut self.project, command)?;
                mark = Mark::Step(None);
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
            self.append(actor, logged, step, mark);
        }
        Ok(changed)
    }

    /// Replaces the song (opening another one). Its history starts empty;
    /// the log carries on, so watchers see the new song as one change. Its
    /// journal ends: another song is another document.
    pub fn load(&mut self, actor: Actor, project: Project) {
        self.history.clear();
        self.gestures.clear();
        self.take = None;
        self.recorder = Recorder::default();
        self.capture.clear();
        self.project = project.clone();
        self.selection = Selection::new(&self.project);
        self.cued = Cued::new(&self.project);
        self.follow = Follow::default();
        self.mutes.clear();
        self.journal = None;
        let whole = Command::RestoreProject(Box::new(project));
        self.append(actor, whole, None, Mark::Step(None));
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

    /// Counts and logs a change that went to undo step `step` as `mark`
    /// says.
    fn append(&mut self, actor: Actor, command: Command, step: Option<u64>, mark: Mark) {
        if let (Some(journal), Some(step)) = (&mut self.journal, step) {
            journal.change(step, mark, &command);
        }
        // What a take records is the song's own way, not work on a pattern.
        let taken = matches!(mark, Mark::Step(Some(_)) | Mark::More(Some(_)));
        if actor == Actor::User && !taken && command.edits(self.selection.pattern()) {
            self.follow.edited();
        }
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
mod tests;
