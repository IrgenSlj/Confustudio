//! A local review belongs to the host. A tool cannot approve one by
//! supplying a field in a request. Discard or cancel by dropping it.

use alloc::string::String;
use alloc::vec::Vec;
use core::ops::Range;

use confu_json::Value;
use confu_session::Actor;
use confu_song::{Project, SampleRef};

use super::{Server, preview_batch};
use crate::envelope::Params;
use crate::{Analysis, Caller, Code, Error, Scopes, Task};

/// A single-use preview, including its original and proposed audio inputs.
/// The host keeps this object and presents its ID with the comparison.
pub struct Proposal {
    id: String,
    session: String,
    revision: u64,
    source: Actor,
    batch: Vec<(String, Value)>,
    lifetime: Range<f64>,
    before: Project,
    after: Project,
    windows: [Analysis; 2],
}

fn reader(caller: &Caller) -> Result<(), Error> {
    if matches!(caller.actor, Actor::Client(_)) && caller.scopes == Scopes::READ {
        Ok(())
    } else {
        Err(Error::new(
            Code::Forbidden,
            "use a read-only caller for proposals",
        ))
    }
}

impl Server {
    /// Freeze one resolved batch and two comparable analysis windows.
    /// The local host supplies the interval on its own clock in milliseconds.
    /// The batch takes the fields of doc.batch and the window those of analyze.
    pub fn prepare_proposal(
        &mut self,
        source: &Caller,
        batch: &[(String, Value)],
        window: &[(String, Value)],
        lifetime: Range<f64>,
    ) -> Result<Proposal, Error> {
        reader(source)?;
        if !lifetime.start.is_finite() || !lifetime.end.is_finite() || lifetime.is_empty() {
            return Err(Error::params("lifetime", "a finite, positive interval"));
        }
        let p = Params::new(batch, &["expectedRevision", "commands", "label"])?;
        if p.revision()? != self.session.rev() {
            return Err(Error::stale(self.session.rev()));
        }
        p.string("label")?;
        let before = self.session.project();
        let mut after = before.clone();
        preview_batch(before, &mut after, &p)?;
        if after == *before {
            return Err(Error::new(Code::Disabled, "nothing to review"));
        }
        let analysis = |project: &Project| {
            let Task::Analyze(settings) = Task::parse("analyze", window, project)? else {
                unreachable!("analysis task")
            };
            Ok::<_, Error>(settings)
        };
        let windows = [analysis(before)?, analysis(&after)?];
        if windows[0].window != windows[1].window || windows[0].render.cue != windows[1].render.cue
        {
            return Err(Error::params(
                "window",
                "choose a common cue and frame range for both versions",
            ));
        }
        let mut batch = batch.to_vec();
        if p.get("label").is_none() {
            batch.push(("label".into(), Value::from("Approved edit")));
        }
        Ok(Proposal {
            id: (self.ids)(),
            session: self.session_id.clone(),
            revision: self.session.rev(),
            source: source.actor,
            batch,
            lifetime,
            before: before.clone(),
            after,
            windows,
        })
    }
}

impl Proposal {
    /// Which review is on screen.
    pub fn id(&self) -> &str {
        &self.id
    }
    /// The unedited project.
    pub fn before(&self) -> &Project {
        &self.before
    }
    /// The exact project the batch produces.
    pub fn after(&self) -> &Project {
        &self.after
    }
    /// The original and proposed play-in, range and render settings.
    pub fn windows(&self) -> &[Analysis; 2] {
        &self.windows
    }

    /// Consume the review on the local owner's decision. The host supplies
    /// current grants and checks referenced recordings against verified PCM.
    /// No replacement commands or audition settings cross this boundary.
    pub fn keep(
        self,
        server: &mut Server,
        owner: &Caller,
        source: &Caller,
        id: &str,
        now_ms: f64,
        verified: impl Fn(&SampleRef) -> bool,
    ) -> Result<Value, Error> {
        reader(source)?;
        if source.actor != self.source
            || owner.actor != Actor::User
            || !owner.scopes.contains(Scopes::EDIT)
        {
            return Err(Error::new(
                Code::Forbidden,
                "the original reader and local editor are required",
            ));
        }
        if self.session != server.session_id {
            return Err(Error::new(
                Code::StaleSession,
                "the reviewed session closed",
            ));
        }
        if id != self.id {
            return Err(Error::new(Code::NotFound, "different proposal"));
        }
        if !self.lifetime.contains(&now_ms) {
            return Err(Error::new(Code::Disabled, "review expired"));
        }
        if server.session.rev() != self.revision || server.session.project() != &self.before {
            return Err(Error::stale(server.session.rev()));
        }
        let before = self.before.recordings();
        let changed = self
            .after
            .recordings()
            .iter()
            .filter_map(|(id, sample)| (before.get(id) != Some(sample)).then_some(sample));
        if !before.values().chain(changed).all(verified) {
            return Err(Error::new(
                Code::Disabled,
                "a reviewed recording is missing or changed",
            ));
        }
        // Session admission also checks newly acquired leases.
        server.call(owner, "doc.batch", &self.batch, now_ms)
    }
}
