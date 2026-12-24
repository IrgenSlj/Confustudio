//! The studies of the song's recordings that the page has made: what a
//! picture of one draws and what it is cut by. The PCM stays with the page.

use std::sync::Arc;

use confu_assets::study::Study;

use crate::cuts::Before;

/// Studies kept, the newest: about 3 KB each.
const MOST: usize = 32;

/// What is known of a recording.
#[derive(Clone, Debug)]
pub enum Known {
    /// The page was asked.
    Asked,
    /// This browser does not have it.
    Missing,
    /// Its study.
    Studied(Arc<Study>),
}

/// The studies, by the recordings' digests in letters, and what fitting a
/// recording by its study changed.
#[derive(Debug, Default)]
pub struct Studies {
    known: Vec<(String, Known)>,
    before: Vec<Before>,
}

impl Studies {
    /// What is known of the recording `hash`; none before it was asked for.
    pub fn of(&self, hash: &str) -> Option<&Known> {
        (self.known.iter().find(|(h, _)| h == hash)).map(|(_, k)| k)
    }

    /// The study of `hash`, once it is there.
    pub fn get(&self, hash: &str) -> Option<&Arc<Study>> {
        match self.of(hash)? {
            Known::Studied(study) => Some(study),
            Known::Asked | Known::Missing => None,
        }
    }

    /// Keeps what is `known` of `hash`, in place of what was.
    pub fn set(&mut self, hash: &str, known: Known) {
        self.known.retain(|(h, _)| h != hash);
        if self.known.len() == MOST {
            self.known.remove(0);
        }
        self.known.push((hash.to_owned(), known));
    }

    /// Asks again for what was missing: it may be there now.
    pub fn retry(&mut self) {
        self.known.retain(|(_, k)| !matches!(k, Known::Missing));
    }

    /// The pieces and settings kept from before a fit, by what `is` it.
    pub fn before(&self, is: impl Fn(&Before) -> bool) -> Option<&Before> {
        self.before.iter().find(|b| is(b))
    }

    /// Keeps them, in place of those of the same fit.
    pub fn keep(&mut self, before: Before) {
        self.before.retain(|b| !b.same(&before));
        if self.before.len() == MOST {
            self.before.remove(0);
        }
        self.before.push(before);
    }
}
