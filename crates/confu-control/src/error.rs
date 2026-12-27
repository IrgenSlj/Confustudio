//! Refusals: a stable code, the retry class it implies, a message for
//! people, and where and why in detail.

use alloc::format;
use alloc::string::{String, ToString};
use alloc::vec;
use alloc::vec::Vec;

use confu_json::Value;
use confu_session::{Actor, SessionError};
use confu_song::ProjectError;

/// What a caller may do after an error.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum Retry {
    /// Nothing ran: sending the same request again is safe.
    Safe,
    /// The state is not what the caller assumed: read it before deciding.
    Inspect,
    /// The request is wrong: change it.
    Never,
}

impl Retry {
    /// The name on the wire.
    pub const fn name(self) -> &'static str {
        match self {
            Self::Safe => "safe",
            Self::Inspect => "inspect",
            Self::Never => "never",
        }
    }
}

/// Why a request was refused. Names are stable once shipped.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum Code {
    /// The line is not one JSON value, or breaks a framing rule.
    ParseError,
    /// The request or its reply exceeds a limit; `details.limit` says which.
    TooLarge,
    /// No such method.
    UnknownMethod,
    /// A missing, unknown or wrongly typed field; `path` points at it.
    InvalidParams,
    /// No such command in the registry.
    UnknownCommand,
    /// A value outside its range; `path` points at it.
    OutOfRange,
    /// A track, block, pattern, song, job or logged revision that does not
    /// exist.
    NotFound,
    /// The command exists but cannot run on the document as it is.
    Disabled,
    /// `expectedRevision` is not the current revision, which
    /// `details.currentRevision` gives.
    StaleRevision,
    /// The retry token belongs to another opening or its receipts have expired.
    StaleSession,
    /// This caller already used the key for a different request.
    RequestKeyMismatch,
    /// Another caller's gesture holds the target; `details.holder` names
    /// the holder.
    TargetHeld,
    /// A queue is full and nothing ran; `details.retryAfterMs` says when to
    /// try again.
    Busy,
    /// The connection has not said `session.hello` yet.
    Unauthenticated,
    /// The caller lacks a scope; `details.scope` names it.
    Forbidden,
}

impl Code {
    /// Every code.
    pub const ALL: [Self; 15] = [
        Self::ParseError,
        Self::TooLarge,
        Self::UnknownMethod,
        Self::InvalidParams,
        Self::UnknownCommand,
        Self::OutOfRange,
        Self::NotFound,
        Self::Disabled,
        Self::StaleRevision,
        Self::StaleSession,
        Self::RequestKeyMismatch,
        Self::TargetHeld,
        Self::Busy,
        Self::Unauthenticated,
        Self::Forbidden,
    ];

    /// The name on the wire.
    pub const fn name(self) -> &'static str {
        match self {
            Self::ParseError => "parse_error",
            Self::TooLarge => "too_large",
            Self::UnknownMethod => "unknown_method",
            Self::InvalidParams => "invalid_params",
            Self::UnknownCommand => "unknown_command",
            Self::OutOfRange => "out_of_range",
            Self::NotFound => "not_found",
            Self::Disabled => "disabled",
            Self::StaleRevision => "stale_revision",
            Self::StaleSession => "stale_session",
            Self::RequestKeyMismatch => "request_key_mismatch",
            Self::TargetHeld => "target_held",
            Self::Busy => "busy",
            Self::Unauthenticated => "unauthenticated",
            Self::Forbidden => "forbidden",
        }
    }

    /// What the caller may do next.
    pub const fn retry(self) -> Retry {
        match self {
            Self::Busy => Retry::Safe,
            Self::NotFound
            | Self::Disabled
            | Self::StaleRevision
            | Self::StaleSession
            | Self::TargetHeld => Retry::Inspect,
            Self::ParseError
            | Self::RequestKeyMismatch
            | Self::TooLarge
            | Self::UnknownMethod
            | Self::InvalidParams
            | Self::UnknownCommand
            | Self::OutOfRange
            | Self::Unauthenticated
            | Self::Forbidden => Retry::Never,
        }
    }
}

/// A refused request. Nothing changed.
#[derive(Clone, Debug, PartialEq)]
pub struct Error {
    /// Why.
    pub code: Code,
    /// Why, for people.
    pub message: String,
    /// The dotted path of the field at fault inside `params`; empty when the
    /// request as a whole is meant.
    pub path: String,
    /// More, by code: see [`Code`].
    pub details: Vec<(String, Value)>,
}

impl Error {
    /// An error with no path and no details.
    pub fn new(code: Code, message: impl Into<String>) -> Self {
        Self {
            code,
            message: message.into(),
            path: String::new(),
            details: Vec::new(),
        }
    }

    /// The same error, at `path`.
    pub fn at(mut self, path: impl Into<String>) -> Self {
        self.path = path.into();
        self
    }

    /// The same error with one more detail.
    pub fn detail(mut self, key: &str, value: impl Into<Value>) -> Self {
        self.details.push((key.to_string(), value.into()));
        self
    }

    /// `params` has a field it should not, or lacks or mistypes one.
    pub(crate) fn params(path: &str, message: impl Into<String>) -> Self {
        Self::new(Code::InvalidParams, message).at(path)
    }

    /// A command at `at` inside `params` was refused.
    pub(crate) fn project(e: ProjectError, at: &str) -> Self {
        match e {
            ProjectError::Json(m) => Self::new(Code::ParseError, m).at(at),
            ProjectError::Schema { path, message } => {
                Self::new(Code::InvalidParams, message).at(join(at, &path))
            }
            ProjectError::UnknownVersion(m) | ProjectError::Newer(m) => {
                Self::new(Code::InvalidParams, m).at(at)
            }
            ProjectError::NotFound(m) => Self::new(Code::NotFound, m).at(at),
            ProjectError::OutOfRange { path, message } => {
                Self::new(Code::OutOfRange, message).at(join(at, &path))
            }
            ProjectError::Invalid(m) => Self::new(Code::Disabled, m).at(at),
        }
    }

    /// The session refused a command at `at`; `name` names a caller as
    /// the change log does.
    pub(crate) fn session(e: SessionError, at: &str, name: impl Fn(Actor) -> String) -> Self {
        match e {
            SessionError::Stale { rev, .. } => Self::stale(rev),
            SessionError::Project(e) => Self::project(e, at),
            SessionError::Held { holder } => Self::new(
                Code::TargetHeld,
                "another caller's gesture holds this target: wait for it to end",
            )
            .at(at)
            .detail("holder", name(holder)),
            SessionError::Untargeted | SessionError::Retargeted => {
                Self::new(Code::InvalidParams, e.to_string()).at(at)
            }
            SessionError::ReadOnly => Self::new(Code::Disabled, e.to_string()).at(at),
        }
    }

    /// The caller's revision is not `rev`.
    pub(crate) fn stale(rev: u64) -> Self {
        Self::new(
            Code::StaleRevision,
            format!("the document is at revision {rev}: read it and decide again"),
        )
        .at("expectedRevision")
        .detail("currentRevision", rev as f64)
    }

    /// The message as a sentence that stands alone: one that names no field
    /// is told which it is about.
    pub(crate) fn sentence(&self) -> String {
        match (self.message.ends_with('.'), self.path.as_str()) {
            (true, _) => self.message.clone(),
            (false, "") => format!("{}.", self.message),
            (false, path) => format!("`{path}`: {}.", self.message),
        }
    }

    /// The error as the reply's `error` object.
    pub fn to_value(&self) -> Value {
        let mut fields = vec![
            ("code".to_string(), Value::from(self.code.name())),
            ("message".to_string(), Value::from(self.message.as_str())),
            ("retry".to_string(), Value::from(self.code.retry().name())),
        ];
        if !self.path.is_empty() {
            fields.push(("path".to_string(), Value::from(self.path.as_str())));
        }
        if !self.details.is_empty() {
            fields.push(("details".to_string(), Value::Object(self.details.clone())));
        }
        Value::Object(fields)
    }
}

impl core::fmt::Display for Error {
    fn fmt(&self, f: &mut core::fmt::Formatter<'_>) -> core::fmt::Result {
        match self.path.as_str() {
            "" => write!(f, "{}: {}", self.code.name(), self.message),
            path => write!(f, "{}: {path}: {}", self.code.name(), self.message),
        }
    }
}

/// Two dotted paths as one.
pub(crate) fn join(outer: &str, inner: &str) -> String {
    match (outer, inner) {
        (outer, "") => outer.to_string(),
        ("", inner) => inner.to_string(),
        (outer, inner) => format!("{outer}.{inner}"),
    }
}
