//! The 16 drums as recordings: a song that strikes each pad once, for the
//! page to render, and the sampler kit its recording makes. The studio ships
//! no recordings: a device makes them from the drums it already has.

use alloc::{
    borrow::ToOwned, boxed::Box, collections::BTreeMap, format, string::String, vec, vec::Vec,
};

use confu_modules::kit;
use confu_modules::sampler;

use crate::project::Track;
use crate::topology::{Block, Voice};
use crate::{
    BlockId, Command, Cue, PatternId, Place, Project, SampleRef, Slot, Step, Steps, TopologyEdit,
    TrackKind,
};

/// Samples a second of the recording.
pub const RATE: u32 = 48_000;
/// Decibels the drums are recorded under their level, so that the limiter
/// at the end of a song leaves them alone; the pieces play them back up.
const UNDER: f64 = -6.0;
/// Decibels a drum falls while it is recorded.
const RING: f32 = 60.0;
/// The longest a drum is recorded for, in seconds.
const LONGEST: f64 = 6.0;

/// The 16 drums, struck one after the other.
#[derive(Clone, Debug)]
pub struct Struck {
    /// The song that strikes them.
    pub song: Project,
    /// The frame each pad is struck at, or the one before, in the order of
    /// the pads.
    pub starts: Vec<u32>,
    /// Frames until the last has rung.
    pub frames: u32,
}

impl Struck {
    /// The drums with the knobs `params`; one left out has its default.
    ///
    /// # Errors
    /// A param that the drums do not have, or a value out of its range.
    pub fn new(params: &BTreeMap<String, f64>) -> Result<Self, String> {
        let drums = kit::DESCRIPTOR.params;
        let knobs: Vec<f32> = (drums.iter())
            .map(|p| params.get(p.id).map_or(p.default, |&v| v as f32))
            .collect();
        let rings: Vec<f64> = (0..kit::PADS.len())
            .map(|pad| f64::from(kit::falls(&knobs, pad, RING)).min(LONGEST))
            .collect();
        // Steps as long as it takes for them all to fit in a pattern.
        let taken = |step: f64| -> usize { rings.iter().map(|r| steps_of(*r, step)).sum() };
        let mut step = 0.05;
        while taken(step) > crate::project::STEPS {
            step += 0.01;
        }
        let mut song = Project::factory();
        let first: Vec<_> = (song.tracks().iter()).map(|t| (t.seq, t.target)).collect();
        let mut ids = song.fresh_ids();
        let (Some(seq), Some(block)) = (ids.next(), ids.next()) else {
            return Err("no room for a track".to_owned());
        };
        drop(ids);
        let mut edits = Vec::new();
        for (seq, instrument) in first {
            edits.push(Command::Topology(TopologyEdit::RemoveTrack(seq)));
            edits.push(Command::Topology(TopologyEdit::RemoveVoice(instrument)));
        }
        let track = Track::empty(seq, "Kit".to_owned(), block, TrackKind::Kit);
        edits.push(Command::Topology(TopologyEdit::InsertTrack {
            index: 0,
            track: Box::new(track),
            voice: Some(Voice {
                channel: 0,
                instrument: Block::new(block, kit::DESCRIPTOR.id),
                effects: Vec::new(),
                group: None,
            }),
        }));
        let set = |block, id: &str, value| Command::SetParam {
            block,
            id: id.to_owned(),
            value: Some(value),
        };
        edits.push(set(Slot::MIXER, "ch1_gain", UNDER));
        edits.push(set(Slot::MASTER, "gain", 0.0));
        edits.extend(params.iter().map(|(id, value)| set(block, id, *value)));
        let mut steps = Steps::default();
        let (mut at, mut starts) = (0, Vec::new());
        for (pad, ring) in rings.iter().enumerate() {
            let mut hit = Step::on_note(1.0, pad as i32);
            // One that still rings goes down as the next is struck.
            if pad > 0 && rings[pad - 1] >= LONGEST {
                let level = drums[kit::PADS[pad - 1].level].id;
                hit.locks.push((level.to_owned(), 0.0));
            }
            steps[at] = Some(hit);
            starts.push(libm::round(at as f64 * step * f64::from(RATE)) as u32);
            at += steps_of(*ring, step);
        }
        let (id, pattern) = (song.songs()[0].id, PatternId(0));
        edits.push(Command::SetSteps {
            track: seq,
            pattern,
            steps,
        });
        edits.push(Command::SetLength {
            track: seq,
            pattern,
            length: crate::project::STEPS as u32,
        });
        // Four steps a beat.
        edits.push(Command::SetTempo {
            song: id,
            tempo: 15.0 / step,
        });
        edits.push(Command::SetSwing {
            song: id,
            swing: 0.0,
        });
        for edit in edits {
            edit.apply(&mut song).map_err(|why| format!("{why}"))?;
        }
        Ok(Self {
            song,
            starts,
            frames: libm::round(at as f64 * step * f64::from(RATE)) as u32,
        })
    }

    /// The pattern of the song that strikes them.
    pub fn cue(&self) -> Cue {
        Cue::first(&self.song)
    }

    /// The command that has `track` of `project` play `recording`, which the
    /// page rendered of [`song`](Self::song), as a kit: every drum on its
    /// pad, as loud as the drum itself.
    ///
    /// # Errors
    /// What [`Project::sampled`] says.
    pub fn on_track(
        &self,
        project: &Project,
        track: BlockId,
        recording: SampleRef,
    ) -> Result<Command, String> {
        let name = recording.name.clone();
        let play = project.sampled(track, recording, Place::Cuts(&self.starts))?;
        let mut then = project.clone();
        (play.clone().apply(&mut then)).map_err(|why| format!("{why}"))?;
        let block = then.tracks().iter().find(|t| t.seq == track);
        let id = block.and_then(|t| then.sound_of(t.target));
        let id = id.ok_or("the track went")?;
        let mut sound = then.sounds()[&id].clone();
        sound.name = name;
        let level = sampler::DESCRIPTOR.params.iter().find(|p| p.id == "level");
        let level = level.map_or(1.0, |p| f64::from(p.default));
        for piece in &mut sound.regions {
            piece.gain = libm::pow(10.0, -UNDER / 20.0) / level;
        }
        let louder = Command::SetSound {
            sound: id,
            value: Some(sound),
        };
        Ok(Command::Batch(vec![play, louder]))
    }
}

/// Whole steps of `step` seconds that `ring` takes.
fn steps_of(ring: f64, step: f64) -> usize {
    libm::ceil(ring / step).max(1.0) as usize
}
