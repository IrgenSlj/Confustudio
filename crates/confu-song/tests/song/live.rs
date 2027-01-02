//! Playing live: the pedals that add latency are held back, and only they.

use confu_engine::{Engine, Patch};
use confu_modules::MODULES;
use confu_sdk::{ModuleFactory, PrepareContext};
use confu_song::{
    Block, BlockId, Chain, Command, Cue, HELD, Project, TopologyEdit, adds_latency, compile,
    compile_live, held_back,
};

const RATE: f32 = 48_000.0;

fn insert(project: &mut Project, chain: Chain, module: &'static str) -> BlockId {
    let id = project.fresh_ids().next().unwrap();
    let edit = TopologyEdit::InsertBlock {
        chain,
        index: 0,
        block: Block::new(id, module),
    };
    Command::Topology(edit).apply(project).unwrap();
    id
}

fn engine(patch: &confu_song::Patch) -> Engine {
    let patch = Patch::from_json(&patch.to_json(), &MODULES).unwrap();
    Engine::with_patch(&MODULES, RATE, 128, &patch)
}

/// The names the compiler holds back are the modules sound passes through
/// that report a latency, at every rate.
#[test]
fn mixer_live_playing_knows_every_effect_that_adds_latency() {
    for d in MODULES.descriptors() {
        for sample_rate in [44_100.0, 48_000.0, 96_000.0] {
            let mut module = MODULES.create(d.id).unwrap();
            module.prepare(&PrepareContext {
                sample_rate,
                max_block: 128,
            });
            let latent = !d.inputs.is_empty() && module.latency_frames() > 0;
            assert_eq!(adds_latency(d.id), latent, "{} at {sample_rate}", d.id);
        }
    }
}

/// A press sounds sooner by exactly the latency held back, sample for
/// sample the same: a pedal switched off no longer delays its dry signal.
#[test]
fn mixer_live_playing_brings_a_press_down_to_its_instrument() {
    let mut project = Project::legacy_factory();
    let cue = Cue::first(&project);
    let bass = project.topology().voices[1].instrument.id;
    let pedal = insert(&mut project, Chain::Voice(bass), "confu.overdrive");
    let off = TopologyEdit::SetBypass {
        block: pedal,
        bypass: true,
    };
    Command::Topology(off).apply(&mut project).unwrap();

    let press = |patch: &confu_song::Patch| {
        let mut engine = engine(patch);
        assert!(engine.note(patch.slots[&bass] as usize, true, 0.0, 0.2));
        let (mut left, mut right) = (vec![0.0; 9_600], vec![0.0; 9_600]);
        for (l, r) in left.chunks_mut(128).zip(right.chunks_mut(128)) {
            engine.process(l, r);
        }
        (left, engine.latency())
    };
    let (whole, aligned) = press(&compile(&project, cue));
    let (live, floor) = press(&compile_live(&project, cue));
    let instruments = project.topology().voices.iter().map(|voice| {
        let mut module = MODULES.create(voice.instrument.module).unwrap();
        module.prepare(&PrepareContext {
            sample_rate: RATE,
            max_block: 128,
        });
        module.latency_frames()
    });
    assert_eq!(Some(floor), instruments.max(), "the instruments' own alone");
    let sooner = aligned - floor;
    assert!(
        sooner > 216,
        "the limiter's look-ahead and the drive's filter"
    );
    assert!(live.iter().any(|x| x.abs() > 0.01), "the note sounds");
    assert_eq!(live[..9_600 - sooner], whole[sooner..]);
}

/// Every latent pedal is held, on any chain; the rest play on. One on a
/// return falls silent, as passing its send through would add it dry.
#[test]
fn mixer_live_playing_holds_back_the_latent_pedals_of_every_chain() {
    let mut project = Project::factory();
    let cue = Cue::first(&project);
    let voice = project.topology().voices[1].instrument.id;
    let latent = [
        insert(&mut project, Chain::Voice(voice), "confu.fuzz"),
        insert(&mut project, Chain::Master, "confu.saturator"),
        project.topology().limiter,
    ];
    let eq = insert(&mut project, Chain::Voice(voice), "confu.eq");
    let send = project.topology().returns[0].send;
    let on_return = project.fresh_ids().next().unwrap();
    for edit in [
        TopologyEdit::RemoveReturn(send),
        TopologyEdit::AddReturn {
            send,
            block: Block::new(on_return, "confu.distortion"),
        },
    ] {
        Command::Topology(edit).apply(&mut project).unwrap();
    }

    let mut held: Vec<BlockId> = held_back(&project).map(|b| b.id).collect();
    held.sort_unstable();
    let mut expected = latent.to_vec();
    expected.push(on_return);
    expected.sort_unstable();
    assert_eq!(held, expected);

    let (whole, live) = (compile(&project, cue), compile_live(&project, cue));
    let bypass = |patch: &confu_song::Patch, id: BlockId| {
        let slot = patch.slots[&id];
        let module = patch.modules.iter().find(|m| m.slot == slot);
        module.unwrap().bypass
    };
    for id in held {
        assert_eq!((bypass(&whole, id), bypass(&live, id)), (0, HELD));
    }
    assert_eq!(bypass(&live, eq), 0);
    let slot = live.slots[&on_return];
    assert!(whole.cables.iter().any(|(from, _)| from.0 == slot));
    assert!(!live.cables.iter().any(|(from, _)| from.0 == slot));

    // The switch is a new graph that keeps every other module running.
    assert!(!whole.same_graph(&live));
    let carried = whole.carry(&live);
    for module in &live.modules {
        let kept = carried.iter().any(|&(_, new)| new == module.slot);
        assert_eq!(kept, module.bypass != HELD, "{}", module.kind);
    }
}

/// The host's input comes in over no cable: a patch that takes it in, or at
/// another place, is another graph all the same.
#[test]
fn a_patch_that_takes_the_input_elsewhere_is_another_graph() {
    let without = compile(&Project::factory(), Cue::default());
    let at = |ports| {
        let mut patch = without.clone();
        patch.input = ports;
        patch
    };
    let (mic, channel) = (at(Some((0, "mic", "mic"))), at(Some((0, "ch1_l", "ch1_r"))));
    assert!(!without.same_graph(&mic) && !mic.same_graph(&channel));
    assert!(mic.same_graph(&mic.clone()));
}
