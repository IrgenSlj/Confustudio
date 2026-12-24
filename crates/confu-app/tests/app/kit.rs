//! Tests of a group on the pads: in Chromatic each pad plays one of its
//! tracks, the first at the lower left.

use super::*;
use confu_song::{BlockId, TopologyEdit};

/// `project` with its drums in a group, which is in hand.
fn driver(mut project: Project, size: Vec2) -> Driver {
    let strip = project.fresh_ids().next().unwrap();
    let drums = (project.tracks().iter()).filter(|t| t.voice().is_some());
    let tracks = drums.map(|t| t.seq).collect();
    let name = "Drums".into();
    let group = TopologyEdit::GroupTracks {
        tracks,
        strip,
        name,
    };
    Command::Topology(group).apply(&mut project).unwrap();
    let mut d = Driver::with(project, size);
    d.frame(Vec::new());
    d.tap(&Text::GroupOf.with("Drums"));
    d.frame(Vec::new());
    assert_eq!(d.app.session().selection().block(), Some(strip));
    d
}

/// The kick, snare, both hats and the clap, in the order of the pads.
fn members(d: &Driver) -> Vec<(BlockId, String, f32)> {
    let project = d.app.session().project();
    let strip = project.topology().groups[0].strip.id;
    let own = |target| project.topology().voice(target).and_then(|v| v.group);
    (project.tracks().iter())
        .filter(|t| own(t.target) == Some(strip))
        .map(|t| (t.seq, t.name.clone(), t.voice().unwrap_or(0.0) as f32))
        .collect()
}

/// seq.group-plays-on-pads: with a group in hand Chromatic gives each of
/// its tracks a pad, from the lower left; a pad plays that track alone, and
/// neither the group nor the song changes.
#[test]
fn a_group_in_hand_plays_a_track_a_pad() {
    let mut d = driver(Project::legacy_factory(), vec2(1180.0, 820.0));
    let pads = d.pads();
    let undo = d.app.session().project().clone();
    let group = d.app.session().selection().block();
    assert!(d.enabled(Text::ChromaticPads.name()));
    assert!(d.keys().is_empty(), "steps until then");
    d.tap(Text::ChromaticPads.name());
    d.frame(Vec::new());
    let all = members(&d);
    assert_eq!(all.len(), 5);
    assert_eq!(d.keys().len(), 5, "a pad a track, and no more");
    for (n, (seq, name, pitch)) in all.iter().enumerate() {
        let at = pads[[12, 13, 14, 15, 8][n]];
        assert_eq!(d.key_at(at), Text::PlayNote.with(name));
        let midi = &d.loaded.as_ref().unwrap().midi;
        let slot = midi.iter().find(|r| r.track == *seq).unwrap().slot as u16;
        d.fingers(&[(1, Phase::Down, at)]);
        let notes = d.sent();
        assert!(
            matches!(notes.as_slice(), [(s, true, p, _)] if (*s, *p) == (slot, *pitch)),
            "{name}: {notes:?}"
        );
        assert_eq!(d.said(), Some(name.clone()));
        d.fingers(&[(1, Phase::Up, at)]);
        assert_eq!(d.sent(), [(slot, false, *pitch, 0.0)]);
    }
    // An empty pad is silent and lights no step.
    d.fingers(&[(1, Phase::Down, pads[0])]);
    d.fingers(&[(1, Phase::Up, pads[0])]);
    assert!(d.sent().is_empty());
    assert_eq!(*d.app.session().project(), undo);
    assert_eq!(d.app.session().selection().block(), group);

    // A track's key gives the pads back to that track.
    d.focus_track("Bass");
    assert_eq!(d.key_at(pads[12]), Text::PlayNote.with("C3"));
    d.focus_track("Snare");
    assert!(d.keys().is_empty(), "a drum's own pads are steps");
}

/// seq.group-plays-on-pads: fingers play together, the velocity keys say
/// how hard, the keyboard and assistive tools play a pad too, and there are
/// no chords of tracks and no octaves of them.
#[test]
fn a_groups_pads_play_together_and_as_hard_as_the_keys_say() {
    let mut d = driver(Project::legacy_factory(), vec2(375.0, 812.0));
    let pads = d.pads();
    d.tap(Text::ChromaticPads.name());
    d.frame(Vec::new());
    for idle in [
        Text::Chords.name(),
        Text::KitUp.name(),
        Text::KitDown.name(),
    ] {
        assert!(!d.enabled(idle), "{idle}");
    }
    d.tap(Text::Accent.name());
    d.fingers(&[(1, Phase::Down, pads[12]), (2, Phase::Down, pads[14])]);
    let notes = d.sent();
    assert!(
        matches!(notes.as_slice(), [(_, true, _, a), (_, true, _, b)] if (*a, *b) == (1.0, 1.0)),
        "{notes:?}"
    );
    assert!(d.hear(4096) > 0.001);
    d.fingers(&[(1, Phase::Up, pads[12]), (2, Phase::Up, pads[14])]);
    assert_eq!(d.sent().len(), 2);
    d.assist(&Text::PlayNote.with("Snare"), Action::Click, None);
    assert!(matches!(d.sent().as_slice(), [(_, true, _, _)]));
}

/// seq.group-plays-on-pads: a group of more than sixteen tracks turns by
/// sixteen with the arrows.
#[test]
fn a_group_of_more_than_sixteen_turns_with_the_arrows() {
    let mut project = Project::legacy_factory();
    let kick = project.tracks().iter().find(|t| t.name == "Kick").unwrap();
    let mut track = Box::new(kick.clone());
    // Five drums, and thirteen more kicks on their kit.
    for _ in 0..13 {
        track.seq = project.fresh_ids().next().unwrap();
        let insert = TopologyEdit::InsertTrack {
            index: 5,
            track: track.clone(),
            voice: None,
        };
        Command::Topology(insert).apply(&mut project).unwrap();
    }
    let mut d = driver(project, vec2(1440.0, 900.0));
    d.tap(Text::ChromaticPads.name());
    d.frame(Vec::new());
    assert_eq!(d.keys().len(), 16);
    assert!(!d.enabled(Text::KitDown.name()));
    d.tap(Text::KitUp.name());
    d.frame(Vec::new());
    assert_eq!(d.keys().len(), 2);
    assert!(!d.enabled(Text::KitUp.name()));
    d.tap(Text::KitDown.name());
    d.frame(Vec::new());
    assert_eq!(d.keys().len(), 16);
}
