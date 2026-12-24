//! A song as a file (E1): the `.confu` container, a zip of stored entries.
//!
//! - `mimetype`, first, names the format where a reader can sniff it;
//! - `manifest.json` says what is inside without the song being read;
//! - `song.json` is the project as [`Project::to_json`] writes it;
//! - `media/<digest>.flac`, or `.wav` where FLAC cannot hold it, is a
//!   recording the song plays, by the digest the song knows it by, exact to
//!   the bit.
//!
//! A track's file holds a song of that track alone ([`Project::alone`]), so
//! every format it was ever saved in opens as the song would.
//!
//! The same project is the same bytes: nothing in a file tells when or
//! where it was saved. A reader passes over entries and fields it does not
//! know. [`open`] also reads a song saved as plain JSON, in any format, and the first version's
//! track files.

use alloc::collections::BTreeSet;
use alloc::format;
use alloc::string::{String, ToString};
use alloc::vec::Vec;
use core::fmt;
use core::ops::Range;

use confu_assets::{Key, sha256};
use confu_json::Value;
use confu_media::recording;
use confu_media::zip::{self, Archive, Writer};
use confu_song::{Project, ProjectError, VERSION};

/// What the first entry says.
pub const MIMETYPE: &str = "application/vnd.confustudio";
const MANIFEST: &str = "manifest.json";
const SONG: &str = "song.json";
const MEDIA: &str = "media/";
/// How the first version marked a track's file.
const TRACK_V1: &str = "confustudio-track";
/// The first bytes of every zip.
const ZIP: &[u8] = b"PK\x03\x04";

/// What a file holds.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum Kind {
    /// A song, or several that share their patterns and sound.
    Song,
    /// A track with its instrument, pedals and settings.
    Track,
}

impl Kind {
    const ALL: [Self; 2] = [Self::Song, Self::Track];

    /// Its name in the manifest.
    const fn name(self) -> &'static str {
        match self {
            Self::Song => "song",
            Self::Track => "track",
        }
    }
}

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
    /// A recording cannot go into the file.
    Sound(&'static str),
}

impl fmt::Display for FileError {
    fn fmt(&self, f: &mut fmt::Formatter<'_>) -> fmt::Result {
        match self {
            Self::NotASong => write!(f, "This is not a CONFUstudio song or track."),
            Self::Kind(kind) => write!(f, "This file holds a {kind}, not a song or a track."),
            Self::Empty => write!(f, "The file has no song in it."),
            Self::Zip(why) => write!(f, "The file cannot be read: {why}."),
            Self::Song(why) => write!(f, "{why}"),
            Self::Sound(why) => write!(f, "A recording cannot be saved: {why}"),
        }
    }
}

impl core::error::Error for FileError {}

/// `project` as a `.confu` file without its recordings; for a track, the
/// song of it alone.
pub fn pack(kind: Kind, project: &Project) -> Result<Vec<u8>, FileError> {
    Packer::new(kind, project)?.finish()
}

/// A `.confu` file being written: the song first, then each recording.
#[derive(Debug)]
pub struct Packer(Writer);

impl Packer {
    /// The file of `project`; for a track, the song of it alone.
    pub fn new(kind: Kind, project: &Project) -> Result<Self, FileError> {
        begin(kind, project).map(Self)
    }

    /// Adds a recording, once, from its canonical PCM.
    pub fn sound(&mut self, pcm: &[u8]) -> Result<(), FileError> {
        let (ending, file) = recording::pack(pcm).map_err(FileError::Sound)?;
        self.media(&sha256::hex(pcm), ending, &file)
    }

    /// Adds a recording, once, from the file it was packed as: the one of
    /// PCM with the digest `key`, which is not checked here.
    pub fn packed(&mut self, key: &Key, file: &[u8]) -> Result<(), FileError> {
        let digest: String = key.iter().map(|byte| format!("{byte:02x}")).collect();
        self.media(&digest, recording::ending(file), file)
    }

    fn media(&mut self, digest: &str, ending: &str, file: &[u8]) -> Result<(), FileError> {
        let name = format!("{MEDIA}{digest}.{ending}");
        self.0.add(&name, file).map_err(FileError::Zip)
    }

    /// The file's bytes since the last call, so that a long one is never
    /// whole in memory.
    pub fn take(&mut self) -> Vec<u8> {
        self.0.take()
    }

    /// The file, or what of it was not yet taken.
    pub fn finish(self) -> Result<Vec<u8>, FileError> {
        self.0.finish().map_err(FileError::Zip)
    }
}

/// A recording in a file, still packed.
#[derive(Clone, Debug, PartialEq, Eq)]
pub struct Packed {
    /// The digest the song knows it by.
    pub key: Key,
    /// Where it lies in the file.
    at: Range<usize>,
}

impl Packed {
    /// Its canonical PCM, out of the file `bytes` it was found in; none when
    /// it is not what its digest says.
    pub fn open(&self, bytes: &[u8]) -> Option<Vec<u8>> {
        let pcm = recording::unpack(self.file(bytes)?).ok()?;
        (sha256::digest(&pcm) == self.key).then_some(pcm)
    }

    /// It as it is packed in the file `bytes`, whatever that holds.
    pub fn file<'a>(&self, bytes: &'a [u8]) -> Option<&'a [u8]> {
        bytes.get(self.at.clone())
    }
}

/// The recordings `project` names that `bytes`, the file it came in, holds.
/// A song opens without them too, and is silent there.
pub fn sounds(bytes: &[u8], project: &Project) -> Vec<Packed> {
    let Ok(file) = Archive::read(bytes) else {
        return Vec::new();
    };
    let hashes: BTreeSet<&str> = (project.recordings().values())
        .map(|r| r.hash.as_str())
        .collect();
    (hashes.into_iter())
        .filter_map(|hash| {
            let data = (["flac", "wav"].iter())
                .find_map(|ending| file.get(&format!("{MEDIA}{hash}.{ending}")))?;
            let start = data.as_ptr().addr() - bytes.as_ptr().addr();
            Some(Packed {
                key: confu_assets::parse_key(hash)?,
                at: start..start + data.len(),
            })
        })
        .collect()
}

/// A file with all but its recordings.
fn begin(kind: Kind, project: &Project) -> Result<Writer, FileError> {
    let song = project.to_value();
    let same = |name: &str| song.get(name).cloned().unwrap_or(Value::Null);
    let first = &project.songs()[0];
    let title = match kind {
        Kind::Song => &first.name,
        Kind::Track => &project.tracks()[0].name,
    };
    let manifest = Value::Object(
        [
            ("kind", Value::from(kind.name())),
            ("formatVersion", same("version")),
            ("minReader", same("minReader")),
            ("app", Value::from(env!("CARGO_PKG_VERSION"))),
            ("title", Value::from(title.as_str())),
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
    Ok(file)
}

/// What a file held.
#[derive(Clone, Debug, PartialEq)]
pub struct Opened {
    /// Whether it is a song or a track.
    pub kind: Kind,
    /// The song, or the song of the track alone.
    pub project: Project,
    /// A newer build saved it, for readers as old as this one too (C5). It is
    /// for reading only: a save would take it back a format.
    pub newer: bool,
}

/// The song or track in `bytes`: a `.confu` file, or its JSON in any format.
pub fn open(bytes: &[u8]) -> Result<Opened, FileError> {
    if !bytes.starts_with(ZIP) {
        let saved = json(bytes)?;
        return match saved.get("format") {
            Some(Value::String(format)) if format == TRACK_V1 => {
                song(Kind::Track, &track_v1(&saved).ok_or(FileError::NotASong)?)
            }
            _ => song(Kind::Song, &saved),
        };
    }
    let file = Archive::read(bytes).map_err(FileError::Zip)?;
    if file.get("mimetype") != Some(MIMETYPE.as_bytes()) {
        return Err(FileError::NotASong);
    }
    let manifest = json(file.get(MANIFEST).ok_or(FileError::NotASong)?)?;
    let Some(Value::String(name)) = manifest.get("kind") else {
        return Err(FileError::NotASong);
    };
    let kind = (Kind::ALL.into_iter())
        .find(|kind| kind.name() == name)
        .ok_or_else(|| FileError::Kind(name.clone()))?;
    song(kind, &json(file.get(SONG).ok_or(FileError::Empty)?)?)
}

fn song(kind: Kind, saved: &Value) -> Result<Opened, FileError> {
    let Some(Value::Number(version)) = saved.get("version") else {
        return Err(FileError::NotASong);
    };
    let project = crate::migrate(saved).and_then(|song| Project::from_value(&song));
    Ok(Opened {
        kind,
        project: project.map_err(FileError::Song)?,
        newer: *version > f64::from(VERSION),
    })
}

fn json(bytes: &[u8]) -> Result<Value, FileError> {
    let text = core::str::from_utf8(bytes).map_err(|_| FileError::NotASong)?;
    confu_json::parse(text).map_err(|_| FileError::NotASong)
}

/// A track file of the first version as a song of its last format: the
/// factory song with that track alone. None for one that makes no sense;
/// settings the instrument does not have are dropped, the rest brought into
/// their range, as that version did.
fn track_v1(file: &Value) -> Option<Value> {
    let Some(Value::String(module)) = file.get("module") else {
        return None;
    };
    let design = confu_song::descriptor(module)?;
    let machine = file.get("machine")?;
    let drum = machine.get("kind") == Some(&Value::from("drum"));
    if drum != (design.id == "confu.drums") {
        return None;
    }
    let mut song = confu_json::parse(crate::migrate::FACTORY_V17).ok()?;
    let Some(Value::Array(lanes)) = song.get("tracks") else {
        return None;
    };
    let mut lane = (lanes.iter())
        .find(|lane| lane.get("kind") == machine.get("kind"))?
        .clone();
    let Some(Value::Number(id)) = lane.get("instrument").cloned() else {
        return None;
    };
    for key in ["note", "root", "rows", "gate"] {
        if let Some(value) = machine.get(key) {
            set(&mut lane, key, value.clone())?;
        }
    }
    set(&mut lane, "name", file.get("name")?.clone())?;
    let instrument = [
        ("id", Value::Number(id)),
        ("module", Value::from(design.id)),
    ];
    let voice = [
        ("channel", Value::Number(0.0)),
        ("instrument", object(instrument)),
        ("effects", Value::Array(Vec::new())),
    ];
    let mut routing = song.get("routing")?.clone();
    set(&mut routing, "voices", Value::Array([object(voice)].into()))?;
    set(&mut song, "routing", routing)?;
    set(&mut song, "tracks", Value::Array([lane].into()))?;
    let sound = match file.get("params") {
        Some(Value::Object(values)) => (values.iter())
            .filter_map(|(id, value)| {
                let param = design.params.iter().find(|p| p.id == id)?;
                let Value::Number(value) = value else {
                    return None;
                };
                let value = value.clamp(param.min.into(), param.max.into());
                Some((id.clone(), Value::Number(value)))
            })
            .collect(),
        _ => Vec::new(),
    };
    let sound = [(id.to_string(), Value::Object(sound))];
    set(&mut song, "params", Value::Object(sound.into()))?;
    Some(song)
}

fn object<const N: usize>(fields: [(&str, Value); N]) -> Value {
    Value::Object(fields.map(|(k, v)| (k.to_string(), v)).into())
}

/// Puts `value` in the field `key` that `of`, an object, has.
fn set(of: &mut Value, key: &str, value: Value) -> Option<()> {
    let Value::Object(fields) = of else {
        return None;
    };
    fields.iter_mut().find(|(k, _)| k == key)?.1 = value;
    Some(())
}
