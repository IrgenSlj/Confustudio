//! Tests of the picker.

use super::*;
use crate::instrument::Instrument;
use crate::mode::tests::Harness;
use crate::pedal::tests::{SLACK, drawn, sides};
use confu_json::Value;
use confu_session::Actor;

/// The instrument panel a face wide, tall enough for every tile.
const TALL: Rect = Rect::from_min_max(pos2(0.0, 0.0), pos2(WIDTH, 4000.0));

#[test]
fn instruments_instrument_picker_two_columns_square_tiles() {
    let text = include_str!("../../../../tests/oracle/faces.json");
    let oracle = confu_json::parse(text).expect("the oracle reads");
    let tiles = (oracle.get("tiles").and_then(Value::as_array)).expect("tiles");
    let mut h = Harness::new();
    let mut panel = Instrument::default();
    panel.pick();
    h.frame_in(&mut panel, TALL, Vec::new());
    let names: Vec<_> = TILES.iter().map(Tile::name).collect();
    let want: Vec<_> = (tiles.iter())
        .map(|t| t.get("name").and_then(Value::as_str).expect("a name"))
        .collect();
    assert_eq!(names[0], Text::Kit.name(), "a kit first");
    assert_eq!(names[2..4], ["Piano", "Strings"], "side by side");
    let mut older = names[1..].to_vec();
    older.retain(|name| *name != "Strings");
    assert_eq!(older, want, "then the first version's, in its order");
    let was = |tile: &Value, part| sides(tile.get(part).expect("a box"));
    let (first, second) = (was(&tiles[0], "box"), was(&tiles[1], "box"));
    let below = was(&tiles[2], "box")[1] - first[1] - first[3];
    let node = h.find(names[0], Role::Button).expect("the first tile");
    let origin = node.bounds().expect("bounds").origin();
    let close = |got: f64, want: f64, what: &str, name: &str| {
        assert!(
            (got - want).abs() <= SLACK,
            "{name}: {what} {got}, not {want}"
        );
    };
    let mut row = [0.0, 0.0];
    for (n, tile) in TILES.iter().enumerate() {
        let name = tile.name();
        let node = h
            .find(name, Role::Button)
            .unwrap_or_else(|| panic!("no tile {name}"));
        let [x, y, w, tall] = drawn(node, origin);
        close(x, (n % 2) as f64 * (second[0] - first[0]), "column", name);
        close(w, first[2], "width", name);
        // The second of a row stands level with the first; the next row
        // starts below both.
        if n % 2 == 1 {
            close(y, row[0], "top", name);
            close(tall, row[1], "height", name);
        } else if n > 0 {
            close(y, row[0] + row[1] + below, "top", name);
        }
        row = [y, tall];
        let art = tile.art(pos2(x as f32, y as f32), 1.0);
        // A kit's icon lies as the sampler's does, and Strings' print as
        // the piano's.
        let old = &tiles[match n {
            0..=2 => n.saturating_sub(1),
            _ => n - 2,
        }];
        let (place, picture) = (was(old, "box"), was(old, "art"));
        close(
            f64::from(art.left()) - x,
            picture[0] - place[0],
            "art",
            name,
        );
        close(f64::from(art.top()) - y, picture[1] - place[1], "art", name);
        close(f64::from(art.width()), picture[2], "art", name);
        close(f64::from(art.height()), picture[3], "art", name);
        assert!(!node.is_disabled(), "{name}: pressable");
    }
    // Kick – Clap shows the drum voices; Back the tiles again.
    let events = h.click(Text::KickClap.name());
    h.frame_in(&mut panel, TALL, events);
    h.frame_in(&mut panel, TALL, Vec::new());
    let keys = ["Kick", "Snare", "Hat", "Open", "Clap", "Back", "Close"];
    assert_eq!(h.buttons(), keys, "the drum voices");
    let events = h.click(Text::Back.name());
    h.frame_in(&mut panel, TALL, events);
    h.frame_in(&mut panel, TALL, Vec::new());
    assert!(
        h.find("AcidLove", Role::Button).is_some(),
        "the tiles again"
    );
    let events = h.click(Text::Close.name());
    h.frame_in(&mut panel, TALL, events);
    h.frame_in(&mut panel, TALL, Vec::new());
    assert!(h.find("AcidLove", Role::Button).is_none(), "shut");
}

#[test]
fn instruments_adds_acid_bass_track_own_controls() {
    let (mut h, mut panel) = (Harness::new(), Instrument::default());
    let project = added(
        &mut h,
        &mut panel,
        "AcidLove",
        (["Accent", "Env Mod"], "Detune"),
    );
    let track = project.tracks().last().expect("the new track");
    assert_eq!(track.name, "Acid");
    // It keeps through a reload, voicing and all.
    let read = Project::from_json(&project.to_json()).expect("the song reads back");
    let track = read.tracks().last().expect("the track");
    let voice = read.topology().voice(track.target).expect("its voice");
    assert_eq!(
        (track.name.as_str(), voice.instrument.module),
        ("Acid", "confu.acid")
    );
    let voicing = read.param(voice.instrument.id, "voicing");
    assert_eq!(voicing, Some(1.0), "the acid's own voicing");
}

#[test]
fn instruments_replace_instrument() {
    let mut h = Harness::new();
    let mut panel = Instrument::default();
    // Kick shares the drum kit: only another drum voice may go in.
    let kick = (h.session.project().tracks().iter())
        .find(|t| t.name == "Kick")
        .map(|t| t.seq)
        .expect("a kick");
    h.session.select(Select::Track(kick));
    h.frame_in(&mut panel, TALL, Vec::new());
    let events = h.click(Text::ShowTrackActions.name());
    h.frame_in(&mut panel, TALL, events);
    h.frame_in(&mut panel, TALL, Vec::new());
    let events = h.click(Text::ReplaceInstrument.name());
    h.frame_in(&mut panel, TALL, events);
    h.frame_in(&mut panel, TALL, Vec::new());
    assert!(h.find(Text::MachinePicker.name(), Role::Group).is_some());
    let off = |h: &Harness, name: &str| h.find(name, Role::Button).map(|n| n.is_disabled());
    for name in ["Piano", "AcidLove", "Import instrument or track"] {
        assert_eq!(off(&h, name), Some(true), "{name} stays off");
    }
    let events = h.click(Text::KickClap.name());
    h.frame_in(&mut panel, TALL, events);
    h.frame_in(&mut panel, TALL, Vec::new());
    assert_eq!(off(&h, "Kick"), Some(true), "the voice it plays");
    // A choice asks first; Cancel takes it back.
    let events = h.click("Snare");
    h.frame_in(&mut panel, TALL, events);
    h.frame_in(&mut panel, TALL, Vec::new());
    let events = h.click(Text::Cancel.name());
    assert!(h.frame_in(&mut panel, TALL, events).is_empty(), "no edit");
    h.frame_in(&mut panel, TALL, Vec::new());
    assert!(h.find(Text::ConfirmReplace.name(), Role::Button).is_none());
    let events = h.click("Snare");
    h.frame_in(&mut panel, TALL, events);
    h.frame_in(&mut panel, TALL, Vec::new());
    let events = h.click(Text::ConfirmReplace.name());
    let actions = h.frame_in(&mut panel, TALL, events);
    let [Action::Edit(command), Action::Say(said)] = &actions[..] else {
        panic!("asked {actions:?}");
    };
    assert_eq!(said, "Kick replaced");
    (h.session.apply(Actor::User, None, command.clone(), 0.0)).expect("the swap goes in");
    let track = (h.session.project().tracks().iter()).find(|t| t.seq == kick);
    let kind = track.map(|t| t.kind.clone());
    assert_eq!(kind, Some(TrackKind::Drum { note: 1 }), "a snare now");
    h.frame_in(&mut panel, TALL, Vec::new());
    assert!(
        h.find(Text::MachinePicker.name(), Role::Group).is_none(),
        "shut"
    );

    // The bass has its own voice: any other instrument may go in.
    let before = h.session.project().clone();
    let bass = (before.tracks().iter())
        .find(|t| t.name == "Bass")
        .expect("a bass");
    let (seq, place) = (
        bass.seq,
        before.tracks().iter().position(|t| t.seq == bass.seq),
    );
    let voice = before
        .topology()
        .voice(bass.target)
        .expect("its voice")
        .clone();
    h.session.select(Select::Track(seq));
    h.frame_in(&mut panel, TALL, Vec::new());
    let events = h.click(Text::ReplaceInstrument.name());
    h.frame_in(&mut panel, TALL, events);
    h.frame_in(&mut panel, TALL, Vec::new());
    let playing = descriptor(voice.instrument.module).map(|d| d.name);
    for tile in TILES
        .iter()
        .filter(|t| matches!(t.pick, Pick::Melodic { .. }))
    {
        let name = tile.name();
        let want = Some(playing == Some(name));
        assert_eq!(off(&h, name), want, "{name}: off only while it plays");
    }
    let events = h.click("AcidLove");
    h.frame_in(&mut panel, TALL, events);
    h.frame_in(&mut panel, TALL, Vec::new());
    let events = h.click(Text::ConfirmReplace.name());
    for action in h.frame_in(&mut panel, TALL, events) {
        if let Action::Edit(command) = action {
            (h.session.apply(Actor::User, None, command, 0.0)).expect("the swap goes in");
        }
    }
    let project = h.session.project();
    let now = project
        .topology()
        .voice(voice.instrument.id)
        .expect("the voice");
    assert_eq!(now.instrument.module, "confu.acid");
    assert_eq!((now.channel, &now.effects), (voice.channel, &voice.effects));
    assert_eq!(
        project.tracks().len(),
        before.tracks().len(),
        "no track more"
    );
    assert_eq!(project.tracks().iter().position(|t| t.seq == seq), place);
    assert_eq!(project.param(voice.instrument.id, "voicing"), Some(1.0));
    // One undo gives the bass back as it was.
    (h.session.undo(Actor::User)).expect("undo");
    assert_eq!(h.session.project().to_json(), before.to_json());
}

/// Adds a track by the tile `tile` and shows its face, which has
/// `knobs` and not `not`, another instrument's; the song after.
fn added<const N: usize>(
    h: &mut Harness,
    panel: &mut Instrument,
    tile: &str,
    (knobs, not): ([&str; N], &str),
) -> Project {
    panel.pick();
    h.frame_in(panel, TALL, Vec::new());
    let before = h.session.project().tracks().len();
    let events = h.click(tile);
    for action in h.frame_in(panel, TALL, events) {
        match action {
            Action::Edit(command) => {
                (h.session.apply(Actor::User, None, command, 0.0)).expect("the track goes in");
            }
            Action::Select(change) => {
                h.session.select(change);
            }
            other => panic!("asked {other:?}"),
        }
    }
    let project = h.session.project().clone();
    assert_eq!(project.tracks().len(), before + 1, "a track more");
    let track = project.tracks().last().expect("the new track");
    assert_eq!(h.session.selection().track(), Some(track.seq), "in focus");
    h.frame_in(panel, TALL, Vec::new());
    assert!(h.find(tile, Role::Group).is_some(), "{tile}: its face");
    for knob in knobs {
        assert!(h.find(knob, Role::Slider).is_some(), "{tile}: {knob}");
    }
    assert!(h.find(not, Role::Slider).is_none(), "{tile}: no {not}");
    project
}

#[test]
fn instruments_adds_poly_track_chorus_filter_arpeggio() {
    let (mut h, mut panel) = (Harness::new(), Instrument::default());
    let knobs = ["Chorus", "Resonance", "Arpeggio"];
    added(&mut h, &mut panel, "PolyPragmon", (knobs, "Emphasis"));
}

#[test]
fn instruments_adds_mono_synth_track_oscillator_ladder() {
    let (mut h, mut panel) = (Harness::new(), Instrument::default());
    let knobs = ["Emphasis", "Loop", "Glide"];
    added(&mut h, &mut panel, "MonoCeros", (knobs, "Detune"));
}

/// A lane that plays one drum of a kit keeps the kit when its note moves,
/// so the picker's drum voices bring their own module; and one that shares
/// its kit is not offered them, which would take the kit from the others.
#[test]
fn a_drum_voice_replaces_a_lanes_kit() {
    let mut project = Project::factory();
    let lane = project.tracks()[0].clone();
    let kit = TopologyEdit::ReplaceInstrument {
        block: lane.target,
        module: "confu.kit",
    };
    Command::Topology(kit).apply(&mut project).unwrap();
    let on_kit = project.tracks()[0].clone();
    let TrackKind::Drum { note } = on_kit.kind else {
        panic!("a drum lane")
    };
    assert!(keeps(&on_kit, false, note) && !keeps(&on_kit, true, note));
    let choice = Choice::Drum(note + 1);
    swap(&project, &on_kit, choice)
        .unwrap()
        .apply(&mut project)
        .unwrap();
    let now = &project.tracks()[0];
    assert_eq!(now.target_descriptor().id, DRUMS_ID);
    assert_eq!(now.kind, TrackKind::Drum { note: note + 1 });
    assert!(!keeps(now, false, note + 1) && keeps(now, true, note));
}

/// The MIDI tile adds a track that plays other gear: its panel shows where
/// it sends and the controls it turns there. A drum lane given it stays a
/// drum.
#[test]
fn instruments_midi_out_track_shows_its_port_and_channel() {
    let (mut h, mut panel) = (Harness::new(), Instrument::default());
    panel.pick();
    h.frame_in(&mut panel, TALL, Vec::new());
    let events = h.click(Text::Midi.name());
    for action in h.frame_in(&mut panel, TALL, events) {
        match action {
            Action::Edit(command) => {
                (h.session.apply(Actor::User, None, command, 0.0)).expect("the track goes in");
            }
            Action::Select(change) => {
                h.session.select(change);
            }
            other => panic!("asked {other:?}"),
        }
    }
    h.frame_in(&mut panel, TALL, Vec::new());
    for knob in ["Port", "Channel", "Control A", "Control D", "A CC"] {
        assert!(h.find(knob, Role::Slider).is_some(), "{knob}");
    }
    let value = |knob| (h.find(knob, Role::Slider)).and_then(|n| n.value());
    assert_eq!(value("Channel"), Some("1"));
    assert_eq!(value("Control A"), Some("Off"));
    assert_eq!(value("A CC"), Some("74"));

    let project = Project::factory();
    let mut drum = project.tracks()[0].clone();
    drum.kind = TrackKind::Drum { note: 0 };
    let midi = TILES.iter().find(|t| t.name() == Text::Midi.name());
    let choice = Choice::Machine(midi.expect("the tile"));
    let Some(Command::Batch(edits)) = swap(&project, &drum, choice) else {
        panic!("one undo step");
    };
    let lanes = |c: &&Command| {
        matches!(
            c,
            Command::Topology(TopologyEdit::ReplaceTrackMachine { .. })
        )
    };
    assert_eq!(edits.iter().filter(lanes).count(), 0, "its lane stays");
}
