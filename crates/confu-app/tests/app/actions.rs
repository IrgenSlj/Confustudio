//! Tests of the track's actions at the foot of the instrument panel.

use super::*;
use confu_app::Ask;
use confu_song::Command;

/// The instrument panel of the track `name`, open in `window`.
fn open(name: &str, window: Vec2) -> Driver {
    let mut d = Driver::sized(window);
    d.focus_track(name);
    d.tap(Text::InstrumentKey.name());
    d.idle(500.0);
    d.unfold();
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
    d.unfold();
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

/// The actions are folded under their heading till a tap on it, and a second
/// tap folds them again.
#[test]
fn the_actions_fold_under_their_heading() {
    let mut d = Driver::sized(vec2(1440.0, 900.0));
    d.focus_track("Kick");
    d.tap(Text::InstrumentKey.name());
    d.idle(500.0);
    let heading = Text::ShowTrackActions.name();
    for text in [
        Text::ReplaceInstrument,
        Text::ExportTrack,
        Text::DeleteTrack,
    ] {
        assert!(!d.shows(text.name()), "{text:?}");
    }
    d.tap(heading);
    d.idle(50.0);
    assert!(d.shows(Text::DeleteTrack.name()));
    assert_eq!(d.node(heading).is_expanded(), Some(true));
    d.tap(heading);
    d.idle(50.0);
    assert!(!d.shows(Text::DeleteTrack.name()));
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
    let mut d = Driver::sized(vec2(844.0, 390.0));
    d.focus_track("Bass");
    d.tap(Text::InstrumentKey.name());
    d.idle(500.0);
    let seen = |d: &Driver, name: &str| {
        let (panel, at) = (edge(d, Text::InstrumentPanel.name()), edge(d, name));
        at.0 >= panel.0 && at.1 <= panel.1
    };
    assert!(!d.shows(Text::DeleteTrack.name()), "folded");
    assert!(
        !seen(&d, Text::ShowTrackActions.name()),
        "the face is higher than the panel"
    );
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
    let panel = d.centre(Text::InstrumentPanel.name());
    d.wheel(panel, vec2(0.0, 2000.0));
    d.idle(500.0);
    assert!(below(&d) > 0.0);
    d.bring(name);
    assert_eq!(d.focused().as_deref(), Some(name));
    assert!(below(&d) <= 0.0, "{}", below(&d));
}

/// The sounds the echo has kept, by name, with their intensity.
fn kept(d: &Driver) -> Vec<(String, f64)> {
    let file = confu_json::parse(&d.app.presets_file()).expect("JSON");
    let all = file
        .get("presets")
        .and_then(|p| p.as_array())
        .expect("presets");
    let one = |p: &confu_json::Value| {
        let name = p.get("name")?.as_str()?.to_owned();
        Some((name, p.get("params")?.get("intensity")?.as_f64()?))
    };
    all.iter().filter_map(one).collect()
}

fn file(sounds: &[(&str, f64)]) -> String {
    let one = |(name, intensity): &(&str, f64)| {
        format!(
            r#"{{"name":"{name}","module":"confu.echo","version":1,"params":{{"intensity":{intensity}}}}}"#
        )
    };
    let all: Vec<_> = sounds.iter().map(one).collect();
    format!(
        r#"{{"format":"confustudio-presets","version":1,"presets":[{}]}}"#,
        all.join(",")
    )
}

/// The player's presets go out as a file and come in from one. Each name
/// another sound has asks, one after the other, what becomes of it.
#[test]
fn presets_go_out_and_come_in_and_ask_about_a_name_twice() {
    let mut d = open("Kick", vec2(1440.0, 900.0));
    let export = Text::ExportPresets.name();
    let list = Text::SoundPreset.with("Kick");
    d.tap(&list);
    d.idle(50.0);
    assert!(!d.shows(export), "none to save yet");
    d.bring(Text::ImportPresets.name());
    d.tap(Text::ImportPresets.name());
    assert_eq!(d.app.asks(), Some(Ask::LoadPresets));
    let mine = file(&[("Dub", 0.25), ("Tail", 0.5), ("Wide", 0.75)]);
    d.app.import_presets(&mine).expect("a file of presets");
    d.idle(50.0);
    assert!(!d.shows(Text::PresetBoth.name()), "nothing to ask");
    d.tap(&list);
    d.idle(50.0);
    d.bring(export);
    d.tap(export);
    assert_eq!(d.app.asks(), Some(Ask::SavePresets));

    let theirs = file(&[("Dub", 1.0), ("Tail", 0.9), ("Wide", 0.8), ("New", 0.1)]);
    d.app.import_presets(&theirs).expect("a file of presets");
    d.idle(50.0);
    for (name, answer) in [
        ("Dub", Text::PresetReplace),
        ("Tail", Text::PresetBoth),
        ("Wide", Text::PresetSkip),
    ] {
        assert!(d.shows(&Text::PresetTwice.with(name)), "{name}");
        d.tap(answer.name());
        d.frame(Vec::new());
    }
    assert!(!d.shows(Text::PresetBoth.name()), "all are answered");
    let all = [
        ("Dub", 1.0),
        ("Tail", 0.5),
        ("Wide", 0.75),
        ("New", 0.1),
        ("Tail 2", 0.9),
    ];
    let all = all.map(|(name, intensity)| (name.to_owned(), intensity));
    assert_eq!(kept(&d), all);
}

/// Closing the sheet leaves out what still waits; a file without presets
/// says so and changes nothing.
#[test]
fn closing_the_question_leaves_the_rest_out() {
    let mut d = open("Kick", vec2(1440.0, 900.0));
    d.app.import_presets(&file(&[("Dub", 0.25)])).expect("one");
    d.app
        .import_presets(&file(&[("Dub", 1.0), ("New", 0.5)]))
        .expect("two");
    d.idle(50.0);
    assert!(d.shows(Text::PresetBoth.name()), "asks about Dub");
    d.key("Escape", Modifiers::NONE);
    d.frame(Vec::new());
    assert!(!d.shows(Text::PresetBoth.name()));
    let all = [("Dub", 0.25), ("New", 0.5)];
    assert_eq!(kept(&d), all.map(|(name, i)| (name.to_owned(), i)));
    assert!(d.app.import_presets("{}").is_err());
    assert_eq!(kept(&d).len(), 2);
}
