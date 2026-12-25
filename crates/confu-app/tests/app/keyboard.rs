//! Tests of the keyboard: velocity, chromatic keys, chords, bend and hold.

use super::*;

/// S1: the velocity key goes round three positions, says which it is in,
/// and stamps new steps: accented at full velocity, at 90%, or as the
/// track plays them.
#[test]
fn the_velocity_key_stamps_new_steps_in_three_positions() {
    let mut d = Driver::new();
    let key = Text::VelocityKey.name();
    let is = |d: &mut Driver| {
        let on = d.on(key);
        (on, d.node(key).value().expect("its position").to_owned())
    };
    let dark = d.dark_row();
    assert_eq!(is(&mut d), (false, Text::Off.name().to_owned()));
    d.tap(key);
    assert_eq!(is(&mut d), (true, Text::Accent.name().to_owned()));
    d.tap_at(d.pad(dark));
    let step = d.step_at(dark).expect("lit");
    assert!((step.velocity - 1.0).abs() < 1e-9 && step.accent);
    d.later(400.0);

    d.tap(key);
    assert_eq!(is(&mut d), (true, "90%".to_owned()));
    d.tap_at(d.pad(dark + 1));
    let step = d.step_at(dark + 1).expect("lit");
    assert!((step.velocity - 0.9).abs() < 1e-9 && !step.accent);
    d.later(400.0);

    d.tap(key);
    assert_eq!(is(&mut d), (false, Text::Off.name().to_owned()));
    d.tap_at(d.pad(dark + 2));
    let step = d.step_at(dark + 2).expect("lit");
    assert_eq!(step, d.plain(), "neither: the plain step");
}

/// S1: Chromatic turns a melodic track's pads into keys a semitone apart
/// from C3, every one lit until the song has a scale; a drum track's pads
/// stay steps.
#[test]
fn chromatic_makes_a_melodic_tracks_pads_keys() {
    let mut d = Driver::new();
    d.focus_track("Kick");
    assert!(!d.enabled(Text::ChromaticPads.name()), "drums");
    d.focus_track("Bass");
    let pads = d.pads();
    d.tap(Text::ChromaticPads.name());
    assert_eq!(d.said(), Some(Text::KeysSaid.name().to_owned()));
    let keys = d.keys();
    assert_eq!(keys.len(), 16);
    // The lowest key bottom left.
    assert_eq!(d.key_at(pads[12]), Text::PlayNote.with("C3"));
    assert_eq!(d.key_at(pads[13]), Text::PlayNote.with("C#3"));
    assert_eq!(d.key_at(pads[8]), Text::PlayNote.with("E3"));
    let off = |d: &Driver| {
        (d.nodes.iter().map(|(_, n)| n))
            .filter(|n| n.description() == Some(Text::OffScale.name()))
            .count()
    };
    assert_eq!(off(&d), 0, "every key is lit");
    assert_eq!(d.keys(), keys, "a frame on, still keys");

    d.focus_track("Kick");
    assert!(d.keys().is_empty(), "drums show steps");
    d.focus_track("Bass");
    assert_eq!(d.keys().len(), 16, "the mode stays");
    d.tap(Text::ChromaticPads.name());
    assert_eq!(d.said(), Some(Text::StepsSaid.name().to_owned()));
    assert!(d.keys().is_empty());

    let mut d = Driver::with(in_a_minor(Project::legacy_factory()), d.window);
    d.focus_track("Bass");
    d.tap(Text::ChromaticPads.name());
    d.frame(Vec::new());
    assert_eq!(off(&d), 16 - 9, "nine of the sixteen from C3 are on it");
}

/// S1: in Chromatic the arrows move the keys an octave, two at most
/// either way, and say the lowest key.
#[test]
fn the_arrows_move_the_keys_an_octave() {
    let mut d = Driver::new();
    d.focus_track("Bass");
    let low = d.pads()[12];
    d.tap(Text::ChromaticPads.name());
    assert!(d.enabled(Text::OctaveUp.name()));
    d.tap(Text::OctaveUp.name());
    assert_eq!(d.said(), Some(Text::OctaveSaid.with("C4")));
    assert_eq!(d.key_at(low), Text::PlayNote.with("C4"));
    d.tap(Text::OctaveUp.name());
    assert!(!d.enabled(Text::OctaveUp.name()), "two up at most");
    for _ in 0..4 {
        d.tap(Text::OctaveDown.name());
    }
    assert!(!d.enabled(Text::OctaveDown.name()), "two down at most");
    assert_eq!(d.key_at(low), Text::PlayNote.with("C1"));
    // The keyboard's own octave keys do the same.
    d.key("Equals", Modifiers::NONE);
    d.frame(Vec::new());
    assert_eq!(d.key_at(low), Text::PlayNote.with("C2"));
    d.key("Minus", Modifiers::NONE);
    d.frame(Vec::new());
    assert_eq!(d.key_at(low), Text::PlayNote.with("C1"));
}

/// S1: a finger on a key sounds its note on the track's instrument and
/// lifting it lets go; Chords plays the scale's triad on it.
#[test]
fn a_key_plays_while_held_and_chords_play_three() {
    let mut d = Driver::new();
    d.focus_track("Bass");
    let low = d.pads()[12];
    d.tap(Text::ChromaticPads.name());
    d.frame(Vec::new());
    d.sent();
    d.fingers(&[(5, Phase::Down, low)]);
    let on = d.sent();
    assert_eq!(on.len(), 1);
    let (slot, struck, pitch, velocity) = on[0];
    assert!(struck && (pitch + 1.0).abs() < 1e-6 && (velocity - 0.8).abs() < 1e-6);
    assert_eq!(d.said(), Some(Text::NoteSaid.with("C3")));
    d.idle(300.0);
    assert!(d.sent().is_empty(), "held");
    d.fingers(&[(5, Phase::Up, low)]);
    assert_eq!(d.sent(), vec![(slot, false, pitch, 0.0)]);
    assert!(!d.can_undo(), "playing is no edit");

    d.tap(Text::Chords.name());
    assert_eq!(d.said(), Some(Text::ChordsOn.name().to_owned()));
    assert_eq!(d.key_at(low), Text::PlayChord.with("C3"));
    d.sent();
    d.fingers(&[(6, Phase::Down, low)]);
    let chord: Vec<f32> = d.sent().iter().map(|n| n.2).collect();
    let semis: Vec<i32> = chord
        .iter()
        .map(|p| ((p + 1.0) * 12.0).round() as i32)
        .collect();
    assert_eq!(semis, vec![0, 4, 7], "C major's, with no scale chosen");
    d.fingers(&[(6, Phase::Cancel, low)]);
    assert_eq!(d.sent().len(), 3, "a cancel lets go");
}

/// C1: a push and a drag on CHORDS picks what a key plays: the scale's
/// triad or seventh on it, or one fixed chord anywhere. It reads out as it
/// turns, and a tap still only turns chords on and off.
#[test]
fn roll_chord_key_picks_the_chord_by_a_drag_and_a_tap_turns_it_on_and_off() {
    let mut d = Driver::new();
    d.focus_track("Bass");
    let (name, chromatic) = (Text::Chords.name(), Text::ChromaticPads.name());
    // They swapped places: CHORDS beside HOLD, CHROMATIC a whole row.
    let height = |d: &Driver, name| d.node(name).bounds().expect("drawn").height();
    assert!(height(&d, chromatic) > 1.5 * height(&d, name));
    assert!(d.centre(name).y < d.centre(chromatic).y);

    let pads = d.pads();
    let low = pads[12];
    let plays = |d: &mut Driver, pad: usize| -> Vec<i32> {
        let at = pads[pad];
        d.sent();
        d.fingers(&[(6, Phase::Down, at)]);
        let on = d.sent();
        d.fingers(&[(6, Phase::Up, at)]);
        d.sent();
        on.iter()
            .map(|n| ((n.2 + 1.0) * 12.0).round() as i32)
            .collect()
    };
    // Turned one up from the triad, chords are on and play sevenths.
    d.drag_by(name, vec2(0.0, -17.0 * d.scale()));
    assert_eq!(d.said().as_deref(), Some(Text::ScaleSeventh.name()));
    assert!(d.on(name) && d.on(chromatic));
    assert_eq!(d.key_at(low), Text::PlayChord.with("C3"));
    assert_eq!(plays(&mut d, 12), [0, 4, 7, 11], "the major seventh on C");
    assert_eq!(plays(&mut d, 14), [2, 5, 9, 12], "the minor one on D");
    assert_eq!(plays(&mut d, 13), [1, 8], "a power chord off the scale");

    // Further on, one chord whatever the key.
    d.assist(name, Action::Increment, None);
    assert_eq!(d.said(), Some(Text::ChordSaid.with("Major")));
    assert_eq!(plays(&mut d, 12), [0, 4, 7]);
    assert_eq!(plays(&mut d, 13), [1, 5, 8]);
    d.focus_on(name);
    d.key("ArrowDown", Modifiers::NONE);
    d.key("ArrowDown", Modifiers::NONE);
    assert_eq!(d.said().as_deref(), Some(Text::ScaleTriad.name()));
    assert_eq!(plays(&mut d, 12), [0, 4, 7]);

    // A finger the system takes puts back what it turned.
    let at = d.centre(name);
    d.fingers(&[(1, Phase::Down, at)]);
    d.fingers(&[(1, Phase::Move, at - vec2(0.0, 90.0))]);
    assert_ne!(plays(&mut d, 12), [0, 4, 7]);
    d.fingers(&[(1, Phase::Cancel, at - vec2(0.0, 90.0))]);
    d.frame(Vec::new());
    assert_eq!(plays(&mut d, 12), [0, 4, 7]);

    d.tap(name);
    assert_eq!(d.said().as_deref(), Some(Text::ChordsOff.name()));
    assert_eq!(plays(&mut d, 12), [0]);
    d.tap(name);
    assert_eq!(plays(&mut d, 12), [0, 4, 7], "the chord it had");
    assert!(!d.can_undo(), "playing is no edit");
}

/// S1: a held key plays on as it sounds: up and down bend it, left and
/// right play it softer and harder; no edit, and the pads stay keys.
#[test]
fn a_held_key_bends_up_and_down_and_swells_across() {
    let mut d = Driver::new();
    d.focus_track("Bass");
    let low = d.pads()[12];
    d.tap(Text::ChromaticPads.name());
    d.frame(Vec::new());
    d.sent();
    d.fingers(&[(5, Phase::Down, low)]);
    let (slot, _, pitch, _) = d.sent()[0];
    d.fingers(&[(5, Phase::Move, low + vec2(0.0, -40.0))]);
    let shapes = std::mem::take(&mut d.shapes);
    let bend = shapes.iter().find(|s| s.1 == Expr::Pitch).expect("a bend");
    assert_eq!((bend.0, bend.2), (slot, pitch), "the note held");
    assert!(
        bend.3 > 0.0 && bend.3 <= 2.0 / 12.0,
        "up, a tone at most: {}",
        bend.3
    );
    d.fingers(&[(5, Phase::Move, low + vec2(-60.0, 40.0))]);
    let shapes = std::mem::take(&mut d.shapes);
    let value = |e| shapes.iter().find(|s| s.1 == e).expect("sent").3;
    assert!(value(Expr::Pitch) < 0.0, "down");
    assert!(value(Expr::Gain) < 1.0, "softer");
    d.fingers(&[(5, Phase::Up, low)]);
    assert_eq!(d.sent(), vec![(slot, false, pitch, 0.0)]);
    assert!(!d.can_undo(), "playing is no edit");
    assert_eq!(d.keys().len(), 16);
}

/// S1: under Hold, lifted keys keep sounding until Hold goes off or
/// another track is focused; a key from the keyboard plays a tap's length.
#[test]
fn hold_latches_keys_until_it_goes_off() {
    let mut d = Driver::new();
    d.focus_track("Bass");
    let low = d.pads()[12];
    d.tap(Text::ChromaticPads.name());
    d.tap(Text::HoldNotes.name());
    assert!(d.on(Text::HoldNotes.name()));
    d.sent();
    d.fingers(&[(5, Phase::Down, low)]);
    d.fingers(&[(5, Phase::Up, low)]);
    assert_eq!(d.sent().len(), 1, "latched");
    d.tap(Text::HoldNotes.name());
    let off = d.sent();
    assert!(off.len() == 1 && !off[0].1, "let go with Hold");

    d.tap(Text::HoldNotes.name());
    d.fingers(&[(5, Phase::Down, low)]);
    d.fingers(&[(5, Phase::Up, low)]);
    d.sent();
    d.focus_track("Lead");
    assert!(!d.on(Text::HoldNotes.name()), "another track");
    assert_eq!(d.sent().iter().filter(|n| !n.1).count(), 1);

    d.focus_track("Bass");
    d.assist(&Text::PlayNote.with("C3"), Action::Click, None);
    assert_eq!(d.sent().iter().filter(|n| n.1).count(), 1);
    d.idle(400.0);
    assert_eq!(
        d.sent().iter().filter(|n| !n.1).count(),
        1,
        "a tap's length"
    );
}

#[test]
fn the_keyboard_mutes_and_solos_the_focused_track_at_once() {
    let mut d = Driver::new();
    let (first, second) = {
        let tracks = d.app.session().project().tracks();
        (tracks[0].name.clone(), tracks[1].name.clone())
    };
    d.key("KeyM", Modifiers::SHIFT);
    assert_eq!((d.silent(0), d.silent(1)), (true, false));
    assert_eq!(d.said(), Some(Text::MuteSaid.with(&first)));
    d.key("Digit2", Modifiers::NONE);
    d.key("KeyS", Modifiers::SHIFT);
    assert_eq!(d.said(), Some(Text::SoloSaid.with(&second)));
    assert_eq!((d.silent(0), d.silent(1), d.silent(2)), (true, false, true));
    d.key("KeyS", Modifiers::SHIFT);
    assert_eq!(d.said(), Some(Text::OnSaid.with(&second)));
    assert!(!d.silent(0), "a solo cleared the mute");
    assert!(!d.silent(2), "and every track plays again");

    // The engine plays on: a mute waits for no bar.
    d.key("Space", Modifiers::NONE);
    d.hear(4_800);
    d.key("KeyM", Modifiers::SHIFT);
    assert!(d.silent(1));
    // A new engine starts as the player left the old one.
    let patch = Patch::from_json(&d.app.patch().unwrap(), &confu_modules::MODULES).unwrap();
    d.engine = Engine::with_patch(&confu_modules::MODULES, 48_000.0, 128, &patch);
    assert!(d.silent(1) && !d.silent(0));
}
