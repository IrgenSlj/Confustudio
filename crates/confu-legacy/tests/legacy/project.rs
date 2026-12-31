//! Project formats, 18 on (C5): each has a frozen save its own build
//! wrote, and each opens in the current format. A newer save opens when
//! its `minReader` allows, and a retired key is never written or read.

use std::path::PathBuf;

use confu_engine::{Engine, Patch};
use confu_json::Value;
use confu_session::{Actor, Session, upgraded};
use confu_song::automation::{Breakpoint, Every, kept};
use confu_song::{
    Block, Chain, Command, Cue, Dice, KeySource, MIN_READER, PatternId, Project, ProjectError,
    RETIRED, Region, Row, SampleRef, Slot, SongId, Sound, Span, TopologyEdit, TrackKind, VERSION,
    compile,
};

fn read(name: &str) -> String {
    let path = PathBuf::from(env!("CARGO_MANIFEST_DIR"))
        .join("../../tests/project")
        .join(name);
    std::fs::read_to_string(&path).unwrap_or_else(|e| panic!("{}: {e}", path.display()))
}

/// The current format's save, which confu-song's `rich` test writes.
fn current() -> Project {
    Project::from_json(&read("rich.json")).unwrap()
}

/// The current save with another version and `minReader`.
fn saved_as(version: u32, min_reader: u32) -> String {
    let text = read("rich.json");
    let start = format!(r#"{{"version":{VERSION},"minReader":"#);
    let rest = text.strip_prefix(&start).expect("a save starts so");
    let rest = rest.trim_start_matches(|c: char| c.is_ascii_digit());
    format!(r#"{{"version":{version},"minReader":{min_reader}{rest}"#)
}

#[test]
fn pattern_c5_every_project_format_has_a_frozen_save_that_opens() {
    for v in 18..=VERSION {
        let text = read(&format!("v{v}.json"));
        let version = confu_json::parse(&text)
            .unwrap()
            .get("version")
            .and_then(Value::as_f64);
        assert_eq!(version, Some(f64::from(v)), "v{v}.json is a v{v} save");
        let project = confu_legacy::open(&text).unwrap_or_else(|e| panic!("v{v}: {e}"));
        let saved = project.to_json();
        assert_eq!(Project::from_json(&saved).as_ref(), Ok(&project), "v{v}");
    }
}

/// The current save with its one tuned track no further off than v31 knew.
fn as_v31() -> Project {
    let mut project = current();
    let wide = project.tracks().iter().filter(|t| t.fine.abs() > 50.0);
    let nearer = wide.map(|t| Command::SetTrackFine {
        track: t.seq,
        cents: t.fine / 10.0,
    });
    let nearer: Vec<_> = nearer.collect();
    assert_eq!(nearer.len(), 1);
    Command::Batch(nearer).apply(&mut project).unwrap();
    project
}

/// v32 tunes a track up to 100 cents either way: a v31 save goes no further
/// than 50, and nothing else changes.
#[test]
fn a_v31_saves_tracks_are_tuned_a_quarter_tone_at_most() {
    let v31 = confu_legacy::open(&read("v31.json")).unwrap();
    assert_eq!(v31, as_v31());
    assert_ne!(v31, current());
}

/// That save without the curves that go round by themselves or are off.
fn as_v30() -> Project {
    let mut project = as_v31();
    let mut none = Vec::new();
    for pattern in project.patterns() {
        for (&block, curves) in &pattern.curves {
            let new = curves
                .iter()
                .filter(|(_, d)| d.off || d.every != Every::Loop);
            none.extend(new.map(|(param, _)| Command::SetCurve {
                block,
                param: param.clone(),
                over: pattern.id.into(),
                points: None,
            }));
        }
    }
    assert_eq!(none.len(), 2);
    Command::Batch(none).apply(&mut project).unwrap();
    project
}

/// v31 lets a curve go round each bar or beat, or be off: a v30 save has
/// none that do, and nothing else changes.
#[test]
fn automation_a_v30_saves_curves_all_run_over_the_loop() {
    let v30 = confu_legacy::open(&read("v30.json")).unwrap();
    assert_eq!(v30, as_v30());
    assert_ne!(v30, current());
}

/// That save with every key at its pitch in equal temperament.
fn as_v29() -> Project {
    let mut project = as_v30();
    let songs = project.songs().iter().filter(|s| s.tuning.is_some());
    let tracks = project.tracks().iter().filter(|t| t.tuning.is_some());
    let songs = songs.map(|s| Command::SetTuning {
        song: s.id,
        tuning: None,
    });
    let tracks = tracks.map(|t| Command::SetTrackTuning {
        track: t.seq,
        tuning: None,
    });
    let none: Vec<_> = songs.chain(tracks).collect();
    assert_eq!(none.len(), 2);
    Command::Batch(none).apply(&mut project).unwrap();
    project
}

/// v30 tunes the keys of a song or a track: a v29 save has no such tuning,
/// and nothing else changes.
#[test]
fn song_microtuning_a_v29_save_has_none() {
    let v29 = confu_legacy::open(&read("v29.json")).unwrap();
    assert_eq!(v29, as_v29());
    assert_ne!(v29, current());
}

/// That save without what knobs of MIDI gear turn.
fn as_v28() -> Project {
    let mut project = as_v29();
    let knobs: Vec<_> = project.knobs().keys().copied().collect();
    assert!(!knobs.is_empty());
    for knob in knobs {
        let none = Command::MapKnob { knob, to: None };
        none.apply(&mut project).unwrap();
    }
    project
}

/// v29 keeps what knobs of MIDI gear turn: a v28 save has none, and nothing
/// else changes.
#[test]
fn midi_cc_learn_a_v28_save_has_no_knobs() {
    let v28 = confu_legacy::open(&read("v28.json")).unwrap();
    assert_eq!(v28, as_v28());
    assert_ne!(v28, current());
}

/// That save without its tracks' fine tuning.
fn as_v27() -> Project {
    let mut project = as_v28();
    let tuned: Vec<_> = (project.tracks().iter())
        .filter(|t| t.fine != 0.0)
        .map(|t| t.seq)
        .collect();
    assert!(!tuned.is_empty());
    for track in tuned {
        let none = Command::SetTrackFine { track, cents: 0.0 };
        none.apply(&mut project).unwrap();
    }
    project
}

/// v28 tunes a track: a v27 save plays as it is, and nothing else changes.
#[test]
fn pattern_e2_a_v27_save_is_not_tuned() {
    let v27 = confu_legacy::open(&read("v27.json")).unwrap();
    assert_eq!(v27, as_v27());
    assert_ne!(v27, current());
}

/// That save without what its tracks roll.
fn as_v26() -> Project {
    let mut project = as_v27();
    let rolls: Vec<_> = (project.patterns().iter())
        .flat_map(|p| {
            p.tracks
                .iter()
                .map(move |(&track, s)| (track, p.id, s.dice))
        })
        .filter(|(.., dice)| !dice.is_empty())
        .collect();
    assert!(!rolls.is_empty());
    for (track, pattern, _) in rolls {
        let dice = Dice::default();
        let none = Command::SetDice {
            track,
            pattern,
            dice,
        };
        none.apply(&mut project).unwrap();
    }
    project
}

/// v27 keeps what a track rolls: a v26 save has none, and nothing else
/// changes.
#[test]
fn pattern_e2_a_v26_save_rolls_nothing() {
    let v26 = confu_legacy::open(&read("v26.json")).unwrap();
    assert_eq!(v26, as_v26());
    assert_ne!(v26, current());
}

/// That save without its kit track, that track's sound and the recording
/// that is cut from.
fn as_v25() -> Project {
    let mut project = as_v26();
    let kit = (project.tracks().iter()).find(|t| t.kind == TrackKind::Kit);
    let kit = kit.expect("a kit track").clone();
    for command in [
        Command::Topology(TopologyEdit::RemoveTrack(kit.seq)),
        Command::Topology(TopologyEdit::RemoveVoice(kit.target)),
        Command::SetSound {
            sound: 3,
            value: None,
        },
        Command::SetRecording {
            recording: 0,
            value: None,
        },
    ] {
        command.apply(&mut project).unwrap();
    }
    project
}

/// v26 keeps a bank of sounds and has kit tracks: a v25 save has neither,
/// and nothing else changes.
#[test]
fn pattern_e2_a_v25_save_has_no_bank() {
    let v25 = confu_legacy::open(&read("v25.json")).unwrap();
    assert_eq!(v25, as_v25());
    assert_ne!(v25, current());
}

/// A sampler's own sample becomes a recording and a sound that plays it over
/// the keys; samplers of one sample share both.
#[test]
fn pattern_e2_a_v25_samplers_sample_becomes_a_sound() {
    let mut project = as_v25();
    let blocks: Vec<_> = (project.tracks().iter().rev().take(2))
        .map(|t| t.target)
        .collect();
    let blocks = [blocks[0], blocks[1]];
    for block in blocks {
        let module = "confu.sampler";
        let swap = TopologyEdit::ReplaceInstrument { block, module };
        Command::Topology(swap).apply(&mut project).unwrap();
    }
    let hash = "0b".repeat(32);
    let own =
        |block| format!(r#"{{"block":{block},"hash":"{hash}","name":"rim.wav","bytes":4116}}"#);
    let samples = format!(r#","samples":[{},{}]}}"#, own(blocks[0]), own(blocks[1]));
    let text = project.to_json();
    let start = format!(r#"{{"version":{VERSION},"#);
    let rest = text.strip_prefix(&start).expect("a save starts so");
    let old = format!(
        r#"{{"version":25,{}{samples}"#,
        rest.strip_suffix('}').unwrap()
    );
    let opened = confu_legacy::open(&old).unwrap();
    let rim = SampleRef {
        hash,
        name: "rim.wav".into(),
        bytes: 4116,
    };
    let whole = Sound {
        name: "rim.wav".into(),
        regions: vec![Region::whole(None, 0)],
    };
    assert_eq!(opened.recordings(), &[(0, rim)].into());
    assert_eq!(opened.sounds(), &[(0, whole)].into());
    assert_eq!(blocks.map(|b| opened.sound_of(b)), [Some(0); 2]);
}

/// That save without what its sections have of their own.
fn as_v24() -> Project {
    let mut project = as_v25();
    for song in project.songs().to_vec() {
        let rows = song.rows.into_iter().map(|row| Row {
            tracks: [].into(),
            curves: [].into(),
            ..row
        });
        let song = song.id;
        let rows = rows.collect();
        let clear = Command::SetRows { song, rows };
        clear.apply(&mut project).unwrap();
    }
    project
}

/// v25 lets a section have tracks and curves of its own: a v24 save's have
/// none, and nothing else changes.
#[test]
fn song_section_a_v24_saves_rows_have_nothing_of_their_own() {
    let v24 = confu_legacy::open(&read("v24.json")).unwrap();
    assert_eq!(v24, as_v24());
    assert_ne!(v24, current());
}

/// That save with the curve its bass had when it was a lane of a v23
/// sequence.
fn as_v23() -> Project {
    let mut project = as_v24();
    let point = |at, value, tension| Breakpoint { at, value, tension };
    let lane = [point(0.0, 0.2, 0.0), point(8.0, 0.8, -0.5)];
    let cutoff = project.drawable(Slot::BASS, "cutoff").unwrap();
    let draw = Command::SetCurve {
        block: Slot::BASS,
        param: "cutoff".into(),
        over: PatternId(1).into(),
        points: Some(kept(cutoff, &lane).into()),
    };
    draw.apply(&mut project).unwrap();
    project
}

/// v24 keeps curves by block and param, in the control's own unit: a v23
/// save's lanes become curves, and nothing else changes.
#[test]
fn pattern_a5_a_v23_saves_lanes_become_curves() {
    let v23 = confu_legacy::open(&read("v23.json")).unwrap();
    assert_eq!(v23, as_v23());
}

/// v23 lets a pattern automate the mixes: a v22 save automates none, and
/// nothing else changes.
#[test]
fn perform_record_held_effects_a_v22_save_automates_no_mix() {
    let mut expected = as_v23();
    let bank: Vec<_> = (expected.patterns().iter())
        .flat_map(|p| p.curves.iter().map(|(&block, of)| (block, of, p.id)))
        .filter(|(block, ..)| *block != Slot::BASS)
        .flat_map(|(block, of, p)| of.keys().map(move |id| (block, id.clone(), p)))
        .collect();
    assert_eq!(bank.len(), 2, "rich.json automates two mixes");
    for (block, param, pattern) in bank {
        let points = None;
        let clear = Command::SetCurve {
            block,
            param,
            over: pattern.into(),
            points,
        };
        clear.apply(&mut expected).unwrap();
    }
    assert_eq!(confu_legacy::open(&read("v22.json")), Ok(expected));
}

/// v20 says what a key is: a v19 ducker's key track is one whose notes it
/// follows, and nothing else changes.
#[test]
fn mixer_sidechain_key_a_v19_key_track_is_its_notes() {
    let v19 = confu_legacy::open(&read("v19.json")).unwrap();
    // The ducker has the ID the wave takes in the later save, so the wave
    // took the next.
    let mut text = read("v22.json");
    for key in [r#""id":20,"#, r#""20":{"#, r#""from":20,"#] {
        assert_eq!(text.matches(key).count(), 1, "{key}");
        text = text.replace(key, &key.replace("20", "21"));
    }
    let mut expected = confu_legacy::open(&text).unwrap();
    let kick = expected.tracks()[0].seq;
    let insert = TopologyEdit::InsertBlock {
        chain: Chain::Master,
        index: 0,
        block: Block {
            key: Some(KeySource::Notes(kick)),
            ..v19.topology().master[0]
        },
    };
    Command::Topology(insert).apply(&mut expected).unwrap();
    assert_eq!(v19, expected);
    assert_eq!(v19.topology().master[0].module, "confu.ducker");
}

/// v19 added track routing: a v18 track follows the selection and takes
/// no input, and nothing else changes.
#[test]
fn song_track_routing_a_v18_track_follows_the_selection() {
    let v18 = confu_legacy::open(&read("v18.json")).unwrap();
    let mut expected = confu_legacy::open(&read("v22.json")).unwrap();
    let routed: Vec<_> = expected
        .tracks()
        .iter()
        .filter(|t| t.midi_channel.is_some() || t.input.is_some())
        .map(|t| t.seq)
        .collect();
    assert!(!routed.is_empty(), "v22.json routes a track");
    for track in routed {
        let clear = [
            Command::SetTrackMidiChannel {
                track,
                channel: None,
            },
            Command::SetTrackInput { track, input: None },
        ];
        for command in clear {
            command.apply(&mut expected).unwrap();
        }
    }
    assert_eq!(v18, expected);
}

#[test]
fn pattern_c5_a_newer_save_opens_only_when_its_min_reader_allows() {
    let next = VERSION + 1;
    // A later build that wrote only what this one reads.
    assert_eq!(confu_legacy::open(&saved_as(next, VERSION)), Ok(current()));
    // One that needs a later reader.
    assert_eq!(
        confu_legacy::open(&saved_as(next, next)),
        Err(ProjectError::Newer(next.to_string()))
    );
    // The promise is still checked: a key this build does not read fails.
    let unknown = saved_as(next, VERSION).replacen(
        r#""midiChannel":"#,
        r#""midiChannel2":1,"midiChannel":"#,
        1,
    );
    assert!(matches!(
        Project::from_json(&unknown),
        Err(ProjectError::Schema { message, .. }) if message == "unexpected key"
    ));
    // A current save names a reader from the first that read `minReader`
    // to itself.
    for min_reader in [MIN_READER - 1, VERSION + 1] {
        assert!(Project::from_json(&saved_as(VERSION, min_reader)).is_err());
    }
}

/// Every object of a kind in a save.
fn objects<'a>(save: &'a mut Value, kind: &str) -> Vec<&'a mut Vec<(String, Value)>> {
    fn list<'a>(of: &'a mut Value, key: &str) -> Vec<&'a mut Value> {
        let Value::Object(fields) = of else {
            panic!("{key} is in an object")
        };
        match fields.iter_mut().find(|(k, _)| k == key) {
            Some((_, Value::Array(items))) => items.iter_mut().collect(),
            _ => panic!("{key} is an array"),
        }
    }
    let found = match kind {
        "project" => vec![save],
        "track" => list(save, "tracks"),
        "pattern" => list(save, "patterns"),
        "sequence" => (list(save, "patterns").into_iter())
            .flat_map(|pattern| list(pattern, "tracks"))
            .collect(),
        other => panic!("no place for {other}"),
    };
    let fields = |node| match node {
        &mut Value::Object(ref mut fields) => fields,
        _ => panic!("{kind} is an object"),
    };
    found.into_iter().map(fields).collect()
}

#[test]
fn pattern_c5_retired_keys_are_never_written_and_never_read() {
    let saved = confu_json::parse(&read("rich.json")).unwrap();
    for (object, retired) in RETIRED {
        for i in 0..objects(&mut saved.clone(), object).len() {
            let mut value = saved.clone();
            let mut all = objects(&mut value, object);
            let fields = &mut all[i];
            for key in retired {
                assert!(
                    fields.iter().all(|(k, _)| k != key),
                    "{object} {i} writes retired `{key}`"
                );
            }
            fields.push((retired[0].to_owned(), Value::Number(1.0)));
            assert!(
                matches!(
                    Project::from_value(&value),
                    Err(ProjectError::Schema { message, .. }) if message == "unexpected key"
                ),
                "{object} {i} reads retired `{}`",
                retired[0]
            );
        }
    }
}

/// What `blocks` blocks of 128 frames from `cue` on sound like.
fn digest(project: &Project, cue: Cue, blocks: usize) -> u64 {
    let patch = compile(project, cue).to_json();
    let patch = Patch::from_json(&patch, &confu_modules::MODULES).unwrap();
    let mut engine = Engine::with_patch(&confu_modules::MODULES, 48_000.0, 128, &patch);
    engine.play();
    let (mut l, mut r) = ([0.0; 128], [0.0; 128]);
    let mut hash = 0xcbf2_9ce4_8422_2325_u64;
    for _ in 0..blocks {
        engine.process(&mut l, &mut r);
        for x in l.iter().chain(&r) {
            hash = (hash ^ u64::from(x.to_bits())).wrapping_mul(0x0100_0000_01b3);
        }
    }
    hash
}

/// v22 made a track's LFOs modulators with routes. The same save plays the
/// same samples as the build of 2027-01-01, whose echoes keep to the beat and
/// whose curves and LFOs hold from the first sample on; before it, those of
/// the last build that ran them inside the instrument, but for stereo sends
/// and the faster maths of 2026-12-25.
#[test]
fn pattern_a5_a_v21_songs_lfo_sounds_as_it_did() {
    let project = confu_legacy::open(&read("v21.json")).unwrap();
    // Four bars at 97.5 BPM and a little more.
    let sounds = digest(&project, Cue::first(&project), 3_750);
    assert_eq!(sounds, 0xf8b9_f8d9_178a_27c9);
}

/// The same samples as the build of 2027-01-01 (above), and before it
/// as the last build with lanes: the pattern of the frozen save that automates
/// its bass and two mixes, and a kit five tracks share, where a loop of 8 steps
/// has a lane two tracks draw on, beside lanes on a choice and past the loop's
/// end.
#[test]
fn pattern_a5_a_v23_songs_curves_sound_as_they_did() {
    let open = |name| confu_legacy::open(&read(name)).unwrap();
    let rich = open("v23.json");
    let second = Cue {
        song_mode: false,
        pattern: PatternId(1),
        ..Cue::first(&rich)
    };
    assert_eq!(digest(&rich, second, 3_750), 0x2a54_15e9_bd2f_f86c);
    let shared = open("v23-shared.json");
    let sounds = digest(&shared, Cue::first(&shared), 3_750);
    assert_eq!(sounds, 0x25df_46fc_ce7e_12f3);
}

/// What a browser keeps of a v23 song after a crash: its journal's old
/// commands become today's, so the song comes back as it was, and so does
/// each step of its undo.
#[test]
fn pattern_c10_a_v23_journal_keeps_its_song_and_its_undo() {
    let path = concat!(
        env!("CARGO_MANIFEST_DIR"),
        "/../../tests/project/v23.journal"
    );
    let stored = std::fs::read(path).unwrap();
    let mut rest = &stored[..];
    let mut segments = Vec::new();
    while let Some((length, more)) = rest.split_first_chunk::<4>() {
        let (segment, more) = more.split_at(u32::from_le_bytes(*length) as usize);
        segments.push(segment);
        rest = more;
    }
    let today = upgraded(&segments, confu_legacy::open, confu_legacy::command).unwrap();
    let recover = |segments: &[Vec<u8>]| {
        let segments: Vec<_> = segments.iter().map(Vec::as_slice).collect();
        let found = Session::recover(&segments, Project::from_json).unwrap();
        let found = found.expect("a song");
        assert!(found.whole);
        found.session
    };
    // The second segment starts with the song the old build had by then.
    let [first, second] = [&today[..1], &today[1..]].map(recover);
    assert_eq!(first.project(), second.project());

    let mut both = recover(&today);
    assert_eq!(both.project(), second.project());
    let mut steps = 0;
    while both.undo(Actor::User).unwrap() {
        steps += 1;
    }
    assert_eq!(steps, 6, "as the old build took back");
    let start = confu_legacy::open(&read("v23.json")).unwrap();
    assert_eq!(*both.project(), start);
}

/// v24 named the pattern a curve is drawn in outright.
#[test]
fn song_section_a_v24_journals_curves_are_drawn_over_their_pattern() {
    let project = current();
    let old = r#"{"type":"batch","commands":[{"type":"setCurve","block":8,"param":"cutoff",
        "pattern":1,"points":[[0,900]]},{"type":"setCurve","block":8,"param":"cutoff",
        "over":{"row":1,"song":0},"points":null}]}"#;
    let today = confu_legacy::command(&confu_json::parse(old).unwrap(), &project);
    let Command::Batch(all) = Command::from_value(&today).unwrap() else {
        panic!("a batch");
    };
    let over = all.iter().map(|c| match c {
        Command::SetCurve { over, .. } => *over,
        _ => panic!("{c:?}"),
    });
    let section = Span::Section {
        song: SongId(0),
        row: 1,
    };
    assert_eq!(over.collect::<Vec<_>>(), [PatternId(1).into(), section]);
}
