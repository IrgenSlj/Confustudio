//! Tests of the track's actions at the foot of the instrument panel.

use super::*;
use confu_song::Command;

/// The instrument panel of the track `name`, open in `window`.
fn open(name: &str, window: Vec2) -> Driver {
    let mut d = Driver::sized(window);
    d.focus_track(name);
    d.tap(Text::InstrumentKey.name());
    d.idle(500.0);
    d
}

fn edge(d: &Driver, name: &str) -> (f32, f32) {
    let b = d.node(name).bounds().expect("bounds");
    (b.y0 as f32, b.y1 as f32)
}

/// Reset sound on one drum takes back its own knobs, not the whole kit's,
/// in one step of undo, and has nothing more to do then.
#[test]
fn reset_sound_takes_back_the_knobs_on_show() {
    let ids = ["kick_tune", "snare_tune"];
    let mut project = Project::legacy_factory();
    let kick = project.tracks().iter().find(|t| t.name == "Kick");
    let block = kick.expect("a kick").target;
    for (id, value) in ids.into_iter().zip([70.0, 250.0]) {
        let (id, value) = (id.to_owned(), Some(value));
        let set = Command::SetParam { block, id, value };
        set.apply(&mut project).expect("a setting");
    }
    let mut d = Driver::with(project, vec2(1440.0, 900.0));
    d.focus_track("Kick");
    d.tap(Text::InstrumentKey.name());
    d.idle(500.0);
    let now = |d: &Driver| ids.map(|id| d.app.session().project().param(block, id));
    let before = now(&d);
    assert_eq!(before, [Some(70.0), Some(250.0)]);
    d.tap(Text::ResetSound.name());
    d.frame(Vec::new());
    assert_eq!(now(&d), [None, Some(250.0)]);
    assert!(d.node(Text::ResetSound.name()).is_disabled());
    d.key("KeyZ", Modifiers::COMMAND);
    assert_eq!(now(&d), before);
}

/// The block stands at the panel's foot while the rest leaves room, under
/// the rest when it does not, with Delete track last.
#[test]
fn the_actions_stand_at_the_panels_foot() {
    let d = open("Kick", vec2(1440.0, 900.0));
    let panel = edge(&d, Text::InstrumentPanel.name());
    let delete = edge(&d, Text::DeleteTrack.name());
    assert!(panel.1 - delete.1 < 40.0, "{panel:?} {delete:?}");
    let above = [Text::ReplaceInstrument, Text::ExportTrack, Text::ResetSound];
    assert!(above.iter().all(|t| edge(&d, t.name()).1 <= delete.0 + 1.0));
    assert!(edge(&d, "Level").1 < edge(&d, Text::ReplaceInstrument.name()).0);
}

/// A key command's action comes in sight in a panel too low for it: the name
/// to type over, and a delete that was asked where nobody saw it.
#[test]
fn a_key_command_brings_the_actions_in_sight() {
    let mut d = open("Bass", vec2(844.0, 390.0));
    let seen = |d: &Driver, name: &str| {
        let (panel, at) = (edge(d, Text::InstrumentPanel.name()), edge(d, name));
        at.0 >= panel.0 && at.1 <= panel.1
    };
    let delete = Text::DeleteTrack.name();
    assert!(!seen(&d, delete), "the face is higher than the panel");
    let count = d.app.session().project().tracks().len();
    d.key("Delete", Modifiers::NONE);
    d.frame(Vec::new());
    d.frame(Vec::new());
    assert!(seen(&d, Text::ConfirmDelete.name()));
    assert_eq!(d.app.session().project().tracks().len(), count);
}

/// Tab brings an action that is out of sight into it.
#[test]
fn tab_brings_the_actions_in_sight() {
    let mut d = open("Bass", vec2(844.0, 390.0));
    let name = Text::ExportTrack.name();
    let below = |d: &Driver| edge(d, name).1 - edge(d, Text::InstrumentPanel.name()).1;
    assert!(below(&d) > 0.0);
    d.bring(name);
    assert_eq!(d.focused().as_deref(), Some(name));
    assert!(below(&d) <= 0.0, "{}", below(&d));
}
