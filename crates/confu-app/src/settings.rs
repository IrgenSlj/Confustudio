//! The device's own settings (E4): how it shows itself on this machine,
//! kept apart from every song. The page keeps them as one versioned JSON
//! text and hands it back at start. A text from a newer version keeps what
//! this one knows; a field that is missing or of the wrong kind, or a text
//! that is not JSON, reads as the default.

use std::collections::BTreeMap;

use confu_engine::metronome::{Click, LEVEL, MAX_CLICKS, Sound};
use confu_json::Value;
use confu_widgets::tokens::PALETTE;

use crate::caps::{Chosen, Place};
use crate::keys::Keymap;
use crate::look::{GROUPS, Motion, Pick, Power};
use crate::midi::Setups;
use crate::presets::Preset;

/// The version this build writes. A change to a field's meaning bumps it
/// and adds a step to [`upgrade`].
pub const VERSION: u32 = 2;

/// The tape stops Stop may have, in beats; 0 stops at once. The punch
/// effects' own lengths, after it.
pub const TAPES: [f64; 5] = [0.0, 0.5, 1.0, 2.0, 4.0];

/// How the metronome clicks.
#[derive(Clone, Copy, Debug, PartialEq)]
pub struct Metronome {
    /// Whether it clicks while playing.
    pub on: bool,
    /// Its sound.
    pub click: Click,
    /// Bars counted in before a recording; 0 for none.
    pub count_in: u16,
}

impl Default for Metronome {
    fn default() -> Self {
        Self {
            on: false,
            click: Click::default(),
            count_in: 1,
        }
    }
}

/// The device's settings.
#[derive(Clone, Debug, PartialEq)]
pub struct Settings {
    /// Whether the status card shows on the screen.
    pub status: bool,
    /// The metronome.
    pub metronome: Metronome,
    /// How long the tape runs down when Stop is pressed, one of [`TAPES`].
    pub tape: f64,
    /// Whether the mixer's lights show each channel before its fader.
    pub prefader: bool,
    /// The instrument and the pedals open on the pads' place, not beside
    /// the device.
    pub on_pads: bool,
    /// Whether the pedals and the instruments wear their artwork.
    pub artwork: bool,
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
    /// The player's colours, for all the consoles and for one.
    pub colours: Vec<Pick>,
    /// How much the device moves.
    pub motion: Motion,
    /// How much of the device the engine may use.
    pub power: Power,
    /// What each MIDI device does.
    pub midi: Setups,
    /// The output the audio plays on, by the browser's id; empty for the
    /// system's. The page reads it here too.
    pub output: String,
    /// The caps on the knobs.
    pub caps: Chosen,
}

impl Default for Settings {
    fn default() -> Self {
        Self {
            status: true,
            metronome: Metronome::default(),
            tape: 0.5,
            prefader: false,
            on_pads: false,
            artwork: true,
            live: false,
            keys: Keymap::defaults(),
            reader: false,
            orders: BTreeMap::new(),
            presets: Vec::new(),
            colours: Vec::new(),
            motion: Motion::System,
            power: Power::Auto,
            midi: Setups::default(),
            output: String::new(),
            caps: Chosen::default(),
        }
    }
}

impl Settings {
    /// The settings `text` keeps.
    pub fn read(text: &str) -> Self {
        let mut settings = Self::default();
        let Ok(value) = confu_json::parse(text).map(upgrade) else {
            return settings;
        };
        if let Some(&Value::Bool(status)) = value.get("status") {
            settings.status = status;
        }
        if let Some(metronome) = value.get("metronome") {
            settings.metronome = Metronome::read(metronome);
        }
        if let Some(tape) = value.get("tape").and_then(Value::as_f64)
            && TAPES.contains(&tape)
        {
            settings.tape = tape;
        }
        if let Some(&Value::Bool(prefader)) = value.get("prefader") {
            settings.prefader = prefader;
        }
        if let Some(&Value::Bool(on_pads)) = value.get("on_pads") {
            settings.on_pads = on_pads;
        }
        if let Some(&Value::Bool(artwork)) = value.get("artwork") {
            settings.artwork = artwork;
        }
        if let Some(&Value::Bool(live)) = value.get("live") {
            settings.live = live;
        }
        if let Some(&Value::Bool(reader)) = value.get("reader") {
            settings.reader = reader;
        }
        if let Some(Value::Object(orders)) = value.get("orders") {
            settings.orders =
                crate::presets::keyed((orders.iter()).filter_map(|(module, names)| {
                    let Value::Array(names) = names else {
                        return None;
                    };
                    let names = names.iter().map(|n| n.as_str().map(str::to_owned));
                    Some((module.clone(), names.collect::<Option<_>>()?))
                }));
        }
        if let Some(Value::Array(presets)) = value.get("presets") {
            settings.presets = presets.iter().filter_map(Preset::read).collect();
        }
        if let Some(own) = value.get("colours") {
            picks(own, None, &mut settings.colours);
        }
        if let Some(Value::Object(consoles)) = value.get("consoles") {
            for (console, own) in consoles {
                picks(own, Some(console), &mut settings.colours);
            }
        }
        if let Some(motion) = value.get("motion").and_then(Value::as_str) {
            settings.motion = (Motion::ALL.into_iter())
                .find(|m| m.id() == motion)
                .unwrap_or_default();
        }
        if let Some(power) = value.get("power").and_then(Value::as_str) {
            settings.power = (Power::ALL.into_iter())
                .find(|p| p.id() == power)
                .unwrap_or_default();
        }
        if let Some(midi) = value.get("midi") {
            settings.midi = Setups::read(midi);
        }
        if let Some(output) = value.get("output").and_then(Value::as_str) {
            settings.output = output.to_owned();
        }
        if let Some(caps) = value.get("caps") {
            for (place, worn) in Place::ALL.iter().zip(&mut settings.caps) {
                if let Some(id) = caps.get(place.id()).and_then(Value::as_str) {
                    id.clone_into(worn);
                }
            }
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
    /// differ from the defaults, the metering before the faders, the
    /// panels on the pads' place, live playing and the screen reader only
    /// when on, the artwork only when off, the tape stop and the
    /// metronome's sound only when they are not the first ones.
    pub fn write(&self) -> String {
        let mut text = format!(
            "{{\"version\":{VERSION},\"status\":{},\"metronome\":{}",
            self.status,
            self.metronome.value()
        );
        if self.tape != Self::default().tape {
            text.push_str(&format!(",\"tape\":{}", self.tape));
        }
        if self.prefader {
            text.push_str(",\"prefader\":true");
        }
        if self.on_pads {
            text.push_str(",\"on_pads\":true");
        }
        if !self.artwork {
            text.push_str(",\"artwork\":false");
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
                let names = names.iter().map(|n| Value::String(n.clone()));
                (module.clone(), Value::Array(names.collect()))
            });
            text.push_str(&format!(",\"orders\":{}", Value::Object(each.collect())));
        }
        if !self.presets.is_empty() {
            let each = Value::Array(self.presets.iter().map(Preset::value).collect());
            text.push_str(&format!(",\"presets\":{each}"));
        }
        if self.colours.iter().any(|p| p.of.is_none()) {
            text.push_str(&format!(",\"colours\":{}", self.picked(None)));
        }
        let mut consoles: Vec<(String, Value)> = Vec::new();
        for of in self.colours.iter().filter_map(|p| p.of.as_ref()) {
            if !consoles.iter().any(|(console, _)| console == of) {
                consoles.push((of.clone(), self.picked(Some(of))));
            }
        }
        if !consoles.is_empty() {
            text.push_str(&format!(",\"consoles\":{}", Value::Object(consoles)));
        }
        if self.motion != Motion::System {
            text.push_str(&format!(",\"motion\":\"{}\"", self.motion.id()));
        }
        if self.power != Power::Auto {
            text.push_str(&format!(",\"power\":\"{}\"", self.power.id()));
        }
        if let Some(midi) = self.midi.value() {
            text.push_str(&format!(",\"midi\":{midi}"));
        }
        if !self.output.is_empty() {
            let output = Value::String(self.output.clone());
            text.push_str(&format!(",\"output\":{output}"));
        }
        let caps: Vec<(String, Value)> = (Place::ALL.iter().zip(&self.caps))
            .filter(|(_, id)| !id.is_empty())
            .map(|(place, id)| (place.id().to_owned(), Value::String(id.clone())))
            .collect();
        if !caps.is_empty() {
            text.push_str(&format!(",\"caps\":{}", Value::Object(caps)));
        }
        text.push('}');
        text
    }

    /// The settings with `group` in the palette colour `name`: for the
    /// console kept as `of`, or for all, each console's own pick let go.
    pub fn recoloured(&self, of: Option<&str>, group: &'static str, name: &'static str) -> Self {
        let mut next = self.clone();
        let over = |p: &Pick| p.group == group && (of.is_none() || p.of.as_deref() == of);
        next.colours.retain(|p| !over(p));
        let of = of.map(str::to_owned);
        next.colours.push(Pick { of, group, name });
        next
    }

    /// The settings without the colours of the console kept as `of`, or
    /// without any.
    pub fn plain(&self, of: Option<&str>) -> Self {
        let mut next = self.clone();
        (next.colours).retain(|p| of.is_some() && p.of.as_deref() != of);
        next
    }

    /// The value that keeps the picks for `of`.
    fn picked(&self, of: Option<&str>) -> Value {
        let own = self.colours.iter().filter(|p| p.of.as_deref() == of);
        let each = own.map(|p| (p.group.to_owned(), Value::String(p.name.to_owned())));
        Value::Object(each.collect())
    }

    /// The order the player gave `module`'s sections; empty for its own.
    pub fn order(&self, module: &str) -> &[String] {
        self.orders.get(module).map_or(&[], Vec::as_slice)
    }
}

/// Adds the picks `value` keeps for `of`, those of known groups and
/// colours, to `picks`.
fn picks(value: &Value, of: Option<&String>, picks: &mut Vec<Pick>) {
    let Value::Object(colours) = value else {
        return;
    };
    picks.extend(colours.iter().filter_map(|(group, name)| {
        let name = name.as_str()?;
        Some(Pick {
            of: of.cloned(),
            group: GROUPS.iter().find(|g| g.id == group)?.id,
            name: PALETTE.iter().find(|p| **p == name)?,
        })
    }));
}

/// `value` as this version writes it, one step a version.
fn upgrade(mut value: Value) -> Value {
    let version = value.get("version").and_then(Value::as_f64);
    if let Value::Object(fields) = &mut value
        && version.is_none_or(|v| v < 2.0)
    {
        // The metronome was one switch.
        for (key, field) in fields.iter_mut().filter(|(key, _)| key == "click") {
            *key = "metronome".to_owned();
            let on = core::mem::replace(field, Value::Null);
            *field = Value::Object(vec![("on".to_owned(), on)]);
        }
    }
    value
}

/// What the settings call `sound`.
fn sound_id(sound: Sound) -> &'static str {
    match sound {
        Sound::Beep => "beep",
        Sound::Tick => "tick",
        Sound::Wood => "wood",
        Sound::Low => "low",
    }
}

impl Metronome {
    /// The metronome `value` keeps: what is missing or no value it can
    /// have reads as the default.
    fn read(value: &Value) -> Self {
        let mut kept = Self::default();
        if let Some(&Value::Bool(on)) = value.get("on") {
            kept.on = on;
        }
        let number = |key: &str, low: f64, high: f64| {
            let number = value.get(key).and_then(Value::as_f64);
            number.filter(|n| (low..=high).contains(n))
        };
        if let Some(level) = number("level", LEVEL[0].into(), LEVEL[1].into()) {
            kept.click.level = level as f32;
        }
        if let Some(id) = value.get("sound").and_then(Value::as_str) {
            let named = Sound::ALL.into_iter().find(|&s| sound_id(s) == id);
            kept.click.sound = named.unwrap_or_default();
        }
        if let Some(&Value::Bool(accent)) = value.get("accent") {
            kept.click.accent = accent;
        }
        if let Some(clicks) = number("clicks", 1.0, MAX_CLICKS.into()) {
            kept.click.clicks = clicks as u8;
        }
        if let Some(bars) = number("countIn", 0.0, 2.0) {
            kept.count_in = bars as u16;
        }
        kept
    }

    /// What keeps it: whether it is on, and what is not the default.
    fn value(&self) -> Value {
        let (was, click) = (Self::default(), self.click);
        let number = |n: f64| Value::Number(n);
        let mut fields = vec![("on", Value::Bool(self.on))];
        if click.level != was.click.level {
            fields.push(("level", number(click.level.into())));
        }
        if click.sound != was.click.sound {
            fields.push(("sound", Value::String(sound_id(click.sound).to_owned())));
        }
        if click.accent != was.click.accent {
            fields.push(("accent", Value::Bool(click.accent)));
        }
        if click.clicks != was.click.clicks {
            fields.push(("clicks", number(click.clicks.into())));
        }
        if self.count_in != was.count_in {
            fields.push(("countIn", number(self.count_in.into())));
        }
        let named = fields.into_iter().map(|(key, v)| (key.to_owned(), v));
        Value::Object(named.collect())
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::keys::{Combo, Command, View};

    /// A settings file may hold any names at all.
    #[test]
    fn a_name_with_a_quote_reads_back() {
        let text = r#"{"version":2,"orders":{"a\"b":["c\\","d\"}"]}}"#;
        let settings = Settings::read(text);
        assert_eq!(settings.orders.len(), 1);
        assert_eq!(Settings::read(&settings.write()), settings);
    }

    #[test]
    fn settings_read_back_what_they_write() {
        let off = Settings {
            status: false,
            metronome: Metronome {
                on: true,
                ..Metronome::default()
            },
            ..Settings::default()
        };
        assert_eq!(Settings::read(&off.write()), off);
        assert_eq!(
            off.write(),
            r#"{"version":2,"status":false,"metronome":{"on":true}}"#
        );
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
            on_pads: true,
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

    /// Every version's text reads whole, and what is written next is this
    /// version's.
    #[test]
    fn pattern_e4_a_text_from_each_version_reads_whole() {
        let on = |text: &str| Settings::read(text).metronome.on;
        let first = r#"{"version":1,"status":false,"click":true,"reader":true}"#;
        let kept = Settings::read(first);
        assert!(kept.metronome.on && kept.reader && !kept.status);
        assert_eq!(kept.metronome.click, Click::default());
        assert_eq!(Settings::read(&kept.write()), kept);
        assert!(!kept.write().contains("click"));
        // One from before versions were written is the first's.
        assert!(on(r#"{"click":true}"#));
        assert!(!on(r#"{"version":1,"click":"yes"}"#));
        // The second's own text is left as it is.
        assert!(on(r#"{"version":2,"click":false,"metronome":{"on":true}}"#));
        assert!(!on(r#"{"version":2,"click":true}"#));
    }

    #[test]
    fn settings_metronome_and_tape_read_back_what_they_write() {
        let mut kept = Settings {
            tape: 0.0,
            ..Settings::default()
        };
        for (i, sound) in Sound::ALL.into_iter().enumerate() {
            kept.metronome = Metronome {
                on: true,
                click: Click {
                    level: -6.0 * i as f32,
                    sound,
                    accent: i == 0,
                    clicks: 1 + i as u8,
                },
                count_in: i as u16 % 3,
            };
            assert_eq!(Settings::read(&kept.write()), kept);
        }
        for tape in TAPES {
            kept.tape = tape;
            assert_eq!(Settings::read(&kept.write()), kept);
        }
        let odd = r#"{"version":2,"tape":3,"metronome":{"on":true,"level":9,"sound":"gong","clicks":0,"countIn":7}}"#;
        let mut plain = Settings::default();
        plain.metronome.on = true;
        assert_eq!(Settings::read(odd), plain);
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
            r#"{"version":2,"status":true,"metronome":{"on":false},"keys":{"Show(Sequencer)":[],"Show(Mixer)":["KeyQ"]}}"#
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
