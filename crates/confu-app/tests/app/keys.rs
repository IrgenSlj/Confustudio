//! D3: the keymap is data, and CI fails when it conflicts.

use std::collections::HashMap;

use confu_app::keys::{Combo, Command, Keymap, Preset, RESERVED, TABLE, code, default_pairs};
use egui::{Key, Modifiers};

/// A seeded xorshift, so a failure repeats.
struct Rng(u64);

impl Rng {
    fn next(&mut self) -> u64 {
        self.0 ^= self.0 << 13;
        self.0 ^= self.0 >> 7;
        self.0 ^= self.0 << 17;
        self.0
    }
    fn coin(&mut self) -> bool {
        self.next() & 1 == 1
    }
}

#[test]
fn pattern_d3_no_key_runs_two_commands() {
    let mut taken: HashMap<Combo, Command> = HashMap::new();
    for (text, command) in default_pairs() {
        let combo = Combo::parse(text).unwrap_or_else(|| panic!("{text} is not a combo"));
        assert_eq!(
            combo.to_string(),
            text,
            "{text} is written as it reads back"
        );
        if let Some(other) = taken.insert(combo, command) {
            panic!("{text} runs both {other:?} and {command:?}");
        }
    }
    let keymap = Keymap::defaults();
    for (combo, command) in &taken {
        assert_eq!(keymap.command(*combo), Some(*command));
    }
}

#[test]
fn pattern_d3_the_note_keys_stay_free() {
    for (text, command) in default_pairs() {
        let combo = Combo::parse(text).expect("a combo");
        assert!(
            !(combo.plain() && RESERVED.contains(&combo.key())),
            "{command:?} takes the note key {text}"
        );
    }
}

#[test]
fn pattern_d3_each_command_is_listed_once() {
    for (i, row) in TABLE.iter().enumerate() {
        assert!(!row.keys.is_empty(), "{:?} has no key", row.command);
        let again = TABLE[i + 1..].iter().find(|r| r.command == row.command);
        assert!(again.is_none(), "{:?} is listed twice", row.command);
    }
    let tracks = default_pairs()
        .filter(|(_, c)| matches!(c, Command::Track(_)))
        .count();
    assert_eq!(tracks, usize::from(confu_app::keys::DIGIT_TRACKS));
}

/// Any press with a code reads back as the combo it wrote, on a Mac and
/// elsewhere.
#[test]
fn a_press_reads_back_as_it_is_written() {
    let keys: Vec<Key> = Key::ALL
        .iter()
        .copied()
        .filter(|&k| code(k).is_some())
        .collect();
    let mut rng = Rng(0x9e37_79b9_7f4a_7c15);
    for _ in 0..2000 {
        let key = keys[(rng.next() % keys.len() as u64) as usize];
        let mac = rng.coin();
        let (command, ctrl) = (rng.coin(), rng.coin());
        let m = Modifiers {
            alt: rng.coin(),
            shift: rng.coin(),
            // Elsewhere Ctrl is the command key; on a Mac they differ.
            ctrl: if mac { ctrl } else { command },
            mac_cmd: mac && command,
            command,
        };
        let combo = Combo::of(key, m);
        assert_eq!(
            Combo::parse(&combo.to_string()),
            Some(combo),
            "{m:?} {key:?}"
        );
        assert_eq!(
            combo.plain(),
            !(m.alt || m.shift || m.command || (mac && ctrl))
        );
    }
}

#[test]
fn combos_are_written_one_way() {
    for bad in [
        "KeyZ+Mod",
        "Shift+Mod+KeyZ",
        "Mod+Mod+KeyZ",
        "Mod+",
        "Z",
        "Super+KeyZ",
        "",
    ] {
        assert_eq!(Combo::parse(bad), None, "{bad:?}");
    }
    assert!(Combo::parse("Mod+Ctrl+Alt+Shift+F2").is_some());
}

/// Keys a browser or the computer never gives a page, with the command key.
const KEPT_AWAY: [&str; 6] = [
    "Mod+KeyT",
    "Mod+KeyW",
    "Mod+KeyN",
    "Mod+KeyQ",
    "Mod+KeyM",
    "Mod+Shift+KeyT",
];

/// R23: each preset moves only keys a command may take, none of them
/// twice, leaves every command a key, and is known again once kept.
#[test]
fn every_key_preset_reaches_every_command() {
    for preset in Preset::ALL {
        let mut taken: HashMap<&str, Command> = HashMap::new();
        for &(command, keys) in preset.moves() {
            assert!(!keys.is_empty(), "{preset:?} leaves {command:?} no key");
            for &key in keys {
                let combo = Combo::parse(key).unwrap_or_else(|| panic!("{key} is not a combo"));
                assert_eq!(combo.to_string(), key);
                assert!(combo.free(), "{preset:?}: {key} is a note key");
                assert!(!KEPT_AWAY.contains(&key), "{key} is the browser's");
                if let Some(other) = taken.insert(key, command) {
                    panic!("{preset:?}: {key} runs {other:?} and {command:?}");
                }
            }
        }
        let keymap = preset.keymap();
        for (key, command) in taken {
            let combo = Combo::parse(key).expect("a combo");
            assert_eq!(keymap.command(combo), Some(command), "{preset:?}: {key}");
        }
        for command in Command::all() {
            let some = keymap.combos(command).next();
            assert!(some.is_some(), "{preset:?} leaves {command:?} no key");
        }
        let kept: Vec<(String, Vec<String>)> = (keymap.changes().into_iter())
            .map(|(c, keys)| (c.id(), keys.iter().map(Combo::to_string).collect()))
            .collect();
        assert_eq!(Preset::of(&Keymap::with(&kept)), Some(preset));
    }
    let mut own = Keymap::defaults();
    let free = Combo::parse("Shift+KeyQ").expect("a combo");
    own.bind(Command::Save, free).expect("a free key");
    assert_eq!(Preset::of(&own), None, "keys of the player's own");
}
