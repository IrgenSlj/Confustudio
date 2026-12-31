//! The left octave of the roll's piano on the computer's keyboard: two rows
//! of letters laid out as its white and black keys, each held as a finger.

use egui::{Event, Key};

use super::*;

/// The keys from C to B, by their place on the keyboard.
const LETTERS: [Key; 12] = [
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
];

/// The letter that plays the piano's `n`th key.
pub(super) fn letter(n: i32) -> Option<&'static str> {
    Some(LETTERS.get(usize::try_from(n).ok()?)?.name())
}

/// The press of `key`, as a finger of its own.
fn hold(key: Key) -> u64 {
    Id::unique(("roll letter", key)).value()
}

impl State {
    /// Plays the letters pressed while the roll `takes` them, and lifts the
    /// ones let go, whatever took their place since.
    pub fn typed(&mut self, cx: &Cx, events: &mut Vec<Event>, takes: bool, out: &mut Vec<Action>) {
        events.retain(|event| {
            if matches!(event, Event::WindowFocused(false)) {
                out.extend(self.letters.drain(..).map(|k| Action::Lift(hold(k))));
            }
            let &Event::Key {
                physical_key: Some(key),
                pressed,
                repeat,
                modifiers,
                ..
            } = event
            else {
                return true;
            };
            let Some(n) = LETTERS.iter().position(|&k| k == key) else {
                return true;
            };
            if !pressed {
                if let Some(at) = self.letters.iter().position(|&k| k == key) {
                    self.letters.remove(at);
                    out.push(Action::Lift(hold(key)));
                }
                return true;
            }
            let Some(place) = self.place.filter(|_| takes && !modifiers.any()) else {
                return true;
            };
            if !repeat && !self.letters.contains(&key) {
                self.letters.push(key);
                self.strike(cx, hold(key), Pos2::ZERO, place.piano + n as i32, out);
            }
            false
        });
    }
}
