//! The project in plain words, for language models: a page of text to read,
//! and edits that call things what the page calls them. A caller gives
//! names, steps and beats counted from 1, and values as a person writes
//! them; the code here finds the IDs and works out the rest, and each
//! answer says what was there and what is there now.

use alloc::format;
use alloc::string::{String, ToString};
use alloc::vec::Vec;

use confu_json::Value;
use confu_song::{Command, Project};

use crate::envelope::{MAX_BATCH, Params};
use crate::error::{Code, Error, join};

mod add;
mod arrange;
mod dress;
mod hits;
mod page;
mod place;
mod sound;
mod steps;
mod strip;
mod words;

pub(crate) use add::{add, names as addable};
pub(crate) use arrange::arrange;
pub(crate) use hits::{HITS, hits};
pub(crate) use page::look;
pub(crate) use place::copied;
pub(crate) use sound::{TURNS, sound};

/// An edit worked out: one undo step, and what it does in words.
pub(crate) struct Edit {
    pub(crate) commands: Vec<Command>,
    pub(crate) said: String,
}

/// Works an edit out from a method's params, on the project as it is.
pub(crate) type Make = fn(&Project, &[(String, Value)]) -> Result<Edit, Error>;

/// What an edit's method takes besides its own.
const REVISION: &str = "expectedRevision";

/// Works out each of the `changes` of `p` in turn with `make`, which reads
/// `keys`, on what the ones before it leave. The first that fails fails all.
fn each(
    project: &Project,
    p: &Params,
    keys: &[&str],
    make: impl Fn(&Project, &Params) -> Result<(Command, String), Error>,
) -> Result<Edit, Error> {
    let Some(Value::Array(changes)) = p.get("changes") else {
        return Err(Error::params("changes", "Give a list of `changes`."));
    };
    if changes.is_empty() || changes.len() > MAX_BATCH {
        let message = format!("give 1 to {MAX_BATCH} changes.");
        return Err(Error::params("changes", message));
    }
    let mut scratch = project.clone();
    let mut commands = Vec::new();
    let mut said = String::new();
    for (i, change) in changes.iter().enumerate() {
        let (command, words) = one(&mut scratch, change, keys, &make).map_err(|e| {
            let which = match changes.len() {
                1 => String::new(),
                _ => format!("Change {}: ", i + 1),
            };
            let e = kept(e);
            Error {
                message: format!("{which}{}", e.message),
                path: join(&format!("changes.{i}"), &e.path),
                ..e
            }
        })?;
        commands.push(command);
        if !said.is_empty() {
            said.push('\n');
        }
        said += &words;
    }
    Ok(Edit { commands, said })
}

/// `error`, saying that it left everything as it was.
fn kept(error: Error) -> Error {
    Error {
        message: format!("{} Nothing was changed.", error.sentence()),
        ..error
    }
}

fn one(
    scratch: &mut Project,
    change: &Value,
    keys: &[&str],
    make: impl Fn(&Project, &Params) -> Result<(Command, String), Error>,
) -> Result<(Command, String), Error> {
    let Value::Object(fields) = change else {
        return Err(Error::params("", "a change is an object."));
    };
    let made = make(scratch, &Params::new(fields, keys)?)?;
    (made.0.clone().admit(scratch)).map_err(|e| Error::project(e, ""))?;
    Ok(made)
}

/// The text a caller gave for `key`; a number counts as written, and yes
/// and no as `on` and `off`.
fn text(p: &Params, key: &str) -> Result<Option<String>, Error> {
    Ok(match p.get(key) {
        Some(Value::Number(n)) => Some(n.to_string()),
        Some(Value::Bool(yes)) => Some(if *yes { "on" } else { "off" }.to_string()),
        Some(Value::Null) => None,
        _ => p.string(key)?.map(ToString::to_string),
    })
}

/// `names` as the page shows them: of two alike the second is `Kick (2)`.
fn labels<'a>(names: impl Iterator<Item = &'a str>) -> Vec<String> {
    let mut seen: Vec<&str> = Vec::new();
    names
        .map(|name| {
            let before = seen.iter().filter(|n| n.eq_ignore_ascii_case(name)).count();
            seen.push(name);
            match before {
                0 => name.to_string(),
                n => format!("{name} ({})", n + 1),
            }
        })
        .collect()
}

/// Which of `labels` a caller means by `asked`, whatever its capitals; or
/// that there is no such `kind`, and which there are.
fn pick(kind: &str, labels: &[String], asked: &str) -> Result<usize, Error> {
    let asked = asked.trim().trim_matches(['"', '`', '\'']);
    let bare = |s: &str| {
        let s = s.to_lowercase();
        let s = s.strip_prefix("the ").unwrap_or(&s).to_string();
        s.strip_suffix(&format!(" {kind}"))
            .unwrap_or(&s)
            .to_string()
    };
    let same = |label: &&String| label.to_lowercase() == asked.to_lowercase();
    let near = |label: &&String| bare(label) == bare(asked);
    let found =
        (labels.iter().position(|l| same(&l))).or_else(|| labels.iter().position(|l| near(&l)));
    found.ok_or_else(|| {
        let message = format!(
            "There is no {kind} called {asked}. There are: {}.",
            labels.join(", ")
        );
        Error::new(Code::NotFound, message).at(kind)
    })
}

/// The names of `project`'s patterns, as the page shows them.
fn patterns(project: &Project) -> Vec<String> {
    labels(project.patterns().iter().map(|p| p.name.as_str()))
}

/// The names of `project`'s tracks, as the page shows them.
fn tracks(project: &Project) -> Vec<String> {
    labels(project.tracks().iter().map(|t| t.name.as_str()))
}
