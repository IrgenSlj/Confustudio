//! The device's own settings (E4): how it shows itself on this machine,
//! kept apart from every song. The page keeps them as one versioned JSON
//! text and hands it back at start. A text from a newer version keeps what
//! this one knows; a field that is missing or of the wrong kind, or a text
//! that is not JSON, reads as the default.

use std::collections::BTreeMap;

use confu_json::Value;
use confu_widgets::tokens::PALETTE;

use crate::keys::Keymap;
use crate::look::{GROUPS, Motion};
use crate::presets::Preset;

/// The version this build writes. A change to a field's meaning bumps it
/// and adds a step to [`Settings::read`].
pub const VERSION: u32 = 1;

/// The device's settings.
#[derive(Clone, Debug, PartialEq)]
pub struct Settings {
    /// Whether the status card shows on the screen.
    pub status: bool,
    /// Whether the metronome clicks every beat while playing.
    pub click: bool,
    /// Whether the mixer's lights show each channel before its fader.
    pub prefader: bool,
    /// Whether pedals that add latency are held back for playing live.
    pub live: bool,
    /// Which key runs which command.
    pub keys: Keymap,
    /// Whether a screen reader's touch reaches the web mirror (D6).
    pub reader: bool,
    /// The order the player gave each instrument's sections, by its
    /// module: a view preference, never in the song.
    pub orders: BTreeMap<String, Vec<String>>,
    /// The player's sound presets, each module's in their order.
    pub presets: Vec<Preset>,
    /// The player's colours: a palette name by colour group.
    pub colours: BTreeMap<String, String>,
    /// How much the device moves.
    pub motion: Motion,
}

impl Default for Settings {
    fn default() -> Self {
        Self {
            status: true,
            click: false,
            prefader: false,
            live: false,
            keys: Keymap::defaults(),
            reader: false,
            orders: BTreeMap::new(),
            presets: Vec::new(),
            colours: BTreeMap::new(),
            motion: Motion::System,
        }
    }
}

impl Settings {
    /// The settings `text` keeps.
    pub fn read(text: &str) -> Self {
        let mut settings = Self::default();
        let Ok(value) = confu_json::parse(text) else {
            return settings;
        };
        if let Some(&Value::Bool(status)) = value.get("status") {
            settings.status = status;
        }
        if let Some(&Value::Bool(click)) = value.get("click") {
            settings.click = click;
        }
        if let Some(&Value::Bool(prefader)) = value.get("prefader") {
            settings.prefader = prefader;
        }
        if let Some(&Value::Bool(live)) = value.get("live") {
            settings.live = live;
        }
        if let Some(&Value::Bool(reader)) = value.get("reader") {
            settings.reader = reader;
        }
        if let Some(Value::Object(orders)) = value.get("orders") {
            settings.orders = (orders.iter())
                .filter_map(|(module, names)| {
                    let Value::Array(names) = names else {
                        return None;
                    };
                    let names = names.iter().map(|n| n.as_str().map(str::to_owned));
                    Some((module.clone(), names.collect::<Option<_>>()?))
                })
                .collect();
        }
        if let Some(Value::Array(presets)) = value.get("presets") {
            settings.presets = presets.iter().filter_map(Preset::read).collect();
        }
        if let Some(Value::Object(colours)) = value.get("colours") {
            let known = |group: &str, name: &str| {
                GROUPS.iter().any(|g| g.id == group) && PALETTE.contains(&name)
            };
            settings.colours = (colours.iter())
                .filter_map(|(group, name)| {
                    let name = name.as_str()?;
                    known(group, name).then(|| (group.clone(), name.to_owned()))
                })
                .collect();
        }
        if let Some(motion) = value.get("motion").and_then(Value::as_str) {
            settings.motion = (Motion::ALL.into_iter())
                .find(|m| m.id() == motion)
                .unwrap_or_default();
        }
        if let Some(Value::Object(keys)) = value.get("keys") {
            let changes: Vec<(String, Vec<String>)> = (keys.iter())
                .filter_map(|(id, combos)| {
                    let Value::Array(combos) = combos else {
                        return None;
                    };
                    let combos = (combos.iter()).map(|c| match c {
                        Value::String(c) => Some(c.clone()),
                        _ => None,
                    });
                    Some((id.clone(), combos.collect::<Option<_>>()?))
                })
                .collect();
            settings.keys = Keymap::with(&changes);
        }
        settings
    }

    /// The text that keeps them. The keys are kept only where they
    /// differ from the defaults, the metering before the faders, live
    /// playing and the screen reader only when on.
    pub fn write(&self) -> String {
        let mut text = format!(
            "{{\"version\":{VERSION},\"status\":{},\"click\":{}",
            self.status, self.click
        );
        if self.prefader {
            text.push_str(",\"prefader\":true");
        }
        if self.live {
            text.push_str(",\"live\":true");
        }
        if self.reader {
            text.push_str(",\"reader\":true");
        }
        let changes = self.keys.changes();
        if !changes.is_empty() {
            let each = changes.iter().map(|(command, combos)| {
                let combos: Vec<String> = combos.iter().map(|c| format!("\"{c}\"")).collect();
                format!("\"{}\":[{}]", command.id(), combos.join(","))
            });
            text.push_str(&format!(
                ",\"keys\":{{{}}}",
                each.collect::<Vec<_>>().join(",")
            ));
        }
        if !self.orders.is_empty() {
            let each = self.orders.iter().map(|(module, names)| {
                let names: Vec<String> = names.iter().map(|n| format!("\"{n}\"")).collect();
                format!("\"{module}\":[{}]", names.join(","))
            });
            text.push_str(&format!(
                ",\"orders\":{{{}}}",
                each.collect::<Vec<_>>().join(",")
            ));
        }
        if !self.presets.is_empty() {
            let each = Value::Array(self.presets.iter().map(Preset::value).collect());
            text.push_str(&format!(",\"presets\":{each}"));
        }
        if !self.colours.is_empty() {
            let each = (self.colours.iter()).map(|(group, name)| format!("\"{group}\":\"{name}\""));
            text.push_str(&format!(
                ",\"colours\":{{{}}}",
                each.collect::<Vec<_>>().join(",")
            ));
        }
        if self.motion != Motion::System {
            text.push_str(&format!(",\"motion\":\"{}\"", self.motion.id()));
        }
        text.push('}');
        text
    }

    /// The order the player gave `module`'s sections; empty for its own.
    pub fn order(&self, module: &str) -> &[String] {
        self.orders.get(module).map_or(&[], Vec::as_slice)
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::keys::{Combo, Command, View};

    #[test]
    fn settings_read_back_what_they_write() {
        let off = Settings {
            status: false,
            click: true,
            ..Settings::default()
        };
        assert_eq!(Settings::read(&off.write()), off);
        assert_eq!(off.write(), r#"{"version":1,"status":false,"click":true}"#);
        let reader = Settings {
            reader: true,
            ..Settings::default()
        };
        assert_eq!(Settings::read(&reader.write()), reader);
        let live = Settings {
            live: true,
            ..Settings::default()
        };
        assert_eq!(Settings::read(&live.write()), live);
        let before = Settings {
            prefader: true,
            ..Settings::default()
        };
        assert_eq!(Settings::read(&before.write()), before);
        let mut moved = Settings::default();
        let order = ["source", "amp", "filter"].map(str::to_owned).to_vec();
        moved.orders.insert("confu.synth".to_owned(), order);
        assert_eq!(Settings::read(&moved.write()), moved);
        assert_eq!(
            Settings::read(&Settings::default().write()),
            Settings::default()
        );
    }

    #[test]
    fn settings_keep_what_they_know_and_default_the_rest() {
        let newer = r#"{"version":9,"status":false,"dazzle":true}"#;
        let kept = Settings {
            status: false,
            ..Settings::default()
        };
        assert_eq!(Settings::read(newer), kept);
        // A text from before the click keeps it off.
        assert_eq!(Settings::read(r#"{"version":1,"status":false}"#), kept);
        // Keys moved: kept by the commands they left and joined.
        let mut moved = Settings::default();
        let mixer = Command::Show(View::Mixer);
        let q = Combo::parse("KeyQ").unwrap();
        assert_eq!(
            moved.keys.bind(mixer, q),
            Ok(Some(Command::Show(View::Sequencer)))
        );
        let text = moved.write();
        assert_eq!(
            text,
            r#"{"version":1,"status":true,"click":false,"keys":{"Show(Sequencer)":[],"Show(Mixer)":["KeyQ"]}}"#
        );
        assert_eq!(Settings::read(&text), moved);
        // A key or command this build does not know is left out, and so
        // is a note key, which no command may take.
        let odd = r#"{"keys":{"Show(Mixer)":["KeyZ"],"Dazzle":["KeyQ"],"Fit":[3]}}"#;
        assert_eq!(Settings::read(odd), Settings::default());
        for broken in ["", "{", "[]", r#"{"status":"no"}"#, r#"{"version":1}"#] {
            assert_eq!(Settings::read(broken), Settings::default(), "{broken}");
        }
    }
}
