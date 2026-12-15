//! `pattern.F4.edit-time`: what an edit costs the page's main thread, from
//! the command to the messages the engine is sent (the session's edit,
//! the compile and the link's diff), on the factory song and the heaviest
//! demo. Timed in a release build: debug builds check the whole song
//! after every edit.

use std::time::{Duration, Instant};

use confu_app::{Link, Outbox};
use confu_session::{Actor, Session};
use confu_song::{Command, Cue, Project, Slot, TopologyEdit, compile};

/// Times each edit is made; the median is judged.
const TRIES: usize = 41;

/// A 60 Hz frame, in milliseconds.
const FRAME_MS: f64 = 1000.0 / 60.0;

/// How much slower the floor device runs the interface than this test
/// runs natively on CI. Provisional: `device.floor-calibrates-ci`
/// measures it.
const FLOOR_SLOWER: f64 = 8.0;

fn stress() -> Project {
    let path = concat!(
        env!("CARGO_MANIFEST_DIR"),
        "/../../examples/gb1-stress.confu-song.json"
    );
    let text = std::fs::read_to_string(path).expect("the heaviest demo");
    confu_legacy::open(&text).expect("the heaviest demo opens")
}

/// The edits a person makes most.
#[derive(Clone, Copy, Debug)]
enum Edit {
    Fader,
    Step,
    TrackMove,
    SceneRecall,
    Undo,
}

impl Edit {
    const ALL: [Self; 5] = [
        Self::Fader,
        Self::Step,
        Self::TrackMove,
        Self::SceneRecall,
        Self::Undo,
    ];

    /// Its share of a frame on the floor device: an edit made every frame
    /// (a fader, a painted step) a quarter, any other a half. The rest lays
    /// out and paints.
    fn floor_ms(self) -> f64 {
        match self {
            Self::Fader | Self::Step => FRAME_MS / 4.0,
            _ => FRAME_MS / 2.0,
        }
    }

    /// The command of try `i` on `project`; `None` for an undo.
    fn command(self, i: usize, project: &Project) -> Option<Command> {
        let tracks = project.tracks();
        Some(match self {
            Self::Fader => Command::SetParam {
                block: Slot::MIXER,
                id: "ch1_gain".into(),
                value: Some(-30.0 + i as f64 * 0.5),
            },
            Self::Step => {
                let (track, pattern) = (&tracks[0], &project.patterns()[0]);
                Command::SetStep {
                    track: track.seq,
                    pattern: pattern.id,
                    step: i % 16,
                    value: pattern.tracks[&track.seq].steps[i % 16]
                        .is_none()
                        .then(|| track.default_step()),
                }
            }
            // The first track to the end, and back.
            Self::TrackMove => {
                let (from, to) = if i.is_multiple_of(2) {
                    (0, tracks.len() - 1)
                } else {
                    (tracks.len() - 1, 0)
                };
                Command::Topology(TopologyEdit::MoveTrack {
                    track: tracks[from].seq,
                    index: to,
                })
            }
            Self::SceneRecall => Command::Batch(
                (1..=tracks.len())
                    .flat_map(|ch| {
                        [
                            ("gain", -20.0 + (i % 7) as f64),
                            ("pan", 0.1 * (i % 3) as f64),
                        ]
                        .map(|(id, value)| Command::SetParam {
                            block: Slot::MIXER,
                            id: format!("ch{ch}_{id}"),
                            value: Some(value),
                        })
                    })
                    .collect(),
            ),
            Self::Undo => return None,
        })
    }
}

/// The median time of each edit on `project`, from the command to the
/// messages taken.
fn time(project: Project) -> Vec<(Edit, Duration)> {
    let mut session = Session::new(project);
    let (mut link, mut out) = (Link::default(), Outbox::default());
    let sync = |session: &Session, link: &mut Link, out: &mut Outbox| {
        link.sync(
            compile(session.project(), Cue::first(session.project())),
            out,
        );
        out.take()
    };
    sync(&session, &mut link, &mut out);
    let apply = |session: &mut Session, command: Command| {
        let what = format!("{command:?}");
        let changed = session.apply(Actor::User, None, command, 0.0);
        assert!(
            matches!(changed, Ok(true)),
            "{what} changes the song: {changed:?}"
        );
    };
    Edit::ALL
        .into_iter()
        .map(|edit| {
            let mut tries: Vec<Duration> = (0..TRIES)
                .map(|i| {
                    let command = edit.command(i, session.project());
                    if command.is_none() {
                        // Something to undo, made outside the timing: a
                        // gain no other edit sets, so it always changes.
                        let fader = Command::SetParam {
                            block: Slot::MIXER,
                            id: "ch1_gain".into(),
                            value: Some(-45.0),
                        };
                        apply(&mut session, fader);
                        sync(&session, &mut link, &mut out);
                    }
                    let began = Instant::now();
                    match command {
                        Some(command) => apply(&mut session, command),
                        None => assert!(session.undo(Actor::User).is_ok(), "the undo applies"),
                    }
                    let sent = sync(&session, &mut link, &mut out);
                    let took = began.elapsed();
                    assert!(!sent.is_empty(), "{edit:?}: the engine hears of it");
                    took
                })
                .collect();
            tries.sort();
            (edit, tries[TRIES / 2])
        })
        .collect()
}

#[test]
#[cfg_attr(debug_assertions, ignore = "timed in a release build")]
fn pattern_f4_edit_time_on_the_factory_song_and_the_heaviest_demo() {
    let mut over = Vec::new();
    for (song, project) in [
        ("factory song", Project::legacy_factory()),
        ("heaviest demo", stress()),
    ] {
        let tracks = project.tracks().len();
        for (edit, took) in time(project) {
            let budget = edit.floor_ms() / FLOOR_SLOWER;
            let ms = took.as_secs_f64() * 1e3;
            println!("{song} ({tracks} tracks), {edit:?}: {ms:.3} ms (budget {budget:.3})");
            if ms > budget {
                over.push(format!("{song}, {edit:?}: {ms:.3} ms"));
            }
        }
    }
    assert!(over.is_empty(), "over budget: {}", over.join("; "));
}
