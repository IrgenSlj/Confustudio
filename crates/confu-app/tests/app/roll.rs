//! The piano roll: where it shows, and what fingers and keys do to its
//! notes.

use super::*;
use confu_sdk::Signature;

fn rect(d: &Driver, label: &str) -> Rect {
    let b = d.node(label).bounds().expect("bounds");
    let k = d.scale();
    Rect::from_min_max(
        pos2(b.x0 as f32 * k, b.y0 as f32 * k),
        pos2(b.x1 as f32 * k, b.y1 as f32 * k),
    )
}

/// The factory song with `steps` alone on a melodic track of `length`
/// steps, its roll on show.
fn roll(length: u32, steps: &[(usize, Step)], signature: Signature) -> Driver {
    let mut session = Session::new(in_a_minor(Project::legacy_factory()));
    let selection = session.selection();
    let track = session.project().tracks().iter();
    let mut track = track.filter(|t| matches!(t.kind, TrackKind::Melodic { .. }));
    let (track, name) = track.next().map(|t| (t.seq, t.name.clone())).expect("one");
    let pattern = selection.pattern();
    let mut all = session
        .project()
        .sequence(track, pattern)
        .unwrap()
        .steps
        .clone();
    all.iter_mut().for_each(|s| *s = None);
    for (at, step) in steps {
        all[*at] = Some(step.clone());
    }
    let song = selection.song();
    for command in [
        Command::SetSignature { song, signature },
        Command::SetLength {
            track,
            pattern,
            length,
        },
        Command::SetSteps {
            track,
            pattern,
            steps: all,
        },
    ] {
        (session.apply(Actor::User, None, command, 0.0)).expect("it applies");
    }
    let mut d = Driver::with(session.project().clone(), vec2(1024.0, 768.0));
    d.focus_track(&name);
    d.tap(Text::ShowRoll.name());
    d.frame(Vec::new());
    d.sent();
    d
}

fn common(steps: &[(usize, Step)]) -> Driver {
    roll(16, steps, Signature::COMMON)
}

/// The names of the notes on show.
fn shown(d: &Driver) -> Vec<String> {
    (d.nodes.iter())
        .filter(|(_, n)| n.role() == Role::Button)
        .filter_map(|(_, n)| d.name(n))
        .filter(|n| n.contains(", step "))
        .collect()
}

/// The middle of `step`'s column in a bar of `steps`, `down` rows from the
/// top.
fn cell(d: &Driver, step: usize, down: usize, steps: usize) -> Pos2 {
    let rows = rect(d, Text::RollNotes.name());
    rows.min
        + vec2(
            rows.width() * (step as f32 + 0.5) / steps as f32,
            rows.height() * (down as f32 + 0.5) / 24.0,
        )
}

fn note(d: &Driver, step: usize) -> i32 {
    d.step_at(step).expect("a note").note.expect("its pitch")
}

#[test]
fn roll_slot_stays_put_and_shows_the_picked_ends_of_midi() {
    let mut d = common(&[(0, Step::on_note(0.8, 0))]);
    let tab = Text::ShowRoll.name();
    let at = rect(&d, tab);
    assert!(d.on(tab));
    let track = d.app.session().selection().track();
    let project = d.app.session().project();
    let drum = project.tracks().iter().find(|t| t.voice().is_some());
    let (drum, melodic) = (
        drum.unwrap().name.clone(),
        (project.tracks().iter().find(|t| Some(t.seq) == track))
            .unwrap()
            .clone(),
    );
    d.focus_track(&drum);
    d.frame(Vec::new());
    assert_eq!(rect(&d, tab), at, "the tab stays in its place");
    assert!(d.on(tab));
    assert!(
        d.shows(&Text::PianoKey.with(&drum)),
        "its keys are the drums"
    );
    d.focus_track(&melodic.name);
    d.frame(Vec::new());
    assert_eq!(rect(&d, tab), at);
    assert_eq!(shown(&d).len(), 1);

    // MIDI's ends, each on a step of its own.
    let TrackKind::Melodic { root, .. } = melodic.kind else {
        unreachable!()
    };
    let low = -60 - (root * 12.0).round() as i32;
    let mut d = common(&[
        (0, Step::on_note(0.8, low)),
        (4, Step::on_note(0.8, low + 127)),
    ]);
    assert!(shown(&d).is_empty(), "it opens between them");
    // Picked on the pads, each end comes into view.
    for (step, own) in [(0, "C-1, step 1"), (4, "G9, step 5")] {
        d.tap(Text::ShowSequencer.name());
        d.frame(Vec::new());
        d.key("Escape", Modifiers::NONE);
        let pad = d.pad(step);
        d.fingers(&[(1, Phase::Down, pad)]);
        d.idle(400.0);
        d.fingers(&[(1, Phase::Up, pad)]);
        assert_eq!(d.picks(), [step]);
        d.tap(tab);
        d.frame(Vec::new());
        assert_eq!(shown(&d), [own]);
        let notes = rect(&d, Text::RollNotes.name());
        assert!(notes.contains_rect(rect(&d, own)));
    }
}

#[test]
fn roll_slot_keeps_its_margins_and_the_time_signature() {
    let seven = Signature::new(7, 8).expect("a signature");
    for (signature, steps) in [(Signature::COMMON, 16), (seven, 14)] {
        let d = roll(steps as u32, &[(2, Step::on_note(0.8, 0))], signature);
        let notes = rect(&d, Text::RollNotes.name());
        let own = shown(&d)[0].clone();
        let left = rect(&d, &own).left();
        let expected = notes.left() + notes.width() * 2.0 / steps as f32;
        assert!((left - expected).abs() < 1.0, "{steps}: {left} {expected}");
        // 4 points from the keys to the octave keys, and to the edges.
        let k = d.scale();
        let (up, down) = (
            rect(&d, Text::RollUp.name()),
            rect(&d, Text::RollDown.name()),
        );
        assert!((notes.right() - up.right()).abs() < 0.5);
        let length = rect(&d, Text::Copy.name());
        assert!(length.bottom() < notes.top());
        let keys: Vec<Rect> = (d.nodes.iter())
            .filter_map(|(_, n)| d.name(n))
            .filter(|n| n.starts_with("Piano ") && n != Text::ShowRoll.name())
            .map(|n| rect(&d, &n))
            .collect();
        assert_eq!(keys.len(), 24);
        let piano = keys.into_iter().reduce(|a, b| a.union(b)).unwrap();
        let gap = (up.left() - piano.right()) / k;
        assert!((4.0..=5.5).contains(&gap), "{gap}");
        assert!((up.top() - piano.top()).abs() < 0.5);
        assert!((down.bottom() - piano.bottom()).abs() < 0.5);
    }
}

#[test]
fn roll_note_length_drags_on_the_last_page_and_undoes_in_one() {
    let mut d = roll(64, &[(50, Step::on_note(0.8, 0))], Signature::COMMON);
    assert!(shown(&d).is_empty(), "bar 1 has none");
    d.tap(&Text::Bar.with(4));
    d.frame(Vec::new());
    assert_eq!(d.bar(), 3);
    let own = shown(&d)[0].clone();
    for label in [
        Text::RollUp.name(),
        Text::RollDown.name(),
        Text::Copy.name(),
    ] {
        let r = rect(&d, label);
        assert!(Rect::from_min_size(Pos2::ZERO, d.window).contains_rect(r));
    }
    let before = d.step_at(50).unwrap();
    let r = rect(&d, &own);
    let column = rect(&d, Text::RollNotes.name()).width() / 16.0;
    let end = pos2(r.right() - 2.0, r.center().y);
    // From the note's end to the middle of the third step after its own.
    let to = r.left() + 3.5 * column;
    d.fingers(&[(7, Phase::Down, end)]);
    for k in 1..=4 {
        let x = end.x + (to - end.x) * k as f32 / 4.0;
        d.fingers(&[(7, Phase::Move, pos2(x, end.y))]);
    }
    d.fingers(&[(7, Phase::Up, pos2(to, end.y))]);
    let after = d.step_at(50).unwrap();
    assert_eq!(after.length, Some(3.5));
    assert_eq!((after.note, after.velocity), (before.note, before.velocity));
    d.key("KeyZ", Modifiers::COMMAND);
    d.frame(Vec::new());
    assert_eq!(d.step_at(50), Some(before));
    assert!(!d.can_undo(), "one step took it all back");
}

#[test]
fn roll_note_touches_write_move_and_take_away() {
    let mut d = common(&[]);
    // A touch writes a note and plays it; a drag draws its length.
    let from = cell(&d, 3, 10, 16);
    d.fingers(&[(1, Phase::Down, from)]);
    let first = note(&d, 3);
    assert!(matches!(d.sent().as_slice(), [(_, true, ..)]));
    let long = cell(&d, 6, 10, 16);
    d.fingers(&[(1, Phase::Move, long)]);
    d.fingers(&[(1, Phase::Up, long)]);
    assert_eq!(d.step_at(3).unwrap().length, Some(3.5));
    assert_eq!(d.picks(), [3]);
    d.key("KeyZ", Modifiers::COMMAND);
    assert!(!d.lit(3) && !d.can_undo(), "written and drawn in one step");

    // A drag on it moves it by steps and by semitones.
    let mut d = common(&[(3, Step::on_note(0.8, 0))]);
    let own = shown(&d)[0].clone();
    let r = rect(&d, &own);
    let at = pos2(r.left() + 6.0, r.center().y);
    let column = rect(&d, Text::RollNotes.name()).width() / 16.0;
    let row = rect(&d, Text::RollNotes.name()).height() / 24.0;
    let to = at + vec2(2.0 * column, -3.0 * row);
    d.fingers(&[(1, Phase::Down, at)]);
    d.fingers(&[(1, Phase::Move, to)]);
    d.fingers(&[(1, Phase::Up, to)]);
    assert!(!d.lit(3));
    assert_eq!(note(&d, 5), 3);
    assert_eq!(d.picks(), [5]);
    d.key("KeyZ", Modifiers::COMMAND);
    assert_eq!(note(&d, 3), 0);
    assert!(!d.can_undo());

    // Two taps at once take it away; one only picks it.
    d.frame(Vec::new());
    d.key("Escape", Modifiers::NONE);
    d.idle(1000.0);
    d.fingers(&[(1, Phase::Down, at)]);
    d.fingers(&[(1, Phase::Up, at)]);
    assert!(d.lit(3));
    d.fingers(&[(1, Phase::Down, at)]);
    d.fingers(&[(1, Phase::Up, at)]);
    assert!(!d.lit(3));
    assert_ne!(first, i32::MIN);
}

#[test]
fn roll_note_fingers_are_each_their_own() {
    let mut d = common(&[]);
    let (a, b) = (cell(&d, 1, 8, 16), cell(&d, 9, 12, 16));
    d.fingers(&[(1, Phase::Down, a), (2, Phase::Down, b)]);
    let (one, two) = (note(&d, 1), note(&d, 9));
    assert_eq!(one - two, 4);
    let row = rect(&d, Text::RollNotes.name()).height() / 24.0;
    let up = b - vec2(0.0, 5.0 * row);
    d.fingers(&[(2, Phase::Move, up)]);
    d.fingers(&[(1, Phase::Up, a)]);
    assert_eq!((note(&d, 1), note(&d, 9)), (one, two + 5));
    d.fingers(&[(2, Phase::Up, up)]);
    d.key("KeyZ", Modifiers::COMMAND);
    assert!(
        !d.lit(1) && !d.lit(9),
        "fingers down together undo together"
    );

    // One called off takes its stroke back.
    d.fingers(&[(3, Phase::Down, a)]);
    assert!(d.lit(1));
    d.fingers(&[(3, Phase::Cancel, a)]);
    assert!(!d.lit(1) && !d.can_undo());
}

#[test]
fn roll_piano_plays_two_fingers_and_its_octaves_turn() {
    let mut d = common(&[]);
    let keys: Vec<Pos2> = (d.nodes.iter())
        .filter_map(|(_, n)| d.name(n))
        .filter(|n| n.starts_with("Piano C") && !n.contains('♯') && !n.contains('#'))
        .map(|n| rect(&d, &n).center_bottom() - vec2(0.0, 8.0))
        .collect();
    assert_eq!(keys.len(), 2);
    d.fingers(&[(1, Phase::Down, keys[0]), (2, Phase::Down, keys[1])]);
    let sent = d.sent();
    let [(_, true, low, _), (_, true, high, _)] = sent.as_slice() else {
        panic!("two notes: {sent:?}")
    };
    assert!((high - low - 1.0).abs() < 1e-6, "an octave apart");
    d.fingers(&[(1, Phase::Up, keys[0]), (2, Phase::Up, keys[1])]);
    assert!(d.sent().iter().all(|n| !n.1));
    assert!(!d.can_undo(), "playing writes nothing");
    d.tap(Text::RollUp.name());
    d.frame(Vec::new());
    d.sent();
    d.fingers(&[(1, Phase::Down, keys[0])]);
    assert!(matches!(d.sent().as_slice(), [(_, true, p, _)] if (p - low - 1.0).abs() < 1e-6));
}

/// By tracks the keys are the tracks' own, as wide as the room for the notes'
/// two octaves and their octave keys leaves them.
#[test]
fn roll_piano_of_the_tracks_fills_the_width() {
    let mut d = Driver::new();
    d.focus_track("Kick");
    d.tap(Text::ShowRoll.name());
    d.frame(Vec::new());
    let notes = rect(&d, Text::RollNotes.name());
    let mut all: Vec<Rect> = (d.nodes.iter())
        .filter_map(|(_, n)| d.name(n).filter(|n| n.starts_with("Piano ")))
        .filter(|n| n != Text::ShowRoll.name())
        .map(|n| rect(&d, &n))
        .collect();
    let tracks = d.app.session().project().tracks();
    let drums = tracks
        .iter()
        .filter(|t| matches!(t.kind, TrackKind::Drum { .. }));
    assert_eq!(all.len(), drums.count(), "a key a drum");
    all.sort_by(|a, b| a.right().total_cmp(&b.right()));
    let end = all.last().expect("keys").right();
    assert!((end - notes.right()).abs() < 12.0, "{end} of {notes:?}");
    assert!(!d.shows(Text::RollUp.name()), "nothing to turn to");
}

#[test]
fn roll_velocity_lane_and_the_keyboard_reach_every_note() {
    let mut d = common(&[(2, Step::on_note(0.5, 0)), (3, Step::on_note(0.5, 0))]);
    let notes = rect(&d, Text::RollNotes.name());
    let k = d.scale();
    let column = notes.width() / 16.0;
    // The lane's top edge is as hard as a step plays, on each it crosses.
    let top = notes.bottom() + (4.0 + 7.0) * k;
    let at = |step: f32, y: f32| pos2(notes.left() + column * (step + 0.5), y);
    d.fingers(&[(1, Phase::Down, at(2.0, top))]);
    d.fingers(&[(1, Phase::Move, at(3.0, top))]);
    d.fingers(&[(1, Phase::Up, at(3.0, top))]);
    let hard = |d: &Driver, n: usize| d.step_at(n).unwrap().velocity;
    assert_eq!((hard(&d, 2), hard(&d, 3)), (1.0, 1.0));
    d.key("KeyZ", Modifiers::COMMAND);
    d.frame(Vec::new());
    assert_eq!((hard(&d, 2), hard(&d, 3)), (0.5, 0.5));

    // The arrows move the focused note, which keeps the focus.
    let own = shown(&d).into_iter().find(|n| n.ends_with("step 4"));
    d.focus_on(&own.unwrap());
    d.key("ArrowUp", Modifiers::NONE);
    d.frame(Vec::new());
    assert_eq!(note(&d, 3), 1);
    d.key("ArrowRight", Modifiers::NONE);
    d.frame(Vec::new());
    assert_eq!(note(&d, 4), 1);
    d.key("ArrowRight", Modifiers::SHIFT);
    d.frame(Vec::new());
    assert!(d.step_at(4).unwrap().length.is_some());
    assert!(d.focused().is_some_and(|n| n.ends_with("step 5")));
}

fn scale(d: &Driver) -> Scale {
    let session = d.app.session();
    session.project().scale(session.selection().song())
}

/// The pads' notes that are on the scale, as they are read out.
fn glowing(d: &Driver) -> Vec<String> {
    let off = Text::OffScale.name();
    (d.nodes.iter())
        .filter(|(_, n)| n.description() != Some(off))
        .filter_map(|(_, n)| d.name(n))
        .filter_map(|n| n.strip_prefix("Play ").map(str::to_owned))
        .filter(|n| n.ends_with(|c: char| c.is_ascii_digit()))
        .collect()
}

#[test]
fn roll_scale_dials_set_the_song_and_every_melodic_tracks_pads_follow() {
    let mut d = common(&[(0, Step::on_note(0.8, 0))]);
    let before = scale(&d);
    assert_eq!((before.key, before.shape), (9, Shape::Minor), "the song's");
    // A push and a drag up turns the key two notes on, in one step.
    d.drag_by(Text::SongKey.name(), vec2(0.0, -28.0 * d.scale() - SLOP));
    d.frame(Vec::new());
    assert_eq!(scale(&d).key, 11);
    d.key("KeyZ", Modifiers::COMMAND);
    assert_eq!(scale(&d), before);
    assert!(!d.can_undo());

    let set = |d: &mut Driver, label: Text, to: f64| {
        d.assist(
            label.name(),
            Action::SetValue,
            Some(ActionData::NumericValue(to)),
        );
        d.frame(Vec::new());
    };
    set(&mut d, Text::SongKey, 2.0);
    set(&mut d, Text::SongScale, 10.0);
    assert_eq!(
        scale(&d),
        Scale {
            key: 2,
            shape: Shape::MajorPentatonic
        }
    );
    let read = d.node(Text::SongScale.name()).value().map(str::to_owned);
    assert_eq!(read.as_deref(), Some("Major pentatonic"));

    // D major pentatonic on the pads of both melodic tracks.
    let project = d.app.session().project().clone();
    let tracks = project.tracks().iter();
    let melodic = tracks
        .filter(|t| t.voice().is_none())
        .map(|t| t.name.clone());
    d.tap(Text::ShowSequencer.name());
    d.frame(Vec::new());
    let mut seen = 0;
    for name in melodic {
        d.focus_track(&name);
        d.frame(Vec::new());
        if !d.on(Text::ChromaticPads.name()) {
            d.tap(Text::ChromaticPads.name());
            d.frame(Vec::new());
        }
        let notes = glowing(&d);
        let letters: std::collections::BTreeSet<&str> = (notes.iter())
            .map(|n| n.trim_end_matches(|c: char| c.is_ascii_digit()))
            .collect();
        assert_eq!(
            letters.into_iter().collect::<Vec<_>>(),
            ["A", "B", "D", "E", "F#"],
            "{name}"
        );
        seen += 1;
    }
    assert!(seen >= 2);
}

#[test]
fn roll_scale_folds_the_rows_and_hides_no_note() {
    // A minor from A1, with a C#2 off the scale.
    let own = [(0, Step::on_note(0.8, 0)), (8, Step::on_note(0.8, 4))];
    let mut d = common(&own);
    let tall = |d: &Driver| rect(d, &shown(d)[0]).height();
    let open = tall(&d);
    d.tap(Text::FoldRows.name());
    d.frame(Vec::new());
    assert!(d.on(Text::FoldRows.name()));
    // Two octaves of seven notes, and the one off the scale.
    let row = rect(&d, Text::RollNotes.name()).height() / 15.0;
    assert_eq!(shown(&d).len(), 2, "nothing is hidden");
    assert!(tall(&d) > open * 1.4, "taller rows");

    // Up two rows is up two notes of the scale: A, B, C.
    let from = rect(&d, "A1, step 1");
    let at = pos2(from.left() + 6.0, from.center().y);
    let to = at - vec2(0.0, 2.0 * row);
    d.fingers(&[(1, Phase::Down, at)]);
    d.fingers(&[(1, Phase::Move, to)]);
    d.fingers(&[(1, Phase::Up, to)]);
    assert_eq!(note(&d, 0), 3);
    d.frame(Vec::new());
    let own = shown(&d).into_iter().find(|n| n.ends_with("step 1"));
    d.focus_on(&own.unwrap());
    d.key("ArrowUp", Modifiers::NONE);
    assert_eq!(note(&d, 0), 5, "the arrows too: C to D");

    // Chromatic has nothing to fold to.
    let value = Some(ActionData::NumericValue(0.0));
    d.assist(Text::SongScale.name(), Action::SetValue, value);
    d.frame(Vec::new());
    assert!(!d.shows(Text::FoldRows.name()));
    assert!((tall(&d) - open).abs() < 0.5);
}

/// The key where `code` sits goes down or up.
fn letter(d: &mut Driver, code: &str, pressed: bool) {
    let key = egui::Key::from_name(code).expect("a key code");
    d.frame(vec![Event::Key {
        key,
        physical_key: Some(key),
        pressed,
        repeat: false,
        modifiers: Modifiers::NONE,
    }]);
}

/// Where the ribbon's parts lie.
fn ribbon(d: &Driver) -> Vec<Rect> {
    [
        Text::SongKey,
        Text::SongScale,
        Text::LengthShorter,
        Text::Steps,
        Text::LengthLonger,
        Text::Bars,
        Text::Copy,
        Text::Clear,
    ]
    .iter()
    .map(|t| rect(d, t.name()))
    .collect()
}

#[test]
fn ribbon_keeps_its_parts_in_place_in_both_views_and_paste_shows_once_it_can() {
    let mut d = common(&[(0, Step::on_note(0.8, 0))]);
    let roll = ribbon(&d);
    assert!(
        roll.windows(2).all(|p| p[0].right() <= p[1].left()),
        "in order, and none over the next"
    );
    d.tap(Text::ShowSequencer.name());
    d.frame(Vec::new());
    assert_eq!(ribbon(&d), roll);

    // Copy and Clear share Paste's place until there is something to paste.
    assert!(!d.shows(Text::Paste.name()));
    let (copy, clear) = (roll[6], roll[7]);
    assert!((copy.width() - clear.width()).abs() < 0.5);
    d.tap(Text::Copy.name());
    d.frame(Vec::new());
    let paste = rect(&d, Text::Paste.name());
    assert!(rect(&d, Text::Copy.name()).right() <= paste.left());
    assert!(paste.right() <= rect(&d, Text::Clear.name()).left());
    assert!(rect(&d, Text::Copy.name()).width() < copy.width());
    assert_eq!(rect(&d, Text::Clear.name()).right(), clear.right());

    // Picking a step turns the length into its locks, and nothing else.
    d.tap(Text::ShowRoll.name());
    d.frame(Vec::new());
    let before = ribbon(&d);
    d.tap("A1, step 1");
    d.frame(Vec::new());
    assert!(!d.shows(Text::Steps.name()) && d.shows(Text::StepNote.name()));
    for (at, text) in [(0, Text::SongKey), (5, Text::Bars)] {
        assert_eq!(rect(&d, text.name()), before[at]);
    }
}

#[test]
fn roll_scale_folds_the_pads_and_a_hold_puts_it_out() {
    let mut d = common(&[(0, Step::on_note(0.8, 0))]);
    d.tap(Text::ShowSequencer.name());
    d.frame(Vec::new());
    assert!(
        !d.shows(Text::FoldRows.name()),
        "steps have no notes to fold"
    );
    d.tap(Text::ChromaticPads.name());
    d.frame(Vec::new());
    let keys = |d: &Driver| -> Vec<String> {
        let names = d.nodes.iter().filter_map(|(_, n)| d.name(n));
        (names.filter_map(|n| n.strip_prefix("Play ").map(str::to_owned)))
            .filter(|n| n.ends_with(|c: char| c.is_ascii_digit()))
            .collect()
    };
    assert_eq!(glowing(&d).len(), 9, "nine of sixteen semitones");
    d.tap(Text::FoldRows.name());
    d.frame(Vec::new());
    // Sixteen notes of A minor from C3 at the bottom left, two octaves up.
    let mut all = keys(&d);
    all.sort();
    let mut minor: Vec<String> = ["C3", "D3", "E3", "F3", "G3", "A3", "B3"]
        .into_iter()
        .chain(["C4", "D4", "E4", "F4", "G4", "A4", "B4", "C5", "D5"])
        .map(str::to_owned)
        .collect();
    minor.sort();
    assert_eq!(all, minor);
    assert_eq!(glowing(&d).len(), 16);

    // Held, the scale is off: every semitone is back and none is marked.
    let fold = d.centre(Text::FoldRows.name());
    d.down(fold);
    d.later(600.0);
    d.frame(Vec::new());
    d.up(fold);
    assert_eq!(d.said(), Some(Text::ScaleOffSaid.name().to_owned()));
    assert!(keys(&d).contains(&"A#3".to_owned()));
    // A tap turns it on, the next folds, the next unfolds.
    for folded in [false, true, false] {
        d.tap(Text::FoldRows.name());
        d.frame(Vec::new());
        assert_eq!(d.on(Text::FoldRows.name()), folded);
    }
    assert!(!d.can_undo(), "a way to look, not an edit");
}

#[test]
fn roll_slot_centres_its_rows_and_the_wheel_scrolls_them_or_moves_a_note() {
    // A1 and A3: the middle of the rows is A2.
    let mut d = common(&[(0, Step::on_note(0.8, 0)), (8, Step::on_note(0.8, 14))]);
    let notes = rect(&d, Text::RollNotes.name());
    let all = shown(&d);
    assert_eq!(all.len(), 2);
    let middle = (rect(&d, &all[0]).center().y + rect(&d, &all[1]).center().y) / 2.0;
    let row = notes.height() / 24.0;
    assert!((middle - notes.center().y).abs() <= row);

    // Over an empty place the rows scroll and the song stays.
    let empty = cell(&d, 4, 12, 16);
    let before = rect(&d, "A1, step 1").top();
    d.wheel(empty, vec2(0.0, 16.0 * 3.0));
    d.frame(Vec::new());
    let moved = rect(&d, "A1, step 1").top() - before;
    assert!((moved - 3.0 * row).abs() < 1.0, "{moved}");
    assert!(!d.can_undo());

    // Over a note it moves the note, one turn one undo step.
    let on = rect(&d, "A1, step 1").center();
    d.wheel(on, vec2(0.0, 16.0));
    d.wheel(on, vec2(0.0, 16.0));
    assert_eq!(note(&d, 0), 2, "it keeps to the note it took");
    d.key("KeyZ", Modifiers::COMMAND);
    assert_eq!(note(&d, 0), 0);
    assert!(!d.can_undo());
}

#[test]
fn roll_slot_grows_its_velocity_lane_and_its_letters_play() {
    let mut d = common(&[]);
    let open = rect(&d, Text::RollNotes.name()).height();
    d.tap(Text::VelocityLane.name());
    d.frame(Vec::new());
    let less = open - rect(&d, Text::RollNotes.name()).height();
    assert!((less / d.scale() - 48.0).abs() < 0.5, "{less}");
    d.tap(Text::VelocityLane.name());
    d.frame(Vec::new());
    assert_eq!(rect(&d, Text::RollNotes.name()).height(), open);

    // Z and X are the left octave's C and D, held as fingers are.
    d.sent();
    letter(&mut d, "KeyZ", true);
    letter(&mut d, "KeyX", true);
    let sent = d.sent();
    let [(_, true, c, _), (_, true, high, _)] = sent.as_slice() else {
        panic!("two notes: {sent:?}")
    };
    assert!((high - c - 2.0 / 12.0).abs() < 1e-6);
    letter(&mut d, "KeyZ", false);
    assert!(matches!(d.sent().as_slice(), [(_, false, p, _)] if p == c));
    letter(&mut d, "KeyX", false);
    assert!(!d.can_undo());
}
