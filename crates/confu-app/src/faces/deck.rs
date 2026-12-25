//! What the player's keys ask of its deck. The deck keeps its cues and its
//! loop, so a press takes the place it is at; the face only says which key.

use std::sync::Arc;

use confu_modules::deck;
use confu_sdk::track::CUES;
use confu_widgets::board::{Board, Faces, Look, Ring};
use confu_widgets::tokens::{Layer, Rgba};
use egui::{Context, Pos2, Shape, TextureHandle};

use super::wheel::Touch;
use super::{Act, Console, Live, State};

/// The tempo fader's ends, either way, and how the screen over it says them:
/// the first until the screen is tapped.
const RANGES: [(f32, &str); 4] = [(0.1, "±10%"), (0.16, "±16%"), (1.0, "100%"), (0.06, "±6%")];

/// The slowest a fader plays, so that a beat still has a length.
const SLOWEST: f32 = 0.001;

/// Seconds of track a turn of the wheel moves, and a step of SEARCH on a
/// paused deck.
const TURN: f32 = 1.8;
const STEP: f32 = 1.0 / 150.0;

/// How fast the wheel turns on the screen under SEARCH.
const SCAN: f32 = 8.0;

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
    /// Scans while held, back below 0; paused, a step.
    Search(f32),
    /// The next range of the tempo fader.
    Range,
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
            "search_back" => Self::Search(-1.0),
            "search_fwd" => Self::Search(1.0),
            "tempo_range" => Self::Range,
            "share" => Self::Share,
            name => match name.strip_prefix("hot_cue_")?.as_bytes() {
                [letter @ b'a'..=b'h'] => Self::Hot(letter - b'a' + 1),
                _ => return None,
            },
        })
    }
}

/// The ring light round the wheel.
#[derive(Clone, Copy, Debug, Default, PartialEq)]
pub(crate) enum Light {
    /// White, as the board has it: off air.
    #[default]
    Off,
    /// Red: the mixer lets the deck through.
    Air,
    /// Between two blinks: the take nears its end.
    Blink,
}

/// What the player's board prints as an example, and its deck sets.
#[derive(Clone, Copy, Debug, PartialEq)]
enum Print {
    /// The ring light, over the board's white one.
    Light,
    /// The take's tempo, in the wheel.
    Tempo,
    /// How far the fader is from the take's own speed.
    Change,
    /// How far it reaches.
    Range,
    /// The take's name, round the wheel's middle.
    Name,
    /// The ring under it: how much of the take has played.
    Lap,
}

/// Letters of a name the arc over the wheel's middle holds.
const NAME: usize = 18;

impl Print {
    fn of(look: &Look) -> Option<Self> {
        match look {
            Look::Text(label) => match &*label.text {
                "124.0" => Some(Self::Tempo),
                "+1.92%" => Some(Self::Change),
                "±8%" => Some(Self::Range),
                _ => None,
            },
            Look::Curved(name) if name.text == "TRACK NAME · ARTIST" => Some(Self::Name),
            Look::Ring(ring) if ring.arc.is_some() => Some(Self::Lap),
            _ => None,
        }
    }

    /// `look`, saying what `face`'s deck does; none for nothing.
    fn says(self, look: &Look, face: &Console, [red, out]: [Rgba; 2]) -> Option<Look> {
        let mut look = look.clone();
        match (self, &mut look, &face.lap) {
            (Self::Light, Look::Ring(ring), _) => match face.light {
                Light::Off => return None,
                Light::Air => {
                    ring.ink = red;
                    ring.glow = vec![Layer {
                        inset: false,
                        offset: [0.0; 2],
                        blur: 2.0 * ring.width,
                        spread: 0.0,
                        colour: red,
                    }];
                }
                Light::Blink => ring.ink = out,
            },
            (Self::Tempo, Look::Text(label), _) => {
                let speed = f64::from(face.speed());
                label.text = crate::deck::tempo(face.beat.map(f64::from), speed, 1);
            }
            (Self::Change, Look::Text(label), _) => {
                label.text = crate::deck::change(face.speed());
            }
            (Self::Range, Look::Text(label), _) => {
                // Set to the right: it grows towards the left.
                let letters = |text: &str| text.chars().count() as f32;
                let was = letters(&label.text);
                label.text = face.range().1.to_owned();
                let by = label.rect.width() * (letters(&label.text) / was - 1.0);
                label.rect.min.x -= by;
                label.room += by;
            }
            (Self::Name, Look::Curved(over), Some((name, _))) => {
                let long = name.chars().count() > NAME;
                let shown = name.chars().take(if long { NAME - 1 } else { NAME });
                over.text = shown.flat_map(char::to_uppercase).collect();
                over.text.extend(long.then_some('…'));
            }
            (Self::Lap, Look::Ring(ring), Some((_, done))) => {
                let (start, _) = ring.arc?;
                ring.arc = (*done > 0.0).then_some((start, done * std::f32::consts::TAU));
                ring.arc?;
            }
            _ => return None,
        }
        Some(look)
    }
}

/// The ring light over the board's own: from the edge of the box that glows,
/// the first of the wheel's to be blurred, in to the box on top of it.
fn light(board: &Board, jog: u16) -> Option<Look> {
    let boxes = board.looks.iter().filter(|p| p.control == Some(jog));
    let mut boxes = boxes.filter_map(|p| match &p.look {
        Look::Box(b) => Some(b),
        _ => None,
    });
    boxes.find(|b| b.blur > 0.0)?;
    let (lit, inner) = (boxes.next()?.rect, boxes.next()?.rect);
    let [out, inside] = [lit, inner].map(|r| r.width() / 2.0);
    Some(Look::Ring(Ring {
        centre: lit.center(),
        radius: (out + inside) / 2.0,
        width: out - inside,
        ink: Rgba::default(),
        arc: None,
        glow: Vec::new(),
    }))
}

/// The player's looks that follow its deck, and what paints them.
pub(super) struct Prints {
    looks: Vec<(Print, Look)>,
    /// The board's ramps, without its looks.
    board: Board,
    faces: Faces,
    at: (Pos2, f32, TextureHandle),
}

impl Prints {
    /// Those of `board`, with their places in its looks.
    pub(super) fn of(
        board: &Board,
        faces: &Faces,
        (origin, ppp, atlas): (Pos2, f32, &TextureHandle),
    ) -> Option<(Self, Vec<usize>)> {
        // Only a player has a wheel, and a tempo of its own to print.
        let jog = board.control("jog")?;
        let found = board.looks.iter().enumerate();
        let (places, mut looks): (_, Vec<_>) = found
            .filter_map(|(i, p)| Some((i, (Print::of(&p.look)?, p.look.clone()))))
            .unzip();
        looks.extend(light(board, jog).map(|look| (Print::Light, look)));
        let prints = Self {
            looks,
            board: Board {
                size: board.size,
                looks: Vec::new(),
                controls: Vec::new(),
                ramps: board.ramps.clone(),
                kinds: Vec::new(),
            },
            faces: faces.clone(),
            at: (origin, ppp, atlas.clone()),
        };
        Some((prints, places))
    }

    /// The shapes that say what `face`'s deck does, its ring light red or out
    /// in `inks`.
    pub(super) fn show(&self, ctx: &Context, face: &Console, inks: [Rgba; 2]) -> Vec<Shape> {
        let said = (self.looks.iter()).filter_map(|(p, look)| p.says(look, face, inks));
        let said: Vec<Look> = said.collect();
        let (origin, ppp, atlas) = &self.at;
        (self.board).paint(ctx, &self.faces, (*origin, *ppp, atlas), said.iter())
    }
}

/// Writes to the deck, in order: where, and what.
pub(crate) type Presses = Vec<(usize, Vec<f32>)>;

/// What the player's face asks of its deck.
pub(crate) struct Transport {
    /// The deck's settings, in the module's order.
    pub settings: [f32; 10],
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

/// The player's keys whose work is still to come: they go down, and stay
/// dark.
const WAITS: [&str; 2] = ["key_lock", "track_next"];

/// Whether the player's deck sets what `look` says.
pub(super) fn follows(look: &Look) -> bool {
    Print::of(look).is_some()
}

/// Whether the key `name` still waits for its work, as all of the mixer's
/// effects do.
pub(super) fn waits(name: &str) -> bool {
    let effect = name.strip_prefix("bfx_").or(name.strip_prefix("scfx_"));
    WAITS.contains(&name)
        || name == "sr_on"
        || effect.is_some_and(|key| !matches!(key, "screen" | "level" | "parameter"))
}

impl State {
    /// Whether the player's deck plays, and its speed.
    pub(crate) fn hands(&self, slot: usize) -> (bool, f32) {
        let face = &self.slots[slot];
        let plays = face.ready && face.live.on(face.live.play, &face.values);
        (plays || face.hands.preview, face.speed())
    }

    /// How the player's deck goes, 1 at its speed, below 0 backwards and 0
    /// under a hand, and how far its tempo fader reaches.
    pub(crate) fn travels(&self, slot: usize) -> (f64, &'static str) {
        let face = &self.slots[slot];
        let held = matches!(face.spin.hand(), Some((Touch::Hold, _)));
        let ahead = match face.searches() {
            _ if held => 0.0,
            Some(way) => SCAN * way / face.speed(),
            None if face.direction() > 0.0 => -1.0,
            None => 1.0,
        };
        (ahead.into(), face.range().1)
    }

    /// Follows the player's deck: lights the loop's keys while one plays, so
    /// many beats long, shows the take's name and how far through it is, and
    /// counts in its own beat, so many seconds long. `light` is its ring's.
    pub(crate) fn follow(
        &mut self,
        slot: usize,
        round: Option<f32>,
        lap: Option<(Arc<str>, f32)>,
        beat: Option<f32>,
        light: Light,
    ) {
        let face = &mut self.slots[slot];
        (face.round, face.lap, face.beat) = (round, lap, beat);
        face.light = light;
    }

    /// The take on the player knows no beats: the keys that need them go out.
    pub(crate) fn beatless(&mut self, slot: usize) {
        let face = &mut self.slots[slot];
        for i in face.live.beats() {
            face.dim(i);
        }
    }

    /// The one of `players` that leads the others: MASTER lit last, on a take
    /// that knows its beats. Each hears what SYNC follows: the leader's beat,
    /// or the song's of `beat` seconds.
    pub(crate) fn lead(&mut self, players: &[usize], beat: f32) -> Option<usize> {
        let lit = |&slot: &usize| {
            let face: &Console = &self.slots[slot];
            let master = face.live.on(face.live.master, &face.values);
            master && face.ready && face.beat.is_some() && players.len() > 1
        };
        let before = self.leader;
        let new = players
            .iter()
            .find(|&slot| Some(*slot) != before && lit(slot));
        self.leader = new
            .copied()
            .or(before.filter(|slot| players.contains(slot) && lit(slot)));
        for &slot in players {
            let face = &mut self.slots[slot];
            (face.song, face.alone) = (beat, players.len() < 2);
        }
        // The leader may itself keep to the song.
        let led = self.leader.map_or(beat, |slot| {
            let face = &self.slots[slot];
            face.beat.unwrap_or(beat) / face.speed()
        });
        for &slot in players.iter().filter(|&&slot| Some(slot) != self.leader) {
            let face = &mut self.slots[slot];
            face.song = led;
            if let Some(i) = face.live.master {
                face.dim(i);
            }
        }
        self.leader
    }

    /// Whether SHARE was tapped since it was asked.
    pub(crate) fn shares(&mut self) -> bool {
        // One finger taps it at a time.
        (self.slots.iter_mut()).any(|face| core::mem::take(&mut face.hands.share))
    }

    /// A take came in: its deck waits at the start, with no cues.
    pub(super) fn cue_up(&mut self, slot: usize) {
        let face = &mut self.slots[slot];
        face.ready = true;
        face.park();
        face.spin.release();
        for (value, lamp) in face.values.iter_mut().zip(&face.live.lamps) {
            if let Act::Pad { empty, .. } = lamp.act {
                *value = empty;
            }
        }
        let empty = (1..CUES).map(|i| (deck::RESTORE, vec![i as f32, -1.0, 0.0]));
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

    /// What the player in `slot` asks, `beat` seconds a beat of the song and paused
    /// over `tape` of them, and forgets that it did.
    pub(crate) fn transport(&mut self, slot: usize, beat: f32, tape: f32) -> Transport {
        let face = &mut self.slots[slot];
        let live = &face.live;
        let on = |lamp| f32::from(u8::from(face.ready && live.on(lamp, &face.values)));
        let play = on(live.play).max(f32::from(u8::from(face.hands.preview)));
        let known = |lamp| if face.beat.is_some() { on(lamp) } else { 0.0 };
        let settings = [
            play,
            face.fader(),
            on(live.slip),
            1000.0 * beat * tape,
            known(live.sync),
            known(live.quantize),
            f32::from(u8::from(self.leader == Some(slot))),
            live.weight.map_or(0.5, |i| face.turns[i]),
            face.direction(),
            [0.0, 1.0, 2.0][face
                .searches()
                .map_or(0, |way| if way < 0.0 { 1 } else { 2 })],
        ];
        let presses = core::mem::take(&mut face.hands.presses);
        Transport { settings, presses }
    }
}

impl Live {
    /// The keys that count in the take's own beats.
    fn beats(&self) -> impl Iterator<Item = usize> + use<> {
        [self.sync, self.quantize, self.master]
            .into_iter()
            .flatten()
    }

    /// Whether `lamp` is the screen over the tempo fader.
    pub(super) fn ranges(&self, lamp: usize) -> bool {
        self.key(lamp) == Some(Key::Range)
    }

    fn key(&self, lamp: usize) -> Option<Key> {
        self.keys.iter().find(|(i, _)| *i == lamp).map(|&(_, k)| k)
    }
}

impl Console {
    /// The light of `lamp` goes out.
    fn dim(&mut self, lamp: usize) {
        if let Act::Light { off, .. } = self.live.lamps[lamp].act
            && let Some(value) = self.values.get_mut(lamp)
        {
            *value = off;
        }
    }

    /// The speed its deck plays at: under SYNC that of what it follows, or
    /// the fader's.
    pub(super) fn speed(&self) -> f32 {
        let synced = self.live.on(self.live.sync, &self.values);
        let own = self.beat.filter(|_| synced);
        own.and_then(|own| deck::synced(own.into(), 60.0 / f64::from(self.song)))
            .map_or(self.fader(), |speed| speed as f32)
    }

    /// Whether `lamp` has nothing to do: it counts in the take's beats, and
    /// it has none, or it would lead nobody.
    pub(super) fn idle(&self, lamp: usize) -> bool {
        self.beat.is_none() && self.live.beats().any(|i| i == lamp)
            || self.alone && self.live.master == Some(lamp)
    }

    /// The speed its tempo fader sets.
    fn fader(&self) -> f32 {
        let place = self.live.tempo.and_then(|i| self.places.get(i));
        let by = (place.unwrap_or(&0.5) - 0.5) * 2.0 * self.range().0;
        (1.0 + by).max(SLOWEST)
    }

    /// How far its tempo fader reaches, and how the screen says it.
    pub(super) fn range(&self) -> (f32, &'static str) {
        RANGES[self.range % RANGES.len()]
    }

    /// The direction lever, as the deck counts its places.
    fn direction(&self) -> f32 {
        let place = self.live.direction.and_then(|i| self.places.get(i));
        match place {
            Some(&place) if place < 0.25 => 2.0,
            Some(&place) if place > 0.75 => 1.0,
            _ => 0.0,
        }
    }

    /// The finger leaves the slide `i`: SLIP REV lasts while it is held.
    pub(super) fn spring(&mut self, i: usize) {
        if self.live.direction == Some(i) && self.places[i] < 0.25 {
            self.places[i] = 0.5;
        }
    }

    /// Whether the deck plays.
    fn plays(&self) -> bool {
        self.live.on(self.live.play, &self.values) || self.hands.preview
    }

    /// Which way a SEARCH key held takes a deck that plays, back below 0.
    fn searches(&self) -> Option<f32> {
        let held = self.live.keys.iter().find_map(|&(lamp, key)| match key {
            Key::Search(way) if self.lamp_down(lamp) => Some(way),
            _ => None,
        });
        held.filter(|_| self.ready && self.plays())
    }

    /// How fast the wheel turns by itself, 1 at the take's own speed. In
    /// reverse the hand's way turns round too, so the wheel's stays.
    pub(super) fn whirl(&self) -> f32 {
        let back = self.direction() > 0.0;
        match self.searches() {
            Some(way) if back => -SCAN * way,
            Some(way) => SCAN * way,
            None if self.plays() => self.speed(),
            None => 0.0,
        }
    }

    /// How a finger `on_top` of the wheel or on its side works it: paused,
    /// both move it by steps.
    pub(super) fn grip(&self, on_top: bool) -> Touch {
        let vinyl = self.live.on(self.live.vinyl, &self.values);
        if on_top && vinyl && self.plays() {
            Touch::Hold
        } else {
            Touch::Nudge
        }
    }

    /// The deck feels the hand on its wheel, or that it left.
    pub(super) fn feel(&mut self) {
        if !self.ready {
            return;
        }
        let says = match self.spin.hand() {
            None => vec![0.0, 0.0],
            Some((touch, way)) => {
                self.hands.at_cue = false;
                let how = if touch == Touch::Hold { 1.0 } else { 2.0 };
                vec![how, way / std::f32::consts::TAU * TURN]
            }
        };
        match self.hands.presses.last_mut() {
            // Between two frames only the last place of a hand counts.
            Some((deck::HAND, data)) if data[0] == says[0] => *data = says,
            _ => self.hands.presses.push((deck::HAND, says)),
        }
    }

    /// Whether the loop that plays lights `lamp`.
    pub(super) fn looped(&self, lamp: usize) -> bool {
        self.round.is_some_and(|beats| match self.live.key(lamp) {
            Some(Key::LoopIn | Key::LoopOut | Key::LoopExit) => true,
            Some(Key::Loop(n)) => (n - beats).abs() < 0.02,
            _ => false,
        })
    }

    /// So many beats in seconds: the take's own, or the song's.
    fn beats(&self, n: f32) -> f32 {
        n * self.beat.unwrap_or(self.song)
    }

    fn ask(&mut self, offset: usize, data: &[f32]) {
        self.hands.presses.push((offset, data.to_vec()));
    }

    /// A finger lands on `lamp`, before its light changes.
    pub(super) fn work(&mut self, lamp: usize) {
        if self.live.key(lamp) == Some(Key::Range) {
            self.range += 1;
        }
        let Some(key) = self.live.key(lamp).filter(|_| self.ready) else {
            return;
        };
        let playing = self.live.on(self.live.play, &self.values);
        let at_cue = core::mem::take(&mut self.hands.at_cue);
        match key {
            Key::Play | Key::Share | Key::Range => self.hands.at_cue = at_cue,
            Key::Search(way) if !playing => self.ask(deck::JUMP, &[way * STEP]),
            Key::Search(_) => {}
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
                self.ask(deck::LOOP, &[self.beats(beats)]);
            }
            Key::Jump(beats) => self.ask(deck::JUMP, &[self.beats(beats)]),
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
        if self.live.key(lamp) == Some(Key::Range) {
            self.range += RANGES.len() - 1;
        }
        if let Some(Key::Hot(i)) = self.live.key(lamp).filter(|_| self.ready)
            && matches!(self.live.lamps[lamp].act, Act::Pad { empty, .. } if empty == before)
        {
            self.ask(deck::RESTORE, &[f32::from(i), -1.0, 0.0]);
        }
    }

    /// Stops it: PLAY goes out.
    pub(super) fn park(&mut self) {
        if let Some(i) = self.live.play {
            self.dim(i);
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
            let mut output = ctx.run_ui(egui::RawInput::default(), |ui| {
                for (slot, product) in [(1, Product::Pl1), (MIXER, Product::Mx1(2))] {
                    let live = crate::product::face(ui, &look, (1.0, 0.0), (product, 0));
                    let place = (Some(slot), egui::Vec2::ZERO);
                    let asks = &mut crate::asks::Asks::default();
                    crate::faces::show(ui, &look.tokens, place, live, &mut state, asks);
                }
            });
            output.textures_delta.clear();
            state.prepare_take(1, 1);
            assert_eq!(state.lead(&[1], 0.5), None);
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
            self.0.transport(1, 0.5, 1.0)
        }
    }

    #[test]
    fn pl1_screen_the_wheels_middle_says_the_take_and_how_far_it_is() {
        let board = include_str!("../../../../assets/boards/pl1.json");
        let examples = ["TRACK NAME · ARTIST", "124.0", "+1.92%", "stroke-dasharray"];
        for example in examples {
            assert_eq!(board.matches(example).count(), 1, "{example} on the board");
        }
        let name = Look::Curved(confu_widgets::board::Curved {
            centre: Pos2::ZERO,
            radius: 1.0,
            at: 0.0,
            text: "TRACK NAME · ARTIST".to_owned(),
            face: confu_widgets::board::Face::Sans,
            size: 1.0,
            spacing: 0.0,
            ink: confu_widgets::tokens::Rgba {
                r: 0,
                g: 0,
                b: 0,
                a: 0,
            },
        });
        let print = Print::of(&name).unwrap();
        let mut face = Console::default();
        let inks = [Rgba::default(); 2];
        assert!(
            print.says(&name, &face, inks).is_none(),
            "no take has no name"
        );
        let mut says = |take: &str| {
            face.lap = Some((take.into(), 0.5));
            match print.says(&name, &face, inks) {
                Some(Look::Curved(over)) => over.text,
                _ => String::new(),
            }
        };
        assert_eq!(says("Night drive"), "NIGHT DRIVE");
        assert_eq!(says("A very long name for a take"), "A VERY LONG NAME …");
    }

    #[test]
    fn pl1_keys_a_take_comes_in_paused_at_its_start_with_no_cues() {
        let mut b = Bench::new();
        let t = b.0.transport(1, 0.5, 1.0);
        assert_eq!(
            t.settings[..7],
            [0.0, 1.0, 0.0, 500.0, 0.0, 0.0, 0.0],
            "paused, at its own speed"
        );
        assert_eq!(
            t.presses[..2],
            [(deck::SEEK, vec![0.0]), (deck::MARK, vec![0.0])]
        );
        assert_eq!(t.presses.len(), 2 + 8);
        assert!(b.0.transport(1, 0.5, 1.0).presses.is_empty(), "told once");
    }

    #[test]
    fn pl1_keys_cue_plays_while_held_and_brings_a_playing_deck_back() {
        let mut b = Bench::new();
        drop(b.0.transport(1, 0.5, 1.0));
        let held = b.press(Key::Cue, false);
        assert_eq!((held.settings[0], held.presses), (1.0, vec![]));
        let cue = b.0.slots[1].live.keys.iter().find(|(_, k)| *k == Key::Cue);
        let cue = cue.unwrap().0;
        b.0.slots[1].let_go(cue);
        let t = b.0.transport(1, 0.5, 1.0);
        assert_eq!(
            (t.settings[0], t.presses),
            (0.0, vec![(deck::GO, vec![0.0, 0.0])])
        );
        // PLAY while CUE is held keeps it going.
        b.press(Key::Cue, false);
        b.press(Key::Play, true);
        b.0.slots[1].let_go(cue);
        let t = b.0.transport(1, 0.5, 1.0);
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
        drop(b.0.transport(1, 0.5, 1.0));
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
        // A take that knows its own beat counts in that.
        b.0.follow(1, None, None, Some(0.4), Light::Off);
        assert_eq!(
            b.press(Key::Loop(4.0), true).presses,
            [(deck::LOOP, vec![1.6])]
        );
        let face = &mut b.0.slots[1];
        let (tempo, slip) = (face.live.tempo.unwrap(), face.live.slip.unwrap());
        face.places[tempo] = 0.0;
        drop(face.press(slip));
        assert_eq!(
            b.0.transport(1, 0.5, 1.0).settings[..7],
            [0.0, 0.9, 1.0, 500.0, 0.0, 0.0, 0.0]
        );
        // SYNC takes the song's tempo, a beat of 0.5 s, whatever the fader.
        let face = &mut b.0.slots[1];
        let (sync, quantize) = (face.live.sync.unwrap(), face.live.quantize.unwrap());
        drop(face.press(sync));
        assert_eq!(face.speed(), 0.8);
        assert_eq!(b.0.transport(1, 0.5, 1.0).settings[4..7], [1.0, 0.0, 0.0]);
        // A take without beats has nothing to keep to.
        b.0.follow(1, None, None, None, Light::Off);
        b.0.beatless(1);
        let face = &mut b.0.slots[1];
        drop(face.press(quantize));
        assert_eq!(face.speed(), 0.9);
        assert_eq!(b.0.transport(1, 0.5, 1.0).settings[4..7], [0.0, 0.0, 0.0]);
    }

    #[test]
    fn pl1_jog_a_hand_reaches_the_deck_and_leaves_it() {
        let mut b = Bench::new();
        drop(b.0.transport(1, 0.5, 1.0));
        let turn = std::f32::consts::TAU / 4.0;
        let hand = |b: &mut Bench, on_top: bool| {
            let face = &mut b.0.slots[1];
            let touch = face.grip(on_top);
            face.spin.grab(1, touch, 0.0);
            face.feel();
            face.spin.drag(1, turn / 2.0);
            face.feel();
            face.spin.drag(1, turn);
            face.feel();
            let presses = b.0.transport(1, 0.5, 1.0).presses;
            let face = &mut b.0.slots[1];
            face.spin.release();
            face.feel();
            let left = b.0.transport(1, 0.5, 1.0).presses;
            assert_eq!(left, [(deck::HAND, vec![0.0, 0.0])]);
            presses
        };
        // Paused, the top steps too; a quarter turn is 0.45 s of the track.
        assert_eq!(hand(&mut b, true), [(deck::HAND, vec![2.0, 0.45])]);
        b.press(Key::Play, true);
        assert_eq!(hand(&mut b, true), [(deck::HAND, vec![1.0, 0.45])]);
        assert_eq!(hand(&mut b, false), [(deck::HAND, vec![2.0, 0.45])]);
        // Another take: the hand on the wheel has nothing to do with it.
        b.0.slots[1].spin.grab(1, Touch::Hold, 0.0);
        b.0.prepare_take(1, 1);
        assert!(b.0.slots[1].spin.hand().is_none());
    }

    #[test]
    fn pl1_search_scans_a_playing_deck_and_steps_a_paused_one() {
        let mut b = Bench::new();
        drop(b.0.transport(1, 0.5, 1.0));
        let t = b.press(Key::Search(-1.0), false);
        assert_eq!(t.presses, [(deck::JUMP, vec![-STEP])]);
        assert_eq!(t.settings[9], 0.0);
        b.press(Key::Play, true);
        for (key, says) in [(Key::Search(-1.0), 1.0), (Key::Search(1.0), 2.0)] {
            let face = &mut b.0.slots[1];
            let (lamp, _) = *face.live.keys.iter().find(|(_, k)| *k == key).unwrap();
            face.tapped = vec![lamp];
            let t = b.0.transport(1, 0.5, 1.0);
            assert_eq!((t.settings[9], t.presses.len()), (says, 0));
            b.0.slots[1].tapped.clear();
        }
        assert_eq!(b.0.transport(1, 0.5, 1.0).settings[9], 0.0);
    }

    #[test]
    fn pl1_direction_springs_back_from_slip_rev_and_the_range_goes_round() {
        let mut b = Bench::new();
        let face = &mut b.0.slots[1];
        let (lever, tempo) = (face.live.direction.unwrap(), face.live.tempo.unwrap());
        assert_eq!(face.direction(), 0.0);
        face.places[lever] = 0.0;
        assert_eq!(face.direction(), 2.0);
        face.spring(lever);
        assert_eq!(face.direction(), 0.0);
        face.places[lever] = 1.0;
        face.spring(lever);
        assert_eq!(face.direction(), 1.0, "REV stays");
        assert_eq!(b.0.travels(1).0, -1.0);
        let face = &mut b.0.slots[1];
        face.places[tempo] = 1.0;
        let board = crate::product::board(Product::Pl1, false).unwrap();
        let is = |look: &&Look| Print::of(look) == Some(Print::Range);
        let eight = board.looks.iter().map(|p| &p.look).find(is);
        let eight = eight.expect("±8% on the board").clone();
        let mut ends = Vec::new();
        for _ in 0..5 {
            ends.push((b.0.slots[1].range().1, b.0.slots[1].speed()));
            let said = Print::Range.says(&eight, &b.0.slots[1], [Rgba::default(); 2]);
            let Some(Look::Text(said)) = said else {
                panic!("nothing over the fader")
            };
            assert_eq!(said.text, b.0.slots[1].range().1);
            assert!((said.rect.right() - 929.0).abs() < 0.1, "ends where it did");
            b.press(Key::Range, true);
        }
        let all = [("±10%", 1.1), ("±16%", 1.16), ("100%", 2.0), ("±6%", 1.06)];
        assert_eq!(ends[..4], all);
        assert_eq!(ends[4], all[0]);
    }
}
