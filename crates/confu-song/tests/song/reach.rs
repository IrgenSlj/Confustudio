//! What a pattern can draw a curve for (A5): any control of any block, over
//! the loop of the track that owns it, and it goes where its control goes.

use confu_engine::{Engine, Patch};
use confu_modules::MODULES;
use confu_sdk::ParamDescriptor;
use confu_song::automation::{Knot, Then};
use confu_song::{
    Block, BlockId, Chain, Command, Cue, PatternId, Project, TopologyEdit, Track, compile, slot_of,
};

const P1: PatternId = PatternId(0);

fn draw(block: BlockId, param: &str, points: &[(f64, f64)]) -> Command {
    let knot = |&(at, value)| Knot {
        at,
        then: Then::Line { value, bend: 0.0 },
    };
    Command::SetCurve {
        block,
        param: param.into(),
        over: P1.into(),
        points: Some(points.iter().map(knot).collect::<Vec<_>>().into()),
    }
}

fn engine(project: &Project) -> Engine {
    let patch = compile(project, Cue::first(project)).to_json();
    let patch = Patch::from_json(&patch, &MODULES).expect("the engine takes it");
    Engine::with_patch(&MODULES, 48_000.0, 32, &patch)
}

/// What each curve on `block` gives now, by param.
fn moved(engine: &Engine, project: &Project, block: BlockId) -> Vec<(&'static str, f32)> {
    let slot = slot_of(project, block).unwrap() as usize;
    let params = engine.descriptor(slot).unwrap().params;
    let mut pairs = vec![[0.0; 2]; params.len()];
    let count = engine.modulated(slot, &mut pairs);
    let named = |[param, value]: &[f32; 2]| (params[*param as usize].id, *value);
    pairs[..count].iter().map(named).collect()
}

fn track<'a>(project: &'a Project, name: &str) -> &'a Track {
    let mut tracks = project.tracks().iter();
    tracks.find(|t| t.name == name).unwrap()
}

/// A pedal, as a chain takes it.
fn pedal(project: &mut Project, chain: Chain, module: &'static str) -> BlockId {
    let id = project.fresh_ids().next().unwrap();
    let insert = Command::Topology(TopologyEdit::InsertBlock {
        chain,
        index: 0,
        block: Block::new(id, module),
    });
    insert.apply(project).unwrap();
    id
}

/// Every control of the demo song's instruments, pedals, LFOs, mixer,
/// groups, returns and master has a curve, all at once; each is saved, and
/// each has its control where it says.
#[test]
fn automation_reaches_every_control_of_every_block() {
    let mut project = Project::trailer();
    // One and a half times round the travel from where it stands.
    let to = |p: &ParamDescriptor, own: f64| {
        let share = f64::from(p.to_normalized(own as f32));
        let share = if share > 0.5 { 0.25 } else { 0.75 };
        f64::from(p.from_normalized(share as f32))
    };
    let mut drawn = Vec::new();
    let blocks: Vec<Block> = project.topology().blocks().collect();
    for block in blocks {
        for p in project.block_descriptor(block.id).unwrap().params {
            let own = project.param(block.id, p.id);
            let value = to(
                p,
                own.unwrap_or_else(|| project.parameter_default(block.id, p)),
            );
            let set = draw(block.id, p.id, &[(0.0, value)]);
            set.apply(&mut project)
                .unwrap_or_else(|e| panic!("{}: {e}", p.id));
            drawn.push((block, p.id, value as f32));
        }
    }
    assert!(drawn.len() > 700, "{}", drawn.len());
    let kinds = |of: &str| drawn.iter().any(|(b, ..)| b.module == of);
    for of in [
        "confu.mixer",
        "confu.group",
        "confu.master",
        "confu.lfo",
        "confu.echo",
    ] {
        assert!(kinds(of), "{of}");
    }
    project.validate().unwrap();
    assert_eq!(Project::from_json(&project.to_json()).unwrap(), project);

    let mut engine = engine(&project);
    let (mut left, mut right) = ([0.0; 32], [0.0; 32]);
    engine.process(&mut left, &mut right);
    for (block, param, value) in drawn {
        let now = moved(&engine, &project, block.id);
        let now = now.iter().find(|(id, _)| *id == param).map(|v| v.1);
        let near = |now: f32| (now - value).abs() <= 1e-3 * value.abs().max(1.0);
        // A route may move it from there.
        let routed =
            (project.topology().routes.iter()).any(|r| r.to == block.id && r.param == param);
        assert!(
            now.is_some_and(|v| routed || near(v)),
            "{param}: {now:?}, not {value}"
        );
    }
}

/// A track's pedals and its channel on the mixer follow the track's own
/// loop, what the tracks share the longest one; Punch FX play over it all
/// wherever they stand.
#[test]
fn automation_reaches_a_control_over_the_loop_of_its_track() {
    let mut project = Project::factory();
    let (kick, bass) = (
        track(&project, "Kick").clone(),
        track(&project, "Bass").clone(),
    );
    for (track, length) in [(kick.seq, 8), (bass.seq, 32)] {
        let pattern = P1;
        let set = Command::SetLength {
            track,
            pattern,
            length,
        };
        set.apply(&mut project).unwrap();
    }
    let drive = pedal(&mut project, Chain::Voice(kick.target), "confu.overdrive");
    let punch = pedal(&mut project, Chain::Voice(kick.target), "confu.punch");
    let shared = pedal(&mut project, Chain::Master, "confu.overdrive");
    let mixer = project.topology().mixer;
    let channel = |t: &Track| project.topology().voice(t.target).unwrap().channel + 1;
    let gains = [&kick, &bass].map(|t| format!("ch{}_gain", channel(t)));
    let clock = |block, param: &str| project.clock(block, param, P1);
    assert_eq!(clock(kick.target, "level"), Some(kick.seq));
    assert_eq!(clock(drive, "drive"), Some(kick.seq));
    assert_eq!(clock(mixer, &gains[0]), Some(kick.seq));
    assert_eq!(clock(mixer, &gains[1]), Some(bass.seq));
    assert_eq!(clock(mixer, confu_song::FILL), Some(bass.seq));
    assert_eq!(clock(punch, "gate"), Some(bass.seq));
    assert_eq!(clock(shared, "drive"), Some(bass.seq));

    // Up over the first eight steps: the kick's starts over, the bass's not.
    let up = [(0.0, -30.0), (8.0, 0.0), (32.0 - 1e-3, 0.0)];
    for gain in &gains {
        draw(mixer, gain, &up).apply(&mut project).unwrap();
    }
    let mut engine = engine(&project);
    engine.play();
    let step = 48_000.0 * 60.0 / project.songs()[0].tempo / 4.0;
    let (mut left, mut right) = ([0.0; 32], [0.0; 32]);
    for _ in 0..(12.0 * step / 32.0) as usize {
        engine.process(&mut left, &mut right);
    }
    let now = moved(&engine, &project, mixer);
    let of = |gain: &String| now.iter().find(|(id, _)| id == gain).unwrap().1;
    assert!(
        of(&gains[0]) < -5.0,
        "the kick's, half way up again: {now:?}"
    );
    assert!(of(&gains[1]) > -0.1, "the bass's, up: {now:?}");
}

/// A track that gets an instrument and a channel of its own sounds as it
/// did: the curves of both come along. A track that goes takes them away,
/// and whoever has its channel next starts clean.
#[test]
fn automation_reaches_along_with_a_track_that_splits_off_or_goes() {
    let mut project = Project::legacy_factory();
    let shared = project.tracks()[1].clone();
    let others = project
        .tracks()
        .iter()
        .filter(|t| t.target == shared.target);
    assert!(others.count() > 1, "a shared kit");
    let mixer = project.topology().mixer;
    let from = project.topology().voice(shared.target).unwrap().channel;
    let gain = format!("ch{}_gain", from + 1);
    let level = project.block_descriptor(shared.target).unwrap().params[0];
    let curve = [(0.0, f64::from(level.min)), (4.0, f64::from(level.max))];
    draw(shared.target, level.id, &curve)
        .apply(&mut project)
        .unwrap();
    draw(mixer, &gain, &[(0.0, -12.0)])
        .apply(&mut project)
        .unwrap();
    let before = project.clone();
    let of = |project: &Project, block, param: &str| {
        let curve = project.pattern(P1).unwrap().curve(block, param);
        curve.map(|drawing| drawing.points.clone())
    };
    let split = Command::Topology(TopologyEdit::SplitTrack {
        track: shared.seq,
        instrument: 100,
        channel: 12,
    });
    let undo = split.apply(&mut project).unwrap();
    project.validate().unwrap();
    assert_eq!(
        of(&project, 100, level.id),
        of(&before, shared.target, level.id)
    );
    assert!(of(&project, 100, level.id).is_some());
    assert_eq!(of(&project, mixer, "ch13_gain"), of(&before, mixer, &gain));

    let gone = Command::Batch(vec![
        Command::Topology(TopologyEdit::RemoveTrack(shared.seq)),
        Command::Topology(TopologyEdit::RemoveVoice(100)),
    ]);
    let back = gone.apply(&mut project).unwrap();
    assert_eq!(of(&project, mixer, "ch13_gain"), None);
    assert_eq!(of(&project, 100, level.id), None);
    assert!(of(&project, mixer, &gain).is_some(), "the kit's own stays");
    back.apply(&mut project).unwrap();
    undo.apply(&mut project).unwrap();
    assert_eq!(project, before);
}

/// A curve on a pedal this build doesn't know is kept as it came, and the
/// rest of the song plays.
#[test]
fn automation_reaches_a_pedal_this_build_does_not_know() {
    let mut project = Project::factory();
    let id = pedal(&mut project, Chain::Master, "confu.overdrive");
    draw(id, "drive", &[(0.0, 0.5), (4.0, 0.25)])
        .apply(&mut project)
        .unwrap();
    let text = project.to_json();
    let later = text
        .replace("confu.overdrive", "confu.later")
        .replace("\"drive\"", "\"glow\"");
    let opened = Project::from_json(&later).unwrap();
    assert!(opened.pattern(P1).unwrap().curve(id, "glow").is_some());
    assert_eq!(opened.to_json(), later, "saved as it came");
    engine(&opened);
}
