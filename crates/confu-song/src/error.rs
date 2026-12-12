use alloc::string::String;
use core::fmt;

/// Why a document could not be read or a command could not be applied. A
/// refused command leaves the project unchanged.
#[derive(Clone, Debug, PartialEq, Eq)]
pub enum ProjectError {
    /// The text is not JSON.
    Json(String),
    /// The JSON is not a project or a command: what is wrong, and where (a
    /// dotted path).
    Schema {
        /// Where, e.g. `patterns.0.tracks.0.steps.15.ratchet`.
        path: String,
        /// What is wrong there.
        message: String,
    },
    /// A `version` this build does not know.
    UnknownVersion(String),
    /// A song a newer build saved, which only a reader of this format
    /// (its `minReader`) or newer reads.
    Newer(String),
    /// A command named a track, block, pattern, song or place that the
    /// project does not have.
    NotFound(String),
    /// A command carried a value outside its range: where (a dotted path,
    /// empty when the command as a whole is meant) and why.
    OutOfRange {
        /// Where, e.g. `steps.3.velocity`.
        path: String,
        /// The value and its range.
        message: String,
    },
    /// A command that cannot run on the project as it is, e.g. removing its
    /// last pattern.
    Invalid(String),
}

impl fmt::Display for ProjectError {
    fn fmt(&self, f: &mut fmt::Formatter<'_>) -> fmt::Result {
        match self {
            Self::Json(m) => write!(f, "{m}"),
            Self::Schema { path, message } => write!(f, "song: {path}: {message}"),
            Self::UnknownVersion(v) => write!(f, "song: unknown version {v}"),
            Self::Newer(v) => write!(f, "song: saved by a newer version; needs format {v}"),
            Self::NotFound(m) | Self::Invalid(m) => write!(f, "command: {m}"),
            Self::OutOfRange { path, message } if path.is_empty() => {
                write!(f, "command: {message}")
            }
            Self::OutOfRange { path, message } => write!(f, "command: {path}: {message}"),
        }
    }
}

impl core::error::Error for ProjectError {}
