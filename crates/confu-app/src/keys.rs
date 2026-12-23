//! The computer keyboard (D3): which key runs which command, as data.
//!
//! Keys are physical, so a binding stays where it is on any layout. A combo
//! is written as the key's code with its modifiers before it, as in
//! `Shift+Space` or `Mod+KeyZ`, where Mod is the command key on a Mac and
//! Ctrl elsewhere. The note keys and the held performance keys are fixed:
//! no command may take one without a modifier.

mod preset;

use core::fmt;

use confu_widgets::strings::Text;
use egui::{Event, InputState, Key, Modifiers};

pub use preset::Preset;

/// A view a key brings up.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum View {
    /// The sequencer.
    Sequencer,
    /// The mixer.
    Mixer,
    /// The piano roll.
    Roll,
    /// Automation and LFOs.
    Automation,
    /// The effects.
    Effects,
    /// The project.
    Project,
    /// Settings.
    Settings,
    /// The selected track's instrument.
    Instrument,
}

/// What a key can run.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum Command {
    /// Play, or pause where it is.
    PlayPause,
    /// Playing: stop. Stopped: play from the start.
    Restart,
    /// Arm or disarm recording.
    Arm,
    /// Writes the last phrase played while nothing recorded.
    Capture,
    /// The metronome on or off.
    Metronome,
    /// Bring up a view.
    Show(View),
    /// Show which key does what.
    Hints,
    /// Move in on the device.
    ZoomIn,
    /// Move out from the device.
    ZoomOut,
    /// Show the whole device.
    Fit,
    /// Select the master.
    Master,
    /// Select a track, counted from 1.
    Track(u8),
    /// The track above.
    PreviousTrack,
    /// The track below.
    NextTrack,
    /// Move the selected track, or the focused track key's, one place
    /// left.
    MoveTrackLeft,
    /// One place right.
    MoveTrackRight,
    /// Group the picked tracks, or the selected one.
    Group,
    /// Mute the selected track.
    Mute,
    /// Solo the selected track.
    Solo,
    /// Add a track.
    AddTrack,
    /// Rename the selected track.
    Rename,
    /// Delete the selection.
    Delete,
    /// Undo the newest step.
    Undo,
    /// Redo the newest undone step.
    Redo,
    /// Save now.
    Save,
    /// Export the song file.
    Export,
    /// The step to the left.
    PreviousStep,
    /// The step to the right.
    NextStep,
    /// Switch the step on or off.
    ToggleStep,
    /// The pattern before.
    PreviousPattern,
    /// The pattern after.
    NextPattern,
    /// The note keys an octave down.
    OctaveDown,
    /// The note keys an octave up.
    OctaveUp,
}

/// Tracks a digit key can select: 1 to 9 alone, 10 to 19 with Shift.
pub const DIGIT_TRACKS: u8 = 19;

/// One row of the table: the command, its name, its group, its keys.
pub struct Binding {
    /// What runs.
    pub command: Command,
    /// What the key list calls it.
    pub name: Text,
    /// The heading it is listed under.
    pub group: Text,
    /// Its keys, as combos are written.
    pub keys: &'static [&'static str],
}

const fn row(command: Command, name: Text, group: Text, keys: &'static [&'static str]) -> Binding {
    Binding {
        command,
        name,
        group,
        keys,
    }
}

/// The default keys. The track digits follow from [`DIGIT_TRACKS`] and are
/// not listed here.
pub const TABLE: &[Binding] = &[
    row(
        Command::PlayPause,
        Text::PlayOrPause,
        Text::Transport,
        &["Space"],
    ),
    row(
        Command::Restart,
        Text::Restart,
        Text::Transport,
        &["Shift+Space"],
    ),
    row(Command::Arm, Text::Arm, Text::Transport, &["Shift+KeyR"]),
    row(
        Command::Capture,
        Text::Capture,
        Text::Transport,
        &["Shift+KeyC"],
    ),
    row(
        Command::Metronome,
        Text::Metronome,
        Text::Transport,
        &["Shift+KeyK"],
    ),
    row(
        Command::Show(View::Sequencer),
        Text::ShowSequencer,
        Text::Views,
        &["KeyQ"],
    ),
    row(
        Command::Show(View::Roll),
        Text::ShowRoll,
        Text::Views,
        &["KeyW"],
    ),
    row(
        Command::Show(View::Mixer),
        Text::ShowMixer,
        Text::Views,
        &["KeyE"],
    ),
    row(
        Command::Show(View::Automation),
        Text::ShowAutomation,
        Text::Views,
        &["KeyR"],
    ),
    row(
        Command::Show(View::Effects),
        Text::ShowEffects,
        Text::Views,
        &["KeyT"],
    ),
    row(
        Command::Show(View::Project),
        Text::ShowProject,
        Text::Views,
        &["KeyY"],
    ),
    row(
        Command::Show(View::Settings),
        Text::ShowSettings,
        Text::Views,
        &["KeyU"],
    ),
    row(
        Command::Show(View::Instrument),
        Text::ShowInstrument,
        Text::Views,
        &["KeyI"],
    ),
    row(Command::Hints, Text::Hints, Text::Views, &["Shift+Slash"]),
    row(Command::ZoomIn, Text::ZoomIn, Text::Views, &["Mod+Equal"]),
    row(Command::ZoomOut, Text::ZoomOut, Text::Views, &["Mod+Minus"]),
    row(Command::Fit, Text::Fit, Text::Views, &["Mod+Digit0"]),
    row(
        Command::Master,
        Text::SelectMaster,
        Text::Tracks,
        &["Digit0"],
    ),
    row(
        Command::PreviousTrack,
        Text::PreviousTrack,
        Text::Tracks,
        &["ArrowUp"],
    ),
    row(
        Command::NextTrack,
        Text::NextTrack,
        Text::Tracks,
        &["ArrowDown"],
    ),
    row(
        Command::MoveTrackLeft,
        Text::MoveTrackLeft,
        Text::Tracks,
        &["Alt+ArrowLeft"],
    ),
    row(
        Command::MoveTrackRight,
        Text::MoveTrackRight,
        Text::Tracks,
        &["Alt+ArrowRight"],
    ),
    row(
        Command::Group,
        Text::GroupTracks,
        Text::Tracks,
        &["Mod+KeyG"],
    ),
    row(
        Command::Mute,
        Text::MuteTrack,
        Text::Tracks,
        &["Shift+KeyM"],
    ),
    row(
        Command::Solo,
        Text::SoloTrack,
        Text::Tracks,
        &["Shift+KeyS"],
    ),
    row(
        Command::AddTrack,
        Text::AddTrack,
        Text::Tracks,
        &["Insert", "Shift+KeyN"],
    ),
    row(Command::Rename, Text::RenameTrack, Text::Tracks, &["F2"]),
    row(
        Command::Delete,
        Text::Delete,
        Text::Tracks,
        &["Delete", "Backspace"],
    ),
    row(Command::Undo, Text::Undo, Text::Edit, &["Mod+KeyZ"]),
    row(
        Command::Redo,
        Text::Redo,
        Text::Edit,
        &["Mod+Shift+KeyZ", "Mod+KeyY"],
    ),
    row(Command::Save, Text::Save, Text::Edit, &["Mod+KeyS"]),
    row(
        Command::Export,
        Text::Export,
        Text::Edit,
        &["Mod+Shift+KeyE"],
    ),
    row(
        Command::PreviousStep,
        Text::PreviousStep,
        Text::Sequencer,
        &["ArrowLeft"],
    ),
    row(
        Command::NextStep,
        Text::NextStep,
        Text::Sequencer,
        &["ArrowRight"],
    ),
    row(
        Command::ToggleStep,
        Text::ToggleStep,
        Text::Sequencer,
        &["Enter"],
    ),
    row(
        Command::PreviousPattern,
        Text::PreviousPattern,
        Text::Sequencer,
        &["BracketLeft"],
    ),
    row(
        Command::NextPattern,
        Text::NextPattern,
        Text::Sequencer,
        &["BracketRight"],
    ),
    row(
        Command::OctaveDown,
        Text::OctaveDown,
        Text::Keys,
        &["Minus"],
    ),
    row(Command::OctaveUp, Text::OctaveUp, Text::Keys, &["Equal"]),
];

/// Keys no command may take unmodified: an octave of note keys from C,
/// the drum keys among them, the held fill, repeat and arp keys, and
/// Escape, which closes, cancels or goes back.
pub const RESERVED: &[Key] = &[
    Key::Z,
    Key::S,
    Key::X,
    Key::D,
    Key::C,
    Key::V,
    Key::G,
    Key::B,
    Key::H,
    Key::N,
    Key::J,
    Key::M,
    Key::F,
    Key::Escape,
];

/// Modifier bits of a [`Combo`], in the order a combo is written.
const MOD: u8 = 1;
const CTRL: u8 = 2;
const ALT: u8 = 4;
const SHIFT: u8 = 8;
const MODIFIERS: [(u8, &str); 4] = [(MOD, "Mod"), (CTRL, "Ctrl"), (ALT, "Alt"), (SHIFT, "Shift")];

/// A physical key with the modifiers held with it.
#[derive(Clone, Copy, Debug, PartialEq, Eq, Hash)]
pub struct Combo {
    mods: u8,
    key: Key,
}

impl Combo {
    /// Reads a combo as the table writes it; `None` for anything else,
    /// including a modifier written twice or out of order.
    pub fn parse(text: &str) -> Option<Self> {
        let mut parts: Vec<&str> = text.split('+').collect();
        let key = from_code(parts.pop()?)?;
        let mut mods = 0;
        let mut order = MODIFIERS.iter();
        for part in parts {
            let &(bit, _) = order.by_ref().find(|(_, name)| *name == part)?;
            mods |= bit;
        }
        Some(Self { mods, key })
    }

    /// The combo a press makes. On a Mac, Ctrl is its own modifier beside
    /// the command key; elsewhere Ctrl is the command key.
    pub fn of(key: Key, m: Modifiers) -> Self {
        let mut mods = 0;
        for (on, bit) in [
            (m.command, MOD),
            (m.ctrl && (m.mac_cmd || !m.command), CTRL),
            (m.alt, ALT),
            (m.shift, SHIFT),
        ] {
            if on {
                mods |= bit;
            }
        }
        Self { mods, key }
    }

    /// The key.
    pub fn key(self) -> Key {
        self.key
    }

    /// Whether no modifier is held.
    pub fn plain(self) -> bool {
        self.mods == 0
    }

    /// Whether a command may take it: a key with a code, and not one of
    /// the [`RESERVED`] keys alone.
    pub fn free(self) -> bool {
        code(self.key).is_some() && !(self.plain() && RESERVED.contains(&self.key))
    }

    /// How the key list writes it: `Q`, `1`, `Shift+Space`.
    pub fn label(self) -> String {
        let written = self.to_string();
        let mut parts: Vec<&str> = written.split('+').collect();
        let key = parts.pop().unwrap_or_default();
        let key = key
            .strip_prefix("Key")
            .or_else(|| key.strip_prefix("Digit"))
            .unwrap_or(key);
        parts.push(key);
        parts.join("+")
    }
}

impl fmt::Display for Combo {
    fn fmt(&self, f: &mut fmt::Formatter<'_>) -> fmt::Result {
        for (bit, name) in MODIFIERS {
            if self.mods & bit != 0 {
                write!(f, "{name}+")?;
            }
        }
        f.write_str(code(self.key).unwrap_or("?"))
    }
}

/// The keymap: each combo runs at most one command, the first that lists
/// it.
#[derive(Clone, Debug, PartialEq, Eq)]
pub struct Keymap {
    bindings: Vec<(Combo, Command)>,
}

impl Keymap {
    /// The table's keys and the track digits.
    pub fn defaults() -> Self {
        let mut bindings = Vec::new();
        for (combo, command) in default_pairs() {
            if let Some(combo) = Combo::parse(combo) {
                bindings.push((combo, command));
            }
        }
        Self { bindings }
    }

    /// The command `combo` runs, if any.
    pub fn command(&self, combo: Combo) -> Option<Command> {
        self.bindings
            .iter()
            .find(|(c, _)| *c == combo)
            .map(|&(_, command)| command)
    }

    /// Every combo that runs `command`, in table order.
    pub fn combos(&self, command: Command) -> impl Iterator<Item = Combo> + '_ {
        self.bindings
            .iter()
            .filter(move |(_, c)| *c == command)
            .map(|&(combo, _)| combo)
    }

    /// Gives `command` the one key `combo`, taking it from the command
    /// that had it, which it returns. A key no command may take (see
    /// [`RESERVED`]) changes nothing and reads as `Err`.
    pub fn bind(&mut self, command: Command, combo: Combo) -> Result<Option<Command>, Combo> {
        if !combo.free() {
            return Err(combo);
        }
        let taken = self.command(combo).filter(|&c| c != command);
        self.set(command, &[combo]);
        Ok(taken)
    }

    /// `command` with exactly `combos`, taken from whatever had them.
    fn set(&mut self, command: Command, combos: &[Combo]) {
        (self.bindings).retain(|(combo, c)| *c != command && !combos.contains(combo));
        (self.bindings).extend(combos.iter().map(|&combo| (combo, command)));
    }

    /// Each command whose keys differ from its defaults, with its keys, in
    /// the key list's order: what a saved keymap keeps.
    pub fn changes(&self) -> Vec<(Command, Vec<Combo>)> {
        let defaults = Self::defaults();
        Command::all()
            .filter_map(|command| {
                let mine: Vec<Combo> = self.combos(command).collect();
                let default: Vec<Combo> = defaults.combos(command).collect();
                (mine != default).then_some((command, mine))
            })
            .collect()
    }

    /// The defaults with `changes` made, in order. A change naming a
    /// command or key this build does not know, or a key no command may
    /// take, is left out.
    pub fn with(changes: &[(String, Vec<String>)]) -> Self {
        let mut keymap = Self::defaults();
        for (id, keys) in changes {
            let Some(command) = Command::all().find(|c| c.id() == *id) else {
                continue;
            };
            let combos: Option<Vec<Combo>> = (keys.iter())
                .map(|k| Combo::parse(k).filter(|c| c.free()))
                .collect();
            if let Some(combos) = combos {
                keymap.set(command, &combos);
            }
        }
        keymap
    }

    /// The commands this frame's key presses run, in order, taken from
    /// `events` so that no view acts on the same press. A key typed into a
    /// text field is the field's; so are the keys a focused control moves
    /// with or presses with, when pressed alone. Holding a key repeats only
    /// the commands that step through something.
    pub fn commands(&self, events: &mut Vec<Event>, focus: Keyboard) -> Vec<Command> {
        if focus == Keyboard::Typing {
            return Vec::new();
        }
        let mut out = Vec::new();
        events.retain(|event| {
            let &Event::Key {
                physical_key: Some(key),
                pressed: true,
                repeat,
                modifiers,
                ..
            } = event
            else {
                return true;
            };
            let combo = Combo::of(key, modifiers);
            let kept = match focus {
                Keyboard::Control => CONTROL_KEYS.contains(&key),
                Keyboard::Value => CONTROL_KEYS.contains(&key) || VALUE_KEYS.contains(&key),
                Keyboard::Free | Keyboard::Typing => false,
            };
            if kept && combo.plain() {
                return true;
            }
            let Some(command) = self.command(combo) else {
                return true;
            };
            if !repeat || command.repeats() {
                out.push(command);
            }
            false
        });
        out
    }
}

/// Presses of `key` with exactly `modifiers` held, taken from this
/// frame's input: a focused control takes only its own combos, and with
/// any other modifier the key stays the keymap's.
pub(crate) fn take(i: &mut InputState, modifiers: Modifiers, key: Key) -> usize {
    let combo = Combo::of(key, modifiers);
    let mut count = 0;
    i.events.retain(|event| {
        let hit = matches!(
            *event,
            Event::Key { key: k, modifiers: m, pressed: true, .. } if Combo::of(k, m) == combo
        );
        count += usize::from(hit);
        !hit
    });
    count
}

/// The first key pressed this frame, for a command to take: every key
/// and every character typed is taken from `events`, so nothing else acts
/// on them while a key is awaited.
pub fn listen(events: &mut Vec<Event>) -> Option<Combo> {
    let mut first = None;
    events.retain(|event| match *event {
        Event::Key {
            physical_key: Some(key),
            pressed,
            repeat,
            modifiers,
            ..
        } => {
            if pressed && !repeat && first.is_none() {
                first = Some(Combo::of(key, modifiers));
            }
            false
        }
        Event::Key { .. } | Event::Text(_) => false,
        _ => true,
    });
    first
}

/// Presses of Enter or Space alone: what presses a focused control.
pub(crate) fn presses(i: &mut InputState) -> usize {
    take(i, Modifiers::NONE, Key::Enter) + take(i, Modifiers::NONE, Key::Space)
}

/// What has the keyboard as a frame begins, and so which keys it keeps.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum Keyboard {
    /// Nothing: every key is the keymap's.
    Free,
    /// A field being typed in: it takes every key.
    Typing,
    /// A control: it keeps its own keys.
    Control,
    /// A control that moves a value: it keeps Delete and Backspace too,
    /// which take its value away.
    Value,
}

/// The keys a focused value control takes as well, to take its value
/// away.
const VALUE_KEYS: [Key; 2] = [Key::Delete, Key::Backspace];

/// The keys a focused control takes for itself when pressed alone.
const CONTROL_KEYS: [Key; 10] = [
    Key::Space,
    Key::Enter,
    Key::Tab,
    Key::Escape,
    Key::ArrowUp,
    Key::ArrowDown,
    Key::ArrowLeft,
    Key::ArrowRight,
    Key::Home,
    Key::End,
];

impl Command {
    /// Every command a key can run, in the key list's order: the table's,
    /// then the tracks'.
    pub fn all() -> impl Iterator<Item = Command> {
        (TABLE.iter().map(|b| b.command)).chain((1..=DIGIT_TRACKS).map(Command::Track))
    }

    /// What the key list calls it.
    pub fn name(self) -> String {
        match self {
            Command::Track(n) => Text::SelectTrack.with(n),
            _ => (TABLE.iter().find(|b| b.command == self))
                .map_or_else(String::new, |b| b.name.name().to_owned()),
        }
    }

    /// The heading the key list puts it under.
    pub fn group(self) -> Text {
        (TABLE.iter().find(|b| b.command == self)).map_or(Text::Tracks, |b| b.group)
    }

    /// The name a saved keymap knows it by: `Show(Mixer)`, `Track(3)`.
    pub fn id(self) -> String {
        format!("{self:?}")
    }

    /// Whether it is the studio's own, whichever console is in hand: the
    /// clock, the steps back, the file, the view and the settings. The rest
    /// is the groovebox's.
    pub(crate) fn shared(self) -> bool {
        matches!(
            self,
            Command::PlayPause
                | Command::Restart
                | Command::Metronome
                | Command::Undo
                | Command::Redo
                | Command::Save
                | Command::Export
                | Command::ZoomIn
                | Command::ZoomOut
                | Command::Fit
                | Command::Hints
                | Command::Show(View::Settings)
        )
    }

    /// Whether holding its key runs it again.
    pub fn repeats(self) -> bool {
        matches!(
            self,
            Command::Undo
                | Command::Redo
                | Command::PreviousTrack
                | Command::NextTrack
                | Command::MoveTrackLeft
                | Command::MoveTrackRight
                | Command::PreviousStep
                | Command::NextStep
                | Command::PreviousPattern
                | Command::NextPattern
                | Command::ZoomIn
                | Command::ZoomOut
        )
    }
}

/// Every default combo with its command: the table, then the track digits.
pub fn default_pairs() -> impl Iterator<Item = (&'static str, Command)> {
    let table = TABLE
        .iter()
        .flat_map(|b| b.keys.iter().map(|&k| (k, b.command)));
    table.chain((1..=DIGIT_TRACKS).map(|n| (DIGIT_KEYS[usize::from(n - 1)], Command::Track(n))))
}

const DIGIT_KEYS: [&str; DIGIT_TRACKS as usize] = [
    "Digit1",
    "Digit2",
    "Digit3",
    "Digit4",
    "Digit5",
    "Digit6",
    "Digit7",
    "Digit8",
    "Digit9",
    "Shift+Digit0",
    "Shift+Digit1",
    "Shift+Digit2",
    "Shift+Digit3",
    "Shift+Digit4",
    "Shift+Digit5",
    "Shift+Digit6",
    "Shift+Digit7",
    "Shift+Digit8",
    "Shift+Digit9",
];

/// A key's code as UI Events writes it, for the keys a combo may use.
pub fn code(key: Key) -> Option<&'static str> {
    Some(match key {
        Key::A => "KeyA",
        Key::B => "KeyB",
        Key::C => "KeyC",
        Key::D => "KeyD",
        Key::E => "KeyE",
        Key::F => "KeyF",
        Key::G => "KeyG",
        Key::H => "KeyH",
        Key::I => "KeyI",
        Key::J => "KeyJ",
        Key::K => "KeyK",
        Key::L => "KeyL",
        Key::M => "KeyM",
        Key::N => "KeyN",
        Key::O => "KeyO",
        Key::P => "KeyP",
        Key::Q => "KeyQ",
        Key::R => "KeyR",
        Key::S => "KeyS",
        Key::T => "KeyT",
        Key::U => "KeyU",
        Key::V => "KeyV",
        Key::W => "KeyW",
        Key::X => "KeyX",
        Key::Y => "KeyY",
        Key::Z => "KeyZ",
        Key::Num0 => "Digit0",
        Key::Num1 => "Digit1",
        Key::Num2 => "Digit2",
        Key::Num3 => "Digit3",
        Key::Num4 => "Digit4",
        Key::Num5 => "Digit5",
        Key::Num6 => "Digit6",
        Key::Num7 => "Digit7",
        Key::Num8 => "Digit8",
        Key::Num9 => "Digit9",
        Key::Space => "Space",
        Key::Enter => "Enter",
        Key::Tab => "Tab",
        Key::Escape => "Escape",
        Key::Backspace => "Backspace",
        Key::Delete => "Delete",
        Key::Insert => "Insert",
        Key::Home => "Home",
        Key::End => "End",
        Key::PageUp => "PageUp",
        Key::PageDown => "PageDown",
        Key::ArrowUp => "ArrowUp",
        Key::ArrowDown => "ArrowDown",
        Key::ArrowLeft => "ArrowLeft",
        Key::ArrowRight => "ArrowRight",
        Key::OpenBracket => "BracketLeft",
        Key::CloseBracket => "BracketRight",
        Key::Minus => "Minus",
        Key::Equals => "Equal",
        Key::Slash => "Slash",
        Key::Backslash => "Backslash",
        Key::Semicolon => "Semicolon",
        Key::Quote => "Quote",
        Key::Comma => "Comma",
        Key::Period => "Period",
        Key::Backtick => "Backquote",
        Key::F1 => "F1",
        Key::F2 => "F2",
        Key::F3 => "F3",
        Key::F4 => "F4",
        Key::F5 => "F5",
        Key::F6 => "F6",
        Key::F7 => "F7",
        Key::F8 => "F8",
        Key::F9 => "F9",
        Key::F10 => "F10",
        Key::F11 => "F11",
        Key::F12 => "F12",
        _ => return None,
    })
}

fn from_code(text: &str) -> Option<Key> {
    Key::ALL.iter().copied().find(|&k| code(k) == Some(text))
}
