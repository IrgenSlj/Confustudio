//! Fine tuning: one dial in the instrument panel, the same for every
//! instrument that plays notes.

use super::*;

/// The panel of the track `name`, open.
fn open(name: &str) -> Driver {
    open_in(name, vec2(1440.0, 1100.0))
}

fn open_in(name: &str, window: Vec2) -> Driver {
    let mut d = Driver::sized(window);
    d.tap(name);
    d.frame(Vec::new());
    d.tap(Text::InstrumentKey.name());
    d.frame(Vec::new());
    assert!(d.shows(Text::ReplaceInstrument.name()));
    d
}

fn cents(d: &Driver, name: &str) -> f64 {
    d.app.session().project().tracks()[d.track(name)].fine
}

#[test]
fn a_drag_tunes_the_track_in_one_undo_and_a_new_instrument_keeps_it() {
    let mut d = open("Lead");
    let fine = Text::TrackFine.name();
    assert_eq!(d.node(fine).value(), Some("0 cents"));
    let at = d.centre(fine);
    d.down(at);
    d.moved(at + vec2(0.0, 12.0));
    d.moved(at + vec2(0.0, 30.0));
    d.up(at + vec2(0.0, 30.0));
    d.frame(Vec::new());
    let tuned = cents(&d, "Lead");
    assert!((-50.0..0.0).contains(&tuned), "down is lower: {tuned}");
    let spoken = format!("{tuned} cents");
    assert_eq!(d.node(fine).value(), Some(spoken.as_str()));

    for key in [
        Text::ReplaceInstrument.name(),
        "AcidLove",
        Text::ConfirmReplace.name(),
    ] {
        d.tap(key);
        d.frame(Vec::new());
    }
    assert_eq!(d.node(fine).value(), Some(spoken.as_str()), "it stays");
    d.key("KeyZ", Modifiers::COMMAND);
    d.key("KeyZ", Modifiers::COMMAND);
    assert_eq!(cents(&d, "Lead"), 0.0, "the instrument, then the drag");
}

/// As two taps on a knob do, by mouse and by finger, in one undo.
#[test]
fn two_taps_put_it_back_to_nought() {
    for window in [vec2(1440.0, 1100.0), vec2(390.0, 844.0)] {
        let mut d = open_in("Bass", window);
        let fine = Text::TrackFine.name();
        let to = Some(ActionData::NumericValue(20.0));
        d.assist(fine, Action::SetValue, to);
        d.frame(Vec::new());
        d.bring(fine);
        let at = d.centre(fine);
        for tap in 1..=2 {
            assert_eq!(cents(&d, "Bass"), 20.0, "before tap {tap}");
            d.fingers(&[(tap, Phase::Down, at)]);
            d.fingers(&[(tap, Phase::Up, at)]);
        }
        d.frame(Vec::new());
        assert_eq!(cents(&d, "Bass"), 0.0);
        d.key("KeyZ", Modifiers::COMMAND);
        assert_eq!(cents(&d, "Bass"), 20.0, "one undo");
    }
}

#[test]
fn fine_tuning_stops_a_whole_key_off_and_drums_have_none() {
    let mut d = open("Bass");
    let fine = Text::TrackFine.name();
    let far = Some(ActionData::NumericValue(180.0));
    d.assist(fine, Action::SetValue, far);
    d.frame(Vec::new());
    assert_eq!(cents(&d, "Bass"), 100.0);
    assert!(!open("Kick").shows(fine));
}

/// A phone's panel is as large as the window, inside a small machine: the
/// finger's own way counts, not the machine's.
#[test]
fn a_finger_on_a_phone_turns_it_as_far_as_its_own_way() {
    let mut d = open_in("Bass", vec2(390.0, 844.0));
    d.bring(Text::TrackFine.name());
    let at = d.centre(Text::TrackFine.name());
    d.fingers(&[(1, Phase::Down, at)]);
    d.fingers(&[(1, Phase::Move, at - vec2(0.0, SLOP + 30.0))]);
    d.fingers(&[(1, Phase::Up, at - vec2(0.0, SLOP + 30.0))]);
    d.frame(Vec::new());
    let tuned = cents(&d, "Bass");
    assert!((10.0..=15.0).contains(&tuned), "30 points up: {tuned}");
}
