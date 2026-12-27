//! Presentation choices for one MCP host. Authorization stays in the dispatcher.

use alloc::vec;
use alloc::vec::Vec;
use confu_json::Value;
use confu_song::Project;

use super::{TOOLS, object};
use crate::{Caller, Code, Error, Scopes, Server};

/// How much help to include with the same operations.
#[derive(Clone, Copy, Debug, Default, PartialEq, Eq)]
pub enum Profile {
    /// Short catalog and structured answers.
    #[default]
    Compact,
    /// Full catalog, examples and next actions.
    Guided,
}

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
}

type Missing<'a> = dyn Fn(&Project) -> Vec<u32> + 'a;

/// Host facts for one stdio process. No client input can set these.
#[derive(Default)]
pub struct Adapter<'a> {
    /// Guidance chosen at launch.
    pub profile: Profile,
    /// Successful edits are saved before acknowledgement.
    pub persistence: Persistence,
    /// Recording IDs absent from the host, or unknown if no lookup is set.
    pub missing: Option<&'a Missing<'a>>,
}

impl Adapter<'_> {
    pub(super) fn access(&self, server: &Server, caller: &Caller) -> Value {
        let grants = caller.scopes;
        let unavailable = TOOLS
            .iter()
            .filter(|t| {
                !grants.contains(t.required())
                    || (self.persistence == Persistence::Text && t.name == "import")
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
                "profile",
                Value::from(match self.profile {
                    Profile::Compact => "compact",
                    Profile::Guided => "guided",
                }),
            ),
            (
                "grants",
                Value::Array(grants.names().into_iter().map(Value::from).collect()),
            ),
            ("unavailable", Value::Array(unavailable)),
            (
                "persistence",
                Value::from(if self.persistence == Persistence::Memory {
                    "memory"
                } else {
                    "song"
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

impl Profile {
    pub(super) fn instructions(self) -> &'static str {
        match self {
            Self::Compact => {
                "Start with outline for IDs, revision and access. Use find with tool for full help. Preview edits before applying. Reinspect on conflicts."
            }
            Self::Guided => {
                "Start with outline. Check access, missing recordings and revision. \
                 Use inspect for exact values, find for commands or tool help, controls for units \
                 and moves for automation. Preview a hit with propose using the observed revision \
                 and one-based bar and sixteenth. Ask which occurrence when a pattern repeats. \
                 After approval, pass the returned batch unchanged to apply. Undo takes back the \
                 latest edit. Analyze measures audio. Render writes a pattern, export the arrangement. \
                 Import reads a WAV and load assigns it to a track. Use relative file paths."
            }
        }
    }

    pub(super) fn guidance(
        self,
        name: &str,
        outcome: &Result<Value, Error>,
        grants: Scopes,
    ) -> Option<&'static str> {
        if self == Self::Compact {
            return None;
        }
        let value = match outcome {
            Err(e) => {
                return Some(match e.code {
                    Code::StaleRevision | Code::StaleSession => {
                        "Read outline again and resolve the target at the new revision. Do not replay an old decision."
                    }
                    Code::Forbidden => {
                        "This action is outside the current grants. Stop and ask the owner."
                    }
                    Code::RequestKeyMismatch => {
                        "Inspect the song before deciding whether a new edit is needed."
                    }
                    _ if e.details.iter().any(|(k, _)| k == "choices" || k == "rows") => {
                        "Ask which listed target the artist means before continuing."
                    }
                    _ => {
                        "Check the reported field against the tool help from find before continuing."
                    }
                });
            }
            Ok(value) => value,
        };
        if value.get("truncated") == Some(&Value::Bool(true)) {
            return Some(
                "This preview is incomplete. Narrow the request before applying anything.",
            );
        }
        match name {
            "outline" | "inspect"
                if value
                    .get("access")
                    .and_then(|a| a.get("missingRecordings"))
                    .and_then(Value::as_array)
                    .is_some_and(|ids| !ids.is_empty()) =>
            {
                Some(
                    "Some recordings are absent. Identify the missing IDs before trusting a render or analysis.",
                )
            }
            "outline" => {
                Some("Use stable IDs from the song. Inspect any target whose choice is unclear.")
            }
            "propose" if value.get("changed") == Some(&Value::Bool(false)) => {
                Some("The song already has this value. No edit is needed.")
            }
            "propose" if !grants.contains(Scopes::EDIT) => {
                Some("Preview only. Present the proposed changes to the owner.")
            }
            "propose" if value.get("batch").is_some() => Some(
                "Check the hit before and after. Once approved, use batch as the arguments to apply.",
            ),
            "propose" => Some(
                "Review the paths and obtain approval before applying these commands at this revision.",
            ),
            "apply" | "load" | "preset" | "undo" => {
                Some("Inspect the changed values at the returned revision before the next edit.")
            }
            _ => None,
        }
    }
}
