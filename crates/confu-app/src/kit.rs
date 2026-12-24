//! A kit on the pads, with Chromatic on: a group in hand plays one of its
//! tracks a pad, and a kit track one of its drums or pieces, the first at
//! the lower left, as a drum kit lies.

use confu_modules::{kit, sampler};
use confu_session::Session;
use confu_song::{BlockId, Chain, PADS, Project, Track, TrackKind};
use confu_widgets::strings::Text;

use crate::chains;
use crate::pads::{COLUMNS, PAGE};
use crate::play::Modes;
use crate::strip::places;

/// The drum voices, by the note that selects each.
pub const DRUMS: [Text; 5] = [Text::Kick, Text::Snare, Text::Hat, Text::Open, Text::Clap];

/// What one pad plays.
pub struct Pad<'a> {
    /// The track it sounds on.
    pub track: &'a Track,
    /// Its note there.
    pub note: i32,
    /// What it says.
    pub name: String,
}

/// What the pads play.
pub struct Kit<'a> {
    /// This turn's, in order from the lower left; none for a pad without a
    /// sound.
    pads: Vec<Option<Pad<'a>>>,
    /// Which sixteen they are, and how many turns there are.
    pub turn: usize,
    pub turns: usize,
}

impl<'a> Kit<'a> {
    /// What the pads play, if they play a group or a kit track.
    pub fn of(session: &'a Session, modes: &Modes) -> Option<Self> {
        if !modes.chromatic {
            return None;
        }
        let project = session.project();
        let mut pads: Vec<_> = if let Some(strip) = group(session) {
            (places::members(project, strip))
                .map(|track| {
                    let name = track.name.clone();
                    Some(Pad {
                        track,
                        note: 0,
                        name,
                    })
                })
                .collect()
        } else {
            let id = session.selection().track()?;
            let track = (project.tracks().iter()).find(|t| t.seq == id)?;
            let names = names(project, track)?;
            (0..)
                .zip(names)
                .map(|(note, name)| {
                    Some(Pad {
                        track,
                        note,
                        name: name?,
                    })
                })
                .collect()
        };
        let turns = pads.len().div_ceil(PAGE).max(1);
        let turn = modes.kit.min(turns - 1);
        pads.drain(..turn * PAGE);
        pads.truncate(PAGE);
        Some(Self { pads, turn, turns })
    }

    /// What the `pad`th pad plays, counted from the top left.
    pub fn pad(&self, pad: usize) -> Option<&Pad<'a>> {
        self.pads.get(rise(pad))?.as_ref()
    }
}

/// The names of a kit `track`'s pads up to its last sound, none for a pad
/// that has none; none at all for another kind of track.
fn names(project: &Project, track: &Track) -> Option<Vec<Option<String>>> {
    let pads = 0..PADS as i32;
    let mut names: Vec<_> = pads.map(|pad| name(project, track, pad)).collect();
    let last = names.iter().rposition(Option::is_some);
    names.truncate(last.map_or(0, |last| last + 1));
    (track.kind == TrackKind::Kit).then_some(names)
}

/// The name of a kit `track`'s `pad`, if it has a sound.
pub fn name(project: &Project, track: &Track, pad: i32) -> Option<String> {
    let pad = usize::try_from(pad).ok()?;
    if track.kind != TrackKind::Kit || pad >= PADS {
        return None;
    }
    let module = project.block_descriptor(track.target).map(|d| d.id);
    if module == Some(kit::DESCRIPTOR.id) {
        return kit::PADS.get(pad).map(|drum| drum.name.to_owned());
    }
    if module != Some(sampler::DESCRIPTOR.id) {
        return DRUMS.get(pad).map(|drum| drum.name().to_owned());
    }
    let regions = &project.sounds()[&project.sound_of(track.target)?].regions;
    let own = regions.iter().find(|r| r.pad == Some(pad as u32));
    let region = own.or_else(|| regions.iter().find(|r| r.pad.is_none()))?;
    // Pieces of one recording are numbered, and recordings have names.
    let one = regions.windows(2).all(|r| r[0].recording == r[1].recording);
    let recording = project.recordings().get(&region.recording);
    let recording = recording.filter(|_| !one && own.is_some());
    Some(recording.map_or_else(|| (pad + 1).to_string(), |r| r.name.clone()))
}

/// Whether the pads can play what is in hand as a kit.
pub fn ready(session: &Session) -> bool {
    let kit =
        |id| (session.project().tracks().iter()).any(|t| t.seq == id && t.kind == TrackKind::Kit);
    group(session).is_some() || session.selection().track().is_some_and(kit)
}

/// The group in hand, whose tracks the pads can play.
pub fn group(session: &Session) -> Option<BlockId> {
    match chains::current(session)? {
        Chain::Group(strip) => Some(strip),
        _ => None,
    }
}

/// The `pad`th pad's place, counted from the top left, on keys that rise
/// from the lower left.
pub const fn rise(pad: usize) -> usize {
    (PAGE / COLUMNS - 1 - pad / COLUMNS) * COLUMNS + pad % COLUMNS
}
