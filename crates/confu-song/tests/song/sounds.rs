//! A song's recordings, the bank of sounds cut from them, and the samplers
//! that play it.

use confu_song::{
    BlockId, Command, Cue, PADS, PatternId, Project, ProjectError, Region, SOUNDS, SampleRef,
    Sound, Step, TopologyEdit, TrackKind, compile,
};

fn recording(digit: &str, frames: usize) -> SampleRef {
    SampleRef {
        hash: digit.repeat(64),
        name: format!("take {digit}"),
        bytes: 16 + 4 * frames,
    }
}

fn keep(recording: u32, value: Option<SampleRef>) -> Command {
    Command::SetRecording { recording, value }
}

fn bank(sound: u32, value: Option<Sound>) -> Command {
    Command::SetSound { sound, value }
}

fn play(block: BlockId, sound: Option<u32>) -> Command {
    Command::PlaySound { block, sound }
}

fn piece(pad: u32, start: u32, end: u32) -> Region {
    Region {
        start,
        end: Some(end),
        ..Region::whole(Some(pad), 4)
    }
}

/// A loop in two pieces, with a second recording over the keys.
fn broken() -> Sound {
    Sound {
        name: "Break".into(),
        regions: vec![
            Region {
                tune: -5.0,
                gain: 0.5,
                ..Region::whole(None, 1)
            },
            piece(0, 0, 70_000),
            piece(7, 70_000, 90_000),
        ],
    }
}

/// The factory song whose last track is a sampler that plays [`broken`],
/// and that sampler.
fn song() -> (Project, BlockId) {
    let mut project = Project::factory();
    let block = project.tracks().last().unwrap().target;
    for command in [
        Command::Topology(TopologyEdit::ReplaceInstrument {
            block,
            module: "confu.sampler",
        }),
        keep(1, Some(recording("a", 1000))),
        keep(4, Some(recording("b", 90_000))),
        bank(9, Some(broken())),
        play(block, Some(9)),
    ] {
        command.apply(&mut project).unwrap();
    }
    (project, block)
}

/// What the song says of its sounds is saved, and nothing when it has none.
#[test]
fn pattern_e2_the_bank_is_saved_with_the_song() {
    let (project, block) = song();
    let text = project.to_json();
    assert_eq!(Project::from_json(&text).as_ref(), Ok(&project));
    assert!(text.contains(r#""minReader":26"#), "older builds refuse it");
    assert!(text.contains(&format!(r#""samplers":[{{"block":{block},"sound":9}}]"#)));
    assert!(text.contains(r#"{"pad":7,"recording":4,"start":70000,"end":90000}"#));
    let plain = Project::factory().to_json();
    for name in ["recordings", "sounds", "samplers"] {
        assert!(!plain.contains(name), "{name}");
    }
}

/// Every edit undoes exactly, and what is in use stays.
#[test]
fn pattern_e2_the_bank_keeps_what_is_used() {
    let (project, block) = song();
    let refused = |command: Command| {
        let mut next = project.clone();
        let why = command.clone().apply(&mut next).unwrap_err();
        assert!(
            matches!(why, ProjectError::Invalid(_)),
            "{command:?}: {why:?}"
        );
        assert_eq!(next, project, "{command:?} left a mark");
    };
    refused(keep(4, None));
    refused(keep(4, Some(recording("b", 80_000))));
    refused(bank(9, None));
    refused(play(block, Some(3)));
    refused(play(project.tracks()[0].target, Some(9)));
    refused(bank(SOUNDS as u32, Some(broken())));
    let cut = |change: fn(&mut Sound)| {
        let mut sound = broken();
        change(&mut sound);
        bank(9, Some(sound))
    };
    refused(cut(|s| s.regions[1].pad = Some(7)));
    refused(cut(|s| s.regions[2].pad = Some(PADS as u32)));
    refused(cut(|s| s.regions[2].start = 90_000));
    refused(cut(|s| s.regions[2].end = Some(90_001)));
    refused(cut(|s| s.regions[2].recording = 3));
    refused(cut(|s| s.regions[0].tune = 49.0));
    refused(cut(|s| s.name = String::new()));

    for command in [
        play(block, None),
        cut(|s| s.regions.truncate(2)),
        keep(4, Some(recording("c", 90_000))),
        Command::Batch(vec![play(block, None), bank(9, None), keep(1, None)]),
    ] {
        let mut next = project.clone();
        let undo = command.clone().apply(&mut next).unwrap();
        assert_ne!(next, project, "{command:?}");
        assert_eq!(Project::from_json(&next.to_json()).as_ref(), Ok(&next));
        undo.apply(&mut next).unwrap();
        assert_eq!(next, project, "{command:?}");
    }
}

/// The engine hears each piece, and only the recordings a sampler plays.
#[test]
fn pattern_e2_a_sampler_gets_its_pieces() {
    let (mut project, block) = song();
    keep(0, Some(recording("d", 10)))
        .apply(&mut project)
        .unwrap();
    let patch = compile(&project, Cue::first(&project));
    let sizes: Vec<_> = patch.assets.values().copied().collect();
    assert_eq!(sizes, [4016, 360_016], "the third recording is not played");
    let slot = patch.slots[&block];
    let sampler = patch.modules.iter().find(|m| m.slot == slot).unwrap();
    let pieces: Vec<_> = sampler.data.iter().map(|(at, d)| (*at, &d[16..])).collect();
    assert_eq!(
        pieces,
        [
            (0, &[-1.0, 0.0, 0.0, 0.0, 0.0, -5.0, 0.5][..]),
            (1, &[0.0, 0.0, 0.0, 4464.0, 1.0, 0.0, 1.0][..]),
            (2, &[7.0, 4464.0, 1.0, 24_464.0, 1.0, 0.0, 1.0][..]),
        ]
    );
    // Another instrument in its place forgets the sound; the bank keeps it.
    let swap = TopologyEdit::ReplaceInstrument {
        block,
        module: "confu.synth",
    };
    Command::Topology(swap).apply(&mut project).unwrap();
    assert_eq!(project.sound_of(block), None);
    assert!(project.sounds().contains_key(&9));
    assert!(compile(&project, Cue::first(&project)).assets.is_empty());
}

/// A file loaded on a sampler plays over the keys, in one undo. What only
/// that sampler played makes way, with its recordings; what others play
/// stays, and a recording the song has is not kept twice.
#[test]
fn pattern_e2_a_loaded_recording_takes_the_place_of_the_last() {
    let (mut project, block) = song();
    let before = project.clone();
    let load = |project: &Project, r| project.load(block, r).unwrap();
    let undo = load(&project, recording("c", 500))
        .apply(&mut project)
        .unwrap();
    let sound = &project.sounds()[&project.sound_of(block).unwrap()];
    assert_eq!((project.sounds().len(), project.recordings().len()), (1, 1));
    assert_eq!((&*sound.name, sound.regions.len()), ("take c", 1));
    let kept = &project.recordings()[&sound.regions[0].recording];
    assert_eq!(kept, &recording("c", 500));
    undo.apply(&mut project).unwrap();
    assert!(project == before);

    // Another sound is cut from "a": it stays.
    let mut other = broken();
    other.regions.truncate(1);
    bank(3, Some(other)).apply(&mut project).unwrap();
    load(&project, recording("b", 90_000))
        .apply(&mut project)
        .unwrap();
    let hashes: Vec<_> = project
        .recordings()
        .values()
        .map(|r| &r.hash[..1])
        .collect();
    assert_eq!((project.sounds().len(), &hashes[..]), (2, &["a", "b"][..]));

    let drums = project.tracks()[0].target;
    assert!(project.load(drums, recording("c", 500)).is_err());
    let huge = recording("d", 1 << 30);
    assert!(project.load(block, huge).is_err());
}

/// seq.kit-on-one-track: a pad goes on a kit's step and comes off again,
/// and the others stay, however many and far apart they are.
#[test]
fn seq_kit_on_one_track_a_pad_joins_and_leaves_a_step() {
    let mut project = Project::factory();
    let seq = project.tracks().last().unwrap().seq;
    let kit = TopologyEdit::ReplaceTrackMachine {
        track: seq,
        kind: TrackKind::Kit,
    };
    Command::Topology(kit).apply(&mut project).unwrap();
    let mut valid = |step: &Step| {
        let set = Command::SetStep {
            track: seq,
            pattern: PatternId(0),
            step: 0,
            value: Some(step.clone()),
        };
        set.apply(&mut project).map(|_| ()).unwrap();
    };
    let orders: [&[i32]; 4] = [
        &[0, 63, 31, 30, 1, 2, 3, 4, 62],
        &[24, 0, 48, 24],
        &[5, 4, 6, 3, 7, 2, 8, 1],
        &[63, 0],
    ];
    for order in orders {
        let mut step = Step::on_note(0.8, order[0]);
        for (n, &pad) in order.iter().enumerate() {
            step = step.with_pad(pad).unwrap();
            let mut pads = order[..=n].to_vec();
            pads.sort_unstable();
            pads.dedup();
            assert_eq!(step.pads(), pads);
            valid(&step);
        }
        let mut left = step.pads();
        while left.len() > 1 {
            // The middle one, the first and the last in turn.
            let pad = left.remove([left.len() / 2, 0, left.len() - 1][left.len() % 3]);
            step = step.without_pad(pad).unwrap();
            assert_eq!((step.pads(), step.velocity), (left.clone(), 0.8));
            valid(&step);
        }
        assert_eq!(step.without_pad(left[0]), None);
    }
}
