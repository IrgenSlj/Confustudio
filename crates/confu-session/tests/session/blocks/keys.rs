//! A pedal's key: what it may follow, what becomes of it in an edit and a
//! save, and that the duck lands on the kick whatever the paths' latency.

use confu_song::KeySource::{self, Notes, Return, Sound};

use super::*;

const RATE: f32 = 48_000.0;
/// The keyed pedal, the late ones before it and in the kick's chain.
const KEYED: BlockId = 9_100;
const LATE: BlockId = 9_200;
/// The pedal on the return, for its sound as a key.
const ECHO: BlockId = Slot::DELAY;

fn target(project: &Project, name: &str) -> BlockId {
    let track = project.tracks().iter().find(|t| t.name == name);
    track.expect("a factory track").target
}

fn seq(project: &Project, name: &str) -> BlockId {
    let track = project.tracks().iter().find(|t| t.name == name);
    track.expect("a factory track").seq
}

fn insert(project: &mut Project, chain: Chain, index: usize, id: BlockId, module: &'static str) {
    let block = effect(id, module);
    edit(
        project,
        TopologyEdit::InsertBlock {
            chain,
            index,
            block,
        },
    );
}

fn set_key(project: &mut Project, block: BlockId, key: Option<KeySource>) -> Result<(), String> {
    let set = Command::Topology(TopologyEdit::SetKey { block, key });
    set.apply(project).map(drop).map_err(|e| e.to_string())
}

fn key_of(project: &Project, block: BlockId) -> Option<KeySource> {
    let topology = project.topology();
    let voices = topology.voices.iter().flat_map(|v| &v.effects);
    let mut inserts = voices.chain(&topology.master);
    inserts.find(|b| b.id == block).expect("the insert").key
}

fn set(project: &mut Project, block: BlockId, params: &[(&str, f64)]) {
    for &(id, value) in params {
        let (id, value) = (id.into(), Some(value));
        (Command::SetParam { block, id, value })
            .apply(project)
            .unwrap();
    }
}

#[test]
fn a_key_is_a_tracks_sound_or_a_returns_and_never_the_pedals_own() {
    let mut project = Project::factory();
    let (kick, bass, lead) = (
        seq(&project, "Kick"),
        seq(&project, "Bass"),
        seq(&project, "Lead"),
    );
    let voice = |project: &Project, name| Chain::Voice(target(project, name));
    let (on_bass, on_lead) = (voice(&project, "Bass"), voice(&project, "Lead"));
    insert(&mut project, on_bass, 0, 9_100, "confu.ducker");
    insert(&mut project, on_lead, 0, 9_101, "confu.compressor");
    insert(&mut project, Chain::Master, 0, 9_102, "confu.compressor");
    insert(&mut project, Chain::Master, 0, 9_103, "confu.overdrive");

    // A sound arrives on both key inputs, after the voice's own pedals.
    set_key(&mut project, 9_101, Some(Sound(bass))).unwrap();
    let patch = compile(&project);
    let (duck, squeeze) = (patch.slots[&9_100], patch.slots[&9_101]);
    for port in ["l", "r"] {
        let to = if port == "l" { "key_l" } else { "key_r" };
        assert!(patch.cables.contains(&((duck, port), (squeeze, to))));
    }
    // It can't come back round, nor may a track follow its own sound.
    let undone = project.clone();
    for (block, key) in [(9_100, Sound(lead)), (9_100, Sound(bass))] {
        let said = set_key(&mut project, block, Some(key)).unwrap_err();
        assert!(said.contains("follow itself"), "{said}");
    }
    // Its own notes, it may.
    set_key(&mut project, 9_100, Some(Notes(bass))).unwrap();

    // A return keys the master's pedals, and no track's.
    set_key(&mut project, 9_102, Some(Return(0))).unwrap();
    let patch = compile(&project);
    let (echo, squeeze) = (patch.slots[&ECHO], patch.slots[&9_102]);
    assert!(patch.cables.contains(&((echo, "l"), (squeeze, "key_l"))));
    let said = set_key(&mut project, 9_100, Some(Return(0))).unwrap_err();
    assert!(said.contains("only the master's"), "{said}");
    // Neither a return that isn't there, nor a pedal that takes no key.
    assert!(set_key(&mut project, 9_102, Some(Return(7))).is_err());
    let said = set_key(&mut project, 9_103, Some(Sound(kick))).unwrap_err();
    assert!(said.contains("takes no key"), "{said}");

    // A refused edit leaves the song alone, and a save keeps every kind.
    set_key(&mut project, 9_100, None).unwrap();
    set_key(&mut project, 9_102, None).unwrap();
    assert_eq!(project, undone);
    for key in [Notes(kick), Sound(kick), Return(1)] {
        set_key(&mut project, 9_102, Some(key)).unwrap();
        assert_eq!(Project::from_json(&project.to_json()).unwrap(), project);
    }
}

#[test]
fn an_edit_elsewhere_drops_the_keys_it_breaks_and_undo_brings_them_back() {
    let mut project = Project::factory();
    let on = |project: &Project, name| Chain::Voice(target(project, name));
    let (on_bass, on_lead) = (on(&project, "Bass"), on(&project, "Lead"));
    let (bass, lead) = (seq(&project, "Bass"), seq(&project, "Lead"));
    insert(&mut project, Chain::Master, 0, 9_100, "confu.ducker");
    insert(&mut project, on_lead, 0, 9_101, "confu.ducker");
    set_key(&mut project, 9_100, Some(Return(0))).unwrap();
    set_key(&mut project, 9_101, Some(Sound(bass))).unwrap();
    let keyed = project.clone();
    let moved = |block, chain| TopologyEdit::MoveBlock {
        block,
        chain,
        index: 0,
    };
    for (broken, stays, change) in [
        (9_100, 9_101, TopologyEdit::RemoveReturn(0)),
        (9_100, 9_101, moved(9_100, on_lead)),
        (9_101, 9_100, moved(9_101, on_bass)),
        (9_101, 9_100, TopologyEdit::RemoveTrack(bass)),
    ] {
        let words = format!("{change:?}");
        let undo = edit(&mut project, change);
        assert_eq!(key_of(&project, broken), None, "{words}");
        assert!(key_of(&project, stays).is_some(), "{words}");
        undo.apply(&mut project).unwrap();
        assert_eq!(project, keyed, "{words}");
    }
    // A move that closes a circle drops one key of it, not both.
    insert(&mut project, Chain::Master, 0, 9_102, "confu.ducker");
    set_key(&mut project, 9_102, Some(Sound(lead))).unwrap();
    edit(&mut project, moved(9_102, on_bass));
    let left = [9_101, 9_102].map(|id| key_of(&project, id).is_some());
    assert_eq!(left.iter().filter(|&&kept| kept).count(), 1, "{left:?}");
}

/// Only a save with a key asks for a reader that knows its kinds.
#[test]
fn a_key_names_the_reader_it_needs() {
    let mut project = Project::factory();
    assert!(project.to_json().contains(r#""minReader":19,"#));
    let kick = seq(&project, "Kick");
    insert(&mut project, Chain::Master, 0, 9_100, "confu.compressor");
    assert!(project.to_json().contains(r#""minReader":19,"#));
    set_key(&mut project, 9_100, Some(Sound(kick))).unwrap();
    assert!(project.to_json().contains(r#""minReader":20,"#));
}

/// A compressor keyed to a return that is off hears silence, not its input.
#[test]
fn a_compressor_keyed_to_a_silent_return_stays_open() {
    let mut project = Project::factory();
    insert(&mut project, Chain::Master, 0, 9_100, "confu.compressor");
    let told = |project: &Project| {
        let patch = compile(project);
        let slot = patch.slots[&9_100];
        let module = patch.modules.iter().find(|m| m.slot == slot).unwrap();
        module.data.clone()
    };
    assert_eq!(told(&project), [(0, vec![0.0])]);
    let snare = seq(&project, "Snare");
    let at = project.tracks().iter().position(|t| t.seq == snare);
    set_key(&mut project, 9_100, Some(Notes(snare))).unwrap();
    assert_eq!(told(&project), [(0, vec![(at.unwrap() + 1) as f64])]);
    set_key(&mut project, 9_100, Some(Return(1))).unwrap();
    assert_eq!(told(&project), [(0, vec![0.0])]);
    let (block, bypass) = (Slot::REVERB, true);
    edit(
        &mut project,
        TopologyEdit::SetTrails {
            block,
            trails: false,
        },
    );
    edit(&mut project, TopologyEdit::SetBypass { block, bypass });
    assert_eq!(told(&project), [(0, vec![-1.0])]);
}

/// A held bass and one kick, on step 5; `late` switched-off drives, which
/// pass the sound untouched but late, in the bass's chain and the kick's.
fn kick_and_bass(late: [usize; 2]) -> Project {
    let mut project = Project::factory();
    let tracks: Vec<_> = project.tracks().iter().map(|t| t.seq).collect();
    for track in tracks {
        Command::SetSteps {
            track,
            pattern: PatternId(0),
            steps: Steps::default(),
        }
        .apply(&mut project)
        .unwrap();
    }
    edit(&mut project, TopologyEdit::RemoveBlock(Slot::PUNCH));
    let mut id = LATE;
    for (name, count) in ["Bass", "Kick"].into_iter().zip(late) {
        let chain = Chain::Voice(target(&project, name));
        for _ in 0..count {
            insert(&mut project, chain, 0, id, "confu.overdrive");
            edit(
                &mut project,
                TopologyEdit::SetBypass {
                    block: id,
                    bypass: true,
                },
            );
            id += 1;
        }
    }
    let length = Some(8.0);
    let held = Step {
        length,
        ..Step::new(1.0)
    };
    step(&mut project, "Bass", 0, Some(held));
    kick(&mut project, true);
    project
}

fn kick(project: &mut Project, on: bool) {
    step(project, "Kick", 4, on.then(|| Step::new(1.0)));
}

fn step(project: &mut Project, name: &str, step: usize, value: Option<Step>) {
    Command::SetStep {
        track: seq(project, name),
        pattern: PatternId(0),
        step,
        value,
    }
    .apply(project)
    .unwrap();
}

/// The first second.
fn render(project: &Project) -> Vec<f32> {
    let patch = Patch::from_json(&compile(project).to_json(), &confu_modules::MODULES).unwrap();
    let mut engine = Engine::with_patch(&confu_modules::MODULES, RATE, 128, &patch);
    engine.play();
    let (mut left, mut right) = (vec![0.0; 48_000], vec![0.0; 48_000]);
    engine.process(&mut left, &mut right);
    left
}

/// The first frame where two renders differ enough to hear.
fn parts(a: &[f32], b: &[f32]) -> usize {
    let apart = a.iter().zip(b).position(|(a, b)| (a - b).abs() > 1.0e-5);
    apart.expect("the renders differ")
}

/// Where the keyed pedal starts to turn the bass down: `still` makes the
/// pedal do nothing, in the same graph.
fn turns_down(project: &Project, still: (&str, f64)) -> usize {
    let mut other = project.clone();
    set(&mut other, KEYED, &[still]);
    parts(&render(project), &render(&other))
}

/// Where the kick starts in the mix, for a song whose keyed pedal is still.
fn kick_lands(project: &Project) -> usize {
    let mut without = project.clone();
    kick(&mut without, false);
    parts(&render(project), &render(&without))
}

#[test]
fn a_duck_lands_on_the_kick_whatever_the_paths_latency() {
    let duck: &[(&str, f64)] = &[("source", 1.0), ("key_level", -60.0), ("attack", 0.0)];
    let filtered: &[(&str, f64)] = &[
        ("source", 1.0),
        ("key_level", -60.0),
        ("attack", 0.0),
        ("key_hpf", 300.0),
    ];
    let squeeze: &[(&str, f64)] = &[("suppress", 1.0), ("sc_hpf", 100.0)];
    let kick = seq(&Project::factory(), "Kick");
    for (module, key, params, still) in [
        ("confu.ducker", Notes(kick), duck, ("depth", 0.0)),
        ("confu.ducker", Sound(kick), duck, ("depth", 0.0)),
        ("confu.ducker", Sound(kick), filtered, ("depth", 0.0)),
        ("confu.compressor", Notes(kick), squeeze, ("mix", 0.0)),
        ("confu.compressor", Sound(kick), squeeze, ("mix", 0.0)),
    ] {
        let mut lags = Vec::new();
        for late in [[0, 0], [2, 0], [0, 2], [1, 3]] {
            let mut project = kick_and_bass(late);
            let chain = Chain::Voice(target(&project, "Bass"));
            insert(&mut project, chain, late[0], KEYED, module);
            set(&mut project, KEYED, params);
            set_key(&mut project, KEYED, Some(key)).unwrap();
            // The pedal does nothing while the kick is measured: without the
            // kick there is no duck either.
            let mut open = project.clone();
            set(&mut open, KEYED, &[still]);
            let (kick, down) = (kick_lands(&open), turns_down(&project, still));
            lags.push(down as i64 - kick as i64);
        }
        println!("{module} {key:?}: {lags:?}");
        assert!(
            lags.iter().all(|&lag| lag == lags[0]),
            "{module} {key:?}: {lags:?}"
        );
        assert!(lags[0].abs() < 48, "{module} {key:?}: {lags:?}");
    }
}

/// On the master, keyed by the echo's return: the duck lands on the echo,
/// not on the kick that fed it.
#[test]
fn a_duck_keyed_by_a_return_lands_on_the_returns_sound() {
    for module in ["confu.ducker", "confu.compressor"] {
        let mut lags = Vec::new();
        for late in [[0, 0], [2, 0], [0, 2], [1, 3]] {
            let mut project = kick_and_bass(late);
            let mixer = project.topology().mixer;
            let channel = |name| {
                let id = target(&project, name);
                let voices = &project.topology().voices;
                let voice = voices.iter().find(|v| v.instrument.id == id);
                voice.expect("its voice").channel + 1
            };
            let sends = [channel("Kick"), channel("Bass")].map(|c| format!("ch{c}_send_a"));
            insert(&mut project, Chain::Master, 0, KEYED, module);
            let (params, still): (&[(&str, f64)], _) = if module == "confu.ducker" {
                let params = &[("source", 1.0), ("key_level", -60.0), ("attack", 0.0)];
                (params, ("depth", 0.0))
            } else {
                (&[("suppress", 1.0)], ("mix", 0.0))
            };
            set(&mut project, KEYED, params);
            set(&mut project, mixer, &[(&sends[0], 1.0), (&sends[1], 0.0)]);
            set_key(&mut project, KEYED, Some(Return(0))).unwrap();
            // The echo alone is what the kick's send adds; the pedal passes
            // everything while it is measured.
            let mut open = project.clone();
            set(&mut open, KEYED, &[still]);
            let mut dry = open.clone();
            set(&mut dry, mixer, &[(&sends[0], 0.0)]);
            let echo = parts(&render(&open), &render(&dry));
            let kick = kick_lands(&open);
            assert!(
                echo > kick + 1_000,
                "the echo at {echo}, the kick at {kick}"
            );
            lags.push(turns_down(&project, still) as i64 - echo as i64);
        }
        println!("{module}: {lags:?}");
        assert!(lags.iter().all(|&lag| lag == lags[0]), "{module}: {lags:?}");
        assert!(lags[0].abs() < 48, "{module}: {lags:?}");
    }
}
