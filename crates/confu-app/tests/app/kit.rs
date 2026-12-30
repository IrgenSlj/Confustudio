//! Tests of a kit on the pads: in Chromatic each pad plays one of a group's
//! tracks, or one of a kit track's sounds, the first at the lower left.

use super::*;
use confu_modules::kit::PADS;
use confu_song::{BlockId, Region, SampleRef, Sound, TopologyEdit, TrackKind};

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
    d.tap(Text::VelocityKey.name());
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

/// What the first `count` keys from the lower left play.
fn names(d: &Driver, pads: &[Pos2], count: usize) -> Vec<String> {
    (0..count)
        .map(|n| d.key_at(pads[(3 - n / 4) * 4 + n % 4]))
        .collect()
}

/// seq.kit-on-one-track: the picker offers a kit first. It adds one track
/// whose pads play our 16 drums by name, on one instrument.
#[test]
fn seq_kit_on_one_track_the_picker_adds_a_kit_the_pads_play() {
    for size in [vec2(1440.0, 900.0), vec2(390.0, 844.0)] {
        let mut d = Driver::sized(size);
        let before = d.app.session().project().tracks().len();
        d.tap(Text::AddTrack.name());
        d.frame(Vec::new());
        d.tap(Text::Kit.name());
        d.frame(Vec::new());
        let track = d.app.session().project().tracks().last().unwrap().clone();
        assert_eq!(d.app.session().project().tracks().len(), before + 1);
        assert_eq!((track.kind, &*track.name), (TrackKind::Kit, "Kit"));
        if size.x < 1000.0 {
            continue;
        }
        assert_eq!(d.app.session().selection().track(), Some(track.seq));
        assert!(d.enabled(Text::ChromaticPads.name()));
        assert!(!d.enabled(Text::Chords.name()), "drums make no chords");
        let pads = d.pads();
        d.tap(Text::ChromaticPads.name());
        d.frame(Vec::new());
        let drums = PADS.map(|pad| Text::PlayNote.with(pad.name));
        assert_eq!(names(&d, &pads, 16), drums);
        assert_eq!(d.keys().len(), 16);
        d.fingers(&[(1, Phase::Down, pads[13])]);
        assert!(
            matches!(d.sent().as_slice(), [(_, true, note, _)] if *note == 1.0 / 12.0),
            "the hard kick, a semitone up"
        );
        assert!(d.hear(4096) > 0.001);
    }
}

/// seq.kit-on-one-track: a sampler's pieces lie on the pads by number, a
/// pad without one is blank, and more than sixteen turn with the arrows.
#[test]
fn seq_kit_on_one_track_a_samplers_pieces_lie_on_the_pads() {
    let mut project = Project::factory();
    let (seq, block) = (project.tracks().last().map(|t| (t.seq, t.target))).unwrap();
    let recording = SampleRef {
        hash: "ab".repeat(32),
        name: "Break".into(),
        bytes: 16 + 4 * 20_000,
    };
    let piece = |pad: u32| Region {
        start: pad * 1000,
        end: Some(pad * 1000 + 1000),
        ..Region::whole(Some(pad), 0)
    };
    let sound = Sound {
        name: "Break".into(),
        regions: (0..18).filter(|&n| n != 2).map(piece).collect(),
    };
    for command in [
        Command::Topology(TopologyEdit::ReplaceInstrument {
            block,
            module: "confu.sampler",
        }),
        Command::Topology(TopologyEdit::ReplaceTrackMachine {
            track: seq,
            kind: TrackKind::Kit,
        }),
        Command::SetRecording {
            recording: 0,
            value: Some(recording),
        },
        Command::SetSound {
            sound: 0,
            value: Some(sound),
        },
        Command::PlaySound {
            block,
            sound: Some(0),
        },
    ] {
        command.apply(&mut project).unwrap();
    }
    let name = project.tracks().last().unwrap().name.clone();
    let mut d = Driver::with(project, vec2(1440.0, 900.0));
    d.focus_track(&name);
    let pads = d.pads();
    d.tap(Text::ChromaticPads.name());
    d.frame(Vec::new());
    assert_eq!(d.keys().len(), 15);
    assert!(!d.shows(&Text::PlayNote.with("3")), "no piece there");
    assert_eq!(d.key_at(pads[3]), Text::PlayNote.with("16"));
    d.tap(Text::KitUp.name());
    d.frame(Vec::new());
    assert_eq!(d.keys().len(), 2);
    assert_eq!(
        names(&d, &pads, 2),
        ["17", "18"].map(|n| Text::PlayNote.with(n))
    );
}

/// seq.kit-on-one-track: the pad last struck is in hand. Its steps alone
/// show and change on the pads, and the kit's other sounds stay.
#[test]
fn seq_kit_on_one_track_the_steps_are_the_struck_pads() {
    let mut d = Driver::sized(vec2(1440.0, 900.0));
    d.tap(Text::AddTrack.name());
    d.frame(Vec::new());
    d.tap(Text::Kit.name());
    d.frame(Vec::new());
    let pads = d.pads();
    let chromatic = |d: &mut Driver| {
        d.tap(Text::ChromaticPads.name());
        d.frame(Vec::new());
    };
    let strike = |d: &mut Driver, n: usize| {
        chromatic(d);
        d.tap_at(pads[(3 - n / 4) * 4 + n % 4]);
        chromatic(d);
        // Past a double tap, which leaves a step on.
        d.idle(1000.0);
    };
    let lit = |d: &mut Driver| {
        d.frame(Vec::new());
        let on = |n: &usize| d.node(&Text::Pad.with(n + 1)).toggled() == Some(Toggled::True);
        (0..16).filter(on).collect::<Vec<_>>()
    };
    let step = |d: &Driver, at: usize| {
        let session = d.app.session();
        let (track, pattern) = (session.selection().track(), session.selection().pattern());
        let sequence = session.project().sequence(track.unwrap(), pattern)?;
        Some(sequence.steps.get(at)?.as_ref()?.pads())
    };
    assert!(lit(&mut d).is_empty());
    d.tap_at(pads[0]);
    d.tap_at(pads[4]);
    assert_eq!(lit(&mut d), [0, 4], "the deep kick, until a pad is struck");
    strike(&mut d, 1);
    assert!(lit(&mut d).is_empty(), "the hard kick has no steps");
    d.tap_at(pads[4]);
    d.tap_at(pads[12]);
    assert_eq!(lit(&mut d), [4, 12]);
    assert_eq!(step(&d, 4), Some(vec![0, 1]), "both on one step");
    strike(&mut d, 0);
    assert_eq!(lit(&mut d), [0, 4]);
    d.tap_at(pads[4]);
    assert_eq!(lit(&mut d), [0]);
    assert_eq!(step(&d, 4), Some(vec![1]), "the hard kick stays");
    strike(&mut d, 1);
    assert_eq!(lit(&mut d), [4, 12]);
    d.tap_at(pads[4]);
    assert_eq!(step(&d, 4), None);
}

/// seq.kit-on-one-track: the knobs are the struck drum's, on the screen and
/// in the instrument panel.
#[test]
fn seq_kit_on_one_track_the_knobs_are_the_struck_drums() {
    let mut d = Driver::sized(vec2(1440.0, 900.0));
    d.tap(Text::AddTrack.name());
    d.frame(Vec::new());
    d.tap(Text::Kit.name());
    d.frame(Vec::new());
    let pads = d.pads();
    let strike = |d: &mut Driver, n: usize| {
        d.tap(Text::ChromaticPads.name());
        d.frame(Vec::new());
        d.tap_at(pads[(3 - n / 4) * 4 + n % 4]);
        d.tap(Text::ChromaticPads.name());
        d.frame(Vec::new());
    };
    let knobs = |d: &Driver| {
        let all = [
            "Deep Kick Tune",
            "Snare Tune",
            "Hat Tune",
            "Closed Hat Decay",
            "Open Hat Decay",
            "Shaker Colour",
        ];
        // Once on the glass and once in the panel.
        let named = |name: &str| {
            let is = |(_, n): &&(_, Node)| d.name(n).as_deref() == Some(name);
            d.nodes.iter().filter(is).count()
        };
        let shown = |name: &&str| named(name) == 2;
        all.into_iter().filter(shown).collect::<Vec<_>>()
    };
    assert_eq!(knobs(&d), ["Deep Kick Tune"]);
    strike(&mut d, 2);
    assert_eq!(knobs(&d), ["Snare Tune"]);
    strike(&mut d, 6);
    assert_eq!(knobs(&d), ["Hat Tune", "Open Hat Decay"]);
    strike(&mut d, 15);
    assert_eq!(knobs(&d), ["Shaker Colour"]);
}

/// seq.kit-on-one-track: the piano roll's rows are the kit's sounds by name.
/// A touch adds one to its step; a drag moves it and two taps take it away,
/// and the others on the step stay.
#[test]
fn seq_kit_on_one_track_the_roll_writes_moves_and_takes_away_one_sound() {
    let mut d = Driver::sized(vec2(1440.0, 900.0));
    d.tap(Text::AddTrack.name());
    d.frame(Vec::new());
    d.tap(Text::Kit.name());
    d.frame(Vec::new());
    d.tap(Text::ShowRoll.name());
    d.frame(Vec::new());
    let b = d.node(Text::RollNotes.name()).bounds().expect("bounds");
    let k = d.scale();
    let corner = |x: f64, y: f64| pos2(x as f32 * k, y as f32 * k);
    let rows = Rect::from_min_max(corner(b.x0, b.y0), corner(b.x1, b.y1));
    // The 16 sounds have all the rows, the deep kick the lowest.
    let cell = |step: usize, pad: usize| {
        let share = vec2((step as f32 + 0.5) / 16.0, 1.0 - (pad as f32 + 0.5) / 16.0);
        rows.min + rows.size() * share
    };
    let step = |d: &Driver, at: usize| Some(d.step_at(at)?.pads());
    let touch = |d: &mut Driver, from: Pos2, to: Pos2| {
        d.fingers(&[(1, Phase::Down, from)]);
        d.fingers(&[(1, Phase::Move, to)]);
        d.fingers(&[(1, Phase::Up, to)]);
        d.frame(Vec::new());
    };
    for pad in [0, 1, 4] {
        d.sent();
        touch(&mut d, cell(3, pad), cell(3, pad));
        assert_eq!(d.sent().len(), 1, "it plays alone");
        d.idle(1000.0);
    }
    assert_eq!(step(&d, 3), Some(vec![0, 1, 4]));
    assert!(
        d.shows(
            &Text::NoteOnStep
                .with("Deep Kick, Hard Kick, Closed Hat")
                .replace("{step}", "4")
        )
    );
    touch(&mut d, cell(3, 1), cell(5, 2));
    assert_eq!(step(&d, 3), Some(vec![0, 4]));
    assert_eq!(step(&d, 5), Some(vec![2]), "the hard kick is a snare there");
    d.idle(1000.0);
    touch(&mut d, cell(3, 0), cell(3, 0));
    touch(&mut d, cell(3, 0), cell(3, 0));
    assert_eq!(step(&d, 3), Some(vec![4]), "the hat stays");
}

/// A tile's name reads on its card, by day and on stage.
#[test]
fn a_new_tracks_tiles_read_in_both_looks() {
    let rgba = |c: Color32| {
        let [r, g, b, a] = c.to_array();
        confu_widgets::tokens::Rgba { r, g, b, a }
    };
    for theme in [STUDIO, STAGE] {
        let mut d = Driver::sized(vec2(1440.0, 900.0));
        d.app.theme(theme);
        d.tap(Text::AddTrack.name());
        d.idle(1000.0);
        for name in [Text::Kit, Text::Sampler].map(Text::name) {
            let ink = *d.ink(name).1.last().expect("a name");
            let b = d.node(name).bounds().expect("bounds");
            let card = d.colour_at(pos2(b.x0 as f32 + 8.0, b.y0 as f32 + 8.0));
            let contrast = rgba(ink).contrast(rgba(card));
            assert!(contrast >= 4.5, "{theme}, {name}: {ink:?} on {card:?}");
        }
    }
}
