//! How a player's hands and the mixer stand, for the studio to keep: by what
//! the controls are, so that a face drawn anew takes them.

use confu_json::Value;
use confu_modules::clubmixer::desk::{self, SETTINGS};
use confu_modules::deck;
use confu_sdk::track::{CUES, Point};

use super::deck::Key;
use super::{Act, Console, State};
use confu_assets::parts::Auto;

/// The cues of a take.
#[derive(Clone, Copy, Debug, Default)]
pub(crate) struct Cues {
    /// The cue and the hot cues, those that are set.
    pub at: [Option<Point>; CUES],
    /// The hot cues AUTO CUE laid, A the lowest bit.
    pub laid: u8,
}

/// The controls of a player that stay as they were left, by their names in the
/// kept text: three switches, how far up the tempo fader stands, the wheel's
/// weight, how far the fader reaches, and how AUTO CUE lays cues.
const CONTROLS: [&str; 7] = [
    "vinyl", "slip", "quantize", "tempo", "weight", "range", "auto",
];

/// How each of [`CONTROLS`] stands: none for one as it starts.
#[derive(Clone, Copy, Default)]
pub(crate) struct Hand([Option<f32>; CONTROLS.len()]);

impl Hand {
    /// Reads it from a deck of the kept text.
    pub fn read(deck: &Value) -> Self {
        Self(CONTROLS.map(|name| Some(deck.get(name)?.as_f64()? as f32)))
    }

    /// Those that left their rest, with their names.
    pub fn moved(self) -> impl Iterator<Item = (&'static str, f32)> {
        let all = CONTROLS.into_iter().zip(self.0);
        all.filter_map(|(name, value)| Some((name, value?)))
    }

    fn range(&self) -> usize {
        self.0[5].unwrap_or(0.0) as usize % super::deck::RANGES.len()
    }
}

impl State {
    /// How the player in `slot` was left.
    pub(crate) fn hand(&self, slot: usize) -> Hand {
        let face = &self.slots[slot];
        // A face not drawn yet stands as it is to be.
        if face.values.is_empty() {
            return face.hand;
        }
        let live = &face.live;
        let switch = |lamp: Option<usize>| {
            let moved = lamp.filter(|&i| face.values[i] != live.lamps[i].start);
            moved.map(|_| f32::from(live.on(lamp, &face.values)))
        };
        let tempo = live
            .tempo
            .filter(|&i| face.places[i] != live.slides[i].rest);
        let weight = live.weight.filter(|&i| face.turns[i] != live.knobs[i].rest);
        let range = face.range % super::deck::RANGES.len();
        Hand([
            switch(live.vinyl),
            switch(live.slip),
            switch(live.quantize),
            tempo.map(|i| 1.0 - face.places[i]),
            weight.map(|i| face.turns[i]),
            (range > 0).then_some(range as f32),
            (face.auto.how != Auto::default()).then(|| face.auto.how.code()),
        ])
    }

    /// The player in `slot` stands as `hand`, at once or when it is drawn.
    pub(crate) fn put_hand(&mut self, slot: usize, hand: Hand) {
        let face = &mut self.slots[slot];
        face.range = hand.range();
        face.auto.how = hand.0[6].map_or_else(Auto::default, Auto::of);
        face.hand = hand;
        if !face.values.is_empty() {
            face.take_hand();
        }
    }

    /// The mixer's settings that left their rest, by name. The microphone is
    /// no one's to open but the person's.
    pub(crate) fn moved_desk(&mut self) -> impl Iterator<Item = (&'static str, f32)> + '_ {
        let desk = self.desk().iter();
        (SETTINGS.iter().zip(desk))
            .filter(|&(p, &v)| v != super::blend::rest(p) && p.id != "mic")
            .map(|(p, &v)| (p.id, v))
    }

    /// The mixer stands with `settings`, the others at rest.
    pub(crate) fn put_desk(&mut self, settings: &[(String, Value)]) {
        for (id, value) in settings {
            if let Some(i) = desk::find(id).filter(|_| id != "mic")
                && let Some(value) = value.as_f64()
            {
                let p = &SETTINGS[i];
                self.desk.settings[i] = (value as f32).clamp(p.min, p.max);
            }
        }
        self.write_desk();
    }
}

impl Console {
    /// Its controls stand as they were left.
    pub(super) fn take_hand(&mut self) {
        let live = &self.live;
        let [vinyl, slip, quantize, tempo, weight, ..] = self.hand.0;
        for (lamp, lit) in [
            (live.vinyl, vinyl),
            (live.slip, slip),
            (live.quantize, quantize),
        ] {
            if let (Some(i), Some(lit)) = (lamp, lit)
                && let Act::Light { off, on, .. } = live.lamps[i].act
            {
                self.values[i] = if lit > 0.5 { on } else { off };
            }
        }
        if let Some((i, up)) = live.tempo.zip(tempo) {
            self.places[i] = 1.0 - up.clamp(0.0, 1.0);
        }
        if let Some((i, turn)) = live.weight.zip(weight) {
            self.turns[i] = turn.clamp(0.0, 1.0);
        }
    }

    /// Its take has `cues`.
    pub(super) fn take_cues(&mut self, cues: &Cues) {
        self.cues = *cues;
        self.auto.laid = cues.laid;
        self.light_pads();
    }

    /// The hot cue `i` stands at `point`, or its pad is free. Whatever changes
    /// a cue but a finger on its pad does it here: the deck, the pad's light
    /// and what the face knows stay one.
    pub(super) fn put_cue(&mut self, i: usize, point: Option<Point>) {
        self.cues.at[i] = point;
        let mut data = vec![i as f32, -1.0, 0.0];
        if let Some(Point { at, length }) = point {
            let ([at, more], [length, longer]) = (deck::parts(at), deck::parts(length));
            (data[1], data[2]) = (at, length);
            if more + longer > 0.0 {
                data.extend([more, longer]);
            }
        }
        self.ask(deck::RESTORE, &data);
        self.light_pad(i);
    }

    /// Lights the pads of the hot cues its take has.
    pub(super) fn light_pads(&mut self) {
        (1..CUES).for_each(|i| self.light_pad(i));
        self.light_auto();
    }

    fn light_pad(&mut self, i: usize) {
        for &(lamp, key) in &self.live.keys {
            if key == Key::Hot(i as u8)
                && let Act::Pad { empty, stored } = self.live.lamps[lamp].act
                && let Some(value) = self.values.get_mut(lamp)
            {
                let set = self.cues.at[i].is_some();
                *value = if set { stored } else { empty };
            }
        }
    }
}
