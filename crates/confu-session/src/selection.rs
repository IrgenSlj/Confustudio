//! What the person is working on (C9): the song and pattern in focus, the
//! track and block in focus, the bar the pads show, and the picked steps.
//! It is never saved and never undone. After every change the session fits
//! it to the project, so it never names a song, pattern, track, block or
//! step that is gone.

use confu_song::{BlockId, Chain, Pages, PatternId, Project, STEPS, SongId, Track};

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
    /// Focus a track: its instrument shows. Another track's picks clear.
    Track(BlockId),
    /// Show a block's controls: an instrument, an insert or the master.
    Block(BlockId),
    /// Edit another pattern; the picks clear.
    Pattern(PatternId),
    /// Arrange another song.
    Song(SongId),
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
    song: Focus<SongId>,
    pattern: Focus<PatternId>,
    track: Option<BlockId>,
    /// Where the focused track was last seen, so removing it focuses its
    /// neighbour.
    position: usize,
    block: Option<BlockId>,
    /// The chain the block was last seen in, so removing it stays on its
    /// return, its group or the master.
    chain: Option<Chain>,
    bar: usize,
    picks: Picks,
}

/// A focused song or pattern, and where it was last seen in display order,
/// so removing it focuses its neighbour.
#[derive(Clone, Copy, Debug, Default, PartialEq, Eq)]
pub(crate) struct Focus<Id> {
    pub(crate) id: Id,
    position: usize,
}

impl<Id: Copy + PartialEq> Focus<Id> {
    /// `id`, if `ids` holds it.
    pub(crate) fn of(id: Id, mut ids: impl Iterator<Item = Id>) -> Option<Self> {
        let position = ids.position(|i| i == id)?;
        Some(Self { id, position })
    }

    /// Keeps the focus if `ids` still holds it, else takes the neighbour.
    /// Returns whether it moved.
    pub(crate) fn fit(&mut self, ids: impl ExactSizeIterator<Item = Id>) -> bool {
        let len = ids.len();
        let mut fallback = None;
        let at = self.position.min(len.saturating_sub(1));
        for (position, id) in ids.enumerate() {
            if id == self.id {
                self.position = position;
                return false;
            }
            if position == at {
                fallback = Some(id);
            }
        }
        match fallback {
            Some(id) => {
                *self = Self { id, position: at };
                true
            }
            None => false,
        }
    }
}

impl Selection {
    /// The first song, pattern and track of `project`, the track's
    /// instrument, bar 1.
    pub fn new(project: &Project) -> Self {
        let mut selection = Self::default();
        selection.song.id = project.songs()[0].id;
        selection.pattern.id = project.patterns()[0].id;
        selection.fit(project);
        selection
    }

    /// The song being arranged.
    pub fn song(&self) -> SongId {
        self.song.id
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
    pub fn pattern(&self) -> PatternId {
        self.pattern.id
    }

    /// The bar the pads show, within the focused track's length: a page of
    /// [`Selection::pages`], so a bar longer than the pads takes two.
    pub fn bar(&self) -> usize {
        self.bar
    }

    /// The pages the pattern being edited shows in the song being arranged.
    pub fn pages(&self, project: &Project) -> Pages {
        let song = project.song(self.song.id);
        song.map_or_else(Pages::default, |song| {
            Pages::of(song.signature_of(self.pattern.id))
        })
    }

    /// The picked steps, all within the focused track's length.
    pub fn picks(&self) -> Picks {
        self.picks
    }

    /// Applies `change`, if `project` has what it names. Returns whether the
    /// selection changed.
    pub fn apply(&mut self, project: &Project, change: Select) -> bool {
        let before = self.clone();
        let topology = project.topology();
        let track = self.track.and_then(|id| find(project, id).map(|(_, t)| t));
        let steps = track.map_or(0, |track| length(project, track, self.pattern.id));
        let pages = self.pages(project);
        match change {
            Select::Track(id) => {
                if let Some((position, track)) = find(project, id) {
                    self.block = Some(track.target);
                    self.chain = topology.chain_of(track.target);
                    if self.track != Some(id) {
                        self.track = Some(id);
                        self.position = position;
                        self.picks = Picks::default();
                        let length = length(project, track, self.pattern.id);
                        self.bar = self.bar.min(pages.count(length) - 1);
                    }
                }
            }
            Select::Block(id) => {
                if topology.blocks().any(|block| block.id == id) {
                    self.block = Some(id);
                    self.chain = topology.chain_of(id);
                }
            }
            Select::Pattern(id) => {
                let ids = project.patterns().iter().map(|p| p.id);
                if let Some(position) = ids.clone().position(|p| p == id)
                    && id != self.pattern.id
                {
                    self.pattern = Focus { id, position };
                    self.picks = Picks::default();
                    self.fit(project);
                }
            }
            Select::Song(id) => {
                let ids = project.songs().iter().map(|s| s.id);
                if let Some(position) = ids.clone().position(|s| s == id) {
                    self.song = Focus { id, position };
                    self.fit(project);
                }
            }
            Select::Bar(bar) => {
                if track.is_some() && bar < pages.count(steps) {
                    self.bar = bar;
                }
            }
            Select::Pick(step, on) => {
                if step < steps {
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

    /// Fits the selection to `project` after it changed: a removed song,
    /// pattern or track gives way to its neighbour, a removed block to what
    /// its return, its group or the master still has, else to the track's
    /// instrument, and picks and the bar stay within the length of the
    /// track's sequence.
    pub fn fit(&mut self, project: &Project) {
        self.song.fit(project.songs().iter().map(|s| s.id));
        if self.pattern.fit(project.patterns().iter().map(|p| p.id)) {
            self.picks = Picks::default();
        }
        let tracks = project.tracks();
        let found = self.track.and_then(|id| find(project, id));
        let (position, track) = match found {
            Some(found) => found,
            None if tracks.is_empty() => {
                *self = Self {
                    song: self.song,
                    pattern: self.pattern,
                    ..Self::default()
                };
                return;
            }
            None => {
                let position = self.position.min(tracks.len() - 1);
                self.picks = Picks::default();
                self.block = None;
                self.chain = None;
                (position, &tracks[position])
            }
        };
        self.track = Some(track.seq);
        self.position = position;
        let topology = project.topology();
        let stays = |id: &BlockId| topology.blocks().any(|block| block.id == *id);
        self.block = (self.block.filter(stays))
            .or_else(|| match self.chain? {
                Chain::Master => Some(topology.bus),
                Chain::Group(strip) => topology.group(strip).map(|g| g.strip.id),
                Chain::Return(send) => Some(topology.return_on(send)?.effects.first()?.id),
                Chain::Voice(_) => None,
            })
            .or(Some(track.target));
        self.chain = self.block.and_then(|id| topology.chain_of(id));
        let length = length(project, track, self.pattern.id);
        if length < STEPS {
            self.picks.0 &= (1 << length) - 1;
        }
        self.bar = self.bar.min(self.pages(project).count(length) - 1);
    }
}

fn find(project: &Project, id: BlockId) -> Option<(usize, &Track)> {
    project
        .tracks()
        .iter()
        .enumerate()
        .find(|(_, track)| track.seq == id)
}

/// Steps of `track`'s sequence in `pattern`.
fn length(project: &Project, track: &Track, pattern: PatternId) -> usize {
    project
        .sequence(track.seq, pattern)
        .map_or(0, |sequence| sequence.length as usize)
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::{Actor, Session};
    use alloc::vec::Vec;
    use confu_sdk::Signature;
    use confu_song::{Command, MAX_PATTERNS, TopologyEdit};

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
        assert!(project.pattern(s.pattern()).is_some(), "the pattern exists");
        assert!(project.song(s.song()).is_some(), "the song exists");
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
        let length = length(project, track, s.pattern());
        assert!(s.picks().iter().all(|step| step < length));
        assert!(s.bar() < s.pages(project).count(length));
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
        let mut lost_pattern = 0;
        for n in 0..6000 {
            let project = session.project();
            let tracks: Vec<BlockId> = project.tracks().iter().map(|t| t.seq).collect();
            let blocks: Vec<BlockId> = project.topology().blocks().map(|b| b.id).collect();
            let before = session.selection().clone();
            let focused = before.track().unwrap_or(0);
            let pattern = before.pattern();
            let now = f64::from(n) * 1000.0;
            let command = match rng.below(16) {
                0 => {
                    session.select(Select::Track(rng.pick(&tracks)));
                    continue;
                }
                1 => {
                    session.select(Select::Block(rng.pick(&blocks)));
                    continue;
                }
                2 => {
                    let id = PatternId(rng.below(MAX_PATTERNS + 2) as u32);
                    session.select(Select::Pattern(id));
                    continue;
                }
                3 => {
                    session.select(Select::Bar(rng.below(9)));
                    continue;
                }
                4 | 5 => {
                    session.select(Select::Pick(rng.below(STEPS + 4), rng.below(4) > 0));
                    continue;
                }
                6 => Command::SetLength {
                    track: focused,
                    pattern,
                    length: 1 + rng.below(STEPS) as u32,
                },
                14 => Command::SetSignature {
                    song: session.selection().song(),
                    signature: Signature::all().nth(rng.below(18)).expect("one of 18"),
                },
                12 => match project.fresh_pattern_id() {
                    Some(id) => Command::AddPattern {
                        pattern: id,
                        name: "New".into(),
                        copy: Some(pattern),
                        at: rng.below(project.patterns().len() + 1),
                    },
                    None => continue,
                },
                13 => Command::RemovePattern(pattern),
                7 => Command::Topology(TopologyEdit::RemoveTrack(focused)),
                8 => Command::Topology(TopologyEdit::RemoveBlock(before.block().unwrap_or(0))),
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
            if session.apply(Actor::User, None, command, now).is_ok() {
                let after = session.selection();
                lost_pattern += usize::from(after.pattern() != before.pattern());
                lost_track += usize::from(after.track() != before.track());
                lost_block += usize::from(after.block() != before.block());
                lost_picks += usize::from(after.picks() != before.picks());
                emptied += usize::from(after.track().is_none());
            }
            assert_fits(&session);
        }
        assert!(
            lost_track > 0 && lost_block > 0 && lost_picks > 0 && emptied > 0 && lost_pattern > 0,
            "every fit was exercised: {lost_track} {lost_block} {lost_picks} {emptied} \
             {lost_pattern}"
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
        let pattern = session.selection().pattern();
        let lengthen = Command::SetLength {
            track: ids[2],
            pattern,
            length: 32,
        };
        session.apply(Actor::User, None, lengthen, 0.0).unwrap();
        for step in [1, 9, 30] {
            assert!(session.select(Select::Pick(step, true)));
        }
        assert!(session.select(Select::Bar(1)));
        let shorten = Command::SetLength {
            track: ids[2],
            pattern,
            length: 8,
        };
        session.apply(Actor::User, None, shorten, 0.0).unwrap();
        let s = session.selection();
        assert_eq!(s.picks().iter().collect::<Vec<_>>(), [1]);
        assert_eq!(s.bar(), 0);
        let remove = Command::Topology(TopologyEdit::RemoveTrack(ids[2]));
        session.apply(Actor::User, None, remove, 0.0).unwrap();
        let s = session.selection();
        assert_eq!(s.track(), Some(ids[3]), "the next track takes its place");
        let target = session.project().tracks()[2].target;
        assert_eq!(s.block(), Some(target));
        assert!(s.picks().is_empty());
    }

    /// C9: choosing the focused track again shows its instrument, once
    /// another block was chosen, and keeps its picks and its bar.
    #[test]
    fn pattern_c9_the_focused_track_brings_its_instrument_back() {
        let mut session = Session::new(Project::factory());
        let track = session.project().tracks()[0].clone();
        let bus = session.project().topology().bus;
        assert!(session.select(Select::Pick(3, true)));
        assert!(session.select(Select::Block(bus)));
        assert_eq!(session.selection().track(), Some(track.seq));
        assert!(session.select(Select::Track(track.seq)));
        let s = session.selection();
        assert_eq!(s.block(), Some(track.target));
        assert!(s.picks().contains(3), "the picks stay");
        assert!(!session.select(Select::Track(track.seq)), "no change");
    }

    /// C9: a return keeps the selection while its pedal is swapped, and
    /// the master while an insert goes; a return that closes gives it back
    /// to the track.
    #[test]
    fn pattern_c9_a_swapped_pedal_leaves_its_return_selected() {
        let mut session = Session::new(Project::factory());
        let topology = session.project().topology();
        let (bus, insert) = (topology.bus, topology.master[0].id);
        let (send, pedal) = (topology.returns[0].send, topology.returns[0].effects[0].id);
        let track = session.project().tracks()[0].target;
        let new = session.project().fresh_ids().next().unwrap();
        let swap = Command::Batch(alloc::vec![
            Command::Topology(TopologyEdit::RemoveBlock(pedal)),
            Command::Topology(TopologyEdit::InsertBlock {
                chain: Chain::Return(send),
                index: 0,
                block: confu_song::Block::new(new, "confu.fuzz"),
            }),
        ]);
        assert!(session.select(Select::Block(pedal)));
        session.apply(Actor::User, None, swap, 0.0).unwrap();
        assert_eq!(session.selection().block(), Some(new), "the pedal put in");
        session.undo(Actor::User).unwrap();
        assert_eq!(session.selection().block(), Some(pedal), "and back");
        let close = Command::Topology(TopologyEdit::RemoveReturn(send));
        session.apply(Actor::User, None, close, 0.0).unwrap();
        assert_eq!(session.selection().block(), Some(track));

        assert!(session.select(Select::Block(insert)));
        let remove = Command::Topology(TopologyEdit::RemoveBlock(insert));
        session.apply(Actor::User, None, remove, 0.0).unwrap();
        assert_eq!(session.selection().block(), Some(bus));
    }

    /// C11: a removed pattern gives way to its neighbour in the bank, and
    /// picks follow the length of the focused pattern's sequence.
    #[test]
    fn pattern_c11_a_removed_pattern_gives_way_to_its_neighbour() {
        let mut session = Session::new(Project::factory());
        let first = session.selection().pattern();
        let track = session.selection().track().unwrap();
        let (b, c) = (PatternId(1), PatternId(2));
        for (id, at) in [(b, 1), (c, 2)] {
            let add = Command::AddPattern {
                pattern: id,
                name: "New".into(),
                copy: None,
                at,
            };
            session.apply(Actor::User, None, add, 0.0).unwrap();
        }
        let short = Command::SetLength {
            track,
            pattern: c,
            length: 4,
        };
        session.apply(Actor::User, None, short, 0.0).unwrap();
        assert!(
            !session.select(Select::Pattern(PatternId(9))),
            "no such pattern"
        );
        assert!(session.select(Select::Pattern(b)));
        assert!(session.select(Select::Pick(10, true)));
        assert!(session.select(Select::Pattern(c)));
        assert!(
            session.selection().picks().is_empty(),
            "picks belong to a pattern"
        );
        assert!(
            !session.select(Select::Pick(10, true)),
            "past this pattern's length"
        );
        assert!(session.select(Select::Pattern(b)));
        let remove = Command::RemovePattern(b);
        session.apply(Actor::User, None, remove, 0.0).unwrap();
        assert_eq!(
            session.selection().pattern(),
            c,
            "the next pattern takes its place"
        );
        let remove = Command::RemovePattern(c);
        session.apply(Actor::User, None, remove, 0.0).unwrap();
        assert_eq!(
            session.selection().pattern(),
            first,
            "the last gives way to the one before"
        );
        session.undo(Actor::User).unwrap();
        assert_eq!(
            session.selection().pattern(),
            first,
            "undo does not move the focus"
        );
    }
}
