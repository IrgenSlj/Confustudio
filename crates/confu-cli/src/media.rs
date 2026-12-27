//! The recordings of the song at hand, packed as a song's file keeps them:
//! the ones it came with, and those taken in since. A save copies them, and
//! only what plays them unpacks them.

use std::collections::BTreeMap;
use std::sync::{Arc, Mutex, MutexGuard, PoisonError};

use confu_assets::{Key, Sample, parse_key, sha256};
use confu_media::recording;
use confu_song::Project;

/// The most it holds, in bytes: two full songs, were nothing packed. Undo
/// brings a recording back, so none goes before the end.
const MOST: usize = 2 * confu_assets::MAX_PROJECT_BYTES;

/// Recordings as files, by their digest.
type Files = BTreeMap<Key, Arc<Vec<u8>>>;

/// Shared by the thread that owns the song and the one that runs its jobs.
#[derive(Clone, Default)]
pub struct Media(Arc<Mutex<Files>>);

impl Media {
    /// The recordings of `project` that `bytes`, the file it came in, holds.
    pub fn of(bytes: &[u8], project: &Project) -> Self {
        let sounds = confu_legacy::file::sounds(bytes, project).into_iter();
        let files = sounds.filter_map(|s| Some((s.key, Arc::new(s.file(bytes)?.to_vec()))));
        Self(Arc::new(Mutex::new(files.collect())))
    }

    fn files(&self) -> MutexGuard<'_, Files> {
        self.0.lock().unwrap_or_else(PoisonError::into_inner)
    }

    /// Takes in a recording from its canonical PCM.
    pub fn keep(&self, pcm: &[u8]) -> Result<(), String> {
        let key = sha256::digest(pcm);
        if self.files().contains_key(&key) {
            return Ok(());
        }
        let (_, file) = recording::pack(pcm)?;
        let mut files = self.files();
        let held: usize = files.values().map(|file| file.len()).sum();
        if held + file.len() > MOST {
            return Err(format!("more than {} MB of recordings", MOST >> 20));
        }
        files.insert(key, Arc::new(file));
        Ok(())
    }

    /// References whose packed recording is absent. Does not unpack samples.
    pub fn missing(&self, project: &Project) -> Vec<u32> {
        let files = self.files();
        Self::absent(project, |key| files.contains_key(key))
    }

    /// Check the references against the files on hand or the decoded samples.
    pub fn absent(project: &Project, present: impl Fn(&Key) -> bool) -> Vec<u32> {
        project
            .recordings()
            .iter()
            .filter_map(|(&id, recording)| {
                let found = parse_key(&recording.hash).as_ref().is_some_and(&present);
                (!found).then_some(id)
            })
            .collect()
    }

    /// The file of each recording `project` has, once, as far as it is here.
    pub fn played(&self, project: &Project) -> Files {
        let files = self.files();
        let keys = (project.recordings().values()).filter_map(|r| parse_key(&r.hash));
        keys.filter_map(|key| Some((key, files.get(&key)?.clone())))
            .collect()
    }

    /// Those recordings for an engine to play. One that is not what its
    /// digest says is left out.
    pub fn samples(&self, project: &Project) -> Result<Vec<(Key, Sample)>, &'static str> {
        let unpacked = (self.played(project).into_iter()).filter_map(|(key, file)| {
            let pcm = recording::unpack(&file).ok()?;
            (sha256::digest(&pcm) == key).then_some((key, pcm))
        });
        unpacked
            .map(|(key, pcm)| Ok((key, Sample::from_canonical(&pcm)?)))
            .collect()
    }
}
