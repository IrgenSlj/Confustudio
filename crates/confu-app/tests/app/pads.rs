//! Tests of the pads: tap, slide, hold, lock boxes, steps and tools.

use super::*;

/// S1: a tap lights a dark pad and clears a lit one, each its own undo
/// step; the pad tells a screen reader whether it is on and how hard.
#[test]
fn a_tap_lights_a_pad_and_the_next_clears_it() {
    let mut d = Driver::new();
    let n = (0..16).find(|&n| !d.lit(n)).expect("a dark pad");
    let label = Text::Pad.with(n + 1);
    assert_eq!(d.node(&label).toggled(), Some(Toggled::False));
    d.tap(&label);
    assert!(d.lit(n), "lit");
    let pad = d.node(&label);
    assert_eq!(pad.toggled(), Some(Toggled::True));
    assert!(
        pad.description().is_some_and(|t| t.contains('%')),
        "{pad:?}"
    );
    // Apart, so no double tap.
    d.later(400.0);
    d.tap(&label);
    assert!(!d.lit(n), "cleared");
    d.key("KeyZ", Modifiers::COMMAND);
    assert!(d.lit(n), "each tap its own step");
}

/// S1: a double tap gives a pad the track's plain step, whatever it
/// held.
#[test]
fn a_double_tap_gives_a_pad_the_plain_step() {
    let mut d = Driver::new();
    let r = d.dark_row();
    // A quick slide lights them harder than the plain step.
    d.slide(1, &[r, r + 1]);
    let painted = d.step_at(r).expect("painted").velocity;
    let label = Text::Pad.with(r + 1);
    d.later(400.0);
    d.tap(&label);
    d.tap(&label);
    let plain = d.step_at(r).expect("on").velocity;
    assert!(plain < painted, "{plain} after {painted}");
    assert_eq!(d.step_at(r + 1).expect("left lit").velocity, painted);
}

/// S1: a slide from a dark pad lights every dark pad it crosses, and from
/// a lit pad clears every lit one, each slide one undo step.
#[test]
fn a_slide_paints_from_a_dark_pad_and_erases_from_a_lit_one() {
    let mut d = Driver::new();
    let r = d.dark_row();
    let before = d.app.session().project().clone();
    d.slide(1, &[r, r + 1, r + 2]);
    assert!((r..r + 3).all(|n| d.lit(n)), "lit along the row");
    d.key("KeyZ", Modifiers::COMMAND);
    assert!(*d.app.session().project() == before, "in one step");
    d.key("KeyZ", Modifiers::COMMAND | Modifiers::SHIFT);

    d.later(400.0);
    d.slide(1, &[r + 2, r + 1, r]);
    assert!((r..r + 3).all(|n| !d.lit(n)), "cleared along the row");
    d.key("KeyZ", Modifiers::COMMAND);
    assert!((r..r + 3).all(|n| d.lit(n)), "in one step");
}

/// S1: a flick so fast that the finger is seen only at its two ends lights
/// the pads between them too; one across a corner leaves the pads beside
/// its way alone.
#[test]
fn a_flick_lights_the_pads_it_flew_over() {
    let mut d = Driver::new();
    let clear = |d: &mut Driver| {
        for n in 0..16 {
            if d.lit(n) {
                d.later(400.0);
                d.slide(1, &[n]);
            }
        }
        d.later(400.0);
    };
    clear(&mut d);
    d.slide(1, &[4, 7]);
    let lit = |d: &Driver| (0..16).filter(|&n| d.lit(n)).collect::<Vec<_>>();
    assert_eq!(lit(&d), [4, 5, 6, 7], "along the row");
    let hard = d.step_at(5).expect("lit").velocity;
    assert_eq!(d.step_at(7).expect("lit").velocity, hard, "at one speed");
    d.later(400.0);
    d.slide(1, &[7, 4]);
    assert_eq!(lit(&d), [0; 0], "and back clears them");
    d.later(400.0);
    d.slide(1, &[0, 10]);
    assert_eq!(lit(&d), [0, 5, 10], "from corner to corner");
}

/// S1, touch rule 1: two fingers paint at once, each its own slide, and
/// what they paint together is one undo step; a cancelled finger puts it
/// all back.
#[test]
fn two_fingers_paint_at_once_and_a_cancel_puts_it_back() {
    let mut d = Driver::new();
    let before = d.app.session().project().clone();
    let dark: Vec<usize> = (0..16).filter(|&n| !d.lit(n)).collect();
    assert!(dark.len() >= 4, "{dark:?}");
    let (a, b) = ([dark[0], dark[1]], [dark[2], dark[3]]);
    let at = |d: &Driver, n: usize| d.pad(n);
    let (a0, a1, b0, b1) = (at(&d, a[0]), at(&d, a[1]), at(&d, b[0]), at(&d, b[1]));
    d.fingers(&[(1, Phase::Down, a0), (2, Phase::Down, b0)]);
    d.fingers(&[(1, Phase::Move, a1), (2, Phase::Move, b1)]);
    d.fingers(&[(1, Phase::Up, a1)]);
    d.fingers(&[(2, Phase::Up, b1)]);
    assert!(dark[..4].iter().all(|&n| d.lit(n)), "both slides lit");
    d.key("KeyZ", Modifiers::COMMAND);
    assert!(*d.app.session().project() == before, "in one step");

    d.later(400.0);
    d.fingers(&[(3, Phase::Down, a0)]);
    d.fingers(&[(3, Phase::Move, a1)]);
    assert!(d.lit(a[1]), "while it slides");
    d.fingers(&[(3, Phase::Cancel, a1)]);
    assert!(*d.app.session().project() == before, "back");
}

/// S1: a resting finger holds and picks its pad, other fingers pick theirs
/// meanwhile; then taps add or drop pads, a double tap ends the pick, and
/// none of it changes the song.
#[test]
fn a_held_pad_picks_and_a_double_tap_ends_the_pick() {
    let mut d = Driver::new();
    let song = d.app.session().project().clone();
    let held = d.pad(0);
    d.fingers(&[(1, Phase::Down, held)]);
    d.idle(400.0);
    assert_eq!(d.picks(), [0], "held");
    let other = d.pad(5);
    d.fingers(&[(2, Phase::Down, other)]);
    d.fingers(&[(2, Phase::Up, other)]);
    d.fingers(&[(1, Phase::Up, held)]);
    assert_eq!(d.picks(), [0, 5]);
    d.later(400.0);
    d.tap(&Text::Pad.with(6));
    assert_eq!(d.picks(), [0], "a tap drops a picked pad");
    d.later(400.0);
    d.tap(&Text::Pad.with(3));
    assert_eq!(d.picks(), [0, 2], "and adds one");
    d.tap(&Text::Pad.with(3));
    assert!(d.picks().is_empty(), "a double tap ends it");
    assert!(*d.app.session().project() == song, "the song stays");
}

/// Holds pad `n` with finger 1 until it picks, drags it `by` points in
/// steps, and lifts it.
fn hold_and_drag(d: &mut Driver, n: usize, by: Vec2) {
    let (at, scale) = (d.pad(n), d.scale());
    d.fingers(&[(1, Phase::Down, at)]);
    d.idle(400.0);
    for k in 1..=4 {
        d.fingers(&[(1, Phase::Move, at + by * scale * k as f32 / 4.0)]);
    }
    d.fingers(&[(1, Phase::Up, at + by * scale)]);
}

/// The focused track's step `n`'s pitch lock, in semitones.
fn pitch_lock(d: &Driver, n: usize) -> Option<i32> {
    let project = d.app.session().project();
    let track = &project.tracks()[d.track("Kick")];
    project.pitch_lock(track, &d.step_at(n)?)
}

/// S1: a held lit pad's drag edits its step, one undo step a drag: up and
/// down a melodic step's note along the scale or a tuned drum's pitch,
/// else its velocity; sideways the velocity, or untuned the timing. A drag
/// quickens the further it goes.
#[test]
fn a_held_pads_drag_edits_its_step() {
    // A point is a pixel or more, so the shortest drag here is one.
    let song = in_a_minor(Project::legacy_factory());
    let mut d = Driver::with(song, vec2(2400.0, 1800.0));
    assert!(d.scale() >= 1.0);
    d.focus_track("Kick");
    let before = d.step_at(0).expect("a lit kick");
    hold_and_drag(&mut d, 0, vec2(14.0, 0.0));
    assert_eq!(
        d.step_at(0).map(|s| s.velocity),
        Some(0.95),
        "a point every 1.6 points, quickened"
    );
    assert_eq!(d.said(), Some(Text::VelocitySaid.with(95)));
    d.key("KeyZ", Modifiers::COMMAND);
    assert_eq!(d.step_at(0), Some(before), "one undo step");

    hold_and_drag(&mut d, 4, vec2(0.0, -27.0));
    assert_eq!(
        pitch_lock(&d, 4),
        Some(2),
        "a semitone every 18 points, quickened"
    );
    assert_eq!(pitch_lock(&d, 0), None, "the held pad's step only");

    d.focus_track("Clap");
    hold_and_drag(&mut d, 12, vec2(-8.0, 0.0));
    assert_eq!(
        d.step_at(12).map(|s| s.micro),
        Some(-0.02),
        "untuned: the timing"
    );
    hold_and_drag(&mut d, 12, vec2(0.0, -14.0));
    assert_eq!(
        d.step_at(12).map(|s| s.velocity),
        Some(0.95),
        "untuned: velocity up"
    );

    d.focus_track("Bass");
    hold_and_drag(&mut d, 0, vec2(0.0, -40.0));
    // From A along A minor: B, then C.
    assert_eq!(d.step_at(0).and_then(|s| s.note), Some(3));
    assert_eq!(d.said(), Some(Text::NoteSaid.with("C2")));
}

/// S1: while steps are picked the bar shows the held step's locks in
/// boxes in the length's place; a box turns every picked step that plays,
/// a note by one interval, and the length comes back when the pick ends.
#[test]
fn the_lock_boxes_turn_every_picked_step() {
    let mut d = Driver::new();
    d.focus_track("Bass");
    assert!(d.shows(Text::Steps.name()) && !d.shows(Text::StepNote.name()));
    let held = d.pad(0);
    d.fingers(&[(1, Phase::Down, held)]);
    d.idle(400.0);
    for n in [3, 6, 1] {
        let at = d.pad(n);
        d.fingers(&[(2, Phase::Down, at)]);
        d.fingers(&[(2, Phase::Up, at)]);
    }
    d.fingers(&[(1, Phase::Up, held)]);
    assert_eq!(d.picks(), [0, 1, 3, 6]);
    d.frame(Vec::new());
    assert!(!d.shows(Text::Steps.name()));
    assert_eq!(
        d.node(Text::StepNote.name()).value(),
        Some("A1"),
        "the held step's"
    );

    d.assist(Text::StepNote.name(), Action::Increment, None);
    let notes = [0, 3, 6].map(|n| d.step_at(n).and_then(|s| s.note));
    assert_eq!(notes, [Some(1), Some(1), Some(13)], "a semitone each");
    assert!(!d.lit(1), "a dark picked step stays dark");
    let set = Some(ActionData::NumericValue(40.0));
    d.assist(Text::StepVelocity.name(), Action::SetValue, set);
    let velocities = [0, 3, 6].map(|n| d.step_at(n).map(|s| s.velocity));
    assert_eq!(velocities, [Some(0.4); 3]);
    d.key("KeyZ", Modifiers::COMMAND);
    assert_eq!(
        d.step_at(3).map(|s| s.velocity),
        Some(0.85),
        "one undo step"
    );

    d.tap_at(held);
    d.tap_at(held);
    assert!(d.picks().is_empty());
    d.frame(Vec::new());
    assert!(d.shows(Text::Steps.name()) && !d.shows(Text::StepNote.name()));
}

/// S1: the wheel turns a lock box's picked steps a unit a notch, the
/// whole turn one undo step.
#[test]
fn the_wheel_turns_a_lock_box() {
    let mut d = Driver::new();
    d.focus_track("Bass");
    let held = d.pad(0);
    d.fingers(&[(1, Phase::Down, held)]);
    d.idle(400.0);
    let at = d.pad(3);
    d.fingers(&[(2, Phase::Down, at)]);
    d.fingers(&[(2, Phase::Up, at)]);
    d.fingers(&[(1, Phase::Up, held)]);
    d.frame(Vec::new());
    let velocity = |d: &Driver| [0, 3].map(|n| d.step_at(n).map(|s| s.velocity));
    let before = velocity(&d);
    let over = d.centre(Text::StepVelocity.name());
    d.wheel(over, vec2(0.0, -80.0));
    let after = velocity(&d);
    assert!(after[0] < before[0] && after[1] < before[1], "{after:?}");
    d.key("KeyZ", Modifiers::COMMAND);
    assert_eq!(velocity(&d), before, "one undo step");
}

/// D3, S1: a focused pad takes Enter and Space, and the arrows move along
/// and across the pads.
#[test]
fn keys_and_assistive_clicks_switch_pads() {
    let mut d = Driver::new();
    d.focus_on(&Text::Pad.with(1));
    let was = d.lit(0);
    d.key("Enter", Modifiers::NONE);
    assert_ne!(d.lit(0), was, "Enter");
    d.key("ArrowRight", Modifiers::NONE);
    d.key("ArrowDown", Modifiers::NONE);
    assert_eq!(d.focused(), Some(Text::Pad.with(6)));
    let was = d.lit(5);
    d.key("Space", Modifiers::NONE);
    assert!(d.lit(5) != was && !d.playing(), "Space is the pad's");
    d.key("ArrowLeft", Modifiers::NONE);
    d.key("ArrowUp", Modifiers::NONE);
    assert_eq!(d.focused(), Some(Text::Pad.with(1)));

    let was = d.lit(2);
    d.assist(&Text::Pad.with(3), Action::Click, None);
    assert_ne!(d.lit(2), was, "a screen reader's press");
}

/// D3, S1: with nothing focused the step keys first show the cursor, then
/// move it along the track and round its ends, turning the page; Delete
/// makes the cursor's step plain again.
#[test]
fn the_step_keys_show_the_cursor_then_move_it_through_every_bar() {
    let mut d = Driver::new();
    let before = d.app.session().project().clone();
    d.key("Enter", Modifiers::NONE);
    d.frame(Vec::new());
    assert_eq!(d.focused(), Some(Text::Pad.with(1)), "the cursor shows");
    assert_eq!(*d.app.session().project(), before, "and nothing changed");

    // Two keys of the player's own, which a focused pad does not keep.
    let kept = r#"{"version":1,"keys":{"PreviousStep":["Comma"],"NextStep":["Period"],"ToggleStep":["Slash"]}}"#;
    d.app.settings(kept);
    d.key("Period", Modifiers::NONE);
    d.frame(Vec::new());
    assert_eq!(d.focused(), Some(Text::Pad.with(2)));
    let was = d.lit(1);
    d.key("Slash", Modifiers::NONE);
    assert_ne!(d.lit(1), was, "the cursor's step switches");
    for _ in 0..2 {
        d.key("Comma", Modifiers::NONE);
        d.frame(Vec::new());
    }
    let (project, at) = (d.app.session().project(), d.app.session().selection());
    let sequence = project.sequence(at.track().expect("a track"), at.pattern());
    let length = sequence.expect("a sequence").length;
    assert_eq!(
        d.focused(),
        Some(Text::Pad.with(length)),
        "round to the end"
    );
    d.key("Period", Modifiers::NONE);
    d.frame(Vec::new());
    assert_eq!(d.focused(), Some(Text::Pad.with(1)), "and back");
    // The pad's own arrows go round and turn the page too.
    d.key("ArrowLeft", Modifiers::NONE);
    d.frame(Vec::new());
    assert_eq!(d.focused(), Some(Text::Pad.with(length)));
    d.key("ArrowRight", Modifiers::NONE);
    d.frame(Vec::new());
    assert_eq!(d.focused(), Some(Text::Pad.with(1)));

    if !d.lit(0) {
        d.key("Enter", Modifiers::NONE);
    }
    let plain = d.plain();
    let pad = d.pad(0);
    d.fingers(&[(1, Phase::Down, pad)]);
    d.idle(400.0);
    d.fingers(&[(1, Phase::Up, pad)]);
    let over = d.centre(Text::StepVelocity.name());
    d.wheel(over, vec2(0.0, -80.0));
    d.key("Escape", Modifiers::NONE);
    d.frame(Vec::new());
    assert_ne!(d.step_at(0), Some(plain.clone()), "a locked step");
    d.focus_on(&Text::Pad.with(1));
    d.key("Delete", Modifiers::NONE);
    assert_eq!(d.step_at(0), Some(plain), "Delete makes it plain");
}

/// S1: the step keys move the length by one and the preset keys to the
/// next of 4, 16, 32 and 64; each is one undo step, and the dot display
/// says the new length.
#[test]
fn the_length_keys_step_and_jump_to_the_presets() {
    let mut d = Driver::new();
    assert_eq!(d.length(), 16);
    d.tap(Text::StepLonger.name());
    assert_eq!(d.length(), 17);
    assert_eq!(d.said(), Some(Text::LengthSaid.with(17)));
    d.tap(Text::LengthLonger.name());
    assert_eq!(d.length(), 32);
    d.tap(Text::LengthShorter.name());
    d.tap(Text::LengthShorter.name());
    assert_eq!(d.length(), 4);
    assert!(!d.enabled(Text::LengthShorter.name()), "no shorter preset");
    d.key("KeyZ", Modifiers::COMMAND);
    assert_eq!(d.length(), 16, "one undo a key");
    let others = d.lengths();
    d.tap(Text::LengthLonger.name());
    assert_eq!(d.length(), 32);
    let mut want = others.clone();
    want[d.track(&d.app.session().project().tracks()[0].name.clone())] = 32;
    assert_eq!(d.lengths(), want, "only the focused track");
}

/// S1: a held preset key, or Shift with a length key, sets every track.
#[test]
fn a_held_preset_sets_every_track_in_one_step() {
    let mut d = Driver::new();
    let before = d.lengths();
    let at = d.centre(Text::LengthLonger.name());
    d.down(at);
    d.later(600.0);
    let all = d.lengths();
    assert!(all.iter().all(|&l| l == 32), "{all:?}");
    assert_eq!(d.said(), Some(Text::AllLengths.with(32)));
    d.up(at);
    assert!(
        d.lengths().iter().all(|&l| l == 32),
        "the release adds nothing"
    );
    d.key("KeyZ", Modifiers::COMMAND);
    assert_eq!(d.lengths(), before, "one undo");

    d.focus_on(Text::StepShorter.name());
    d.key("Enter", Modifiers::SHIFT);
    assert!(d.lengths().iter().all(|&l| l == 15), "{:?}", d.lengths());
}

/// S1: the steps screen is a slider: a drag shows a length and sets it
/// when let go, the arrows step it by one and the page keys by a bar,
/// and a screen reader sets it.
#[test]
fn the_steps_screen_drags_and_takes_keys() {
    let mut d = Driver::new();
    let up = vec2(0.0, -80.0 * d.scale() - SLOP);
    d.drag_by(Text::Steps.name(), up);
    assert_eq!(d.length(), 26, "a step every eight points up");
    d.key("KeyZ", Modifiers::COMMAND);
    assert_eq!(d.length(), 16, "one step");

    d.focus_on(Text::Steps.name());
    d.key("ArrowUp", Modifiers::NONE);
    assert_eq!(d.length(), 17);
    d.key("ArrowLeft", Modifiers::NONE);
    d.key("PageUp", Modifiers::NONE);
    assert_eq!(d.length(), 32);
    assert_eq!(d.focused().as_deref(), Some(Text::Steps.name()), "kept");
    d.key("PageDown", Modifiers::SHIFT);
    assert!(d.lengths().iter().all(|&l| l == 16), "{:?}", d.lengths());

    d.assist(
        Text::Steps.name(),
        Action::SetValue,
        Some(ActionData::NumericValue(48.0)),
    );
    assert_eq!(d.length(), 48);
    d.assist(Text::Steps.name(), Action::Increment, None);
    assert_eq!(d.length(), 49);
}

/// The wheel steps the steps screen a step a notch, up or right raising
/// it; the notches of one turn are one undo step, and a rest ends it.
#[test]
fn the_wheel_steps_the_steps_screen_a_turn_an_undo_step() {
    let mut d = Driver::new();
    let at = d.centre(Text::Steps.name());
    d.wheel(at, vec2(0.0, 80.0));
    assert_eq!(d.length(), 18, "two notches up");
    d.wheel(at, vec2(40.0, 0.0));
    assert_eq!(d.length(), 17, "a swipe left");
    d.key("KeyZ", Modifiers::COMMAND);
    assert_eq!(d.length(), 16, "one undo step");

    d.wheel(at, vec2(0.0, 40.0));
    d.later(900.0);
    d.wheel(at, vec2(0.0, 40.0));
    assert_eq!(d.length(), 18);
    d.key("KeyZ", Modifiers::COMMAND);
    assert_eq!(d.length(), 17, "a rest ends the turn");

    d.wheel_in(at, vec2(0.0, -1.0), MouseWheelUnit::Line);
    assert_eq!(d.length(), 16, "a line is a notch");
}

/// Zoomed in, the wheel over a control turns the control and leaves the
/// device where it is.
#[test]
fn the_wheel_zoomed_in_turns_a_control_before_it_pans() {
    let mut d = Driver::new();
    let fitted = d.scale();
    d.key("Equal", Modifiers::COMMAND);
    d.frame(Vec::new());
    assert!(d.scale() > fitted, "zoomed in");
    let play = d.centre(Text::Play.name());
    let at = d.centre(Text::Steps.name());
    d.wheel(at, vec2(0.0, 40.0));
    d.frame(Vec::new());
    assert_eq!(d.length(), 17);
    assert_eq!(d.centre(Text::Play.name()), play, "no pan");
}

/// A pad past the track's length is one even grey: its see-through face is
/// laid once, not again where its lower edge is shaded.
#[test]
fn a_pad_past_the_length_is_one_even_grey() {
    let mut d = Driver::new();
    for _ in 0..8 {
        d.tap(Text::StepShorter.name());
    }
    assert_eq!(d.length(), 8);
    d.idle(1000.0);
    // The tenth pad: no beat stands on it. Off its middle, where the
    // triangles of its face meet.
    let pad = d.node(&Text::Pad.with(10)).bounds().expect("bounds");
    let x = (pad.x0 + 0.37 * (pad.x1 - pad.x0)) as f32;
    let at = |up: f32| -> Vec<_> { d.colours_at(pos2(x, pad.y1 as f32 - up)).collect() };
    assert!(at(24.3).last().is_some_and(|c| c.a() < 255), "see-through");
    assert_eq!(at(8.3), at(24.3));
}

/// S1: the dots show the track's bars; a tap, a slide, the wheel and a
/// screen reader each show another, and those past the length do not.
#[test]
fn the_bar_dots_follow_a_slide_and_the_wheel() {
    let mut d = Driver::new();
    assert!(!d.enabled(&Text::Bar.with(2)), "past the length");
    d.tap(&Text::Bar.with(2));
    assert_eq!(d.bar(), 0);
    for _ in 0..3 {
        d.tap(Text::LengthLonger.name());
    }
    assert_eq!(d.length(), 64);
    d.tap(&Text::Bar.with(3));
    assert_eq!(d.bar(), 2);
    assert!(d.shows(&Text::Pad.with(33)), "the pads page");

    let (from, to) = (d.centre(&Text::Bar.with(1)), d.centre(&Text::Bar.with(4)));
    d.down(from);
    assert_eq!(d.bar(), 0);
    for k in 1..=6 {
        d.moved(from + (to - from) * k as f32 / 6.0);
    }
    d.up(to);
    assert_eq!(d.bar(), 3, "a slide");

    let over = d.centre(Text::Bars.name());
    let wheel = |dy: f32| Event::MouseWheel {
        unit: MouseWheelUnit::Point,
        delta: vec2(0.0, dy),
        phase: TouchPhase::Move,
        source: MouseWheelSource::Unknown,
        modifiers: Modifiers::NONE,
    };
    // Turned away from the reader: back a bar, and half a notch left
    // over, the same on any screen.
    d.frame(vec![Event::PointerMoved(over), wheel(60.0)]);
    d.idle(500.0);
    assert_eq!(d.bar(), 2, "the wheel");

    d.assist(&Text::Bar.with(1), Action::Click, None);
    assert_eq!(d.bar(), 0, "a screen reader");
}

/// The factory kick plays each quarter, and every second loop a last
/// step that strikes three times: the grille rings for each status that
/// brings a hit the engine played, and for no other.
#[test]
fn the_grille_pulses_for_the_actual_hits_of_a_conditional_ratcheted_kick() {
    let mut d = Driver::new();
    let project = d.app.session().project();
    let kick = (project.tracks().iter())
        .find(|t| t.kind == TrackKind::Drum { note: 0 })
        .map(|t| confu_song::slot_of(project, t.seq).expect("a slot") as u16)
        .expect("a kick");
    let hits = |d: &Driver| {
        let mut status = Status::default();
        d.engine.playheads(&mut status.playheads);
        status.playheads.of(kick).expect("its playhead").hits
    };
    d.hear(0);
    d.tap("Play");
    let step = 48_000.0 * 60.0 / d.engine.tempo() / 4.0;
    let mut heard = 0;
    // Hears up to `steps` in, a status every 1600 frames as the host
    // reports: the kick's hits and the rings that came, and the statuses
    // that brought hits.
    let mut hear_to = |d: &mut Driver, steps: f64| {
        let (hits_before, rings_before, mut bringing) = (hits(d), d.app.pulses(), 0);
        while heard < (steps * step).round() as usize {
            let (n, before) = (((steps * step).round() as usize - heard).min(1600), hits(d));
            d.hear(n);
            heard += n;
            bringing += u64::from(hits(d) != before);
        }
        let rings = d.app.pulses() - rings_before;
        assert_eq!(rings, bringing, "a ring a status that brings hits");
        (hits(d).wrapping_sub(hits_before), rings)
    };
    assert_eq!(hear_to(&mut d, 0.5), (1, 1), "the first downbeat");
    // From just past one downbeat to just past the next.
    let laps = [1.0, 2.0, 3.0, 4.0].map(|lap| hear_to(&mut d, 16.0 * lap + 0.5));
    assert_eq!(laps.map(|(hits, _)| hits), [4, 7, 4, 7]);
    // The roll's last swung strike lands a few milliseconds before the
    // downbeat, closer than a display frame: one status can bring both.
    assert!(
        laps.iter()
            .all(|&(hits, rings)| rings + 1 >= u64::from(hits)),
        "{laps:?}"
    );
    d.tap("Pause");
    assert_eq!(hear_to(&mut d, 80.0), (0, 0), "stopped");
}

/// S1: the pad under the focused track's playhead is marked, as the
/// engine reports it; the pads follow it from bar to bar until the player
/// picks one, and pick it up again once it stops.
#[test]
fn the_pads_follow_the_playhead_until_the_player_picks_a_bar() {
    let mut d = Driver::new();
    d.tap(Text::LengthLonger.name());
    assert_eq!(d.length(), 32);
    d.hear(0);
    assert_eq!(d.playing_pad(), None, "stopped");
    d.tap("Play");
    let step = d.sixteenth();
    d.hear(step / 2);
    assert_eq!(d.playing_pad(), Some(Text::Pad.with(1)));
    d.hear(16 * step);
    assert_eq!(d.playing_pad(), Some(Text::Pad.with(17)));
    assert_eq!(d.bar(), 1, "the pads turned with it");

    d.tap(&Text::Bar.with(1));
    d.hear(16 * step);
    assert_eq!(d.bar(), 0, "the player's pick holds");
    assert_eq!(
        d.playing_pad(),
        Some(Text::Pad.with(1)),
        "and the playhead came round"
    );
    d.hear(16 * step);
    assert_eq!((d.bar(), d.playing_pad()), (0, None), "on the other bar");

    d.tap("Pause");
    d.hear(0);
    assert_eq!(d.playing_pad(), None);
    d.tap(&Text::Bar.with(1));
    d.tap("Play");
    d.hear(step / 2);
    assert_eq!(d.bar(), 1, "playing again, the pads follow again");

    // A finger on a pad: the page never turns under it.
    let pad = d.centre(&Text::Pad.with(20));
    d.down(pad);
    d.hear(16 * step);
    assert_eq!(d.bar(), 1);
    d.up(pad);
    d.hear(0);
    assert_eq!(d.bar(), 0);
}

/// S1, C9: copy takes the shown bar of every track or the picked steps,
/// paste lands it on the shown bar, clear empties the pattern; each is
/// one undo step, and copying is not an edit.
#[test]
fn the_tools_copy_paste_and_clear_in_one_step_each() {
    let mut d = Driver::new();
    assert!(!d.shows(Text::Paste.name()), "nothing copied yet");
    let first: Vec<_> = (0..16).map(|n| d.step_at(n)).collect();
    d.tap(Text::Copy.name());
    assert_eq!(d.said(), Some(Text::BarCopied.with(1)));
    assert!(d.enabled(Text::Paste.name()));
    assert!(!d.can_undo(), "a copy is no edit");

    d.tap(Text::LengthLonger.name());
    d.tap(&Text::Bar.with(2));
    let second: Vec<_> = (16..32).map(|n| d.step_at(n)).collect();
    d.tap(Text::Paste.name());
    assert_eq!((16..32).map(|n| d.step_at(n)).collect::<Vec<_>>(), first);
    d.key("KeyZ", Modifiers::COMMAND);
    assert_eq!((16..32).map(|n| d.step_at(n)).collect::<Vec<_>>(), second);

    let song = d.app.session().project().clone();
    d.tap(Text::Clear.name());
    assert!((0..64).all(|n| d.step_at(n).is_none()), "the pattern");
    d.key("KeyZ", Modifiers::COMMAND);
    assert!(*d.app.session().project() == song, "one undo");

    // Picked steps copy as steps.
    d.tap(&Text::Bar.with(1));
    let held = d.pad(0);
    d.fingers(&[(1, Phase::Down, held)]);
    d.idle(400.0);
    d.fingers(&[(1, Phase::Up, held)]);
    d.tap(Text::Copy.name());
    assert_eq!(d.said(), Some(Text::StepCopied.name().to_owned()));
    // And paste from the first picked step.
    assert!(d.lit(0) && !d.lit(2));
    d.later(400.0);
    d.tap(&Text::Pad.with(3));
    d.later(400.0);
    d.tap(&Text::Pad.with(1));
    assert_eq!(d.picks(), [2]);
    d.tap(Text::Paste.name());
    assert_eq!(d.step_at(2), d.step_at(0));
}

/// S1: while a finger is on COPY, PASTE or CLEAR the screen says what the key
/// reaches, and a finger that slides off it first changes nothing.
#[test]
fn the_tools_say_what_they_reach_before_they_act() {
    let mut d = Driver::new();
    let song = d.app.session().project().clone();
    // Holds `key`, reads whether the screen says `reach`, and slides off.
    let slides = |d: &mut Driver, key: Text, reach: &str| {
        let at = d.centre(key.name());
        assert!(!d.shows(reach), "{reach}: not before");
        d.down(at);
        d.frame(Vec::new());
        assert!(d.shows(reach), "{reach}: {:?}", d.foot());
        let off = at - vec2(0.0, 60.0 * d.scale());
        d.moved(off);
        d.frame(Vec::new());
        assert!(!d.shows(reach), "{reach}: off the key it is called off");
        d.up(off);
        d.frame(Vec::new());
        assert!(!d.shows(reach), "{reach}: not after");
    };
    slides(&mut d, Text::Clear, "Clear: all of P1, every track");
    slides(&mut d, Text::Copy, "Copy: bar 1 of P1, every track");
    assert!(!d.shows(Text::Paste.name()), "nothing was copied");
    d.tap(Text::Copy.name());
    d.frame(Vec::new());
    slides(&mut d, Text::Paste, "Paste: bar 1 of P1, every track");

    // Picked steps, of the track in hand.
    let held = d.pad(4);
    d.fingers(&[(1, Phase::Down, held)]);
    d.idle(400.0);
    d.fingers(&[(1, Phase::Up, held)]);
    slides(&mut d, Text::Clear, "Clear: Kick, Step 5");
    d.later(400.0);
    d.tap(&Text::Pad.with(7));
    d.frame(Vec::new());
    slides(&mut d, Text::Copy, "Copy: Kick, 2 steps");
    d.tap(Text::Copy.name());
    d.frame(Vec::new());
    slides(&mut d, Text::Paste, "Paste: Kick, from step 5");
    assert!(*d.app.session().project() == song && !d.can_undo());

    // The keyboard's focus says it too, but not over a knob in a finger's
    // hold.
    let reach = "Clear: Kick, 2 steps";
    d.focus_on(Text::Clear.name());
    d.frame(Vec::new());
    assert!(d.shows(reach));
    let knob = d.centre("Track Swing");
    d.fingers(&[(1, Phase::Down, knob)]);
    d.fingers(&[(1, Phase::Move, knob - vec2(0.0, 20.0))]);
    d.frame(Vec::new());
    assert!(!d.shows(reach), "the knob's value shows: {:?}", d.foot());
    d.fingers(&[(1, Phase::Up, knob - vec2(0.0, 20.0))]);
    d.frame(Vec::new());
    assert!(d.shows(reach));
}

/// S1: a track lengthened shows its later bars; shortened, the steps past
/// its end are kept, and lengthened again they come back.
#[test]
fn a_longer_track_pages_and_keeps_its_steps_when_shortened() {
    let mut d = Driver::new();
    d.tap(Text::LengthLonger.name());
    d.tap(&Text::Bar.with(2));
    let pad = Text::Pad.with(20);
    let was = d.lit(19);
    d.tap(&pad);
    assert_ne!(d.lit(19), was);
    d.later(400.0);
    d.tap(Text::LengthShorter.name());
    assert_eq!((d.length(), d.bar()), (16, 0), "back on the first bar");
    assert_ne!(d.lit(19), was, "kept past the end");
    d.tap(Text::LengthLonger.name());
    d.tap(&Text::Bar.with(2));
    assert!(d.shows(&pad));
    assert_ne!(d.lit(19), was, "and back");
}
