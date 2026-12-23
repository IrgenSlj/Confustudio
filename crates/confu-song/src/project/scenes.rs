//! The scenes and the two the fader goes between.

use alloc::collections::BTreeMap;
use alloc::string::String;

use confu_json::Value;

use super::Project;
use crate::write;

/// Scenes per project.
pub const SCENES: usize = 16;
/// The scenes every save writes, all that formats before v22 had. The
/// later ones are written once one of them holds something.
pub(super) const FIRST: usize = 8;

/// A scene: param values for some blocks (block ID → param ID →
/// value). Morphing between two scenes moves exactly the params either one
/// holds; the rest keep their song value.
#[derive(Clone, Debug, Default, PartialEq)]
pub struct Scene {
    /// Block ID → param ID → value. Never holds an empty map.
    pub params: BTreeMap<u32, BTreeMap<String, f64>>,
}

impl Scene {
    /// Its lock on `block`'s param `id`, if it holds one.
    pub fn lock(&self, block: u32, id: &str) -> Option<f64> {
        self.params.get(&block)?.get(id).copied()
    }

    /// Its locks as the song file writes them.
    pub fn to_value(&self) -> Value {
        write::params(&self.params)
    }

    /// Locks `block`'s param `id` at `value`, or lets it go.
    pub(crate) fn set(&mut self, block: u32, id: String, value: Option<f64>) {
        match value {
            Some(value) => {
                self.params.entry(block).or_default().insert(id, value);
            }
            None => {
                if let Some(held) = self.params.get_mut(&block) {
                    held.remove(&id);
                    if held.is_empty() {
                        self.params.remove(&block);
                    }
                }
            }
        }
    }
}

impl Project {
    /// `scene` with the locks this song has a param for.
    pub fn fitting(&self, scene: &Scene) -> Scene {
        let mut params = scene.params.clone();
        for (&block, held) in &mut params {
            held.retain(|id, value| self.check_param(block, id, *value).is_ok());
        }
        params.retain(|_, held| !held.is_empty());
        Scene { params }
    }
}

/// An end of the scenes' fader.
#[derive(Clone, Copy, Debug, PartialEq, Eq, Hash)]
pub enum End {
    /// Where the fader starts.
    A,
    /// Where it goes.
    B,
}

impl End {
    /// Both, as the fader runs.
    pub const ALL: [Self; 2] = [Self::A, Self::B];
    /// What a command calls them, in [`Self::ALL`]'s order.
    pub const NAMES: [&'static str; 2] = ["a", "b"];

    /// Its place in [`Self::ALL`].
    pub fn index(self) -> usize {
        self as usize
    }
}
