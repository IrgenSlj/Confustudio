//! Recording what is played (A3): on the screen, through the engine and
//! back into the song.

use super::tape::run;
use super::*;

/// Runs `sixteenths` at 120 BPM, reporting thirty times a second.
fn play(d: &mut Driver, sixteenths: usize) {
    for _ in 0..sixteenths * 4 {
        run(d, 1_500);
    }
}

/// Arms, plays and counts one bar in, at 120 BPM.
fn roll(d: &mut Driver) {
    assert_eq!(d.sixteenth(), 6_000);
    d.tap(Text::Record.name());
    d.tap(Text::Play.name());
    play(d, 15);
    assert!(d.engine.counting_in());
    play(d, 1);
    run(d, 128);
    assert!(d.app.session().transport().recording());
}

/// The factory song at 120 BPM, one pattern of sixteen empty steps a track.
fn empty() -> Project {
    let mut project = Project::factory();
    let song = confu_song::SongId(0);
    let tempo = Command::SetTempo { song, tempo: 120.0 };
    tempo.apply(&mut project).expect("120 BPM");
    let tracks: Vec<_> = project.tracks().iter().map(|t| t.seq).collect();
    for track in tracks {
        let clear = Command::SetSteps {
            track,
            pattern: PatternId(0),
            steps: Default::default(),
        };
        clear.apply(&mut project).expect("empty");
    }
    project
}

/// The steps of the track named `name`, by place.
fn steps(d: &Driver, name: &str) -> Vec<(usize, Step)> {
    steps_in(d, name, PatternId(0))
}

fn steps_in(d: &Driver, name: &str, pattern: PatternId) -> Vec<(usize, Step)> {
    let project = d.app.session().project();
    let track = project.tracks()[d.track(name)].seq;
    let sequence = project.sequence(track, pattern).expect("a sequence");
    let steps = sequence.steps.iter().enumerate();
    steps.filter_map(|(n, s)| Some((n, s.clone()?))).collect()
}

fn places(d: &Driver, name: &str) -> Vec<usize> {
    steps(d, name).iter().map(|s| s.0).collect()
}

#[test]
fn pattern_a3_keys_and_an_arpeggio_are_recorded_in_one_undo() {
    let mut d = Driver::with(empty(), vec2(1440.0, 900.0));
    d.focus_track("Bass");
    d.tap(Text::ChromaticPads.name());
    let before = d.app.session().project().to_json();
    let pads = d.pads();
    let (low, high) = (pads[12], pads[13]);
    d.tap(Text::Record.name());
    d.tap(Text::Play.name());
    // Played while it counts in: only heard.
    d.fingers(&[(1, Phase::Down, low)]);
    play(&mut d, 2);
    d.fingers(&[(1, Phase::Up, low)]);
    play(&mut d, 14);
    assert!(d.playing());
    play(&mut d, 4);
    d.fingers(&[(1, Phase::Down, low), (2, Phase::Down, high)]);
    play(&mut d, 2);
    d.fingers(&[(1, Phase::Up, low), (2, Phase::Up, high)]);
    play(&mut d, 1);
    let written = steps(&d, "Bass");
    let [(4, chord)] = written.as_slice() else {
        panic!("{written:?}");
    };
    assert_eq!(chord.chord, [1], "a semitone apart");
    assert!((chord.length.expect("held") - 2.0).abs() < 0.1, "{chord:?}");

    d.tap("Arp UP 1/16");
    play(&mut d, 1);
    d.fingers(&[(1, Phase::Down, low), (2, Phase::Down, high)]);
    play(&mut d, 4);
    // Out with the keys still down.
    d.tap(Text::Record.name());
    play(&mut d, 4);
    assert!(!d.app.session().transport().recording() && d.playing());
    let written = steps(&d, "Bass");
    let arp: Vec<_> = written[1..]
        .iter()
        .map(|(n, s)| (*n, s.hits.len()))
        .collect();
    assert_eq!(arp[1..], [(9, 1), (10, 1), (11, 1)], "{written:?}");
    d.fingers(&[(1, Phase::Up, low), (2, Phase::Up, high)]);
    play(&mut d, 1);
    assert_eq!(steps(&d, "Bass"), written, "nothing after the end");

    d.key("KeyZ", Modifiers::COMMAND);
    assert_eq!(d.app.session().project().to_json(), before);
    assert!(!d.can_undo(), "the take was one step");
}

/// Only the selected track is written, one drum of the kit apart from the
/// others; the take follows the selection and a new graph.
#[test]
fn pattern_a3_the_take_follows_the_selected_track() {
    let mut d = Driver::with(empty(), vec2(1440.0, 900.0));
    d.focus_track("Kick");
    d.tap("Track pad play mode");
    d.frame(Vec::new());
    let before = d.app.session().project().to_json();
    let (kick, snare) = (d.centre("Kick"), d.centre("Snare"));
    let hit = |d: &mut Driver, at| {
        d.fingers(&[(1, Phase::Down, at)]);
        play(d, 1);
        d.fingers(&[(1, Phase::Up, at)]);
        play(d, 1);
    };
    roll(&mut d);
    hit(&mut d, kick);
    hit(&mut d, snare);
    assert_eq!(places(&d, "Kick"), [0]);
    assert!(places(&d, "Snare").is_empty(), "not the selected one");
    let loads = d.loads;
    d.app.resync();
    d.frame(Vec::new());
    assert_eq!(d.loads, loads + 1);
    hit(&mut d, kick);
    assert_eq!(places(&d, "Kick"), [0, 4]);
    d.tap("Track pad play mode");
    d.focus_track("Snare");
    d.tap("Track pad play mode");
    play(&mut d, 2);
    hit(&mut d, snare);
    hit(&mut d, kick);
    assert_eq!(places(&d, "Snare"), [8]);
    assert_eq!(places(&d, "Kick"), [0, 4]);
    assert_eq!(
        steps(&d, "Snare")[0].1.length,
        None,
        "a drum keeps its gate"
    );
    d.tap(Text::Stop.name());
    play(&mut d, 4);
    // A take is one track's, and ends with the graph it was played on.
    for kicks in [&[0, 4][..], &[0], &[]] {
        d.key("KeyZ", Modifiers::COMMAND);
        assert_eq!(places(&d, "Kick"), kicks);
        assert!(places(&d, "Snare").is_empty());
    }
    assert_eq!(d.app.session().project().to_json(), before);
}

/// An engine that lost what it listened to, as a new one has, is asked
/// again.
#[test]
fn pattern_a3_a_new_engine_is_asked_to_listen_again() {
    let mut d = Driver::with(empty(), vec2(1440.0, 900.0));
    d.focus_track("Kick");
    d.tap("Track pad play mode");
    d.frame(Vec::new());
    let kick = d.centre("Kick");
    roll(&mut d);
    d.engine.hear(None);
    play(&mut d, 4);
    d.fingers(&[(1, Phase::Down, kick)]);
    play(&mut d, 1);
    d.fingers(&[(1, Phase::Up, kick)]);
    play(&mut d, 1);
    assert_eq!(places(&d, "Kick"), [4]);
}

/// Where recording stands.
#[derive(Clone, Copy, Debug, PartialEq)]
enum Now {
    Stopped,
    Playing,
    Armed,
    Counting,
    Recording,
    /// The tape runs down, the record key lit or not.
    Stopping(bool),
}

impl Now {
    fn of(d: &Driver) -> Self {
        let transport = d.app.session().transport();
        match (transport.state(), transport.armed()) {
            (State::CountingIn, _) => Self::Counting,
            (State::Playing, true) => Self::Recording,
            (State::Playing, false) => Self::Playing,
            (State::TapeStopping { .. }, armed) => Self::Stopping(armed),
            (_, true) => Self::Armed,
            (_, false) => Self::Stopped,
        }
    }
}

/// What can happen to it.
#[derive(Clone, Copy, Debug, PartialEq)]
enum Does {
    Record,
    Play,
    Stop,
    Track,
    Pattern,
    Blur,
    Graph,
}

/// The states the table starts from; the last two hold a key down.
#[derive(Clone, Copy, Debug, PartialEq)]
enum From {
    Stopped,
    Armed,
    Counting,
    Recording,
    Held,
    Stopping,
}

/// The written table (C8): from each state, what each input leads to, and
/// how many takes there are once a note was played, one held if it could
/// be, the input came and another note followed.
#[test]
fn perform_record_button_every_state_meets_every_input() {
    use Does::*;
    #[rustfmt::skip]
    type Row = (From, [(Does, Now, usize); 7]);
    let table: &[Row] = &[
        (
            From::Stopped,
            [
                (Record, Now::Armed, 0),
                (Play, Now::Playing, 0),
                (Stop, Now::Stopped, 0),
                (Track, Now::Stopped, 0),
                (Pattern, Now::Stopped, 0),
                (Blur, Now::Stopped, 0),
                (Graph, Now::Stopped, 0),
            ],
        ),
        (
            From::Armed,
            [
                (Record, Now::Stopped, 0),
                (Play, Now::Counting, 1),
                (Stop, Now::Armed, 0),
                (Track, Now::Armed, 0),
                (Pattern, Now::Armed, 0),
                (Blur, Now::Armed, 0),
                (Graph, Now::Armed, 0),
            ],
        ),
        (
            From::Counting,
            [
                (Record, Now::Counting, 0),
                (Play, Now::Armed, 0),
                (Stop, Now::Armed, 0),
                (Track, Now::Counting, 1),
                (Pattern, Now::Counting, 1),
                (Blur, Now::Counting, 1),
                (Graph, Now::Counting, 1),
            ],
        ),
        (
            From::Recording,
            [
                (Record, Now::Playing, 1),
                (Play, Now::Armed, 1),
                (Stop, Now::Stopping(true), 1),
                (Track, Now::Recording, 2),
                (Pattern, Now::Recording, 2),
                (Blur, Now::Recording, 2),
                (Graph, Now::Recording, 2),
            ],
        ),
        (
            From::Held,
            [
                (Record, Now::Playing, 1),
                (Play, Now::Armed, 1),
                (Stop, Now::Stopping(true), 1),
                (Track, Now::Recording, 2),
                (Pattern, Now::Recording, 2),
                (Blur, Now::Recording, 2),
                (Graph, Now::Recording, 2),
            ],
        ),
        (
            From::Stopping,
            [
                (Record, Now::Stopping(false), 1),
                (Play, Now::Counting, 2),
                (Stop, Now::Armed, 1),
                (Track, Now::Stopping(true), 1),
                (Pattern, Now::Stopping(true), 1),
                (Blur, Now::Stopping(true), 1),
                (Graph, Now::Stopping(true), 1),
            ],
        ),
    ];
    // Old notes under everything that will be played.
    let mut project = empty();
    let bass = project.tracks().iter().find(|t| t.name == "Bass").unwrap();
    let old = Step {
        note: Some(12),
        ..bass.default_step()
    };
    let mut steps = confu_song::Sequence::default().steps;
    steps[..16].fill(Some(old));
    let add = Command::AddPattern {
        pattern: PatternId(1),
        name: "P2".into(),
        copy: None,
        at: 1,
    };
    let fill = Command::SetSteps {
        track: bass.seq,
        pattern: PatternId(0),
        steps,
    };
    for command in [add, fill] {
        command.apply(&mut project).expect("applied");
    }
    std::thread::scope(|scope| {
        for (from, row) in table {
            let project = &project;
            scope.spawn(move || {
                for (does, then, takes) in row {
                    meets(project.clone(), *from, *does, (*then, *takes));
                }
            });
        }
    });
}

fn meets(project: Project, from: From, does: Does, (then, takes): (Now, usize)) {
    let case = format!("{from:?}, {does:?}");
    let mut d = Driver::with(project, vec2(1440.0, 900.0));
    d.focus_track("Bass");
    d.tap(Text::ChromaticPads.name());
    let before = d.app.session().project().to_json();
    let pads = d.pads();
    let (low, high) = (pads[12], pads[13]);
    let strike = |d: &mut Driver, at| {
        d.fingers(&[(1, Phase::Down, at)]);
        play(d, 1);
        d.fingers(&[(1, Phase::Up, at)]);
    };
    if from != From::Stopped {
        d.tap(Text::Record.name());
    }
    if !matches!(from, From::Stopped | From::Armed) {
        d.tap(Text::Play.name());
        play(&mut d, 2);
    }
    let held = matches!(from, From::Held | From::Stopping);
    if held || from == From::Recording {
        play(&mut d, 15);
        strike(&mut d, low);
        play(&mut d, 2);
    }
    // Down on step 4, for three steps so far.
    if held {
        d.fingers(&[(1, Phase::Down, low)]);
        play(&mut d, 3);
    }
    if from == From::Stopping {
        d.tap(Text::Stop.name());
    }
    match does {
        Does::Record => d.tap(Text::Record.name()),
        Does::Play if d.playing() || Now::of(&d) == Now::Counting => d.tap("Pause"),
        Does::Play => d.tap(Text::Play.name()),
        Does::Stop => d.tap(Text::Stop.name()),
        Does::Track => d.focus_track("Lead"),
        Does::Pattern => d.key("BracketRight", Modifiers::NONE),
        Does::Blur => d.frame(vec![Event::WindowFocused(false)]),
        Does::Graph => d.app.resync(),
    }
    d.frame(Vec::new());
    assert_eq!(Now::of(&d), then, "{case}");
    play(&mut d, 2);
    if held {
        d.fingers(&[(1, Phase::Up, low)]);
    }
    play(&mut d, 16);
    strike(&mut d, high);
    play(&mut d, 2);
    if d.app.session().transport().armed() {
        d.tap(Text::Record.name());
    }
    play(&mut d, 1);
    while d.app.session().transport().state() != State::Stopped {
        d.tap(Text::Stop.name());
        play(&mut d, 1);
    }

    // No note is stuck, and none doubled.
    let written = d.app.session().project();
    let slots = ["Bass", "Lead"].map(|name| {
        let target = written.tracks()[d.track(name)].target;
        confu_song::slot_of(written, target).expect("a slot") as usize
    });
    play(&mut d, 8);
    assert_eq!(slots.map(|slot| d.engine.voices(slot).0), [0, 0], "{case}");
    if held {
        let bass = steps(&d, "Bass");
        let at = |n| bass.iter().find(|s| s.0 == n).map(|s| &s.1);
        assert!([5, 6].iter().all(|&n| at(n).is_none()), "{case}: {bass:?}");
        if does != Does::Graph {
            let kept = at(4).expect("the held key");
            assert_ne!(kept.note, Some(12), "{case}");
            assert!(kept.chord.is_empty() && kept.hits.is_empty(), "{case}");
        }
    }
    let mut undone = 0;
    while d.can_undo() {
        d.key("KeyZ", Modifiers::COMMAND);
        undone += 1;
    }
    assert_eq!(undone, takes, "{case}: undo steps");
    assert_eq!(d.app.session().project().to_json(), before, "{case}");
}

/// In Song mode a take goes into the pattern the song plays, whatever the
/// pads show. A chord of pads is one step's; REPEAT and ARP give every
/// note they made, on its own line. Each is one undo.
#[test]
fn perform_record_pattern_gestures_in_song_mode() {
    let (first, second) = (PatternId(0), PatternId(1));
    let mut project = empty();
    let row = |pattern| confu_song::Row::new(pattern, 1);
    let add = Command::AddPattern {
        pattern: second,
        name: "P2".into(),
        copy: None,
        at: 1,
    };
    let rows = Command::SetRows {
        song: confu_song::SongId(0),
        rows: vec![row(first), row(second), row(first)],
    };
    for command in [add, rows] {
        command.apply(&mut project).expect("applied");
    }
    let [repeat, arp] = ["Repeat 1/16", "Arp UP 1/16"];
    // Each step's hits: when, in steps, and the semitones over the root.
    type Hits = Vec<(usize, Vec<(f64, i32)>)>;
    // Straight, over a song whose odd steps swing a tenth of a step late.
    let lines = |notes: [i32; 3]| -> Hits {
        let steps = [(9, -0.1), (10, 0.0), (11, -0.1)].into_iter().zip(notes);
        steps.map(|((n, at), note)| (n, vec![(at, note)])).collect()
    };
    for (key, both) in [(None, true), (Some(repeat), false), (Some(arp), true)] {
        let mut d = Driver::with(project.clone(), vec2(1440.0, 900.0));
        d.focus_track("Bass");
        d.tap(Text::ShowProject.name());
        d.tap(Text::SongTab.name());
        d.frame(Vec::new());
        d.tap(Text::SongModeOf.name());
        d.tap(Text::ShowSequencer.name());
        d.frame(Vec::new());
        let pads = d.pads();
        d.tap(Text::ChromaticPads.name());
        if let Some(key) = key {
            d.tap(key);
        }
        let before = d.app.session().project().to_json();
        let keys = [(1, pads[12]), (2, pads[13])];
        let keys = &keys[..if both { 2 } else { 1 }];
        let all = |phase| {
            keys.iter()
                .map(|&(id, at)| (id, phase, at))
                .collect::<Vec<_>>()
        };
        roll(&mut d);
        // Through the first row, to the third beat of the second.
        play(&mut d, 16 + 8);
        d.tap(Text::PreviousPattern.name());
        assert_eq!(d.app.session().selection().pattern(), first);
        d.fingers(&all(Phase::Down));
        play(&mut d, 3);
        run(&mut d, 3_000);
        d.fingers(&all(Phase::Up));
        play(&mut d, 1);
        d.tap(Text::Record.name());
        play(&mut d, 1);
        assert!(steps_in(&d, "Bass", first).is_empty(), "{key:?}");
        let written = steps_in(&d, "Bass", second);
        assert_eq!(written[0].0, 8, "{key:?}: {written:?}");
        let chord = if both { &[1][..] } else { &[] };
        let root = written[0].1.note.expect("a note");
        if key.is_none() {
            let [(_, step)] = written.as_slice() else {
                panic!("{written:?}");
            };
            assert_eq!(step.chord, chord);
            assert!((step.length.expect("held") - 3.5).abs() < 0.1, "{step:?}");
        } else {
            let made: Hits = (written[1..].iter())
                .map(|(n, s)| {
                    let low = s.note.expect("a note") - root;
                    let hits = s
                        .hits
                        .iter()
                        .map(|h| ((h.time * 1e3).round() / 1e3, low + h.note));
                    (*n, hits.collect())
                })
                .collect();
            let heard = if both { [0, 1, 0] } else { [0; 3] };
            assert_eq!(made, lines(heard), "{key:?}");
        }
        d.key("KeyZ", Modifiers::COMMAND);
        assert_eq!(d.app.session().project().to_json(), before, "{key:?}");
        assert!(!d.can_undo(), "{key:?}: one undo");
    }
}

/// What was played with nothing recording waits behind a key over the
/// pads: it writes the phrase where it was heard, or from the first step
/// if the song stood, in one undo. A take begun forgets it.
#[test]
fn perform_capture_notes_writes_what_nothing_recorded() {
    let capture = Text::Capture.name();
    let shown = |d: &Driver| {
        d.nodes
            .iter()
            .any(|(_, n)| d.name(n) == Some(capture.into()))
    };
    for playing in [true, false] {
        let mut d = Driver::with(empty(), vec2(1440.0, 900.0));
        d.focus_track("Bass");
        d.tap(Text::ChromaticPads.name());
        let before = d.app.session().project().to_json();
        let pads = d.pads();
        if playing {
            d.tap(Text::Play.name());
        }
        play(&mut d, 6);
        assert!(!shown(&d), "nothing was played");
        for (at, rest) in [(12, 3), (13, 1), (12, 1)] {
            d.fingers(&[(1, Phase::Down, pads[at])]);
            play(&mut d, 1);
            d.fingers(&[(1, Phase::Up, pads[at])]);
            play(&mut d, rest);
        }
        assert_eq!(d.app.session().project().to_json(), before, "only kept");
        assert!(shown(&d));
        // The key, and the keyboard's.
        if playing {
            d.tap(capture);
        } else {
            d.key("KeyC", Modifiers::SHIFT);
        }
        d.frame(Vec::new());
        let written = steps(&d, "Bass");
        let first = if playing { 6 } else { 0 };
        let places = [0, 4, 6].map(|n| first + n);
        assert_eq!(written.iter().map(|s| s.0).collect::<Vec<_>>(), places);
        let notes: Vec<_> = written.iter().map(|s| s.1.note.unwrap()).collect();
        assert_eq!(notes, [notes[0], notes[0] + 1, notes[0]]);
        assert!(!shown(&d), "written once");
        d.key("KeyZ", Modifiers::COMMAND);
        assert_eq!(d.app.session().project().to_json(), before);
        assert!(!d.can_undo());
    }
    let mut d = Driver::with(empty(), vec2(1440.0, 900.0));
    d.focus_track("Kick");
    d.tap("Track pad play mode");
    d.frame(Vec::new());
    let kick = d.centre("Kick");
    d.fingers(&[(1, Phase::Down, kick)]);
    play(&mut d, 1);
    d.fingers(&[(1, Phase::Up, kick)]);
    play(&mut d, 1);
    assert!(shown(&d));
    roll(&mut d);
    play(&mut d, 1);
    d.tap(Text::Record.name());
    play(&mut d, 2);
    assert!(!shown(&d), "recorded since");
}

/// A MIDI keyboard records as hard as it is played. Its held notes end
/// where they are when another track is picked, on the track they play, and
/// when it is pulled out.
#[test]
fn perform_midi_input_records_velocity_releases_held() {
    let port = confu_app::midi::Port {
        input: true,
        port: 0,
        name: "Keys".to_owned(),
    };
    let mut d = Driver::with(empty(), vec2(1440.0, 900.0));
    d.focus_track("Bass");
    d.app.ports(vec![port.clone()]);
    d.frame(Vec::new());
    let before = d.app.session().project().to_json();
    let key = |d: &mut Driver, note: u8, velocity: u8| {
        let status = if velocity > 0 { 0x90 } else { 0x80 };
        let now = d.engine.frame();
        d.engine.receive_midi(0, now, &[status, note, velocity]);
    };
    roll(&mut d);
    for (note, velocity) in [(36, 100), (38, 30)] {
        key(&mut d, note, velocity);
        play(&mut d, 1);
        key(&mut d, note, 0);
        play(&mut d, 1);
    }
    let written = steps(&d, "Bass");
    let [(0, hard), (2, soft)] = written.as_slice() else {
        panic!("{written:?}");
    };
    for (step, velocity) in [(hard, 100.0), (soft, 30.0)] {
        assert!((step.velocity - velocity / 127.0).abs() < 0.01, "{step:?}");
    }

    // Another track is picked with a key down.
    key(&mut d, 40, 100);
    play(&mut d, 2);
    d.focus_track("Lead");
    play(&mut d, 1);
    key(&mut d, 60, 80);
    play(&mut d, 1);
    key(&mut d, 60, 0);
    key(&mut d, 40, 0);
    play(&mut d, 1);
    assert_eq!(places(&d, "Bass"), [0, 2, 4]);
    let held = steps(&d, "Bass")[2].1.length.expect("held");
    assert!((held - 2.0).abs() < 0.3, "to the change: {held}");
    assert_eq!(places(&d, "Lead"), [7], "the next plays the picked one");

    // The device is pulled out with a key down: the page ends its notes.
    let at = places(&d, "Lead").len();
    key(&mut d, 64, 90);
    play(&mut d, 2);
    d.engine.set_midi_input(0, false, None);
    d.app.ports(Vec::new());
    play(&mut d, 1);
    let lead = steps(&d, "Lead");
    assert_eq!(lead.len(), at + 1, "{lead:?}");
    let pulled = lead.iter().find(|(n, _)| *n != 7).expect("the held one");
    let held = pulled.1.length.expect("held");
    assert!((held - 2.0).abs() < 0.1, "to the pull: {held}");
    d.tap(Text::Stop.name());
    // The echo dies away.
    play(&mut d, 64);
    assert!((0..4).all(|_| d.hear(1_500) < 0.001), "nothing hangs");
    d.app.ports(vec![port]);
    d.frame(Vec::new());
    key(&mut d, 60, 100);
    play(&mut d, 1);
    d.focus_track("Bass");
    play(&mut d, 64);
    assert!((0..4).any(|_| d.hear(1_500) > 0.001), "back, it plays on");
    // Let go under another track than its own.
    key(&mut d, 60, 0);
    play(&mut d, 64);
    assert!((0..4).all(|_| d.hear(1_500) < 0.001), "it ends");

    // One undo a track.
    d.key("KeyZ", Modifiers::COMMAND);
    d.key("KeyZ", Modifiers::COMMAND);
    assert_eq!(d.app.session().project().to_json(), before);
}
