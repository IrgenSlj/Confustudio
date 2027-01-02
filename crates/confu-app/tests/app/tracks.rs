//! Tests of track keys: select, mute, play and drag a track.

use super::*;

/// D1, D2: a track key selects its track; a double tap mutes it at the
/// next bar while the song plays, and at once with Shift.
#[test]
fn a_track_key_selects_and_a_double_tap_mutes_at_the_next_bar() {
    let mut d = Driver::new();
    let names = names(&d);
    let seq = d.app.session().project().tracks()[1].seq;
    d.tap(&names[1]);
    assert_eq!(d.app.session().selection().track(), Some(seq));
    assert_eq!(d.node(&names[1]).toggled(), Some(Toggled::True));
    assert!(!d.app.session().mutes().muted(seq), "one tap only selects");

    d.later(400.0);
    d.key("Space", Modifiers::NONE);
    d.hear(4_800);
    d.tap(&names[1]);
    d.tap(&names[1]);
    assert!(d.app.session().mutes().muted(seq));
    let said = Text::MuteSaid.with(&names[1]);
    assert_eq!(d.said(), Some(Text::AtNextBar.with(said)));
    assert!(!d.silent(1), "it waits for the bar");
    let bar = 4.0 * 60.0 / d.engine.tempo() * 48_000.0;
    d.hear(bar as usize);
    assert!(d.silent(1), "and lands on it");
    assert!(!d.silent(0));

    // With Shift, at once.
    d.later(400.0);
    d.frame(vec![Event::ModifiersChanged(Modifiers::SHIFT)]);
    d.tap(&names[1]);
    d.tap(&names[1]);
    d.frame(vec![Event::ModifiersChanged(Modifiers::NONE)]);
    assert!(!d.silent(1));
    assert!(!d.can_undo(), "mutes are the performance's, not edits");
}

/// B6: a keyboard plays the selected track: the engine is told each
/// selection, and a new engine is told it again.
#[test]
fn a_keyboard_plays_the_selected_track() {
    let mut d = Driver::new();
    let names = names(&d);
    let seq = d.app.session().project().tracks()[1].seq;
    assert_eq!(d.selected.len(), 1, "the first engine is told at once");
    d.tap(&names[1]);
    assert_eq!(d.selected.last(), Some(&Some(seq)));
    let told = d.selected.len();
    d.frame(Vec::new());
    assert_eq!(d.selected.len(), told, "only a change is sent");

    let patch = Patch::from_json(&d.app.patch().unwrap(), &confu_modules::MODULES).unwrap();
    d.engine = Engine::with_patch(&confu_modules::MODULES, 48_000.0, 128, &patch);
    assert_eq!(d.hear(4_800), 0.0, "a new engine starts silent");
    d.engine.receive_midi(0, 0, &[0x90, 60, 127]);
    assert!(d.hear(4_800) > 0.01, "a key on any channel plays the track");
    assert_eq!(d.selected.last(), Some(&Some(seq)));
}

/// D2: a finger resting on a track key lifts it; where it lets go the
/// track goes, in one undo step. One that slides first moves nothing.
#[test]
fn holding_a_track_key_drags_the_track_in_one_undo_step() {
    let mut d = Driver::new();
    let before = names(&d);
    let from = d.centre(&before[1]);
    let pitch = d.centre(&before[2]).x - from.x;

    // Slid at once: a scroll, nothing more.
    d.fingers(&[(10, Phase::Down, from)]);
    d.fingers(&[(10, Phase::Move, from + vec2(2.0 * pitch, 0.0))]);
    d.idle(500.0);
    d.fingers(&[(10, Phase::Up, from + vec2(2.0 * pitch, 0.0))]);
    assert_eq!(names(&d), before);
    assert!(d.app.session().selection().track() != Some(d.app.session().project().tracks()[1].seq));

    d.fingers(&[(11, Phase::Down, from)]);
    d.idle(450.0);
    for k in 1..=8 {
        let to = from + vec2(2.2 * pitch * k as f32 / 8.0, 0.0);
        d.fingers(&[(11, Phase::Move, to)]);
    }
    d.fingers(&[(11, Phase::Up, from + vec2(2.2 * pitch, 0.0))]);
    let mut moved = before.clone();
    let lifted = moved.remove(1);
    moved.insert(3, lifted);
    assert_eq!(names(&d), moved);
    d.key("KeyZ", Modifiers::COMMAND);
    assert_eq!(names(&d), before, "one step");
}

/// The track keys for keys and assistive tools: Tab reaches them, the
/// arrows walk the tracks, Alt and the arrows move one, a click selects.
#[test]
fn the_track_keys_answer_keys_and_assistive_tools() {
    let mut d = Driver::new();
    let before = names(&d);
    let seq = |d: &Driver, n: usize| d.app.session().project().tracks()[n].seq;
    d.assist(&before[2], Action::Click, None);
    assert_eq!(d.app.session().selection().track(), Some(seq(&d, 2)));

    d.focus_on(&before[0]);
    d.key("ArrowRight", Modifiers::NONE);
    assert_eq!(d.app.session().selection().track(), Some(seq(&d, 1)));
    d.frame(Vec::new());
    let focused = (d.nodes.iter()).find(|(id, _)| Some(*id) == d.focus);
    assert_eq!(
        focused.and_then(|(_, n)| d.name(n)),
        Some(before[1].clone())
    );

    // Alt and the arrows move the focused key's track, and the focus
    // goes with it.
    d.key("ArrowRight", Modifiers::ALT);
    let mut moved = before.clone();
    moved.swap(1, 2);
    assert_eq!(names(&d), moved);
    d.frame(Vec::new());
    let focused = (d.nodes.iter()).find(|(id, _)| Some(*id) == d.focus);
    assert_eq!(
        focused.and_then(|(_, n)| d.name(n)),
        Some(before[1].clone())
    );
    assert!(!d.playing(), "Space and Enter stay the key's");
    d.key("Enter", Modifiers::NONE);
    d.key("Space", Modifiers::NONE);
    assert!(!d.playing());
}
