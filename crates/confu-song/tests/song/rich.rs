//! `tests/project/rich.json`: the factory project with one of everything a
//! project can hold, written in the current format. Format tests read it,
//! and a change to the saved shape shows here as a diff.
//!
//! After a deliberate format change, rewrite it with
//! `CONFU_BLESS=1 cargo test -p confu-song --test song rich::`.

use confu_song::automation::{Breakpoint, Drawing, Every, Knot, Then};
use confu_song::modulators::Modulator;
use confu_song::{
    Block, Chain, Command, Deal, Dice, FILL, Input, Knob, PatternId, Project, Region, Row,
    SampleRef, Scene, Slot, SongId, Sound, Span, Step, TopologyEdit, Track, TrackKind, Tuning,
    Turned, Vary, Voice,
};

const P1: PatternId = PatternId(0);
const P2: PatternId = PatternId(1);
const SONG: SongId = SongId(0);

/// A scale of quarter tones, and a keyboard that plays every other one.
const QUARTERS: &str = "Quarter tones\n2\n50.0\n100.0\n";
const EVERY_OTHER: &str = "2\n0\n127\n60\n70\n442.0\n2\n0\nx\n";

fn rich() -> Project {
    let mut project = Project::factory();
    let track = |name: &str| {
        let tracks = project.tracks();
        tracks.iter().find(|t| t.name == name).unwrap().seq
    };
    let (kick, bass, lead) = (track("Kick"), track("Bass"), track("Lead"));
    let synth = (project.tracks().iter())
        .find(|t| t.seq == lead)
        .unwrap()
        .target;
    let wave = project.fresh_ids().next().unwrap();
    let point = |at, value, tension| Breakpoint { at, value, tension };
    let set = |block, id: &str, value| Command::SetParam {
        block,
        id: id.into(),
        value: Some(value),
    };
    let master = project.topology().chain(Chain::Master).unwrap();
    let punch = master
        .iter()
        .find(|b| b.module == "confu.punch")
        .unwrap()
        .id;
    let draw = |block, param: &str, points: &[(f64, Then)]| Command::SetCurve {
        block,
        param: param.into(),
        over: P2.into(),
        points: Some(
            (points.iter().map(|&(at, then)| Knot { at, then }))
                .collect::<Vec<_>>()
                .into(),
        ),
    };
    let line = |value, bend| Then::Line { value, bend };
    // Curves that go round by themselves, one of them off.
    let round = |param: &str, value, every, off| Command::SetCurve {
        block: Slot::BASS,
        param: param.into(),
        over: P1.into(),
        points: Some(Drawing {
            points: vec![Knot {
                at: 1.0,
                then: line(value, 0.0),
            }],
            every,
            off,
        }),
    };
    let mixer = project.topology().mixer;
    let mut scene = Scene::default();
    for (slot, id, value) in [(Slot::BASS, "cutoff", 2_400.0), (Slot::REVERB, "size", 1.0)] {
        scene
            .params
            .entry(slot)
            .or_default()
            .insert(id.into(), value);
    }
    let mut fresh = project.fresh_ids().skip(1);
    let (breaks, sampler) = (fresh.next().unwrap(), fresh.next().unwrap());
    let piece = |pad, start, end| Region {
        start,
        end: Some(end),
        ..Region::whole(Some(pad), 0)
    };
    let commands = vec![
        Command::SetTempo {
            song: SONG,
            tempo: 97.5,
        },
        Command::SetSwing {
            song: SONG,
            swing: 0.2,
        },
        Command::AddPattern {
            pattern: P2,
            name: "Break".into(),
            copy: Some(P1),
            at: 1,
        },
        Command::SetStep {
            track: kick,
            pattern: P2,
            step: 3,
            value: Some(Step {
                chance: 0.5,
                condition: 43,
                ratchet: 4,
                micro: -0.25,
                locks: vec![("level".into(), 0.6)],
                ..Step::new(0.9)
            }),
        },
        Command::SetStep {
            track: bass,
            pattern: P1,
            step: 1,
            value: Some(Step {
                accent: true,
                length: Some(2.5),
                chord: vec![7],
                locks: vec![("cutoff".into(), 900.0)],
                ..Step::on_note(0.7, 8)
            }),
        },
        Command::SetDice {
            track: bass,
            pattern: P2,
            dice: Dice {
                deal: Some(Deal {
                    random: true,
                    hits: 7,
                    turn: 2,
                    notes: true,
                    seed: 4_000_000_000,
                }),
                vary: Some(Vary {
                    velocity: 0.25,
                    timing: 0.1,
                    length: 0.0,
                    seed: 12,
                }),
            },
        },
        Command::SetLength {
            track: lead,
            pattern: P2,
            length: 12,
        },
        draw(
            Slot::BASS,
            "cutoff",
            &[
                (0.0, line(120.0, 0.0)),
                (4.0, line(2_400.0, -0.5)),
                (8.0, Then::Rest),
            ],
        ),
        draw(punch, "gate", &[(4.0, line(0.7, 0.2))]),
        draw(
            mixer,
            FILL,
            &[(0.0, Then::Hold(0.0)), (12.0, Then::Hold(1.0))],
        ),
        Command::Topology(TopologyEdit::AddModulator(Modulator {
            block: Block::new(wave, "confu.lfo"),
            track: lead,
            shape: vec![point(0.0, 0.0, 0.0), point(0.5, 1.0, 0.3)],
        })),
        set(wave, "rate", 32.0),
        set(wave, "phase", 0.25),
        set(wave, "restart", 1.0),
        Command::SetRoute {
            from: wave,
            output: "out",
            to: synth,
            param: "cutoff".into(),
            amount: Some(0.3),
        },
        Command::SetRows {
            song: SONG,
            rows: vec![
                Row::new(P1, 4),
                Row {
                    tracks: [(lead, P1)].into(),
                    ..Row::new(P2, 2)
                },
                Row::new(P1, 1),
            ],
        },
        Command::SetCurve {
            block: Slot::REVERB,
            param: "size".into(),
            over: Span::Section { song: SONG, row: 1 },
            points: Some(
                vec![
                    Knot {
                        at: 0.0,
                        then: line(0.4, 0.5),
                    },
                    Knot {
                        at: 30.0,
                        then: line(0.9, 0.0),
                    },
                ]
                .into(),
            ),
        },
        round("cutoff", 900.0, Every::Beat, false),
        round("resonance", 0.5, Every::Bar, true),
        Command::AddSong {
            song: SongId(1),
            name: "Encore".into(),
            copy: None,
            at: 1,
        },
        Command::SetRows {
            song: SongId(1),
            rows: vec![Row::new(P2, 8)],
        },
        Command::SetTrackColour {
            track: lead,
            colour: Some("#d05a3c".into()),
        },
        Command::SetTrackFine {
            track: lead,
            cents: -70.0,
        },
        Command::SetTrackMidiChannel {
            track: lead,
            channel: Some(2),
        },
        Command::SetTrackInput {
            track: lead,
            input: Some(Input::Stereo(3, 4)),
        },
        Command::SetParam {
            block: Slot::DELAY,
            id: "feedback".into(),
            value: Some(0.55),
        },
        Command::SetScene {
            index: 1,
            scene: Box::new(scene),
        },
        Command::SetRecording {
            recording: 0,
            value: Some(SampleRef {
                hash: "5a".repeat(32),
                name: "break.wav".into(),
                bytes: 400_016,
            }),
        },
        Command::SetSound {
            sound: 3,
            value: Some(Sound {
                name: "Break".into(),
                regions: vec![
                    Region {
                        tune: -12.0,
                        gain: 0.5,
                        ..Region::whole(None, 0)
                    },
                    piece(0, 0, 20_000),
                    piece(1, 20_000, 44_100),
                ],
            }),
        },
        Command::Topology(TopologyEdit::InsertTrack {
            index: project.tracks().len(),
            track: Box::new(Track::empty(
                breaks,
                "Breaks".into(),
                sampler,
                TrackKind::Kit,
            )),
            voice: Some(Voice {
                channel: project.free_channel().unwrap(),
                instrument: Block::new(sampler, "confu.sampler"),
                effects: vec![],
                group: None,
            }),
        }),
        Command::PlaySound {
            block: sampler,
            sound: Some(3),
        },
        Command::MapKnob {
            knob: Knob {
                channel: 1,
                controller: 20,
            },
            to: Some(Turned {
                block: None,
                param: "tempo".into(),
            }),
        },
        Command::SetTuning {
            song: SongId(0),
            tuning: Some(Tuning::read("", QUARTERS, None).unwrap().into()),
        },
        Command::SetTrackTuning {
            track: lead,
            tuning: Some(
                Tuning::read("", QUARTERS, Some(EVERY_OTHER))
                    .unwrap()
                    .into(),
            ),
        },
        Command::SetStep {
            track: breaks,
            pattern: P1,
            step: 0,
            value: Some(Step {
                chord: vec![1],
                ..Step::on_note(0.8, 0)
            }),
        },
    ];
    Command::Batch(commands).apply(&mut project).unwrap();
    project
}

#[test]
fn pattern_c11_the_rich_project_is_the_checked_in_one() {
    let path = concat!(env!("CARGO_MANIFEST_DIR"), "/../../tests/project/rich.json");
    let text = rich().to_json() + "\n";
    if std::env::var_os("CONFU_BLESS").is_some() {
        std::fs::write(path, &text).unwrap();
    }
    let stored = std::fs::read_to_string(path).expect("tests/project/rich.json exists");
    assert!(
        stored == text,
        "tests/project/rich.json is stale: rerun with CONFU_BLESS=1"
    );
    assert_eq!(Project::from_json(&stored), Ok(rich()));
}
