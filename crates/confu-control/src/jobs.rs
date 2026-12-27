//! Long work. A [`Task`] runs as a job the host executes, one at a time, on
//! the project as it was when the job was asked for, so later edits never
//! reach it. Jobs never change the document.

use alloc::format;
use alloc::string::{String, ToString};
use alloc::vec;
use alloc::vec::Vec;

use confu_json::Value;
use confu_song::Project;

use crate::{Code, Error, Task};

/// The most jobs waiting to run.
pub const MAX_QUEUED: usize = 16;
/// The most jobs the table holds, finished ones included.
pub const MAX_JOBS: usize = 64;
/// How long a finished job stays readable after its last change, in ms; so
/// at least this long after it was asked for.
pub const TTL_MS: f64 = 3_600_000.0;

/// Where a job is in its life.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum JobState {
    /// Waiting for the job before it.
    Queued,
    /// The host is running it.
    Running,
    /// Done; `result` says what it made.
    Succeeded,
    /// Ended without its artifact; `error` says why.
    Failed,
    /// Cancelled before it finished; it left no artifact.
    Cancelled,
}

impl JobState {
    /// The name on the wire.
    pub const fn name(self) -> &'static str {
        match self {
            Self::Queued => "queued",
            Self::Running => "running",
            Self::Succeeded => "succeeded",
            Self::Failed => "failed",
            Self::Cancelled => "cancelled",
        }
    }

    /// Whether the job has ended.
    pub const fn finished(self) -> bool {
        matches!(self, Self::Succeeded | Self::Failed | Self::Cancelled)
    }
}

/// A job for the host to run now.
#[derive(Clone, Debug)]
pub struct Work {
    /// The job.
    pub id: String,
    /// The revision `project` is at.
    pub revision: u64,
    /// The project as it was when the job was asked for.
    pub project: Project,
    /// What to do.
    pub task: Task,
}

pub(crate) struct Job {
    id: String,
    pub state: JobState,
    progress: f64,
    revision: u64,
    pub created_ms: f64,
    pub updated_ms: f64,
    task: Task,
    /// Held until the host takes the job.
    project: Option<Project>,
    cancel: bool,
    reply_owned: bool,
    result: Option<Value>,
    error: Option<String>,
}

impl Job {
    pub fn error(&self) -> Option<&str> {
        self.error.as_deref()
    }

    pub fn result(&self) -> Option<&Value> {
        self.result.as_ref()
    }

    /// The job as `jobs.get` gives it.
    pub fn to_value(&self) -> Value {
        let mut fields = vec![
            ("job", Value::from(self.id.as_str())),
            ("kind", Value::from(self.task.kind())),
            ("state", Value::from(self.state.name())),
            ("progress", Value::from(self.progress)),
            ("revision", Value::from(self.revision as f64)),
            ("params", self.task.params()),
        ];
        fields.extend(self.result.clone().map(|r| ("result", r)));
        fields.extend(self.error.as_deref().map(|e| ("error", Value::from(e))));
        object(fields)
    }
}

pub(crate) fn object(fields: Vec<(&str, Value)>) -> Value {
    Value::Object(
        fields
            .into_iter()
            .map(|(k, v)| (k.to_string(), v))
            .collect(),
    )
}

/// Every job still readable, oldest first.
#[derive(Default)]
pub(crate) struct Jobs {
    list: Vec<Job>,
}

impl Jobs {
    /// Queues a job, unless the queue or the table is full.
    pub fn add(&mut self, work: Work, now_ms: f64) -> Result<&Job, Error> {
        self.prune(now_ms);
        let queued = self
            .list
            .iter()
            .filter(|j| j.state == JobState::Queued)
            .count();
        if queued >= MAX_QUEUED {
            return Err(busy(
                format!("{MAX_QUEUED} jobs are already waiting"),
                1000.0,
            ));
        }
        if self.list.len() >= MAX_JOBS {
            let soonest = self
                .list
                .iter()
                .filter(|j| j.state.finished())
                .map(|j| j.updated_ms + TTL_MS - now_ms)
                .fold(TTL_MS, f64::min);
            return Err(busy(
                format!("{MAX_JOBS} jobs are kept already"),
                soonest.max(0.0),
            ));
        }
        self.list.push(Job {
            id: work.id,
            state: JobState::Queued,
            progress: 0.0,
            revision: work.revision,
            created_ms: now_ms,
            updated_ms: now_ms,
            task: work.task,
            project: Some(work.project),
            cancel: false,
            reply_owned: false,
            result: None,
            error: None,
        });
        Ok(self.list.last().expect("just pushed"))
    }

    pub fn get(&self, id: &str) -> Option<&Job> {
        self.list.iter().find(|j| j.id == id)
    }

    pub fn all(&self) -> &[Job] {
        &self.list
    }

    /// Marks a job whose result belongs to one waiting request.
    pub fn reply_owned(&mut self, id: &str) {
        if let Some(job) = self.list.iter_mut().find(|job| job.id == id) {
            job.reply_owned = true;
        }
    }

    /// Discards a finished reply-owned job after delivery or abandonment.
    pub fn release_reply(&mut self, id: &str) -> bool {
        let before = self.list.len();
        self.list
            .retain(|job| !(job.id == id && job.reply_owned && job.state.finished()));
        self.list.len() != before
    }

    /// Cancels a queued job at once and asks the host to stop a running one.
    /// A finished job stays as it is.
    pub fn cancel(&mut self, id: &str, now_ms: f64) -> Option<&Job> {
        let job = self.list.iter_mut().find(|j| j.id == id)?;
        match job.state {
            JobState::Queued => {
                job.state = JobState::Cancelled;
                job.project = None;
                job.updated_ms = now_ms;
            }
            JobState::Running => job.cancel = true,
            _ => {}
        }
        Some(job)
    }

    /// The oldest queued job, now running, when none runs.
    pub fn next(&mut self, now_ms: f64) -> Option<Work> {
        if self.list.iter().any(|j| j.state == JobState::Running) {
            return None;
        }
        let job = self.list.iter_mut().find(|j| j.state == JobState::Queued)?;
        job.state = JobState::Running;
        job.updated_ms = now_ms;
        Some(Work {
            id: job.id.clone(),
            revision: job.revision,
            project: job.project.take().expect("a queued job holds its project"),
            task: job.task.clone(),
        })
    }

    /// How far a running job has come, from 0 to 1; it never goes back.
    pub fn progress(&mut self, id: &str, progress: f64, now_ms: f64) {
        if let Some(job) = self.running(id) {
            job.progress = job.progress.max(progress.clamp(0.0, 1.0));
            job.updated_ms = now_ms;
        }
    }

    /// Whether the host should stop a job.
    pub fn cancelled(&self, id: &str) -> bool {
        self.get(id)
            .is_some_and(|j| j.cancel || j.state == JobState::Cancelled)
    }

    /// A cancellation accepted before completion wins over the worker's result.
    pub fn finish(
        &mut self,
        id: &str,
        outcome: Result<Value, String>,
        now_ms: f64,
    ) -> Option<JobState> {
        let job = self.running(id)?;
        job.updated_ms = now_ms;
        job.state = match (job.cancel, outcome) {
            (true, _) => JobState::Cancelled,
            (false, Ok(result)) => {
                job.progress = 1.0;
                job.result = Some(result);
                JobState::Succeeded
            }
            (false, Err(e)) => {
                job.error = Some(e);
                JobState::Failed
            }
        };
        Some(job.state)
    }

    fn running(&mut self, id: &str) -> Option<&mut Job> {
        self.list
            .iter_mut()
            .find(|j| j.id == id && j.state == JobState::Running)
    }

    /// Forgets finished jobs past their time.
    pub fn prune(&mut self, now_ms: f64) {
        self.list
            .retain(|j| !(j.state.finished() && now_ms - j.updated_ms >= TTL_MS));
    }
}

fn busy(message: String, retry_after_ms: f64) -> Error {
    Error::new(Code::Busy, message).detail("retryAfterMs", retry_after_ms.ceil())
}

#[cfg(test)]
mod tests {
    use super::*;

    fn add(jobs: &mut Jobs, id: &str, now: f64) -> Result<(), Error> {
        let work = Work {
            id: id.into(),
            revision: 0,
            project: Project::factory(),
            task: Task::Import("a.wav".into(), None),
        };
        jobs.add(work, now).map(|_| ())
    }

    #[test]
    fn one_runs_at_a_time_in_order() {
        let mut jobs = Jobs::default();
        add(&mut jobs, "a", 0.0).unwrap();
        add(&mut jobs, "b", 0.0).unwrap();
        assert_eq!(jobs.next(1.0).unwrap().id, "a");
        assert!(jobs.next(1.0).is_none(), "a is running");
        jobs.progress("a", 0.5, 2.0);
        jobs.progress("a", 0.25, 2.0);
        assert!(
            jobs.get("a")
                .unwrap()
                .to_value()
                .to_string()
                .contains(r#""progress":0.5"#)
        );
        assert_eq!(
            jobs.finish("a", Ok(Value::Null), 3.0),
            Some(JobState::Succeeded)
        );
        assert_eq!(jobs.finish("a", Ok(Value::Null), 3.0), None, "only once");
        assert_eq!(jobs.next(4.0).unwrap().id, "b");
    }

    #[test]
    fn cancelling_a_running_job_wins_over_its_outcome() {
        let mut jobs = Jobs::default();
        add(&mut jobs, "a", 0.0).unwrap();
        add(&mut jobs, "b", 0.0).unwrap();
        jobs.next(0.0).unwrap();
        assert_eq!(jobs.cancel("b", 1.0).unwrap().state, JobState::Cancelled);
        assert_eq!(jobs.cancel("a", 1.0).unwrap().state, JobState::Running);
        assert!(jobs.cancelled("a"));
        assert_eq!(
            jobs.finish("a", Ok(Value::Null), 2.0),
            Some(JobState::Cancelled)
        );
        assert!(jobs.next(3.0).is_none(), "b never runs");
    }

    #[test]
    fn proto_job_retention_preserves_expiry_and_reuses_cancelled_waiters() {
        let mut jobs = Jobs::default();
        for i in 0..MAX_QUEUED {
            add(&mut jobs, &format!("j{i}"), 0.0).unwrap();
        }
        assert_eq!(add(&mut jobs, "over", 0.0).unwrap_err().code, Code::Busy);
        jobs.reply_owned("j0");
        assert!(
            !jobs.release_reply("j0"),
            "a queued request still owns its job"
        );
        assert_eq!(jobs.cancel("j0", 1.0).unwrap().state, JobState::Cancelled);
        assert!(jobs.release_reply("j0"));
        add(&mut jobs, "replacement", 1.0).unwrap();

        assert_eq!(jobs.next(2.0).unwrap().id, "j1");
        jobs.reply_owned("j1");
        jobs.cancel("j1", 3.0).unwrap();
        assert!(!jobs.release_reply("j1"), "the worker still owns the job");
        assert_eq!(
            jobs.finish("j1", Ok(Value::Null), 4.0),
            Some(JobState::Cancelled)
        );
        assert!(jobs.release_reply("j1"));

        assert_eq!(jobs.next(5.0).unwrap().id, "j2");
        assert_eq!(
            jobs.finish("j2", Ok(Value::Null), 6.0),
            Some(JobState::Succeeded)
        );
        assert!(!jobs.release_reply("j2"), "pollable jobs keep their result");
        jobs.prune(5.0 + TTL_MS);
        assert!(jobs.get("j2").is_some());
        jobs.prune(6.0 + TTL_MS);
        assert!(jobs.get("j2").is_none());
    }

    #[test]
    fn the_queue_and_the_table_are_bounded() {
        let mut jobs = Jobs::default();
        for i in 0..MAX_QUEUED {
            add(&mut jobs, &format!("q{i}"), 0.0).unwrap();
        }
        let e = add(&mut jobs, "over", 0.0).unwrap_err();
        assert_eq!(e.code, Code::Busy);
        for i in 0..MAX_QUEUED {
            let work = jobs.next(0.0).unwrap();
            jobs.finish(&work.id, Err(format!("{i}")), 10.0);
        }
        for i in MAX_QUEUED..MAX_JOBS {
            add(&mut jobs, &format!("q{i}"), 20.0).unwrap();
            let work = jobs.next(20.0).unwrap();
            jobs.finish(&work.id, Ok(Value::Null), 20.0);
        }
        let e = add(&mut jobs, "full", 30.0).unwrap_err();
        assert_eq!(e.code, Code::Busy);
        assert!(
            e.to_value()
                .to_string()
                .contains(&format!("{}", TTL_MS - 20.0))
        );
        add(&mut jobs, "later", 10.0 + TTL_MS).unwrap();
        assert_eq!(
            jobs.all().len(),
            MAX_JOBS - MAX_QUEUED + 1,
            "the expired ones went"
        );
    }
}
