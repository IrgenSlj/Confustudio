//! The Dice sheet: a rhythm put on the pads, and how the steps vary.

use super::*;

/// Opens the sheet: it shows in the frame after the tap's.
fn open(d: &mut Driver) {
    d.tap(Text::Dice.name());
    d.frame(Vec::new());
    d.frame(Vec::new());
}

/// seq.generators: the Dice key opens a sheet that puts a rhythm on the
/// track's steps, one undo step, and opens again with the same rhythm.
#[test]
fn seq_generators_put_a_rhythm_on_the_pads_in_one_undo_step() {
    let mut d = Driver::new();
    d.focus_track("Kick");
    let on = |d: &Driver| -> Vec<usize> { (0..16).filter(|&n| d.step_at(n).is_some()).collect() };
    let was = on(&d);
    open(&mut d);
    d.tap(&format!("{}: {}", Text::DiceHits.name(), Text::More.name()));
    d.tap(&format!("{}: {}", Text::DiceTurn.name(), Text::More.name()));
    assert_eq!(on(&d), was, "nothing is written yet");
    d.tap(Text::DicePut.name());
    d.frame(Vec::new());
    let even = on(&d);
    assert_eq!(even, [1, 5, 8, 11, 14], "five of sixteen, one later");

    d.tap(&format!(
        "{}: {}",
        Text::DiceRhythm.name(),
        Text::Even.name()
    ));
    d.tap(Text::DiceRoll.name());
    d.tap(Text::DicePut.name());
    d.frame(Vec::new());
    let random = on(&d);
    assert_eq!(random.len(), 5);
    assert_ne!(random, even);
    d.tap(Text::DicePut.name());
    d.frame(Vec::new());
    assert_eq!(on(&d), random, "the drawing is what lands");
    d.key("Escape", Modifiers::NONE);
    d.frame(Vec::new());
    open(&mut d);
    d.tap(Text::DicePut.name());
    d.frame(Vec::new());
    assert_eq!(on(&d), random, "the roll is kept");
    d.key("Escape", Modifiers::NONE);
    d.key("KeyZ", Modifiers::COMMAND);
    d.frame(Vec::new());
    assert_eq!(on(&d), even, "the same rhythm again was no step");
    d.key("KeyZ", Modifiers::COMMAND);
    d.frame(Vec::new());
    assert_eq!(on(&d), was);
}

/// seq.variation: an amount varies how the steps play, not the steps; a new
/// roll is one undo step; the key is lit while they vary.
#[test]
fn seq_variation_is_set_on_the_sheet_and_lights_the_key() {
    let mut d = Driver::new();
    d.focus_track("Bass");
    assert!(!d.on(Text::Dice.name()));
    let vary = |d: &Driver| {
        let (session, selection) = (d.app.session(), d.app.session().selection());
        let pattern = session.project().pattern(selection.pattern()).unwrap();
        pattern
            .sequence(selection.track().unwrap())
            .unwrap()
            .dice
            .vary
    };
    let steps: Vec<_> = (0..16).map(|n| d.step_at(n)).collect();
    open(&mut d);
    let idle = format!("{}: {}", Text::DiceVary.name(), Text::Off.name());
    assert!(!d.enabled(&idle), "nothing to vary yet");
    let more = format!("{}: {}", Text::DiceVelocity.name(), Text::More.name());
    d.tap(&more);
    d.tap(&more);
    d.frame(Vec::new());
    let first = vary(&d).expect("it varies");
    assert!((first.velocity - 0.2).abs() < 1e-9 && first.timing == 0.0);
    d.tap(Text::DiceVary.name());
    d.frame(Vec::new());
    let second = vary(&d).expect("it varies");
    assert_ne!(first.seed, second.seed);
    assert_eq!(steps, (0..16).map(|n| d.step_at(n)).collect::<Vec<_>>());
    d.key("Escape", Modifiers::NONE);
    assert!(d.on(Text::Dice.name()));
    d.key("KeyZ", Modifiers::COMMAND);
    d.frame(Vec::new());
    assert_eq!(vary(&d), Some(first), "a new roll is one undo step");
}
