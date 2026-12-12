//! Performance mutes and solos: the tracks the player silences while the
//! song plays. Never saved and never an edit, so never undone: the song
//! stays as written (CLAUDE.md, live gestures out of saved data). A
//! silenced track's sequencer stops triggering; its sounding notes end on
//! their own.
//!
//! Muting a track clears every solo, and soloing one clears every mute,
//! so one rule is ever in force: the muted tracks, or all but the soloed.

use alloc::collections::BTreeSet;

use confu_song::{BlockId, Project};

/// The muted and soloed tracks, by their sequencer's id.
#[derive(Clone, Debug, Default, PartialEq, Eq)]
pub struct Mutes {
    muted: BTreeSet<BlockId>,
    solo: BTreeSet<BlockId>,
}

impl Mutes {
    /// Mutes `tracks`, or lets them play when every one is muted.
    pub fn mute(&mut self, tracks: &[BlockId]) {
        if tracks.iter().all(|t| self.muted.contains(t)) {
            for t in tracks {
                self.muted.remove(t);
            }
        } else {
            self.muted.extend(tracks);
            self.solo.clear();
        }
    }

    /// Solos `tracks` beside those soloed already, or takes them out of
    /// the solo when every one is in it.
    pub fn solo(&mut self, tracks: &[BlockId]) {
        if tracks.iter().all(|t| self.solo.contains(t)) {
            for t in tracks {
                self.solo.remove(t);
            }
        } else {
            self.solo.extend(tracks);
            self.muted.clear();
        }
    }

    /// Whether `track` is muted.
    pub fn muted(&self, track: BlockId) -> bool {
        self.muted.contains(&track)
    }

    /// Whether `track` is soloed.
    pub fn soloed(&self, track: BlockId) -> bool {
        self.solo.contains(&track)
    }

    /// Whether `track` is silent: muted, or left out of a solo.
    pub fn silenced(&self, track: BlockId) -> bool {
        self.muted.contains(&track) || (!self.solo.is_empty() && !self.solo.contains(&track))
    }

    /// Forgets the tracks `project` no longer has, so a deleted track's
    /// solo cannot silence the rest.
    pub fn keep(&mut self, project: &Project) {
        let has = |id: &BlockId| project.tracks().iter().any(|t| t.seq == *id);
        self.muted.retain(has);
        self.solo.retain(has);
    }

    /// Lets every track play.
    pub fn clear(&mut self) {
        self.muted.clear();
        self.solo.clear();
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn a_mute_toggles_and_clears_the_solo() {
        let mut m = Mutes::default();
        m.solo(&[1]);
        assert!(m.silenced(2) && !m.silenced(1));
        m.mute(&[2]);
        assert!(m.muted(2) && !m.soloed(1));
        assert!(m.silenced(2) && !m.silenced(1), "only the mute rules");
        m.mute(&[2]);
        assert_eq!(m, Mutes::default());
    }

    #[test]
    fn a_group_mutes_unless_all_of_it_is_muted() {
        let mut m = Mutes::default();
        m.mute(&[1]);
        m.mute(&[1, 2]);
        assert!(m.muted(1) && m.muted(2), "partly muted: all mute");
        m.mute(&[1, 2]);
        assert!(!m.muted(1) && !m.muted(2));
    }

    #[test]
    fn solos_add_up_and_clear_the_mutes() {
        let mut m = Mutes::default();
        m.mute(&[3]);
        m.solo(&[1]);
        m.solo(&[2]);
        assert!(!m.muted(3) && m.silenced(3));
        assert!(!m.silenced(1) && !m.silenced(2));
        m.solo(&[1]);
        assert!(m.silenced(1) && !m.silenced(2));
        m.solo(&[2]);
        assert!(!m.silenced(1) && !m.silenced(3), "no solo: all play");
    }

    #[test]
    fn a_deleted_tracks_solo_is_forgotten() {
        let project = Project::factory();
        let tracks: alloc::vec::Vec<_> = project.tracks().iter().map(|t| t.seq).collect();
        let gone = tracks.iter().max().unwrap() + 1000;
        let mut m = Mutes::default();
        m.solo(&[gone]);
        assert!(m.silenced(tracks[0]));
        m.keep(&project);
        assert!(!m.silenced(tracks[0]));
    }
}
