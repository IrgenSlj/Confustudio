//! The recordings of the song at hand, as canonical PCM by their digest: the
//! ones its file holds, and those taken in since.

use std::collections::BTreeMap;
use std::sync::{Arc, Mutex, MutexGuard, PoisonError};

use confu_assets::{Key, Sample, parse_key, sha256};
use confu_song::Project;

/// The most it holds, in bytes: every recording of eight full songs. Undo
/// brings a recording back, so none goes before the end.
const MOST: usize = 8 * confu_assets::MAX_PROJECT_BYTES;

type Sounds = BTreeMap<Key, Arc<Vec<u8>>>;

/// Shared by the thread that owns the song and the one that runs its jobs.
#[derive(Clone, Default)]
pub struct Media(Arc<Mutex<Sounds>>);

impl Media {
    /// The recordings of `project` that `bytes`, the file it came in, holds.
    pub fn of(bytes: &[u8], project: &Project) -> Self {
        let sounds = confu_legacy::file::sounds(bytes, project).into_iter();
        let sounds = sounds.filter_map(|s| Some((s.key, Arc::new(s.open(bytes)?))));
        Self(Arc::new(Mutex::new(sounds.collect())))
    }

    fn sounds(&self) -> MutexGuard<'_, Sounds> {
        self.0.lock().unwrap_or_else(PoisonError::into_inner)
    }

    /// Takes in a recording and gives its digest.
    pub fn keep(&self, pcm: Vec<u8>) -> Result<Key, String> {
        let key = sha256::digest(&pcm);
        let mut sounds = self.sounds();
        let held: usize = sounds.values().map(|s| s.len()).sum();
        if !sounds.contains_key(&key) && held + pcm.len() > MOST {
            return Err(format!("more than {} MB of recordings", MOST >> 20));
        }
        sounds.entry(key).or_insert_with(|| Arc::new(pcm));
        Ok(key)
    }

    /// The PCM of each recording `project` has, once, as far as it is here.
    pub fn played(&self, project: &Project) -> Sounds {
        let sounds = self.sounds();
        let keys = (project.recordings().values()).filter_map(|r| parse_key(&r.hash));
        keys.filter_map(|key| Some((key, sounds.get(&key)?.clone())))
            .collect()
    }

    /// Those recordings for an engine to play.
    pub fn samples(&self, project: &Project) -> Result<Vec<(Key, Sample)>, &'static str> {
        (self.played(project).into_iter())
            .map(|(key, pcm)| Ok((key, Sample::from_canonical(&pcm)?)))
            .collect()
    }
}
