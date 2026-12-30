//! Edits of the sequencer's lanes and the voices they play.

use alloc::format;
use alloc::vec::Vec;

use super::params::{copy_channel, copy_params, forget_channel, forget_params};
use super::{TopologyEdit, invalid, not_found};
use crate::machine::MIDI_OUT;
use crate::modulators::Modulator;
use crate::project::{Project, Sequence, Step, Track, TrackKind, registered};
use crate::{Block, BlockId, ProjectError, Topology, Voice};

type Done = Result<(), ProjectError>;

/// Where a track stands among the lanes.
pub(super) fn lane_at(project: &Project, track: BlockId) -> Result<usize, ProjectError> {
    (project.tracks.iter().position(|lane| lane.seq == track))
        .ok_or_else(|| not_found(format!("no track {track}")))
}

pub(super) fn voice_mut(project: &mut Project, id: BlockId) -> Result<&mut Voice, ProjectError> {
    (project.topology.voices.iter_mut())
        .find(|voice| voice.instrument.id == id)
        .ok_or_else(|| not_found(format!("no instrument block {id}")))
}

/// Rewrites every step of a track. A pattern where none is set is left alone,
/// and so is not copied.
fn rewrite(project: &mut Project, track: BlockId, mut f: impl FnMut(&mut Step)) {
    for sequence in (project.patterns.iter_mut()).filter_map(|p| p.tracks.get_mut(&track)) {
        if !sequence.steps.is_empty() {
            sequence.steps.iter_mut().flatten().for_each(&mut f);
        }
    }
}

/// The pad of `confu.kit` for each voice of `confu.drums`, and back: a pad
/// without a voice of its own gets the nearest.
const PADS: [u8; 5] = [0, 2, 4, 6, 3];
const VOICES: [u8; 16] = [0, 0, 1, 4, 2, 2, 3, 1, 0, 0, 0, 2, 3, 3, 1, 2];

/// The MIDI key each pad of `confu.kit` has on most gear, as General MIDI
/// lays drums out.
const KEYS: [u8; 16] = [
    36, 35, 38, 39, 42, 44, 46, 37, 45, 47, 50, 56, 49, 51, 75, 70,
];

/// The number of the drum `note` of the machine `from` on the machine `to`:
/// a MIDI out's drum is its key.
fn same_drum(note: u32, from: &str, to: &str) -> u32 {
    let of = |numbers: &[u8], note: u32| numbers.get(note as usize).map_or(note, |&n| n.into());
    match (from, to) {
        ("confu.drums", "confu.kit") => of(&PADS, note),
        ("confu.kit", "confu.drums") => of(&VOICES, note),
        ("confu.kit", MIDI_OUT) => of(&KEYS, note),
        ("confu.drums", MIDI_OUT) => of(&KEYS, of(&PADS, note)),
        (MIDI_OUT, "confu.kit" | "confu.drums") => {
            let pad = KEYS.iter().position(|&key| u32::from(key) == note);
            let pad = pad.unwrap_or(0) as u32;
            if to == "confu.kit" {
                pad
            } else {
                of(&VOICES, pad)
            }
        }
        _ => note,
    }
}

pub(super) fn replace_instrument(
    project: &mut Project,
    block: BlockId,
    module: &'static str,
) -> Done {
    let voice = voice_mut(project, block)?;
    if voice.instrument.module == module {
        return Ok(());
    }
    if registered(module).is_none() {
        return Err(not_found(format!("unknown module {module}")));
    }
    let was = core::mem::replace(&mut voice.instrument.module, module);
    forget_params(project, block);
    let mut played = Vec::new();
    for track in project.tracks.iter_mut().filter(|t| t.target == block) {
        track.target_type = module;
        track.stick = None;
        if let TrackKind::Drum { note } = &mut track.kind {
            *note = same_drum(*note, was, module);
        }
        played.push(track.seq);
    }
    // Locks address the old instrument's params.
    for sequence in (project.patterns.iter_mut())
        .flat_map(|p| p.tracks.iter_mut())
        .filter(|(track, _)| played.contains(track))
        .map(|(_, sequence)| sequence)
    {
        // Only steps with locks are rewritten (and so copied).
        if sequence.steps.iter().flatten().any(|s| !s.locks.is_empty()) {
            for step in sequence.steps.iter_mut().flatten() {
                step.locks.clear();
            }
        }
    }
    Ok(())
}

/// The module that plays a lane as another kind, and the note its steps then carry.
fn machine_of(kind: &TrackKind, lane: &Track) -> (&'static str, Option<i32>) {
    // A drum's steps find their own pad on a kit of its sounds.
    let pad = match &lane.kind {
        TrackKind::Drum { note } => *note as i32,
        _ => 0,
    };
    match kind {
        // Another drum of what it plays: the lane keeps its kit.
        TrackKind::Drum { .. } if matches!(lane.kind, TrackKind::Drum { .. }) => {
            (lane.target_type, None)
        }
        TrackKind::Drum { .. } => ("confu.drums", None),
        TrackKind::Melodic { .. } => ("confu.synth", Some(0)),
        TrackKind::Kit => match lane.target_type {
            own @ ("confu.sampler" | "confu.drums") => (own, Some(pad)),
            _ => ("confu.kit", Some(pad)),
        },
    }
}

/// A drum has one pitch: no chord, and of hits that fall together the hardest.
fn as_drum(step: &mut Step) {
    confu_json::few::sort_few_by(&mut step.hits, |a, b| {
        let harder = b.velocity.total_cmp(&a.velocity);
        a.time.total_cmp(&b.time).then(harder).is_gt()
    });
    step.hits.dedup_by(|a, b| a.time.total_cmp(&b.time).is_eq());
    step.hits.iter_mut().for_each(|hit| hit.note = 0);
}

pub(super) fn replace_machine(project: &mut Project, track: BlockId, kind: &TrackKind) -> Done {
    let i = lane_at(project, track)?;
    let lane = &project.tracks[i];
    let block = lane.target;
    let (module, note) = machine_of(kind, lane);
    let drum = matches!(kind, TrackKind::Drum { .. });
    let was_drum = matches!(lane.kind, TrackKind::Drum { .. });
    if lane.target_type != module {
        if project.tracks.iter().filter(|t| t.target == block).count() > 1 {
            return Err(invalid("the track shares its instrument".into()));
        }
        TopologyEdit::ReplaceInstrument { block, module }.apply(project)?;
    }
    if was_drum != drum {
        rewrite(project, track, |step| {
            step.note = note;
            step.chord.clear();
            if drum {
                as_drum(step);
            }
        });
    }
    let was_kit = project.tracks[i].kind == TrackKind::Kit;
    let kit = *kind == TrackKind::Kit;
    if was_drum != drum || was_kit != kit {
        project.tracks[i].stick = None;
    }
    project.tracks[i].kind = kind.clone();
    if was_kit != kit && !was_drum && !drum {
        let lane = project.tracks[i].clone();
        rewrite(project, track, |step| *step = lane.fit(step.clone()));
    }
    // A new root moves every note: none may leave the MIDI range.
    let lane = &project.tracks[i];
    lane.validate().map_err(invalid)?;
    for step in (project.patterns.iter())
        .filter_map(|p| p.tracks.get(&track))
        .flat_map(|s| s.steps.iter().flatten())
    {
        Project::check_step(lane, step).map_err(invalid)?;
    }
    Ok(())
}

/// Adds a lane, with a voice of its own or on one that is there.
pub(super) fn add(
    project: &mut Project,
    index: usize,
    track: &Track,
    voice: Option<&Voice>,
) -> Done {
    project.topology.voices.extend(voice.cloned());
    let mut track = track.clone();
    track.target_type = (project.topology.voice(track.target))
        .ok_or_else(|| not_found(format!("no instrument block {}", track.target)))?
        .instrument
        .module;
    if registered(track.target_type).is_none() {
        return Err(not_found(format!("unknown module {}", track.target_type)));
    }
    track.validate().map_err(invalid)?;
    let id = track.seq;
    put(project, index, track)?;
    // Every pattern holds a sequence for every track.
    for pattern in &mut project.patterns {
        pattern.tracks.insert(id, Sequence::default());
    }
    Ok(())
}

/// Takes out a lane, with its modulators; its voice stays.
pub(super) fn remove(project: &mut Project, id: BlockId) -> Done {
    take(project, id)?;
    for pattern in &mut project.patterns {
        pattern.tracks.remove(&id);
    }
    for row in project.songs.iter_mut().flat_map(|s| &mut s.rows) {
        row.tracks.remove(&id);
    }
    let heard = |m: &mut Modulator| m.track == id;
    let gone: Vec<Modulator> = (project.topology.modulators.extract_if(.., heard)).collect();
    for modulator in gone {
        forget_params(project, modulator.block.id);
    }
    Ok(())
}

pub(super) fn move_to(project: &mut Project, id: BlockId, index: usize) -> Done {
    let track = take(project, id)?;
    put(project, index, track)
}

fn put(project: &mut Project, index: usize, track: Track) -> Done {
    if index > project.tracks.len() {
        return Err(not_found(format!("no track position {index}")));
    }
    project.tracks.insert(index, track);
    Ok(())
}

fn take(project: &mut Project, id: BlockId) -> Result<Track, ProjectError> {
    let index = lane_at(project, id)?;
    Ok(project.tracks.remove(index))
}

pub(super) fn remove_voice(project: &mut Project, id: BlockId) -> Done {
    if project.tracks.iter().any(|track| track.target == id) {
        return Err(invalid(format!("instrument {id} still has tracks")));
    }
    let voices = &mut project.topology.voices;
    let index = (voices.iter().position(|v| v.instrument.id == id))
        .ok_or_else(|| not_found(format!("no instrument block {id}")))?;
    let voice = voices.remove(index);
    forget_channel(project, voice.channel);
    forget_params(project, id);
    for effect in voice.effects {
        forget_params(project, effect.id);
    }
    Ok(())
}

/// Gives a lane that shares its instrument a copy of its own, on another channel.
pub(super) fn split(
    project: &mut Project,
    track: BlockId,
    instrument: BlockId,
    channel: usize,
) -> Done {
    let i = lane_at(project, track)?;
    let shared = project.tracks[i].target;
    if project.tracks.iter().filter(|t| t.target == shared).count() < 2 {
        return Err(invalid(format!("track {track} has its own instrument")));
    }
    let from = (project.topology.voice(shared))
        .ok_or_else(|| not_found(format!("no instrument block {shared}")))?;
    let from_channel = from.channel;
    let own = Voice {
        channel,
        instrument: Block::new(instrument, from.instrument.module),
        effects: Vec::new(),
        group: from.group,
    };
    project.topology.voices.push(own);
    project.topology.check(&project.tracks).map_err(invalid)?;
    copy_params(project, shared, instrument);
    copy_channel(project, from_channel, channel);
    project.tracks[i].target = instrument;
    // What this track's own modulators moved, they still move.
    let Topology {
        modulators, routes, ..
    } = &mut project.topology;
    let own = |id| (modulators.iter()).any(|m| m.block.id == id && m.track == track);
    for route in routes.iter_mut() {
        if route.to == shared && own(route.from) {
            route.to = instrument;
        }
    }
    project.topology.sort_routes();
    Ok(())
}
