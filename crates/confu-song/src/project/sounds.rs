//! The recordings a song keeps and the sounds cut from them.
//!
//! A chopped loop, a kit and one recording over the keys are the same thing:
//! a [`Sound`] made of [`Region`]s. A pad is its region's identity, so a
//! step keeps its pad when the recording is cut again.

use super::*;
use crate::Command;

/// Most sounds a song's bank holds.
pub const SOUNDS: usize = 128;
/// Most recordings a song keeps: the engine holds them all.
pub const RECORDINGS: usize = confu_assets::MAX_PROJECT_SAMPLES;
/// The pads a sound has, and so the regions it may be cut into.
pub const PADS: usize = confu_modules::sampler::REGIONS;
/// Range of a region's own tune, in semitones.
pub const REGION_TUNE: (f64, f64) = (-48.0, 48.0);
/// Range of a region's own gain.
pub const REGION_GAIN: (f64, f64) = (0.0, 4.0);

/// A recording. Its PCM lives in the project's asset store.
#[derive(Clone, Debug, PartialEq, Eq)]
pub struct SampleRef {
    /// Lowercase hex SHA-256 of the canonical PCM file.
    pub hash: String,
    /// File name for display.
    pub name: String,
    /// Canonical file size including its header.
    pub bytes: usize,
}

/// A piece of a recording, on a pad or over the keys.
#[derive(Clone, Debug, PartialEq)]
pub struct Region {
    /// The pad that plays it, `< PADS`; none for the keys, which play it at
    /// their pitch from C4 wherever no pad has a piece of its own.
    pub pad: Option<u32>,
    /// The recording, by its number in the song.
    pub recording: u32,
    /// Its first frame.
    pub start: u32,
    /// The frame it ends before; none for the recording's end.
    pub end: Option<u32>,
    /// Semitones from the pitch it was recorded at ([`REGION_TUNE`]).
    pub tune: f64,
    /// Its level ([`REGION_GAIN`]).
    pub gain: f64,
}

impl Region {
    /// All of `recording`, as it was recorded.
    pub fn whole(pad: Option<u32>, recording: u32) -> Self {
        Self {
            pad,
            recording,
            start: 0,
            end: None,
            tune: 0.0,
            gain: 1.0,
        }
    }
}

/// What a sampler plays: a loop in pieces, a kit, or a recording over the
/// keys.
#[derive(Clone, Debug, PartialEq)]
pub struct Sound {
    /// Its name, [`SAMPLE_NAME`] characters at most.
    pub name: String,
    /// Its pieces, ascending by pad, the one over the keys first. Never two
    /// on a pad.
    pub regions: Vec<Region>,
}

/// Checks a name of a recording or a sound.
fn check_name(name: &str) -> Result<(), String> {
    let long = name.chars().count();
    if !(1..=SAMPLE_NAME).contains(&long) || name.chars().any(char::is_control) {
        return Err(format!("a name has 1 to {SAMPLE_NAME} plain characters"));
    }
    Ok(())
}

impl SampleRef {
    /// Checks it by itself.
    fn check(&self) -> Result<(), String> {
        check_name(&self.name)?;
        let sizes = confu_assets::HEADER_BYTES + 4
            ..=confu_assets::HEADER_BYTES + confu_assets::MAX_SAMPLE_BYTES;
        if confu_assets::parse_key(&self.hash).is_none()
            || !sizes.contains(&self.bytes)
            || !self.bytes.is_multiple_of(4)
        {
            return Err("invalid recording".to_owned());
        }
        Ok(())
    }

    /// No region of it may reach past this frame: its length if it has one
    /// channel.
    fn frames(&self) -> usize {
        (self.bytes - confu_assets::HEADER_BYTES) / 4
    }
}

impl Project {
    /// The recordings, by number.
    pub fn recordings(&self) -> &BTreeMap<u32, SampleRef> {
        &self.recordings
    }

    /// The bank of sounds, by number.
    pub fn sounds(&self) -> &BTreeMap<u32, Sound> {
        &self.sounds
    }

    /// The number of the sound the sampler `block` plays.
    pub fn sound_of(&self, block: BlockId) -> Option<u32> {
        self.samplers.get(&block).copied()
    }

    /// The first number no sound has.
    pub fn free_sound(&self) -> Option<u32> {
        (0..SOUNDS as u32).find(|id| !self.sounds.contains_key(id))
    }

    /// The first number no recording has.
    pub fn free_recording(&self) -> Option<u32> {
        (0..RECORDINGS as u32).find(|id| !self.recordings.contains_key(id))
    }

    /// The recordings a sampler plays now, each once.
    pub(crate) fn sounding(&self) -> impl Iterator<Item = &SampleRef> {
        let sounds: BTreeSet<_> = self.samplers.values().collect();
        let recordings: BTreeSet<_> = (sounds.into_iter())
            .flat_map(|id| &self.sounds[id].regions)
            .map(|region| region.recording)
            .collect();
        recordings.into_iter().map(|id| &self.recordings[&id])
    }

    /// Checks `sound` against the recordings it is cut from.
    fn check_sound(&self, sound: &Sound) -> Result<(), String> {
        check_name(&sound.name)?;
        if sound.regions.len() > PADS {
            return Err(format!("a sound has at most {PADS} pieces"));
        }
        if !sound.regions.windows(2).all(|w| w[0].pad < w[1].pad) {
            return Err("a sound's pads must be distinct and ascending".to_owned());
        }
        sound.regions.iter().try_for_each(|r| self.check_region(r))
    }

    fn check_region(&self, region: &Region) -> Result<(), String> {
        let within = |v: f64, (low, high): (f64, f64)| (low..=high).contains(&v);
        if region.pad.is_some_and(|pad| pad as usize >= PADS) {
            return Err(format!("a sound has {PADS} pads"));
        }
        if !within(region.tune, REGION_TUNE) || !within(region.gain, REGION_GAIN) {
            return Err("a piece's tune or gain is outside its range".to_owned());
        }
        let recording = (self.recordings.get(&region.recording))
            .ok_or_else(|| format!("no recording {}", region.recording))?;
        let end = region.end.map_or(recording.frames(), |end| end as usize);
        if region.start as usize >= end || end > recording.frames() {
            return Err(format!(
                "a piece must lie within recording {}",
                region.recording
            ));
        }
        Ok(())
    }

    /// Puts a recording in the song, in place of another, or takes one out
    /// that no sound uses. Gives what was there.
    pub(crate) fn set_recording(
        &mut self,
        id: u32,
        value: Option<SampleRef>,
    ) -> Result<Option<SampleRef>, String> {
        if id as usize >= RECORDINGS {
            return Err(format!("a song keeps at most {RECORDINGS} recordings"));
        }
        if let Some(new) = &value {
            new.check()?;
            let others = self.recordings.iter().filter(|(other, _)| **other != id);
            let mut sizes = BTreeMap::from([(&new.hash, new.bytes)]);
            for (_, other) in others {
                let size = sizes.insert(&other.hash, other.bytes);
                if size.is_some_and(|size| size != other.bytes) {
                    return Err("one recording has two sizes".to_owned());
                }
            }
            if sizes.values().sum::<usize>() > confu_assets::MAX_PROJECT_BYTES {
                let most = confu_assets::MAX_PROJECT_BYTES >> 20;
                return Err(format!("a song keeps at most {most} MiB of recordings"));
            }
        }
        let old = self.put_recording(id, value);
        // The sounds cut from it must still find their pieces.
        let mut cut = (self.sounds.values().flat_map(|s| &s.regions)).filter(|r| r.recording == id);
        if let Err(why) = cut.try_for_each(|r| self.check_region(r)) {
            self.put_recording(id, old);
            return Err(why);
        }
        Ok(old)
    }

    fn put_recording(&mut self, id: u32, value: Option<SampleRef>) -> Option<SampleRef> {
        match value {
            Some(new) => self.recordings.insert(id, new),
            None => self.recordings.remove(&id),
        }
    }

    /// Puts a sound in the bank, in place of another, or takes one out that
    /// no sampler plays. Gives what was there.
    pub(crate) fn set_sound(
        &mut self,
        id: u32,
        value: Option<Sound>,
    ) -> Result<Option<Sound>, String> {
        if id as usize >= SOUNDS {
            return Err(format!("a song's bank holds at most {SOUNDS} sounds"));
        }
        let Some(new) = value else {
            if self.samplers.values().any(|played| *played == id) {
                return Err(format!("a sampler plays sound {id}"));
            }
            return Ok(self.sounds.remove(&id));
        };
        self.check_sound(&new)?;
        Ok(self.sounds.insert(id, new))
    }

    /// Gives the sampler `block` a sound of the bank to play, or none. Gives
    /// the one it had.
    pub(crate) fn play_sound(
        &mut self,
        block: BlockId,
        sound: Option<u32>,
    ) -> Result<Option<u32>, String> {
        let module = self.block_descriptor(block).map(|d| d.id);
        if module != Some(confu_modules::sampler::DESCRIPTOR.id) {
            return Err(format!("block {block} is no sampler"));
        }
        let Some(sound) = sound else {
            return Ok(self.samplers.remove(&block));
        };
        if !self.sounds.contains_key(&sound) {
            return Err(format!("no sound {sound}"));
        }
        Ok(self.samplers.insert(block, sound))
    }

    /// The command that has the sampler `block` play all of `recording` over
    /// the keys. A sound that only it played makes way, and so do recordings
    /// nothing else is cut from; the song keeps each recording once.
    ///
    /// # Errors
    /// `block` is no sampler, or the song has no room for the recording.
    pub fn load(&self, block: BlockId, recording: SampleRef) -> Result<Command, String> {
        let mut then = self.clone();
        let mut commands = Vec::new();
        let mut run = |then: &mut Self, command: Command| {
            (command.clone().apply(then)).map_err(|why| why.to_string())?;
            commands.push(command);
            Ok::<_, String>(())
        };
        let play = |sound| Command::PlaySound { block, sound };
        run(&mut then, play(None))?;
        let old = (self.sound_of(block)).filter(|id| !then.samplers.values().any(|s| s == id));
        if let Some(sound) = old {
            run(&mut then, Command::SetSound { sound, value: None })?;
            for region in &self.sounds[&sound].regions {
                let (id, value) = (region.recording, None);
                let Some(cut) = then.recordings.get(&id) else {
                    continue;
                };
                let mut others = then.sounds.values().flat_map(|s| &s.regions);
                if cut.hash != recording.hash && others.all(|r| r.recording != id) {
                    let recording = id;
                    run(&mut then, Command::SetRecording { recording, value })?;
                }
            }
        }
        let name = recording.name.clone();
        let same = then
            .recordings
            .iter()
            .find(|(_, r)| r.hash == recording.hash);
        let id = match same {
            Some((&id, _)) => id,
            None => {
                let id = then.free_recording().ok_or("the song has no room")?;
                let value = Some(recording);
                run(
                    &mut then,
                    Command::SetRecording {
                        recording: id,
                        value,
                    },
                )?;
                id
            }
        };
        let sound = then.free_sound().ok_or("the bank is full")?;
        let regions = vec![Region::whole(None, id)];
        let value = Some(Sound { name, regions });
        run(&mut then, Command::SetSound { sound, value })?;
        run(&mut then, play(Some(sound)))?;
        Ok(Command::Batch(commands))
    }

    /// The commands that put the sound the sampler `block` of `from` plays
    /// into this song, for the sampler `target` to play. A recording or a
    /// sound this song has already is shared. None when there is no room.
    pub(crate) fn adopt(
        &self,
        from: &Self,
        block: BlockId,
        target: BlockId,
    ) -> Option<Vec<Command>> {
        let Some(sound) = from.sound_of(block).map(|id| &from.sounds[&id]) else {
            return Some(Vec::new());
        };
        let mut commands = Vec::new();
        let mut kept = self.recordings.clone();
        let mut sound = sound.clone();
        for region in &mut sound.regions {
            let recording = &from.recordings[&region.recording];
            let same = kept.iter().find(|(_, other)| other.hash == recording.hash);
            region.recording = match same {
                Some((&id, _)) => id,
                None => {
                    let id = (0..RECORDINGS as u32).find(|id| !kept.contains_key(id))?;
                    kept.insert(id, recording.clone());
                    commands.push(Command::SetRecording {
                        recording: id,
                        value: Some(recording.clone()),
                    });
                    id
                }
            };
        }
        let same = self.sounds.iter().find(|(_, other)| **other == sound);
        let id = match same {
            Some((&id, _)) => id,
            None => {
                let id = self.free_sound()?;
                commands.push(Command::SetSound {
                    sound: id,
                    value: Some(sound),
                });
                id
            }
        };
        commands.push(Command::PlaySound {
            block: target,
            sound: Some(id),
        });
        Some(commands)
    }
}
