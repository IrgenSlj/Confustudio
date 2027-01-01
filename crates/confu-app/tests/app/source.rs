//! Tests of the selector at the top of a mixer's channel: its own deck or
//! the device's input.

use super::desk::mixing_in;
use super::*;
use confu_app::Ask;

/// The mixer of two channels, on the bench and playing.
fn mixing() -> Driver {
    mixing_in(vec2(1400.0, 1400.0))
}

/// Chooses `row` in the list of the channel `n`.
fn choose(d: &mut Driver, n: u8, row: &str) {
    d.tap(&format!("Channel {n} input"));
    d.frame(Vec::new());
    d.tap(row);
    d.frame(Vec::new());
}

/// The loudest of `blocks` of the left side, with `level` at the input.
fn loudest(d: &mut Driver, blocks: usize, level: f32) -> f32 {
    let input = [[level; 128]; 2];
    let mut most = 0.0_f32;
    for _ in 0..blocks {
        let [mut l, mut r, mut cl, mut cr] = [[0.0; 128]; 4];
        (d.engine).process_live([&input[0], &input[1]], [&mut l, &mut r], [&mut cl, &mut cr]);
        most = l.iter().fold(most, |most, x| most.max(x.abs()));
    }
    most
}

#[test]
fn a_channel_takes_the_input_in_place_of_its_deck_and_gives_it_back() {
    let mut d = mixing();
    d.app.asks();
    assert!(loudest(&mut d, 300, 0.0) > 0.05, "the song plays");
    let loads = d.loads;
    choose(&mut d, 1, "INPUT");
    assert_eq!(d.app.asks(), Some(Ask::Input(true)));
    assert_eq!(d.loads, loads, "the deck plays on until the input is open");

    d.app.input(Some(12.4));
    d.frame(Vec::new());
    assert_eq!(d.loads, loads + 1);
    loudest(&mut d, 100, 0.0);
    assert!(
        loudest(&mut d, 300, 0.5) < 1e-4,
        "it waits behind a closed fader"
    );
    d.drag_by("Channel 1 fader", vec2(0.0, -300.0));
    loudest(&mut d, 100, 0.0);
    assert!(loudest(&mut d, 300, 0.0) < 1e-3, "its deck is not heard");
    assert!(loudest(&mut d, 20, 0.5) > 0.1, "the input is");

    d.tap("Channel 1 input");
    d.frame(Vec::new());
    assert!(d.shows("INPUT, 12 ms late"));
    d.tap("GROOVER");
    d.frame(Vec::new());
    assert_eq!(d.app.asks(), Some(Ask::Input(false)));
    loudest(&mut d, 100, 0.0);
    assert!(loudest(&mut d, 300, 0.0) > 0.05, "the song is back");
}

#[test]
fn an_input_refused_or_gone_leaves_the_channel_to_its_deck() {
    let mut d = mixing();
    let loads = d.loads;
    choose(&mut d, 1, "INPUT");
    d.app.input(None);
    d.frame(Vec::new());
    assert_eq!(d.loads, loads, "a no changes nothing");
    choose(&mut d, 1, "INPUT");
    d.app.input(Some(10.0));
    d.frame(Vec::new());
    d.app.input(None);
    d.frame(Vec::new());
    d.drag_by("Channel 1 fader", vec2(0.0, -300.0));
    loudest(&mut d, 100, 0.0);
    assert!(loudest(&mut d, 300, 0.0) > 0.05);
}

/// An answer that comes after the person went back to the deck is not heard.
#[test]
fn a_late_yes_does_not_bring_the_input_in() {
    let mut d = mixing();
    let loads = d.loads;
    choose(&mut d, 1, "INPUT");
    choose(&mut d, 1, "GROOVER");
    assert_eq!(d.app.asks(), Some(Ask::Input(false)));
    d.app.input(Some(10.0));
    d.frame(Vec::new());
    assert_eq!(d.loads, loads);
}

/// The list shuts with no choice by its own key, and the selector says what
/// its channel hears.
#[test]
fn the_selector_opens_its_list_and_shuts_it() {
    let mut d = mixing();
    let key = "Channel 1 input";
    let on = |d: &Driver| d.node(key).toggled() == Some(Toggled::True);
    assert!(!d.node(key).is_disabled() && !on(&d));
    d.tap(key);
    d.frame(Vec::new());
    assert!(d.shows("INPUT") && d.node(key).is_expanded() == Some(true));
    d.tap(key);
    d.frame(Vec::new());
    assert!(!d.shows("INPUT") && d.node(key).is_expanded() == Some(false));
    assert_eq!(d.app.asks(), None);
    choose(&mut d, 2, "INPUT");
    d.app.input(Some(10.0));
    d.frame(Vec::new());
    d.frame(Vec::new());
    assert!(!on(&d));
    assert_eq!(d.node("Channel 2 input").toggled(), Some(Toggled::True));
}

/// A phone draws the whole mixer small; its list is still for a finger.
#[test]
fn a_phone_s_list_has_rows_for_a_finger() {
    let mut d = mixing_in(vec2(390.0, 844.0));
    d.tap("Channel 1 input");
    d.frame(Vec::new());
    let row = d.node("INPUT").bounds().expect("a row");
    let tall = (row.y1 - row.y0) as f32 * d.scale();
    assert!(tall >= 43.9, "{tall} pixels");
}
