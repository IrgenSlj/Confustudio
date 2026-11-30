//! Structural editing, stable addresses, and legacy audio compatibility.

use confu_doc::{
    Block, Chain, Command, History, Slot, Song, Step, TopologyEdit, Track, TrackKind, Voice,
    compile,
};
use confu_engine::{Engine, Patch};

fn edit(song: &mut Song, edit: TopologyEdit) -> Command {
    Command::Topology(edit).apply(song).unwrap()
}

fn effect(id: u32, module: &'static str) -> Block {
    Block { id, module }
}

fn audio(patch: &str, song_mode: bool) -> (Vec<f32>, Vec<f32>) {
    let patch = Patch::from_json(patch).unwrap();
    let mut engine = Engine::with_patch(48_000.0, 128, &patch);
    if song_mode {
        for slot in 0..7 {
            assert!(engine.set_param_by_id(slot, "song", 1.0));
        }
    }
    engine.play();
    let mut left = vec![0.0; 320_000];
    let mut right = left.clone();
    engine.process(&mut left, &mut right);
    (left, right)
}

#[test]
fn legacy_songs_keep_their_signal_and_compiled_event_order() {
    for (song, patch, song_mode) in [
        (
            include_str!("../../../tests/doc/factory-song.json"),
            include_str!("../../../tests/doc/factory-patch.json"),
            false,
        ),
        (
            include_str!("../../../tests/doc/rich-song.json"),
            include_str!("../../../tests/doc/rich-patch.json"),
            true,
        ),
    ] {
        let v5 = Song::from_json(song).unwrap();
        let actual = audio(&compile(&v5).to_json(), song_mode);
        let expected = audio(patch, song_mode);
        assert!(
            actual
                .0
                .iter()
                .zip(expected.0)
                .all(|(a, b)| a.to_bits() == b.to_bits())
        );
        assert!(
            actual
                .1
                .iter()
                .zip(expected.1)
                .all(|(a, b)| a.to_bits() == b.to_bits())
        );
        assert_eq!(v5, Song::from_json(&v5.to_json()).unwrap());
    }
}

#[test]
fn inserts_move_between_chains_with_scene_and_param_ids_intact() {
    let original = Song::factory();
    let mut song = original.clone();
    let mut history = History::new();
    let voice = Chain::Voice(Slot::BASS);
    let insert = Command::Topology(TopologyEdit::InsertBlock {
        chain: voice,
        index: 0,
        block: effect(9_000, "confu.delay"),
    });
    let param = Command::SetParam {
        block: 9_000,
        id: "feedback".into(),
        value: Some(0.6),
    };
    let mut scene = confu_doc::Scene::default();
    scene
        .params
        .entry(9_000)
        .or_default()
        .insert("feedback".into(), 0.4);
    let scene = Command::SetScene {
        index: 2,
        scene: Box::new(scene),
    };
    let baseline = compile(&song);
    history
        .apply(
            &mut song,
            Command::Batch(vec![insert, param, scene]),
            1.0,
            false,
        )
        .unwrap();
    let compiled = compile(&song);
    assert!(!baseline.same_graph(&compiled));
    let slot = compiled.slots[&9_000];
    assert_ne!(slot, 9_000);
    assert!(
        compiled
            .cables
            .contains(&((slot, "l"), (Slot::MIXER, "ch2_l")))
    );
    assert!(
        compiled
            .cables
            .contains(&((slot, "r"), (Slot::MIXER, "ch2_r")))
    );
    let delayed = audio(&compiled.to_json(), false);
    assert!(delayed.0.iter().zip(&delayed.1).any(|(l, r)| l != r));
    assert!(delayed.0.iter().any(|sample| sample.abs() > 0.01));

    let moved = TopologyEdit::MoveBlock {
        block: 9_000,
        chain: Chain::Master,
        index: 0,
    };
    history
        .apply(&mut song, Command::Topology(moved), 2.0, false)
        .unwrap();
    assert_eq!(song.param(9_000, "feedback"), Some(0.6));
    assert_eq!(song.scenes()[2].params[&9_000]["feedback"], 0.4);
    assert_eq!(Song::from_json(&song.to_json()).unwrap(), song);

    let invalid = TopologyEdit::InsertBlock {
        chain: voice,
        index: 0,
        block: effect(74, "confu.synth"),
    };
    let before = song.clone();
    assert!(
        history
            .apply(&mut song, Command::Topology(invalid), 3.0, false)
            .is_err()
    );
    assert_eq!(song, before);

    let remove = edit(&mut song, TopologyEdit::RemoveBlock(9_000));
    assert!(!song.scenes()[2].params.contains_key(&9_000));
    assert_eq!(song.param(9_000, "feedback"), None);
    remove.apply(&mut song).unwrap();
    assert_eq!(song, before);
    assert!(history.undo(&mut song).unwrap());
    assert_eq!(compile(&song), compiled);
    assert!(history.undo(&mut song).unwrap());
    assert_eq!(song, original);
    assert!(history.redo(&mut song).unwrap());
    assert!(history.redo(&mut song).unwrap());
    assert_eq!(song, before);
}

#[test]
fn track_edits_resolve_by_id_and_instrument_changes_keep_notes() {
    let mut song = Song::factory();
    let id = 1_000;
    let track = Track::empty(
        id,
        "Extra".into(),
        Slot::BASS,
        TrackKind::Melodic {
            root: 0.0,
            rows: vec![0.0],
            gate: 0.5,
        },
    );
    edit(
        &mut song,
        TopologyEdit::InsertTrack {
            index: 0,
            track,
            voice: None,
        },
    );
    Command::SetStep {
        track: id,
        pattern: 0,
        step: 0,
        value: Some(Step {
            locks: vec![("cutoff".into(), 300.0)],
            ..Step::new(0.5)
        }),
    }
    .apply(&mut song)
    .unwrap();
    edit(
        &mut song,
        TopologyEdit::MoveTrack {
            track: id,
            index: 4,
        },
    );
    assert_eq!(song.tracks()[4].seq, id);
    let undo = edit(
        &mut song,
        TopologyEdit::ReplaceInstrument {
            block: Slot::BASS,
            module: "confu.drums",
        },
    );
    let step = song.tracks()[4].patterns[0][0].as_ref().unwrap();
    assert_eq!(step.velocity, 0.5);
    assert!(step.locks.is_empty());
    assert_eq!(song.param(Slot::BASS, "cutoff"), None);
    undo.apply(&mut song).unwrap();
    assert_eq!(
        song.tracks()[4].patterns[0][0].as_ref().unwrap().locks[0].0,
        "cutoff"
    );

    let new_voice = Voice {
        channel: 3,
        instrument: effect(150, "confu.synth"),
        effects: Vec::new(),
    };
    let lane = Track::empty(151, "New lane".into(), 150, TrackKind::Drum { note: 0 });
    edit(
        &mut song,
        TopologyEdit::InsertTrack {
            index: 0,
            track: lane,
            voice: Some(new_voice),
        },
    );
    assert!(
        Command::Topology(TopologyEdit::RemoveVoice(150))
            .apply(&mut song)
            .is_err()
    );
    edit(&mut song, TopologyEdit::RemoveTrack(151));
    edit(&mut song, TopologyEdit::RemoveVoice(150));
    assert!(song.block_descriptor(150).is_none());
}
