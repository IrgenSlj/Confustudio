//! `doc.load`: a recording on a track, over its keys or in pads.

use alloc::string::ToString;
use alloc::vec;
use alloc::vec::Vec;

use confu_json::Value;
use confu_song::{BlockId, Command, PADS, Place, Project, SampleRef};

use crate::envelope::Params;
use crate::error::{Code, Error};
use crate::server::object;

/// What `doc.load` takes.
pub(crate) const FIELDS: [&str; 5] = ["expectedRevision", "track", "recording", "pad", "starts"];

/// The track the call names and the command that loads it.
pub(crate) fn command(project: &Project, p: &Params) -> Result<(BlockId, Command), Error> {
    let track = Params::need("track", p.integer("track", u64::from(u32::MAX))?)? as u32;
    let recording = recording(project, Params::need("recording", p.get("recording"))?)?;
    let pad = p.integer("pad", PADS as u64 - 1)?.map(|pad| pad as u32);
    let starts = p.get("starts").map(starts).transpose()?;
    let place = match (pad, &starts) {
        (None, None) => Place::Keys,
        (Some(pad), None) => Place::Pad(pad),
        (None, Some(starts)) => Place::Cuts(starts),
        (Some(_), Some(_)) => return Err(Error::params("", "give `pad` or `starts`, not both")),
    };
    match project.sampled(track, recording, place) {
        Ok(command) => Ok((track, command)),
        Err(why) => Err(Error::params("", &why)),
    }
}

/// A recording the song has, by its number, or one as `import` gave it.
fn recording(project: &Project, value: &Value) -> Result<SampleRef, Error> {
    let wrong = || Error::params("recording", "a recording's number, or what `import` gave");
    if let Some(id) = value.as_f64() {
        let has = project.recordings().iter().find(|r| f64::from(*r.0) == id);
        let has = has.map(|(_, recording)| recording.clone());
        return has.ok_or_else(|| Error::new(Code::NotFound, "no such recording").at("recording"));
    }
    let Value::Object(fields) = value else {
        return Err(wrong());
    };
    let p = Params::new(fields, &["hash", "name", "bytes"]).map_err(|_| wrong())?;
    let text = |key| p.string(key).ok().flatten().map(ToString::to_string);
    let bytes = p.integer("bytes", u64::from(u32::MAX)).ok().flatten();
    Ok(SampleRef {
        hash: text("hash").ok_or_else(wrong)?,
        name: text("name").ok_or_else(wrong)?,
        bytes: bytes.ok_or_else(wrong)? as usize,
    })
}

fn starts(value: &Value) -> Result<Vec<u32>, Error> {
    let whole = |n: &f64| n.fract() == 0.0 && (0.0..=f64::from(u32::MAX)).contains(n);
    let Value::Array(items) = value else {
        return Err(Error::params("starts", "a list of frames"));
    };
    (items.iter().map(|v| v.as_f64().filter(whole)))
        .map(|n| n.map(|n| n as u32))
        .collect::<Option<_>>()
        .ok_or_else(|| Error::params("starts", "a list of frames"))
}

/// What `track` plays now: its `block`, its `sound`, and each pad's `start`
/// and `recording`.
pub fn loaded(project: &Project, track: BlockId) -> Vec<(&'static str, Value)> {
    let number = |n: u32| Value::from(f64::from(n));
    let Some(track) = project.tracks().iter().find(|t| t.seq == track) else {
        return Vec::new();
    };
    let Some(sound) = project.sound_of(track.target) else {
        return Vec::new();
    };
    let regions = project.sounds()[&sound].regions.iter();
    let pads = regions.filter_map(|r| {
        Some(object(vec![
            ("pad", number(r.pad?)),
            ("start", number(r.start)),
            ("recording", number(r.recording)),
        ]))
    });
    vec![
        ("block", number(track.target)),
        ("sound", number(sound)),
        ("pads", Value::Array(pads.collect())),
    ]
}
