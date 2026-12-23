//! What a pattern automates on the mixes (A5): lanes on a mix's Punch FX,
//! and FILL for every track, over the loop of the pattern's longest track.

use confu_engine::{Engine, Patch};
use confu_modules::{MODULES, seq};
use confu_song::automation::{Breakpoint, Lane};
use confu_song::{
    BlockId, Chain, Command, Cue, EngineOp, FILL, PatternId, Project, TopologyEdit, changes,
    compile, slot_of,
};

const P1: PatternId = PatternId(0);

fn lane(param: &str, points: &[(f64, f64)]) -> Lane {
    let point = |&(at, value)| Breakpoint {
        at,
        value,
        tension: 0.0,
    };
    Lane {
        param: param.into(),
        points: points.iter().map(point).collect(),
    }
}

/// The Punch FX on the master.
fn punch(project: &Project) -> BlockId {
    let chain = project.topology().chain(Chain::Master).unwrap();
    chain.iter().find(|b| b.module == "confu.punch").unwrap().id
}

fn set(track: BlockId, lanes: Vec<Lane>) -> Command {
    Command::SetLanes {
        track,
        pattern: P1,
        lanes,
    }
}

#[test]
fn perform_record_held_effects_a_mix_keeps_its_lanes() {
    let mut project = Project::factory();
    let before = project.clone();
    assert!(!before.to_json().contains("mixes"), "only when used");
    let (master, mixer) = (punch(&project), project.topology().mixer);
    assert_eq!(project.lanes(master, P1), Some(&[][..]));
    assert_eq!(project.lanes(u32::MAX, P1), None);

    let repeat = lane("repeat", &[(0.0, 0.0), (4.0, 1.0), (6.0, 0.0)]);
    let undo = set(master, vec![repeat.clone()])
        .apply(&mut project)
        .unwrap();
    set(mixer, vec![lane(FILL, &[(3.0, 1.0)])])
        .apply(&mut project)
        .unwrap();
    assert_eq!(project.lanes(master, P1), Some(&[repeat.clone()][..]));
    project.validate().unwrap();
    let saved = project.to_json();
    assert!(saved.contains(r#""minReader":23"#), "older ones refuse it");

    // A copy of the pattern plays the same.
    let copy = Command::AddPattern {
        pattern: PatternId(9),
        name: "Copy".into(),
        copy: Some(P1),
        at: 1,
    };
    let gone = copy.apply(&mut project).unwrap();
    assert_eq!(project.lanes(master, PatternId(9)), Some(&[repeat][..]));
    gone.apply(&mut project).unwrap();
    assert_eq!(project.to_json(), saved);

    // They go with their effect and come back with it.
    let remove = Command::Topology(TopologyEdit::RemoveBlock(master));
    let back = remove.apply(&mut project).unwrap();
    project.validate().unwrap();
    assert_eq!(project.lanes(master, P1), None);
    back.apply(&mut project).unwrap();
    assert_eq!(project.to_json(), saved);

    set(mixer, Vec::new()).apply(&mut project).unwrap();
    undo.apply(&mut project).unwrap();
    assert_eq!(project, before);
}

#[test]
fn perform_record_held_effects_a_mix_refuses_what_it_cannot_play() {
    let mut project = Project::factory();
    let before = project.clone();
    let (master, mixer) = (punch(&project), project.topology().mixer);
    let returned = project.topology().chain(Chain::Return(0)).unwrap()[0].id;
    let wrong = [
        (master, vec![lane("cutoff", &[(0.0, 1.0)])]),
        (master, vec![lane(FILL, &[(0.0, 1.0)])]),
        (master, vec![lane("gate", &[(0.0, 1.5)])]),
        (master, vec![lane("gate", &[])]),
        (master, vec![lane("gate", &[(0.0, 1.0)]); 2]),
        (mixer, vec![lane("ch1_level", &[(0.0, 1.0)])]),
        (returned, vec![lane("mix", &[(0.0, 1.0)])]),
        (u32::MAX, vec![]),
    ];
    for (block, lanes) in wrong {
        let edit = set(block, lanes);
        assert!(edit.clone().apply(&mut project).is_err(), "{edit:?}");
    }
    assert_eq!(project, before);
}

/// The factory's song with a kick of 8 steps and a bass of 32: the bass
/// says where the mixes are.
fn polymetric() -> (Project, BlockId) {
    let mut project = Project::factory();
    let seq = |name: &str| {
        let mut tracks = project.tracks().iter();
        tracks.find(|t| t.name == name).unwrap().seq
    };
    let (kick, bass) = (seq("Kick"), seq("Bass"));
    for (track, length) in [(kick, 8), (bass, 32)] {
        let pattern = P1;
        let longer = Command::SetLength {
            track,
            pattern,
            length,
        };
        longer.apply(&mut project).unwrap();
    }
    assert_eq!(project.pattern(P1).unwrap().clock(), Some(bass));
    (project, kick)
}

/// A choice jumps from value to value and never sounds one between, a
/// share glides, and both run over the longest track's loop.
#[test]
fn perform_record_held_effects_a_mix_plays_its_lanes() {
    let (mut project, _) = polymetric();
    let master = punch(&project);
    let lanes = vec![
        lane("repeat_div", &[(0.0, 0.0), (20.0, 1.0), (24.0, 0.2)]),
        lane("echo", &[(0.0, 0.0), (32.0 - 1e-3, 1.0)]),
    ];
    set(master, lanes).apply(&mut project).unwrap();
    let patch = compile(&project, Cue::first(&project)).to_json();
    let patch = Patch::from_json(&patch, &MODULES).unwrap();
    let mut engine = Engine::with_patch(&MODULES, 48_000.0, 32, &patch);
    engine.play();
    let slot = slot_of(&project, master).unwrap() as usize;
    let descriptor = engine.descriptor(slot).unwrap();
    let index = |id: &str| descriptor.param_index(id).unwrap() as f32;
    let (div, echo) = (index("repeat_div"), index("echo"));
    let tempo = project.songs()[0].tempo;
    let step = 48_000.0 * 60.0 / tempo / 4.0;
    let mut frame = 0;
    let (mut left, mut right) = ([0.0; 32], [0.0; 32]);
    while f64::from(frame) < 40.0 * step {
        engine.process(&mut left, &mut right);
        let at = (f64::from(frame) / step) % 32.0;
        frame += 32;
        let mut pairs = [[0.0; 2]; 4];
        let count = engine.modulated(slot, &mut pairs);
        let value = |param| pairs[..count].iter().find(|p| p[0] == param).unwrap()[1];
        let expected = match at {
            at if at < 20.0 => 0.0,
            at if at < 24.0 => 5.0,
            _ => 1.0,
        };
        assert_eq!(value(div), expected, "at {at}");
        assert!((f64::from(value(echo)) - at / 32.0).abs() < 1e-3, "at {at}");
    }
}

/// Every track is told the whole loop's fills, and told when they go.
#[test]
fn perform_record_held_effects_fill_reaches_every_track() {
    let (mut project, kick) = polymetric();
    let cue = Cue::first(&project);
    let plain = compile(&project, cue);
    let mixer = project.topology().mixer;
    let held = lane(FILL, &[(0.0, 0.0), (13.4, 1.0), (16.0, 0.0), (30.0, 1.0)]);
    set(mixer, vec![held]).apply(&mut project).unwrap();
    let filled = compile(&project, cue);
    assert!(plain.same_graph(&filled), "it needs no new graph");
    let slot = slot_of(&project, kick).unwrap();
    let offset = seq::FILL_BASE as u32;
    let written = |ops: Vec<EngineOp>| {
        assert_eq!(ops.len(), project.tracks().len());
        let of_kick = |op| match op {
            EngineOp::Data {
                slot: at,
                offset: to,
                values,
            } if (at, to) == (slot, offset) => Some(values),
            _ => None,
        };
        ops.into_iter().find_map(of_kick).unwrap()
    };
    assert_eq!(
        written(changes(&plain, &filled)),
        [32.0, 14.0, 15.0, 30.0, 31.0]
    );
    assert_eq!(written(changes(&filled, &plain)), [0.0, 0.0]);
}
