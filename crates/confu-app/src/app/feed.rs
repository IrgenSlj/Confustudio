//! The device's input on the mixer: on a channel, chosen at its selector, or
//! at the microphone, which its switch turns on. Only until the page closes,
//! as opening one takes the person's yes. A channel's deck runs on behind it,
//! unheard.

use super::App;
use crate::action::Ask;
use crate::faces::{Ear, Feed};

impl App {
    /// The input was asked for `at` a place of the mixer, or nowhere. There is
    /// one: what had it gives it back.
    pub(super) fn feed(&mut self, at: Option<Ear>) {
        let faces = &mut self.views.faces;
        let before = faces.feed;
        faces.feed = Feed {
            at,
            late: before.late.filter(|_| at.is_some()),
        };
        if at != Some(Ear::Mic) {
            faces.sets("mic", 0.0);
        }
        if before.at.is_some() != at.is_some() {
            self.ask = Some(Ask::Input(at.is_some()));
        }
        self.close_fed();
    }

    /// The microphone's switch was turned: on, it asks for the input.
    pub(super) fn follow_mic(&mut self) {
        let talks = self.views.faces.talks();
        if talks != (self.views.faces.feed.at == Some(Ear::Mic)) {
            self.feed(talks.then_some(Ear::Mic));
        }
    }

    /// The page says it has the input open, heard so many milliseconds
    /// `late`, or that it has none.
    pub fn input(&mut self, late: Option<f32>) {
        let faces = &mut self.views.faces;
        match late {
            Some(_) => faces.feed.late = late.filter(|_| faces.feed.at.is_some()),
            None => {
                faces.feed = Feed::default();
                faces.sets("mic", 0.0);
            }
        }
        self.close_fed();
        self.ctx.request_repaint();
    }

    /// Turns down what hears the input: a microphone beside its speaker
    /// would howl.
    fn close_fed(&mut self) {
        let level = match self.views.faces.feed.heard() {
            Some(Ear::Channel(strip)) => format!("ch{}_fader", strip + 1),
            Some(Ear::Mic) => "mic_level".to_owned(),
            None => return,
        };
        self.views.faces.sets(&level, 0.0);
    }

    /// The set has other decks: an input on a channel the mixer no longer
    /// shows stops. It shows one, two or four.
    pub(super) fn keep_fed(&mut self) {
        let shown = self.set.decks().len().next_power_of_two();
        if let Some(Ear::Channel(strip)) = self.views.faces.feed.at
            && strip >= shown
        {
            self.feed(None);
        }
    }
}
