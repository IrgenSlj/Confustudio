//! The key presets: ours, and one by the habits of each of three kinds of
//! workstation, so that hands trained on one find their keys.
//!
//! A preset lists only what it moves. What all of them share stays: Space
//! plays, the command key with Z and S undoes and saves, the arrows walk
//! tracks and steps. The note keys play, so a command by one of those
//! letters takes Shift; and a key the browser never gives away has a
//! stand-in.

use confu_widgets::strings::Text;

use super::{Combo, Command, Keymap, View};

/// Keys to start from.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum Preset {
    /// The table's own.
    Basic,
    /// By a clip launcher's habits.
    Live,
    /// By a studio workstation's.
    Logic,
    /// By a pattern workstation's.
    Loop,
}

/// Commands with the keys each takes.
pub type Moves = &'static [(Command, &'static [&'static str])];

static LIVE: Moves = &[
    (Command::Arm, &["F9", "Shift+KeyR"]),
    (Command::Metronome, &["KeyO"]),
    (Command::Show(View::Roll), &["Mod+Alt+Digit3", "KeyW"]),
    (Command::Show(View::Mixer), &["Mod+Alt+KeyM", "KeyE"]),
    (Command::Show(View::Automation), &["KeyA", "KeyR"]),
    (Command::Show(View::Project), &["Mod+Alt+KeyB", "KeyY"]),
    (Command::Show(View::Settings), &["Mod+Comma", "KeyU"]),
    (Command::Show(View::Instrument), &["Mod+Alt+Digit4", "KeyI"]),
    (Command::Master, &["Alt+Digit0"]),
    (Command::Mute, &["Digit0", "Shift+KeyM"]),
    (Command::AddTrack, &["Shift+KeyT", "Insert"]),
    (Command::Rename, &["Mod+KeyR", "F2"]),
    (Command::Export, &["Mod+Shift+KeyR"]),
];

static LOGIC: Moves = &[
    (Command::Restart, &["Enter", "Shift+Space"]),
    (Command::Arm, &["KeyR"]),
    (Command::Metronome, &["KeyK"]),
    (Command::Show(View::Roll), &["KeyP", "KeyW"]),
    (Command::Show(View::Mixer), &["Shift+KeyX", "KeyE"]),
    (Command::Show(View::Automation), &["KeyA"]),
    (Command::Show(View::Project), &["Shift+KeyB"]),
    (Command::Show(View::Settings), &["Mod+Comma", "KeyU"]),
    (Command::Show(View::Instrument), &["KeyY", "KeyI"]),
    (Command::AddTrack, &["Mod+Alt+KeyN", "Shift+KeyN"]),
    (Command::Rename, &["Shift+Enter", "F2"]),
    (Command::Export, &["Mod+KeyE"]),
    (Command::ToggleStep, &["Mod+Enter"]),
];

static LOOP: Moves = &[
    (Command::Arm, &["KeyR"]),
    (Command::Show(View::Sequencer), &["F6", "KeyQ"]),
    (Command::Show(View::Roll), &["F7", "KeyW"]),
    (Command::Show(View::Mixer), &["F9", "KeyE"]),
    (Command::Show(View::Automation), &["KeyA"]),
    (Command::Show(View::Project), &["Alt+F8", "KeyY"]),
    (Command::Show(View::Settings), &["F10", "KeyU"]),
    (Command::ZoomIn, &["PageUp", "Mod+Equal"]),
    (Command::ZoomOut, &["PageDown", "Mod+Minus"]),
    (Command::Undo, &["Mod+KeyZ", "Mod+Alt+KeyZ"]),
    (Command::Export, &["Mod+KeyR"]),
];

impl Preset {
    /// Each of them, ours first.
    pub const ALL: [Self; 4] = [Self::Basic, Self::Live, Self::Logic, Self::Loop];

    /// What the settings call it.
    pub fn text(self) -> Text {
        match self {
            Self::Basic => Text::KeysBasic,
            Self::Live => Text::KeysLive,
            Self::Logic => Text::KeysLogic,
            Self::Loop => Text::KeysLoop,
        }
    }

    /// What it moves, as [`TABLE`](super::TABLE) writes keys.
    pub fn moves(self) -> Moves {
        match self {
            Self::Basic => &[],
            Self::Live => LIVE,
            Self::Logic => LOGIC,
            Self::Loop => LOOP,
        }
    }

    /// Its keys.
    pub fn keymap(self) -> Keymap {
        let mut keymap = Keymap::defaults();
        for &(command, keys) in self.moves() {
            let combos: Vec<Combo> = keys.iter().filter_map(|k| Combo::parse(k)).collect();
            keymap.set(command, &combos);
        }
        keymap
    }

    /// The one whose keys `keymap` has, every one of them.
    pub fn of(keymap: &Keymap) -> Option<Self> {
        let changes = keymap.changes();
        (Self::ALL.into_iter()).find(|preset| preset.keymap().changes() == changes)
    }
}
