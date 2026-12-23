//! Tests of the returns and the master on the mixer, and of the effects
//! rack that opens on them.

use super::*;
use confu_song::Block;

/// Room for the device with the rack open beside it.
pub const WIDE: Vec2 = vec2(1440.0, 900.0);

/// The mixer open with its returns, in a window with room for the rack.
pub fn desk() -> Driver {
    let mut d = Driver::sized(WIDE);
    d.key("KeyE", Modifiers::NONE);
    d.open_returns();
    d
}

/// Taps the control named `label`, and lets the tree catch up.
pub fn press(d: &mut Driver, label: &str) {
    d.tap(label);
    d.frame(Vec::new());
}

/// The pedals on the return on `send`, if it is open.
pub fn pedals(d: &Driver, send: usize) -> Option<Vec<Block>> {
    let topology = d.app.session().project().topology();
    topology.return_on(send).map(|back| back.effects.clone())
}

/// The mixer's name for `what` on the channel of the track called `name`.
pub fn setting(d: &Driver, name: &str, what: &str) -> String {
    let project = d.app.session().project();
    let voice = project
        .topology()
        .voice(project.tracks()[d.track(name)].target);
    format!("ch{}_{what}", voice.expect("a voice").channel + 1)
}

/// The label of the fader of the return called `name`.
pub fn fader(name: &str) -> String {
    Text::Level.with(Text::ReturnOf.with(name))
}

/// The rack's keys from the left, and which one is on.
fn tabs(d: &Driver) -> Vec<(String, bool)> {
    let mut keys: Vec<_> = (d.nodes.iter().map(|(_, n)| n))
        .filter(|n| n.role() == Role::RadioButton)
        .collect();
    let left = |n: &Node| n.bounds().map_or(0.0, |b| b.x0);
    keys.sort_by(|a, b| left(a).total_cmp(&left(b)));
    (keys.into_iter())
        .filter_map(|n| Some((d.name(n)?, n.toggled() == Some(Toggled::True))))
        .collect()
}

/// The key that is on, of those the rack shows, by their names.
fn turned(d: &Driver) -> (Vec<String>, String) {
    let on = tabs(d).into_iter().filter(|(_, on)| *on);
    let on: Vec<String> = on.map(|(name, _)| name).collect();
    assert_eq!(on.len(), 1, "one key is on: {on:?}");
    (tabs(d).into_iter().map(|(n, _)| n).collect(), on[0].clone())
}

/// D1: a tap on a return's screen selects its pedal, puts the focus on
/// its fader and turns the rack to it, with no undo step. The rack's keys
/// turn it to the track and the master and back again, and it follows
/// whatever is selected on the device.
#[test]
fn a_returns_screen_opens_its_pedal_and_the_rack_follows() {
    let mut d = desk();
    let (rack, first) = (Text::EffectsRack.name(), Text::OpenReturn.with('A'));
    assert!(!d.shows(rack));
    press(&mut d, &first);
    let pedal = pedals(&d, 0).expect("return A")[0];
    assert_eq!(d.app.session().selection().block(), Some(pedal.id));
    assert_eq!(d.focused().as_deref(), Some(&*fader("Delay")));
    let name = descriptor(pedal.module).expect("registered").name;
    assert!(d.shows(rack) && d.shows(name), "the rack shows {name}");
    let (track, master) = (Text::TargetTrack.name(), Text::Master.name());
    let keys = |keys: &[&str], on: &str| {
        let keys = keys.iter().map(|k| (*k).to_owned()).collect::<Vec<_>>();
        (keys, on.to_owned())
    };
    assert_eq!(turned(&d), keys(&[track, "Return A", master], "Return A"));
    let remove = Text::RemoveSaid.with(name);
    assert!(
        !d.shows(&remove),
        "a return's pedal is swapped, not removed"
    );

    press(&mut d, master);
    assert_eq!(turned(&d), keys(&[track, master], master));
    let bus = d.app.session().project().topology().bus;
    assert_eq!(d.app.session().selection().block(), Some(bus));
    press(&mut d, track);
    assert_eq!(
        turned(&d),
        keys(&[track, Text::AddGroup.name(), master], track)
    );

    // It follows what is chosen on the device.
    press(&mut d, &Text::OpenReturn.with('B'));
    assert_eq!(turned(&d), keys(&[track, "Return B", master], "Return B"));
    press(&mut d, &Text::SelectTrack.with("Bass"));
    assert_eq!(
        turned(&d),
        keys(&[track, Text::AddGroup.name(), master], track)
    );
    assert!(!d.can_undo(), "none of it is an edit");
}

/// D1: a return holds exactly one pedal: another takes its place in one
/// undo step, on the strip and in the rack, and closing the return takes
/// its pedal, its strip and its sends, which one undo brings back.
#[test]
fn a_return_swaps_its_one_pedal_and_closes_in_a_step_each() {
    let mut d = desk();
    press(&mut d, &Text::OpenReturn.with('B'));
    let before = pedals(&d, 1).expect("return B");
    assert!(!d.shows(Text::AddEffect.name()), "no second pedal");
    press(&mut d, Text::SwapPedal.name());
    press(&mut d, "Psychotonic");
    let now = pedals(&d, 1).expect("return B");
    assert_eq!(now.len(), 1);
    assert_eq!(now[0].module, "confu.fuzz");
    assert_eq!(d.app.session().selection().block(), Some(now[0].id));
    assert!(d.shows(&fader("Fuzz")) && !d.shows(&fader("Reverb")));
    d.key("KeyZ", Modifiers::COMMAND);
    d.frame(Vec::new());
    assert_eq!(pedals(&d, 1).expect("return B"), before, "one step back");
    assert!(d.shows(&fader("Reverb")) && !d.can_undo());

    press(&mut d, &Text::OpenReturn.with('B'));
    press(&mut d, Text::CloseReturn.name());
    assert!(pedals(&d, 1).is_none() && !d.shows(&fader("Reverb")));
    assert!(d.shows(&fader("Delay")), "the other stays");
    let topology = d.app.session().project().topology();
    assert_eq!(d.app.session().selection().block(), Some(topology.bus));
    d.key("KeyZ", Modifiers::COMMAND);
    d.frame(Vec::new());
    assert_eq!(pedals(&d, 1).expect("return B"), before);
    assert!(d.shows(&fader("Reverb")) && !d.can_undo());
}

/// D1: + RTN opens the pedal list on the first free return, and the pedal
/// picked there makes it: a strip, a send on every channel and a place in
/// the rack. With all eight open the key is off.
#[test]
fn a_new_return_opens_with_any_pedal_and_takes_sends() {
    let mut d = desk();
    let add = |letter: char| Text::AddReturnOn.with(letter);
    press(&mut d, &add('C'));
    assert_eq!(d.said().as_deref(), Some("Return C"));
    assert!(
        pedals(&d, 2).is_none() && !d.can_undo(),
        "not before the pick"
    );
    press(&mut d, "BananaMontana");
    let now = pedals(&d, 2).expect("return C");
    assert_eq!(now.len(), 1);
    assert_eq!(now[0].module, "confu.saturator");
    assert!(d.shows(&fader("Sat")) && d.shows(&add('D')));

    // Every channel sends to it, by a knob on SHIFT's second page.
    press(&mut d, Text::ShiftFaders.name());
    press(&mut d, Text::ShiftTone.name());
    d.drag_by("Kit Sat", vec2(0.0, -40.0));
    assert!(d.mixer(&setting(&d, "Kick", "send_c")) > 0.0);
    d.key("KeyZ", Modifiers::COMMAND);
    d.key("KeyZ", Modifiers::COMMAND);
    d.frame(Vec::new());
    assert!(pedals(&d, 2).is_none() && !d.can_undo(), "a step each");
    assert!(!d.shows("Kit Sat"));

    for (send, letter) in ('A'..='H').enumerate().skip(2) {
        press(&mut d, &add(letter));
        press(&mut d, "BananaMontana");
        assert!(pedals(&d, send).is_some(), "return {letter}");
    }
    assert!(!d.enabled(Text::ReturnsFull.name()));
}

/// D1: the instrument list's Return track opens the pedal list on the
/// first free return, in the rack: the pedal picked there makes it. With
/// all eight open the tile is off.
#[test]
fn mixer_return_from_instrument() {
    let mut d = Driver::sized(WIDE);
    let tile = Text::ReturnTrack.name();
    d.key("Insert", Modifiers::NONE);
    d.frame(Vec::new());
    press(&mut d, tile);
    assert_eq!(d.said().as_deref(), Some("Return C"));
    assert!(!d.shows(tile), "the instrument list is done");
    assert!(pedals(&d, 2).is_none() && !d.can_undo(), "not yet");
    press(&mut d, "BananaMontana");
    assert_eq!(pedals(&d, 2).expect("return C").len(), 1);
    d.key("KeyE", Modifiers::NONE);
    d.frame(Vec::new());
    assert!(d.shows(&fader("Sat")), "its strip is on the mixer");

    for letter in 'D'..='H' {
        press(&mut d, &Text::AddReturnOn.with(letter));
        press(&mut d, "BananaMontana");
    }
    d.key("Insert", Modifiers::NONE);
    d.frame(Vec::new());
    assert!(!d.enabled(tile));
}

/// D1: with a track moved in among its kit's, every strip still plays its
/// own channel, and choosing a return or a kit's track keeps the mixer
/// open.
#[test]
fn a_reordered_kit_still_plays_through_and_returns_stay_on_the_mixer() {
    let mut d = Driver::sized(WIDE);
    let settings = |d: &Driver| ["Kick", "Bass"].map(|name| setting(d, name, "gain"));
    let before = settings(&d);
    d.focus_track("Bass");
    d.focus_on("Bass");
    for at in (1..5).rev() {
        d.key("ArrowLeft", Modifiers::ALT);
        d.frame(Vec::new());
        assert_eq!(d.track("Bass"), at);
    }
    assert_eq!(settings(&d), before, "on the channels they had");
    assert!(!d.shows(&fader("Delay")), "no returns outside the mixer");

    d.key("KeyE", Modifiers::NONE);
    d.open_returns();
    press(&mut d, &Text::OpenReturn.with('A'));
    let level = |d: &Driver| {
        let project = d.app.session().project();
        project.param(project.topology().bus, "return_a")
    };
    let was = level(&d);
    d.key("ArrowDown", Modifiers::NONE);
    d.frame(Vec::new());
    assert!(level(&d) != was, "the fader has the keys");
    press(&mut d, &Text::OpenReturn.with('B'));
    assert_eq!(d.focused().as_deref(), Some(&*fader("Reverb")));

    // The kit's own strip and Bass's each move their channel.
    for (name, at) in ["Kit", "Bass"].into_iter().zip(&before) {
        let was = d.mixer(at);
        d.drag_by(&Text::Level.with(name), vec2(0.0, 30.0));
        assert!(d.mixer(at) < was, "{name}");
    }
    let hat = names(&d).into_iter().find(|n| n.contains("Hat"));
    press(&mut d, &hat.expect("a hat"));
    assert!(d.shows(&fader("Delay")), "still the mixer");
}
