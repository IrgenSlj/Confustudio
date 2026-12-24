//! A recording cut into pads, and one put on a pad: what a sampler is given
//! to play, each in one command.

use std::collections::BTreeMap;

use confu_song::{
    BlockId, Command, PADS, PatternId, Place, Project, Region, SampleRef, SongId, Step,
    TopologyEdit, TrackKind,
};

fn recording(digit: &str, frames: usize) -> SampleRef {
    SampleRef {
        hash: digit.repeat(64),
        name: format!("take {digit}"),
        bytes: 16 + 4 * frames,
    }
}

fn run(project: &mut Project, command: Command) {
    command.apply(project).unwrap();
}

/// The factory song with a sampler kit in place of its lead, no step on it,
/// and recording 1 of a thousand frames; the sampler and its track.
fn song() -> (Project, BlockId, BlockId) {
    let mut project = Project::factory();
    let track = project.tracks().last().unwrap().seq;
    let kind = TrackKind::Kit;
    let machine = TopologyEdit::ReplaceTrackMachine { track, kind };
    run(&mut project, Command::Topology(machine));
    let block = project.tracks().last().unwrap().target;
    let module = "confu.sampler";
    let sampler = TopologyEdit::ReplaceInstrument { block, module };
    run(&mut project, Command::Topology(sampler));
    let value = Some(recording("a", 1000));
    let recording = 1;
    run(&mut project, Command::SetRecording { recording, value });
    let patterns: Vec<_> = project.patterns().iter().map(|p| p.id).collect();
    for pattern in patterns {
        for step in 0..project.pattern(pattern).unwrap().tracks[&track].steps.len() {
            let value = None;
            let clear = Command::SetStep {
                track,
                pattern,
                step,
                value,
            };
            run(&mut project, clear);
        }
    }
    (project, block, track)
}

fn chop(project: &mut Project, block: BlockId, starts: &[u32]) {
    let command = project.chop(block, 1, starts).unwrap();
    run(project, command);
}

fn pieces(project: &Project, block: BlockId) -> &[Region] {
    &project.sounds()[&project.sound_of(block).unwrap()].regions
}

/// The pad of each start.
fn pads(project: &Project, block: BlockId) -> BTreeMap<u32, Option<u32>> {
    let pieces = pieces(project, block).iter();
    pieces.map(|r| (r.start, r.pad)).collect()
}

/// Has a step play `pad`.
fn play(project: &mut Project, track: BlockId, pad: i32) {
    let (pattern, step) = (PatternId(0), 0);
    let value = Some(Step::on_note(0.9, pad));
    run(
        project,
        Command::SetStep {
            track,
            pattern,
            step,
            value,
        },
    );
}

/// The pieces lie on the pads from the first up, in the recording's order,
/// each to where the next starts and the last to the end; one undo.
#[test]
fn a_recording_is_cut_into_pads_in_one_step() {
    let (mut project, block, _) = song();
    let before = project.clone();
    let command = project.chop(block, 1, &[600, 0, 250, 250]).unwrap();
    let undo = command.apply(&mut project).unwrap();
    let cuts: Vec<_> = (pieces(&project, block).iter())
        .map(|r| (r.pad, r.start, r.end))
        .collect();
    let want = [
        (Some(0), 0, Some(250)),
        (Some(1), 250, Some(600)),
        (Some(2), 600, None),
    ];
    assert_eq!(cuts, want);
    let sound = project.sound_of(block).unwrap();
    assert_eq!(project.sounds()[&sound].name, "take a");
    undo.apply(&mut project).unwrap();
    assert!(project == before);
}

/// A piece keeps its tune and gain while its cut moves.
#[test]
fn a_cut_that_moves_keeps_its_piece() {
    let (mut project, block, _) = song();
    chop(&mut project, block, &[0, 250, 600]);
    let sound = project.sound_of(block).unwrap();
    let mut value = project.sounds()[&sound].clone();
    (value.regions[1].tune, value.regions[1].gain) = (-5.0, 0.5);
    let value = Some(value);
    run(&mut project, Command::SetSound { sound, value });
    chop(&mut project, block, &[0, 100, 280, 600]);
    let kept: Vec<_> = (pieces(&project, block).iter())
        .map(|r| (r.start, r.tune, r.gain))
        .collect();
    assert_eq!(
        kept,
        [
            (0, 0.0, 1.0),
            (100, 0.0, 1.0),
            (280, -5.0, 0.5),
            (600, 0.0, 1.0)
        ]
    );
}

/// Once a step plays the sound no piece changes its pad: a new one takes a
/// free pad, and one that goes leaves its pad empty.
#[test]
fn pads_hold_once_a_step_plays_them() {
    let (mut project, block, track) = song();
    chop(&mut project, block, &[0, 250, 600]);
    chop(&mut project, block, &[0, 100, 250, 600]);
    let in_order = [(0, Some(0)), (100, Some(1)), (250, Some(2)), (600, Some(3))];
    assert_eq!(pads(&project, block), BTreeMap::from(in_order));

    play(&mut project, track, 2);
    chop(&mut project, block, &[0, 100, 260, 400, 600]);
    let mut want = BTreeMap::from([(0, Some(0)), (100, Some(1)), (260, Some(2)), (600, Some(3))]);
    want.insert(400, Some(4));
    assert_eq!(pads(&project, block), want);

    chop(&mut project, block, &[0, 260, 600]);
    let want = [(0, Some(0)), (260, Some(2)), (600, Some(3))];
    assert_eq!(pads(&project, block), BTreeMap::from(want));
}

/// Pieces of another recording stay where they are, and a recording loaded
/// over the keys makes way for its own pieces.
#[test]
fn a_cut_leaves_other_recordings_on_their_pads() {
    let (mut project, block, _) = song();
    let load = project.load(block, recording("a", 1000)).unwrap();
    run(&mut project, load);
    assert_eq!(pads(&project, block), BTreeMap::from([(0, None)]));
    let put = project.put_on_pad(block, 1, recording("b", 500)).unwrap();
    run(&mut project, put);
    chop(&mut project, block, &[0, 500]);
    let found: Vec<_> = (pieces(&project, block).iter())
        .map(|r| (r.pad, r.start, &project.recordings()[&r.recording].name[..]))
        .collect();
    let want = [
        (Some(0), 0, "take a"),
        (Some(1), 0, "take b"),
        (Some(2), 500, "take a"),
    ];
    assert_eq!(found, want);
}

/// A recording put on a pad takes the place of what is there, which goes
/// from the song when nothing else is cut from it; the rest stays.
#[test]
fn a_recording_is_put_on_one_pad() {
    let (mut project, block, _) = song();
    for (pad, digit) in [(3, "b"), (0, "c"), (3, "d"), (5, "c")] {
        let put = (project.put_on_pad(block, pad, recording(digit, 500))).unwrap();
        let before = project.clone();
        let undo = put.apply(&mut project).unwrap();
        let after = project.clone();
        let redo = undo.apply(&mut project).unwrap();
        assert!(project == before);
        redo.apply(&mut project).unwrap();
        assert!(project == after);
    }
    let found: Vec<_> = (pieces(&project, block).iter())
        .map(|r| (r.pad, &project.recordings()[&r.recording].name[..]))
        .collect();
    let want = [
        (Some(0), "take c"),
        (Some(3), "take d"),
        (Some(5), "take c"),
    ];
    assert_eq!(found, want);
    let names: Vec<_> = (project.recordings().values())
        .map(|r| &r.name[..])
        .collect();
    assert_eq!(names.len(), 3, "a, c once, d, and no b: {names:?}");
    assert_eq!(project.sounds().len(), 1);
}

/// What cannot be is refused, and says why.
#[test]
fn a_cut_that_cannot_be_is_refused() {
    let (mut project, block, _) = song();
    let drums = project.tracks()[0].target;
    let many: Vec<u32> = (0..=PADS as u32).collect();
    for (block, recording, starts) in [
        (drums, 1, &[0][..]),
        (block, 2, &[0]),
        (block, 1, &[]),
        (block, 1, &[1000]),
        (block, 1, &many),
    ] {
        let why = project.chop(block, recording, starts).unwrap_err();
        assert!(!why.is_empty());
    }
    let pad = PADS as u32;
    assert!((project.put_on_pad(block, pad, recording("b", 5))).is_err());
    chop(&mut project, block, &many[..PADS]);
    assert_eq!(pieces(&project, block).len(), PADS);
}

/// Any track takes a recording: over its keys, or as a kit when pads are
/// asked for, in one undo; a track that is ready stays as it is.
#[test]
fn a_track_becomes_what_plays_the_recording() {
    let factory = Project::factory();
    let (drums, lead) = (&factory.tracks()[0], factory.tracks().last().unwrap());
    let take = || recording("a", 1000);
    let played = |project: &Project, seq| {
        let track = project.tracks().iter().find(|t| t.seq == seq).unwrap();
        assert_eq!(track.target_descriptor().id, "confu.sampler");
        (track.kind.clone(), pieces(project, track.target).len())
    };
    for track in [drums, lead] {
        let (kind, seq) = (&track.kind, track.seq);
        let kit = &TrackKind::Kit;
        for (place, kind, count) in [
            (Place::Keys, kind, 1),
            (Place::Pad(5), kit, 1),
            (Place::Cuts(&[0, 300, 500]), kit, 3),
        ] {
            let mut project = factory.clone();
            let command = project.sampled(seq, take(), place).unwrap();
            let undo = command.apply(&mut project).unwrap();
            assert_eq!(played(&project, seq), (kind.clone(), count), "{place:?}");
            // Again, on what is there now.
            let again = project.sampled(seq, take(), Place::Cuts(&[0, 400]));
            again.unwrap().apply(&mut project.clone()).unwrap();
            undo.apply(&mut project).unwrap();
            assert!(project == factory);
        }
    }
    assert!(factory.sampled(9999, take(), Place::Keys).is_err());
}

/// The pieces go on the steps they start nearest, as far from them as they
/// were cut, each lasting to the next; two on one step are its hits.
#[test]
fn sampler_steps_pieces_keep_the_rhythm_of_the_recording() {
    let (mut project, block, track) = song();
    let swing = 0.0;
    let song = SongId(0);
    run(&mut project, Command::SetSwing { song, swing });
    chop(&mut project, block, &[0, 260, 500, 520, 760]);
    let pattern = PatternId(0);
    let before = project.clone();
    let lay = project
        .lay(SongId(0), (track, pattern), (1, 1000), 16)
        .unwrap();
    run(&mut project, lay);
    let sequence = project.sequence(track, pattern).unwrap();
    assert_eq!(sequence.length, 16);
    let on: Vec<_> = (0..64).filter(|&n| sequence.steps[n].is_some()).collect();
    assert_eq!(on, [0, 4, 8, 12]);
    let step = |n: usize| sequence.steps[n].as_ref().unwrap();
    assert_eq!((step(0).note, step(0).micro), (Some(0), 0.0));
    assert_eq!(step(0).length, Some(4.16));
    assert_eq!((step(4).note, step(4).micro), (Some(1), 0.16));
    let hits: Vec<_> = step(8).hits.iter().map(|h| (h.time, h.note)).collect();
    assert_eq!(hits, [(0.0, 2), (0.32, 3)]);
    assert_eq!((step(12).note, step(12).micro), (Some(4), 0.16));
    assert_eq!(project.param(block, "voices"), Some(1.0));

    // What was on the steps goes, and a whole recording is one long note.
    chop(&mut project, block, &[0]);
    let lay = project
        .lay(SongId(0), (track, pattern), (1, 1000), 32)
        .unwrap();
    run(&mut project, lay);
    let sequence = project.sequence(track, pattern).unwrap();
    assert_eq!(sequence.steps.iter().flatten().count(), 1);
    assert_eq!(sequence.steps[0].as_ref().unwrap().length, Some(32.0));

    for (what, length) in [(1, 0), (1, 65), (9, 16)] {
        assert!(
            before
                .lay(SongId(0), (track, pattern), (what, 1000), length)
                .is_err()
        );
    }
}

/// Pieces off the beat play where they were cut however much the song swings.
#[test]
fn sampler_steps_take_the_swing_of_the_song_back() {
    let (mut project, block, track) = song();
    let (song, pattern) = (SongId(0), PatternId(0));
    // Steps 0, 1 and 3, and three quarters into step 6.
    chop(&mut project, block, &[0, 100, 300, 675]);
    for swing in [0.0, 0.5, 1.0] {
        run(&mut project, Command::SetSwing { song, swing });
        let lay = project.lay(song, (track, pattern), (1, 1000), 10).unwrap();
        run(&mut project, lay);
        let steps = &project.sequence(track, pattern).unwrap().steps;
        let plays: Vec<f64> = (0..10)
            .filter_map(|n| Some((n, steps[n].as_ref()?)))
            .map(|(n, step)| {
                let time = step.hits.first().map_or(step.micro, |hit| hit.time);
                n as f64 + time + (n % 2) as f64 * swing / 2.0
            })
            .collect();
        assert_eq!(plays, [0.0, 1.0, 3.0, 6.75], "{swing}");
    }
}

/// A recording over the keys sounds as it was recorded, C4, on whatever
/// octave its track is.
#[test]
fn sampler_steps_a_whole_recording_keeps_its_pitch_on_any_track() {
    let factory = Project::factory();
    let mut roots = Vec::new();
    for track in factory.tracks() {
        let Some((root, _)) = track.kind.notes() else {
            continue;
        };
        roots.push(root);
        let mut project = factory.clone();
        let take = project.sampled(track.seq, recording("a", 1000), Place::Keys);
        run(&mut project, take.unwrap());
        let (at, sound) = ((track.seq, PatternId(0)), project.sound_of(track.target));
        let from = project.sounds()[&sound.unwrap()].regions[0].recording;
        let lay = project.lay(SongId(0), at, (from, 1000), 16).unwrap();
        run(&mut project, lay);
        let sequence = project.sequence(at.0, at.1).unwrap();
        let note = sequence.steps[0].as_ref().unwrap().note.unwrap();
        assert_eq!(f64::from(note) + root * 12.0, 0.0, "root {root}");
    }
    assert!(roots.iter().any(|&root| root != 0.0));
}

/// The most pieces there can be all land, however short the pattern.
#[test]
fn sampler_steps_hold_64_pieces_on_one_step() {
    let (mut project, block, track) = song();
    let starts: Vec<u32> = (0..64).map(|n| n * 15).collect();
    chop(&mut project, block, &starts);
    let lay = project
        .lay(SongId(0), (track, PatternId(0)), (1, 1000), 1)
        .unwrap();
    run(&mut project, lay);
    let sequence = project.sequence(track, PatternId(0)).unwrap();
    assert_eq!(sequence.steps[0].as_ref().unwrap().hits.len(), 64);
}
