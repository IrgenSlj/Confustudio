//! What stands on the rail, in order: a key a track, and before a group's
//! first track the group's own. A folded group shows only that one; the
//! tracks under it play on. Folding is the device's, never the song's.

use core::ops::Range;

use confu_song::{BlockId, Command, Project, TopologyEdit, Track};
use confu_widgets::strings::Text;

/// One place on the rail.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum Place {
    /// A track's key, by its sequencer, and its place among the tracks.
    Track(BlockId, usize),
    /// A group's key, by its strip, and its first track's place.
    Group(BlockId, usize),
}

impl Place {
    /// What names its key: a sequencer or a group's strip.
    pub fn id(self) -> BlockId {
        let (Self::Track(id, _) | Self::Group(id, _)) = self;
        id
    }

    /// Its place among the tracks, or its first track's.
    pub fn index(self) -> usize {
        let (Self::Track(_, index) | Self::Group(_, index)) = self;
        index
    }
}

/// The group `track` plays into.
pub fn group_of(project: &Project, track: &Track) -> Option<BlockId> {
    project.topology().voice(track.target)?.group
}

/// The tracks of the group `strip`, in order.
pub fn members(project: &Project, strip: BlockId) -> impl Iterator<Item = &Track> {
    let of = move |t: &&Track| group_of(project, t) == Some(strip);
    project.tracks().iter().filter(of)
}

/// The rail's places, with the groups in `folded` shut.
pub fn places(project: &Project, folded: &[BlockId]) -> Vec<Place> {
    let mut all: Vec<Place> = Vec::new();
    for (index, track) in project.tracks().iter().enumerate() {
        let group = group_of(project, track);
        if let Some(strip) = group
            && !all.iter().any(|p| p.id() == strip)
        {
            all.push(Place::Group(strip, index));
        }
        if group.is_none_or(|strip| !folded.contains(&strip)) {
            all.push(Place::Track(track.seq, index));
        }
    }
    all
}

/// The group whose key or track stands at `place`.
fn within(project: &Project, place: Place) -> Option<BlockId> {
    group_of(project, project.tracks().get(place.index())?)
}

/// Each group and the places it takes: its key's, and its tracks' after it.
pub fn spans(project: &Project, places: &[Place]) -> Vec<(BlockId, Range<usize>)> {
    let mut spans = Vec::new();
    for (at, place) in places.iter().enumerate() {
        if let Place::Group(strip, _) = *place {
            let own = |p: &&Place| within(project, **p) == Some(strip);
            let len = places[at..].iter().take_while(own).count();
            spans.push((strip, at..at + len));
        }
    }
    spans
}

/// The edit that lands the key at `at` with `to` keys before it; a group's
/// takes its tracks along.
///
/// A track that lands between a group's keys joins it, and one that lands
/// clear of its group leaves it. One that shares its instrument with
/// others, as a kit's drums do, goes in and out of a group with them all or
/// not at all: alone it stays where it was.
pub fn land(project: &Project, places: &[Place], at: usize, to: usize) -> Option<Command> {
    let from = *places.get(at).filter(|_| to != at)?;
    let Place::Track(track, _) = from else {
        return Some(past(project, places, at, to));
    };
    let mut rail = places.to_vec();
    rail.remove(at);
    let left = to.checked_sub(1).map(|i| rail.get(i));
    let left = left.map_or(Some(None), |p| p.map(|&p| within(project, p)))?;
    // Before a group's own key is outside it.
    let right =
        (rail.get(to).filter(|p| matches!(p, Place::Track(..)))).and_then(|&p| within(project, p));
    let own = within(project, from);
    // At its own group's end it stays in it.
    let group = left.filter(|_| left == right || left == own);
    let target = project.tracks().get(from.index())?.target;
    let shares = project.tracks().iter().filter(|t| t.target == target);
    if group != own && shares.count() > 1 {
        return None;
    }
    // It goes before the track of the next key, or last.
    let next = rail.get(to).map_or(project.tracks().len(), |p| p.index());
    let index = next - usize::from(next > from.index());
    let mut edits = vec![TopologyEdit::MoveTrack { track, index }];
    if group != own {
        edits.push(TopologyEdit::SetTrackGroup { track, group });
        // Its last track gone, a group goes too.
        let last = |strip: &BlockId| members(project, *strip).count() == 1;
        edits.extend(own.filter(last).map(TopologyEdit::Ungroup));
    }
    let edits = edits.into_iter().map(Command::Topology).collect();
    Some(Command::Batch(edits))
}

/// The group whose key stands at `at`, past every loose key and whole group
/// on its way to `to`.
fn past(project: &Project, places: &[Place], at: usize, to: usize) -> Command {
    let spans = spans(project, places);
    let own = spans.iter().find(|(_, span)| span.start == at);
    let len = own.map_or(1, |(_, span)| span.len());
    let (over, step) = if to > at {
        (at + len..to + len, 1)
    } else {
        (to..at, -1)
    };
    // A group on the way counts by its key.
    let inside = |i: &usize| spans.iter().any(|(_, s)| s.start < *i && s.contains(i));
    let count = over.filter(|i| !inside(i)).count();
    let group = places[at].id();
    let edit = Command::Topology(TopologyEdit::MoveGroup { group, step });
    Command::Batch(vec![edit; count])
}

/// The tracks that go into a group together with `track`: all that play
/// its instrument.
pub fn together(project: &Project, track: BlockId) -> Vec<BlockId> {
    let tracks = project.tracks();
    let target = tracks.iter().find(|t| t.seq == track).map(|t| t.target);
    (tracks.iter())
        .filter(|t| Some(t.target) == target)
        .map(|t| t.seq)
        .collect()
}

/// Whether one more group finds a bus.
pub fn room(project: &Project) -> bool {
    project.topology().groups.len() < confu_song::MAX_GROUPS
}

/// The edit that gathers `tracks` in a group of their own, its strip and
/// its name; a group left without tracks goes. None with no bus free.
pub fn gather(project: &Project, tracks: &[BlockId]) -> Option<(Command, BlockId, String)> {
    let groups = &project.topology().groups;
    let left = |strip| members(project, strip).any(|t| !tracks.contains(&t.seq));
    let mut edits: Vec<TopologyEdit> = (groups.iter().map(|g| g.strip.id))
        .filter(|&strip| !left(strip))
        .map(TopologyEdit::Ungroup)
        .collect();
    if tracks.is_empty() || groups.len() - edits.len() >= confu_song::MAX_GROUPS {
        return None;
    }
    let strip = project.fresh_ids().next()?;
    let named = |n: &usize| Text::GroupNamed.with(n);
    let name = (1..).find(|n| groups.iter().all(|g| g.name != named(n)));
    let name = named(&name?);
    edits.push(TopologyEdit::GroupTracks {
        tracks: tracks.to_vec(),
        strip,
        name: name.clone(),
    });
    let edits = edits.into_iter().map(Command::Topology).collect();
    Some((Command::Batch(edits), strip, name))
}

#[cfg(test)]
mod tests {
    use super::*;

    /// The first song, whose drums share one kit, with a group of its bass
    /// and lead, and its strip.
    fn grouped() -> (Project, BlockId) {
        let mut project = Project::legacy_factory();
        let strip = project.fresh_ids().next().unwrap();
        let tracks = ["Bass", "Lead"].map(|name| track(&project, name)).to_vec();
        let name = "Notes".into();
        let group = TopologyEdit::GroupTracks {
            tracks,
            strip,
            name,
        };
        Command::Topology(group).apply(&mut project).unwrap();
        (project, strip)
    }

    fn track(project: &Project, name: &str) -> BlockId {
        let track = project.tracks().iter().find(|t| t.name == name);
        track.unwrap().seq
    }

    /// The rail read out: a group's key as its name in brackets, and its
    /// tracks after a dot.
    fn read(project: &Project, folded: &[BlockId]) -> Vec<String> {
        let read = |place: &Place| match *place {
            Place::Track(_, index) => {
                let track = &project.tracks()[index];
                let dot = group_of(project, track).map_or("", |_| ".");
                format!("{dot}{}", track.name)
            }
            Place::Group(strip, _) => {
                format!("[{}]", project.topology().group(strip).unwrap().name)
            }
        };
        places(project, folded).iter().map(read).collect()
    }

    /// `name`'s key dropped `by` units on: the rail then, or none.
    fn drop(
        (project, folded): (&Project, &[BlockId]),
        name: &str,
        by: isize,
    ) -> Option<Vec<String>> {
        let mut project = project.clone();
        let all = places(&project, folded);
        let at = read(&project, folded).iter().position(|n| n == name)?;
        let edit = land(&project, &all, at, at.checked_add_signed(by)?)?;
        edit.apply(&mut project).unwrap();
        project.validate().unwrap();
        Some(read(&project, folded))
    }

    #[test]
    fn mixer_group_edits_a_group_stands_behind_its_key_and_folds_to_it() {
        let (project, strip) = grouped();
        let rail = read(&project, &[]);
        let drums = rail.len() - 3;
        assert_eq!(rail[drums..], ["[Notes]", ".Bass", ".Lead"]);
        let all = places(&project, &[]);
        assert_eq!(spans(&project, &all), [(strip, drums..drums + 3)]);
        let shut = places(&project, &[strip]);
        assert_eq!(shut.len(), drums + 1);
        assert_eq!(spans(&project, &shut), [(strip, drums..drums + 1)]);
        // A track keeps its number wherever its key stands.
        let bass = track(&project, "Bass");
        assert!(all.contains(&Place::Track(bass, drums)));
    }

    #[test]
    fn mixer_group_edits_a_dropped_track_joins_and_leaves() {
        let (mut project, _) = grouped();
        // A loose synth after the group.
        let mut ids = project.fresh_ids();
        let (seq, instrument) = (ids.next().unwrap(), ids.next().unwrap());
        let last = project.tracks().last().unwrap();
        let kind = last.kind.clone();
        let module = project.topology().voice(last.target).unwrap();
        let module = module.instrument.module;
        let pad = TopologyEdit::InsertTrack {
            index: project.tracks().len(),
            track: Box::new(Track::empty(seq, "Pad".into(), instrument, kind)),
            voice: Some(confu_song::Voice {
                channel: project.free_channel().unwrap(),
                instrument: confu_song::Block::new(instrument, module),
                effects: Vec::new(),
                group: None,
            }),
        };
        Command::Topology(pad).apply(&mut project).unwrap();
        let rail = read(&project, &[]);
        let drums = rail.len() - 4;
        assert_eq!(rail[drums..], ["[Notes]", ".Bass", ".Lead", "Pad"]);
        let at = |name, by| drop((&project, &[]), name, by).map(|r| r[drums - 1..].to_vec());
        let drum = rail[drums - 1].as_str();
        // Between two members, or behind the group's key, it joins.
        let joined = at("Pad", -1).unwrap();
        assert_eq!(joined, [drum, "[Notes]", ".Bass", ".Pad", ".Lead"]);
        let first = at("Pad", -2).unwrap();
        assert_eq!(first, [drum, "[Notes]", ".Pad", ".Bass", ".Lead"]);
        // Before that key it stays loose, and a member gets out there.
        let before = at("Pad", -3).unwrap();
        assert_eq!(before, [drum, "Pad", "[Notes]", ".Bass", ".Lead"]);
        let out = at(".Bass", -1).unwrap();
        assert_eq!(out, [drum, "Bass", "[Notes]", ".Lead", "Pad"]);
        let past = at(".Bass", 2).unwrap();
        assert_eq!(past, [drum, "[Notes]", ".Lead", "Pad", "Bass"]);
        // Within the group it only moves.
        let within = at(".Bass", 1).unwrap();
        assert_eq!(within, [drum, "[Notes]", ".Lead", ".Bass", "Pad"]);
        assert_eq!(at("Pad", 0), None);
        assert_eq!(at("Pad", 1), None, "past the end");
    }

    #[test]
    fn mixer_group_edits_a_group_moves_whole_and_a_kit_stays_together() {
        let (project, strip) = grouped();
        let rail = read(&project, &[]);
        let drums = rail.len() - 3;
        for folded in [&[][..], &[strip]] {
            let moved = drop((&project, folded), "[Notes]", -2).unwrap();
            assert_eq!(moved[drums - 2], "[Notes]");
            assert_eq!(moved.last(), Some(&rail[drums - 1]));
        }
        // A drum shares the kit: it does not join alone.
        let kick = rail[0].as_str();
        assert_eq!(drop((&project, &[]), kick, drums as isize), None);
        // Dropped after a folded group, a track lands after what it hides.
        let past = drop((&project, &[strip]), kick, drums as isize).unwrap();
        assert_eq!(past[drums - 1..], ["[Notes]", kick]);
    }

    /// A group is named by the first number free, takes a kit whole, and
    /// one it empties goes.
    #[test]
    fn mixer_group_edits_a_new_group_takes_the_place_of_one_it_empties() {
        let (mut project, notes) = grouped();
        let bass = track(&project, "Bass");
        let kick = project.tracks()[0].seq;
        let kit = together(&project, kick);
        assert!(kit.len() > 1 && !kit.contains(&bass));
        for (tracks, name) in [(kit, "Group 1"), (vec![bass], "Group 2")] {
            let (edit, strip, named) = gather(&project, &tracks).unwrap();
            assert_eq!(named, name);
            edit.apply(&mut project).unwrap();
            assert_eq!(members(&project, strip).count(), tracks.len());
        }
        assert_eq!(project.topology().groups.len(), 3);
        let lead = track(&project, "Lead");
        let (edit, ..) = gather(&project, &[lead]).unwrap();
        edit.apply(&mut project).unwrap();
        assert!(project.topology().group(notes).is_none(), "it was empty");
        assert_eq!(project.topology().groups.len(), 3);
        assert!(room(&project) && gather(&project, &[]).is_none());
    }
}
