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
    let project = d.app.session().project();
    let track = project.tracks()[d.track(name)].seq;
    let sequence = project.sequence(track, PatternId(0)).expect("a sequence");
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
    d.key("KeyZ", Modifiers::COMMAND);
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
