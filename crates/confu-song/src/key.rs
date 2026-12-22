//! What a pedal with a key follows in place of its own input: a track's
//! notes, a track's sound or a return's.
//!
//! A track's sound is the end of its voice's chain, before the channel, so
//! a muted kick still ducks. A return's is its pedal's output. A return is
//! made of what the tracks and the groups send, so it keys only the
//! master's pedals and other returns: anywhere else the sound would run in
//! a circle, a block late. For the same reason no track and no return can
//! follow itself, directly or through others.

use alloc::format;
use alloc::string::{String, ToString};
use alloc::vec::Vec;

use crate::project::{Track, descriptor};
use crate::topology::{Block, BlockId, Chain, Topology};

/// What a pedal with a key follows.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum KeySource {
    /// A track's notes, by track ID.
    Notes(BlockId),
    /// A track's sound, by track ID.
    Sound(BlockId),
    /// A return's sound, by its send (A = 0).
    Return(usize),
}

/// Whether a module takes a key.
pub fn takes_key(module: &str) -> bool {
    descriptor(module).is_some_and(|d| d.inputs.iter().any(|p| p.id == "key_l"))
}

impl Topology {
    /// Whether the insert `block` can follow `key`, the other keys staying
    /// as they are.
    pub fn may_key(&self, tracks: &[Track], block: BlockId, key: KeySource) -> bool {
        let mut other = self.clone();
        for effect in other.chains_mut().flatten().filter(|e| e.id == block) {
            effect.key = Some(key);
        }
        other.check_keys(tracks).is_ok()
    }

    /// Checks every key.
    pub(crate) fn check_keys(&self, tracks: &[Track]) -> Result<(), String> {
        for (chain, effect, key) in self.keyed() {
            fault(self, tracks, chain, &effect, key)?;
        }
        if self.circles(tracks).is_empty() {
            Ok(())
        } else {
            Err("a key would make a sound follow itself".to_string())
        }
    }

    /// Drops the keys an edit elsewhere has broken: their track or return
    /// is gone, or the sound would now run in a circle.
    pub(crate) fn settle_keys(&mut self, tracks: &[Track]) {
        let broken: Vec<_> = (self.keyed())
            .filter(|&(chain, effect, key)| fault(self, tracks, chain, &effect, key).is_err())
            .map(|(_, effect, _)| effect.id)
            .collect();
        self.unkey(&broken);
        loop {
            let circles = self.circles(tracks);
            let last = (self.keyed())
                .filter(|&(chain, _, key)| {
                    source(self, tracks, key).is_some_and(|from| circles.contains(&(from, chain)))
                })
                .last();
            let Some((_, effect, _)) = last else {
                return;
            };
            self.unkey(&[effect.id]);
        }
    }

    fn unkey(&mut self, blocks: &[BlockId]) {
        for effect in self.chains_mut().flatten() {
            if blocks.contains(&effect.id) {
                effect.key = None;
            }
        }
    }

    /// Every insert with a key, and its chain.
    fn keyed(&self) -> impl Iterator<Item = (Chain, Block, KeySource)> {
        let voices = (self.voices.iter()).map(|v| (Chain::Voice(v.instrument.id), &v.effects));
        let groups = (self.groups.iter()).map(|g| (Chain::Group(g.strip.id), &g.effects));
        let returns = (self.returns.iter()).map(|r| (Chain::Return(r.send), &r.effects));
        voices
            .chain(groups)
            .chain([(Chain::Master, &self.master)])
            .chain(returns)
            .flat_map(|(chain, effects)| {
                (effects.iter()).filter_map(move |e| Some((chain, *e, e.key?)))
            })
    }

    /// The keys, as chain feeds chain, that lie on a circle.
    fn circles(&self, tracks: &[Track]) -> Vec<(Chain, Chain)> {
        let mut feeds: Vec<_> = (self.keyed())
            .filter_map(|(chain, _, key)| Some((source(self, tracks, key)?, chain)))
            .collect();
        // What nothing feeds, or feeds nothing, is on none.
        loop {
            let on: Vec<_> = (feeds.iter().copied())
                .filter(|(from, to)| {
                    feeds.iter().any(|(_, fed)| fed == from)
                        && feeds.iter().any(|(feeding, _)| feeding == to)
                })
                .collect();
            if on.len() == feeds.len() {
                return on;
            }
            feeds = on;
        }
    }
}

/// The chain whose sound `key` is; none for notes.
fn source(topology: &Topology, tracks: &[Track], key: KeySource) -> Option<Chain> {
    match key {
        KeySource::Notes(_) => None,
        KeySource::Sound(id) => {
            let track = tracks.iter().find(|track| track.seq == id)?;
            Some(Chain::Voice(track.target))
        }
        KeySource::Return(send) => topology.return_on(send).map(|_| Chain::Return(send)),
    }
}

/// What is wrong with `effect` in `chain` following `key`, circles aside.
fn fault(
    topology: &Topology,
    tracks: &[Track],
    chain: Chain,
    effect: &Block,
    key: KeySource,
) -> Result<(), String> {
    // A missing pedal keeps its key for the build that knows it.
    if !effect.is_missing() && !takes_key(effect.module) {
        return Err(format!("{} takes no key", effect.module));
    }
    match key {
        KeySource::Notes(id) | KeySource::Sound(id) => {
            if !tracks.iter().any(|track| track.seq == id) {
                return Err(format!("key track {id} does not exist"));
            }
        }
        KeySource::Return(send) => {
            if topology.return_on(send).is_none() {
                return Err(format!("no return on key send {send}"));
            }
            if !matches!(chain, Chain::Master | Chain::Return(_)) {
                return Err("a return keys only the master's pedals and other returns".into());
            }
        }
    }
    Ok(())
}
