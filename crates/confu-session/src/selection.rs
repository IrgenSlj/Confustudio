//! What the person is working on (C9): the track and block in focus, the
//! pattern and bar the pads show, and the picked steps. It is never saved
//! and never undone. After every change the session fits it to the song,
//! so it never names a track, block or step that is gone.

use confu_song::{BAR_STEPS, BlockId, PATTERNS, Project, STEPS, Track};

/// Picked steps of the focused track's pattern, one bit each.
#[derive(Clone, Copy, Debug, Default, PartialEq, Eq)]
pub struct Picks(u64);

const _: () = assert!(STEPS <= u64::BITS as usize);

impl Picks {
    /// Whether `step` is picked.
    pub fn contains(self, step: usize) -> bool {
        step < STEPS && self.0 >> step & 1 == 1
    }

    /// Whether nothing is picked.
    pub fn is_empty(self) -> bool {
        self.0 == 0
    }

    /// The picked steps, first to last.
    pub fn iter(self) -> impl Iterator<Item = usize> {
        (0..STEPS).filter(move |&step| self.contains(step))
    }
}

/// One change to the selection.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum Select {
    /// Focus a track: its instrument shows, its picks clear.
    Track(BlockId),
    /// Show a block's controls: an instrument, an insert or the master.
    Block(BlockId),
    /// Edit another pattern; the picks clear.
    Pattern(usize),
    /// Show another bar of the focused track.
    Bar(usize),
    /// Pick a step of the focused track, or let it go.
    Pick(usize, bool),
    /// Let every step go.
    Unpick,
}

/// The selection. See the module documentation.
#[derive(Clone, Debug, Default, PartialEq, Eq)]
pub struct Selection {
    track: Option<BlockId>,
    /// Where the focused track was last seen, so removing it focuses its
    /// neighbour.
    position: usize,
    block: Option<BlockId>,
    pattern: usize,
    bar: usize,
    picks: Picks,
}

impl Selection {
    /// The first track of `song`, its instrument, pattern 1, bar 1.
    pub fn new(project: &Project) -> Self {
        let mut selection = Self::default();
        selection.fit(project);
        selection
    }

    /// The focused track; none only when the song has no tracks.
    pub fn track(&self) -> Option<BlockId> {
        self.track
    }

    /// The block whose controls show: the focused track's instrument
    /// unless another block was chosen since.
    pub fn block(&self) -> Option<BlockId> {
        self.block
    }

    /// The pattern being edited.
    pub fn pattern(&self) -> usize {
        self.pattern
    }

    /// The bar the pads show, within the focused track's length.
    pub fn bar(&self) -> usize {
        self.bar
    }

    /// The picked steps, all within the focused track's length.
    pub fn picks(&self) -> Picks {
        self.picks
    }

    /// Applies `change`, if `song` has what it names. Returns whether the
    /// selection changed.
    pub fn apply(&mut self, project: &Project, change: Select) -> bool {
        let before = self.clone();
        let track = self.track.and_then(|id| find(project, id).map(|(_, t)| t));
        match change {
            Select::Track(id) => {
                if let Some((position, track)) = find(project, id)
                    && self.track != Some(id)
                {
                    self.track = Some(id);
                    self.position = position;
                    self.block = Some(track.target);
                    self.picks = Picks::default();
                    self.bar = self.bar.min(bars(track) - 1);
                }
            }
            Select::Block(id) => {
                if project.topology().blocks().any(|block| block.id == id) {
                    self.block = Some(id);
                }
            }
            Select::Pattern(pattern) => {
                if pattern < PATTERNS && pattern != self.pattern {
                    self.pattern = pattern;
                    self.picks = Picks::default();
                }
            }
            Select::Bar(bar) => {
                if track.is_some_and(|track| bar < bars(track)) {
                    self.bar = bar;
                }
            }
            Select::Pick(step, on) => {
                if track.is_some_and(|track| step < track.length as usize) {
                    let bit = 1 << step;
                    self.picks.0 = if on {
                        self.picks.0 | bit
                    } else {
                        self.picks.0 & !bit
                    };
                }
            }
            Select::Unpick => self.picks = Picks::default(),
        }
        *self != before
    }

    /// Fits the selection to `song` after it changed: a removed track
    /// gives way to its neighbour, a removed block to the track's
    /// instrument, and picks and the bar stay within the track's length.
    pub fn fit(&mut self, project: &Project) {
        let tracks = project.tracks();
        let found = self.track.and_then(|id| find(project, id));
        let (position, track) = match found {
            Some(found) => found,
            None if tracks.is_empty() => {
                *self = Self {
                    pattern: self.pattern,
                    ..Self::default()
                };
                return;
            }
            None => {
                let position = self.position.min(tracks.len() - 1);
                self.picks = Picks::default();
                self.block = None;
                (position, &tracks[position])
            }
        };
        self.track = Some(track.seq);
        self.position = position;
        if !self
            .block
            .is_some_and(|id| project.topology().blocks().any(|block| block.id == id))
        {
            self.block = Some(track.target);
        }
        let length = track.length as usize;
        if length < STEPS {
            self.picks.0 &= (1 << length) - 1;
        }
        self.bar = self.bar.min(bars(track) - 1);
    }
}

fn find(project: &Project, id: BlockId) -> Option<(usize, &Track)> {
    project
        .tracks()
        .iter()
        .enumerate()
        .find(|(_, track)| track.seq == id)
}

/// Bars a track shows: at least one.
fn bars(track: &Track) -> usize {
    (track.length as usize).div_ceil(BAR_STEPS).max(1)
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::{Actor, Session};
    use alloc::vec::Vec;
    use confu_song::{BARS, Command, TopologyEdit};

    struct Rng(u64);

    impl Rng {
        fn below(&mut self, n: usize) -> usize {
            self.0 ^= self.0 << 13;
            self.0 ^= self.0 >> 7;
            self.0 ^= self.0 << 17;
            (self.0 % n as u64) as usize
        }

        fn pick(&mut self, ids: &[BlockId]) -> BlockId {
            match ids.len() {
                0 => self.below(64) as BlockId,
                n => ids[self.below(n)],
            }
        }
    }

    /// What must hold whenever the session is at rest.
    fn assert_fits(session: &Session) {
        let project = session.project();
        let s = session.selection();
        assert!(s.pattern() < PATTERNS);
        let Some(id) = s.track() else {
            assert!(
                project.tracks().is_empty(),
                "a song with tracks focuses one"
            );
            assert!(s.picks().is_empty());
            return;
        };
        let (_, track) = find(project, id).expect("the focused track exists");
        let block = s.block().expect("a focused track shows a block");
        assert!(
            project.topology().blocks().any(|b| b.id == block),
            "block {block} is gone"
        );
        assert!(s.picks().iter().all(|step| step < track.length as usize));
        assert!(s.bar() < bars(track));
        let mut again = s.clone();
        again.fit(project);
        assert_eq!(&again, s, "fitting twice changes nothing");
    }

    /// C9: whatever the edits, undos and selection changes, the selection
    /// names only what the song has.
    #[test]
    fn pattern_c9_the_selection_never_names_what_is_gone() {
        let mut session = Session::new(Project::factory());
        let mut rng = Rng(0x9e37_79b9_7f4a_7c15);
        let (mut lost_track, mut lost_block, mut lost_picks, mut emptied) = (0, 0, 0, 0);
        for n in 0..6000 {
            let project = session.project();
            let tracks: Vec<BlockId> = project.tracks().iter().map(|t| t.seq).collect();
            let blocks: Vec<BlockId> = project.topology().blocks().map(|b| b.id).collect();
            let before = session.selection().clone();
            let focused = before.track().unwrap_or(0);
            let now = f64::from(n) * 1000.0;
            let edit = |command| (Actor::User, None, command, now, false);
            let (actor, base, command, now, coalesce) = match rng.below(12) {
                0 => {
                    session.select(Select::Track(rng.pick(&tracks)));
                    continue;
                }
                1 => {
                    session.select(Select::Block(rng.pick(&blocks)));
                    continue;
                }
                2 => {
                    session.select(Select::Pattern(rng.below(PATTERNS + 2)));
                    continue;
                }
                3 => {
                    session.select(Select::Bar(rng.below(BARS + 1)));
                    continue;
                }
                4 | 5 => {
                    session.select(Select::Pick(rng.below(STEPS + 4), rng.below(4) > 0));
                    continue;
                }
                6 => edit(Command::SetLength {
                    track: focused,
                    length: 1 + rng.below(STEPS) as u32,
                }),
                7 => edit(Command::Topology(TopologyEdit::RemoveTrack(focused))),
                8 => edit(Command::Topology(TopologyEdit::RemoveBlock(
                    before.block().unwrap_or(0),
                ))),
                9 | 10 => {
                    session.undo(Actor::User).unwrap();
                    assert_fits(&session);
                    continue;
                }
                _ => {
                    session.redo(Actor::User).unwrap();
                    assert_fits(&session);
                    continue;
                }
            };
            if session.apply(actor, base, command, now, coalesce).is_ok() {
                let after = session.selection();
                lost_track += usize::from(after.track() != before.track());
                lost_block += usize::from(after.block() != before.block());
                lost_picks += usize::from(after.picks() != before.picks());
                emptied += usize::from(after.track().is_none());
            }
            assert_fits(&session);
        }
        assert!(
            lost_track > 0 && lost_block > 0 && lost_picks > 0 && emptied > 0,
            "every fit was exercised: {lost_track} {lost_block} {lost_picks} {emptied}"
        );
    }

    #[test]
    fn pattern_c9_a_removed_track_gives_way_to_its_neighbour() {
        let mut session = Session::new(Project::factory());
        let ids: Vec<BlockId> = session.project().tracks().iter().map(|t| t.seq).collect();
        assert_eq!(session.selection().track(), Some(ids[0]));
        assert!(session.select(Select::Track(ids[2])));
        assert!(!session.select(Select::Track(ids[2])), "no change");
        assert!(!session.select(Select::Track(999)), "no such track");
        assert!(!session.select(Select::Pick(30, true)), "past the length");
        let lengthen = Command::SetLength {
            track: ids[2],
            length: 32,
        };
        session
            .apply(Actor::User, None, lengthen, 0.0, false)
            .unwrap();
        for step in [1, 9, 30] {
            assert!(session.select(Select::Pick(step, true)));
        }
        assert!(session.select(Select::Bar(1)));
        let shorten = Command::SetLength {
            track: ids[2],
            length: 8,
        };
        session
            .apply(Actor::User, None, shorten, 0.0, false)
            .unwrap();
        let s = session.selection();
        assert_eq!(s.picks().iter().collect::<Vec<_>>(), [1]);
        assert_eq!(s.bar(), 0);
        let remove = Command::Topology(TopologyEdit::RemoveTrack(ids[2]));
        session
            .apply(Actor::User, None, remove, 0.0, false)
            .unwrap();
        let s = session.selection();
        assert_eq!(s.track(), Some(ids[3]), "the next track takes its place");
        let target = session.project().tracks()[2].target;
        assert_eq!(s.block(), Some(target));
        assert!(s.picks().is_empty());
    }
}
