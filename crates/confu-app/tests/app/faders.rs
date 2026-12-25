//! Tests of faders: drag, wheel, multi-touch, screen reader and keys.

use super::*;

/// The wheel steps a fader, up raising it; a drag in the middle of a turn
/// takes the fader over as its own undo step.
#[test]
fn the_wheel_steps_a_fader_and_a_drag_takes_over() {
    let mut d = Driver::in_mixer();
    let label = d.level(0);
    let at = d.centre(&label);
    let before = d.mixer("ch1_gain");
    d.wheel(at, vec2(0.0, -40.0));
    let down = d.mixer("ch1_gain");
    assert!(down < before, "{before} → {down}");
    d.wheel(at, vec2(0.0, 80.0));
    let up = d.mixer("ch1_gain");
    assert!(up > before, "{before} → {up}");

    d.drag_by(&label, vec2(0.0, 120.0));
    assert!(d.mixer("ch1_gain") < down - 1.0, "the drag moved it");
    d.key("KeyZ", Modifiers::COMMAND);
    assert_eq!(d.mixer("ch1_gain").to_bits(), up.to_bits(), "the drag");
    d.key("KeyZ", Modifiers::COMMAND);
    assert_eq!(d.mixer("ch1_gain").to_bits(), before.to_bits(), "the turn");
}

/// D2: the newest finger on a fader takes over from where it stands, with
/// no jump; the earlier one goes idle; the whole hold is one step. A tap
/// that does not move leaves no step at all.
#[test]
fn pattern_d2_a_second_finger_takes_over_a_fader_in_one_step() {
    let mut d = Driver::in_mixer();
    let label = d.level(0);
    let at = d.centre(&label);
    d.fingers(&[(10, Phase::Down, at)]);
    d.fingers(&[(10, Phase::Up, at)]);
    assert!(!d.can_undo(), "a tap changes nothing");

    let before = d.mixer("ch1_gain");
    d.fingers(&[(10, Phase::Down, at)]);
    d.fingers(&[(10, Phase::Move, at + vec2(0.0, 40.0))]);
    let first = d.mixer("ch1_gain");
    assert!(first < before - 1.0, "{before} → {first}");
    d.fingers(&[(11, Phase::Down, at + vec2(0.0, -30.0))]);
    assert_eq!(d.mixer("ch1_gain").to_bits(), first.to_bits(), "no jump");
    d.fingers(&[
        (10, Phase::Move, at + vec2(0.0, 90.0)),
        (11, Phase::Move, at + vec2(0.0, -50.0)),
    ]);
    let second = d.mixer("ch1_gain");
    assert!(
        second > first,
        "the newest finger drives: {first} → {second}"
    );
    d.fingers(&[
        (11, Phase::Up, at),
        (10, Phase::Move, at + vec2(0.0, 120.0)),
    ]);
    assert_eq!(
        d.mixer("ch1_gain").to_bits(),
        second.to_bits(),
        "the earlier finger stays idle until it lifts"
    );
    d.fingers(&[(10, Phase::Up, at)]);
    d.key("KeyZ", Modifiers::COMMAND);
    assert_eq!(d.mixer("ch1_gain").to_bits(), before.to_bits());
    assert!(!d.can_undo(), "one step");
}

/// D2: fingers on two faders move both at once, each its own step.
#[test]
fn pattern_d2_two_faders_move_at_once() {
    let mut d = Driver::in_mixer();
    let bass = d.track("Bass");
    let (a, b) = (d.centre(&d.level(0)), d.centre(&d.level(bass)));
    let before = (d.mixer("ch1_gain"), d.mixer("ch2_gain"));
    d.fingers(&[(10, Phase::Down, a), (11, Phase::Down, b)]);
    for k in 1..=4 {
        let dy = 10.0 * k as f32;
        d.fingers(&[
            (10, Phase::Move, a + vec2(0.0, dy)),
            (11, Phase::Move, b + vec2(0.0, -dy)),
        ]);
    }
    d.fingers(&[(10, Phase::Up, a), (11, Phase::Up, b)]);
    assert!(d.mixer("ch1_gain") < before.0 && d.mixer("ch2_gain") > before.1);
    d.key("KeyZ", Modifiers::COMMAND);
    d.key("KeyZ", Modifiers::COMMAND);
    assert_eq!(d.mixer("ch1_gain").to_bits(), before.0.to_bits());
    assert_eq!(d.mixer("ch2_gain").to_bits(), before.1.to_bits());
}

/// D2: when the system takes a finger, or the window loses the focus, the
/// fader goes back to where the finger found it and no step remains.
#[test]
fn pattern_d2_a_cancelled_finger_puts_the_fader_back() {
    let mut d = Driver::in_mixer();
    let at = d.centre(&d.level(0));
    let before = d.mixer("ch1_gain");
    d.fingers(&[
        (10, Phase::Down, at),
        (10, Phase::Move, at + vec2(0.0, 60.0)),
    ]);
    assert!(d.mixer("ch1_gain") < before - 1.0);
    d.fingers(&[(10, Phase::Cancel, at)]);
    assert_eq!(d.mixer("ch1_gain").to_bits(), before.to_bits());
    assert!(!d.can_undo());

    d.down(at);
    d.moved(at + vec2(0.0, 60.0));
    d.frame(vec![Event::WindowFocused(false)]);
    assert_eq!(d.mixer("ch1_gain").to_bits(), before.to_bits());
    d.moved(at + vec2(0.0, 90.0));
    d.up(at);
    assert_eq!(d.mixer("ch1_gain").to_bits(), before.to_bits(), "spent");
    assert!(!d.can_undo());
}

/// A screen reader steps a fader along its travel and sets it outright.
#[test]
fn a_screen_reader_moves_a_fader() {
    let mut d = Driver::in_mixer();
    let label = d.level(0);
    let before = d.mixer("ch1_gain");
    d.assist(&label, Action::Increment, None);
    let up = d.mixer("ch1_gain");
    assert!(up > before && up - before < 1.0, "{before} → {up}");
    d.assist(
        &label,
        Action::SetValue,
        Some(ActionData::NumericValue(-12.0)),
    );
    assert_eq!(d.mixer("ch1_gain"), -12.0);
    d.frame(Vec::new());
    assert_eq!(d.node(&label).numeric_value(), Some(-12.0));
}

/// Every control a finger can reach is at least the tokens' least target
/// across and down.
#[test]
fn every_control_takes_a_finger() {
    let d = Driver::new();
    let least = Tokens::built_in(STUDIO).expect("tokens").sizes.touch_min;
    let mut seen = 0;
    for (_, node) in d
        .nodes
        .iter()
        .filter(|(_, n)| n.supports_action(Action::Focus))
    {
        let b = node.bounds().expect("a control has bounds");
        let (w, h) = (b.width() as f32, b.height() as f32);
        assert!(w >= least && h >= least, "{:?} is {w} by {h}", d.name(node));
        seen += 1;
    }
    assert!(seen >= 10, "{seen} controls");
    // One owner per finger: no two controls share a point.
    let controls: Vec<_> = (d.nodes.iter().map(|(_, n)| n))
        .filter(|n| n.supports_action(Action::Focus))
        .map(|n| (d.name(n), n.bounds().expect("bounds")))
        .collect();
    for (i, (a, ra)) in controls.iter().enumerate() {
        for (b, rb) in &controls[i + 1..] {
            let inter = ra.intersect(*rb);
            assert!(
                inter.width() <= 0.0 || inter.height() <= 0.0,
                "{a:?} overlaps {b:?}"
            );
        }
    }
}

/// D3: keys run the transport and the history, by their place on the
/// keyboard.
#[test]
fn pattern_d3_keys_play_and_undo() {
    let mut d = Driver::in_mixer();
    d.key("Space", Modifiers::NONE);
    assert!(d.playing() && d.engine.playing(), "Space plays");
    d.key("Space", Modifiers::NONE);
    assert!(!d.playing(), "and pauses");
    let kick = d.track("Kick");
    d.drag_by(&d.level(kick), vec2(0.0, -30.0));
    let moved = d.mixer("ch1_gain");
    d.key("KeyZ", Modifiers::COMMAND);
    assert!(
        !d.can_undo() && d.mixer("ch1_gain") != moved,
        "the command key and Z undo"
    );
    d.key("KeyZ", Modifiers::COMMAND | Modifiers::SHIFT);
    assert_eq!(d.mixer("ch1_gain"), moved, "and with Shift redo");
}

/// D3: a focused control keeps the keys it presses and moves with, and a
/// field being typed in keeps every key.
#[test]
fn pattern_d3_a_focused_control_keeps_its_keys() {
    let mut d = Driver::new();
    // With the focus on Play, Space presses it once, not once for the
    // button and once for the keymap.
    d.focus_on(Text::Play.name());
    d.key("Space", Modifiers::NONE);
    assert!(d.playing(), "one press, so playing");
    d.key("Space", Modifiers::NONE);
    assert!(!d.playing());
    // The rest stay the keymap's: Shift Space starts over, Shift M mutes
    // the selected track, Alt and the arrows move it.
    d.key("Space", Modifiers::SHIFT);
    assert!(d.playing());
    d.key("Space", Modifiers::NONE);
    let before = names(&d);
    d.key("KeyM", Modifiers::SHIFT);
    assert!(d.silent(0));
    d.key("ArrowRight", Modifiers::ALT);
    assert_eq!(names(&d)[1], before[0]);

    let mut d = Driver::new();
    d.focus_on("Tempo");
    d.key("Space", Modifiers::NONE);
    assert!(!d.playing(), "Space on the tempo is a tap on it");
}

/// TOUCH: a double tap on a fader or a knob puts it back to its default, in
/// one undo step; one tap, two slow ones, or a tap and a drag do not.
#[test]
fn a_double_tap_puts_a_fader_and_a_knob_back_to_their_defaults() {
    let mut d = Driver::in_mixer();
    let label = d.level(0);
    for (grip, param) in [
        (label.clone(), "ch1_gain"),
        (Text::PanOf.with(d.strip(0)), "ch1_pan"),
    ] {
        let of = descriptor("confu.mixer").expect("the mixer").params;
        let of = of.iter().find(|p| p.id == param).expect("a param");
        d.drag_by(&grip, vec2(0.0, 24.0));
        let moved = d.mixer(param);
        assert_ne!(moved, of.default, "{param}");
        d.later(400.0);
        d.tap(&grip);
        d.later(400.0);
        d.tap(&grip);
        assert_eq!(d.mixer(param), moved, "two slow taps are two taps");
        d.later(400.0);
        d.tap(&grip);
        d.tap(&grip);
        assert_eq!(d.mixer(param), of.default, "{param}");
        d.key("KeyZ", Modifiers::COMMAND);
        assert_eq!(d.mixer(param), moved, "one step back");
        d.later(400.0);
        d.tap(&grip);
        d.drag_by(&grip, vec2(0.0, 24.0));
        assert!(![of.default, moved].contains(&d.mixer(param)), "a drag");
        d.later(400.0);
    }
}

/// The player's and the mixer's own faders do the same: they start in the
/// middle, and go back there.
#[test]
fn a_double_tap_puts_a_face_s_fader_back_where_it_starts() {
    let mut d = Driver::sized(vec2(1400.0, 900.0));
    d.frame(Vec::new());
    d.tap("MIXER");
    d.frame(Vec::new());
    let name = Text::MixerCrossfader.name();
    let at = |d: &Driver| d.node(name).numeric_value().expect("a value");
    let start = at(&d);
    d.drag_by(name, vec2(40.0, 0.0));
    d.frame(Vec::new());
    assert_ne!(at(&d), start);
    d.later(400.0);
    d.tap(name);
    d.tap(name);
    d.frame(Vec::new());
    assert_eq!(at(&d), start);
}
