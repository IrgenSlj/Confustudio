//! What the studio keeps between visits (`studio.sessions`), apart from every
//! song and from the settings: the set, each recording's cues, the takes on
//! the players with their hands, the mixer and its pedals. One text the page stores and
//! hands back at start. Nothing in it plays: a deck comes back at its cue.

use confu_json::Value;
use confu_modules::deck::{RESTORE, SEEK};
use confu_sdk::track::Point;
use confu_song::SampleRef;

use super::App;
use crate::deck::Take;
use crate::faces::{Cues, Hand};
use crate::link::Data;
use crate::product::{DECKS, Set};

/// The most recordings whose cues are kept: the last ones a deck had.
const TRACKS: usize = 256;

/// How often changes are looked for while hands move, and how long after they
/// rest, in milliseconds: the engine has told of a press by then.
const REST_MS: f64 = 500.0;

/// How long after a load the engine's word may still be on the take before.
const SETTLES_MS: f64 = 1000.0;

/// What the studio remembers.
pub(super) struct Memory {
    /// The cues of the recordings as the text has them, by their digests, the
    /// last used at the end.
    tracks: Vec<(String, Value)>,
    /// The takes the page still has to find, by the players' ids: digest and
    /// name.
    wanted: [Option<(String, String)>; DECKS as usize],
    /// From when the engine's word on a deck is on its take; infinite until
    /// its load is a frame old.
    since: [f64; DECKS as usize],
    /// The text as the page has it.
    told: Option<String>,
    /// When something may last have changed.
    stirred: f64,
    /// When to look for changes.
    due: Option<f64>,
}

impl Default for Memory {
    fn default() -> Self {
        Self {
            tracks: Vec::new(),
            wanted: Default::default(),
            since: [f64::INFINITY; DECKS as usize],
            told: None,
            stirred: f64::NEG_INFINITY,
            due: None,
        }
    }
}

impl Memory {
    pub fn cues(&self, hash: &str) -> Cues {
        let mut cues = Cues::default();
        let track = self.tracks.iter().find(|(of, _)| of == hash);
        let numbers = track.map_or(Vec::new(), |(_, cues)| numbers(cues));
        let set = numbers.chunks_exact(3);
        cues.laid = set.remainder().first().map_or(0, |&laid| laid as u8);
        for cue in set {
            if let Some(place) = cues.at.get_mut(cue[0] as usize) {
                let [at, length] = [cue[1] as u32, cue[2] as u32];
                *place = Some(Point { at, length });
            }
        }
        cues
    }

    /// Notes the cues of `hash`: the start alone is what every take has.
    fn note(&mut self, hash: &str, cues: &Cues) {
        let cues = flat(cues);
        let new = cues != [0.0; 3];
        let cues = list(cues);
        if let Some(at) = self.tracks.iter().position(|(of, _)| of == hash) {
            if self.tracks[at].1 == cues {
                return;
            }
            self.tracks.remove(at);
        }
        if new {
            self.tracks.push((hash.to_owned(), cues));
        }
        if self.tracks.len() > TRACKS {
            self.tracks.remove(0);
        }
    }

    /// A take is on its way to the player `id`.
    pub fn loads(&mut self, id: usize) {
        self.since[id] = f64::INFINITY;
        self.wanted[id] = None;
        self.due.get_or_insert(0.0);
    }

    /// Something may have changed at `now_ms`.
    pub fn stir(&mut self, now_ms: f64) {
        self.stirred = now_ms;
        self.due.get_or_insert(now_ms + REST_MS);
    }

    pub fn due(&self) -> Option<f64> {
        self.due
    }
}

/// The cues that are set, three numbers each: which, its frame and the length
/// of its loop; then which of them AUTO CUE laid, if any.
fn flat(cues: &Cues) -> Vec<f64> {
    let mut numbers = Vec::new();
    for (i, cue) in cues.at.iter().enumerate() {
        if let Some(cue) = cue {
            numbers.extend([i as f64, cue.at.into(), cue.length.into()]);
        }
    }
    if cues.laid != 0 {
        numbers.push(cues.laid.into());
    }
    numbers
}

fn numbers(value: &Value) -> Vec<f64> {
    let list = value.as_array().unwrap_or_default();
    list.iter().filter_map(Value::as_f64).collect()
}

fn list(numbers: Vec<f64>) -> Value {
    Value::Array(numbers.into_iter().map(Value::Number).collect())
}

/// The deck of a fresh engine with `cues`: at its cue, as
/// [`crate::faces::State::cue_up`] asks one that runs.
fn waiting(cues: &Cues) -> Data {
    let start = cues.at[0].map_or(0, |cue| cue.at);
    let mut data = vec![(SEEK as u32, vec![start.into()])];
    for cue in flat(cues).chunks_exact(3) {
        data.push((RESTORE as u32, cue.to_vec()));
    }
    data
}

impl App {
    /// Takes in the text the page kept of the studio, before the first frame.
    /// The takes follow, once the page has found them: [`App::recall`].
    pub fn studio(&mut self, text: &str) {
        let Ok(Value::Object(fields)) = confu_json::parse(text) else {
            return;
        };
        self.memory.told = Some(text.to_owned());
        for (key, value) in fields {
            match (&*key, value) {
                ("set", value) => {
                    if let Some(set) = Set::read(&numbers(&value)) {
                        self.set = set;
                        self.view(self.fit(self.stage.shows()));
                    }
                }
                ("tracks", Value::Object(tracks)) => self.memory.tracks = tracks,
                ("decks", Value::Array(decks)) => {
                    for deck in &decks {
                        self.had(deck);
                    }
                }
                ("pedals", kept) => self.insert.put(&kept),
                ("mixer", Value::Object(mixer)) => self.views.faces.put_desk(&mixer),
                _ => {}
            }
        }
        self.synced = None;
    }

    /// A player's take, still to come, and its hands.
    fn had(&mut self, deck: &Value) {
        let id = deck.get("id").and_then(Value::as_f64);
        let Some((_, id)) = (self.set.players()).find(|&(_, player)| Some(player as f64) == id)
        else {
            return;
        };
        self.views.faces.put_hand(id, Hand::read(deck));
        let text = |key| Some(deck.get(key)?.as_str()?.to_owned());
        self.memory.wanted[id] = text("hash").zip(text("name"));
    }

    /// The page found the recording the player `id` had, or `take` is empty
    /// where this browser no longer has it: the deck waits at its cue, and the
    /// mixer stays as it was. A take loaded meanwhile stays.
    pub fn recall(&mut self, id: usize, take: SampleRef, wave: Option<confu_assets::wave::Wave>) {
        let wanted = self.memory.wanted.get_mut(id).and_then(Option::take);
        self.memory.due.get_or_insert(0.0);
        if wanted.is_none_or(|(hash, _)| hash != take.hash) || take.bytes == 0 {
            return;
        }
        self.memory.loads(id);
        let cues = self.memory.cues(&take.hash);
        self.takes[id] = Some(Take::new(super::saving::titled(take)));
        self.views.faces.cue_up(id, &cues);
        self.synced = None;
        if let Some(wave) = wave {
            self.asked = Some(id);
            self.draw_take(wave);
        }
        self.ctx.request_repaint();
    }

    /// Notes the cues the engine has last told of the decks, where its word
    /// is on their takes.
    pub(super) fn note_cues(&mut self) {
        let Some(((status, at), set)) = self.engine.as_ref().zip(self.link.set()) else {
            return;
        };
        for (id, take) in self.takes.iter().enumerate() {
            let slot = set.deck(id as u8).filter(|_| *at >= self.memory.since[id]);
            let track = slot.and_then(|slot| status.tracks.of(slot as u16));
            if let Some((take, track)) = take.as_ref().zip(track)
                && track.cues[0].is_some()
            {
                let laid = self.views.faces.laid(id);
                let cues = Cues {
                    at: track.cues,
                    laid,
                };
                self.memory.note(&take.sample.hash, &cues);
            }
        }
    }

    /// The page may close: the next frame hands out what is still to be kept.
    pub fn closing(&mut self) {
        self.memory.due = Some(0.0);
    }

    /// Whether the studio has anything to keep or to forget: with GB-1 alone in
    /// use, a touch asks for no frame of its own later.
    pub(super) fn keeps(&mut self) -> bool {
        let faces = &mut self.views.faces;
        self.set != Set::default()
            || self.memory.told.as_ref().is_some_and(|told| told != EMPTY)
            || self.takes.iter().any(Option::is_some)
            || faces.moved_desk().next().is_some()
            || self.insert.shown().is_some()
            || (self.set.players()).any(|(_, id)| faces.hand(id).moved().next().is_some())
    }

    /// The studio's text, once it has changed and rested a while.
    pub(super) fn remember(&mut self, now_ms: f64) -> Option<String> {
        if self.memory.due.is_none_or(|due| now_ms < due) {
            return None;
        }
        // Hands that move on are looked at again, a last time once they rest.
        let rested = self.memory.stirred + REST_MS;
        self.memory.due = (rested > now_ms).then_some(rested);
        for (since, take) in self.memory.since.iter_mut().zip(&self.takes) {
            if take.is_some() && *since == f64::INFINITY {
                *since = now_ms + SETTLES_MS;
            }
            if take.is_some() && *since > now_ms {
                self.memory.due = Some(*since + REST_MS);
            }
        }
        self.note_cues();
        let text = self.kept_studio();
        let told = self.memory.told.get_or_insert_with(|| EMPTY.to_owned());
        (*told != text).then(|| {
            told.clone_from(&text);
            text
        })
    }

    fn kept_studio(&mut self) -> String {
        let mut decks = Vec::new();
        for (_, id) in self.set.players() {
            let mut deck = Vec::new();
            put(&mut deck, "id", Value::Number(id as f64));
            let own = self.takes[id].as_ref().map(|take| &take.sample);
            let own = own.map(|take| [&take.hash, &take.name]);
            let wanted = self.memory.wanted[id].as_ref();
            if let Some(texts) = own.or(wanted.map(|(hash, name)| [hash, name])) {
                for (key, text) in ["hash", "name"].into_iter().zip(texts) {
                    put(&mut deck, key, Value::String(text.clone()));
                }
            }
            for (name, value) in self.views.faces.hand(id).moved() {
                put(&mut deck, name, Value::Number(value.into()));
            }
            if deck.len() > 1 {
                decks.push(Value::Object(deck));
            }
        }
        let mut mixer = Vec::new();
        for (name, value) in self.views.faces.moved_desk() {
            put(&mut mixer, name, Value::Number(value.into()));
        }
        let mut all = Vec::new();
        for (key, value) in [
            ("version", Value::Number(1.0)),
            ("set", list(self.set.kept())),
            ("tracks", Value::Object(self.memory.tracks.clone())),
            ("decks", Value::Array(decks)),
            ("mixer", Value::Object(mixer)),
            ("pedals", Value::Object(self.insert.kept())),
        ] {
            put(&mut all, key, value);
        }
        Value::Object(all).to_string()
    }

    /// The song as the engine was last sent it, as patch JSON for a fresh
    /// load, its decks at their cues: what a new engine starts from. The next
    /// frame tells it the selected track.
    pub fn patch(&mut self) -> Option<String> {
        self.ctx.request_repaint();
        self.recording = Default::default();
        self.note_cues();
        let set = self.link.set();
        let decks: Vec<_> = (self.takes.iter().enumerate())
            .filter_map(|(id, take)| {
                let slot = set?.deck(id as u8)?;
                Some((
                    slot,
                    waiting(&self.memory.cues(&take.as_ref()?.sample.hash)),
                ))
            })
            .collect();
        self.link.fresh(decks)
    }
}

/// Adds a field, but for a list or an object with nothing in it. One copy for
/// all: the browser downloads this.
#[inline(never)]
pub(super) fn put(fields: &mut Vec<(String, Value)>, name: &str, value: Value) {
    let empty = match &value {
        Value::Array(list) => list.is_empty(),
        Value::Object(fields) => fields.is_empty(),
        _ => false,
    };
    if !empty {
        fields.push((name.to_owned(), value));
    }
}

/// The text of a studio nobody has touched.
const EMPTY: &str = "{\"version\":1}";
