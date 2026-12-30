//! Who is calling and what it may do. A caller never widens its own scopes:
//! the transport sets them when it opens the connection.

use alloc::format;
use alloc::string::String;
use alloc::vec::Vec;

use confu_session::Actor;

use crate::{Code, Error};

/// A set of scopes.
#[derive(Clone, Copy, Debug, Default, PartialEq, Eq)]
pub struct Scopes(u8);

impl Scopes {
    /// Nothing.
    pub const NONE: Self = Self(0);
    /// Read the document, the registry and the log.
    pub const READ: Self = Self(1);
    /// Change the document.
    pub const EDIT: Self = Self(1 << 1);
    /// Start, read and cancel jobs.
    pub const RENDER: Self = Self(1 << 2);
    /// Write files inside the root the transport was given.
    pub const FILES_WRITE: Self = Self(1 << 3);
    /// Read sample files inside that root.
    pub const ASSETS_IMPORT: Self = Self(1 << 4);
    /// Every scope.
    pub const ALL: Self = Self(0b1_1111);

    const NAMES: [(Self, &'static str); 5] = [
        (Self::READ, "read"),
        (Self::EDIT, "edit"),
        (Self::RENDER, "render"),
        (Self::FILES_WRITE, "files.write"),
        (Self::ASSETS_IMPORT, "assets.import"),
    ];

    /// Whether every scope in `other` is in this set.
    pub const fn contains(self, other: Self) -> bool {
        self.0 & other.0 == other.0
    }

    /// Both sets.
    pub const fn with(self, other: Self) -> Self {
        Self(self.0 | other.0)
    }

    /// The name of the first scope of `need` this set lacks.
    pub fn missing(self, need: Self) -> Option<&'static str> {
        Self::NAMES
            .iter()
            .find(|(scope, _)| need.contains(*scope) && !self.contains(*scope))
            .map(|(_, name)| *name)
    }

    /// The scopes' names, in a fixed order.
    pub fn names(self) -> Vec<&'static str> {
        Self::NAMES
            .iter()
            .filter(|(scope, _)| self.contains(*scope))
            .map(|(_, name)| *name)
            .collect()
    }

    /// Scopes named in a comma-separated list, e.g. `read,edit`.
    pub fn parse(list: &str) -> Result<Self, String> {
        list.split(',')
            .map(str::trim)
            .filter(|name| !name.is_empty())
            .try_fold(Self::NONE, |set, name| {
                Self::NAMES
                    .iter()
                    .find(|(_, n)| *n == name)
                    .map(|(scope, _)| set.with(*scope))
                    .ok_or_else(|| {
                        format!(
                            "unknown scope `{name}`: read, edit, render, files.write or \
                             assets.import"
                        )
                    })
            })
    }
}

/// A caller: whom its changes are logged as, and what it may do.
#[derive(Clone, Debug, PartialEq)]
pub struct Caller {
    /// Whose changes these are, in the session's log.
    pub actor: Actor,
    /// Its name in `doc.log`, e.g. `mcp`, or the one it gave in
    /// `session.hello`.
    pub name: String,
    /// What it may do.
    pub scopes: Scopes,
}

impl Caller {
    /// Refuses `method` to a caller that lacks one of the scopes it `needs`.
    pub(crate) fn may(&self, method: &str, needs: Scopes) -> Result<(), Error> {
        match self.scopes.missing(needs) {
            None => Ok(()),
            Some(scope) => {
                let message = format!(
                    "`{method}` needs the `{scope}` scope. Only the person can give it, with \
                     `--grant` where this was started."
                );
                Err(Error::new(Code::Forbidden, message).detail("scope", scope))
            }
        }
    }
}
