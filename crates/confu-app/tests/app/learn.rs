//! MIDI learn: a knob of MIDI gear moved while a finger holds a control turns
//! that control from then on.

use super::*;
use confu_app::midi::Port;

/// Controller `n` of channel 1 goes to `value`, and a frame shows it.
fn send(d: &mut Driver, n: u8, value: u8) -> bool {
    let taken = d.app.knob(1, n, value, d.time * 1000.0);
    d.frame(Vec::new());
    taken
}

/// Holds the control named `label` and moves controller `n` from 60 to 64.
fn learn(d: &mut Driver, label: &str, n: u8) {
    let at = d.centre(label);
    d.down(at);
    assert!(!send(d, n, 60), "one step may be the gear's own unrest");
    assert!(!send(d, n, 61));
    assert!(send(d, n, 64), "a knob that moved is learned");
    d.up(at);
    d.frame(Vec::new());
    d.later(400.0);
}

fn tempo(d: &Driver) -> f64 {
    d.app.session().project().songs()[0].tempo
}

fn undo(d: &mut Driver) {
    d.key("KeyZ", Modifiers::COMMAND);
}

fn learned(d: &Driver) -> usize {
    d.app.session().project().knobs().len()
}

#[test]
fn midi_cc_learn_a_held_control_learns_the_knob_and_follows_it() {
    let mut d = Driver::new();
    let before = tempo(&d);
    assert!(!send(&mut d, 20, 10), "nothing is held");
    assert!(!send(&mut d, 20, 90));
    assert_eq!(learned(&d), 0);

    learn(&mut d, Text::Tempo.name(), 20);
    assert_eq!(learned(&d), 1);
    assert_eq!(tempo(&d), before, "learning turns nothing");

    // From where it is, up to its end with the knob: no jump on the way.
    let mut last = before;
    for value in 65..=127 {
        assert!(send(&mut d, 20, value));
        let now = tempo(&d);
        assert!((0.0..8.0).contains(&(now - last)), "{last} to {now}");
        last = now;
    }
    assert_eq!(last, 240.0);
    send(&mut d, 20, 0);
    assert_eq!(tempo(&d), 40.0);
    d.later(1000.0);
    undo(&mut d);
    assert_eq!(tempo(&d), before, "one turn is one undo step");
    undo(&mut d);
    assert_eq!(learned(&d), 0, "and what it learned is another");
    assert!(!send(&mut d, 20, 40));
    assert_eq!(tempo(&d), before);
}

/// A param is turned as a finger turns it: the engine hears it, and two knobs
/// go at once.
#[test]
fn midi_cc_learn_two_knobs_turn_two_controls_at_once() {
    let mut d = Driver::in_mixer();
    let tracks = ["Bass", "Lead"].map(|name| d.track(name));
    for (knob, track) in (30..).zip(tracks) {
        let fader = d.level(track);
        learn(&mut d, &fader, knob);
    }
    let before = d.app.session().project().clone();
    for value in (0..64).rev() {
        send(&mut d, 30, value);
        send(&mut d, 31, value);
    }
    d.play(1_600);
    for track in tracks {
        let project = d.app.session().project();
        let plays = project.tracks()[track].target;
        let mut voices = project.topology().voices.iter();
        let voice = voices.find(|v| v.instrument.id == plays).unwrap();
        let gain = format!("ch{}_gain", voice.channel + 1);
        assert_eq!(d.mixer(&gain), -60.0, "{gain} is shut");
    }
    d.later(1000.0);
    undo(&mut d);
    undo(&mut d);
    assert_eq!(*d.app.session().project(), before, "a step for each knob");
}

/// A second controller in the same hold is the first one's fine value; a
/// finger on the control has it; and a finger on another control takes no
/// knob the song has already.
#[test]
fn midi_cc_learn_a_hold_learns_one_knob_and_a_finger_goes_first() {
    let mut d = Driver::new();
    let label = Text::Tempo.name();
    let at = d.centre(label);
    d.down(at);
    for value in [10, 20, 30] {
        send(&mut d, 20, value);
        send(&mut d, 52, value * 2);
    }
    assert_eq!(learned(&d), 1);
    let before = tempo(&d);
    assert!(send(&mut d, 20, 90));
    assert_eq!(tempo(&d), before, "under a finger");
    d.up(at);
    d.frame(Vec::new());

    let knobs = d.app.session().project().knobs().clone();
    let swing = Text::Swing.name();
    if d.shows(swing) {
        let at = d.centre(swing);
        d.down(at);
        send(&mut d, 20, 10);
        send(&mut d, 20, 60);
        d.up(at);
    }
    assert_eq!(*d.app.session().project().knobs(), knobs);
    // A turn under way leaves its control to a finger at once.
    send(&mut d, 20, 70);
    let at = d.centre(label);
    let from = tempo(&d);
    d.down(at);
    d.moved(at + vec2(0.0, -60.0));
    d.up(at + vec2(0.0, -60.0));
    assert_ne!(tempo(&d), from);
}

/// The settings say what each knob turns, and a tap lets it go.
#[test]
fn midi_cc_learn_the_settings_list_the_knobs() {
    let mut d = Driver::sized(vec2(1440.0, 1400.0));
    let open = |d: &mut Driver| {
        d.key("U", Modifiers::NONE);
        d.frame(Vec::new());
        d.tap(Text::AudioMidi.name());
        d.frame(Vec::new());
    };
    open(&mut d);
    assert!(!d.shows(Text::LearnKnobs.name()), "no gear, no word of it");
    let name = "Keys".to_owned();
    d.app.ports(vec![Port {
        input: true,
        port: 0,
        name,
    }]);
    d.frame(Vec::new());
    d.frame(Vec::new());
    assert!(d.shows(Text::LearnKnobs.name()));
    d.key("Escape", Modifiers::NONE);
    d.frame(Vec::new());
    d.frame(Vec::new());
    learn(&mut d, Text::Tempo.name(), 20);
    open(&mut d);
    let key = format!("{}: Knob 20", Text::Tempo.name());
    assert!(d.shows(&key));
    d.tap(&key);
    d.frame(Vec::new());
    assert_eq!(learned(&d), 0);
    assert!(!d.shows(&key));
}

/// The fine tuning beside the tuner, a track's own, is learned too.
#[test]
fn midi_cc_learn_a_knob_tunes_the_track() {
    let mut d = Driver::new();
    d.focus_track("Bass");
    d.tap(Text::PreviousBank.name());
    d.frame(Vec::new());
    let fine = format!("Bass {}", Text::TrackFine.name());
    learn(&mut d, &fine, 20);
    for value in 65..=127 {
        send(&mut d, 20, value);
    }
    let bass = d.track("Bass");
    assert_eq!(d.app.session().project().tracks()[bass].fine, 100.0);
}
