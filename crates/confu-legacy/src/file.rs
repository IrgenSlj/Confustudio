//! A song as a file (E1): the `.confu` container, a zip of stored entries.
//!
//! - `mimetype`, first, names the format where a reader can sniff it;
//! - `manifest.json` says what is inside without the song being read;
//! - `song.json` is the project as [`Project::to_json`] writes it.
//!
//! The same project is the same bytes: nothing in a file tells when or
//! where it was saved. A reader passes over entries and fields it does not
//! know. [`open`] also reads a song saved as plain JSON, in any format.

use alloc::string::{String, ToString};
use alloc::vec::Vec;
use core::fmt;

use confu_json::Value;
use confu_media::zip::{self, Archive, Writer};
use confu_song::{Project, ProjectError, VERSION};

/// What the first entry says.
pub const MIMETYPE: &str = "application/vnd.confustudio";
const MANIFEST: &str = "manifest.json";
const SONG: &str = "song.json";
/// The first bytes of every zip.
const ZIP: &[u8] = b"PK\x03\x04";

/// Why a file could not be written or opened.
#[derive(Clone, Debug, PartialEq, Eq)]
pub enum FileError {
    /// Neither a `.confu` file nor a song's JSON.
    NotASong,
    /// A `.confu` file of another kind.
    Kind(String),
    /// A `.confu` file without its song.
    Empty,
    /// The container is damaged.
    Zip(zip::Error),
    /// The song is.
    Song(ProjectError),
}

impl fmt::Display for FileError {
    fn fmt(&self, f: &mut fmt::Formatter<'_>) -> fmt::Result {
        match self {
            Self::NotASong => write!(f, "This is not a CONFUstudio song."),
            Self::Kind(kind) => write!(f, "This file holds a {kind}, not a song."),
            Self::Empty => write!(f, "The file has no song in it."),
            Self::Zip(why) => write!(f, "The file cannot be read: {why}."),
            Self::Song(why) => write!(f, "{why}"),
        }
    }
}

impl core::error::Error for FileError {}

/// `project` as a `.confu` file.
pub fn pack(project: &Project) -> Result<Vec<u8>, FileError> {
    let song = project.to_value();
    let same = |name: &str| song.get(name).cloned().unwrap_or(Value::Null);
    let first = &project.songs()[0];
    let manifest = Value::Object(
        [
            ("kind", Value::from("song")),
            ("formatVersion", same("version")),
            ("minReader", same("minReader")),
            ("app", Value::from(env!("CARGO_PKG_VERSION"))),
            ("title", Value::from(first.name.as_str())),
            ("tempo", Value::Number(first.tempo)),
        ]
        .map(|(name, value)| (name.to_string(), value))
        .into(),
    );
    let mut file = Writer::new();
    for (name, text) in [
        ("mimetype", MIMETYPE.to_string()),
        (MANIFEST, manifest.to_string()),
        (SONG, song.to_string()),
    ] {
        file.add(name, text.as_bytes()).map_err(FileError::Zip)?;
    }
    file.finish().map_err(FileError::Zip)
}

/// A song read from a file.
#[derive(Clone, Debug, PartialEq)]
pub struct Opened {
    /// The song.
    pub project: Project,
    /// A newer build saved it, for readers as old as this one too (C5). It is
    /// for reading only: a save would take it back a format.
    pub newer: bool,
}

/// The song in `bytes`: a `.confu` file, or its JSON in any format.
pub fn open(bytes: &[u8]) -> Result<Opened, FileError> {
    if !bytes.starts_with(ZIP) {
        return song(bytes);
    }
    let file = Archive::read(bytes).map_err(FileError::Zip)?;
    if file.get("mimetype") != Some(MIMETYPE.as_bytes()) {
        return Err(FileError::NotASong);
    }
    let manifest = json(file.get(MANIFEST).ok_or(FileError::NotASong)?)?;
    match manifest.get("kind") {
        Some(Value::String(kind)) if kind == "song" => {}
        Some(Value::String(kind)) => return Err(FileError::Kind(kind.clone())),
        _ => return Err(FileError::NotASong),
    }
    song(file.get(SONG).ok_or(FileError::Empty)?)
}

fn song(bytes: &[u8]) -> Result<Opened, FileError> {
    let saved = json(bytes)?;
    let Some(Value::Number(version)) = saved.get("version") else {
        return Err(FileError::NotASong);
    };
    let project = crate::migrate(&saved).and_then(|song| Project::from_value(&song));
    Ok(Opened {
        project: project.map_err(FileError::Song)?,
        newer: *version > f64::from(VERSION),
    })
}

fn json(bytes: &[u8]) -> Result<Value, FileError> {
    let text = core::str::from_utf8(bytes).map_err(|_| FileError::NotASong)?;
    confu_json::parse(text).map_err(|_| FileError::NotASong)
}
