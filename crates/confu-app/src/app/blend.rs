//! The set round the current song and its transport: the mixer, once it has
//! work, and the players' takes.

use std::sync::Arc;

use confu_assets::wave::Wave;
use confu_modules::clubmixer::desk::{self, At, SETTINGS};
use confu_modules::deck::GRID;
use confu_modules::{clubmixer, clubreturn, clubstrip};
use confu_sdk::ParamDescriptor;
use confu_song::blend::{Slots, mixed};
use confu_song::{Patch, SampleRef, compile, compile_live};

use super::App;
use super::saving::titled;
use crate::deck::{Place, Take};
use crate::faces::{Ear, Light, Transport};
use crate::set::DECKS;
use confu_widgets::strings::Text;

/// The longest a deck's screen runs on past the engine's last word, in
/// milliseconds: three reports.
const LATE_MS: f64 = 100.0;

/// The ring light blinks for the last seconds of a take, and faster for the
/// very last.
const ENDS: f64 = 30.0;
const LAST: f64 = 15.0;

/// The players' takes, by the players' ids.
pub(super) type Takes = [Option<Take>; DECKS as usize];

/// How the set is cabled.
#[derive(Clone, Copy, Debug, PartialEq)]
pub(super) struct Mix {
    /// The song's channel.
    song: Option<usize>,
    /// Whether the headphones have something to play.
    phones: bool,
    /// The player that leads the others.
    leader: Option<usize>,
    /// Where the device's input is heard.
    input: Option<Ear>,
}

/// What a player's face asks of its deck, on the mixer's channel `strip`.
struct Asked {
    strip: usize,
    id: usize,
    says: Transport,
}

/// What the faces set: the decks' settings, then every setting of the mixer,
/// in the head of its channel or in the mixer itself.
fn controls<'a>(
    set: Slots,
    decks: &'a [Asked],
    desk: &'a [f32],
) -> impl Iterator<Item = (u32, &'static ParamDescriptor, f64)> + 'a {
    let play = &confu_modules::deck::DESCRIPTOR.params;
    let played = decks.iter().filter_map(move |deck| {
        let slot = set.deck(deck.id as u8)?;
        let says = play.iter().zip(deck.says.settings);
        Some(says.map(move |(p, value)| (slot, p, f64::from(value))))
    });
    let settings = desk.iter().enumerate().flat_map(move |(i, &value)| {
        let (heads, param) = match desk::at(i) {
            At::Strip(channel, param) => (channel..channel + 1, Some(param)),
            At::Strips(param) => (0..set.strips.len(), Some(param)),
            // A strip sends to the pedals while their return is on.
            At::Return(_) => {
                let shared = clubstrip::DESCRIPTOR.param_index(SETTINGS[i].id);
                (0..set.strips.len(), shared)
            }
            At::Mixer(_) => (0..0, None),
        };
        let one = match desk::at(i) {
            At::Return(param) => (set.insert).map(|i| (i.back, &clubreturn::DESCRIPTOR, param)),
            At::Mixer(param) => Some((set.mixer, &clubmixer::DESCRIPTOR, param)),
            _ => None,
        };
        let heads =
            heads.filter_map(move |i| Some((set.strips[i]?, &clubstrip::DESCRIPTOR, param?)));
        heads
            .chain(one)
            .map(move |(slot, module, param)| (slot, &module.params[param], f64::from(value)))
    });
    (played.flatten()).chain(settings)
}

impl App {
    /// Loads `take` on the player that asked for one, else on the first
    /// without: its deck waits at its cue, its channel closed and in the
    /// headphones.
    pub fn select_take(&mut self, take: SampleRef) -> Result<(), String> {
        let asked = self.asked;
        let find = |fits: &dyn Fn(usize) -> bool| self.set.players().find(|&(_, id)| fits(id));
        let to = (find(&|id| Some(id) == asked))
            .or_else(|| find(&|id| self.takes[id].is_none()))
            .or_else(|| find(&|_| true));
        let (strip, id) = to.ok_or_else(|| Text::TakeNeeds.name().to_owned())?;
        self.note_cues();
        self.memory.loads(id);
        let cues = self.memory.cues(&take.hash);
        self.takes[id] = Some(Take::new(titled(take)));
        self.asked = Some(id);
        self.synced = None;
        self.views.faces.prepare_take(id, strip, &cues);
        self.ctx.request_repaint();
        Ok(())
    }

    /// Takes in the recordings the page keeps, the newest first, each with
    /// its wave in few columns, if the page has drawn it.
    pub fn library(&mut self, kept: Vec<(SampleRef, Option<Wave>)>) {
        let take = |(sample, wave)| {
            let mut take = Take::new(titled(sample));
            if let Some(wave) = wave {
                take.draws(wave);
            }
            take
        };
        self.library = Some(kept.into_iter().map(take).collect());
        self.ctx.request_repaint();
    }

    /// Whether a deck or the song plays the recording of the digest `key`.
    pub fn holds(&self, key: &[u8; 32]) -> bool {
        let same = |of: &SampleRef| confu_assets::parse_key(&of.hash) == Some(*key);
        let recordings = self.session.project().recordings();
        self.takes.iter().flatten().any(|take| same(&take.sample)) || recordings.values().any(same)
    }

    /// Takes in what the page drew of the take just chosen.
    pub fn draw_take(&mut self, wave: Wave) {
        let Some(id) = self.asked.take() else {
            return;
        };
        if let Some(take) = &mut self.takes[id] {
            if wave.grid.is_none() {
                self.views.faces.beatless(id);
            }
            take.draws(wave);
            // Its bar lines go to the deck with the set.
            self.synced = None;
        }
    }

    /// Where each player's deck is in its take at `now_ms`, by the players'
    /// ids; none without a take. Its loop's keys light by it.
    pub(super) fn deck_places(&mut self, now_ms: f64) -> [Option<Place>; DECKS as usize] {
        let mut tempos = [None; DECKS as usize];
        let places = core::array::from_fn(|id| {
            let air = self.airs(id);
            let place = self.takes[id].as_ref().map(|take| {
                let hands = self.views.faces.hands(id);
                let (ahead, range) = self.views.faces.travels(id);
                let slot = self.link.set().and_then(|set| set.deck(id as u8));
                let track = slot.zip(self.engine.as_ref());
                let track = track.and_then(|(slot, (s, _))| s.tracks.of(slot as u16));
                // A host that stopped reporting holds the deck where it was.
                let late = (self.engine.as_ref()).map_or(0.0, |(_, at)| now_ms - at);
                let late = late.clamp(0.0, LATE_MS) / 1000.0 * ahead;
                let place = match track {
                    Some(_) => Place::of(take, track, late, hands),
                    None => Place::waiting(take, &self.memory.cues(&take.sample.hash), hands),
                };
                let auto = self.views.faces.auto(id);
                Place {
                    range,
                    auto,
                    air,
                    ..place
                }
            });
            self.auto_cue(id, place);
            let round = place.and_then(|p| p.round);
            let own = place.and_then(|p| p.beat);
            tempos[id] = own.map(|beat| 60.0 / beat * f64::from(self.views.faces.hands(id).1));
            let beat = own.unwrap_or(60.0 / self.tempo());
            let beats = round.map(|[_, length]| (length / beat) as f32);
            let lap = self.takes[id].as_ref().zip(place).map(|(take, place)| {
                let done = take.seconds().map_or(0.0, |s| place.at / s);
                (Arc::clone(&take.name), done as f32)
            });
            let light = self.light(id, place);
            let away = place.map_or_else(Default::default, |p| p.away);
            let light = (light, self.still);
            (self.views.faces).follow(id, (beats, away), lap, own.map(|beat| beat as f32), light);
            place
        });
        let song = Some(self.tempo());
        let input = self.views.faces.feed.channel();
        let heard = |strip: usize| input != Some(strip);
        let deck = |strip| (self.set.players()).find(|&(at, _)| at == strip && heard(at));
        let leader = self.views.faces.leader;
        self.views.faces.effect_tempo(|slot| match deck(slot) {
            Some((_, id)) => tempos[id],
            None if slot == clubmixer::CHANNELS => leader.map_or(song, |id| tempos[id]),
            None => song,
        });
        places
    }

    /// Does what AUTO CUE of the player `id` was asked, its deck at `place`,
    /// and shows it.
    fn auto_cue(&mut self, id: usize, place: Option<Place>) {
        let beat = 60.0 / self.tempo();
        let faces = &mut self.views.faces;
        if faces.auto_shows(id) {
            crate::deck::show_cues(&self.ctx, id);
        }
        let cues = place.map(|p| p.cues).unwrap_or_default();
        let take = self.takes[id].as_ref();
        // A press before the take's wave is here waits for it.
        if take.is_some_and(|take| take.frames() == 0) {
            return;
        }
        faces.auto_cue(id, &cues, |how, kept, n| {
            take.map_or_else(Vec::new, |take| take.parts(how, beat, kept, n))
        });
    }

    /// The ring light of the player `id`, its deck at `place`: red on air,
    /// and it blinks as the take nears its end, faster at the last.
    fn light(&mut self, id: usize, place: Option<Place>) -> Light {
        let Some(place) = place else {
            return Light::Off;
        };
        let length = self.takes[id].as_ref().and_then(Take::seconds);
        // A loop has no end ahead.
        let turning = place.playing && place.round.is_none() && !self.still;
        let left = length.filter(|_| turning).map(|s| s - place.at);
        let blink = left.is_some_and(|left| {
            let period = if left > LAST { 1.0 } else { 0.5 };
            left < ENDS && (left / period).fract() < 0.5
        });
        match place.air {
            _ if blink => Light::Blink,
            true => Light::Air,
            false => Light::Off,
        }
    }

    /// Whether the mixer lets the player `id` through.
    fn airs(&mut self, id: usize) -> bool {
        let strip = self.set.players().find(|&(_, player)| player == id);
        let faces = &mut self.views.faces;
        strip.is_some_and(|(strip, _)| {
            faces.feed.channel() != Some(strip) && desk::on_air(strip, faces.desk())
        })
    }

    /// The song's `patch` in the set as `mix` has it, with the decks that have
    /// a take. The mixer enters at rest, so that what moves it ramps, but for
    /// the channels of the decks and of the input, which wait.
    fn in_set(
        &self,
        patch: &Patch,
        mix: Mix,
        decks: &[Asked],
        desk: &[f32],
    ) -> Result<(Patch, Slots), String> {
        let (mut patch, mut set) = mixed(patch.clone(), mix.song)?;
        for &Asked { strip, id, .. } in decks {
            let Some(take) = &self.takes[id] else {
                continue;
            };
            let slot = set.join(&mut patch, strip, id as u8, &take.sample)?;
            let bars = take.bars().map(|words| (GRID as u32, words));
            patch.modules[slot as usize].data.extend(bars);
        }
        let fed = match mix.input {
            Some(Ear::Channel(strip)) => set.hear(&mut patch, strip).map(|_| Some(strip))?,
            Some(Ear::Mic) => {
                set.talk(&mut patch);
                None
            }
            None => None,
        };
        if let Some(leader) = mix.leader {
            set.lead(&mut patch, leader as u8);
        }
        self.insert.join(&mut patch, &mut set);
        patch.cue = mix.phones.then_some((set.mixer, "phones_l", "phones_r"));
        let entered = self.link.set().is_some();
        let waits = |slot: u32, id: &str| {
            let channel = id.strip_prefix("ch").and_then(|id| id.bytes().next());
            let mut waiting = decks.iter().map(|deck| deck.strip).chain(fed);
            waiting
                .any(|strip| set.strips[strip] == Some(slot) || channel == Some(b'1' + strip as u8))
        };
        let back = set.insert.map(|insert| insert.back);
        let ours =
            |slot| slot == set.mixer || Some(slot) == back || set.strips.contains(&Some(slot));
        for (slot, p, value) in controls(set, decks, desk) {
            if entered || !ours(slot) || waits(slot, p.id) {
                let params = &mut patch.modules[slot as usize].params;
                params.insert(p.id.to_owned(), value);
            }
        }
        Ok((patch, set))
    }

    /// Compiles on song or topology edits. Live face gestures only update
    /// the addressed params and keep their values in the recovery patch.
    pub(super) fn sync(&mut self) {
        self.follow_mic();
        let track = self.session.selection().track();
        self.link.select(track, &mut self.out);
        let metronome = &self.settings.metronome;
        self.link
            .click(metronome.on, metronome.click, &mut self.out);
        self.link.prefader(self.settings.prefader, &mut self.out);
        let inputs = self.rig.inputs(&self.settings.midi);
        self.link.inputs(inputs, &mut self.out);
        let clocks = self.rig.clocks(&self.settings.midi);
        self.link.clocks(clocks, &mut self.out);
        let follows = self.rig.follows(&self.settings.midi);
        self.link.follow(follows, &mut self.out);
        let live = self.settings.live;
        let beat = (60.0 / self.tempo()) as f32;
        let tape = self.settings.tape as f32;
        let faces = &mut self.views.faces;
        let (some, new) = self.insert.some();
        faces.pedals(some, new);
        let players: Vec<_> = self.set.players().map(|(_, id)| id).collect();
        let leader = faces.lead(&players, beat);
        let decks: Vec<_> = (self.set.players())
            .filter(|&(_, id)| self.takes[id].is_some())
            .map(|(strip, id)| Asked {
                strip,
                id,
                says: faces.transport(id, beat, tape),
            })
            .collect();
        // An untouched mixer with no take and no input costs nothing: the song plays as if
        // it were alone.
        let strip = self.set.groover();
        let input = faces.feed.heard();
        let works = !decks.is_empty() || input.is_some() || strip.is_some() && faces.mixing();
        let mix = works.then(|| Mix {
            song: strip,
            phones: !decks.is_empty() || faces.cueing(),
            leader,
            input,
        });
        let desk = mix.map_or_else(Vec::new, |_| faces.desk().to_vec());
        if let Some(&slot) = desk::find("bfx_slot").and_then(|i| desk.get(i)) {
            self.insert.follow(slot as usize);
        }
        let insert = self.insert.at();
        let now = (self.session.rev(), self.session.cue(), live, mix, insert);
        if self.synced != Some(now) {
            self.silence(None);
            let compile = if live { compile_live } else { compile };
            let patch = compile(self.session.project(), now.1);
            let set = mix.and_then(|mix| self.in_set(&patch, mix, &decks, &desk).ok());
            let (patch, set) = set.map_or((patch, None), |(patch, set)| (patch, Some(set)));
            self.link.sync_set(patch, set, &mut self.out);
            self.synced = Some(now);
        }
        if let Some(set) = self.link.set() {
            for (slot, p, value) in controls(set, &decks, &desk) {
                self.link.live_param(slot, p.id, value, &mut self.out);
            }
        }
        for deck in &decks {
            (self.link).work_deck(deck.id as u8, &deck.says.presses, &mut self.out);
        }
        self.perform();
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use confu_song::Project;

    #[test]
    fn studio_blend_attaches_resident_take_without_restarting_gb1() {
        let mut app = App::new(Project::factory());
        app.out.take();
        app.select_take(SampleRef {
            hash: "b0".repeat(32),
            name: "Take".to_owned(),
            bytes: 48,
        })
        .unwrap();
        app.sync();
        let patch = app.link.patch().unwrap();
        let mixer = patch
            .modules
            .iter()
            .find(|module| module.kind == "confu.clubmixer")
            .unwrap();
        assert_eq!(patch.cue, Some((mixer.slot, "phones_l", "phones_r")));
        assert_eq!(mixer.params["ch2_cue"], 1.0);
        assert_eq!(mixer.params["ch2_fader"], 0.0);
        let messages = app.out.take();
        assert!(messages.iter().any(
            |message| matches!(message, crate::Message::Load(json) if json.contains("\"carry\""))
        ));
        app.sync();
        assert!(app.out.is_empty());
    }
}
