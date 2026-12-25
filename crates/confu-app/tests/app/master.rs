//! Tests of the keys on the mixer's master strip: Delete or Reset, which
//! asks first, and SHIFT's pages.

use super::returns::{desk, fader, pedals, press, setting};
use super::*;

/// Whether the screen warns with these words first.
fn warned(d: &Driver, words: &str) -> bool {
    (d.nodes.iter().map(|(_, n)| n))
        .filter(|n| n.role() == Role::Alert)
        .any(|n| d.name(n).is_some_and(|name| name.starts_with(words)))
}

/// The tracks, by name.
fn tracks(d: &Driver) -> Vec<String> {
    let tracks = d.app.session().project().tracks();
    tracks.iter().map(|t| t.name.clone()).collect()
}

/// The name of the selected track.
fn selected(d: &Driver) -> String {
    let track = d.app.session().selection().track();
    let tracks = d.app.session().project().tracks();
    let track = tracks.iter().find(|t| Some(t.seq) == track);
    track.expect("a selected track").name.clone()
}

/// D1: Delete asks in its place, the screen says what would go, and Cancel
/// stands where SHIFT was. A second tap on the same spot deletes the track
/// in one undo step.
#[test]
fn delete_asks_in_place_and_a_second_tap_deletes() {
    let mut d = desk();
    press(&mut d, &Text::SelectTrack.with("Bass"));
    let (delete, sure) = (
        Text::DeleteNamed.with("Bass"),
        Text::ConfirmDeleting.with("Bass"),
    );
    let at = d.centre(&delete);
    let shift = d.centre(Text::ShiftFaders.name());
    press(&mut d, &delete);
    assert!(warned(
        &d,
        "Delete Bass? Bass, its patterns and its pedals go"
    ));
    assert!(d.shows(&sure) && !d.shows(&delete));
    assert!(!d.shows(Text::ShiftFaders.name()));
    assert_eq!(d.centre(Text::Cancel.name()), shift);
    let said = d.said();
    assert_eq!(said.as_deref(), Some(Text::SlideLeftToUndo.name()));
    press(&mut d, Text::Cancel.name());
    assert!(d.shows(&delete) && d.shows(Text::ShiftFaders.name()));
    assert!(!warned(&d, "Delete") && !d.can_undo());

    let before = tracks(&d);
    let next = before[before.iter().position(|t| t == "Bass").expect("Bass") + 1].clone();
    d.tap_at(at);
    d.tap_at(at);
    d.frame(Vec::new());
    assert!(!tracks(&d).contains(&"Bass".to_owned()));
    assert_eq!(selected(&d), next, "the next track takes its place");
    assert_eq!(d.said(), Some(Text::DeletedSaid.with("Bass")));
    assert!(!warned(&d, "Delete"));
    d.key("KeyZ", Modifiers::COMMAND);
    d.frame(Vec::new());
    assert!(tracks(&d) == before && !d.can_undo(), "one step back");
}

/// D1: with the master in hand Delete is Reset: the mix goes back to
/// neutral with the tracks' faders 3 dB down and nothing muted, in one
/// undo step; the tracks and the pedals stay. A second reset has nothing
/// to do and says so.
#[test]
fn with_the_master_in_hand_delete_resets_the_mix() {
    let mut d = desk();
    let bass = Text::MuteOf.with("Bass");
    press(&mut d, &bass);
    d.drag_by(&Text::Level.with("Bass"), vec2(0.0, 60.0));
    d.drag_by("Delay Time", vec2(0.0, -30.0));
    let (before, song) = (tracks(&d), d.app.session().project().clone());
    press(&mut d, Text::ClearClips.name());
    let bus = d.app.session().project().topology().bus;
    assert_eq!(d.app.session().selection().block(), Some(bus));
    assert_eq!(d.said().as_deref(), Some(Text::Master.name()));

    press(&mut d, Text::ResetMix.name());
    assert!(warned(&d, "Reset the mix? Faders, EQ, sends"));
    press(&mut d, Text::ConfirmReset.name());
    assert_eq!(d.said().as_deref(), Some(Text::MixReset.name()));
    assert!(!d.on(&bass), "nothing is muted");
    assert_eq!(tracks(&d), before);
    let project = d.app.session().project();
    let topology = project.topology();
    assert_eq!(topology, song.topology(), "every pedal stays");
    for voice in &topology.voices {
        let fader = format!("ch{}_gain", voice.channel + 1);
        assert_eq!(project.param(topology.mixer, &fader), Some(-3.0));
    }
    let delay = topology.return_on(0).expect("return A").effects[0].id;
    assert_eq!(project.params().get(&delay), None, "the pedal's own rest");

    press(&mut d, Text::ResetMix.name());
    press(&mut d, Text::ConfirmReset.name());
    assert_eq!(d.said().as_deref(), Some(Text::MixFresh.name()));
    d.key("KeyZ", Modifiers::COMMAND);
    assert_eq!(d.app.session().project().params(), song.params());
}

/// D1: with a return in hand Delete closes it with its sends, and its
/// track is in hand again; the last track cannot go, and the key says why.
#[test]
fn delete_takes_a_return_but_never_the_last_track() {
    let mut d = desk();
    press(&mut d, &Text::OpenReturn.with('B'));
    press(&mut d, &Text::DeleteNamed.with("B Reverb"));
    assert!(warned(
        &d,
        "Delete B Reverb? Return B Reverb and its pedal go"
    ));
    press(&mut d, &Text::ConfirmDeleting.with("B Reverb"));
    assert!(pedals(&d, 1).is_none() && !d.shows(&fader("Reverb")));
    let name = selected(&d);
    assert!(d.shows(&Text::DeleteNamed.with(&name)), "{name} is in hand");

    while tracks(&d).len() > 1 {
        let name = selected(&d);
        press(&mut d, &Text::DeleteNamed.with(&name));
        press(&mut d, &Text::ConfirmDeleting.with(&name));
    }
    assert!(!d.enabled(Text::LastTrack.name()));
    d.key("Delete", Modifiers::NONE);
    d.frame(Vec::new());
    assert!(!warned(&d, "Delete"));
}

/// D1, F6: the Delete key asks on the mixer and a second press deletes.
/// Escape takes the question back before it shuts a panel, and so does
/// choosing something else or leaving the mixer. 0 takes the master.
#[test]
fn the_keyboard_asks_deletes_and_takes_it_back() {
    let mut d = desk();
    press(&mut d, &Text::SelectTrack.with("Kit"));
    d.key("KeyT", Modifiers::NONE);
    let asks = |d: &mut Driver| {
        d.key("Delete", Modifiers::NONE);
        d.frame(Vec::new());
        warned(d, "Delete")
    };
    let rack = Text::EffectsRack.name();
    assert!(asks(&mut d) && d.shows(rack));
    d.key("Escape", Modifiers::NONE);
    d.frame(Vec::new());
    assert!(!warned(&d, "Delete") && d.shows(rack), "the question first");
    d.key("Escape", Modifiers::NONE);
    d.frame(Vec::new());
    assert!(!d.shows(rack), "then the panel");

    assert!(asks(&mut d));
    press(&mut d, &Text::SelectTrack.with("Bass"));
    assert!(!warned(&d, "Delete"), "something else is in hand");
    assert!(asks(&mut d));
    d.key("KeyQ", Modifiers::NONE);
    d.key("KeyE", Modifiers::NONE);
    d.frame(Vec::new());
    assert!(!warned(&d, "Delete"), "the mixer was left");

    d.key("Digit0", Modifiers::NONE);
    d.frame(Vec::new());
    assert!(d.shows(Text::ResetMix.name()) && !d.can_undo());
    press(&mut d, &Text::SelectTrack.with("Bass"));
    assert!(asks(&mut d));
    d.key("Delete", Modifiers::NONE);
    assert!(!tracks(&d).contains(&"Bass".to_owned()));
}

/// D1: SHIFT turns every channel's fader into its high, mid, low and
/// filter knobs, then into a knob for each send, then back, and its name
/// says which. The returns and the master keep their faders.
#[test]
fn shift_swaps_every_fader_for_tone_then_sends() {
    let mut d = desk();
    let level = Text::Level.with("Bass");
    let (faders, tone, sends) = (Text::ShiftFaders, Text::ShiftTone, Text::ShiftSends);
    let least = Tokens::built_in(STUDIO).expect("tokens").sizes.touch_min;
    assert!(d.shows(&level) && !d.on(faders.name()));
    press(&mut d, faders.name());
    assert!(d.on(tone.name()) && !d.shows(&level));
    assert!(d.shows(&fader("Delay")) && d.shows(&Text::Level.with("Master")));
    let mut above = 0.0;
    for name in ["Bass High", "Bass Mid", "Bass Low", "Bass Filter"] {
        let b = d.node(name).bounds().expect("a knob has bounds");
        assert!(b.y0 >= above - 0.01, "{name} stands under the one before");
        assert!(b.y1 - b.y0 >= f64::from(least) - 0.01, "{name}");
        above = b.y1;
    }
    let high = setting(&d, "Bass", "eq_high");
    let was = d.mixer(&high);
    d.drag_by("Bass High", vec2(0.0, -40.0));
    assert!(d.mixer(&high) > was);
    let filter = setting(&d, "Bass", "filter");
    d.focus_on("Bass Filter");
    d.key("ArrowLeft", Modifiers::NONE);
    assert!(d.mixer(&filter) < 0.0, "the arrow keys turn it too");

    press(&mut d, tone.name());
    assert!(d.on(sends.name()) && !d.shows("Bass High"));
    assert!(d.shows("Bass Delay") && d.shows("Bass Reverb"));
    press(&mut d, sends.name());
    assert!(!d.on(faders.name()) && d.shows(&level));
}
