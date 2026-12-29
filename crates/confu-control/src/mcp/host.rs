//! What one MCP host knows and the project does not: where edits are saved
//! and which recordings it lacks. Grants stay with the dispatcher.

use alloc::vec;
use alloc::vec::Vec;
use confu_json::Value;
use confu_song::Project;

use super::{Page, object};
use crate::tools::{Set, TOOLS};
use crate::{Caller, Server};

/// Where a successful edit is saved.
#[derive(Clone, Copy, Default, PartialEq, Eq)]
pub enum Persistence {
    /// Edits last until the host exits.
    #[default]
    Memory,
    /// Song with packed media.
    Song,
    /// A text project cannot persist imported recordings.
    Text,
    /// The window that has the song open keeps it.
    Window,
}

type Missing<'a> = dyn Fn(&Project) -> Vec<u32> + 'a;

/// Host facts for one stdio process. No client input can set these.
#[derive(Default)]
pub struct Adapter<'a> {
    /// Successful edits are saved before acknowledgement.
    pub persistence: Persistence,
    /// Recording IDs absent from the host, or unknown if no lookup is set.
    pub missing: Option<&'a Missing<'a>>,
    /// The tools the client gets.
    pub tools: Set,
    /// The window that has the song open, if the project is not this host's.
    pub page: Option<&'a dyn Page>,
}

impl Adapter<'_> {
    pub(super) fn access(&self, server: &Server, caller: &Caller) -> Value {
        let grants = caller.scopes;
        let unavailable = TOOLS
            .iter()
            .filter(|t| {
                !grants.contains(t.required())
                    || (self.persistence == Persistence::Text && t.name == "import")
                    || (self.page.is_some() && matches!(t.name, "import" | "load"))
            })
            .map(|t| Value::from(t.name))
            .collect();
        let missing = self.missing.map_or(Value::Null, |check| {
            Value::Array(
                check(server.session().project())
                    .into_iter()
                    .map(|n| Value::from(f64::from(n)))
                    .collect(),
            )
        });
        object(vec![
            (
                "grants",
                Value::Array(grants.names().into_iter().map(Value::from).collect()),
            ),
            ("unavailable", Value::Array(unavailable)),
            (
                "persistence",
                Value::from(match self.persistence {
                    Persistence::Memory => "memory",
                    Persistence::Song | Persistence::Text => "song",
                    Persistence::Window => "window",
                }),
            ),
            (
                "output",
                Value::from(if grants.contains(crate::server::required("export")) {
                    "root"
                } else {
                    "none"
                }),
            ),
            ("missingRecordings", missing),
        ])
    }
}
