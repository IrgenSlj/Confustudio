//! What a section of the song has of its own, at the device (A5): the knobs
//! go with what plays there, and PROJECT gives a track its own pattern.

use super::moves::{beat, plays, song, step, until};
use super::*;
use confu_song::automation::{Knot, Then};
use confu_song::{BlockId, Row, SongId, Span};

const P1: PatternId = PatternId(0);
const P2: PatternId = PatternId(1);

fn draw(project: &mut Project, block: BlockId, param: &str, over: Span, points: &[(f64, f64)]) {
    let p = project.drawable(block, param).expect("a control");
    let knot = |&(at, share): &(f64, f64)| {
        let value = p.from_normalized(share as f32).into();
        let then = if share < 0.0 {
            Then::Rest
        } else {
            Then::Line { value, bend: 0.0 }
        };
        Knot { at, then }
    };
    let set = Command::SetCurve {
        block,
        param: param.into(),
        over,
        points: Some(points.iter().map(knot).collect()),
    };
    set.apply(project).expect("a curve");
}

/// Three bars: the first pattern, where the bass and the track whose loop
/// the mix's curves run over play the second; the
/// second, with a curve on the cutoff over half of it; and the second, where
/// they play the first. The cutoff and the delay's return stand at 0.3
/// in the first pattern and at 0.6 in the second.
fn sections() -> (Project, BlockId, BlockId) {
    let mut project = song(Vec::new());
    let bass = (project.tracks().iter().find(|t| t.name == "Bass")).expect("a bass");
    let (seq, bass) = (bass.seq, bass.target);
    let master = project.topology().bus;
    let add = Command::AddPattern {
        pattern: P2,
        name: "A02".into(),
        copy: Some(P1),
        at: 1,
    };
    add.apply(&mut project).expect("a pattern");
    let mut rows = vec![Row::new(P1, 1), Row::new(P2, 1), Row::new(P2, 1)];
    let clock = project.pattern(P1).and_then(|p| p.clock());
    for track in [seq, clock.expect("a track")] {
        rows[0].tracks.insert(track, P2);
        rows[2].tracks.insert(track, P1);
    }
    let rows = Command::SetRows {
        song: SongId(0),
        rows,
    };
    rows.apply(&mut project).expect("three rows");
    for (block, param) in [(bass, "cutoff"), (master, "return_a")] {
        draw(&mut project, block, param, P1.into(), &[(0.0, 0.3)]);
        draw(&mut project, block, param, P2.into(), &[(0.0, 0.6)]);
    }
    let over = Span::Section {
        song: SongId(0),
        row: 1,
    };
    draw(
        &mut project,
        bass,
        "cutoff",
        over,
        &[(0.0, 0.45), (7.9, 0.85), (8.0, -1.0)],
    );
    (project, bass, master)
}

/// The song in song mode, playing from its start.
fn open() -> Driver {
    let (project, ..) = sections();
    let mut d = Driver::with(project, vec2(1440.0, 900.0));
    d.focus_track("Bass");
    d.tap(Text::ShowProject.name());
    d.frame(Vec::new());
    d.tap(Text::SongModeOf.name());
    d.frame(Vec::new());
    d.tap(Text::ShowProject.name());
    d.frame(Vec::new());
    d.tap(Text::Play.name());
    beat(&mut d, None);
    d
}

/// A finger turns the control called `label` up; `heard` never jumps on the
/// way. Returns where it ends.
fn turn(d: &mut Driver, label: &str, heard: &dyn Fn(&Driver) -> f64) -> f64 {
    let home = d.centre(label);
    let mut was = heard(d);
    beat(d, Some((Phase::Down, home)));
    for n in 1..=12 {
        let at = home - vec2(0.0, 2.5 * f32::from(n as u8));
        beat(d, Some((Phase::Move, at)));
        let now = heard(d);
        assert!((now - was).abs() < 0.1, "{label}: from {was} to {now}");
        was = now;
    }
    beat(d, Some((Phase::Up, home - vec2(0.0, 30.0))));
    beat(d, None);
    heard(d)
}

/// A finger that nudges the cutoff goes on from what is heard, in every
/// section and whatever moves the cutoff there.
#[test]
fn song_section_the_hand_takes_over_from_what_plays_there() {
    for (at, want) in [(8.0, 0.6), (20.0, 0.65), (28.0, 0.6), (40.0, 0.3)] {
        let mut d = open();
        until(&mut d, at);
        let before = plays(&d).expect("a curve on it");
        assert!((before - want).abs() < 0.04, "{at}: {before}, not {want}");
        let says = |d: &Driver| d.node("Cutoff").description().map(str::to_owned);
        assert_eq!(says(&d).as_deref(), Some(Text::CurveMoves.name()), "{at}");
        let after = turn(&mut d, "Cutoff", &|d| plays(d).expect("a value"));
        assert_eq!(says(&d).as_deref(), Some(Text::CurveWaits.name()), "{at}");
        // It has it in the sections that follow too, till BACK.
        let bar_on = step(&d) + 17.0;
        until(&mut d, bar_on);
        assert!((plays(&d).unwrap() - after).abs() < 1e-3, "{at}: it stays");
        d.tap(Text::BackToCurves.name());
        beat(&mut d, None);
        assert_eq!(says(&d).as_deref(), Some(Text::CurveMoves.name()), "{at}");
    }
}

/// While a track plays a pattern of its own, what every track shares goes by
/// the section's.
#[test]
fn song_section_the_mix_goes_by_the_sections_pattern() {
    let master = |d: &Driver| {
        let project = d.app.session().project();
        let slot = confu_song::slot_of(project, project.topology().bus);
        let slot = slot.expect("in the engine") as usize;
        let mut pairs = [[0.0; 2]; 8];
        let count = d.engine.modulated(slot, &mut pairs);
        assert_eq!(count, 1);
        let params = d.engine.descriptor(slot).expect("a master").params;
        f64::from(params[pairs[0][0] as usize].to_normalized(pairs[0][1]))
    };
    for (at, want) in [(8.0, 0.3), (24.0, 0.6), (40.0, 0.6)] {
        let mut d = open();
        d.key("KeyE", Modifiers::NONE);
        d.open_returns();
        until(&mut d, at);
        assert!((master(&d) - want).abs() < 1e-3, "{at}: {}", master(&d));
        let after = turn(
            &mut d,
            &Text::Level.with(Text::ReturnOf.with("Delay")),
            &master,
        );
        assert_ne!(after, want, "{at}");
    }
}

/// PROJECT: a row's tracks take the pattern picked in the bank, and the
/// row's again, one undo step each.
#[test]
fn song_section_a_track_takes_its_own_pattern_on_the_project_page() {
    let (project, ..) = sections();
    let mut d = Driver::with(project, vec2(1024.0, 768.0));
    d.tap(Text::ShowProject.name());
    d.frame(Vec::new());
    assert!(!d.shows(Text::RowTracks.name()), "only a row has them");
    d.tap(&Text::SongRow.with("2 A02, 1 bar"));
    d.frame(Vec::new());
    d.tap(Text::RowTracks.name());
    d.frame(Vec::new());
    let own = |d: &Driver| {
        let project = d.app.session().project();
        project.song(SongId(0)).expect("a song").rows[1]
            .tracks
            .clone()
    };
    let seq = |d: &Driver, name: &str| d.app.session().project().tracks()[d.track(name)].seq;
    let kick = seq(&d, "Kick");
    // The first pattern is picked in the bank.
    d.tap(&Text::TrackInRow.with("Kick A02"));
    d.frame(Vec::new());
    assert_eq!(own(&d), [(kick, P1)].into());
    assert!(d.shows(&Text::TrackInRow.with("Kick A01")));
    d.key("KeyZ", Modifiers::COMMAND);
    assert!(own(&d).is_empty(), "one undo step");
    d.tap(&Text::TrackInRow.with("Kick A02"));
    d.frame(Vec::new());
    d.tap(Text::RowTracks.name());
    d.frame(Vec::new());
    assert!(
        d.shows(&Text::SongRow.with("2 A02, 1 bar, Kick A01")),
        "its row says so"
    );
    d.tap(Text::RowTracks.name());
    d.frame(Vec::new());
    d.tap(&Text::TrackInRow.with("Kick A01"));
    d.frame(Vec::new());
    assert!(own(&d).is_empty(), "the row's again");
    d.tap(Text::Done.name());
    d.frame(Vec::new());
    assert!(!d.shows(&Text::TrackInRow.with("Kick A02")));
}
