//! D3: the keymap is data, and CI fails when it conflicts.

use std::collections::HashMap;

use confu_app::keys::{Combo, Command, Keymap, RESERVED, TABLE, code, default_pairs};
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
