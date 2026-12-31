//! studio.play-through: one musician's whole way through a song in 7/8.
//! They record a late hit, change only the second time it comes, listen,
//! ride a knob, clear, take each back, save, open it again and bounce it.
//! What sounds is held to the same frames all the way. The browser's journey
//! (`crates/confu-web/js/test/through.js`) does the same from the song this
//! one begins with, and is held to the song and the hits it ends with.

use super::lanes::Lane;
use super::moves::{beat, plays, song, until};
use super::saving::reopened;
use super::tape::run;
use super::*;
use confu_render::Mixdown;
use confu_song::automation::Breakpoint;
use confu_song::{Cue, compile};

/// At 120 BPM and 48 kHz.
const SIXTEENTH: usize = 6_000;
/// Seven eighths.
const BAR: usize = 14 * SIXTEENTH;
/// The step added to the second bar alone, an odd one, which the factory
/// song swings a tenth of a step late.
const ADDED: usize = 11;
const SWING: usize = SIXTEENTH / 10;
/// Where the pattern's curve holds the bass's cutoff, of its range.
const DRAWN: f64 = 0.3;

const A01: PatternId = PatternId(0);
const A02: PatternId = PatternId(1);

/// The factory song at 120 BPM, a tight kick its only sound, and a level
/// curve on the bass's cutoff.
fn quiet() -> Project {
    let mut project = song(vec![Lane {
        param: "cutoff".into(),
        points: vec![Breakpoint {
            at: 0.0,
            value: DRAWN,
            tension: 0.0,
        }],
    }]);
    let kick = project.tracks().iter().find(|t| t.name == "Kick");
    let kick = kick.expect("a kick").target;
    let mut commands = vec![Command::SetParam {
        block: kick,
        id: "kick_decay".into(),
        value: Some(80.0),
    }];
    commands.extend(project.tracks().iter().map(|track| Command::SetSteps {
        track: track.seq,
        pattern: A01,
        steps: Default::default(),
    }));
    for command in commands {
        command.apply(&mut project).expect("it applies");
    }
    project
}

/// Where each hit begins: the first frame over a tenth of the loudest,
/// after a tenth of a second under it.
fn onsets(sound: &[f32]) -> Vec<usize> {
    let loudest = sound.iter().fold(0.0_f32, |p, x| p.max(x.abs()));
    let (mut quiet, mut found) = (usize::MAX, Vec::new());
    for (n, x) in sound.iter().enumerate() {
        if x.abs() <= loudest / 10.0 {
            quiet = quiet.saturating_add(1);
            continue;
        }
        if quiet >= 4_800 {
            found.push(n);
        }
        quiet = 0;
    }
    found
}

fn tap(d: &mut Driver, label: &str) {
    d.tap(label);
    d.frame(Vec::new());
}

/// Plays the kick's key when the song is at sixteenth `at`.
fn hit(d: &mut Driver, at: f64) {
    let kick = d.centre("Kick");
    while d.engine.playhead() / 240.0 < at {
        run(d, SIXTEENTH / 8);
    }
    d.fingers(&[(1, Phase::Down, kick)]);
    run(d, 1_500);
    d.fingers(&[(1, Phase::Up, kick)]);
    run(d, 1_500);
}

/// The kick's steps that are on in `pattern`.
fn steps(d: &Driver, pattern: PatternId) -> Vec<usize> {
    let project = d.app.session().project();
    let kick = project.tracks()[d.track("Kick")].seq;
    let steps = &project.sequence(kick, pattern).expect("a sequence").steps;
    (0..steps.len()).filter(|&n| steps[n].is_some()).collect()
}

/// Presses Stop and waits for the tape to run down.
fn stop(d: &mut Driver) {
    tap(d, Text::Stop.name());
    for _ in 0..16 {
        let stopped = d.app.session().transport().state() == State::Stopped;
        run(d, SIXTEENTH);
        if stopped {
            // The tape has faded out of the way too.
            return;
        }
    }
    panic!("it plays on");
}

/// Plays the song's two bars from the start as the speakers get them.
fn listen(d: &mut Driver) -> Vec<usize> {
    tap(d, Text::Play.name());
    d.tape = Some(Vec::new());
    for _ in 0..28 {
        run(d, SIXTEENTH);
    }
    let sound = d.tape.take().expect("a tape");
    stop(d);
    onsets(&sound)
}

/// The song as an export gives it, its left side.
fn render(project: &Project) -> Vec<f32> {
    let cue = Cue::arrangement(project);
    let patch = compile(project, cue).to_json();
    let patch = Patch::from_json(&patch, &confu_modules::MODULES).expect("a patch");
    let frames = (cue.seconds(project) * 48_000.0).round() as usize;
    assert_eq!(frames, 2 * BAR, "two bars of seven eighths");
    let mut mix = Mixdown::new(&patch, 48_000, frames, 0);
    let (mut left, mut right) = (vec![0.0; frames], vec![0.0; frames]);
    assert_eq!(mix.next(&mut left, &mut right), frames);
    left
}

/// A take in which a hand turns the bass's cutoff up in the second bar.
fn ride(d: &mut Driver) {
    d.focus_track("Bass");
    d.frame(Vec::new());
    d.tap(Text::Record.name());
    d.tap(Text::Play.name());
    run(d, BAR - 1_500);
    run(d, 3_000);
    until(d, 16.0);
    let home = d.centre("Cutoff");
    beat(d, Some((Phase::Down, home)));
    for n in 1..=40_u8 {
        beat(d, Some((Phase::Move, home - vec2(0.0, 2.0 * f32::from(n)))));
    }
    beat(d, Some((Phase::Up, home - vec2(0.0, 80.0))));
    stop(d);
    tap(d, Text::Record.name());
}

/// The cutoff the engine plays in the middle of each bar.
fn cutoffs(d: &mut Driver) -> [f64; 2] {
    tap(d, Text::Play.name());
    let heard = [7.0, 25.0].map(|at| {
        until(d, at);
        plays(d).expect("a curve on it")
    });
    stop(d);
    heard
}

/// Both bars live and as a bounce: the hits are at `want`, which the live
/// ones reach the program latency later. The tenth of a millisecond is how
/// far one hit's first swing differs from another's.
fn sounds(d: &mut Driver, want: &[usize]) {
    let late = d.engine.latency();
    let live = listen(d);
    let bounced = onsets(&render(d.app.session().project()));
    for (name, heard, late) in [("live", live, late), ("bounced", bounced, 0)] {
        let near = |(at, want): (&usize, &usize)| at.abs_diff(want + late) <= 4;
        assert!(
            heard.len() == want.len() && heard.iter().zip(want).all(near),
            "{name}: {heard:?}, not {want:?} and {late}"
        );
    }
}

/// The journey's file holds the song this way `begins` with, the one it
/// `ends` with, and the hits of each listening. After a change to any:
/// `CONFU_BLESS=1 cargo test -p confu-app --test app studio_play_through`.
fn shared(begins: &Project, ends: &Project, hits: [(&str, &[usize]); 3]) {
    let mut text = format!(
        "{{\n\"begins\": {},\n\"ends\": {}",
        begins.to_json(),
        ends.to_json()
    );
    for (name, hits) in hits {
        text += &format!(",\n\"{name}\": {hits:?}");
    }
    text += "\n}\n";
    let path = concat!(
        env!("CARGO_MANIFEST_DIR"),
        "/../../tests/project/play-through.json"
    );
    if std::env::var_os("CONFU_BLESS").is_some() {
        std::fs::write(path, &text).expect("it writes");
    }
    let kept = std::fs::read_to_string(path).unwrap_or_default();
    assert!(kept == text, "the browser's journey has another song");
}

/// Takes the copy in hand: the pads stand where the song was stopped.
fn copy(d: &mut Driver) {
    if d.app.session().selection().pattern() != A02 {
        tap(d, Text::NextPattern.name());
    }
    assert_eq!(d.app.session().selection().pattern(), A02);
}

#[test]
fn studio_play_through_a_song_in_seven_eight_from_the_take_to_the_bounce() {
    let mut d = Driver::with(quiet(), vec2(1440.0, 900.0));
    let undo = |d: &mut Driver| d.key("KeyZ", Modifiers::COMMAND);
    let now = |d: &Driver| d.app.session().project().clone();
    // The page stores the song from its first edit.
    d.app.keep(false);
    tap(&mut d, Text::ShowProject.name());
    tap(&mut d, Text::FileTab.name());
    d.sign("4/4", "7/8");
    tap(&mut d, Text::ShowSequencer.name());
    d.focus_track("Kick");
    d.focus_on(Text::StepShorter.name());
    for _ in 0..2 {
        d.key("Enter", Modifiers::SHIFT);
    }
    assert!(d.lengths().iter().all(|&length| length == 14));

    // A bar of seven eighths counts in. The first hit is a little late and
    // lands on its step; the second so late that it is the next bar's first.
    tap(&mut d, "Track pad play mode");
    d.tap(Text::Record.name());
    d.tap(Text::Play.name());
    run(&mut d, BAR - 1_500);
    assert!(d.engine.counting_in(), "a bar is seven eighths");
    run(&mut d, 3_000);
    assert!(!d.engine.counting_in());
    let from = 14.0 * (d.engine.playhead() / 240.0 / 14.0).floor();
    hit(&mut d, from + 4.3);
    hit(&mut d, from + 13.7);
    stop(&mut d);
    // Stop leaves it armed for another take.
    tap(&mut d, Text::Record.name());
    tap(&mut d, "Track pad play mode");
    assert_eq!(steps(&d, A01), [0, 4]);

    // The song plays the bar twice, and the kick a copy the second time.
    tap(&mut d, Text::ShowProject.name());
    tap(&mut d, Text::PatternsTab.name());
    for _ in 0..2 {
        tap(&mut d, &Text::AddRow.with("A01"));
    }
    tap(&mut d, "Copy: A01 P1");
    tap(&mut d, Text::SongTab.name());
    tap(&mut d, &Text::SongRow.with("2 A01, 1 bar"));
    tap(&mut d, Text::RowTracks.name());
    tap(&mut d, &Text::TrackInRow.with("Kick A01"));
    tap(&mut d, Text::SongModeOf.name());
    tap(&mut d, Text::ShowSequencer.name());
    let twice = [0, 4, 14, 18].map(|n| n * SIXTEENTH);
    sounds(&mut d, &twice);

    // One hit more, in the copy: only the second bar has it.
    copy(&mut d);
    let before = now(&d);
    d.tap_at(d.pad(ADDED));
    assert_eq!(
        (steps(&d, A01), steps(&d, A02)),
        (vec![0, 4], vec![0, 4, ADDED])
    );
    let changed = [&twice[..], &[25 * SIXTEENTH + SWING]].concat();
    sounds(&mut d, &changed);
    undo(&mut d);
    assert_eq!(now(&d), before);
    sounds(&mut d, &twice);
    d.key("KeyZ", Modifiers::COMMAND | Modifiers::SHIFT);
    let after = now(&d);
    let heard: [(&str, &[usize]); 3] = [
        ("twice", &twice),
        ("changed", &changed),
        ("cleared", &twice[..2]),
    ];
    shared(&quiet(), &after, heard);

    // Clear empties the pattern in view, of every track, and no other.
    copy(&mut d);
    tap(&mut d, Text::Clear.name());
    assert_eq!((steps(&d, A01), steps(&d, A02)), (vec![0, 4], vec![]));
    sounds(&mut d, &twice[..2]);
    undo(&mut d);
    assert_eq!(now(&d), after);

    // The bass's cutoff has a curve in the pattern. A hand on it in the
    // second bar writes the section's, which wins there and nowhere else.
    ride(&mut d);
    let ridden = now(&d);
    assert_eq!(
        ridden.patterns(),
        after.patterns(),
        "the pattern keeps its own"
    );
    let [first, second] = cutoffs(&mut d);
    assert!(
        (first - DRAWN).abs() < 0.03 && second > DRAWN + 0.2,
        "{first} and {second}"
    );

    // Saved and opened again it is the same song, with its undo, and gives
    // the same bounce to the bit.
    let bounced = render(&ridden);
    d.idle(500.0);
    d.app = reopened(&d);
    d.frame(Vec::new());
    assert_eq!(now(&d), ridden);
    let file = Project::from_json(&ridden.to_json()).expect("a song");
    for project in [now(&d), file] {
        let again = render(&project);
        assert!(
            again
                .iter()
                .zip(&bounced)
                .all(|(a, b)| a.to_bits() == b.to_bits())
        );
    }
    undo(&mut d);
    assert_eq!(now(&d), after, "the take is still one undo step");
}
