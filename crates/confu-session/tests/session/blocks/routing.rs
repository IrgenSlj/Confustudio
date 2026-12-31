use confu_song::KeySource;

use super::*;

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
    // Only a real track.
    assert!(
        Command::Topology(TopologyEdit::SetKey {
            block: 9_100,
            key: Some(KeySource::Notes(4_242))
        })
        .apply(&mut project)
        .is_err()
    );
    let undo = edit(
        &mut project,
        TopologyEdit::SetKey {
            block: 9_100,
            key: Some(KeySource::Notes(kick)),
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
        r#""effects":[{"id":40,"module":"confu.wah","key":{"notes":1}}]"#,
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
        saved.contains(r#"{"id":40,"module":"confu.wah","key":{"notes":1}}"#),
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

/// A track can leave its group's side by `MoveTrack`. A group then moves past
/// the part it meets, never past the one that lies elsewhere.
#[test]
fn a_group_moves_past_the_near_part_of_a_group_that_was_split() {
    let mut project = Project::legacy_factory();
    let tracks = |project: &Project| project.tracks().iter().map(|t| t.seq).collect::<Vec<_>>();
    let group = |tracks: &[BlockId], strip| TopologyEdit::GroupTracks {
        tracks: tracks.to_vec(),
        strip,
        name: "Group".into(),
    };
    let (kick, rest) = Slot::DRUM_SEQS.split_first().unwrap();
    let pair = [Slot::BASS_SEQ, Slot::LEAD_SEQ];
    edit(&mut project, group(&Slot::DRUM_SEQS, 20));
    edit(&mut project, group(&pair, 16));
    let last = project.tracks().len() - 1;
    for track in rest {
        let (track, index) = (*track, last);
        edit(&mut project, TopologyEdit::MoveTrack { track, index });
    }
    let split = [&[*kick][..], &pair, rest].concat();
    assert_eq!(tracks(&project), split);

    let mv = |step| TopologyEdit::MoveGroup { group: 16, step };
    let undo = edit(&mut project, mv(1));
    assert_eq!(tracks(&project), [&[*kick][..], rest, &pair].concat());
    undo.apply(&mut project).unwrap();
    assert_eq!(tracks(&project), split);
    edit(&mut project, mv(-1));
    assert_eq!(tracks(&project), [&pair[..], &[*kick], rest].concat());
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
    // A stereo pedal hears each side of its send and returns on C.
    for cable in [
        ((m, "send_c"), (s, "l")),
        ((m, "send_c_r"), (s, "r")),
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
