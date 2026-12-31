//! Tests for the song command language.

use super::*;
use alloc::borrow::ToOwned;
use alloc::collections::BTreeMap;

use crate::Slot;

const P0: PatternId = PatternId(0);
const S0: SongId = SongId(0);

/// Targets overlap where their edits do not commute: by step within
/// one sequence, by equality elsewhere.
#[test]
fn targets_overlap_by_step_within_a_sequence() {
    use Target::*;
    let (t, u, p, q) = (3, 4, P0, PatternId(1));
    let cases = [
        (Step(t, p, 2), Step(t, p, 2), true),
        (Step(t, p, 2), Step(t, p, 3), false),
        (Step(t, p, 2), Step(u, p, 2), false),
        (Step(t, p, 2), Step(t, q, 2), false),
        (Step(t, p, 2), Steps(t, p, vec![1, 2]), true),
        (Steps(t, p, vec![0, 4]), Steps(t, p, vec![1, 2]), false),
        (Sequence(t, p), Step(t, p, 9), true),
        (Length(t, p), Steps(t, p, vec![15]), true),
        (
            Curve(3, "cutoff".into(), p.into()),
            Curve(3, "cutoff".into(), p.into()),
            true,
        ),
        (
            Curve(3, "cutoff".into(), p.into()),
            Curve(3, "cutoff".into(), q.into()),
            false,
        ),
        (Curve(3, "cutoff".into(), p.into()), Length(3, p), false),
        (Length(t, p), Length(t, q), false),
        (Param(3, "cutoff".into()), Param(3, "cutoff".into()), true),
        (Param(3, "cutoff".into()), Param(3, "q".into()), false),
        (Param(3, "cutoff".into()), Step(t, p, 0), false),
        (Tempo(S0), Swing(S0), false),
    ];
    for (a, b, overlap) in cases {
        assert_eq!(a.overlaps(&b), overlap, "{a:?} and {b:?}");
        assert_eq!(b.overlaps(&a), overlap, "{b:?} and {a:?}");
    }
    let batch = Command::Batch(vec![
        Command::SetTempo {
            song: S0,
            tempo: 90.0,
        },
        Command::EditStep {
            track: t,
            pattern: p,
            step: 1,
            edit: StepEdit::Played {
                note: 0,
                chord: vec![],
                velocity: 1.0,
            },
        },
    ]);
    assert_eq!(batch.places(), Some(vec![Tempo(S0), Step(t, p, 1)]));
    let structural = Command::Batch(vec![batch, Command::RemovePattern(q)]);
    assert_eq!(structural.places(), None);
}

fn steps(project: &Project, track: BlockId) -> &Steps {
    &project.sequence(track, P0).unwrap().steps
}

#[test]
fn inverse_restores_the_project() {
    let original = Project::factory();
    let mut project = original.clone();
    let commands = [
        Command::SetTempo {
            song: S0,
            tempo: 90.0,
        },
        Command::SetSwing {
            song: S0,
            swing: 0.0,
        },
        Command::SetParam {
            block: Slot::DELAY,
            id: "time".to_owned(),
            value: None,
        },
        Command::SetParam {
            block: Slot::DRUMS,
            id: "kick_tune".to_owned(),
            value: Some(60.0),
        },
        Command::SetStep {
            track: 0,
            pattern: P0,
            step: 2,
            value: Some(Step::new(0.5)),
        },
        Command::SetSteps {
            track: 1,
            pattern: P0,
            steps: Steps::default(),
        },
        Command::SetLength {
            track: 1,
            pattern: P0,
            length: 7,
        },
        Command::SetRows {
            song: S0,
            rows: vec![Row::new(P0, 8)],
        },
    ];
    for c in commands {
        let inverse = c.clone().apply(&mut project).unwrap();
        assert_ne!(project, original, "{c:?} changed nothing");
        inverse.apply(&mut project).unwrap();
        assert_eq!(project, original, "{c:?} was not undone exactly");
    }
}

#[test]
fn a_bar_paste_changes_only_that_bar_and_undoes_exactly() {
    let mut project = Project::factory();
    let track = project.tracks[0].seq;
    let mut bar = vec![None; PAGE_STEPS].into_boxed_slice();
    bar[3] = Some(Step::new(0.6));
    let before = project.clone();
    let inverse = Command::SetBar {
        track,
        pattern: P0,
        step: 2 * PAGE_STEPS,
        steps: bar.clone(),
    }
    .apply(&mut project)
    .unwrap();
    let now = steps(&project, track);
    assert_eq!(now[2 * PAGE_STEPS + 3], Some(Step::new(0.6)));
    for (i, (now, was)) in now.iter().zip(steps(&before, track).iter()).enumerate() {
        if !(2 * PAGE_STEPS..3 * PAGE_STEPS).contains(&i) {
            assert_eq!(now, was, "step {i} outside the bar changed");
        }
    }
    inverse.apply(&mut project).unwrap();
    assert_eq!(project, before);
    let past_end = Command::SetBar {
        track,
        pattern: P0,
        step: STEPS - PAGE_STEPS + 1,
        steps: bar,
    };
    assert!(past_end.apply(&mut project).is_err());
    assert_eq!(project, before);
}

#[test]
fn a_failing_batch_changes_nothing() {
    let original = Project::factory();
    let mut project = original.clone();
    let batch = Command::Batch(vec![
        Command::SetTempo {
            song: S0,
            tempo: 100.0,
        },
        Command::SetStep {
            track: 0,
            pattern: P0,
            step: 1,
            value: Some(Step::new(0.3)),
        },
        Command::SetStep {
            track: 0,
            pattern: P0,
            step: 2,
            value: Some(Step {
                ratchet: 99,
                ..Step::new(0.3)
            }),
        },
    ]);
    assert!(batch.apply(&mut project).is_err());
    assert_eq!(project, original);
}

/// C3: a block's ID is all that names it. Adding a block, a return, a
/// group or a voice with its lane, setting its params and scene values
/// and removing it again gives back the project exactly, so an ID freed
/// by a removal can be offered again without the new block inheriting
/// anything.
#[test]
fn pattern_c3_a_removed_block_leaves_nothing_under_its_id() {
    use crate::{Block, Chain, Track, TrackKind, Voice};
    let base = Project::factory();
    let mut fresh = base.fresh_ids();
    let (id, lane) = (fresh.next().unwrap(), fresh.next().unwrap());
    assert!(base.topology.blocks().all(|b| b.id != id));
    assert!(base.tracks.iter().all(|t| t.seq != id));

    let instrument = base.topology.voices[0].instrument.id;
    let send = (0..crate::MAX_RETURNS)
        .find(|s| base.topology.returns.iter().all(|r| r.send != *s))
        .unwrap();
    let block = Block::new(id, "confu.overdrive");
    let channel = (0..)
        .find(|c| base.topology.voices.iter().all(|v| v.channel != *c))
        .unwrap();
    let added: [(&str, Command, Command); 5] = [
        (
            "voice insert",
            Command::Topology(TopologyEdit::InsertBlock {
                chain: Chain::Voice(instrument),
                index: 0,
                block,
            }),
            Command::Topology(TopologyEdit::RemoveBlock(id)),
        ),
        (
            "master insert",
            Command::Topology(TopologyEdit::InsertBlock {
                chain: Chain::Master,
                index: 0,
                block,
            }),
            Command::Topology(TopologyEdit::RemoveBlock(id)),
        ),
        (
            "return",
            Command::Topology(TopologyEdit::AddReturn { send, block }),
            Command::Topology(TopologyEdit::RemoveReturn(send)),
        ),
        (
            "group",
            Command::Topology(TopologyEdit::GroupTracks {
                tracks: vec![base.tracks[0].seq],
                strip: id,
                name: "Grp".into(),
            }),
            Command::Topology(TopologyEdit::Ungroup(id)),
        ),
        (
            "voice and its lane",
            Command::Topology(TopologyEdit::InsertTrack {
                index: 0,
                track: Box::new(Track::empty(
                    lane,
                    "Lane".into(),
                    id,
                    TrackKind::Drum { note: 0 },
                )),
                voice: Some(Voice {
                    channel,
                    instrument: Block::new(id, "confu.synth"),
                    effects: Vec::new(),
                    group: None,
                }),
            }),
            Command::Batch(vec![
                Command::Topology(TopologyEdit::RemoveTrack(lane)),
                Command::Topology(TopologyEdit::RemoveVoice(id)),
            ]),
        ),
    ];
    for (what, add, remove) in added {
        let mut project = base.clone();
        add.apply(&mut project).unwrap();
        let d = project.block_descriptor(id).unwrap();
        let p = &d.params[0];
        let value = f64::from(p.min + (p.max - p.min) * 0.37);
        Command::SetParam {
            block: id,
            id: p.id.into(),
            value: Some(value),
        }
        .apply(&mut project)
        .unwrap();
        let mut scene = project.scenes[3].clone();
        scene
            .params
            .entry(id)
            .or_default()
            .insert(p.id.into(), value);
        Command::SetScene {
            index: 3,
            scene: Box::new(scene),
        }
        .apply(&mut project)
        .unwrap();
        assert_ne!(project, base, "{what}");
        remove.apply(&mut project).unwrap();
        assert_eq!(project.to_json(), base.to_json(), "{what}");
    }
}

/// Sequences whose steps `a` and `b` share, over every pattern.
fn shared(a: &Project, b: &Project) -> usize {
    a.patterns
        .iter()
        .zip(&b.patterns)
        .flat_map(|(a, b)| a.tracks.values().zip(b.tracks.values()))
        .filter(|(a, b)| a.steps.shares(&b.steps))
        .count()
}

#[test]
fn pattern_c2_a_structural_undo_shares_every_sequence_and_an_edit_copies_one() {
    use crate::{Block, Chain};
    let mut project = Project::factory();
    let inverse = Command::Topology(TopologyEdit::InsertBlock {
        chain: Chain::Master,
        index: 0,
        block: Block {
            id: 40,
            module: "confu.overdrive",
            bypass: false,
            trails: false,
            key: None,
        },
    })
    .apply(&mut project)
    .unwrap();
    let Command::RestoreProject(before) = &inverse else {
        panic!("a structural edit undoes by snapshot: {inverse:?}");
    };
    let all = project.tracks.len() * project.patterns.len();
    assert_eq!(shared(&project, before), all);

    Command::EditStep {
        track: project.tracks[0].seq,
        pattern: P0,
        step: 0,
        edit: StepEdit::Velocity(0.5),
    }
    .apply(&mut project)
    .unwrap();
    assert_eq!(shared(&project, before), all - 1);
    let kick = project.tracks[0].seq;
    assert_eq!(steps(before, kick), steps(&Project::factory(), kick));
}

#[test]
fn acid_accent_reserves_a_lock_slot_without_invalidating_old_projects() {
    let mut project = Project::factory();
    let (track, block) = (project.tracks[5].seq, project.tracks[5].target);
    Command::Topology(TopologyEdit::ReplaceInstrument {
        block,
        module: "confu.acid",
    })
    .apply(&mut project)
    .unwrap();
    let edit = |edit| Command::EditStep {
        track,
        pattern: P0,
        step: 0,
        edit,
    };
    for param in ["cutoff", "resonance", "decay", "tuning"] {
        edit(StepEdit::Lock(param.to_owned(), Some(1.0)))
            .apply(&mut project)
            .unwrap();
    }
    let unaccented = project.clone();
    assert!(edit(StepEdit::Accent(true)).apply(&mut project).is_err());
    assert_eq!(project, unaccented);

    edit(StepEdit::Lock("tuning".to_owned(), None))
        .apply(&mut project)
        .unwrap();
    edit(StepEdit::Accent(true)).apply(&mut project).unwrap();
    assert!(
        edit(StepEdit::Lock("tuning".to_owned(), Some(1.0)))
            .apply(&mut project)
            .is_err()
    );

    // Older files could store all four locks alongside their accent.
    let mut legacy = steps(&unaccented, track)[0].clone().unwrap();
    legacy.accent = true;
    Command::SetStep {
        track,
        pattern: P0,
        step: 0,
        value: Some(legacy),
    }
    .apply(&mut project)
    .unwrap();
    let before = project.clone();
    let inverse = edit(StepEdit::Lock("tuning".to_owned(), None))
        .apply(&mut project)
        .unwrap();
    inverse.apply(&mut project).unwrap();
    assert_eq!(project, before);
}

#[test]
fn step_gestures_edit_one_property_and_undo_exactly() {
    let mut project = Project::factory();
    let (kick, bass) = (project.tracks[0].seq, project.tracks[5].seq);
    let before = project.clone();
    // An empty step starts from the default and takes the edit.
    let undo = Command::EditStep {
        track: kick,
        pattern: P0,
        step: 1,
        edit: StepEdit::Velocity(0.3),
    }
    .apply(&mut project)
    .unwrap();
    assert_eq!(steps(&project, kick)[1].as_ref().unwrap().velocity, 0.3);
    undo.apply(&mut project).unwrap();
    assert_eq!(project, before);
    // A drum pitch drag locks the voice's tune an octave up.
    Command::EditStep {
        track: kick,
        pattern: P0,
        step: 0,
        edit: StepEdit::Pitch(12.0),
    }
    .apply(&mut project)
    .unwrap();
    let step = steps(&project, kick)[0].clone().unwrap();
    assert_eq!(step.locks, alloc::vec![("kick_tune".into(), 96.0)]);
    Command::EditStep {
        track: kick,
        pattern: P0,
        step: 0,
        edit: StepEdit::Pitch(0.0),
    }
    .apply(&mut project)
    .unwrap();
    assert!(steps(&project, kick)[0].as_ref().unwrap().locks.is_empty());
    // Reset goes back to the root note at normal velocity.
    Command::EditStep {
        track: bass,
        pattern: P0,
        step: 6,
        edit: StepEdit::Reset,
    }
    .apply(&mut project)
    .unwrap();
    let reset = steps(&project, bass)[6].clone().unwrap();
    assert_eq!(
        (reset.note, reset.velocity),
        (Some(0), crate::project::DEFAULT_VELOCITY)
    );
    // Out-of-range values are refused like any step.
    assert!(
        Command::EditStep {
            track: kick,
            pattern: P0,
            step: 0,
            edit: StepEdit::Micro(0.7)
        }
        .apply(&mut project)
        .is_err()
    );
    // The clap has no pitch to lock.
    let clap = project.tracks[2].seq;
    assert!(
        Command::EditStep {
            track: clap,
            pattern: P0,
            step: 0,
            edit: StepEdit::Pitch(3.0)
        }
        .apply(&mut project)
        .is_err()
    );
}

#[test]
fn invalid_commands_are_refused() {
    let mut project = Project::factory();
    let drum_with_row = Command::SetStep {
        track: 0,
        pattern: P0,
        step: 0,
        value: Some(Step::on_note(1.0, 2)),
    };
    let bad = [
        Command::SetTempo {
            song: S0,
            tempo: 1000.0,
        },
        Command::SetSwing {
            song: S0,
            swing: -0.1,
        },
        Command::SetTempo {
            song: SongId(9),
            tempo: 100.0,
        },
        Command::SetParam {
            block: Slot::DRUMS,
            id: "nope".to_owned(),
            value: Some(1.0),
        },
        Command::SetParam {
            block: 0,
            id: "swing".to_owned(),
            value: Some(1.0),
        },
        Command::SetStep {
            track: 99,
            pattern: P0,
            step: 0,
            value: None,
        },
        Command::SetStep {
            track: 0,
            pattern: P0,
            step: STEPS,
            value: None,
        },
        Command::SetStep {
            track: 0,
            pattern: PatternId(9),
            step: 0,
            value: None,
        },
        drum_with_row,
        Command::SetRows {
            song: S0,
            rows: vec![Row::new(P0, 0)],
        },
        Command::SetRows {
            song: S0,
            rows: vec![Row::new(PatternId(9), 1)],
        },
    ];
    for c in bad {
        assert!(c.clone().apply(&mut project).is_err(), "{c:?} should fail");
    }
    assert_eq!(project, Project::factory());
}

/// C11: a copied pattern is a separate copy. It shares its steps with
/// the source until either is written, then they differ apart.
#[test]
fn pattern_c11_a_copied_pattern_changes_apart() {
    let mut project = Project::factory();
    let kick = project.tracks[0].seq;
    let copy = project.fresh_pattern_id().unwrap();
    Command::AddPattern {
        pattern: copy,
        name: "Copy".into(),
        copy: Some(P0),
        at: 1,
    }
    .apply(&mut project)
    .unwrap();
    let (a, b) = (&project.patterns[0], &project.patterns[1]);
    assert!(
        a.tracks
            .values()
            .zip(b.tracks.values())
            .all(|(a, b)| a == b)
    );
    assert!(
        a.tracks
            .values()
            .zip(b.tracks.values())
            .all(|(a, b)| a.steps.shares(&b.steps)),
        "a copy allocates no steps of its own"
    );
    Command::SetStep {
        track: kick,
        pattern: copy,
        step: 3,
        value: Some(Step::new(0.4)),
    }
    .apply(&mut project)
    .unwrap();
    assert_eq!(steps(&project, kick), steps(&Project::factory(), kick));
    assert_eq!(
        project.sequence(kick, copy).unwrap().steps[3],
        Some(Step::new(0.4))
    );
}

/// C11: every bank and song edit undoes exactly, removing a pattern
/// takes its rows with it, and undo brings them back.
#[test]
fn pattern_c11_bank_and_song_edits_undo_exactly() {
    let base = Project::factory();
    let mut project = base.clone();
    let p1 = PatternId(1);
    let s1 = SongId(1);
    let row = |pattern, bars| Row::new(pattern, bars);
    let setup = [
        Command::AddPattern {
            pattern: p1,
            name: "B".into(),
            copy: None,
            at: 1,
        },
        Command::SetRows {
            song: S0,
            rows: vec![row(P0, 4), row(p1, 2), row(P0, 1)],
        },
        Command::AddSong {
            song: s1,
            name: "Second".into(),
            copy: Some(S0),
            at: 1,
        },
    ];
    for c in setup {
        c.apply(&mut project).unwrap();
    }
    assert_eq!(
        project.song(s1).unwrap().rows,
        project.song(S0).unwrap().rows
    );

    let edits = [
        Command::RemovePattern(p1),
        Command::RemovePattern(P0),
        Command::RenamePattern {
            pattern: p1,
            name: "Chorus".into(),
        },
        Command::MovePattern { pattern: p1, at: 0 },
        Command::AddPattern {
            pattern: PatternId(15),
            name: "Last".into(),
            copy: Some(p1),
            at: 0,
        },
        Command::RemoveSong(S0),
        Command::RemoveSong(s1),
        Command::RenameSong {
            song: s1,
            name: "Encore".into(),
        },
        Command::MoveSong { song: s1, at: 0 },
        Command::SetCurve {
            block: project.tracks[5].target,
            param: "cutoff".into(),
            over: p1.into(),
            points: Some(
                vec![crate::automation::Knot {
                    at: 0.0,
                    then: crate::automation::Then::Hold(500.0),
                }]
                .into(),
            ),
        },
    ];
    for c in edits {
        let before = project.clone();
        let inverse = c.clone().apply(&mut project).unwrap();
        assert_ne!(project, before, "{c:?} changed nothing");
        if let Command::RemovePattern(gone) = c {
            assert!(project.pattern(gone).is_none());
            for song in project.songs() {
                assert!(song.rows.iter().all(|r| r.pattern != gone), "{c:?}");
            }
        }
        inverse.apply(&mut project).unwrap();
        assert_eq!(project, before, "{c:?} was not undone exactly");
        assert_eq!(project.to_json(), before.to_json(), "{c:?}");
    }
}

/// C11: a project keeps at least one pattern and one song; IDs are
/// unique and below their bound, names are bounded and places exist.
#[test]
fn pattern_c11_the_bank_refuses_what_breaks_it() {
    let mut project = Project::factory();
    let bad = [
        Command::RemovePattern(P0),
        Command::RemoveSong(S0),
        Command::AddPattern {
            pattern: P0,
            name: "Twin".into(),
            copy: None,
            at: 0,
        },
        Command::AddPattern {
            pattern: PatternId(MAX_PATTERNS as u32),
            name: "Far".into(),
            copy: None,
            at: 0,
        },
        Command::AddPattern {
            pattern: PatternId(1),
            name: "Too long a name".into(),
            copy: None,
            at: 0,
        },
        Command::AddPattern {
            pattern: PatternId(1),
            name: String::new(),
            copy: None,
            at: 0,
        },
        Command::AddPattern {
            pattern: PatternId(1),
            name: "Gap".into(),
            copy: None,
            at: 2,
        },
        Command::AddPattern {
            pattern: PatternId(1),
            name: "Ghost".into(),
            copy: Some(PatternId(7)),
            at: 0,
        },
        Command::MovePattern { pattern: P0, at: 1 },
        Command::RenamePattern {
            pattern: PatternId(3),
            name: "Who".into(),
        },
        Command::AddSong {
            song: S0,
            name: "Twin".into(),
            copy: None,
            at: 0,
        },
        Command::AddSong {
            song: SongId(MAX_SONGS as u32),
            name: "Far".into(),
            copy: None,
            at: 0,
        },
        Command::RenameSong {
            song: S0,
            name: "\n".into(),
        },
    ];
    for c in bad {
        assert!(c.clone().apply(&mut project).is_err(), "{c:?} should fail");
    }
    assert_eq!(project, Project::factory());
}

/// C11: every pattern holds a sequence for every track, through any
/// track edit and its undo.
#[test]
fn pattern_c11_every_pattern_holds_every_track() {
    use crate::{Block, Track, TrackKind, Voice};
    let dense = |p: &Project| {
        p.patterns.iter().all(|pattern| {
            pattern.tracks.len() == p.tracks.len()
                && p.tracks.iter().all(|t| pattern.tracks.contains_key(&t.seq))
        })
    };
    let mut project = Project::factory();
    Command::AddPattern {
        pattern: PatternId(4),
        name: "Four".into(),
        copy: Some(P0),
        at: 0,
    }
    .apply(&mut project)
    .unwrap();
    let mut fresh = project.fresh_ids();
    let (id, lane) = (fresh.next().unwrap(), fresh.next().unwrap());
    let channel = (0..)
        .find(|c| project.topology.voices.iter().all(|v| v.channel != *c))
        .unwrap();
    let before = project.clone();
    let undo = Command::Topology(TopologyEdit::InsertTrack {
        index: 2,
        track: Box::new(Track::empty(
            lane,
            "Lane".into(),
            id,
            TrackKind::Drum { note: 0 },
        )),
        voice: Some(Voice {
            channel,
            instrument: Block::new(id, "confu.synth"),
            effects: Vec::new(),
            group: None,
        }),
    })
    .apply(&mut project)
    .unwrap();
    assert!(dense(&project));
    let removed = project.tracks[0].seq;
    let undo_removal = Command::Topology(TopologyEdit::RemoveTrack(removed))
        .apply(&mut project)
        .unwrap();
    assert!(dense(&project));
    assert!(
        project
            .patterns
            .iter()
            .all(|p| p.sequence(removed).is_none())
    );
    undo_removal.apply(&mut project).unwrap();
    undo.apply(&mut project).unwrap();
    assert!(dense(&project));
    assert_eq!(project, before);
}

fn refused(result: Result<Command, ProjectError>) -> bool {
    matches!(result, Err(ProjectError::OutOfRange { message, .. }) if message.contains("outside"))
}

/// D1: a client brings param values in their range; a value already in
/// its place may lie outside it (the range narrowed since the project
/// was saved), and undo puts such a value back.
#[test]
fn pattern_d1_a_client_brings_values_in_range() {
    let mut project = Project::factory();
    let set = |v: f64| Command::SetParam {
        block: Slot::DRUMS,
        id: "kick_tune".to_owned(),
        value: Some(v),
    };
    set(120.0).admit(&mut project).unwrap();
    let before = project.clone();
    assert!(refused(set(120.5).admit(&mut project)));
    assert!(refused(set(29.5).admit(&mut project)));
    assert_eq!(project, before);

    set(500.0).apply(&mut project).unwrap();
    set(500.0).admit(&mut project).unwrap();
    let undo = set(60.0).admit(&mut project).unwrap();
    assert_eq!(undo, set(500.0));
    undo.apply(&mut project).unwrap();
    assert_eq!(project.param(Slot::DRUMS, "kick_tune"), Some(500.0));
}

/// D1: the same holds for step locks, by step: a lock may keep a value
/// outside its range in place, never carry one to another step.
#[test]
fn pattern_d1_locks_keep_but_never_bring_values_outside_their_range() {
    let mut project = Project::factory();
    let track = project.tracks[0].seq;
    assert_eq!(project.tracks[0].target, Slot::DRUMS);
    let locked = |v: f64| {
        let mut step = Step::new(1.0);
        step.locks = vec![("kick_tune".to_owned(), v)];
        Some(step)
    };
    let at = |step: usize, v: f64| Command::SetStep {
        track,
        pattern: P0,
        step,
        value: locked(v),
    };
    at(0, 120.0).admit(&mut project).unwrap();
    assert!(refused(at(0, 200.0).admit(&mut project)));
    let lock = |v: Option<f64>| Command::EditStep {
        track,
        pattern: P0,
        step: 0,
        edit: StepEdit::Lock("kick_tune".to_owned(), v),
    };
    assert!(refused(lock(Some(200.0)).admit(&mut project)));
    lock(None).admit(&mut project).unwrap();

    at(0, 200.0).apply(&mut project).unwrap();
    at(0, 200.0).admit(&mut project).unwrap();
    let mut kept = steps(&project, track).clone();
    Command::EditStep {
        track,
        pattern: P0,
        step: 0,
        edit: StepEdit::Velocity(0.5),
    }
    .admit(&mut project)
    .unwrap();
    kept[0] = locked(200.0);
    Command::SetSteps {
        track,
        pattern: P0,
        steps: kept.clone(),
    }
    .admit(&mut project)
    .unwrap();
    kept.swap(0, 1);
    let moved = Command::SetSteps {
        track,
        pattern: P0,
        steps: kept,
    };
    assert!(refused(moved.admit(&mut project)));
}

/// D1: a scene captures live values, whatever their range, and keeps
/// its own; a client brings no other value outside its range.
#[test]
fn pattern_d1_a_scene_takes_live_and_stored_values() {
    let mut project = Project::factory();
    Command::SetParam {
        block: Slot::DRUMS,
        id: "kick_tune".to_owned(),
        value: Some(500.0),
    }
    .apply(&mut project)
    .unwrap();
    let scene = |v: f64| {
        let mut scene = Scene::default();
        let params = BTreeMap::from([("kick_tune".to_owned(), v)]);
        scene.params.insert(Slot::DRUMS, params);
        Command::SetScene {
            index: 0,
            scene: Box::new(scene),
        }
    };
    scene(500.0).admit(&mut project).unwrap();
    scene(60.0).admit(&mut project).unwrap();
    assert!(refused(scene(400.0).admit(&mut project)));
    scene(400.0).apply(&mut project).unwrap();
    scene(400.0).admit(&mut project).unwrap();
}

/// D1: an edit is checked against the registry, so a client cannot
/// replace the project, and a batch with one bad value changes nothing.
#[test]
fn pattern_d1_a_client_edit_meets_the_registry() {
    let mut project = Project::factory();
    let before = project.clone();
    let restore = Command::RestoreProject(Box::new(Project::factory()));
    assert!(matches!(
        restore.admit(&mut project),
        Err(ProjectError::Schema { message, .. }) if message == "unknown command type"
    ));
    let batch = Command::Batch(vec![
        Command::SetTempo {
            song: S0,
            tempo: 100.0,
        },
        Command::SetTrackName {
            track: project.tracks[0].seq,
            name: "Nine char".to_owned(),
        },
    ]);
    assert!(matches!(
        batch.admit(&mut project),
        Err(ProjectError::Schema { .. })
    ));
    assert_eq!(project, before);
}

/// B4: where a send leaves is part of the song: kept in the file, copied
/// with its channel, and gone with its return, so a new one starts after
/// the fader; undo brings it back.
#[test]
fn mixer_pre_fader_sends_are_saved_and_go_with_their_return() {
    let mut project = Project::factory();
    let mixer = project.topology().mixer;
    let send = project.topology().returns[0].send;
    let letter = confu_modules::mixer::SEND_LETTERS[send];
    let id = format!("ch3_send_{letter}_pre");
    let point = |p: &Project| p.params().get(&mixer).and_then(|m| m.get(&id)).copied();
    Command::SetParam {
        block: mixer,
        id: id.clone(),
        value: Some(1.0),
    }
    .apply(&mut project)
    .unwrap();
    assert_eq!(point(&project), Some(1.0));
    let read = Project::from_json(&project.to_json()).unwrap();
    assert_eq!(read, project);
    let undo = Command::Topology(TopologyEdit::RemoveReturn(send))
        .apply(&mut project)
        .unwrap();
    assert_eq!(point(&project), None);
    undo.apply(&mut project).unwrap();
    assert_eq!(project, read);
}
