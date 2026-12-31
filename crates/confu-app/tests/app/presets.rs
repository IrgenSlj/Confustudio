//! Tests of the player's own presets in the list that drops from a name.

use super::*;
use confu_app::Ask;

const WIDE: Vec2 = vec2(1440.0, 900.0);
const PHONE: Vec2 = vec2(393.0, 689.0);

/// The panel of a track of the 16 drums, with the player's `names` kept
/// beside our kits and its list open.
fn listed(window: Vec2, names: &[&str]) -> Driver {
    let mut project = Project::factory();
    let bass = project.tracks().iter().find(|t| t.name == "Bass");
    let (track, kind) = (bass.expect("a bass").seq, confu_song::TrackKind::Kit);
    let drums = confu_song::TopologyEdit::ReplaceTrackMachine { track, kind };
    let drums = Command::Topology(drums).apply(&mut project);
    drums.expect("a kit");
    let mut d = Driver::with(project, window);
    d.focus_track("Bass");
    d.tap(Text::InstrumentKey.name());
    d.idle(500.0);
    let module = confu_modules::kit::DESCRIPTOR.id;
    let one = |name: &&str| {
        format!(r#"{{"name":"{name}","module":"{module}","params":{{"kick_tune":61}}}}"#)
    };
    let all: Vec<_> = names.iter().map(one).collect();
    d.app
        .settings(&format!(r#"{{"presets":[{}]}}"#, all.join(",")));
    d.frame(Vec::new());
    drop_list(&mut d);
    d
}

fn drop_list(d: &mut Driver) {
    d.tap(&Text::SoundPreset.with("Bass"));
    d.idle(50.0);
}

/// The names the player keeps, in order.
fn kept(d: &Driver) -> Vec<String> {
    let file = confu_json::parse(&d.app.presets_file()).expect("JSON");
    let all = file.get("presets").and_then(|p| p.as_array());
    let name = |p: &confu_json::Value| Some(p.get("name")?.as_str()?.to_owned());
    all.expect("presets").iter().filter_map(name).collect()
}

fn typed(d: &mut Driver, words: &str) {
    d.frame(vec![egui::Event::Text(words.to_owned())]);
    d.key("Enter", Modifiers::NONE);
    d.idle(50.0);
}

/// A preset of the player's own gets another name in the list, all of the
/// old one picked for typing; ours have no such keys.
#[test]
fn a_preset_of_ones_own_gets_another_name() {
    for window in [WIDE, PHONE] {
        let mut d = listed(window, &["Dub", "Tail"]);
        let ours = confu_modules::kit::KITS[0].name;
        assert!(d.shows(ours) && !d.shows(&Text::RenameNamed.with(ours)));
        assert!(!d.shows(&Text::DeleteNamed.with(ours)));
        let rename = Text::RenameNamed.with("Dub");
        d.bring(&rename);
        d.tap(&rename);
        d.idle(50.0);
        assert!(d.shows(&Text::NewNameFor.with("Dub")), "{window}");
        typed(&mut d, "Far");
        assert_eq!(kept(&d), ["Far", "Tail"], "{window}");
        // A name another sound has gets a number: nothing is lost.
        drop_list(&mut d);
        d.bring(&Text::RenameNamed.with("Far"));
        d.tap(&Text::RenameNamed.with("Far"));
        d.idle(50.0);
        typed(&mut d, "Tail");
        assert_eq!(kept(&d), ["Tail 2", "Tail"], "{window}");
    }
}

/// Deleting asks first, where a second tap in the same place says no; then
/// the preset goes, and the list stays for the next.
#[test]
fn deleting_a_preset_asks_first() {
    for window in [WIDE, PHONE] {
        let mut d = listed(window, &["Dub", "Tail"]);
        let (delete, sure) = (
            Text::DeleteNamed.with("Dub"),
            Text::ConfirmDeleting.with("Dub"),
        );
        d.bring(&delete);
        let at = d.centre(&delete);
        d.tap(&delete);
        d.idle(50.0);
        assert!(d.shows(&sure) && !d.shows(&delete), "{window}");
        d.down(at);
        d.up(at);
        d.idle(50.0);
        assert!(!d.shows(&sure) && d.shows(&delete), "{window}: no");
        assert_eq!(kept(&d), ["Dub", "Tail"]);
        d.tap(&delete);
        d.idle(50.0);
        d.tap(&sure);
        d.idle(50.0);
        assert_eq!(kept(&d), ["Tail"], "{window}");
        assert!(d.shows(&Text::DeleteNamed.with("Tail")), "the list stays");
        assert_eq!(d.focused().as_deref(), Some("Tail"), "the next row");
    }
}

/// The effects window has the player's presets as a file at its foot, within
/// the panel while there is room, and in reach where there is none.
#[test]
fn the_effects_window_shares_the_presets_at_its_foot() {
    for window in [WIDE, vec2(844.0, 390.0)] {
        let mut d = Driver::sized(window);
        d.focus_track("Bass");
        d.key("KeyT", Modifiers::NONE);
        d.idle(500.0);
        let export = Text::ExportPresets.name();
        assert!(d.node(export).is_disabled(), "none to save yet");
        let import = Text::ImportPresets.name();
        d.bring(import);
        let at = d.node(import).bounds().expect("drawn");
        assert!(
            at.y1 * f64::from(d.scale()) <= f64::from(window.y),
            "{at:?}"
        );
        d.tap(import);
        assert_eq!(d.app.asks(), Some(Ask::LoadPresets), "{window}");
    }
}
