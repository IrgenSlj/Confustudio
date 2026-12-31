//! What a section of the song has of its own, at the device (A5): the knobs
//! go with what plays there, and PROJECT gives a track its own pattern.

use super::moves::{beat, plays, roll, song, step, until};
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
        points: Some(points.iter().map(knot).collect::<Vec<_>>().into()),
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
    d.tap(Text::SongTab.name());
    d.frame(Vec::new());
    d.tap(Text::SongModeOf.name());
    d.frame(Vec::new());
    d.tap(Text::ShowSequencer.name());
    d.frame(Vec::new());
    d.tap(Text::Play.name());
    beat(&mut d, None);
    d
}

/// While the song plays, the name at the top, the pads and the pattern go
/// from section to section with it, as the track in focus plays them. They
/// never turn under a finger, and what the player edits or picks stays until
/// the song is back there.
#[test]
fn song_follow_the_console_goes_along_with_the_song() {
    let hand = |d: &Driver| d.app.session().selection().pattern();
    let mut d = open();
    for (at, want) in [(4.0, P2), (20.0, P2), (36.0, P1), (52.0, P2)] {
        until(&mut d, at);
        assert_eq!(hand(&d), want, "{at}");
        assert!(d.playing_pad().is_some(), "{at}: the pads show what plays");
        assert!(d.app.session().cue().song_mode);
    }

    // The bass plays the first pattern from step 80 to 96.
    until(&mut d, 78.0);
    let fader = d.centre("Cutoff");
    beat(&mut d, Some((Phase::Down, fader)));
    until(&mut d, 84.0);
    assert_eq!(hand(&d), P2, "never under a finger");
    beat(&mut d, Some((Phase::Up, fader)));
    beat(&mut d, None);
    assert_eq!(hand(&d), P1, "it caught up");

    until(&mut d, 116.0);
    assert_eq!(hand(&d), P2);
    d.tap(&Text::Pad.with(3));
    until(&mut d, 132.0);
    assert_eq!(hand(&d), P2, "edited, it stays");
    assert!(d.playing_pad().is_none(), "the song is elsewhere");
    until(&mut d, 180.0);
    assert_eq!(hand(&d), P1, "the song was back, and went on with it");

    until(&mut d, 196.0);
    assert_eq!(hand(&d), P2);
    d.tap(Text::PreviousPattern.name());
    until(&mut d, 212.0);
    assert_eq!(hand(&d), P1, "picked, it stays");
    assert!(d.app.session().cue().song_mode, "the song plays on");
    until(&mut d, 244.0);
    assert_eq!(hand(&d), P2, "and goes along again");
}

/// Leaving the song from PROJECT repeats what is heard, as LOOP does.
#[test]
fn song_follow_play_song_let_go_repeats_what_is_heard() {
    let mut d = open();
    until(&mut d, 20.0);
    d.tap(Text::ShowProject.name());
    d.frame(Vec::new());
    d.tap(Text::SongModeOf.name());
    d.frame(Vec::new());
    let cue = d.app.session().cue();
    assert_eq!((cue.song_mode, cue.pattern), (false, P2));
    assert_eq!(d.app.session().selection().pattern(), P2);
}

/// The key at the left edge loops the section that is heard, not the one
/// that was in hand, and then lets the song go on.
#[test]
fn song_loop_repeats_what_is_heard_and_song_goes_on() {
    let mut d = open();
    let on = |d: &Driver| d.node(Text::LoopPattern.name()).toggled() == Some(Toggled::True);
    assert!(!on(&d), "the song plays");
    until(&mut d, 20.0);
    assert_eq!(d.app.session().selection().pattern(), P2, "in hand");
    d.tap(Text::LoopPattern.name());
    d.frame(Vec::new());
    assert!(on(&d));
    let cue = d.app.session().cue();
    assert_eq!((cue.song_mode, cue.pattern), (false, P2));
    assert_eq!(d.app.session().selection().pattern(), P2, "on the pads");
    d.tap(Text::LoopPattern.name());
    d.frame(Vec::new());
    assert!(!on(&d) && d.app.session().cue().song_mode);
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
    assert!(!d.shows(Text::RowTracks.name()), "only a section has them");
    d.tap(Text::SongTab.name());
    d.frame(Vec::new());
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
    d.tap(Text::SongTab.name());
    d.frame(Vec::new());
    assert!(!d.shows(&Text::TrackInRow.with("Kick A02")));
}

/// The song in song mode, a take on, with the bass in hand.
fn take() -> Driver {
    let (project, ..) = sections();
    let mut d = Driver::with(project, vec2(1440.0, 900.0));
    d.tap(Text::ShowProject.name());
    d.tap(Text::SongTab.name());
    d.frame(Vec::new());
    d.tap(Text::SongModeOf.name());
    d.frame(Vec::new());
    d.tap(Text::ShowSequencer.name());
    d.frame(Vec::new());
    roll(&mut d);
    d
}

/// A finger turns `label` up from sixteenth `from` till `to`. Returns what
/// `heard` said on the way, at its sixteenths as the hand heard them.
fn slide(
    d: &mut Driver,
    label: &str,
    (from, to): (f64, f64),
    heard: &dyn Fn(&Driver) -> f64,
) -> Vec<(f64, f64)> {
    until(d, from);
    let home = d.centre(label);
    beat(d, Some((Phase::Down, home)));
    let mut path = Vec::new();
    let mut up = 0.0;
    while step(d) < to {
        up += 1.5;
        beat(d, Some((Phase::Move, home - vec2(0.0, up))));
        path.push((d.engine.playhead() / 240.0, heard(d)));
    }
    beat(d, Some((Phase::Up, home - vec2(0.0, up))));
    path
}

/// How long the song is, in sixteenths.
const ROUND: f64 = 48.0;

/// While the song plays, a take writes a curve over the section. Where the
/// hand was not, the pattern's curve goes on.
#[test]
fn perform_record_into_the_section_that_plays() {
    let mut d = take();
    let before = d.app.session().project().to_json();
    let patterns = d.app.session().project().patterns().to_vec();
    let path = slide(&mut d, "Cutoff", (4.0, 10.0), &|d| plays(d).expect("it"));
    beat(&mut d, None);
    let project = d.app.session().project();
    let bass = project.tracks()[d.track("Bass")].target;
    let over = |row| Span::Section {
        song: SongId(0),
        row,
    };
    assert!(project.curve(over(0), bass, "cutoff").is_some());
    assert_eq!(project.patterns(), patterns, "the patterns stay");
    let most = path.last().expect("a path").1;
    assert!(most > 0.7, "{most}");
    // The next time round it plays what the hand did, and nothing more.
    until(&mut d, ROUND);
    while step(&d) < ROUND + 16.0 {
        beat(&mut d, None);
        let at = step(&d) - ROUND - 32.0 / 6_000.0;
        let now = plays(&d).expect("a curve on it");
        let near = path
            .iter()
            .min_by(|a, b| (a.0 - at).abs().total_cmp(&(b.0 - at).abs()));
        let want = if (5.0..9.5).contains(&at) {
            near.expect("a path").1
        } else if (0.1..3.5).contains(&at) || (11.0..15.9).contains(&at) {
            0.6
        } else {
            continue;
        };
        assert!((now - want).abs() < 0.03, "{now} for {want} at {at}");
    }
    d.key("KeyR", Modifiers::SHIFT);
    d.key("KeyZ", Modifiers::COMMAND);
    assert_eq!(d.app.session().project().to_json(), before, "one undo step");
}

/// A hand that goes on into the next section leaves a curve in each, with no
/// moment lost between them; where nothing else plays, the control stays as
/// it was left till the section ends, and is the knob's after it.
#[test]
fn perform_record_from_one_section_into_the_next() {
    let mut d = take();
    let label = "Resonance";
    let project = d.app.session().project();
    let bass = project.tracks()[d.track("Bass")].clone();
    let own = project.param(bass.target, "resonance");
    let slot = confu_song::slot_of(project, bass.target).expect("in the engine") as usize;
    let index = (bass.target_descriptor().param_index("resonance")).expect("a control");
    let heard = |d: &Driver| {
        let mut pairs = [[0.0; 2]; 16];
        let count = d.engine.modulated(slot, &mut pairs);
        let pair = pairs[..count].iter().find(|p| p[0] == index as f32);
        let param = &d.engine.descriptor(slot).expect("a module").params[index];
        pair.map(|p| f64::from(param.to_normalized(p[1])))
    };
    let param = &bass.target_descriptor().params[index];
    let rests = own.unwrap_or_else(|| project.parameter_default(bass.target, param));
    let rests = f64::from(param.to_normalized(rests as f32));
    slide(&mut d, label, (10.0, 22.0), &|d| heard(d).unwrap_or(-1.0));
    beat(&mut d, None);
    let left = heard(&d).expect("as it was left");
    let project = d.app.session().project();
    let of = |row| {
        let over = Span::Section {
            song: SongId(0),
            row,
        };
        project
            .curve(over, bass.target, "resonance")
            .map(|drawing| drawing.points.clone())
    };
    let [Some(first), Some(second), None] = [of(0), of(1), of(2)] else {
        panic!("a curve in the two sections: {:?}", [of(0), of(1), of(2)]);
    };
    assert_eq!((first[0].at, first[0].then), (0.0, Then::Rest));
    assert!(
        first
            .last()
            .is_some_and(|k| k.at > 15.9 && k.then != Then::Rest)
    );
    assert!(
        second[0].at == 0.0 && second[0].then != Then::Rest,
        "{second:?}"
    );
    assert_eq!(
        project.param(bass.target, "resonance"),
        own,
        "the knob stays"
    );
    until(&mut d, 31.0);
    assert!((heard(&d).expect("held") - left).abs() < 0.02);
    until(&mut d, 34.0);
    let knob = heard(&d).unwrap_or(rests);
    assert!((knob - rests).abs() < 1e-3, "the knob's again: {knob}");
}

/// A take keeps every knob and fader that is turned: a pedal's, a channel's
/// on the mixer and a return's, whichever track is in hand.
#[test]
fn perform_record_any_control() {
    let mut project = song(Vec::new());
    let find = |project: &Project, name: &str| {
        let mut tracks = project.tracks().iter();
        tracks.find(|t| t.name == name).expect("a track").clone()
    };
    let (bass, kick) = (find(&project, "Bass"), find(&project, "Kick"));
    let pedal = project.fresh_ids().next().expect("an ID");
    let insert = Command::Topology(confu_song::TopologyEdit::InsertBlock {
        chain: confu_song::Chain::Voice(bass.target),
        index: 0,
        block: confu_song::Block::new(pedal, "confu.overdrive"),
    });
    insert.apply(&mut project).expect("a pedal");
    let topology = project.topology();
    let channel = topology.voice(kick.target).expect("a voice").channel + 1;
    let gain = format!("ch{channel}_gain");
    let controls = [
        (
            topology.mixer,
            &*gain,
            Text::Level.with("Kick"),
            "KeyE",
            false,
        ),
        (
            topology.bus,
            "return_a",
            Text::Level.with(Text::ReturnOf.with("Delay")),
            "KeyE",
            true,
        ),
        (pedal, "drive", "Drive".to_owned(), "KeyT", false),
    ];
    for (block, param, label, key, returns) in controls {
        let mut d = Driver::with(project.clone(), vec2(1440.0, 900.0));
        d.focus_track("Bass");
        d.key(key, Modifiers::NONE);
        if returns {
            d.open_returns();
        }
        d.frame(Vec::new());
        roll(&mut d);
        let own = d.app.session().project().param(block, param);
        slide(&mut d, &label, (2.0, 6.0), &|_| 0.0);
        beat(&mut d, None);
        let now = d.app.session().project();
        let curve = now.curve(P1.into(), block, param);
        assert!(
            curve.is_some_and(|c| c.points.len() > 1),
            "{param}: {curve:?}"
        );
        assert_eq!(now.param(block, param), own, "{param}: the knob stays");
        let curves = &now.pattern(P1).expect("it").curves;
        assert_eq!(
            curves.values().map(|c| c.len()).sum::<usize>(),
            1,
            "{param}"
        );
        let said = d.node(&label).description();
        assert_eq!(said, Some(Text::CurveMoves.name()), "{param}");
    }
}
