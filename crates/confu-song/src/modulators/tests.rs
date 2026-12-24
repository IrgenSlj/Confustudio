use super::*;
use crate::{Command, Cue, Project, Slot, TopologyEdit, compile};

const WAVE: BlockId = 900;
const OTHER: BlockId = 901;

fn wave(id: BlockId, track: BlockId) -> Command {
    let point = |at, value| Breakpoint {
        at,
        value,
        tension: 0.0,
    };
    Command::Topology(TopologyEdit::AddModulator(Modulator {
        block: Block::new(id, "confu.lfo"),
        track,
        shape: vec![point(0.0, -1.0), point(0.5, 1.0)],
    }))
}

fn route(from: BlockId, to: BlockId, param: &str, amount: impl Into<Option<f64>>) -> Command {
    Command::SetRoute {
        from,
        output: "out",
        to,
        param: param.into(),
        amount: amount.into(),
    }
}

fn track(project: &Project, name: &str) -> BlockId {
    let mut tracks = project.tracks().iter();
    tracks.find(|t| t.name == name).unwrap().seq
}

/// The factory song with two waves on the bass track, one moving the other.
fn waves() -> Project {
    let mut project = Project::factory();
    let bass = track(&project, "Bass");
    for command in [
        wave(WAVE, bass),
        wave(OTHER, bass),
        route(WAVE, Slot::BASS, "cutoff", 0.5),
        route(OTHER, WAVE, "hz", 1.0),
    ] {
        command.apply(&mut project).unwrap();
        project.validate().unwrap();
    }
    project
}

fn routes(project: &Project) -> Vec<(BlockId, BlockId, &str, f64)> {
    let routes = project.topology().routes.iter();
    routes
        .map(|r| (r.from, r.to, &r.param[..], r.amount))
        .collect()
}

#[test]
fn pattern_a5_a_route_is_set_changed_removed_and_undone_exactly() {
    let mut project = waves();
    let before = project.clone();
    let mut undo = Vec::new();
    for amount in [Some(-1.0), None, None, Some(0.25)] {
        let command = route(WAVE, Slot::BASS, "cutoff", amount);
        undo.push(command.apply(&mut project).unwrap());
        let now = routes(&project).iter().find(|r| r.0 == WAVE).map(|r| r.3);
        assert_eq!(now, amount);
        project.validate().unwrap();
    }
    for inverse in undo.into_iter().rev() {
        inverse.apply(&mut project).unwrap();
    }
    assert_eq!(project, before);
}

#[test]
fn pattern_a5_a_route_that_cannot_be_leaves_the_song_as_it_was() {
    let mut project = waves();
    let before = project.clone();
    let refused = [
        ("a loop", route(WAVE, OTHER, "hz", 0.5)),
        ("itself", route(WAVE, WAVE, "hz", 0.5)),
        ("no such param", route(WAVE, Slot::BASS, "kick_tune", 0.5)),
        ("no such block", route(WAVE, 7_000, "cutoff", 0.5)),
        ("not a modulator", route(Slot::BASS, WAVE, "hz", 0.5)),
        (
            "past a full output",
            route(WAVE, Slot::BASS, "cutoff", 1.01),
        ),
        ("not a number", route(WAVE, Slot::BASS, "cutoff", f64::NAN)),
        ("no such track", wave(902, 7_000)),
        ("an ID in use", wave(WAVE, track(&before, "Bass"))),
    ];
    for (why, command) in refused {
        assert!(command.apply(&mut project).is_err(), "{why}");
        assert_eq!(project, before, "{why}");
    }
}

#[test]
fn a_param_takes_eight_routes() {
    let mut project = waves();
    let bass = track(&project, "Bass");
    for id in 0..ROUTES as BlockId {
        wave(910 + id, bass).apply(&mut project).unwrap();
        let more = route(910 + id, Slot::BASS, "resonance", 0.1);
        more.apply(&mut project).unwrap();
    }
    let ninth = route(WAVE, Slot::BASS, "resonance", 0.1);
    assert!(ninth.apply(&mut project).is_err());
    project.validate().unwrap();
}

#[test]
fn pattern_a5_what_goes_takes_its_routes_with_it() {
    let edit = |edit: TopologyEdit| {
        let mut project = waves();
        let set = Command::SetParam {
            block: WAVE,
            id: "rate".into(),
            value: Some(3.0),
        };
        set.apply(&mut project).unwrap();
        let before = project.clone();
        let undo = Command::Topology(edit).apply(&mut project).unwrap();
        project.validate().unwrap();
        let mut back = project.clone();
        undo.apply(&mut back).unwrap();
        assert_eq!(back, before);
        project
    };
    let bass = track(&Project::factory(), "Bass");
    // The wave itself: its params too.
    let project = edit(TopologyEdit::RemoveBlock(WAVE));
    assert_eq!(routes(&project), []);
    assert_eq!(project.param(WAVE, "rate"), None);
    // Its track, with every wave that hears it.
    let project = edit(TopologyEdit::RemoveTrack(bass));
    assert!(project.topology().modulators.is_empty());
    assert_eq!(routes(&project), []);
    // The instrument it moved: the waves stay, for the next one.
    let project = edit(TopologyEdit::ReplaceInstrument {
        block: Slot::BASS,
        module: "confu.sampler",
    });
    assert_eq!(routes(&project), [(OTHER, WAVE, "hz", 1.0)]);
}

/// What is freed is someone else's next: a wave left on it would move that.
#[test]
fn pattern_a5_a_freed_channel_or_send_takes_its_routes_with_it() {
    let mut project = waves();
    let (mixer, bus) = (project.topology().mixer, project.topology().bus);
    let lead = track(&project, "Lead");
    let voice = (project.tracks().iter().find(|t| t.seq == lead))
        .unwrap()
        .target;
    let own = project.topology().voice(voice).unwrap().channel + 1;
    let send = project.topology().returns[0].send;
    let letter = confu_modules::mixer::SEND_LETTERS[send];
    let gone = [
        (mixer, format!("ch{own}_pan")),
        (mixer, format!("ch1_send_{letter}")),
        (bus, format!("return_{letter}")),
    ];
    let stays = (mixer, "ch1_pan".to_owned());
    let kept = routes(&project).len();
    for (to, param) in gone.iter().chain([&stays]) {
        route(WAVE, *to, param, 0.25).apply(&mut project).unwrap();
    }
    let before = project.clone();
    let edit = Command::Batch(vec![
        Command::Topology(TopologyEdit::RemoveTrack(lead)),
        Command::Topology(TopologyEdit::RemoveVoice(voice)),
        Command::Topology(TopologyEdit::RemoveReturn(send)),
    ]);
    let undo = edit.apply(&mut project).unwrap();
    project.validate().unwrap();
    let left = routes(&project);
    assert_eq!(left.len(), kept + 1, "{left:?}");
    assert!(left.contains(&(WAVE, stays.0, &stays.1, 0.25)));
    undo.apply(&mut project).unwrap();
    assert_eq!(project, before);
}

#[test]
fn pattern_a5_a_split_track_keeps_what_its_waves_move() {
    let mut project = Project::legacy_factory();
    let second = 902;
    let kit = project.tracks()[0].target;
    let (kick, snare) = (project.tracks()[0].seq, project.tracks()[1].seq);
    for command in [
        wave(WAVE, kick),
        wave(OTHER, snare),
        route(WAVE, kit, "level", 0.5),
        route(OTHER, kit, "level", 0.25),
        Command::Topology(TopologyEdit::SplitTrack {
            track: snare,
            instrument: second,
            channel: project.free_channel().unwrap(),
        }),
    ] {
        command.apply(&mut project).unwrap();
    }
    project.validate().unwrap();
    let split = [(WAVE, kit, "level", 0.5), (OTHER, second, "level", 0.25)];
    assert_eq!(routes(&project), split);
}

/// A wave hears its track, and the pads only when the instrument is the
/// track's alone.
#[test]
fn pattern_a5_a_wave_hears_its_own_track() {
    let heard = |mut project: Project, track: BlockId| {
        wave(WAVE, track).apply(&mut project).unwrap();
        let patch = compile(&project, Cue::first(&project));
        let to = patch.slots[&WAVE];
        let into = patch.cables.iter().filter(|c| c.1.0 == to);
        into.map(|c| (c.0.0 == patch.slots[&track], c.1.1))
            .collect::<Vec<_>>()
    };
    let project = Project::factory();
    let bass = track(&project, "Bass");
    assert_eq!(heard(project, bass), [(true, "events"), (false, "notes")]);
    let kit = Project::legacy_factory();
    let kick = kit.tracks()[0].seq;
    assert_eq!(heard(kit, kick), [(true, "events")]);
}
