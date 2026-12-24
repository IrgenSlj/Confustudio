//! What a pattern automates on the mixes (A5): curves on a mix's Punch FX,
//! and FILL for every track, over the loop of the pattern's longest track.

use confu_engine::{Engine, Patch};
use confu_modules::{MODULES, seq};
use confu_song::automation::{Knot, Then};
use confu_song::{
    BlockId, Chain, Command, Cue, EngineOp, FILL, PatternId, Project, TopologyEdit, changes,
    compile, slot_of,
};

const P1: PatternId = PatternId(0);

/// A control and its curve.
type Drawn = (&'static str, Vec<Knot>);

fn line(param: &'static str, points: &[(f64, f64)]) -> Drawn {
    let knot = |&(at, value)| Knot {
        at,
        then: Then::Line { value, bend: 0.0 },
    };
    (param, points.iter().map(knot).collect())
}

fn held(points: &[(f64, f64)]) -> Vec<Knot> {
    let knot = |&(at, value)| Knot {
        at,
        then: Then::Hold(value),
    };
    points.iter().map(knot).collect()
}

/// The Punch FX on the master.
fn punch(project: &Project) -> BlockId {
    let chain = project.topology().chain(Chain::Master).unwrap();
    chain.iter().find(|b| b.module == "confu.punch").unwrap().id
}

fn set(block: BlockId, (param, points): Drawn) -> Command {
    Command::SetCurve {
        block,
        param: param.into(),
        pattern: P1,
        points: Some(points),
    }
}

#[test]
fn perform_record_held_effects_a_mix_keeps_its_curves() {
    let mut project = Project::factory();
    let before = project.clone();
    assert!(!before.to_json().contains("curves"), "only when used");
    let (master, mixer) = (punch(&project), project.topology().mixer);
    let drawn = |project: &Project, block, id, pattern| {
        let curve = project.pattern(pattern).unwrap().curve(block, id);
        curve.map(<[Knot]>::to_vec)
    };
    assert_eq!(drawn(&project, master, "repeat", P1), None);

    // A switch holds, however it is drawn.
    let taps = [(0.0, 0.0), (4.0, 1.0), (6.0, 0.0)];
    let undo = set(master, line("repeat", &taps))
        .apply(&mut project)
        .unwrap();
    let fill = set(mixer, line(FILL, &[(3.0, 1.0)]));
    let unfill = fill.apply(&mut project).unwrap();
    let repeat = Some(held(&taps));
    assert_eq!(drawn(&project, master, "repeat", P1), repeat);
    project.validate().unwrap();
    let saved = project.to_json();
    assert!(saved.contains(r#""minReader":24"#), "older ones refuse it");

    // A copy of the pattern plays the same.
    let copy = Command::AddPattern {
        pattern: PatternId(9),
        name: "Copy".into(),
        copy: Some(P1),
        at: 1,
    };
    let gone = copy.apply(&mut project).unwrap();
    assert_eq!(drawn(&project, master, "repeat", PatternId(9)), repeat);
    gone.apply(&mut project).unwrap();
    assert_eq!(project.to_json(), saved);

    // They go with their effect and come back with it.
    let remove = Command::Topology(TopologyEdit::RemoveBlock(master));
    let back = remove.apply(&mut project).unwrap();
    project.validate().unwrap();
    assert_eq!(drawn(&project, master, "repeat", P1), None);
    back.apply(&mut project).unwrap();
    assert_eq!(project.to_json(), saved);

    unfill.apply(&mut project).unwrap();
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
        (master, line("cutoff", &[(0.0, 1.0)])),
        (master, line(FILL, &[(0.0, 1.0)])),
        (master, line("gate", &[(0.0, 1.5)])),
        (master, line("gate", &[])),
        (master, line("gate", &[(1.0, 1.0), (1.0, 0.0)])),
        (master, line("gate", &[(64.0, 1.0)])),
        (mixer, line("ch1_level", &[(0.0, 1.0)])),
        (returned, line("mix", &[(0.0, 1.0)])),
        (u32::MAX, line("gate", &[(0.0, 1.0)])),
    ];
    for (block, curve) in wrong {
        let edit = set(block, curve);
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
fn perform_record_held_effects_a_mix_plays_its_curves() {
    let (mut project, _) = polymetric();
    let master = punch(&project);
    for curve in [
        line("repeat_div", &[(0.0, 0.0), (20.0, 5.0), (24.0, 1.0)]),
        line("echo", &[(0.0, 0.0), (32.0 - 1e-3, 1.0)]),
    ] {
        set(master, curve).apply(&mut project).unwrap();
    }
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
    let held = line(FILL, &[(0.0, 0.0), (13.4, 1.0), (16.0, 0.0), (30.0, 1.0)]);
    set(mixer, held).apply(&mut project).unwrap();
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
