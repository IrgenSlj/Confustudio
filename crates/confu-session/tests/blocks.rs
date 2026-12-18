//! Structural editing, stable addresses, and legacy audio compatibility.

use confu_engine::{Engine, Patch};
use confu_session::History;
use confu_song::{
    Block, BlockId, Chain, Command, PatternId, Project, Row, Slot, SongId, Step, Steps,
    TopologyEdit, Track, TrackKind, Voice,
};

mod common;
use common::{compile, send};

/// `track`'s steps in the first pattern.
fn steps(project: &Project, track: BlockId) -> &Steps {
    &project.sequence(track, PatternId(0)).unwrap().steps
}

/// `track`'s steps in every pattern.
fn every_step(project: &Project, track: BlockId) -> impl Iterator<Item = &Option<Step>> {
    (project.patterns().iter()).flat_map(move |p| p.tracks[&track].steps.iter())
}

fn edit(project: &mut Project, edit: TopologyEdit) -> Command {
    Command::Topology(edit).apply(project).unwrap()
}

fn effect(id: u32, module: &'static str) -> Block {
    Block {
        id,
        module,
        bypass: false,
        trails: false,
        key: None,
    }
}

fn audio(patch: &str, song_mode: bool) -> (Vec<f32>, Vec<f32>) {
    let patch = Patch::from_json(patch, &confu_modules::MODULES).unwrap();
    let mut engine = Engine::with_patch(&confu_modules::MODULES, 48_000.0, 128, &patch);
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
    for (project, patch, song_mode) in [
        (
            include_str!("../../../tests/legacy/doc/factory-song.json"),
            include_str!("../../../tests/legacy/doc/factory-patch.json"),
            false,
        ),
        (
            include_str!("../../../tests/legacy/doc/rich-song.json"),
            include_str!("../../../tests/legacy/doc/rich-patch.json"),
            true,
        ),
    ] {
        let v5 = confu_legacy::open(project).unwrap();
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
        assert_eq!(v5, Project::from_json(&v5.to_json()).unwrap());
    }
}

#[test]
fn inserts_move_between_chains_with_scene_and_param_ids_intact() {
    let original = Project::factory();
    let mut project = original.clone();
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
    let mut scene = confu_song::Scene::default();
    scene
        .params
        .entry(9_000)
        .or_default()
        .insert("feedback".into(), 0.4);
    let scene = Command::SetScene {
        index: 2,
        scene: Box::new(scene),
    };
    let baseline = compile(&project);
    history
        .apply(&mut project, Command::Batch(vec![insert, param, scene]))
        .unwrap();
    let compiled = compile(&project);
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
        .apply(&mut project, Command::Topology(moved))
        .unwrap();
    assert_eq!(project.param(9_000, "feedback"), Some(0.6));
    assert_eq!(project.scenes()[2].params[&9_000]["feedback"], 0.4);
    assert_eq!(Project::from_json(&project.to_json()).unwrap(), project);

    let invalid = TopologyEdit::InsertBlock {
        chain: voice,
        index: 0,
        block: effect(74, "confu.synth"),
    };
    let before = project.clone();
    assert!(
        history
            .apply(&mut project, Command::Topology(invalid))
            .is_err()
    );
    assert_eq!(project, before);

    let remove = edit(&mut project, TopologyEdit::RemoveBlock(9_000));
    assert!(!project.scenes()[2].params.contains_key(&9_000));
    assert_eq!(project.param(9_000, "feedback"), None);
    remove.apply(&mut project).unwrap();
    assert_eq!(project, before);
    assert!(history.undo(&mut project).unwrap());
    assert_eq!(compile(&project), compiled);
    assert!(history.undo(&mut project).unwrap());
    assert_eq!(project, original);
    assert!(history.redo(&mut project).unwrap());
    assert!(history.redo(&mut project).unwrap());
    assert_eq!(project, before);
}

#[test]
fn track_edits_resolve_by_id_and_instrument_changes_keep_notes() {
    let mut project = Project::legacy_factory();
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
        &mut project,
        TopologyEdit::InsertTrack {
            index: 0,
            track: Box::new(track),
            voice: None,
        },
    );
    Command::SetStep {
        track: id,
        pattern: PatternId(0),
        step: 0,
        value: Some(Step {
            locks: vec![("cutoff".into(), 300.0)],
            ..Step::new(0.5)
        }),
    }
    .apply(&mut project)
    .unwrap();
    edit(
        &mut project,
        TopologyEdit::MoveTrack {
            track: id,
            index: 4,
        },
    );
    assert_eq!(project.tracks()[4].seq, id);
    let undo = edit(
        &mut project,
        TopologyEdit::ReplaceInstrument {
            block: Slot::BASS,
            module: "confu.drums",
        },
    );
    let step = steps(&project, id)[0].as_ref().unwrap();
    assert_eq!(step.velocity, 0.5);
    assert!(step.locks.is_empty());
    assert_eq!(project.param(Slot::BASS, "cutoff"), None);
    undo.apply(&mut project).unwrap();
    assert_eq!(
        steps(&project, id)[0].as_ref().unwrap().locks[0].0,
        "cutoff"
    );

    let new_voice = Voice {
        channel: 3,
        instrument: effect(150, "confu.synth"),
        effects: Vec::new(),
        group: None,
    };
    let lane = Track::empty(151, "New lane".into(), 150, TrackKind::Drum { note: 0 });
    edit(
        &mut project,
        TopologyEdit::InsertTrack {
            index: 0,
            track: Box::new(lane),
            voice: Some(new_voice),
        },
    );
    assert!(
        Command::Topology(TopologyEdit::RemoveVoice(150))
            .apply(&mut project)
            .is_err()
    );
    edit(&mut project, TopologyEdit::RemoveTrack(151));
    edit(&mut project, TopologyEdit::RemoveVoice(150));
    assert!(project.block_descriptor(150).is_none());
}

#[test]
fn studio_track_commands_keep_routing_and_history_authoritative() {
    let mut project = Project::legacy_factory();
    let bass = project
        .tracks()
        .iter()
        .find(|lane| lane.target == Slot::BASS)
        .unwrap()
        .seq;
    let kick = project.tracks()[0].seq;
    edit(
        &mut project,
        TopologyEdit::InsertBlock {
            chain: Chain::Voice(Slot::BASS),
            index: 0,
            block: effect(9000, "confu.delay"),
        },
    );
    let original = project.clone();
    let compiled = compile(&project);

    let rename = Command::SetTrackName {
        track: bass,
        name: "Sub".into(),
    };
    let restore_name = rename.apply(&mut project).unwrap();
    assert_eq!(compile(&project), compiled);
    assert_eq!(
        project
            .tracks()
            .iter()
            .find(|lane| lane.seq == bass)
            .unwrap()
            .name,
        "Sub"
    );
    restore_name.apply(&mut project).unwrap();
    assert_eq!(project, original);

    // A colour is display-only too: undoable, saved, and checked.
    let colour = |colour: Option<&str>| Command::SetTrackColour {
        track: bass,
        colour: colour.map(str::to_owned),
    };
    for bad in ["violet", "#FF0000", "#12345", "ff0000"] {
        assert!(colour(Some(bad)).apply(&mut project).is_err(), "{bad}");
    }
    for good in ["ember", "#1a2b3c"] {
        let restore = colour(Some(good)).apply(&mut project).unwrap();
        assert_eq!(compile(&project), compiled);
        let json = project.to_json();
        assert!(json.contains(&format!("\"colour\":\"{good}\"")), "{good}");
        assert_eq!(Project::from_json(&json).unwrap(), project);
        restore.apply(&mut project).unwrap();
        assert_eq!(project, original);
    }

    let move_note = |to| Command::MoveNote {
        track: bass,
        pattern: PatternId(0),
        from: 0,
        to,
        note: 2,
    };
    assert!(
        move_note(3).apply(&mut project).is_err(),
        "occupied steps are preserved"
    );
    assert_eq!(project, original);
    let restore_note = move_note(1).apply(&mut project).unwrap();
    assert!(steps(&project, bass)[0].is_none());
    assert_eq!(steps(&project, bass)[1].as_ref().unwrap().note, Some(2));
    restore_note.apply(&mut project).unwrap();
    assert_eq!(project, original);

    let synth = TrackKind::Melodic {
        root: -1.0,
        rows: vec![-1.0, 0.0, 1.0],
        gate: 0.75,
    };
    assert!(
        Command::Topology(TopologyEdit::ReplaceTrackMachine {
            track: kick,
            kind: synth.clone()
        })
        .apply(&mut project)
        .is_err()
    );
    assert_eq!(project, original);

    let undo = edit(
        &mut project,
        TopologyEdit::ReplaceTrackMachine {
            track: bass,
            kind: TrackKind::Drum { note: 2 },
        },
    );
    let drum = project
        .tracks()
        .iter()
        .find(|lane| lane.seq == bass)
        .unwrap();
    let old = original
        .tracks()
        .iter()
        .find(|lane| lane.seq == bass)
        .unwrap();
    assert_eq!(drum.target, old.target);
    for (new, old) in every_step(&project, bass).zip(every_step(&original, bass)) {
        assert_eq!(
            new.as_ref().map(|s| s.velocity),
            old.as_ref().map(|s| s.velocity)
        );
        assert!(new.as_ref().is_none_or(|step| step.note.is_none()));
    }
    let voice = project
        .topology()
        .voices
        .iter()
        .find(|v| v.instrument.id == Slot::BASS)
        .unwrap();
    assert_eq!(voice.instrument.module, "confu.drums");
    assert_eq!(voice.effects, vec![effect(9000, "confu.delay")]);

    let back = edit(
        &mut project,
        TopologyEdit::ReplaceTrackMachine {
            track: bass,
            kind: synth,
        },
    );
    assert!(
        every_step(&project, bass)
            .flatten()
            .all(|step| step.note == Some(0))
    );
    back.apply(&mut project).unwrap();
    undo.apply(&mut project).unwrap();
    assert_eq!(project, original);

    Command::SetParam {
        block: Slot::MIXER,
        id: "ch2_gain".into(),
        value: Some(-12.0),
    }
    .apply(&mut project)
    .unwrap();
    let before_delete = project.clone();
    let undo_delete = Command::Batch(vec![
        Command::Topology(TopologyEdit::RemoveTrack(bass)),
        Command::Topology(TopologyEdit::RemoveVoice(Slot::BASS)),
    ])
    .apply(&mut project)
    .unwrap();
    assert_eq!(project.param(Slot::MIXER, "ch2_gain"), None);
    undo_delete.apply(&mut project).unwrap();
    assert_eq!(project, before_delete);
}

/// Two seconds from the top with every module's state cleared.
fn from_the_top(engine: &mut Engine) -> Vec<f32> {
    engine.reset();
    engine.seek(0.0);
    engine.play();
    let (mut left, mut right) = (vec![0.0; 96_000], vec![0.0; 96_000]);
    for (l, r) in left.chunks_mut(128).zip(right.chunks_mut(128)) {
        engine.process(l, r);
    }
    left.extend(right);
    left
}

#[test]
fn graph_edits_apply_live_and_land_on_the_same_sound_as_a_fresh_load() {
    use confu_song::{EngineState, carried_changes, diff};
    let tempo = Command::SetTempo {
        song: SongId(0),
        tempo: 140.0,
    };
    let level = |value| Command::SetParam {
        block: Slot::DRUMS,
        id: "level".into(),
        value: Some(value),
    };
    let insert = |chain, id, module| {
        Command::Topology(TopologyEdit::InsertBlock {
            chain,
            index: 0,
            block: effect(id, module),
        })
    };
    let edits: Vec<(&str, Vec<Command>)> = vec![
        (
            "insert on a voice",
            vec![insert(Chain::Voice(Slot::BASS), 16, "confu.delay")],
        ),
        (
            "insert on the master, then switch it off",
            vec![
                insert(Chain::Master, 16, "confu.delay"),
                Command::Topology(TopologyEdit::SetBypass {
                    block: 16,
                    bypass: true,
                }),
            ],
        ),
        (
            "split a lane off the shared kit",
            vec![Command::Topology(TopologyEdit::SplitTrack {
                track: Slot::DRUM_SEQS[1],
                instrument: 16,
                channel: 3,
            })],
        ),
        (
            "insert on the master with params and tempo",
            vec![insert(Chain::Master, 16, "confu.reverb"), level(0.5), tempo],
        ),
        (
            "remove a lane, renumbering every later slot",
            vec![Command::Topology(TopologyEdit::RemoveTrack(
                Slot::DRUM_SEQS[1],
            ))],
        ),
        (
            "group the lead with the drums, with an insert on the group",
            vec![
                Command::Topology(TopologyEdit::GroupTracks {
                    tracks: vec![Slot::LEAD_SEQ, Slot::DRUM_SEQS[0]],
                    strip: 16,
                    name: "Beat".into(),
                }),
                insert(Chain::Group(16), 17, "confu.delay"),
            ],
        ),
        (
            "replace an instrument with another type",
            vec![Command::Topology(TopologyEdit::ReplaceInstrument {
                block: Slot::LEAD,
                module: "confu.drums",
            })],
        ),
    ];
    for (name, commands) in edits {
        let a = Project::legacy_factory();
        let mut b = a.clone();
        Command::Batch(commands).apply(&mut b).unwrap();
        let (pa, pb) = (compile(&a), compile(&b));
        assert!(!pa.same_graph(&pb), "{name}: a graph edit");
        let carry = pa.carry(&pb);
        let ops = diff(
            &EngineState::of(&pa).carried(&pb, &carry),
            &EngineState::of(&pb),
        );
        assert_eq!(
            carried_changes(&pa, &pb, &carry),
            ops,
            "{name}: the changed carried modules alone"
        );

        let mut live = Engine::with_patch(
            &confu_modules::MODULES,
            48_000.0,
            128,
            &Patch::from_json(&pa.to_json(), &confu_modules::MODULES).unwrap(),
        );
        live.play();
        let (mut l, mut r) = (vec![0.0; 24_000], vec![0.0; 24_000]);
        live.process(&mut l, &mut r);
        let position = live.position();
        // Exactly what the browser sends: carried modules as bare entries.
        let text = pb.to_live_value(&carry).to_string();
        assert!(
            text.len() * 2 < pb.to_json().len(),
            "{name}: a live edit sends {} of {} bytes",
            text.len(),
            pb.to_json().len()
        );
        live.load(&Patch::from_json(&text, &confu_modules::MODULES).unwrap());
        send(&mut live, &ops);
        assert!(live.playing(), "{name}: the transport keeps playing");
        assert!(live.position() >= position, "{name}: and keeps its place");

        let mut fresh = Engine::with_patch(
            &confu_modules::MODULES,
            48_000.0,
            128,
            &Patch::from_json(&pb.to_json(), &confu_modules::MODULES).unwrap(),
        );
        let (x, y) = (from_the_top(&mut live), from_the_top(&mut fresh));
        let first = x
            .iter()
            .zip(&y)
            .position(|(p, q)| p.to_bits() != q.to_bits());
        assert_eq!(first, None, "{name}: renders differ ({} ops)", ops.len());
    }
}

#[test]
fn a_split_lane_takes_its_sound_and_channel_with_it_and_undoes_exactly() {
    let mut project = Project::legacy_factory();
    Command::SetParam {
        block: Slot::MIXER,
        id: "ch1_eq_low".into(),
        value: Some(4.0),
    }
    .apply(&mut project)
    .unwrap();
    Command::SetParam {
        block: Slot::DRUMS,
        id: "snare_tune".into(),
        value: Some(220.0),
    }
    .apply(&mut project)
    .unwrap();
    let original = project.clone();
    let snare = Slot::DRUM_SEQS[1];
    let split = |channel| {
        Command::Topology(TopologyEdit::SplitTrack {
            track: snare,
            instrument: 100,
            channel,
        })
    };
    assert!(
        split(1).apply(&mut project.clone()).is_err(),
        "channel 2 belongs to the bass"
    );
    let undo = split(5).apply(&mut project).unwrap();
    let lane = project.tracks().iter().find(|t| t.seq == snare).unwrap();
    assert_eq!(lane.target, 100);
    assert_eq!(project.topology().voice(100).unwrap().channel, 5);
    assert_eq!(project.param(100, "snare_tune"), Some(220.0));
    assert_eq!(project.param(Slot::MIXER, "ch6_eq_low"), Some(4.0));
    assert_eq!(project.param(Slot::MIXER, "ch6_send_b"), Some(0.08));
    assert!(
        Command::Topology(TopologyEdit::SplitTrack {
            track: Slot::DRUM_SEQS[0],
            instrument: 101,
            channel: 6,
        })
        .apply(&mut project.clone())
        .is_ok(),
        "the kick still shares the kit"
    );
    undo.apply(&mut project).unwrap();
    assert_eq!(project, original);

    let mut factory = Project::factory();
    let drums: Vec<_> = factory
        .tracks()
        .iter()
        .filter(|t| matches!(t.kind, TrackKind::Drum { .. }))
        .map(|t| t.target)
        .collect();
    let mut unique = drums.clone();
    unique.sort_unstable();
    unique.dedup();
    assert_eq!(
        unique.len(),
        drums.len(),
        "every factory drum has its own voice"
    );
    assert!(
        Command::Topology(TopologyEdit::SplitTrack {
            track: Slot::DRUM_SEQS[0],
            instrument: 200,
            channel: 9,
        })
        .apply(&mut factory)
        .is_err(),
        "a lane with its own voice cannot split"
    );
}

/// C11: every pattern holds every track's sequence, every sequencer
/// plays the song's rows, and a removed track leaves every pattern.
#[test]
fn pattern_c11_every_pattern_holds_every_track_and_a_removed_track_leaves_them_all() {
    let mut project = Project::factory();
    let bass = Slot::BASS_SEQ;
    let (p1, p2) = (PatternId(0), PatternId(1));
    let row = |pattern, bars| Row { pattern, bars };
    let undo = Command::Batch(vec![
        Command::AddPattern {
            pattern: p2,
            name: "Break".into(),
            copy: Some(p1),
            at: 1,
        },
        Command::SetRows {
            song: SongId(0),
            rows: vec![row(p2, 4), row(p1, 2)],
        },
    ])
    .apply(&mut project)
    .unwrap();
    let compiled = compile(&project);
    for track in project.tracks() {
        let slot = compiled.slots[&track.seq];
        let module = compiled.modules.iter().find(|m| m.slot == slot).unwrap();
        for (r, want) in [[1.0, 4.0], [0.0, 2.0]].into_iter().enumerate() {
            let offset = confu_song::row_offset(r);
            let (_, values) = module.data.iter().find(|(at, _)| *at == offset).unwrap();
            assert_eq!(values, &want.to_vec(), "track {} row {r}", track.name);
        }
    }
    assert_eq!(Project::from_json(&project.to_json()).unwrap(), project);

    let stray = Command::SetRows {
        song: SongId(0),
        rows: vec![row(PatternId(9), 1)],
    };
    assert!(
        stray.apply(&mut project.clone()).is_err(),
        "no such pattern"
    );

    let before = project.clone();
    let restore = Command::Topology(TopologyEdit::RemoveTrack(bass))
        .apply(&mut project)
        .unwrap();
    assert!(
        project
            .patterns()
            .iter()
            .all(|p| p.sequence(bass).is_none())
    );
    restore.apply(&mut project).unwrap();
    assert_eq!(project, before);
    undo.apply(&mut project).unwrap();
    assert_eq!(project, Project::factory());
}

#[test]
fn automation_round_trips_undoes_exactly_and_reaches_the_engine() {
    use confu_song::automation::{Breakpoint, Lane, Lfo, Retrigger};
    let mut project = Project::factory();
    let bass = project
        .tracks()
        .iter()
        .find(|t| t.name == "Bass")
        .unwrap()
        .seq;
    let point = |at, value, tension| Breakpoint { at, value, tension };
    let lanes = |param: &str| {
        vec![Lane {
            param: param.into(),
            points: vec![point(0.0, 0.1, 0.0), point(8.0, 0.8, 0.5)],
        }]
    };
    let lfos = |param: &str| {
        vec![Lfo {
            param: param.into(),
            rate: 4.0,
            depth: 0.3,
            phase: 0.0,
            retrigger: Retrigger::Note,
            shape: vec![point(0.0, -1.0, 0.0), point(0.5, 1.0, 0.0)],
        }]
    };
    let set_lanes = |lanes| Command::SetLanes {
        track: bass,
        pattern: PatternId(0),
        lanes,
    };
    let set_lfos = |lfos| Command::SetLfos { track: bass, lfos };
    let before = project.clone();
    let undo = Command::Batch(vec![
        set_lanes(lanes("cutoff")),
        set_lfos(lfos("resonance")),
    ])
    .apply(&mut project)
    .unwrap();
    // Saved and read back unchanged.
    assert_eq!(Project::from_json(&project.to_json()).unwrap(), project);
    // The patch carries it, and the engine accepts it.
    let compiled = compile(&project);
    let synth = compiled
        .modules
        .iter()
        .find(|m| m.slot == compiled.slots[&Slot::BASS])
        .unwrap();
    assert_eq!(synth.modulation.len(), 2);
    assert_eq!(
        synth.modulation[0].lanes,
        [(0, vec![[0.0, 0.1, 0.0], [8.0, 0.8, 0.5]])],
        "the pattern's lane, in steps"
    );
    assert_eq!(
        synth.modulation[0].seq,
        Some(compiled.slots[&bass]),
        "placed by the track's sequencer"
    );
    let patch = Patch::from_json(&compiled.to_json(), &confu_modules::MODULES).unwrap();
    assert!(patch.modules.iter().any(|m| m.modulation.len() == 2));
    // A modulation change is a live edit (carry), not a param record.
    assert!(!compile(&before).same_graph(&compiled));
    // Exact undo.
    undo.apply(&mut project).unwrap();
    assert_eq!(project, before);
    // A param the instrument lacks is refused.
    assert!(set_lanes(lanes("kick_tune")).apply(&mut project).is_err());
    assert!(set_lfos(lfos("kick_tune")).apply(&mut project).is_err());
    assert_eq!(project, before);
}

#[test]
fn a_bypassed_insert_keeps_its_settings_and_sounds_like_no_insert() {
    let render = |project: &Project| {
        let mut engine = Engine::with_patch(
            &confu_modules::MODULES,
            48_000.0,
            128,
            &Patch::from_json(&compile(project).to_json(), &confu_modules::MODULES).unwrap(),
        );
        from_the_top(&mut engine)
    };
    let dry = Project::legacy_factory();
    let mut wet = dry.clone();
    edit(
        &mut wet,
        TopologyEdit::InsertBlock {
            chain: Chain::Voice(Slot::BASS),
            index: 0,
            block: effect(16, "confu.delay"),
        },
    );
    Command::SetParam {
        block: 16,
        id: "mix".into(),
        value: Some(0.7),
    }
    .apply(&mut wet)
    .unwrap();
    let mut off = wet.clone();
    let undo = edit(
        &mut off,
        TopologyEdit::SetBypass {
            block: 16,
            bypass: true,
        },
    );
    // Off: the pedal passes its input through bit for bit, so any bypassed
    // pedal of the same latency in that place sounds the same (the chain
    // stays wired; the engine crossfades the footswitch). An oversampled
    // pedal keeps its latency when off, so the timing never jumps (B5).
    let mut other = dry.clone();
    edit(
        &mut other,
        TopologyEdit::InsertBlock {
            chain: Chain::Voice(Slot::BASS),
            index: 0,
            block: Block {
                bypass: true,
                ..effect(16, "confu.ensemble")
            },
        },
    );
    let (a, b) = (render(&other), render(&off));
    assert!(a.iter().zip(&b).all(|(x, y)| x.to_bits() == y.to_bits()));
    // And like no pedal at all: the mono voice keeps its pan law when its
    // chain turns stereo, so adding a pedal never changes the level.
    let none = render(&dry);
    assert!(none.iter().zip(&b).all(|(x, y)| x.to_bits() == y.to_bits()));
    assert_ne!(render(&wet), b, "the delay is audible when on");
    // The setting survives a save, and undo switches it back on exactly.
    let saved = Project::from_json(&off.to_json()).unwrap();
    assert_eq!(saved, off);
    assert!(off.to_json().contains(r#""bypass":true"#));
    assert_eq!(saved.param(16, "mix"), Some(0.7));
    undo.apply(&mut off).unwrap();
    assert_eq!(off, wet);
    // Instruments cannot be bypassed; unknown inserts are refused.
    let mut project = Project::legacy_factory();
    assert!(
        Command::Topology(TopologyEdit::SetBypass {
            block: Slot::BASS,
            bypass: true,
        })
        .apply(&mut project)
        .is_err()
    );
}

#[test]
fn a_note_keeps_its_own_length_through_save_undo_and_compile() {
    use confu_song::{StepEdit, encode_step};
    let mut project = Project::factory();
    let bass = project
        .tracks()
        .iter()
        .find(|t| t.name == "Bass")
        .unwrap()
        .clone();
    let step = (0..16)
        .find(|&i| steps(&project, bass.seq)[i].is_some())
        .expect("the factory bass plays");
    let length = |edit| Command::EditStep {
        track: bass.seq,
        pattern: PatternId(0),
        step,
        edit,
    };
    let before = project.clone();
    let undo = length(StepEdit::Length(Some(3.0)))
        .apply(&mut project)
        .unwrap();
    let lane = project.tracks().iter().find(|t| t.seq == bass.seq).unwrap();
    let note = steps(&project, bass.seq)[step].as_ref().unwrap();
    assert_eq!(note.length, Some(3.0));
    assert_eq!(
        encode_step(lane, note)[4],
        3.0,
        "the sequencer gets the note's gate"
    );
    let saved = Project::from_json(&project.to_json()).unwrap();
    assert_eq!(saved, project);
    assert_ne!(compile(&project).to_json(), compile(&before).to_json());
    // Out of range is refused; None goes back to the track's gate.
    assert!(
        length(StepEdit::Length(Some(100.0)))
            .apply(&mut project)
            .is_err()
    );
    undo.apply(&mut project).unwrap();
    assert_eq!(project, before);
    length(StepEdit::Length(Some(2.0)))
        .apply(&mut project)
        .unwrap();
    length(StepEdit::Length(None)).apply(&mut project).unwrap();
    assert_eq!(compile(&project).to_json(), compile(&before).to_json());
}

#[test]
fn grouped_tracks_share_a_bus_strip_and_inserts_and_ungroup_exactly() {
    let render = |project: &Project| {
        let mut engine = Engine::with_patch(
            &confu_modules::MODULES,
            48_000.0,
            128,
            &Patch::from_json(&compile(project).to_json(), &confu_modules::MODULES).unwrap(),
        );
        from_the_top(&mut engine)
    };
    let original = Project::legacy_factory();
    let mut project = original.clone();
    let tracks = |project: &Project| project.tracks().iter().map(|t| t.seq).collect::<Vec<_>>();
    let before = tracks(&project);
    // The lead (last) joins the kick (first): the kit's lanes share one
    // voice, so the whole kit joins, and the lead moves up beside it.
    let undo_group = edit(
        &mut project,
        TopologyEdit::GroupTracks {
            tracks: vec![Slot::LEAD_SEQ, Slot::DRUM_SEQS[0]],
            strip: 16,
            name: "Beat".into(),
        },
    );
    let mut order = Slot::DRUM_SEQS.to_vec();
    order.extend([Slot::LEAD_SEQ, Slot::BASS_SEQ]);
    assert_eq!(tracks(&project), order);
    let routing = project.topology();
    assert_eq!(routing.groups.len(), 1);
    assert_eq!(routing.voice(Slot::DRUMS).unwrap().group, Some(16));
    assert_eq!(routing.voice(Slot::LEAD).unwrap().group, Some(16));
    assert_eq!(routing.voice(Slot::BASS).unwrap().group, None);

    // At rest the group is a wire: only the summing order differs.
    let (dry, grouped) = (render(&original), render(&project));
    let worst = dry
        .iter()
        .zip(&grouped)
        .map(|(a, b)| (a - b).abs())
        .fold(0.0, f32::max);
    assert!(worst < 1e-6, "a resting group changes the sound by {worst}");
    assert!(dry.iter().any(|x| x.abs() > 0.05), "the song plays");

    // Its fader moves only its members; mute silences them.
    let mut quiet = project.clone();
    Command::SetParam {
        block: 16,
        id: "mute".into(),
        value: Some(1.0),
    }
    .apply(&mut quiet)
    .unwrap();
    let mut bass_only = original.clone();
    for (block, id) in [(Slot::MIXER, "ch1_mute"), (Slot::MIXER, "ch3_mute")] {
        Command::SetParam {
            block,
            id: id.into(),
            value: Some(1.0),
        }
        .apply(&mut bass_only)
        .unwrap();
    }
    let (a, b) = (render(&quiet), render(&bass_only));
    let worst = a
        .iter()
        .zip(&b)
        .map(|(x, y)| (x - y).abs())
        .fold(0.0, f32::max);
    assert!(
        worst < 1e-6,
        "a muted group equals muting its channels: {worst}"
    );

    // Inserts on the group colour the whole group.
    let mut wet = project.clone();
    edit(
        &mut wet,
        TopologyEdit::InsertBlock {
            chain: Chain::Group(16),
            index: 0,
            block: effect(17, "confu.delay"),
        },
    );
    assert_ne!(render(&wet), grouped);

    // The routing switch belongs to the group, never to a knob.
    assert!(
        Command::SetParam {
            block: Slot::MIXER,
            id: "ch2_bus".into(),
            value: Some(1.0),
        }
        .apply(&mut project.clone())
        .is_err()
    );

    // Save, rename, move a track out, ungroup; undo walks back exactly.
    let saved = Project::from_json(&wet.to_json()).unwrap();
    assert_eq!(saved, wet);
    let mut history = vec![edit(
        &mut wet,
        TopologyEdit::RenameGroup {
            group: 16,
            name: "Drums".into(),
        },
    )];
    assert_eq!(wet.topology().group(16).unwrap().name, "Drums");
    history.push(edit(
        &mut wet,
        TopologyEdit::SetTrackGroup {
            track: Slot::LEAD_SEQ,
            group: None,
        },
    ));
    assert_eq!(wet.topology().voice(Slot::LEAD).unwrap().group, None);
    history.push(edit(&mut wet, TopologyEdit::Ungroup(16)));
    assert!(wet.topology().groups.is_empty());
    assert!(wet.param(17, "mix").is_none());
    for undo in history.into_iter().rev() {
        undo.apply(&mut wet).unwrap();
    }
    assert_eq!(wet, saved);
    undo_group.apply(&mut project).unwrap();
    assert_eq!(project, original);
    assert_eq!(tracks(&project), before);

    // A fifth group has no bus to go to; a long name is refused.
    let mut full = original.clone();
    for (i, track) in [Slot::DRUM_SEQS[0], Slot::BASS_SEQ, Slot::LEAD_SEQ]
        .into_iter()
        .enumerate()
    {
        edit(
            &mut full,
            TopologyEdit::GroupTracks {
                tracks: vec![track],
                strip: 20 + i as u32,
                name: "G".into(),
            },
        );
    }
    edit(
        &mut full,
        TopologyEdit::GroupTracks {
            tracks: vec![Slot::BASS_SEQ],
            strip: 23,
            name: "G".into(),
        },
    );
    for (strip, name) in [(24, "G"), (25, "Too long a name")] {
        assert!(
            Command::Topology(TopologyEdit::GroupTracks {
                tracks: vec![Slot::LEAD_SEQ],
                strip,
                name: name.into(),
            })
            .apply(&mut full.clone())
            .is_err()
        );
    }
}

#[test]
fn a_ducker_keyed_to_the_kick_hears_its_notes_and_lets_go_when_it_is_deleted() {
    let mut project = Project::factory();
    let kick = project.tracks()[0].seq;
    let bass = project
        .tracks()
        .iter()
        .find(|t| t.name == "Bass")
        .unwrap()
        .target;
    edit(
        &mut project,
        TopologyEdit::InsertBlock {
            chain: Chain::Voice(bass),
            index: 0,
            block: effect(9_100, "confu.ducker"),
        },
    );
    // Only a ducker takes a key, and only a real track.
    assert!(
        Command::Topology(TopologyEdit::SetKey {
            block: 9_100,
            key: Some(4_242)
        })
        .apply(&mut project)
        .is_err()
    );
    let undo = edit(
        &mut project,
        TopologyEdit::SetKey {
            block: 9_100,
            key: Some(kick),
        },
    );
    let compiled = compile(&project);
    let (seq, duck) = (compiled.slots[&kick], compiled.slots[&9_100]);
    assert!(
        compiled
            .cables
            .contains(&((seq, "events"), (duck, "events")))
    );
    // Saved and read back.
    assert_eq!(Project::from_json(&project.to_json()).unwrap(), project);
    // Deleting the kick track sends the ducker back to the beat; undo restores both.
    let keyed = project.clone();
    let restore = edit(&mut project, TopologyEdit::RemoveTrack(kick));
    let voice = project
        .topology()
        .voices
        .iter()
        .find(|v| v.instrument.id == bass)
        .unwrap();
    assert_eq!(voice.effects[0].key, None);
    restore.apply(&mut project).unwrap();
    assert_eq!(project, keyed);
    undo.apply(&mut project).unwrap();
    assert!(
        !compile(&project)
            .cables
            .iter()
            .any(|c| c.1.0 == compile(&project).slots[&9_100] && c.1.1 == "events")
    );
}

/// The factory song with an insert from a newer build on the drums: a
/// module this build doesn't know, with its params and a scene value.
fn song_from_the_future() -> String {
    let factory = Project::factory().to_json();
    let with_insert = factory.replacen(
        r#""effects":[]"#,
        r#""effects":[{"id":40,"module":"confu.wah","key":1}]"#,
        1,
    );
    let with_params = with_insert.replacen(
        r#""params":{"#,
        r#""params":{"40":{"depth":0.7,"gate":-3},"#,
        1,
    );
    let with_scene = with_params.replacen(
        r#""scenes":[{"params":{}}"#,
        r#""scenes":[{"params":{"40":{"depth":0.2}}}"#,
        1,
    );
    assert!(with_scene.contains(r#""depth":0.7"#) && with_scene.contains(r#""depth":0.2"#));
    with_scene
}

#[test]
fn a_pedal_from_a_newer_build_loads_passes_sound_and_writes_back_unchanged() {
    let text = song_from_the_future();
    let project = Project::from_json(&text).unwrap();
    let missing = project.topology().voices[0].effects[0];
    assert!(missing.is_missing());
    assert_eq!(project.topology().missing[&40], "confu.wah");
    // Written back exactly: module ID, params and key.
    assert_eq!(Project::from_json(&project.to_json()).unwrap(), project);
    let saved = project.to_json();
    assert!(
        saved.contains(r#"{"id":40,"module":"confu.wah","key":1}"#),
        "{saved}"
    );
    assert!(saved.contains(r#""40":{"depth":0.7,"gate":-3}"#), "{saved}");
    // A hole in the chain: the engine gets exactly the song without it.
    assert_eq!(
        compile(&project).to_json(),
        compile(&Project::factory()).to_json()
    );
}

#[test]
fn a_missing_pedal_can_be_removed_and_restored_but_not_edited_or_added() {
    let mut project = Project::from_json(&song_from_the_future()).unwrap();
    let before = project.clone();
    assert!(
        Command::SetParam {
            block: 40,
            id: "depth".into(),
            value: Some(0.2),
        }
        .apply(&mut project)
        .is_err()
    );
    let insert = TopologyEdit::InsertBlock {
        chain: Chain::Master,
        index: 0,
        block: effect(41, confu_song::MISSING.id),
    };
    // Capturing a scene can't read the missing pedal; it keeps its values.
    let undo_scene = Command::SetScene {
        index: 0,
        scene: Box::default(),
    }
    .apply(&mut project)
    .unwrap();
    assert_eq!(project.scenes()[0].params[&40]["depth"], 0.2);
    undo_scene.apply(&mut project).unwrap();
    // The stand-in comes only from a stored song, never from an edit.
    assert!(Command::Topology(insert).apply(&mut project).is_err());
    let undo = edit(&mut project, TopologyEdit::RemoveBlock(40));
    assert!(project.topology().missing.is_empty());
    assert!(!project.to_json().contains("confu.wah"));
    undo.apply(&mut project).unwrap();
    assert_eq!(project, before);
    // Only inserts can be stand-ins: an unknown instrument still fails.
    let unknown_voice = Project::factory()
        .to_json()
        .replacen("confu.drums", "confu.nonesuch", 1);
    assert!(Project::from_json(&unknown_voice).is_err());
}

#[test]
fn every_knob_reaches_the_engine_live_without_a_graph_rebuild() {
    use confu_song::{EngineOp, EngineState, diff};
    // The factory song with one of every effect on the bass voice.
    let mut project = Project::factory();
    let effects = confu_modules::REGISTRY
        .iter()
        .filter(|d| d.kind == confu_sdk::ModuleKind::Effect);
    for (i, d) in effects.enumerate() {
        let block = effect(500 + i as u32, d.id);
        let insert = TopologyEdit::InsertBlock {
            chain: Chain::Voice(Slot::BASS),
            index: 0,
            block,
        };
        // Some effects belong elsewhere (the master limiter); skip those.
        let _ = Command::Topology(insert).apply(&mut project);
    }
    let base = compile(&project);
    let state = EngineState::of(&base);
    let mut checked = 0;
    let mut indirect = Vec::new();
    for block in 0..1_000 {
        let Some(d) = project.block_descriptor(block) else {
            continue;
        };
        for p in d.params {
            let now = project.param(block, p.id).unwrap_or(f64::from(p.default)) as f32;
            let travel = p.to_normalized(now);
            let next = p.from_normalized(if travel < 0.5 {
                travel + 0.4
            } else {
                travel - 0.4
            });
            if next == now {
                continue;
            }
            let mut edited = project.clone();
            let set = Command::SetParam {
                block,
                id: p.id.into(),
                value: Some(f64::from(next)),
            };
            if set.apply(&mut edited).is_err() {
                continue; // owned by another control (sequencer steps, routing)
            }
            let compiled = compile(&edited);
            let at = format!("{}.{}", d.id, p.id);
            assert!(base.same_graph(&compiled), "{at} rebuilds the graph");
            // The record the UI sends while dragging (the block's slot, the
            // param's index, the value) is exactly what the commit sends.
            let ops = diff(&state, &EngineState::of(&compiled));
            let slot = compiled.slots[&block];
            let index = d.params.iter().position(|q| q.id == p.id).unwrap() as u32;
            let live = EngineOp::Param {
                slot,
                index,
                value: f64::from(next),
            };
            if !ops.contains(&live) {
                // A value the compiler moves elsewhere (a drum split, a
                // track's level) is not a plain knob: list it.
                indirect.push(format!("{at}: {ops:?}"));
            }
            checked += 1;
        }
    }
    assert!(checked > 150, "only {checked} knobs checked");
    assert!(indirect.is_empty(), "{}", indirect.join("\n"));
}

#[test]
fn a_bypass_cuts_by_default_and_time_pedals_can_ring_out() {
    let mut project = Project::legacy_factory();
    for (id, module) in [(16, "confu.delay"), (17, "confu.distortion")] {
        edit(
            &mut project,
            TopologyEdit::InsertBlock {
                chain: Chain::Voice(Slot::BASS),
                index: 0,
                block: Block {
                    bypass: true,
                    ..effect(id, module)
                },
            },
        );
    }
    let code = |project: &Project, id| {
        let compiled = compile(project);
        let slot = compiled.slots[&id];
        compiled
            .modules
            .iter()
            .find(|m| m.slot == slot)
            .unwrap()
            .bypass
    };
    // Transparent by default: both cut.
    assert_eq!((code(&project, 16), code(&project, 17)), (1, 1));
    let set = |block, trails| TopologyEdit::SetTrails { block, trails };
    let undo = edit(&mut project, set(16, true));
    assert_eq!(code(&project, 16), 2, "the delay rings out");
    assert!(
        Command::Topology(set(17, true))
            .apply(&mut project)
            .is_err(),
        "a distortion has no tail"
    );
    let saved = Project::from_json(&project.to_json()).unwrap();
    assert_eq!(saved, project);
    assert!(project.to_json().contains(r#""trails":true"#));
    undo.apply(&mut project).unwrap();
    assert_eq!(code(&project, 16), 1);
}

#[test]
fn a_stereo_instrument_reaches_its_mixer_channel_on_both_sides() {
    // The poly is the first instrument with two outputs: its chorus is
    // stereo. Put it on the bass track and give a step a chord.
    let mut project = Project::factory();
    let bass = project
        .tracks()
        .iter()
        .position(|t| t.name == "Bass")
        .unwrap();
    let block = project.tracks()[bass].target;
    edit(
        &mut project,
        TopologyEdit::ReplaceInstrument {
            block,
            module: "confu.poly",
        },
    );
    let track = project.tracks()[bass].seq;
    Command::SetStep {
        track,
        pattern: PatternId(0),
        step: 0,
        value: Some(Step {
            chord: vec![3, 7],
            ..Step::on_note(0.9, 12)
        }),
    }
    .apply(&mut project)
    .unwrap();
    let compiled = compile(&project);
    let slot = compiled.slots[&block];
    let sides: Vec<&str> = compiled
        .cables
        .iter()
        .filter(|(from, _)| from.0 == slot)
        .map(|(from, _)| from.1)
        .collect();
    assert_eq!(sides, ["l", "r"], "both outputs wired");
    let (left, right) = audio(&compiled.to_json(), false);
    // The chorus makes the two sides differ.
    assert!(left.iter().zip(&right).any(|(l, r)| (l - r).abs() > 1.0e-4));
}

#[test]
fn groups_move_past_neighbours_and_grow_or_shrink_at_their_right_edge() {
    let mut project = Project::legacy_factory();
    let original = project.clone();
    let tracks = |project: &Project| project.tracks().iter().map(|t| t.seq).collect::<Vec<_>>();
    let drums = Slot::DRUM_SEQS.to_vec();
    let fails =
        |project: &mut Project, edit: TopologyEdit| Command::Topology(edit).apply(project).is_err();
    let mv = |group, step| TopologyEdit::MoveGroup { group, step };
    let resize = |group, grow| TopologyEdit::ResizeGroup { group, grow };
    let mut order = drums.clone();
    order.extend([Slot::BASS_SEQ, Slot::LEAD_SEQ]);
    assert_eq!(tracks(&project), order);

    let mut history = vec![edit(
        &mut project,
        TopologyEdit::GroupTracks {
            tracks: vec![Slot::BASS_SEQ],
            strip: 16,
            name: "Low".into(),
        },
    )];
    // Past one track left, then right again, then to the right edge.
    history.push(edit(&mut project, mv(16, -1)));
    let mut left = drums[..drums.len() - 1].to_vec();
    left.extend([Slot::BASS_SEQ, *drums.last().unwrap(), Slot::LEAD_SEQ]);
    assert_eq!(tracks(&project), left);
    history.push(edit(&mut project, mv(16, 1)));
    history.push(edit(&mut project, mv(16, 1)));
    assert_eq!(tracks(&project).last(), Some(&Slot::BASS_SEQ));
    assert!(fails(&mut project, mv(16, 1)), "the right edge holds");
    assert!(fails(&mut project, mv(16, 2)), "one place at a time");
    assert!(
        fails(&mut project, resize(16, true)),
        "nothing to grow into"
    );
    history.push(edit(&mut project, mv(16, -1)));
    assert_eq!(tracks(&project), order);

    // Grow by the lead, shrink back; the last track cannot leave.
    history.push(edit(&mut project, resize(16, true)));
    assert_eq!(
        project.topology().voice(Slot::LEAD).unwrap().group,
        Some(16)
    );
    history.push(edit(&mut project, resize(16, false)));
    assert_eq!(project.topology().voice(Slot::LEAD).unwrap().group, None);
    assert_eq!(tracks(&project), order);
    assert!(fails(&mut project, resize(16, false)));

    // A neighbouring group is passed whole and never grown into.
    history.push(edit(
        &mut project,
        TopologyEdit::GroupTracks {
            tracks: drums.clone(),
            strip: 20,
            name: "Kit".into(),
        },
    ));
    history.push(edit(&mut project, mv(16, -1)));
    let mut first = vec![Slot::BASS_SEQ];
    first.extend(drums.iter().copied());
    first.push(Slot::LEAD_SEQ);
    assert_eq!(tracks(&project), first);
    assert!(fails(&mut project, resize(16, true)));
    assert!(fails(&mut project, mv(99, 1)), "no such group");

    for undo in history.into_iter().rev() {
        undo.apply(&mut project).unwrap();
    }
    assert_eq!(project, original);
}

#[test]
fn any_pedal_opens_a_return_and_closing_it_forgets_its_sends_exactly() {
    let mut project = Project::factory();
    let (mixer, bus) = (project.topology().mixer, project.topology().bus);
    let before = project.clone();
    let add = |send, id| TopologyEdit::AddReturn {
        send,
        block: effect(id, "confu.saturator"),
    };
    let undo_add = edit(&mut project, add(2, 40));
    assert!(
        Command::Topology(add(2, 41)).apply(&mut project).is_err(),
        "one return per send"
    );
    for (block, id) in [(mixer, "ch1_send_c"), (bus, "return_c")] {
        Command::SetParam {
            block,
            id: id.into(),
            value: Some(0.5),
        }
        .apply(&mut project)
        .unwrap();
    }
    let compiled = compile(&project);
    let (m, s, b) = (
        compiled.slots[&mixer],
        compiled.slots[&40],
        compiled.slots[&bus],
    );
    // A stereo pedal hears its send on both sides and returns on C.
    for cable in [
        ((m, "send_c"), (s, "l")),
        ((m, "send_c"), (s, "r")),
        ((s, "l"), (b, "return_c_l")),
        ((s, "r"), (b, "return_c_r")),
    ] {
        assert!(compiled.cables.contains(&cable), "{cable:?}");
    }
    let saved = Project::from_json(&project.to_json()).unwrap();
    assert_eq!(saved, project);

    let with_levels = project.clone();
    let undo_remove = edit(&mut project, TopologyEdit::RemoveReturn(2));
    let json = project.to_json();
    assert!(
        !json.contains("send_c") && !json.contains("return_c"),
        "{json}"
    );
    assert!(!compile(&project).slots.contains_key(&40));
    undo_remove.apply(&mut project).unwrap();
    assert_eq!(project, with_levels);
    undo_add.apply(&mut project).unwrap();
    assert_eq!(project, before);
}
