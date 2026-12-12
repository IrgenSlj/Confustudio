use alloc::string::String;
use core::fmt;

/// Why a document could not be read or a command could not be applied.
#[derive(Clone, Debug, PartialEq, Eq)]
pub enum ProjectError {
    /// The text is not JSON.
    Json(String),
    /// The JSON is not a song: what is wrong, and where (a dotted path).
    Schema {
        /// Where, e.g. `tracks.2.patterns.0.15.ratchet`.
        path: String,
        /// What is wrong there.
        message: String,
    },
    /// A `version` this build does not know.
    UnknownVersion(String),
    /// A command addressed something that does not exist, or carried a value
    /// outside its range. The song is unchanged.
    Invalid(String),
}

impl fmt::Display for ProjectError {
    fn fmt(&self, f: &mut fmt::Formatter<'_>) -> fmt::Result {
        match self {
            Self::Json(m) => write!(f, "{m}"),
            Self::Schema { path, message } => write!(f, "song: {path}: {message}"),
            Self::UnknownVersion(v) => write!(f, "song: unknown version {v}"),
            Self::Invalid(m) => write!(f, "command: {m}"),
        }
    }
}

impl core::error::Error for ProjectError {}
