//! Tests of the console in hand: where several show, the last one touched has
//! the keyboard.

use super::*;

/// The whole set side by side.
fn decks() -> Driver {
    let mut d = Driver::sized(vec2(1920.0, 906.0));
    d.frame(Vec::new());
    d.tap("Decks");
    d.frame(Vec::new());
    d
}

/// A finger on a console takes it in hand without moving the view; then
/// the groovebox's own keys play only while it is the one, and the ones the
/// studio shares always do.
#[test]
fn the_console_touched_last_has_the_keyboard() {
    let mut d = decks();
    let jog = d.centre("Jog wheel");
    d.tap(&Text::Pad.with(2));
    assert!(d.on("GROOVER"));
    let area = |d: &Driver| d.shows("Bass level");
    d.key("KeyE", Modifiers::NONE);
    assert!(area(&d), "its keys work beside the others");
    d.key("KeyQ", Modifiers::NONE);
    assert!(!area(&d));

    d.tap("Slip");
    assert!(d.on("PLAYER") && !d.on("GROOVER"));
    assert!(
        (d.centre("Jog wheel") - jog).length() < 0.5,
        "nothing moves"
    );
    d.key("KeyE", Modifiers::NONE);
    assert!(!area(&d), "the groovebox's keys rest");
    let muted = d.app.session().project().clone();
    d.key("KeyM", Modifiers::SHIFT);
    assert_eq!(*d.app.session().project(), muted);

    d.key("Space", Modifiers::NONE);
    assert!(d.playing(), "one clock for the studio");
    d.key("Space", Modifiers::NONE);
    d.key("KeyZ", Modifiers::COMMAND);
    assert_ne!(
        *d.app.session().project(),
        muted,
        "the pad's step is undone"
    );

    d.tap(&Text::Pad.with(3));
    assert!(d.on("GROOVER"));
    d.key("KeyE", Modifiers::NONE);
    assert!(area(&d));
}

/// The keys under the consoles, a tape and the bench take nothing in hand.
#[test]
fn only_a_console_is_taken_in_hand() {
    let mut d = decks();
    d.tap("Slip");
    d.idle(500.0);
    let bench = pos2(12.0, 450.0);
    d.tap_at(bench);
    d.frame(Vec::new());
    assert!(d.on("PLAYER"));
    d.tap(Text::ZoomIn.name());
    assert!(d.on("PLAYER"));
}
