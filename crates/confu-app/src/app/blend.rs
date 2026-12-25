//! The set round the current song and its transport: the mixer, once it has
//! work, and the resident first blend.

use std::sync::Arc;

use confu_assets::wave::Wave;
use confu_modules::deck::GRID;
use confu_sdk::ParamDescriptor;
use confu_song::blend::{Slots, blend_over, compile_blend, mixed};
use confu_song::{Patch, SampleRef, compile, compile_live};

use super::App;
use super::saving::titled;
use crate::deck::{Place, Take};
use crate::faces::Transport;

/// The longest a deck's screen runs on past the engine's last word, in
/// milliseconds: three reports.
const LATE_MS: f64 = 100.0;

/// How the mixer stands in the set: the song's channel, and whether what is
/// heard is the headphones.
pub(super) type Mix = (usize, bool);

/// What the faces set: the deck's settings, then every setting of the mixer.
fn controls<'a>(
    set: Slots,
    deck: Option<&Transport>,
    desk: &'a [f32],
) -> impl Iterator<Item = (u32, &'static ParamDescriptor, f64)> + 'a {
    let play = confu_modules::deck::DESCRIPTOR.params.iter();
    let played = (set.deck.zip(deck)).map(|(slot, deck)| {
        (play.zip(deck.settings)).map(move |(p, value)| (slot, p, f64::from(value)))
    });
    let settings = confu_modules::clubmixer::DESCRIPTOR.params.iter().zip(desk);
    (played.into_iter().flatten())
        .chain(settings.map(move |(p, &value)| (set.mixer, p, f64::from(value))))
}

impl App {
    /// Loads `take` on the player beside the groovebox: its deck waits at the
    /// start, its channel closed and in the headphones.
    pub fn select_take(&mut self, take: SampleRef) -> Result<(), String> {
        compile_blend(self.session.project(), self.session.cue(), &take)?;
        self.prepared = Some(Take::new(titled(take)));
        self.synced = None;
        self.bind_blend();
        self.views.faces.prepare_take();
        self.ctx.request_repaint();
        Ok(())
    }

    /// Takes in what the page drew of the take just chosen.
    pub fn draw_take(&mut self, wave: Wave) {
        if let Some(take) = &mut self.prepared {
            if wave.grid.is_none() {
                self.views.faces.beatless();
            }
            take.draws(wave);
            // Its bar lines go to the deck with the set.
            self.synced = None;
        }
    }

    /// Where the player's deck is in its take at `now_ms`; none without a
    /// take that can play. Its loop's keys light by it.
    pub(super) fn deck_place(&mut self, now_ms: f64) -> Option<Place> {
        let place = self.prepared.as_ref().zip(self.views.faces.hands());
        let place = place.map(|(take, hands)| {
            let said = (self.link.set().and_then(|set| set.deck)).zip(self.engine.as_ref());
            let track = said.and_then(|(deck, (s, _))| s.tracks.of(deck as u16));
            // A host that stopped reporting holds the deck where it was.
            let late = (self.engine.as_ref()).map_or(0.0, |(_, at)| now_ms - at);
            Place::of(take, track, late.clamp(0.0, LATE_MS) / 1000.0, hands)
        });
        let round = place.and_then(|p| p.round);
        let own = place.and_then(|p| p.beat);
        let beat = own.unwrap_or(60.0 / self.tempo());
        let beats = round.map(|[_, length]| (length / beat) as f32);
        let lap = self.prepared.as_ref().zip(place).map(|(take, place)| {
            let done = take.seconds().map_or(0.0, |s| place.at / s);
            (Arc::clone(&take.name), done as f32)
        });
        self.views
            .faces
            .follow(beats, lap, own.map(|beat| beat as f32));
        place
    }

    pub(super) fn bind_blend(&mut self) {
        let slots = self.prepared.as_ref().and_then(|_| self.set.blend_slots());
        self.views.faces.bind_blend(slots);
    }

    /// The song's `patch` in the set as `mix` has it, with the deck's take if
    /// one is in. The mixer enters at rest, so that what moves it ramps.
    fn in_set(
        &self,
        patch: &Patch,
        (strip, phones): Mix,
        (deck, desk): (Option<&Transport>, &[f32]),
    ) -> Result<(Patch, Slots), String> {
        let (mut patch, set) = match deck.and(self.prepared.as_ref()) {
            Some(take) => {
                let mut blend = blend_over(patch.clone(), &take.sample)?;
                let set = blend.slots();
                let bars = take.bars().map(|words| (GRID as u32, words));
                blend.patch.modules[blend.deck as usize].data.extend(bars);
                (blend.patch, set)
            }
            None => {
                let (patch, mixer) = mixed(patch.clone(), strip)?;
                (patch, Slots { mixer, deck: None })
            }
        };
        patch.cue = phones.then_some((set.mixer, "phones_l", "phones_r"));
        if self.link.set().is_some() {
            for (slot, p, value) in controls(set, deck, desk) {
                let params = &mut patch.modules[slot as usize].params;
                params.insert(p.id.to_owned(), value);
            }
        }
        Ok((patch, set))
    }

    /// Compiles on song or topology edits. Live face gestures only update
    /// the addressed params and keep their values in the recovery patch.
    pub(super) fn sync(&mut self) {
        let track = self.session.selection().track();
        self.link.select(track, &mut self.out);
        let metronome = &self.settings.metronome;
        self.link
            .click(metronome.on, metronome.click, &mut self.out);
        self.link.prefader(self.settings.prefader, &mut self.out);
        let inputs = self.rig.inputs(&self.settings.midi);
        self.link.inputs(inputs, &mut self.out);
        let live = self.settings.live;
        let beat = (60.0 / self.tempo()) as f32;
        let deck = self.views.faces.transport(beat, self.settings.tape as f32);
        let faces = &mut self.views.faces;
        // An untouched mixer with no take costs nothing: the song plays as if
        // it were alone.
        let strip = (self.set.groover()).filter(|_| deck.is_some() || faces.mixing());
        let desk = strip.map_or_else(Vec::new, |_| faces.desk().to_vec());
        let mix = strip.map(|strip| (strip, deck.is_some() || faces.cueing()));
        let now = (self.session.rev(), self.session.cue(), live, mix);
        if self.synced != Some(now) {
            self.silence(None);
            let compile = if live { compile_live } else { compile };
            let patch = compile(self.session.project(), now.1);
            let set = mix.and_then(|mix| self.in_set(&patch, mix, (deck.as_ref(), &desk)).ok());
            let (patch, set) = set.map_or((patch, None), |(patch, set)| (patch, Some(set)));
            self.link.sync_set(patch, set, &mut self.out);
            self.synced = Some(now);
        }
        if let Some(set) = self.link.set() {
            for (slot, p, value) in controls(set, deck.as_ref(), &desk) {
                self.link.live_param(slot, p.id, value, &mut self.out);
            }
        }
        if let Some(deck) = deck.filter(|deck| !deck.presses.is_empty()) {
            self.link.work_deck(&deck.presses, &mut self.out);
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
