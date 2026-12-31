//! What the performance strip does outside the song: its live sound, and
//! the tempo tapped on its knob.

use super::*;
use crate::control::{Dial, Target};
use crate::perform::punch;
use crate::settings::TAPES;
use confu_session::Tape;
use confu_song::Chain;

impl App {
    /// Brings the engine to what the strip holds now.
    pub(super) fn perform(&mut self) {
        let mut live = self.views.perform.performance(&self.session);
        if let Some(Tape { block, beats }) = self.tape {
            // The pedal numbers its lengths as the settings do, less none.
            let time = TAPES.iter().position(|&b| b == beats).unwrap_or(1) - 1;
            live.params.insert((block, "tape"), 1.0);
            live.params.insert((block, "tape_time"), time as f32);
        }
        // A hand on a control has the last word.
        live.params.extend(self.moves.held());
        live.hands.extend(self.hands.all());
        self.moves.pushes.clear();
        let pushes = live.pushes.iter().map(|(&at, &by)| (at, by));
        self.moves.pushes.extend(pushes);
        self.moves.holds.clear();
        let holds = live.held.iter().map(|(&at, &v)| (at, v));
        self.moves.holds.extend(holds);
        self.link.perform(live, &mut self.out);
    }

    /// The tape stop the settings ask of Stop: none without punch effects
    /// on the master.
    pub(super) fn tape_stop(&self) -> Option<Tape> {
        let block = punch(self.session.project(), Chain::Master)?;
        Some(Tape {
            block,
            beats: self.settings.tape,
        })
    }

    /// Keeps what the transport's `effects` do to the strip's sound, for
    /// the next [`Self::perform`]: the tape it has running, and the curves
    /// that go on as it plays.
    pub(super) fn follow_transport(&mut self, effects: &[Effect]) {
        for effect in effects {
            match *effect {
                Effect::TapeStop { block, beats } => self.tape = Some(Tape { block, beats }),
                Effect::TapeRelease { .. } => self.tape = None,
                Effect::Play | Effect::CountIn { .. } => {
                    self.hands.back();
                }
                _ => {}
            }
        }
    }

    /// Counts a tap on the tempo at `at_ms`, and sets the tempo the taps
    /// keep once they are enough: whole beats a minute, one undo step.
    pub(super) fn tap_tempo(&mut self, at_ms: f64, now_ms: f64) -> bool {
        let Some(bpm) = self.views.perform.taps.tap(at_ms) else {
            return false;
        };
        let target = Target::Song(Dial::Tempo(self.session.cue().song));
        let project = self.session.project();
        let (command, was) = (target.set(bpm), target.value(project));
        let Command::SetTempo { tempo, .. } = command else {
            return false;
        };
        if tempo != was
            && let Err(e) = (self.session).apply(Actor::User, None, command, now_ms)
        {
            return self.refused(&e, now_ms);
        }
        (self.speaker).say(&Text::TempoTapped.with(tempo), now_ms);
        true
    }

    /// Turns what the scenes mute on or off, and says which.
    pub(super) fn mute_scenes(&mut self, now_ms: f64) {
        let said = self.views.perform.mute_scenes();
        self.speaker.say(said, now_ms);
    }
}
