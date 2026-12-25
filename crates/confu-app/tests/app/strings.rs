//! The Strings, from the picker to a plucked step and a sound of ours.

use super::*;

#[test]
fn instruments_strings_play_bowed_with_one_step_plucked() {
    let phone = vec2(375.0, 812.0);
    let mut d = Driver::sized(phone);
    d.key("Insert", Modifiers::NONE);
    d.frame(Vec::new());
    d.tap("Strings");
    d.frame(Vec::new());
    assert_eq!(d.node(Text::InstrumentDrawer.name()).role(), Role::Dialog);
    d.tap("Audition track Strings");
    assert!(d.hear(4096) > 0.001, "the track cap plays Strings");

    // The next sound of ours is the viola; a key makes it a cello.
    d.tap(&Text::NextPreset.with("Strings"));
    d.frame(Vec::new());
    assert!(d.on("Instrument: Viola"));
    d.tap("Instrument: Cello");
    d.frame(Vec::new());
    assert!(d.on("Instrument: Cello") && !d.on("Instrument: Violin"));

    // One held step is plucked, the rest stay bowed.
    let (close, open) = (Text::ClosePanel.name(), Text::InstrumentKey.name());
    d.tap(close);
    d.frame(Vec::new());
    let step = d.pad(0);
    d.tap_at(step);
    d.fingers(&[(1, Phase::Down, step)]);
    d.idle(400.0);
    d.fingers(&[(1, Phase::Up, step)]);
    d.tap(open);
    d.frame(Vec::new());
    // Between the knobs: over one, the wheel turns it.
    for _ in 0..30 {
        if !d.shows("Stroke: Pluck") {
            d.wheel(pos2(187.0, 570.0), vec2(0.0, -40.0));
            d.frame(Vec::new());
        }
    }
    d.tap("Stroke: Pluck");
    d.frame(Vec::new());
    assert_eq!(d.step_at(0).unwrap().locks, [("stroke".into(), 1.0)]);
    d.tap(Text::Done.name());
    d.frame(Vec::new());
    assert!(d.on("Stroke: Bow"));
}

#[test]
fn instruments_a_sections_grip_stays_under_the_keys_above_it() {
    let mut d = Driver::sized(vec2(375.0, 812.0));
    d.key("Insert", Modifiers::NONE);
    d.frame(Vec::new());
    d.tap("Strings");
    d.frame(Vec::new());
    let (grip, bar) = (
        Text::MoveSection.with("Tone"),
        Text::NextPreset.with("Strings"),
    );
    let top = d.node(&bar).bounds().expect("the sounds' bar").y1;
    let mut seen = 0;
    // The face goes up under the bar, a little at a time.
    for _ in 0..30 {
        d.wheel(pos2(270.0, 570.0), vec2(0.0, -20.0));
        d.frame(Vec::new());
        if d.shows(&grip) {
            seen += 1;
            let at = d.node(&grip).bounds().expect("bounds").y0;
            assert!(at >= top, "the grip at {at}, over the bar's foot at {top}");
        }
    }
    assert!((1..30).contains(&seen), "it went out of sight: {seen}");
}
