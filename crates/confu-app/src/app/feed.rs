//! The device's input on a channel of the mixer: chosen at the channel's
//! selector, and only until the page closes, as opening one takes the
//! person's yes. The channel's deck runs on behind it, unheard.

use super::App;
use crate::action::Ask;
use crate::faces::Feed;

impl App {
    /// INPUT was chosen on the channel `strip`, from 0, or its deck again.
    pub(super) fn feed(&mut self, strip: Option<usize>) {
        let before = self.views.faces.feed;
        self.views.faces.feed = Feed {
            strip,
            late: before.late.filter(|_| strip.is_some()),
        };
        if before.strip.is_some() != strip.is_some() {
            self.ask = Some(Ask::Input(strip.is_some()));
        }
        self.close_fed();
    }

    /// The page says it has the input open, heard so many milliseconds
    /// `late`, or that it has none.
    pub fn input(&mut self, late: Option<f32>) {
        let feed = &mut self.views.faces.feed;
        match late {
            Some(_) => feed.late = late.filter(|_| feed.strip.is_some()),
            None => *feed = Feed::default(),
        }
        self.close_fed();
        self.ctx.request_repaint();
    }

    /// Closes the fader of the channel that hears the input: a microphone
    /// beside its speaker would howl.
    fn close_fed(&mut self) {
        if let Some(strip) = self.views.faces.feed.heard() {
            let fader = format!("ch{}_fader", strip + 1);
            self.views.faces.sets(&fader, 0.0);
        }
    }

    /// The set has other decks: an input on a channel the mixer no longer
    /// shows stops. It shows one, two or four.
    pub(super) fn keep_fed(&mut self) {
        let shown = self.set.decks().len().next_power_of_two();
        let strip = self.views.faces.feed.strip;
        if strip.is_some_and(|strip| strip >= shown) {
            self.feed(None);
        }
    }
}
