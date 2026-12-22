//! What the performance strip does outside the song: its live sound, and
//! the tempo tapped on its knob.

use super::*;
use crate::control::{Dial, Target};

impl App {
    /// Brings the engine to what the strip holds now.
    pub(super) fn perform(&mut self) {
        let live = self.views.perform.performance(&self.session);
        self.link.perform(live, &mut self.out);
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
}
