//! The resident first blend, alongside the current song and its transport.

use std::sync::Arc;

use confu_assets::wave::Wave;
use confu_sdk::ParamDescriptor;
use confu_song::blend::{blend_over, compile_blend};
use confu_song::{SampleRef, compile, compile_live};

use super::App;
use super::saving::titled;
use crate::deck::{Place, Take};
use crate::faces::Transport;

/// The longest a deck's screen runs on past the engine's last word, in
/// milliseconds: three reports.
const LATE_MS: f64 = 100.0;

/// What the faces set: the deck's settings, then every setting of the mixer.
fn controls<'a>(
    [player, mixer]: [u32; 2],
    deck: &Transport,
    desk: &'a [f32],
) -> impl Iterator<Item = (u32, &'static ParamDescriptor, f64)> + 'a {
    let play = confu_modules::deck::DESCRIPTOR.params.iter();
    let settings = confu_modules::clubmixer::DESCRIPTOR.params.iter().zip(desk);
    (play.zip(deck.settings))
        .map(move |(p, value)| (player, p, f64::from(value)))
        .chain(settings.map(move |(p, &value)| (mixer, p, f64::from(value))))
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
            take.draws(wave);
        }
    }

    /// Where the player's deck is in its take at `now_ms`; none without a
    /// take that can play. Its loop's keys light by it.
    pub(super) fn deck_place(&mut self, now_ms: f64) -> Option<Place> {
        let place = self.prepared.as_ref().zip(self.views.faces.hands());
        let place = place.map(|(take, hands)| {
            let said = self.link.blend_slots().zip(self.engine.as_ref());
            let track = said.and_then(|([deck, _], (s, _))| s.tracks.of(deck as u16));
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
        let now = (self.session.rev(), self.session.cue(), live);
        let beat = (60.0 / self.tempo()) as f32;
        let deck = self.views.faces.transport(beat, self.settings.tape as f32);
        let desk = match deck {
            Some(_) => self.views.faces.desk().to_vec(),
            None => Vec::new(),
        };
        if self.synced != Some(now) {
            self.silence(None);
            let compile = if live { compile_live } else { compile };
            let patch = compile(self.session.project(), now.1);
            let blend = (deck.as_ref().zip(self.prepared.as_ref())).and_then(|(deck, take)| {
                let mut blend = blend_over(patch.clone(), &take.sample).ok()?;
                blend.patch.cue = Some((blend.mixer, "phones_l", "phones_r"));
                for (slot, p, value) in controls(blend.slots(), deck, &desk) {
                    let params = &mut blend.patch.modules[slot as usize].params;
                    params.insert(p.id.to_owned(), value);
                }
                Some(blend)
            });
            if let Some(blend) = blend {
                self.link.sync_blend(blend, &mut self.out);
            } else {
                self.link.sync(patch, &mut self.out);
            }
            self.synced = Some(now);
        }
        if let (Some(deck), Some(slots)) = (deck, self.link.blend_slots()) {
            for (slot, p, value) in controls(slots, &deck, &desk) {
                self.link.live_param(slot, p.id, value, &mut self.out);
            }
            if !deck.presses.is_empty() {
                self.link.work_deck(&deck.presses, &mut self.out);
            }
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
