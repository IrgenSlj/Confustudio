//! Tests of groups: picking tracks on their keys, the group's key, its
//! frame's folding and moving, its row in the rack and its mixer strip.

use super::*;
use confu_song::{BlockId, Group};

const TABLET: Vec2 = vec2(1180.0, 820.0);

/// The first song: five drums that share a kit, and two synths.
fn driver() -> Driver {
    let mut d = Driver::with(Project::legacy_factory(), TABLET);
    d.frame(Vec::new());
    d
}

fn names(d: &Driver) -> Vec<String> {
    let tracks = d.app.session().project().tracks();
    tracks.iter().map(|t| t.name.clone()).collect()
}

fn groups(d: &Driver) -> &[Group] {
    &d.app.session().project().topology().groups
}

/// The names of the group's tracks.
fn members(d: &Driver, group: BlockId) -> Vec<String> {
    let project = d.app.session().project();
    let own = |target| project.topology().voice(target).and_then(|v| v.group);
    let tracks = project.tracks().iter();
    let tracks = tracks.filter(|t| own(t.target) == Some(group));
    tracks.map(|t| t.name.clone()).collect()
}

/// Taps the control named `label`, clear of a double tap.
fn press(d: &mut Driver, label: &str) {
    d.later(400.0);
    d.tap(label);
    d.frame(Vec::new());
}

/// Holds the key of the track `held` and taps those of `others`.
pub fn pick(d: &mut Driver, held: &str, others: &[&str]) {
    let at = d.centre(held);
    d.fingers(&[(10, Phase::Down, at)]);
    d.idle(450.0);
    for (n, other) in others.iter().enumerate() {
        let on = d.centre(other);
        d.fingers(&[(11 + n as u64, Phase::Down, on)]);
        d.fingers(&[(11 + n as u64, Phase::Up, on)]);
    }
    d.fingers(&[(10, Phase::Up, at)]);
    d.frame(Vec::new());
}

/// The bass and the lead in a group, which is in hand; its key's name.
pub(super) fn grouped(d: &mut Driver) -> String {
    pick(d, "Bass", &["Lead"]);
    press(d, Text::GroupTracks.name());
    Text::GroupOf.with("Group 1")
}

/// A key held and others tapped pick tracks; the key that shows then
/// groups them behind a key of their own, in one undo step.
#[test]
fn mixer_group_edits_picked_tracks_form_a_group_and_undo_restores_them() {
    let mut d = driver();
    let make = Text::GroupTracks.name();
    let before = d.app.session().project().clone();
    assert!(!d.shows(make));
    pick(&mut d, "Bass", &["Lead"]);
    assert!(d.shows(make) && !d.can_undo(), "picking is no edit");
    // A tap on one lets go of all, and Escape too.
    press(&mut d, "Kick");
    assert!(!d.shows(make));
    pick(&mut d, "Bass", &["Lead"]);
    d.key("Escape", Modifiers::NONE);
    d.frame(Vec::new());
    assert!(!d.shows(make));

    let key = grouped(&mut d);
    assert_eq!(d.said(), Some(Text::GroupMade.with("Group 1")));
    let strip = groups(&d)[0].strip.id;
    assert_eq!(members(&d, strip), ["Bass", "Lead"]);
    assert_eq!(d.app.session().selection().block(), Some(strip));
    assert_eq!(d.node(&key).toggled(), Some(Toggled::True));
    assert!(!d.shows(make), "the picks are used up");
    // The group's key, then its tracks.
    let x = |d: &Driver, name: &str| d.centre(name).x;
    assert!(x(&d, "Open") < x(&d, &key) && x(&d, &key) < x(&d, "Bass"));

    d.key("KeyZ", Modifiers::COMMAND);
    d.frame(Vec::new());
    assert_eq!(*d.app.session().project(), before, "one step");
    assert!(!d.shows(&key) && !d.can_undo());
}

/// A pointer picks with the command key; one of a kit brings the kit. The
/// keys group the track in hand, and so does one finger in the rack.
#[test]
fn mixer_group_edits_a_pointer_the_keys_and_the_rack_group_too() {
    let mut d = driver();
    d.frame(vec![Event::ModifiersChanged(Modifiers::COMMAND)]);
    press(&mut d, "Kick");
    d.frame(vec![Event::ModifiersChanged(Modifiers::NONE)]);
    press(&mut d, Text::GroupTracks.name());
    let kit = groups(&d)[0].strip.id;
    assert_eq!(members(&d, kit).len(), 5, "a kit goes whole");
    assert_eq!(members(&d, kit)[0], "Kick");

    d.focus_track("Bass");
    d.key("KeyG", Modifiers::COMMAND);
    d.frame(Vec::new());
    let bass = groups(&d)[1].strip.id;
    assert_eq!(members(&d, bass), ["Bass"]);

    // The rail has scrolled: the lead is under the master.
    d.focus_track("Lead");
    d.tap(Text::Fx.name());
    d.frame(Vec::new());
    press(&mut d, Text::AddGroup.name());
    let lead = groups(&d)[2].strip.id;
    assert_eq!(members(&d, lead), ["Lead"]);
    assert_eq!(d.app.session().selection().block(), Some(lead));
}

/// A second tap on a group's key folds its tracks away, in the mixer too,
/// and they play on; another shows them. A track taken in hand by the keys
/// opens its group. None of it is an edit.
#[test]
fn mixer_group_edits_the_group_folds() {
    let mut d = driver();
    let key = grouped(&mut d);
    d.key("KeyE", Modifiers::NONE);
    d.frame(Vec::new());
    let song = d.app.session().project().clone();
    let fader = Text::Level.with("Bass");
    let own = Text::Level.with(&key);
    assert!(d.shows("Bass") && d.shows(&fader) && d.shows(&own));
    let over = |d: &Driver, a: &str, b: &str| (d.centre(a).x - d.centre(b).x).abs() < 0.5;
    assert!(over(&d, &own, &key) && over(&d, &fader, "Bass"));
    assert_eq!(d.node(&key).is_expanded(), Some(true));

    press(&mut d, &key);
    assert_eq!(d.said().as_deref(), Some(Text::GroupShut.name()));
    assert!(!d.shows("Bass") && !d.shows(&fader) && d.shows(&own));
    assert_eq!(d.node(&key).is_expanded(), Some(false));
    assert!(!d.silent(d.track("Bass")));
    press(&mut d, &key);
    assert!(d.shows("Bass") && d.shows(&fader));

    press(&mut d, &key);
    press(&mut d, "Kick");
    assert!(!d.shows("Bass"));
    for _ in 0..5 {
        d.key("ArrowDown", Modifiers::NONE);
    }
    d.frame(Vec::new());
    assert!(d.shows("Bass"), "in hand, it shows");
    assert_eq!(*d.app.session().project(), song);
}

/// A group's key held and dragged takes the whole group along in one undo
/// step; so do Alt and the arrows. A track dragged between its keys joins.
#[test]
fn mixer_group_edits_the_group_key_moves_the_group() {
    let mut d = driver();
    let key = grouped(&mut d);
    let before = names(&d);
    let drag = |d: &mut Driver, name: &str, by: f32| {
        let from = d.centre(name);
        let pitch = d.centre("Snare").x - d.centre("Kick").x;
        d.fingers(&[(20, Phase::Down, from)]);
        d.idle(450.0);
        for k in 1..=8 {
            let to = from + vec2(by * pitch * k as f32 / 8.0, 0.0);
            d.fingers(&[(20, Phase::Move, to)]);
        }
        d.fingers(&[(20, Phase::Up, from + vec2(by * pitch, 0.0))]);
        d.frame(Vec::new());
    };
    drag(&mut d, &key, -2.0);
    let moved = ["Kick", "Snare", "Clap", "Bass", "Lead", "Hat", "Open"];
    assert_eq!(names(&d), moved);
    d.key("KeyZ", Modifiers::COMMAND);
    d.frame(Vec::new());
    assert_eq!(names(&d), before, "one step");
    press(&mut d, &key);
    press(&mut d, &key);
    d.key("ArrowLeft", Modifiers::ALT);
    d.frame(Vec::new());
    assert_eq!(names(&d)[4..], ["Bass", "Lead", "Open"]);
    // It stands past the open hat now, which shares the kit.
    drag(&mut d, "Open", -1.0);
    assert_eq!(names(&d)[4..], ["Bass", "Lead", "Open"]);
    assert_eq!(d.said().as_deref(), Some(Text::KitStays.name()));
    // The lead leaves, and joins again.
    let strip = groups(&d)[0].strip.id;
    drag(&mut d, "Lead", 1.0);
    drag(&mut d, "Lead", 1.0);
    assert_eq!(members(&d, strip), ["Bass"]);
    drag(&mut d, "Lead", -2.0);
    assert_eq!(members(&d, strip), ["Lead", "Bass"]);
}

/// The group's row in the rack renames it, folds it and ungroups it: that
/// asks first, Escape or another choice takes the question back, and the
/// tracks stay.
#[test]
fn mixer_group_edits_the_group_is_renamed_and_ungrouped_after_a_question() {
    let mut d = driver();
    grouped(&mut d);
    let strip = groups(&d)[0].strip.id;
    d.tap(Text::Fx.name());
    d.frame(Vec::new());
    press(&mut d, Text::GroupName.name());
    d.key("KeyA", Modifiers::COMMAND);
    d.type_text("Low");
    d.key("Enter", Modifiers::NONE);
    d.frame(Vec::new());
    assert_eq!(groups(&d)[0].name, "Low");
    let key = Text::GroupOf.with("Low");
    assert!(d.shows(&key));

    press(&mut d, Text::FoldGroup.name());
    assert!(!d.shows("Bass"));
    press(&mut d, Text::UnfoldGroup.name());
    assert!(d.shows("Bass"));

    let (ask, sure) = (Text::Ungroup.name(), Text::UngroupSure.name());
    press(&mut d, ask);
    assert!(d.shows(sure) && groups(&d).len() == 1);
    d.key("Escape", Modifiers::NONE);
    d.frame(Vec::new());
    assert!(d.shows(ask) && !d.shows(sure) && groups(&d).len() == 1);

    let before = d.app.session().project().clone();
    press(&mut d, ask);
    press(&mut d, sure);
    assert!(groups(&d).is_empty() && !d.shows(&key));
    assert_eq!(names(&d).len(), before.tracks().len(), "the tracks stay");
    d.key("KeyZ", Modifiers::COMMAND);
    assert_eq!(*d.app.session().project(), before, "one step");
    assert_eq!(groups(&d)[0].strip.id, strip);
}

/// The group's strip in the mixer: its fader and balance are the group's
/// own, its mute is its tracks'.
#[test]
fn mixer_group_edits_the_strip_moves_the_group_and_mutes_its_tracks() {
    let mut d = driver();
    let key = grouped(&mut d);
    let strip = groups(&d)[0].strip.id;
    d.key("KeyE", Modifiers::NONE);
    d.frame(Vec::new());
    d.drag_by(&Text::Level.with(&key), vec2(0.0, 40.0));
    let gain = d.app.session().project().param(strip, "gain");
    assert!(gain.is_some_and(|db| db < -1.0), "{gain:?}");
    press(&mut d, &Text::MuteOf.with(&key));
    assert!(d.silent(d.track("Bass")) && d.silent(d.track("Lead")));
    assert!(!d.silent(d.track("Kick")));
    press(&mut d, &Text::MuteOf.with(&key));
    assert!(!d.silent(d.track("Bass")));
}

/// CONFU, which brings the device home, also opens the folded groups, puts
/// the strip and the mixer over it at the first key and turns the screen's
/// sliders to the bank with a synth's cutoff.
#[test]
fn device_wordmark_home_opens_groups_cutoff_page() {
    let mut d = driver();
    let key = grouped(&mut d);
    press(&mut d, &key);
    assert!(!d.shows("Lead"), "folded");
    d.focus_track("Kick");
    d.tap("Next bank");
    d.frame(Vec::new());
    assert_ne!(d.bank(), "Perform");
    d.key("KeyE", Modifiers::NONE);
    d.frame(Vec::new());
    let song = d.app.session().project().clone();

    d.tap(Text::Confu.name());
    d.frame(Vec::new());
    assert!(d.shows("Bass") && d.shows("Lead"), "open again");
    assert_eq!(d.bank(), "Perform");
    assert_eq!(*d.app.session().project(), song, "no edit");

    // The rail scrolled on, the lead in hand: home is at the first key.
    d.focus_track("Lead");
    let at = d.centre("Lead");
    d.wheel(at, vec2(-200.0, 0.0));
    d.later(400.0);
    d.frame(Vec::new());
    let kick = d.place("Kick").left();
    d.tap(Text::Confu.name());
    d.frame(Vec::new());
    assert!(d.place("Kick").left() > kick, "it slid back");
    assert_eq!(d.bank(), "Perform");
    assert!(d.shows("Cutoff"), "the lead's");
}
