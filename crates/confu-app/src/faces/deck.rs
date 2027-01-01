//! What the player's keys ask of its deck. The deck keeps its cues and its
//! loop, so a press takes the place it is at; the face only says which key.

use std::sync::Arc;

use super::wheel::Touch;
use super::{Act, Console, Cues, Live, State};
use confu_modules::deck;
use confu_sdk::track::CUES;
use trim::{End, Trim};

mod trim;

/// The tempo fader's ends, either way, and how the screen over it says them:
/// the first until the screen is tapped.
pub(super) const RANGES: [(f32, &str); 4] =
    [(0.1, "±10%"), (0.16, "±16%"), (1.0, "100%"), (0.06, "±6%")];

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
    /// Loops so many beats; the loop that plays, half or twice as long.
    Loop(f32),
    /// Jumps so many beats.
    Jump(f32),
    /// To the start of the track.
    Start,
    /// Scans while held, back below 0; paused, a step.
    Search(f32),
    /// Lays hot cues by itself.
    Auto,
    /// The next range of the tempo fader.
    Range,
    /// The library's next take.
    Next,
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
            "track_next" => Self::Next,
            "search_back" => Self::Search(-1.0),
            "search_fwd" => Self::Search(1.0),
            "auto_cue" => Self::Auto,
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
    /// The pad that made a paused deck play.
    started: Option<usize>,
    /// The end of the loop the wheel trims.
    trims: Option<Trim>,
    /// SHARE was tapped.
    share: bool,
    /// So was TRACK forward.
    next: bool,
}

/// The keys whose work is still to come: they go down, and stay dark.
const WAITS: [&str; 2] = ["key_lock", "bfx_util"];

/// The place `frame` as a deck reads it: one float where that is exact.
fn place(frame: u32) -> Vec<f32> {
    let [at, more] = deck::parts(frame);
    if more > 0.0 { vec![at, more] } else { vec![at] }
}

/// Whether the key `name` still waits for its work, as some of the mixer's
/// effects do.
pub(super) fn waits(name: &str) -> bool {
    WAITS.contains(&name)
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
    /// many beats long, and not the pads of cues that are `away`, shows the take's name and how far through it is, and
    /// counts in its own beat, so many seconds long. `light` is its ring's;
    /// with `still`, no key flashes.
    pub(crate) fn follow(
        &mut self,
        slot: usize,
        (round, away): (Option<f32>, [bool; CUES]),
        lap: Option<(Arc<str>, f32)>,
        beat: Option<f32>,
        (light, still): (Light, bool),
    ) {
        let face = &mut self.slots[slot];
        face.still = still;
        (face.round, face.lap, face.beat) = (round, lap, beat);
        (face.light, face.away) = (light, away);
        let over = |trim: &mut Trim| round.is_none() || trim.idle(face.now);
        if face.hands.trims.take_if(over).is_some() {
            face.spin.release();
        }
    }

    /// The take on the player knows no beats: the keys that need them go out.
    pub(crate) fn beatless(&mut self, slot: usize) {
        let face = &mut self.slots[slot];
        for i in face.live.beats() {
            face.shine(i, false);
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
                face.shine(i, false);
            }
        }
        self.leader
    }

    /// Whether SHARE was tapped since it was asked.
    pub(crate) fn shares(&mut self) -> bool {
        // One finger taps it at a time.
        (self.slots.iter_mut()).any(|face| core::mem::take(&mut face.hands.share))
    }

    /// Whether the player's TRACK forward was tapped since it was asked.
    pub(crate) fn nexts(&mut self, slot: usize) -> bool {
        core::mem::take(&mut self.slots[slot].hands.next)
    }

    /// The screen of the player in `slot` takes the hot cue `i` away: its pad
    /// is free, and whatever plays goes on.
    pub(crate) fn drop_cue(&mut self, slot: usize, i: usize) {
        self.slots[slot].put_cue(i, None);
    }

    /// A take came in: its deck waits at its cue, with the hot cues it had, or
    /// at the start.
    pub(crate) fn cue_up(&mut self, slot: usize, cues: &Cues) {
        let face = &mut self.slots[slot];
        face.ready = true;
        face.park();
        face.spin.release();
        face.take_cues(cues);
        let start = place(cues.at[0].map_or(0, |cue| cue.at));
        face.hands = Hands {
            presses: vec![(deck::SEEK, start), (deck::MARK, vec![0.0])],
            at_cue: true,
            ..Hands::default()
        };
        for i in 1..CUES {
            face.put_cue(i, cues.at[i]);
        }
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

    pub(super) fn key(&self, lamp: usize) -> Option<Key> {
        self.keys.iter().find(|(i, _)| *i == lamp).map(|&(_, k)| k)
    }
}

impl Console {
    /// The light of `lamp` goes out.
    fn shine(&mut self, lamp: usize, lit: bool) {
        if let Act::Light { off, on, .. } = self.live.lamps[lamp].act
            && let Some(value) = self.values.get_mut(lamp)
        {
            *value = if lit { on } else { off };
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

    /// Where its tempo fader stands: from -1 at the foot to 1 at the top.
    pub(super) fn up(&self) -> f32 {
        let place = self.live.tempo.and_then(|i| self.places.get(i));
        1.0 - 2.0 * place.unwrap_or(&0.5)
    }

    /// The speed it sets: up is faster.
    pub(super) fn fader(&self) -> f32 {
        (1.0 + self.up() * self.range().0).max(SLOWEST)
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
        held.filter(|_| self.ready && self.plays() && self.hands.trims.is_none())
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
        if on_top && vinyl && self.plays() && self.hands.trims.is_none() {
            Touch::Hold
        } else {
            Touch::Nudge
        }
    }

    /// The finger `hold` takes the wheel. One hand at a time: the last lets
    /// go of it.
    pub(super) fn grab(&mut self, hold: u64, touch: Touch, bearing: f32) {
        self.spin.release();
        self.feel();
        self.spin.grab(hold, touch, bearing);
        self.feel();
    }

    /// The finger `hold` takes its track `seconds` on, and the wheel along:
    /// in reverse that turns the other way.
    pub(super) fn pull(&mut self, hold: u64, seconds: f32) {
        let back = self.direction() > 0.0;
        let way = if back { -seconds } else { seconds };
        self.spin.push(hold, way / TURN * std::f32::consts::TAU);
        self.feel();
    }

    /// Its deck goes to `frame` of the take.
    pub(super) fn seek(&mut self, frame: u32) {
        if self.ready {
            self.hands.at_cue = false;
            self.ask(deck::SEEK, &place(frame));
        }
    }

    /// The deck feels the hand on its wheel, or that it left.
    pub(super) fn feel(&mut self) {
        if !self.ready {
            return;
        }
        if let Some(trim) = &mut self.hands.trims {
            let seconds = trim.turn(self.spin.hand().map(|(_, way)| way));
            trim.move_by(seconds, self.now, &mut self.hands.presses);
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
        let key = self.live.key(lamp);
        if let (Some(trim), Some(end)) = (self.hands.trims, key.and_then(End::of)) {
            return trim.lights(end, self.now, self.still);
        }
        self.round.is_some_and(|beats| match key {
            Some(Key::LoopIn | Key::LoopOut | Key::LoopExit) => true,
            Some(Key::Loop(n)) => (n - beats).abs() < 0.02,
            _ => false,
        })
    }

    /// Whether one of its keys flashes.
    pub(super) fn flashes(&self) -> bool {
        self.hands.trims.is_some() && !self.still
    }

    /// Whether the sound of the cue on the pad `lamp` is still to come.
    pub(super) fn away(&self, lamp: usize) -> bool {
        matches!(self.live.key(lamp), Some(Key::Hot(i)) if self.away[usize::from(i)])
    }

    /// So many beats in seconds: the take's own, or the song's.
    fn beats(&self, n: f32) -> f32 {
        n * self.beat.unwrap_or(self.song)
    }

    /// Whether `key` is for the loop's trimming: IN and OUT while a loop
    /// plays, and SEARCH, a step at a time, while an end is trimmed.
    fn trims(&mut self, key: Key) -> bool {
        match (key, End::of(key), &mut self.hands.trims) {
            (Key::Search(way), _, Some(trim)) => {
                trim.move_by(way * STEP, self.now, &mut self.hands.presses);
            }
            (_, Some(end), _) if self.round.is_some() => self.trim(end),
            _ => return false,
        }
        true
    }

    /// The wheel trims the `end` of the loop that plays, or no longer does.
    /// A hand that was on it lands again.
    fn trim(&mut self, end: End) {
        self.spin.release();
        let same = (self.hands.trims.take()).is_some_and(|trim| trim.is(end));
        self.feel();
        self.hands.trims = (!same).then(|| Trim::new(end, self.now));
    }

    pub(super) fn ask(&mut self, offset: usize, data: &[f32]) {
        self.hands.presses.push((offset, data.to_vec()));
    }

    /// A finger lands on `lamp`, before its light changes.
    pub(super) fn work(&mut self, lamp: usize) {
        if let Some(key) = self.live.effect(lamp) {
            self.rack.press(key, self.now);
        }
        if self.live.key(lamp) == Some(Key::Range) {
            self.range += 1;
        }
        let Some(key) = self.live.key(lamp).filter(|_| self.ready) else {
            return;
        };
        if self.trims(key) {
            return;
        }
        let playing = self.live.on(self.live.play, &self.values);
        let at_cue = core::mem::take(&mut self.hands.at_cue);
        match key {
            Key::Play | Key::Share | Key::Range | Key::Next | Key::Auto => {
                self.hands.at_cue = at_cue;
            }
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
                _ => {
                    self.ask(deck::GO, &[f32::from(i), 1.0]);
                    self.hands.started = (!playing).then_some(lamp);
                    if let Some(play) = self.live.play {
                        self.shine(play, true);
                    }
                }
            },
            Key::LoopIn => {
                self.hands.at_cue = at_cue;
                self.ask(deck::LOOP_IN, &[0.0]);
            }
            Key::LoopOut => self.ask(deck::LOOP_OUT, &[0.0]),
            Key::LoopExit => self.ask(deck::LOOP_EXIT, &[0.0]),
            Key::Loop(beats) => {
                self.hands.at_cue = at_cue;
                let times = if beats < 8.0 { 0.5 } else { 2.0 };
                self.ask(deck::LOOP, &[self.beats(beats), times]);
            }
            Key::Jump(beats) => self.ask(deck::JUMP, &[self.beats(beats), beats]),
            Key::Start => self.ask(deck::SEEK, &[0.0]),
        }
    }

    /// A tap on `lamp` ends.
    pub(super) fn lift(&mut self, lamp: usize) {
        self.let_go(lamp);
        self.auto_up(lamp);
        self.hands.share |= self.live.key(lamp) == Some(Key::Share);
        self.hands.next |= self.live.key(lamp) == Some(Key::Next);
        self.rack.lift(self.live.effect(lamp));
        self.picks = self.live.source(lamp).or(self.picks);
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
        self.auto_cancel(lamp);
        if self.hands.started.take_if(|pad| *pad == lamp).is_some() {
            self.park();
        }
        if self.live.key(lamp) == Some(Key::Range) {
            self.range += RANGES.len() - 1;
        }
        if let Some(Key::Hot(i)) = self.live.key(lamp).filter(|_| self.ready)
            && matches!(self.live.lamps[lamp].act, Act::Pad { empty, .. } if empty == before)
        {
            self.put_cue(i.into(), None);
        }
    }

    /// Stops it: PLAY goes out.
    pub(super) fn park(&mut self) {
        if let Some(i) = self.live.play {
            self.shine(i, false);
        }
    }
}

#[cfg(test)]
mod tests;
