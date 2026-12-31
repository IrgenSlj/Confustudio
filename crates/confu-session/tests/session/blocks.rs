//! Structural editing, stable addresses, and legacy audio compatibility.

use confu_engine::{Engine, Patch};
use confu_session::History;
use confu_song::{
    Block, BlockId, Chain, Command, PatternId, Project, Row, Slot, SongId, Step, Steps,
    TopologyEdit, Track, TrackKind, Voice,
};

use crate::common::{compile, send};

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
            include_str!("../../../../tests/legacy/doc/factory-song.json"),
            include_str!("../../../../tests/legacy/doc/factory-patch.json"),
            false,
        ),
        (
            include_str!("../../../../tests/legacy/doc/rich-song.json"),
            include_str!("../../../../tests/legacy/doc/rich-patch.json"),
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
    let row = |pattern, bars| Row::new(pattern, bars);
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
    use confu_song::automation::{Breakpoint, Knot, Then};
    use confu_song::modulators::Modulator;
    let mut project = Project::factory();
    let bass = project
        .tracks()
        .iter()
        .find(|t| t.name == "Bass")
        .unwrap()
        .seq;
    let point = |at, value, tension| Breakpoint { at, value, tension };
    let wave = project.fresh_ids().next().unwrap();
    let modulator = Modulator {
        block: Block::new(wave, "confu.lfo"),
        track: bass,
        shape: vec![point(0.0, -1.0, 0.0), point(0.5, 1.0, 0.0)],
    };
    let route = |param: &str| Command::SetRoute {
        from: wave,
        output: "out",
        to: Slot::BASS,
        param: param.into(),
        amount: Some(0.3),
    };
    let knot = |at, then| Knot { at, then };
    let (value, bend) = (0.8, 0.5);
    let draw = |param: &str| Command::SetCurve {
        block: Slot::BASS,
        param: param.into(),
        over: PatternId(0).into(),
        points: Some(
            vec![
                knot(0.0, Then::Hold(0.1)),
                knot(8.0, Then::Line { value, bend }),
                knot(12.0, Then::Rest),
            ]
            .into(),
        ),
    };
    let before = project.clone();
    let undo = Command::Batch(vec![
        draw("sustain"),
        Command::Topology(TopologyEdit::AddModulator(modulator)),
        route("resonance"),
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
        (synth.modulation[0].lanes.iter())
            .map(|l| (l.pattern, l.seq, l.points.clone()))
            .collect::<Vec<_>>(),
        [(
            0,
            Some(compiled.slots[&bass]),
            vec![[0.0, 0.1, 2.0], [8.0, 0.8, 0.5], [12.0, 0.0, 3.0]]
        )],
        "the pattern's curve, in steps, placed by the track's sequencer"
    );
    let from = (compiled.slots[&wave], "out");
    assert_eq!(synth.modulation[1].sources, [(from, 0.3)]);
    let patch = Patch::from_json(&compiled.to_json(), &confu_modules::MODULES).unwrap();
    assert!(patch.modules.iter().any(|m| m.modulation.len() == 2));
    // A modulation change is a live edit (carry), not a param record.
    assert!(!compile(&before).same_graph(&compiled));
    // Exact undo.
    undo.apply(&mut project).unwrap();
    assert_eq!(project, before);
    // A param the instrument lacks is refused.
    assert!(draw("kick_tune").apply(&mut project).is_err());
    assert!(route("resonance").apply(&mut project).is_err(), "no wave");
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

mod keys;
mod routing;
