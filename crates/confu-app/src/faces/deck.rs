//! What the player's keys ask of its deck. The deck keeps its cues and its
//! loop, so a press takes the place it is at; the face only says which key.

use confu_modules::deck;

use super::{Act, Console, Live, State};

/// The tempo fader's ends, as printed over it: 8 % either way.
const RANGE: f32 = 0.08;

/// A key of the player that works its deck.
#[derive(Clone, Copy, Debug, PartialEq)]
pub(super) enum Key {
    Play,
    Cue,
    /// A hot cue, counted from 1.
    Hot(u8),
    LoopIn,
    LoopOut,
    LoopExit,
    /// Loops so many beats.
    Loop(f32),
    /// Jumps so many beats.
    Jump(f32),
    /// To the start of the track.
    Start,
    /// The groovebox's SHARE, with the length set there.
    Share,
}

impl Key {
    pub(super) fn of(name: &str) -> Option<Self> {
        Some(match name {
            "play" => Self::Play,
            "cue" => Self::Cue,
            "loop_in" => Self::LoopIn,
            "loop_out" => Self::LoopOut,
            "loop_exit" => Self::LoopExit,
            "beat_loop_4" => Self::Loop(4.0),
            "beat_loop_8" => Self::Loop(8.0),
            "beat_jump_back" => Self::Jump(-1.0),
            "beat_jump_fwd" => Self::Jump(1.0),
            "track_prev" => Self::Start,
            "share" => Self::Share,
            name => match name.strip_prefix("hot_cue_")?.as_bytes() {
                [letter @ b'a'..=b'h'] => Self::Hot(letter - b'a' + 1),
                _ => return None,
            },
        })
    }
}

/// Writes to the deck, in order: where, and what.
pub(crate) type Presses = Vec<(usize, Vec<f32>)>;

/// What the player's face asks of its deck.
pub(crate) struct Transport {
    /// The deck's settings, in the module's order.
    pub settings: [f32; 4],
    pub presses: Presses,
}

/// The deck as its keys left it.
#[derive(Default)]
pub(super) struct Hands {
    presses: Presses,
    /// It waits at its cue.
    at_cue: bool,
    /// CUE plays it for as long as it is held there.
    preview: bool,
    /// SHARE was tapped.
    share: bool,
}

impl State {
    /// Whether SHARE was tapped since it was asked.
    pub(crate) fn shares(&mut self) -> bool {
        // One finger taps it at a time.
        (self.slots.iter_mut()).any(|face| core::mem::take(&mut face.hands.share))
    }

    /// A take came in: its deck waits at the start, with no cues.
    pub(super) fn cue_up(&mut self, slot: usize) {
        let face = &mut self.slots[slot];
        face.park();
        for (value, lamp) in face.values.iter_mut().zip(&face.live.lamps) {
            if let Act::Pad { empty, .. } = lamp.act {
                *value = empty;
            }
        }
        let empty = (1..deck::CUES).map(|i| (deck::RESTORE, vec![i as f32, -1.0, 0.0]));
        face.hands = Hands {
            presses: [(deck::SEEK, vec![0.0]), (deck::MARK, vec![0.0])]
                .into_iter()
                .chain(empty)
                .collect(),
            at_cue: true,
            preview: false,
            share: false,
        };
    }

    /// What the player asks, `beat` seconds a beat and paused over `tape`
    /// beats, and forgets that it did.
    pub(crate) fn transport(&mut self, beat: f32, tape: f32) -> Option<Transport> {
        let [slot, _] = self.blend?;
        let face = &mut self.slots[slot];
        let live = &face.live;
        let on = |lamp| f32::from(u8::from(face.ready && live.on(lamp, &face.values)));
        let tempo = live.tempo.map_or(0.5, |i| face.places[i]);
        let play = on(live.play).max(f32::from(u8::from(face.hands.preview)));
        let settings = [
            play,
            1.0 + (tempo - 0.5) * 2.0 * RANGE,
            on(live.slip),
            1000.0 * beat * tape,
        ];
        let mut presses = core::mem::take(&mut face.hands.presses);
        for (offset, data) in &mut presses {
            if matches!(*offset, deck::LOOP | deck::JUMP) {
                data[0] *= beat;
            }
        }
        Some(Transport { settings, presses })
    }
}

impl Live {
    fn key(&self, lamp: usize) -> Option<Key> {
        self.keys.iter().find(|(i, _)| *i == lamp).map(|&(_, k)| k)
    }
}

impl Console {
    fn ask(&mut self, offset: usize, data: &[f32]) {
        self.hands.presses.push((offset, data.to_vec()));
    }

    /// A finger lands on `lamp`, before its light changes.
    pub(super) fn work(&mut self, lamp: usize) {
        let Some(key) = self.live.key(lamp).filter(|_| self.ready) else {
            return;
        };
        let playing = self.live.on(self.live.play, &self.values);
        let at_cue = core::mem::take(&mut self.hands.at_cue);
        match key {
            Key::Play | Key::Share => {}
            Key::Cue if playing => {
                self.park();
                self.ask(deck::GO, &[0.0, 0.0]);
                self.hands.at_cue = true;
            }
            Key::Cue => {
                self.hands.at_cue = true;
                self.hands.preview = at_cue;
                if !at_cue {
                    self.ask(deck::MARK, &[0.0]);
                }
            }
            Key::Hot(i) => match self.live.lamps[lamp].act {
                Act::Pad { empty, .. } if self.values[lamp] == empty => {
                    self.hands.at_cue = at_cue;
                    self.ask(deck::MARK, &[f32::from(i)]);
                }
                _ => self.ask(deck::GO, &[f32::from(i), 1.0]),
            },
            Key::LoopIn => {
                self.hands.at_cue = at_cue;
                self.ask(deck::LOOP_IN, &[0.0]);
            }
            Key::LoopOut => self.ask(deck::LOOP_OUT, &[0.0]),
            Key::LoopExit => self.ask(deck::LOOP_EXIT, &[0.0]),
            Key::Loop(beats) => {
                self.hands.at_cue = at_cue;
                self.ask(deck::LOOP, &[beats]);
            }
            Key::Jump(beats) => self.ask(deck::JUMP, &[beats]),
            Key::Start => self.ask(deck::SEEK, &[0.0]),
        }
    }

    /// A tap on `lamp` ends.
    pub(super) fn lift(&mut self, lamp: usize) {
        self.let_go(lamp);
        self.hands.share |= self.live.key(lamp) == Some(Key::Share);
    }

    /// The finger leaves `lamp`.
    pub(super) fn let_go(&mut self, lamp: usize) {
        match self.live.key(lamp).filter(|_| self.ready) {
            // PLAY pressed meanwhile keeps it going.
            Some(Key::Cue)
                if core::mem::take(&mut self.hands.preview)
                    && !self.live.on(self.live.play, &self.values) =>
            {
                self.ask(deck::GO, &[0.0, 0.0]);
                self.hands.at_cue = true;
            }
            Some(Key::Hot(_)) => self.ask(deck::RELEASE, &[0.0]),
            _ => {}
        }
    }

    /// The press on `lamp`, which stood at `before`, was not meant.
    pub(super) fn take_back(&mut self, lamp: usize, before: u8) {
        self.let_go(lamp);
        if let Some(Key::Hot(i)) = self.live.key(lamp).filter(|_| self.ready)
            && matches!(self.live.lamps[lamp].act, Act::Pad { empty, .. } if empty == before)
        {
            self.ask(deck::RESTORE, &[f32::from(i), -1.0, 0.0]);
        }
    }

    /// Stops it: PLAY goes out.
    pub(super) fn park(&mut self) {
        if let Some(i) = self.live.play
            && let Act::Light { off, .. } = self.live.lamps[i].act
            && let Some(value) = self.values.get_mut(i)
        {
            *value = off;
        }
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::product::{DECKS, Product};

    /// A player and a mixer drawn, a take in.
    struct Bench(State);

    const MIXER: usize = DECKS as usize + 1;

    impl Bench {
        fn new() -> Self {
            let look = crate::look::Looks::new(confu_widgets::tokens::STUDIO, &[])
                .unwrap()
                .all;
            let ctx = egui::Context::default();
            crate::fonts::dress(&ctx, &look.tokens, true);
            let mut state = State::default();
            state.bind_blend(Some([1, MIXER]));
            let mut output = ctx.run_ui(egui::RawInput::default(), |ui| {
                for (slot, product) in [(1, Product::Pl1), (MIXER, Product::Mx1(2))] {
                    let live = crate::product::face(ui, &look, (1.0, 0.0), (product, 0));
                    let place = (Some(slot), egui::Vec2::ZERO);
                    let asks = &mut crate::asks::Asks::default();
                    crate::faces::show(ui, &look.tokens, place, live, &mut state, asks);
                }
            });
            output.textures_delta.clear();
            state.prepare_take();
            Self(state)
        }

        /// Presses `key`, and lets go if asked: what the deck is told.
        fn press(&mut self, key: Key, lets_go: bool) -> Transport {
            let face = &mut self.0.slots[1];
            let (lamp, _) = *face.live.keys.iter().find(|(_, k)| *k == key).unwrap();
            drop(face.press(lamp));
            if lets_go {
                face.let_go(lamp);
            }
            self.0.transport(0.5, 1.0).unwrap()
        }
    }

    #[test]
    fn pl1_keys_a_take_comes_in_paused_at_its_start_with_no_cues() {
        let mut b = Bench::new();
        let t = b.0.transport(0.5, 1.0).unwrap();
        assert_eq!(
            t.settings,
            [0.0, 1.0, 0.0, 500.0],
            "paused, at its own speed"
        );
        assert_eq!(
            t.presses[..2],
            [(deck::SEEK, vec![0.0]), (deck::MARK, vec![0.0])]
        );
        assert_eq!(t.presses.len(), 2 + 8);
        assert!(
            b.0.transport(0.5, 1.0).unwrap().presses.is_empty(),
            "told once"
        );
    }

    #[test]
    fn pl1_keys_cue_plays_while_held_and_brings_a_playing_deck_back() {
        let mut b = Bench::new();
        drop(b.0.transport(0.5, 1.0));
        let held = b.press(Key::Cue, false);
        assert_eq!((held.settings[0], held.presses), (1.0, vec![]));
        let cue = b.0.slots[1].live.keys.iter().find(|(_, k)| *k == Key::Cue);
        let cue = cue.unwrap().0;
        b.0.slots[1].let_go(cue);
        let t = b.0.transport(0.5, 1.0).unwrap();
        assert_eq!(
            (t.settings[0], t.presses),
            (0.0, vec![(deck::GO, vec![0.0, 0.0])])
        );
        // PLAY while CUE is held keeps it going.
        b.press(Key::Cue, false);
        b.press(Key::Play, true);
        b.0.slots[1].let_go(cue);
        let t = b.0.transport(0.5, 1.0).unwrap();
        assert_eq!((t.settings[0], t.presses), (1.0, vec![]));
        let t = b.press(Key::Cue, true);
        assert_eq!(
            (t.settings[0], t.presses),
            (0.0, vec![(deck::GO, vec![0.0, 0.0])])
        );
        // Paused away from it, CUE sets it there.
        b.press(Key::Jump(1.0), true);
        let t = b.press(Key::Cue, true);
        assert_eq!(
            (t.settings[0], t.presses),
            (0.0, vec![(deck::MARK, vec![0.0])])
        );
    }

    #[test]
    fn pl1_keys_a_pad_stores_then_jumps_and_loops_count_in_beats() {
        let mut b = Bench::new();
        drop(b.0.transport(0.5, 1.0));
        let release = (deck::RELEASE, vec![0.0]);
        let t = b.press(Key::Hot(3), true);
        assert_eq!(t.presses, [(deck::MARK, vec![3.0]), release.clone()]);
        let t = b.press(Key::Hot(3), true);
        assert_eq!(t.presses, [(deck::GO, vec![3.0, 1.0]), release]);
        assert_eq!(
            b.press(Key::Loop(4.0), true).presses,
            [(deck::LOOP, vec![2.0])]
        );
        assert_eq!(
            b.press(Key::Jump(-1.0), true).presses,
            [(deck::JUMP, vec![-0.5])]
        );
        let face = &mut b.0.slots[1];
        let (tempo, slip) = (face.live.tempo.unwrap(), face.live.slip.unwrap());
        face.places[tempo] = 0.0;
        drop(face.press(slip));
        assert_eq!(
            b.0.transport(0.5, 1.0).unwrap().settings,
            [0.0, 0.92, 1.0, 500.0]
        );
    }
}
