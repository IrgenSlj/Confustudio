//! What a sampler is given to play, each as one command: a recording over
//! the keys, a recording on a pad, or a recording cut into pads.

use confu_json::few::{sort_few, sort_few_by};
use confu_modules::sampler;

use super::*;
use crate::{Command, TopologyEdit};

/// Parts of a step that a piece's place is kept to.
const FINE: f64 = 100_000.0;
/// How hard a piece laid on a step plays.
const FULL: f64 = 1.0;

/// Where a recording goes on a sampler.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum Place<'a> {
    /// All of it over the keys.
    Keys,
    /// All of it on this pad.
    Pad(u32),
    /// Cut at these frames, on pads from the first.
    Cuts(&'a [u32]),
}

/// Commands tried one after the other on a copy of the song.
struct Draft {
    then: Project,
    commands: Vec<Command>,
}

impl Draft {
    fn new(project: &Project) -> Self {
        Self {
            then: project.clone(),
            commands: Vec::new(),
        }
    }

    fn run(&mut self, command: Command) -> Result<(), String> {
        (command.clone().apply(&mut self.then)).map_err(|why| why.to_string())?;
        self.commands.push(command);
        Ok(())
    }

    /// The song's number of `recording`, which it keeps once.
    fn keep(&mut self, recording: SampleRef) -> Result<u32, String> {
        let same = |r: &SampleRef| r.hash == recording.hash;
        if let Some((&id, _)) = self.then.recordings.iter().find(|(_, r)| same(r)) {
            return Ok(id);
        }
        let id = (self.then.free_recording()).ok_or("the song has no room")?;
        let value = Some(recording);
        self.run(Command::SetRecording {
            recording: id,
            value,
        })?;
        Ok(id)
    }

    /// Takes out what `pieces` were cut from and nothing else is, but for
    /// the recording `hash`.
    fn drop_unused(&mut self, pieces: &[Region], hash: &str) -> Result<(), String> {
        for &Region { recording, .. } in pieces {
            let kept = self.then.recordings.get(&recording);
            let mut others = self.then.sounds.values().flat_map(|s| &s.regions);
            if kept.is_some_and(|r| r.hash != hash) && others.all(|r| r.recording != recording) {
                let value = None;
                self.run(Command::SetRecording { recording, value })?;
            }
        }
        Ok(())
    }

    /// Has the sampler `block` play `sound`, in the place of the bank its
    /// sound has, or in a new one.
    fn play(&mut self, block: BlockId, sound: Sound) -> Result<(), String> {
        let value = Some(sound);
        if let Some(sound) = self.then.sound_of(block) {
            return self.run(Command::SetSound { sound, value });
        }
        let sound = self.then.free_sound().ok_or("the bank is full")?;
        self.run(Command::SetSound { sound, value })?;
        let sound = Some(sound);
        self.run(Command::PlaySound { block, sound })
    }
}

impl Project {
    /// The command that has `track` play `recording` at `place`, whatever it
    /// played before: it becomes a sampler, and a kit when pads are asked
    /// for. See [`Project::load`], [`Project::put_on_pad`] and
    /// [`Project::chop`].
    ///
    /// # Errors
    /// There is no such track, or what those three say.
    pub fn sampled(
        &self,
        track: BlockId,
        recording: SampleRef,
        place: Place,
    ) -> Result<Command, String> {
        let mut draft = Draft::new(self);
        let find = |project: &Self| project.tracks.iter().find(|t| t.seq == track).cloned();
        let was = find(self).ok_or_else(|| format!("no track {track}"))?;
        if place != Place::Keys && was.kind != TrackKind::Kit {
            let kind = TrackKind::Kit;
            let edit = TopologyEdit::ReplaceTrackMachine { track, kind };
            draft.run(Command::Topology(edit))?;
        }
        let now = find(&draft.then).ok_or("the track went")?;
        let block = now.target;
        let module = sampler::DESCRIPTOR.id;
        if now.target_type != module {
            let edit = TopologyEdit::ReplaceInstrument { block, module };
            draft.run(Command::Topology(edit))?;
        }
        let load = match place {
            Place::Keys => draft.then.load(block, recording)?,
            Place::Pad(pad) => draft.then.put_on_pad(block, pad, recording)?,
            Place::Cuts(starts) => {
                let id = draft.keep(recording)?;
                draft.then.chop(block, id, starts)?
            }
        };
        draft.run(load)?;
        Ok(Command::Batch(draft.commands))
    }

    /// The recordings, by number, that the samplers `blocks` play and no
    /// other sampler does.
    pub fn only_played_by(&self, blocks: &[BlockId]) -> BTreeSet<u32> {
        let played = |theirs: bool| {
            let samplers = self.samplers.iter();
            let regions = samplers
                .filter(move |(block, _)| blocks.contains(block) == theirs)
                .flat_map(|(_, sound)| &self.sounds[sound].regions);
            set_of(regions.map(|region| region.recording))
        };
        let (mut own, others) = (played(true), played(false));
        own.retain(|recording| !others.contains(recording));
        own
    }

    /// The commands that take `recordings` out of the song, with every sound
    /// cut from them, once no sampler plays one.
    pub fn forget_recordings(&self, recordings: &BTreeSet<u32>) -> Vec<Command> {
        let cut = |sound: &Sound| (sound.regions.iter()).any(|r| recordings.contains(&r.recording));
        let sounds = self.sounds.iter().filter(|(_, sound)| cut(sound));
        let sounds = sounds.map(|(&sound, _)| Command::SetSound { sound, value: None });
        let recordings = recordings.iter().map(|&recording| Command::SetRecording {
            recording,
            value: None,
        });
        sounds.chain(recordings).collect()
    }

    /// The recording the sampler `block` plays, of those that are `lost`,
    /// that `file` stands in for: the same sound, or else one as large, or
    /// else one of its name and no shorter, but for the hundredth that two
    /// decoders may differ by. None where it is another one.
    pub fn stands_in(
        &self,
        block: BlockId,
        file: &SampleRef,
        lost: impl Fn(&SampleRef) -> bool,
    ) -> Option<u32> {
        let sound = &self.sounds[&self.sound_of(block)?];
        let of = |id: u32| &self.recordings[&id];
        let same: [fn(&SampleRef, &SampleRef) -> bool; 3] = [
            |a, b| a.hash == b.hash,
            |a, b| a.bytes == b.bytes,
            |a, b| a.name == b.name && b.bytes >= a.bytes - a.bytes / 100,
        ];
        same.into_iter().find_map(|same| {
            let mut played = sound.regions.iter().map(|r| r.recording);
            played.find(|&id| lost(of(id)) && same(of(id), file))
        })
    }

    /// The command that has the sampler `block` play all of `recording` over
    /// the keys. A sound that only it played makes way, and so do recordings
    /// nothing else is cut from; the song keeps each recording once.
    ///
    /// # Errors
    /// `block` is no sampler, or the song has no room for the recording.
    pub fn load(&self, block: BlockId, recording: SampleRef) -> Result<Command, String> {
        let mut draft = Draft::new(self);
        draft.run(Command::PlaySound { block, sound: None })?;
        let played = |id: &u32| draft.then.samplers.values().any(|s| s == id);
        if let Some(sound) = self.sound_of(block).filter(|id| !played(id)) {
            draft.run(Command::SetSound { sound, value: None })?;
            draft.drop_unused(&self.sounds[&sound].regions, &recording.hash)?;
        }
        let name = recording.name.clone();
        let regions = vec![Region::whole(None, draft.keep(recording)?)];
        draft.play(block, Sound { name, regions })?;
        Ok(Command::Batch(draft.commands))
    }

    /// The command that puts all of `recording` on `pad` of the sound the
    /// sampler `block` plays, in place of what is there, or of a new sound
    /// of the recording's name. Every sampler that plays the sound has it.
    ///
    /// # Errors
    /// `block` is no sampler, there is no such pad, or the song has no room
    /// for the recording.
    pub fn put_on_pad(
        &self,
        block: BlockId,
        pad: u32,
        recording: SampleRef,
    ) -> Result<Command, String> {
        let mut draft = Draft::new(self);
        let mut sound = match self.sound_of(block) {
            Some(id) => self.sounds[&id].clone(),
            None => Sound {
                name: recording.name.clone(),
                regions: Vec::new(),
            },
        };
        let at = sound.regions.partition_point(|r| r.pad < Some(pad));
        let there = sound.regions.get(at).filter(|r| r.pad == Some(pad));
        if let Some(old) = there.cloned() {
            // First, so that what goes makes room for what comes.
            sound.regions.remove(at);
            draft.play(block, sound.clone())?;
            draft.drop_unused(&[old], &recording.hash)?;
        }
        let id = draft.keep(recording)?;
        sound.regions.insert(at, Region::whole(Some(pad), id));
        draft.play(block, sound)?;
        Ok(Command::Batch(draft.commands))
    }

    /// The command that cuts `recording` at the frames `starts` into pieces
    /// on pads of the sound the sampler `block` plays, or of a new sound of
    /// the recording's name; each piece ends where the next starts. Pieces
    /// of other recordings stay on their pads.
    ///
    /// Cut again, a piece keeps its tune and gain while its cut moves. Once
    /// a step plays the sound it keeps its pad too, and new pieces take free
    /// ones; until then the pads follow the recording.
    ///
    /// # Errors
    /// `block` is no sampler, there is no such recording, no start, or one
    /// past the recording's end, or the pieces are more than the free pads.
    pub fn chop(&self, block: BlockId, recording: u32, starts: &[u32]) -> Result<Command, String> {
        let whole =
            (self.recordings.get(&recording)).ok_or_else(|| format!("no recording {recording}"))?;
        let mut starts = starts.to_vec();
        sort_few(&mut starts);
        starts.dedup();
        if starts.is_empty() {
            return Err("a recording is cut in one place at least".to_owned());
        }
        let own = self.sound_of(block);
        let mut sound = match own {
            Some(id) => self.sounds[&id].clone(),
            None => Sound {
                name: whole.name.clone(),
                regions: Vec::new(),
            },
        };
        let (mut old, mut regions): (Vec<_>, Vec<_>) =
            (sound.regions.into_iter()).partition(|r| r.recording == recording);
        old.retain(|r| r.pad.is_some());
        sort(&mut old, |r| Some(r.start));
        if starts.len() + regions.iter().filter(|r| r.pad.is_some()).count() > PADS {
            return Err(format!("more pieces than free pads: a sound has {PADS}"));
        }
        let before: Vec<u32> = old.iter().map(|r| r.start).collect();
        let same = follow(&before, &starts);
        let stay = own.is_some_and(|sound| self.steps_play(sound));
        let taken: Vec<_> = (regions.iter().map(|r| r.pad))
            .chain(old.iter().map(|r| r.pad).filter(|_| stay))
            .collect();
        let mut free = (0..PADS as u32).filter(|&pad| !taken.contains(&Some(pad)));
        let ends = starts.iter().copied().skip(1).map(Some).chain([None]);
        for ((&start, end), same) in starts.iter().zip(ends).zip(same) {
            let was = same.map(|i| &old[i]);
            let pad = match was {
                Some(piece) if stay => piece.pad,
                _ => free.next(),
            };
            regions.push(Region {
                start,
                end,
                tune: was.map_or(0.0, |r| r.tune),
                gain: was.map_or(1.0, |r| r.gain),
                ..Region::whole(pad, recording)
            });
        }
        sort(&mut regions, |r| r.pad);
        sound.regions = regions;
        if let Some(sound_id) = own {
            // Alone, so that a cut can be dragged: one target.
            let (sound, value) = (sound_id, Some(sound));
            return Ok(Command::SetSound { sound, value });
        }
        let mut draft = Draft::new(self);
        draft.play(block, sound)?;
        Ok(Command::Batch(draft.commands))
    }

    /// The command that writes the pieces of `recording` on the steps of
    /// `track` in `pattern`, in place of what is there: the recording, which
    /// is `frames` long, over the first `length` steps. A piece plays where
    /// it was cut, whatever swing the steps have in `song`, and lasts until
    /// the next one; pieces on one step are its hits. One plays at a time.
    ///
    /// # Errors
    /// There is no such song or track, it plays no piece of `recording`, or
    /// the steps have no room.
    pub fn lay(
        &self,
        song: SongId,
        (track, pattern): (BlockId, PatternId),
        (recording, frames): (u32, u32),
        length: u32,
    ) -> Result<Command, String> {
        let lane = self.tracks.iter().find(|t| t.seq == track);
        let lane = lane.ok_or_else(|| format!("no track {track}"))?;
        let song = (self.song(song)).ok_or_else(|| format!("no song {}", song.0))?;
        let swing = self.swing(song, lane);
        let eighths = song.grid == SwingGrid::Eighth;
        let plays = |step: usize| step as f64 + seq::late(swing, eighths, step);
        let steps = length as usize;
        if !(1..=STEPS).contains(&steps) {
            return Err(format!("{length} steps: a pattern has 1 to {STEPS}"));
        }
        let regions = self
            .sound_of(lane.target)
            .map_or(&[][..], |id| &self.sounds[&id].regions);
        let at = |frame: u32| f64::from(frame) / f64::from(frames.max(1)) * f64::from(length);
        let fine = |x: f64| libm::round(x * FINE) / FINE;
        // Over the keys, C4 plays it as it was recorded.
        let as_it_is = (lane.kind.notes()).map_or(0, |(root, _)| -(root * 12.0) as i32);
        let mut laid = vec![Vec::new(); steps];
        let mut count = 0;
        for piece in regions.iter().filter(|r| r.recording == recording) {
            let from = at(piece.start);
            // Swing moves a step by half of one at most.
            let near = from as usize;
            let near = near.saturating_sub(1)..=(near + 1).min(steps - 1);
            let far = |step: &usize| libm::fabs(plays(*step) - from);
            let step = near.min_by(|a, b| far(a).total_cmp(&far(b))).unwrap_or(0);
            let lasts = at(piece.end.unwrap_or(frames).min(frames)) - from;
            laid[step].push(Hit {
                time: fine((from - plays(step)).clamp(HIT_TIME.0, HIT_TIME.1)),
                note: piece.pad.map_or(as_it_is, |pad| pad as i32),
                velocity: 1.0,
                length: fine(lasts).clamp(NOTE_LENGTH.0, NOTE_LENGTH.1),
            });
            count += 1;
        }
        if count == 0 {
            return Err(format!("the track plays no piece of recording {recording}"));
        }
        let mut sequence = Steps::default();
        for (step, mut hits) in laid.into_iter().enumerate() {
            let place = &mut sequence[step];
            let alone = matches!(hits[..], [hit] if (-0.5..=0.5).contains(&hit.time));
            if alone {
                *place = Some(Step {
                    micro: hits[0].time,
                    length: Some(hits[0].length),
                    ..Step::on_note(FULL, hits[0].note)
                });
            } else if !hits.is_empty() {
                sort_few_by(&mut hits, Hit::after);
                *place = Some(Step {
                    hits,
                    ..Step::on_note(FULL, 0)
                });
            }
        }
        let mut commands = vec![
            Command::SetLength {
                track,
                pattern,
                length,
            },
            Command::SetSteps {
                track,
                pattern,
                steps: sequence,
            },
        ];
        if count > 1 {
            commands.push(Command::SetParam {
                block: lane.target,
                id: "voices".into(),
                value: Some(1.0),
            });
        }
        Ok(Command::Batch(commands))
    }

    /// Whether a step of any pattern plays `sound`.
    fn steps_play(&self, sound: u32) -> bool {
        let tracks = (self.tracks.iter()).filter(|t| self.sound_of(t.target) == Some(sound));
        tracks.into_iter().any(|track| {
            let sequences = self
                .patterns
                .iter()
                .filter_map(|p| p.tracks.get(&track.seq));
            sequences
                .into_iter()
                .any(|s| s.steps.iter().any(Option::is_some))
        })
    }
}

/// Sorts `regions` by `key`, a pointer so that the browser gets one sort.
fn sort(regions: &mut [Region], key: fn(&Region) -> Option<u32>) {
    sort_few_by(regions, |a, b| key(a) > key(b));
}

/// Which of the cuts `old` each of the cuts `new` is, if any: in order, as
/// many as can be, moved as little as can be. Both ascend.
fn follow(old: &[u32], new: &[u32]) -> Vec<Option<usize>> {
    let (few, many) = if old.len() <= new.len() {
        (old, new)
    } else {
        (new, old)
    };
    // The least the first `i` of the few move to be `i` of the first `j` of
    // the many.
    let mut least = vec![vec![0_u64; many.len() + 1]; few.len() + 1];
    for i in 1..=few.len() {
        for j in i..=many.len() {
            let here = least[i - 1][j - 1] + u64::from(few[i - 1].abs_diff(many[j - 1]));
            least[i][j] = if j == i {
                here
            } else {
                here.min(least[i][j - 1])
            };
        }
    }
    let mut same = vec![None; new.len()];
    let mut j = many.len();
    for i in (1..=few.len()).rev() {
        while j > i && least[i][j - 1] == least[i][j] {
            j -= 1;
        }
        j -= 1;
        if old.len() <= new.len() {
            same[j] = Some(i - 1);
        } else {
            same[i - 1] = Some(j);
        }
    }
    same
}
