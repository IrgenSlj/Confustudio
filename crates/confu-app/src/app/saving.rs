//! The song kept as it is played (C10): every frame hands the page what the
//! frame changed, and the page stores it.

use std::sync::Arc;

use confu_assets::study::Study;
use confu_song::tuning::Tuning;
use confu_song::{SampleRef, Track};

use super::*;

/// Undo steps, bytes and milliseconds a segment of the journal holds before
/// the next one starts. The bytes bound what opening the song replays.
const STEPS: usize = 200;
const BYTES: usize = 256 << 10;
const LASTS_MS: f64 = 120_000.0;

/// What a track made for a sound plays it with.
const SAMPLER: &str = "confu.sampler";

/// What the page stores of the song after a frame, the segment first.
#[derive(Clone, Debug, Default, PartialEq, Eq)]
pub struct Saved {
    /// The first bytes of a new segment: the song as it was.
    pub segment: Option<Vec<u8>>,
    /// Bytes to append to the newest segment.
    pub journal: Vec<u8>,
}

/// A recording named as its file is, without the ending.
pub(super) fn titled(mut file: SampleRef) -> SampleRef {
    let name = file.name.rsplit_once('.').map_or(&*file.name, |(n, _)| n);
    let name = name.chars().filter(|c| !c.is_control());
    file.name = name.take(confu_song::SAMPLE_NAME).collect();
    if file.name.trim().is_empty() {
        file.name = Text::Sampler.name().to_owned();
    }
    file
}

/// The command that adds a sampler track named `name` and has `load` give it
/// a sound; and the track.
pub(super) fn new_sampler(
    project: &Project,
    name: &str,
    load: impl FnOnce(&Project, &Track) -> Result<Command, String>,
) -> Result<(Command, BlockId), String> {
    let added = confu_song::add_track(project, SAMPLER, name, confu_song::lane(SAMPLER));
    let (add, seq) = added.ok_or(format!("{}.", Text::NoChannel.name()))?;
    let mut then = project.clone();
    (add.clone().apply(&mut then)).map_err(|why| why.to_string())?;
    let track = then.tracks().iter().find(|t| t.seq == seq);
    let track = track.ok_or(format!("{}.", Text::SamplerGone.name()))?;
    Ok((Command::Batch(vec![add, load(&then, track)?]), seq))
}

/// How the song is kept, once the page can store it.
#[derive(Debug, Default)]
pub(super) struct Saving {
    /// A segment's first bytes, written with the first edit after them, so
    /// that a song nobody touches makes no backup.
    next: Option<Vec<u8>>,
    /// When the newest segment started.
    since: f64,
    /// The bytes the last frame left for the page.
    due: Saved,
}

impl App {
    /// Opens a song read back from what the page stored.
    pub fn reopen(session: Session) -> Self {
        Self::on(session)
    }

    /// Hands the page the song to store from here on: with its next edit,
    /// or `now` where storing the last one failed.
    pub fn keep(&mut self, now: bool) {
        if self.locked.is_some() {
            return;
        }
        let next = self.session.checkpoint();
        let mut saving = Saving::default();
        if now {
            saving.due.segment = Some(next);
        } else {
            saving.next = Some(next);
        }
        self.saving = Some(saving);
    }

    /// What the last frame left for the page to store.
    pub fn saved(&mut self) -> Saved {
        (self.saving.as_mut()).map_or_else(Saved::default, |s| core::mem::take(&mut s.due))
    }

    /// Another tab has the song from here on: this one shows and plays it,
    /// and stores nothing.
    pub fn elsewhere(&mut self) {
        self.lock(Sheet::Elsewhere);
    }

    /// Puts the song of a file in this one's place, in one undo step. One a
    /// `newer` build saved is for reading only, and is not stored: the page
    /// still has one's own.
    ///
    /// # Errors
    /// The song here cannot be changed, which the screen says too.
    pub fn import(&mut self, project: Project, newer: bool) -> Result<(), String> {
        let now_ms = self.ctx.input(|i| i.time) * 1000.0;
        let song = Command::RestoreProject(Box::new(project));
        self.studies.retry();
        self.ctx.request_repaint();
        if let Err(why) = self.session.apply(Actor::User, None, song, now_ms) {
            self.refused(&why, now_ms);
            return Err(format!("{}.", Text::NotHere.name()));
        }
        self.hands = hand::Hands::default();
        if newer {
            self.lock(Sheet::Newer);
        }
        Ok(())
    }

    /// Puts a song the studio brings along in this one's place, in one undo
    /// step, and cues it from its first section to its last.
    ///
    /// # Errors
    /// The song here cannot be changed, which the screen says too.
    pub fn open_ours(&mut self, project: Project) -> Result<(), String> {
        self.import(project, false)?;
        let cue = Cue::arrangement(self.session.project());
        self.session.cue_to(cue);
        Ok(())
    }

    /// Adds the track of a file, a song of that track alone, and shows it,
    /// in one undo step.
    ///
    /// # Errors
    /// The song cannot be changed, or has no room for a track.
    pub fn import_track(&mut self, file: &Project) -> Result<(), String> {
        let now_ms = self.ctx.input(|i| i.time) * 1000.0;
        self.ctx.request_repaint();
        let grafted =
            (file.tracks().first()).and_then(|track| self.session.project().graft(file, track.seq));
        let (command, seq) = grafted.ok_or(format!("{}.", Text::NoChannel.name()))?;
        if let Err(why) = self.session.apply(Actor::User, None, command, now_ms) {
            self.refused(&why, now_ms);
            return Err(format!("{}.", Text::NotHere.name()));
        }
        self.apply(Action::Select(Select::Track(seq)), now_ms);
        Ok(())
    }

    /// Tunes what the page was asked to choose a scale for, in one undo step:
    /// `file` is the scale's name, its text and its keyboard map's if it has
    /// one, with a zero between.
    ///
    /// # Errors
    /// What is wrong with the file, or the song cannot be changed.
    pub fn import_scale(&mut self, file: &str) -> Result<(), String> {
        let now_ms = self.ctx.input(|i| i.time) * 1000.0;
        self.ctx.request_repaint();
        let mut parts = file.split('\0');
        let (name, scale) = (parts.next(), parts.next());
        let (name, scale) = (name.unwrap_or_default(), scale.unwrap_or_default());
        let tuning = Tuning::read(name, scale, parts.next())?;
        let tunes = self.scale_for.ok_or(format!("{}.", Text::NotHere.name()))?;
        let command = tunes.to(Some(tuning.into()));
        if let Err(why) = self.session.apply(Actor::User, None, command, now_ms) {
            self.refused(&why, now_ms);
            return Err(format!("{}.", Text::NotHere.name()));
        }
        Ok(())
    }

    /// Has the sampler the page was asked to choose a sound for play all of
    /// `file`, which the page keeps, in one undo step.
    ///
    /// # Errors
    /// The song cannot be changed, has no room, or lost that sampler.
    pub fn load_sound(&mut self, file: SampleRef) -> Result<(), String> {
        let now_ms = self.ctx.input(|i| i.time) * 1000.0;
        self.ctx.request_repaint();
        let project = self.session.project();
        let asked = (self.loads).filter(|&(block, _)| {
            (project.topology().voice(block))
                .is_some_and(|v| crate::sound::plays(v.instrument.module))
        });
        let Some((sampler, new)) = asked else {
            return Err(format!("{}.", Text::SamplerGone.name()));
        };
        let file = titled(file);
        // One the browser has lost keeps its pieces, where the file holds
        // them; a take just recorded is no lost one.
        let lost =
            |file: &SampleRef| !new && matches!(self.studies.of(&file.hash), Some(Known::Missing));
        let found = project.stands_in(sampler, &file, lost).map(|recording| {
            let value = Some(file.clone());
            Command::SetRecording { recording, value }
        });
        let found = found.filter(|c| c.clone().apply(&mut project.clone()).is_ok());
        let command = match found {
            Some(Command::SetRecording { recording, .. })
                if project.recordings()[&recording].hash == file.hash =>
            {
                None
            }
            Some(found) => Some(found),
            None => Some(project.load(sampler, file)?),
        };
        self.studies.retry();
        let Some(command) = command else {
            return Ok(());
        };
        if let Err(why) = self.session.apply(Actor::User, None, command, now_ms) {
            self.refused(&why, now_ms);
            return Err(format!("{}.", Text::NotHere.name()));
        }
        Ok(())
    }

    /// Has a sampler track play all of `take`, which the page keeps, and
    /// shows it, in one undo step: the track in hand while it is a sampler
    /// without a sound, or else a new one.
    ///
    /// # Errors
    /// The song cannot be changed, or has no room.
    pub fn take_on_track(&mut self, mut take: SampleRef) -> Result<(), String> {
        let now_ms = self.ctx.input(|i| i.time) * 1000.0;
        self.ctx.request_repaint();
        self.studies.retry();
        let project = self.session.project();
        let name = project.free_track_name(Text::TakeName.name());
        take.name.clone_from(&name);
        let free = Focus::of(&self.session).map(|f| f.track).filter(|t| {
            (project.topology().voice(t.target))
                .is_some_and(|v| crate::sound::plays(v.instrument.module))
                && project.sound_of(t.target).is_none()
        });
        let (command, seq) = match free {
            Some(track) => (project.load(track.target, take)?, track.seq),
            None => new_sampler(project, &name, |then, track| then.load(track.target, take))?,
        };
        if let Err(why) = self.session.apply(Actor::User, None, command, now_ms) {
            self.refused(&why, now_ms);
            return Err(format!("{}.", Text::NotHere.name()));
        }
        self.apply(Action::Select(Select::Track(seq)), now_ms);
        Ok(())
    }

    /// The digest of a recording that shows and that the page should study
    /// for [`App::studied`]; each is asked for once.
    pub fn wants_study(&mut self) -> Option<String> {
        let hash = self.study.take()?;
        self.studies.set(&hash, Known::Asked);
        Some(hash)
    }

    /// Takes the study of the recording `hash`; none when the page does not
    /// have that recording.
    pub fn studied(&mut self, hash: &str, study: Option<Study>) {
        let known = study.map_or(Known::Missing, |s| Known::Studied(Arc::new(s)));
        self.studies.set(hash, known);
        self.ctx.request_repaint();
    }

    /// The song, or `track` alone, as a file: its name, and the song as JSON
    /// for the page to pack. None for a track that is gone.
    pub fn song_file(&self, track: Option<BlockId>) -> Option<(String, String)> {
        let project = self.session.project();
        let (name, song) = match track {
            Some(seq) => {
                let song = project.alone(seq)?;
                (song.tracks()[0].name.clone(), song.to_json())
            }
            None => (project.songs()[0].name.clone(), project.to_json()),
        };
        Some((export::file_name(&name, "confu"), song))
    }

    /// Nothing changes the song from here on, or stores it; `sheet` says
    /// why, now and at every edit.
    fn lock(&mut self, sheet: Sheet) {
        self.session.read_only(true);
        self.saving = None;
        self.locked = Some(sheet);
        self.sheet = Some(sheet);
        self.ctx.request_repaint();
    }

    /// Collects what this frame changed, and starts the next segment once
    /// this one is full or old.
    pub(super) fn store(&mut self, now_ms: f64) {
        let Some(saving) = &mut self.saving else {
            return;
        };
        let bytes = self.session.journal();
        if bytes.is_empty() {
            return;
        }
        if let Some(segment) = saving.next.take() {
            saving.due.segment = Some(segment);
            saving.since = now_ms;
        }
        saving.due.journal.extend(bytes);
        let full = (self.session.journaled()).is_none_or(|(n, size)| n >= STEPS || size >= BYTES);
        if full || now_ms - saving.since >= LASTS_MS {
            saving.next = Some(self.session.checkpoint());
        }
    }
}
