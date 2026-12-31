//! Tests of the stripe over a pedal: its grip, its presets, its place and
//! its Remove key.

use super::pedals::with_pedal;
use super::returns::{WIDE, press};
use super::*;
use confu_song::{Block, Chain};

const ECHO: &str = confu_modules::echo::DESCRIPTOR.name;
const REVERB: &str = confu_modules::reverb::DESCRIPTOR.name;
const LIMITER: &str = confu_modules::limiter::DESCRIPTOR.name;

/// The pedals of the chain the selected block is on.
fn chain(d: &Driver) -> Vec<Block> {
    let session = d.app.session();
    let topology = session.project().topology();
    let track = session.selection().track().expect("a track in focus");
    let track = (session.project().tracks().iter()).find(|t| t.seq == track);
    let voice = topology.voice(track.expect("in the song").target);
    let of = Chain::Voice(voice.expect("a voice").instrument.id);
    topology.chain(of).expect("a chain").to_vec()
}

/// A sound of `module` under `name`, as the settings keep it.
fn keeps(d: &mut Driver, name: &str, module: &str, param: (&str, f64)) {
    let (id, value) = param;
    let sound = format!(r#"{{"name":"{name}","module":"{module}","params":{{"{id}":{value}}}}}"#);
    d.app.settings(&format!(r#"{{"presets":[{sound}]}}"#));
    d.frame(Vec::new());
}

/// Chooses the preset `name` on the bar of `pedal`.
fn choose(d: &mut Driver, pedal: &str, name: &str) {
    d.tap(&Text::SoundPreset.with(pedal));
    d.frame(Vec::new());
    d.frame(Vec::new());
    d.tap(name);
    d.frame(Vec::new());
}

/// The grip dragged over the next pedal puts it after that one, in one step
/// of undo.
#[test]
fn a_pedals_grip_moves_it_along_the_chain() {
    let mut d = with_pedal("Bass", ECHO);
    press(&mut d, Text::AddEffect.name());
    press(&mut d, REVERB);
    let before = chain(&d);
    let (from, to) = (before.len() - 2, before.len() - 1);
    assert!(d.shows(&Text::PedalPlace.with(to + 1)));
    let grip = |name| Text::MovePedal.with(name);
    let by = d.centre(&grip(REVERB)) - d.centre(&grip(ECHO));
    d.drag_by(&grip(ECHO), by);
    d.frame(Vec::new());
    let after = chain(&d);
    assert_eq!(
        (after[to].id, after[from].id),
        (before[from].id, before[to].id)
    );
    d.key("KeyZ", Modifiers::COMMAND);
    assert_eq!(chain(&d), before);
}

/// A pedal's presets are its own: the list gives it a sound of its module in
/// one step, and the instrument's bar knows nothing of it.
#[test]
fn a_pedal_has_its_own_presets() {
    let mut d = with_pedal("Bass", ECHO);
    let module = confu_modules::echo::DESCRIPTOR.id;
    keeps(&mut d, "Far", module, ("intensity", 0.7));
    let bar = Text::SoundPreset.with(ECHO);
    assert_eq!(d.node(&bar).value(), Some(Text::CustomSound.name()));
    choose(&mut d, ECHO, "Far");
    assert_eq!(d.node(&bar).value(), Some("Far"));
    let pedal = *chain(&d).last().expect("a pedal");
    let project = d.app.session().project();
    assert_eq!(project.param(pedal.id, "intensity"), Some(0.7));
}

/// The limiter the master ends on has presets, but nothing moves it or
/// takes it off.
#[test]
fn the_limiter_has_presets_and_stays_last() {
    let mut d = Driver::sized(WIDE);
    d.key("Digit0", Modifiers::NONE);
    d.key("KeyT", Modifiers::NONE);
    d.frame(Vec::new());
    assert!(d.shows(&Text::SoundPreset.with(LIMITER)));
    assert!(!d.shows(&Text::MovePedal.with(LIMITER)));
    assert!(!d.shows(&Text::RemoveSaid.with(LIMITER)));
}

/// Escape shuts a pedal's list and leaves the rack open; the letters go on
/// opening and shutting the panels after it.
#[test]
fn escape_shuts_the_list_and_the_letters_go_on() {
    let mut d = with_pedal("Bass", ECHO);
    let key = |d: &mut Driver, name: &str| {
        d.key(name, Modifiers::NONE);
        d.frame(Vec::new());
        d.frame(Vec::new());
    };
    d.tap(&Text::SoundPreset.with(ECHO));
    d.frame(Vec::new());
    d.frame(Vec::new());
    assert!(d.shows(Text::SaveAsPreset.name()));
    key(&mut d, "Escape");
    assert!(!d.shows(Text::SaveAsPreset.name()), "the list is shut");
    assert!(d.shows(&Text::RemoveSaid.with(ECHO)), "the rack stays");
    key(&mut d, "KeyT");
    assert!(!d.shows(&Text::RemoveSaid.with(ECHO)), "T shuts the rack");
    key(&mut d, "KeyI");
    assert!(
        d.shows(&Text::SoundPreset.with("Bass")),
        "I opens the instrument"
    );
}
