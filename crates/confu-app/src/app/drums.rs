//! The 16 drums recorded for a sampler: the page renders the song that
//! strikes them, and the app puts the recording on the pads.

use confu_modules::kit::{DESCRIPTOR, KITS};
use confu_song::{SampleRef, Struck, compile};

use super::saving::new_sampler;
use super::*;
use crate::presets::Preset;

/// The drums the page records, and what for.
pub(super) struct Drums {
    /// The name they get.
    name: String,
    /// The sampler that plays them; none for one on a track of its own.
    sampler: Option<BlockId>,
    struck: Struck,
}

impl Drums {
    /// Those `ask` is about; none when it is about no drums.
    pub fn of(project: &Project, ask: Ask) -> Option<Self> {
        let (sampler, sound) = match ask {
            Ask::OurKit(sampler, n) => {
                let ours = Preset::ours(DESCRIPTOR.id).into_iter().nth(n)?;
                (Some(sampler), ours)
            }
            Ask::SampleKit(track) => {
                let track = project.tracks().iter().find(|t| t.seq == track)?;
                let block = &project.topology().voice(track.target)?.instrument;
                (None, Preset::capture(project, block, &track.name)?)
            }
            _ => return None,
        };
        let struck = Struck::new(&sound.params).ok()?;
        let name = sound.name;
        Some(Self {
            name,
            sampler,
            struck,
        })
    }
}

impl App {
    /// What the page needs to record the drums it was asked for, as
    /// [`App::export_job`] has it for a song.
    pub fn kit_job(&self) -> Option<Vec<u8>> {
        let drums = self.drums.as_ref()?;
        let patch = compile(&drums.struck.song, drums.struck.cue()).to_json();
        let long = [drums.struck.frames, 0];
        Some(export::job(&drums.name, "wav", long, &patch))
    }

    /// Has the sampler the drums are for play their recording, which the
    /// page keeps, each on its pad and in one undo step; or a new sampler
    /// track, and shows it.
    ///
    /// # Errors
    /// The song cannot be changed, has no room, or lost that sampler.
    pub fn kit_sampled(&mut self, mut recording: SampleRef) -> Result<(), String> {
        let now_ms = self.ctx.input(|i| i.time) * 1000.0;
        self.ctx.request_repaint();
        self.studies.retry();
        let gone = || format!("{}.", Text::SamplerGone.name());
        // It is dropped when others were asked for since: theirs is to come.
        let these = |d: &mut Drums| export::file_name(&d.name, "wav") == recording.name;
        let Drums {
            name,
            sampler,
            struck,
        } = self.drums.take_if(these).ok_or_else(gone)?;
        let project = self.session.project();
        let (command, seq) = match sampler {
            Some(block) => {
                let plays = |t: &&confu_song::Track| {
                    t.target == block && crate::sound::plays(t.target_descriptor().id)
                };
                let track = project.tracks().iter().find(plays).ok_or_else(gone)?;
                recording.name = name;
                (struck.on_track(project, track.seq, recording)?, track.seq)
            }
            None => {
                recording.name = project.free_track_name(&name);
                let name = recording.name.clone();
                new_sampler(project, &name, |then, track| {
                    struck.on_track(then, track.seq, recording)
                })?
            }
        };
        if let Err(why) = self.session.apply(Actor::User, None, command, now_ms) {
            self.refused(&why, now_ms);
            return Err(format!("{}.", Text::NotHere.name()));
        }
        self.apply(Action::Select(Select::Track(seq)), now_ms);
        Ok(())
    }
}

/// The names of our kits, in the order [`Ask::OurKit`] counts them.
pub fn kits() -> impl Iterator<Item = &'static str> {
    KITS.iter().map(|kit| kit.name)
}
