//! The mixer's beat effects on its face: the keys that set what no light of
//! their own shows, the beats and the tempo, and the screen that says it.

use confu_modules::clubmixer::desk::{self, SETTINGS};
use confu_widgets::board::Look;

use super::{Live, State};
use crate::perform::taps::Taps;

/// The tempos a tap may set.
const TEMPOS: std::ops::RangeInclusive<f64> = 30.0..=300.0;

/// A key of the beat effects without a light.
#[derive(Clone, Copy, Debug, PartialEq)]
pub(super) enum Key {
    /// So many places along the choices of beats.
    Beats(i8),
    /// Back to the tempo of what plays.
    Auto,
    Tap,
    /// ON of SEND / RETURN, and the words over it, which open its pedals.
    Insert,
    Pedals,
}

impl Key {
    pub(super) fn of(name: &str) -> Option<Self> {
        Some(match name {
            "bfx_beat_down" => Self::Beats(-1),
            "bfx_beat_up" => Self::Beats(1),
            "bfx_auto" => Self::Auto,
            "bfx_tap" => Self::Tap,
            "sr_on" => Self::Insert,
            "sr_pedals" => Self::Pedals,
            _ => return None,
        })
    }
}

/// What a key asks of the mixer's settings.
#[derive(Clone, Copy, Debug, PartialEq)]
enum Ask {
    Beats(i8),
    /// 0 for the tempo of what plays.
    Tempo(f32),
}

/// The effects as their screen has them, and what their keys asked since.
#[derive(Default)]
pub(super) struct Rack {
    asks: Vec<Ask>,
    taps: Taps,
    /// The place along the choices of beats.
    beats: usize,
    /// The tempo it keeps, and whether that was tapped.
    tempo: f32,
    tapped: bool,
    /// SEND / RETURN has no pedal: ON opens them, and stays dark.
    pub bare: bool,
    /// The pedals were asked for: to open, or to open or shut.
    opens: Option<bool>,
}

impl Rack {
    /// The finger leaves the key.
    pub(super) fn lift(&mut self, key: Option<Key>) {
        self.opens = match key {
            Some(Key::Insert) if self.bare => Some(false),
            Some(Key::Pedals) => Some(true),
            _ => return,
        };
    }

    pub(super) fn press(&mut self, key: Key, now_ms: f64) {
        let ask = match key {
            Key::Beats(by) => Some(Ask::Beats(by)),
            Key::Auto => {
                self.taps = Taps::default();
                Some(Ask::Tempo(0.0))
            }
            Key::Tap => {
                let tempo = self.taps.tap(now_ms);
                tempo.map(|t| Ask::Tempo(t.clamp(*TEMPOS.start(), *TEMPOS.end()) as f32))
            }
            Key::Insert | Key::Pedals => None,
        };
        self.asks.extend(ask);
    }

    /// Moves the mixer's `settings` as the keys asked.
    pub(super) fn settle(&mut self, settings: &mut [f32]) {
        let [Some(beats), Some(tempo)] = PARAMS.map(desk::find) else {
            return;
        };
        for ask in self.asks.drain(..) {
            match ask {
                Ask::Beats(by) => {
                    let to = settings[beats] + f32::from(by);
                    settings[beats] = to.clamp(0.0, SETTINGS[beats].max);
                }
                Ask::Tempo(to) => settings[tempo] = to,
            }
        }
    }

    /// All the screen says.
    pub(super) fn text(&self) -> String {
        let says = [Print::From, Print::Tempo, Print::Beats(0)].map(|p| p.says(self));
        says.map(Option::unwrap_or_default).join(" ")
    }

    /// Takes what the mixer has, `source` being the tempo of what plays.
    pub(super) fn follow(&mut self, settings: &[f32], source: f32) {
        let [Some(beats), Some(tempo)] = PARAMS.map(desk::find) else {
            return;
        };
        self.beats = settings[beats] as usize;
        self.tapped = settings[tempo] > 0.0;
        self.tempo = if self.tapped { settings[tempo] } else { source };
    }
}

const PARAMS: [&str; 2] = ["bfx_beats", "bfx_tempo"];

/// What the screen prints as an example.
#[derive(Clone, Copy, Debug, PartialEq)]
pub(super) enum Print {
    /// Where the tempo is from.
    From,
    Tempo,
    /// The beats chosen, and the choice each side.
    Beats(i8),
}

impl Print {
    pub(super) fn of(look: &Look) -> Option<Self> {
        let Look::Text(label) = look else {
            return None;
        };
        Some(match &*label.text {
            "AUTO" => Self::From,
            "120" => Self::Tempo,
            "1/2" => Self::Beats(-1),
            "3/4" => Self::Beats(0),
            "1" => Self::Beats(1),
            _ => return None,
        })
    }

    pub(super) fn says(self, rack: &Rack) -> Option<String> {
        Some(match self {
            Self::From if rack.tapped => "TAP".to_owned(),
            Self::From => "AUTO".to_owned(),
            Self::Tempo => format!("{:.0}", rack.tempo),
            Self::Beats(by) => {
                let choices = desk::find(PARAMS[0])?;
                let at = rack.beats.checked_add_signed(isize::from(by))?;
                (*SETTINGS[choices].labels.get(at)?).to_owned()
            }
        })
    }
}

impl Live {
    /// The key of the beat effects that `lamp` is.
    pub(super) fn effect(&self, lamp: usize) -> Option<Key> {
        let mut keys = self.effects.iter();
        keys.find(|(i, _)| *i == lamp).map(|&(_, key)| key)
    }
}

impl State {
    /// SEND / RETURN has a pedal, or none: ON goes with the first and the
    /// last.
    pub(crate) fn pedals(&mut self, some: bool, new: bool) {
        for face in &mut self.slots {
            face.rack.bare = !some;
        }
        if new {
            self.sets("sr_on", f32::from(u8::from(some)));
        }
    }

    /// Whether the pedals were asked for since it was asked, `open` or not
    /// now, and the face that did.
    pub(crate) fn opens(&mut self, open: bool) -> bool {
        let mut slots = self.slots.iter_mut();
        let asked = slots.find_map(|face| face.rack.opens.take());
        asked.is_some_and(|toggles| toggles || !open)
    }

    /// The tempo the beat effect goes by, unless one was tapped: that of its
    /// slot, one of the channels from 0 or the master after them. One that
    /// says none keeps the last.
    pub(crate) fn effect_tempo(&mut self, of: impl Fn(usize) -> Option<f64>) {
        let slot = desk::find("bfx_slot").map(|i| self.desk()[i]);
        if let Some(tempo) = slot.and_then(|slot| of(slot as usize)) {
            self.pace = tempo as f32;
        }
    }
}
