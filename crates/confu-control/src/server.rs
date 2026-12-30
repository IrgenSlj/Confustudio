//! The dispatcher: every method, checked whole before anything changes,
//! over one session.

mod hit;
mod methods;
mod receipt;

use alloc::boxed::Box;
use alloc::collections::VecDeque;
use alloc::format;
use alloc::string::{String, ToString};
use alloc::vec;
use alloc::vec::Vec;
use methods::METHODS;
pub(crate) use methods::required;
use receipt::{MAX_KEYS, Receipts};

use confu_json::Value;
use confu_session::{Actor, LOG_LIMIT, Session};

use crate::error::join;
use confu_song::registry;
use confu_song::{BlockId, Command, Project};

use crate::controls::{block_id, controls};
use crate::diff::diff;
use crate::envelope::{self, Params, Request};
use crate::find;
use crate::jobs::{Jobs, Work};
use crate::load;
use crate::moves;
use crate::outline::outline;
use crate::plain;
use crate::preset;
use crate::task::Task;
use crate::{
    Caller, Code, Error, JobState, MAX_BATCH, MAX_ID, MAX_QUEUED, MAX_REPLY, MAX_REQUEST,
    MAX_STRING,
};

/// The protocol version `session.hello` reports.
pub const PROTOCOL: u32 = 1;

/// Longest label the log gives an edit in plain words, in characters.
const LABEL: usize = 120;

/// One connection: its caller, and whether it has said hello.
#[derive(Clone, Debug)]
pub struct Connection {
    caller: Caller,
    greeted: bool,
}

impl Connection {
    /// A connection the transport opened for `caller`.
    pub fn new(caller: Caller) -> Self {
        Self {
            caller,
            greeted: false,
        }
    }

    /// Who is calling.
    pub fn caller(&self) -> &Caller {
        &self.caller
    }
}

/// One session and its jobs, behind the protocol.
pub struct Server {
    session: Session,
    session_id: String,
    receipts: Receipts,
    jobs: Jobs,
    /// New job ids, which callers cannot guess.
    ids: Box<dyn FnMut() -> String + Send>,
    /// The names callers gave, for the log.
    names: Vec<(u32, String)>,
    /// The label of each batch that changed the project, by revision.
    labels: VecDeque<(u64, String)>,
    /// Each caller's gesture names, and the session's number for each.
    gestures: Vec<(Actor, String, u64)>,
    /// The number of the next gesture.
    gesture: u64,
    /// The newest edits in a row that one caller made, for an undo that
    /// names no revision: whose, how many, and the revision they left.
    own: (Actor, usize, u64),
}

impl Server {
    /// A server over `session`. `session_id` names this opening of the
    /// project; `ids` makes job ids no caller can guess.
    pub fn new(
        session: Session,
        session_id: String,
        ids: Box<dyn FnMut() -> String + Send>,
    ) -> Self {
        Self {
            session,
            session_id,
            receipts: Receipts::default(),
            jobs: Jobs::default(),
            ids,
            names: Vec::new(),
            gestures: Vec::new(),
            gesture: 0,
            labels: VecDeque::new(),
            own: (Actor::User, 0, 0),
        }
    }

    pub(crate) fn session_id(&self) -> &str {
        &self.session_id
    }

    /// The session.
    pub fn session(&self) -> &Session {
        &self.session
    }

    /// Goes on from `song`, which the person has in their own window, unless
    /// it is the one here. What came before it is theirs to undo there.
    pub(crate) fn follow(&mut self, song: &Project) {
        if song != self.session.project() {
            self.session.load(Actor::User, song.clone());
        }
    }

    /// Forgets the edit that `actor` made under `key`: it came to nothing.
    pub(crate) fn forget(&mut self, actor: Actor, key: &str) {
        self.receipts.forget(actor, key);
    }

    /// Answers one request line with one reply line, `now_ms` being the
    /// host's time.
    pub fn handle(&mut self, connection: &mut Connection, line: &str, now_ms: f64) -> String {
        let Request { id, method, params } = match envelope::request(line) {
            Ok(request) => request,
            Err((id, e)) => return envelope::reply(&id, Err(e)),
        };
        let outcome = if method != "session.hello" && !connection.greeted {
            Err(Error::new(Code::Unauthenticated, "say session.hello first"))
        } else {
            let outcome = self.call(&connection.caller, &method, &params, now_ms);
            if method == "session.hello" && outcome.is_ok() {
                connection.greeted = true;
                if let Some(name) = params.iter().find(|(k, _)| k == "client") {
                    connection.caller.name = name.1.as_str().unwrap_or_default().to_string();
                    self.name(&connection.caller);
                }
            }
            outcome
        };
        envelope::reply(&id, outcome)
    }

    /// Runs `method` for `caller`; the in-page transport and the MCP
    /// adapter call this directly.
    pub fn call(
        &mut self,
        caller: &Caller,
        method: &str,
        params: &[(String, Value)],
        now_ms: f64,
    ) -> Result<Value, Error> {
        let Some(spec) = METHODS.iter().find(|m| m.name == method) else {
            return Err(Error::new(
                Code::UnknownMethod,
                format!("no method `{method}`"),
            ));
        };
        caller.may(method, spec.scopes)?;
        if spec.mutates {
            if params
                .iter()
                .any(|(k, _)| matches!(k.as_str(), "requestKey" | "retryToken"))
            {
                return self.keyed_edit(caller, spec.name, params, now_ms);
            }
            return self.edit(caller, method, params, now_ms);
        }
        match method {
            "session.hello" => self.hello(caller, params),
            "methods" => self.methods(caller, params),
            "commands" => find::commands(params),
            "doc.look" => {
                let text = plain::look(self.session.project(), self.session.rev(), params)?;
                let page = vec![("revision", self.revision()), ("text", Value::from(text))];
                Ok(object(page))
            }
            "doc.outline" => {
                Params::new(params, &[])?;
                let mut page = vec![("revision", self.revision())];
                page.extend(outline(self.session.project()));
                Ok(object(page))
            }
            "doc.inspect" => self.inspect(params),
            "doc.controls" => controls(self.session.project(), self.revision(), params),
            "doc.moves" => self.moves(params),
            "doc.preview" => self.preview(params),
            "doc.log" => self.log(params),
            "render" | "export" | "analyze" | "import" => self.start(method, params, now_ms),
            "jobs.list" => {
                Params::new(params, &[])?;
                self.jobs.prune(now_ms);
                let jobs = self.jobs.all().iter().map(|j| j.to_value()).collect();
                Ok(object(vec![("jobs", Value::Array(jobs))]))
            }
            "jobs.get" => self.job(params, now_ms, false),
            "jobs.cancel" => self.job(params, now_ms, true),
            _ => unreachable!("every method has a handler"),
        }
    }

    fn edit(
        &mut self,
        caller: &Caller,
        method: &str,
        params: &[(String, Value)],
        now_ms: f64,
    ) -> Result<Value, Error> {
        self.name(caller);
        let actor = caller.actor;
        let before = self.session.rev();
        let outcome = match method {
            "doc.undo" => return self.step(actor, params, true),
            "doc.redo" => return self.step(actor, params, false),
            // Its command may be one value of a gesture, no step of its own.
            "doc.execute" => return self.execute(actor, params, now_ms),
            "doc.batch" => self.batch(actor, params, now_ms),
            "doc.preset" => self.preset(actor, params, now_ms),
            "doc.load" => self.load(actor, params, now_ms),
            "doc.hits" => self.plain(actor, params, plain::hits, now_ms),
            "doc.sound" => self.plain(actor, params, plain::sound, now_ms),
            "doc.add" => self.plain(actor, params, plain::add, now_ms),
            "doc.arrange" => self.plain(actor, params, plain::arrange, now_ms),
            _ => unreachable!("mutating method in METHODS"),
        };
        let rev = self.session.rev();
        if rev != before {
            let (whose, count, left) = self.own;
            let more = whose == actor && left == before;
            self.own = (actor, if more { count + 1 } else { 1 }, rev);
        }
        outcome
    }

    fn name(&mut self, caller: &Caller) {
        let Actor::Client(n) = caller.actor else {
            return;
        };
        match self.names.iter_mut().find(|(id, _)| *id == n) {
            Some((_, name)) => name.clone_from(&caller.name),
            None => {
                if self.names.len() == 64 {
                    self.names.remove(0);
                }
                self.names.push((n, caller.name.clone()));
            }
        }
    }

    fn hello(&mut self, caller: &Caller, params: &[(String, Value)]) -> Result<Value, Error> {
        let p = Params::new(params, &["client"])?;
        if let Some(client) = p.string("client")?
            && (client.is_empty() || client.len() > MAX_ID)
        {
            return Err(
                Error::new(Code::OutOfRange, format!("from 1 to {MAX_ID} bytes")).at("client"),
            );
        }
        let limits = object(vec![
            ("request", Value::from(MAX_REQUEST as f64)),
            ("reply", Value::from(MAX_REPLY as f64)),
            ("string", Value::from(MAX_STRING as f64)),
            ("batch", Value::from(MAX_BATCH as f64)),
            ("queuedJobs", Value::from(MAX_QUEUED as f64)),
            ("log", Value::from(LOG_LIMIT as f64)),
            ("requestKeys", Value::from(MAX_KEYS as f64)),
        ]);
        let scopes = caller.scopes.names().into_iter().map(Value::from).collect();
        Ok(object(vec![
            ("protocol", Value::from(f64::from(PROTOCOL))),
            (
                "server",
                Value::from(concat!("confu ", env!("CARGO_PKG_VERSION"))),
            ),
            ("registry", Value::from(f64::from(registry::VERSION))),
            ("sessionId", Value::from(self.session_id.as_str())),
            (
                "retryToken",
                Value::from(self.receipts.token(&self.session_id)),
            ),
            ("revision", self.revision()),
            ("scopes", Value::Array(scopes)),
            ("limits", limits),
        ]))
    }

    fn methods(&self, caller: &Caller, params: &[(String, Value)]) -> Result<Value, Error> {
        Params::new(params, &[])?;
        let rows = METHODS
            .iter()
            .filter(|m| caller.scopes.contains(m.scopes))
            .map(|m| {
                object(vec![
                    ("name", Value::from(m.name)),
                    ("doc", Value::from(m.doc)),
                    ("mutates", Value::Bool(m.mutates)),
                    ("scopes", strings(m.scopes.names())),
                ])
            })
            .collect();
        Ok(object(vec![("methods", Value::Array(rows))]))
    }

    fn revision(&self) -> Value {
        Value::from(self.session.rev() as f64)
    }

    fn inspect(&self, params: &[(String, Value)]) -> Result<Value, Error> {
        let p = Params::new(params, &["path"])?;
        let path = p.string("path")?.unwrap_or_default();
        let whole = self.session.project().to_value();
        let value = at(&whole, path).ok_or_else(|| {
            Error::new(
                Code::NotFound,
                format!("the project has nothing at `{path}`"),
            )
            .at("path")
        })?;
        Ok(object(vec![
            ("sessionId", Value::from(self.session_id.as_str())),
            (
                "retryToken",
                Value::from(self.receipts.token(&self.session_id)),
            ),
            ("revision", self.revision()),
            ("path", Value::from(path)),
            ("value", value.clone()),
        ]))
    }

    fn moves(&self, params: &[(String, Value)]) -> Result<Value, Error> {
        let p = Params::new(params, &["block", "param"])?;
        let block = block_id(Params::need("block", p.get("block"))?)?;
        let param = (p.string("param")?).ok_or_else(|| Error::params("param", "a param's ID"))?;
        let mut answer = moves::moves(self.session.project(), block, param)?;
        if let Value::Object(fields) = &mut answer {
            fields.insert(0, ("revision".to_string(), self.revision()));
        }
        Ok(answer)
    }

    fn preview(&self, params: &[(String, Value)]) -> Result<Value, Error> {
        let project = self.session.project();
        if let [(field, hit)] = params
            && field == "hit"
        {
            return hit::preview(project, self.session.rev(), hit);
        }
        let p = Params::new(params, &["command", "commands"])?;
        let mut scratch = project.clone();
        match (p.get("command"), p.get("commands")) {
            (Some(command), None) => {
                command_at(project, command, "command")?
                    .admit(&mut scratch)
                    .map_err(|e| Error::project(e, "command"))
                    .map_err(|e| find::control(project, command, "command", e))?;
            }
            (None, Some(_)) => preview_batch(project, &mut scratch, &p)?,
            _ => return Err(Error::params("", "give `command` or `commands`, not both")),
        }
        Ok(object(Self::changes(project, &scratch, self.session.rev())))
    }

    fn changes(project: &Project, scratch: &Project, revision: u64) -> Vec<(&'static str, Value)> {
        let changed = scratch != project;
        let (changes, truncated) = if changed {
            diff(&project.to_value(), &scratch.to_value())
        } else {
            (Vec::new(), false)
        };
        vec![
            ("revision", Value::from(revision as f64)),
            ("changed", Value::Bool(changed)),
            ("changes", Value::Array(changes)),
            ("truncated", Value::Bool(truncated)),
        ]
    }

    fn execute(
        &mut self,
        actor: Actor,
        params: &[(String, Value)],
        now_ms: f64,
    ) -> Result<Value, Error> {
        let p = Params::new(params, &["expectedRevision", "command", "gesture"])?;
        let mut sets = Vec::new();
        let project = self.session.project();
        let mut command = |p: &Params<'_>| {
            let command = Params::need("command", p.get("command"))?;
            let command = command_at(project, command, "command")?;
            moves::sets(&command, &mut sets);
            Ok::<_, Error>(command)
        };
        let Some(gesture) = p.get("gesture") else {
            let base = p.revision()?;
            let command = command(&p)?;
            let changed = self
                .session
                .apply(actor, Some(base), command, now_ms)
                .map_err(|e| Error::session(e, "command", |a| self.caller_name(a)))
                .map_err(|e| self.named(&p, e))?;
            return Ok(self.applied(changed, &sets));
        };
        let (name, phase) = gesture_at(gesture)?;
        // Only `begin` reads the revision; the lease guards the rest.
        let base = match phase {
            Phase::Begin => Some(p.revision()?),
            _ => None,
        };
        let value = match (phase, p.get("command")) {
            (Phase::Cancel, Some(_)) => {
                return Err(Error::params("command", "a cancel carries no value"));
            }
            (Phase::Begin | Phase::Update, _) | (Phase::End, Some(_)) => Some(command(&p)?),
            _ => None,
        };
        let id = self.gesture_id(actor, name);
        let s = &mut self.session;
        let changed = match (phase, value) {
            (Phase::Begin, Some(value)) => s.begin(actor, id, base, value, now_ms),
            (Phase::Cancel, _) => s.cancel(actor, id),
            (_, Some(value)) => s.update(actor, id, value, now_ms),
            (_, None) => Ok(false),
        };
        if phase == Phase::End && changed.is_ok() {
            s.end(actor, id);
        }
        let changed = changed
            .map_err(|e| Error::session(e, "command", |a| self.caller_name(a)))
            .map_err(|e| self.named(&p, e));
        // Forget the names of gestures that ended, by any route.
        let held: Vec<(Actor, u64)> = self.session.held().map(|(a, id, _)| (a, id)).collect();
        self.gestures.retain(|(a, _, id)| held.contains(&(*a, *id)));
        Ok(self.applied(changed?, &sets))
    }

    /// `e`, or that the `command` of `p` names a control there is not.
    fn named(&self, p: &Params<'_>, e: Error) -> Error {
        match p.get("command") {
            Some(command) => find::control(self.session.project(), command, "command", e),
            None => e,
        }
    }

    /// The session's number for `actor`'s gesture `name`: the open one's,
    /// or a new one.
    fn gesture_id(&mut self, actor: Actor, name: String) -> u64 {
        if let Some((_, _, id)) = (self.gestures.iter()).find(|(a, n, _)| *a == actor && *n == name)
        {
            return *id;
        }
        self.gesture += 1;
        self.gestures.push((actor, name, self.gesture));
        self.gesture
    }

    fn batch(
        &mut self,
        actor: Actor,
        params: &[(String, Value)],
        now_ms: f64,
    ) -> Result<Value, Error> {
        let p = Params::new(params, &["expectedRevision", "commands", "label"])?;
        let base = p.revision()?;
        let label = p.string("label")?;
        let commands = commands_at(self.session.project(), &p)?;
        let mut sets = Vec::new();
        commands.iter().for_each(|c| moves::sets(c, &mut sets));
        let batch = Command::Batch(commands.clone());
        let changed = match self.session.apply(actor, Some(base), batch, now_ms) {
            Ok(changed) => changed,
            Err(confu_session::SessionError::Project(e)) => {
                return Err(failed_step(self.session.project(), &commands, e));
            }
            Err(e) => return Err(Error::session(e, "", |a| self.caller_name(a))),
        };
        if changed && let Some(label) = label {
            self.label(label.to_string());
        }
        Ok(self.applied(changed, &sets))
    }

    /// Names the newest change for the log.
    fn label(&mut self, label: String) {
        if self.labels.len() == LOG_LIMIT {
            self.labels.pop_front();
        }
        self.labels.push_back((self.session.rev(), label));
    }

    /// An edit in plain words: `make` works it out on the project as it is.
    fn plain(
        &mut self,
        actor: Actor,
        params: &[(String, Value)],
        make: plain::Make,
        now_ms: f64,
    ) -> Result<Value, Error> {
        let rev = self.session.rev();
        let given = Params::some(params).integer("expectedRevision", envelope::MAX_SAFE as u64)?;
        if given.is_some_and(|given| given != rev) {
            return Err(Error::stale(rev));
        }
        let edit = make(self.session.project(), params)?;
        let batch = Command::Batch(edit.commands);
        let changed = (self.session.apply(actor, None, batch, now_ms))
            .map_err(|e| Error::session(e, "", |a| self.caller_name(a)))?;
        if changed {
            self.label(edit.said.replace('\n', "; ").chars().take(LABEL).collect());
        }
        let how = match changed {
            true => "Done, as one undo step.",
            false => "Nothing had to change.",
        };
        Ok(object(vec![
            ("revision", self.revision()),
            ("changed", Value::Bool(changed)),
            ("text", Value::from(format!("{how}\n{}", edit.said))),
        ]))
    }

    fn preset(
        &mut self,
        actor: Actor,
        params: &[(String, Value)],
        now_ms: f64,
    ) -> Result<Value, Error> {
        let p = Params::new(params, &preset::FIELDS)?;
        let base = p.revision()?;
        if base != self.session.rev() {
            return Err(Error::stale(self.session.rev()));
        }
        let batch = Command::Batch(preset::commands(self.session.project(), &p)?);
        let mut sets = Vec::new();
        moves::sets(&batch, &mut sets);
        let changed = (self.session.apply(actor, Some(base), batch, now_ms))
            .map_err(|e| Error::session(e, "", |a| self.caller_name(a)))?;
        Ok(self.applied(changed, &sets))
    }

    fn load(
        &mut self,
        actor: Actor,
        params: &[(String, Value)],
        now_ms: f64,
    ) -> Result<Value, Error> {
        let p = Params::new(params, &load::FIELDS)?;
        let base = p.revision()?;
        if base != self.session.rev() {
            return Err(Error::stale(self.session.rev()));
        }
        let (track, command) = load::command(self.session.project(), &p)?;
        let changed = (self.session.apply(actor, Some(base), command, now_ms))
            .map_err(|e| Error::session(e, "", |a| self.caller_name(a)))?;
        let mut answer = vec![
            ("revision", self.revision()),
            ("changed", Value::Bool(changed)),
        ];
        answer.extend(load::loaded(self.session.project(), track));
        Ok(object(answer))
    }

    fn step(
        &mut self,
        actor: Actor,
        params: &[(String, Value)],
        undo: bool,
    ) -> Result<Value, Error> {
        let p = Params::new(params, &["expectedRevision"])?;
        if undo && p.get("expectedRevision").is_none() {
            return self.undo_own(actor);
        }
        let base = p.revision()?;
        if base != self.session.rev() {
            return Err(Error::stale(self.session.rev()));
        }
        let changed = if undo {
            self.session.undo(actor)
        } else {
            self.session.redo(actor)
        }
        .map_err(|e| Error::session(e, "", |a| self.caller_name(a)))?;
        Ok(self.applied(changed, &[]))
    }

    /// Undoes the caller's newest edit, which nobody's change may follow:
    /// without a revision, that is the only step it can mean.
    fn undo_own(&mut self, actor: Actor) -> Result<Value, Error> {
        let rev = self.session.rev();
        let (whose, count, left) = self.own;
        let none = !self.session.history().can_undo() || (whose, left) == (actor, rev);
        if none && count == 0 {
            let message = "There is nothing of yours to undo. Nothing was changed.";
            return Err(Error::new(Code::NotFound, message));
        }
        if whose != actor || left != rev || count == 0 {
            let message = format!(
                "missing: the newest change is not yours. To undo it all the same, give {rev}"
            );
            return Err(Error::params("expectedRevision", message));
        }
        let changed = (self.session.undo(actor))
            .map_err(|e| Error::session(e, "", |a| self.caller_name(a)))?;
        self.own = (actor, count - 1, self.session.rev());
        Ok(object(vec![
            ("revision", self.revision()),
            ("changed", Value::Bool(changed)),
            ("text", Value::from("Took back your last change.")),
        ]))
    }

    /// The answer to an edit that set the values of the controls `sets`.
    fn applied(&self, changed: bool, sets: &[(BlockId, String)]) -> Value {
        let mut answer = vec![
            ("revision", self.revision()),
            ("changed", Value::Bool(changed)),
        ];
        let moved = moves::moved(self.session.project(), sets);
        answer.extend(moved.map(|moved| ("moved", moved)));
        object(answer)
    }

    fn log(&self, params: &[(String, Value)]) -> Result<Value, Error> {
        let p = Params::new(params, &["since"])?;
        let since = Params::need("since", p.integer("since", u64::MAX >> 11)?)?;
        let changes = self.session.changes_since(since).ok_or_else(|| {
            let rev = self.session.rev();
            let oldest = rev.saturating_sub(LOG_LIMIT as u64);
            Error::new(
                Code::NotFound,
                format!("the log holds revisions after {oldest} up to {rev}: read the project"),
            )
            .at("since")
            .detail("oldest", oldest as f64)
            .detail("currentRevision", rev as f64)
        })?;
        let rows = changes
            .map(|change| {
                let commands = match &change.command {
                    Command::Batch(commands) => commands.iter().map(Command::name).collect(),
                    command => vec![command.name()],
                };
                let mut row = vec![
                    ("revision", Value::from(change.rev as f64)),
                    ("caller", Value::from(self.caller_name(change.actor))),
                    ("commands", strings(commands)),
                ];
                if let Some((_, label)) = self.labels.iter().find(|(rev, _)| *rev == change.rev) {
                    row.push(("label", Value::from(label.as_str())));
                }
                object(row)
            })
            .collect();
        Ok(object(vec![
            ("revision", self.revision()),
            ("changes", Value::Array(rows)),
        ]))
    }

    fn caller_name(&self, actor: Actor) -> String {
        match actor {
            Actor::User => "user".to_string(),
            Actor::Client(n) => self
                .names
                .iter()
                .find(|(id, _)| *id == n)
                .map_or_else(|| format!("client {n}"), |(_, name)| name.clone()),
        }
    }

    /// Queues the job `method` asks for.
    fn start(
        &mut self,
        method: &str,
        params: &[(String, Value)],
        now_ms: f64,
    ) -> Result<Value, Error> {
        let project = self.session.project();
        let task = Task::parse(method, params, project)?;
        let work = Work {
            id: (self.ids)(),
            revision: self.session.rev(),
            project: project.clone(),
            task,
        };
        self.jobs.add(work, now_ms).map(|job| job.to_value())
    }

    fn job(
        &mut self,
        params: &[(String, Value)],
        now_ms: f64,
        cancel: bool,
    ) -> Result<Value, Error> {
        let p = Params::new(params, &["job"])?;
        let id = Params::need("job", p.string("job")?)?;
        self.jobs.prune(now_ms);
        let job = if cancel {
            self.jobs.cancel(id, now_ms)
        } else {
            self.jobs.get(id)
        };
        job.map(|j| j.to_value())
            .ok_or_else(|| Error::new(Code::NotFound, format!("no job `{id}`")).at("job"))
    }

    /// The oldest queued job, now running, for the host to run; `None`
    /// while one runs or none waits.
    pub fn next_job(&mut self, now_ms: f64) -> Option<Work> {
        self.jobs.next(now_ms)
    }

    /// How far the running job `id` has come, from 0 to 1.
    pub fn job_progress(&mut self, id: &str, progress: f64, now_ms: f64) {
        self.jobs.progress(id, progress, now_ms);
    }

    /// Whether the host should stop job `id`.
    pub fn job_cancelled(&self, id: &str) -> bool {
        self.jobs.cancelled(id)
    }

    pub(crate) fn own_job_reply(&mut self, id: &str) {
        self.jobs.reply_owned(id);
    }

    /// Releases the slot after a synchronous result is sent or abandoned.
    /// A running job or any pollable job keeps its slot.
    pub fn release_job_reply(&mut self, id: &str) -> bool {
        self.jobs.release_reply(id)
    }

    /// Ends the running job `id`. Check [`Self::job_cancelled`] before
    /// publishing its files and finish in the same dispatch turn.
    pub fn finish_job(
        &mut self,
        id: &str,
        outcome: Result<Value, String>,
        now_ms: f64,
    ) -> Option<JobState> {
        self.jobs.finish(id, outcome, now_ms)
    }

    /// The job `id` as `jobs.get` gives it, its state, and when it was
    /// created and last changed, in host ms.
    pub(crate) fn job_view(&self, id: &str) -> Option<(JobState, f64, f64, Value)> {
        self.jobs
            .get(id)
            .map(|j| (j.state, j.created_ms, j.updated_ms, j.to_value()))
    }

    /// Why job `id` failed, or what it made.
    pub(crate) fn job_outcome(&self, id: &str) -> Option<Result<Value, String>> {
        let job = self.jobs.get(id)?;
        match job.state {
            JobState::Succeeded => Some(Ok(job.result().cloned().unwrap_or(Value::Null))),
            JobState::Failed => Some(Err(job.error().unwrap_or_default().to_string())),
            _ => None,
        }
    }
}

/// A command at `at` inside `params`.
fn command_at(project: &Project, value: &Value, at: &str) -> Result<Command, Error> {
    if let Some(name) = value.get("type").and_then(Value::as_str)
        && registry::find(name).is_none()
    {
        return Err(find::unknown(name).at(join(at, "type")));
    }
    let command = Command::from_value(value).map_err(|e| {
        let e = Error::project(e, at);
        let name = value.get("type").and_then(Value::as_str);
        match name.and_then(registry::find) {
            Some(spec) => e.detail(
                "fields",
                strings(spec.fields.iter().map(|f| f.name).collect()),
            ),
            None => e,
        }
    })?;
    moves::kept(project, value, at)?;
    Ok(command)
}

/// Where in its gesture an edit falls.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
enum Phase {
    Begin,
    Update,
    End,
    Cancel,
}

/// The longest gesture name.
const MAX_GESTURE_ID: usize = 64;

/// `gesture`: the caller's name for it and the phase.
fn gesture_at(value: &Value) -> Result<(String, Phase), Error> {
    let Value::Object(fields) = value else {
        return Err(Error::params("gesture", "an object with `id` and `phase`"));
    };
    let p = Params::new(fields, &["id", "phase"]).map_err(|e| Error {
        path: join("gesture", &e.path),
        ..e
    })?;
    let id = match p.get("id") {
        Some(Value::String(id))
            if !id.is_empty()
                && id.len() <= MAX_GESTURE_ID
                && !id.chars().any(char::is_control) =>
        {
            id.clone()
        }
        _ => {
            return Err(Error::params(
                "gesture.id",
                format!("text of 1 to {MAX_GESTURE_ID} bytes"),
            ));
        }
    };
    let phase = match p.get("phase").and_then(Value::as_str) {
        Some("begin") => Phase::Begin,
        Some("update") => Phase::Update,
        Some("end") => Phase::End,
        Some("cancel") => Phase::Cancel,
        _ => {
            return Err(Error::params(
                "gesture.phase",
                "begin, update, end or cancel",
            ));
        }
    };
    Ok((id, phase))
}

/// The `commands` of a batch, each checked.
fn commands_at(project: &Project, p: &Params<'_>) -> Result<Vec<Command>, Error> {
    let Some(Value::Array(values)) = p.get("commands") else {
        return Err(Error::params("commands", "an array of commands"));
    };
    if values.len() > MAX_BATCH {
        return Err(Error::new(
            Code::TooLarge,
            format!("a batch holds at most {MAX_BATCH} commands"),
        )
        .at("commands")
        .detail("limit", "batch")
        .detail("commands", MAX_BATCH as f64));
    }
    values
        .iter()
        .enumerate()
        .map(|(i, value)| {
            command_at(project, value, &format!("commands.{i}"))
                .map_err(|e| e.detail("step", i as f64))
        })
        .collect()
}

fn preview_batch(project: &Project, scratch: &mut Project, p: &Params) -> Result<(), Error> {
    let commands = commands_at(project, p)?;
    Command::Batch(commands.clone())
        .admit(scratch)
        .map(|_| ())
        .map_err(|e| failed_step(project, &commands, e))
}

/// The error of the first of `commands` that fails, applied in turn to
/// `project`, with its index in `details.step`.
fn failed_step(project: &Project, commands: &[Command], e: confu_song::ProjectError) -> Error {
    let mut scratch = project.clone();
    let step = commands
        .iter()
        .position(|c| c.clone().admit(&mut scratch).is_err())
        .unwrap_or(0);
    let at = format!("commands.{step}");
    let e = Error::project(e, &at);
    match commands.get(step) {
        Some(command) => find::control(&scratch, &command.to_value(), &at, e),
        None => e,
    }
    .detail("step", step as f64)
}

/// The value at a dotted path: object keys, and array indices written as
/// plain decimals.
fn at<'a>(value: &'a Value, path: &str) -> Option<&'a Value> {
    if path.is_empty() {
        return Some(value);
    }
    path.split('.').try_fold(value, |v, key| match v {
        Value::Object(_) => v.get(key),
        Value::Array(items) => {
            let canonical = key == "0" || (!key.starts_with('0') && !key.is_empty());
            if !canonical || !key.bytes().all(|b| b.is_ascii_digit()) {
                return None;
            }
            key.parse::<usize>().ok().and_then(|i| items.get(i))
        }
        _ => None,
    })
}

pub(crate) fn object(fields: Vec<(&str, Value)>) -> Value {
    Value::Object(
        fields
            .into_iter()
            .map(|(k, v)| (k.to_string(), v))
            .collect(),
    )
}

fn strings(items: Vec<&str>) -> Value {
    Value::Array(items.into_iter().map(Value::from).collect())
}
