//! What the page around the interface and its engine report, and what the
//! engine is sent.

use super::*;
use crate::look::Power;

impl App {
    /// The engine's transport at `frame` of `rate` a second: give it each
    /// status, stopped or not, so a count-in or a tape stop ends on time.
    pub fn clock(&mut self, frame: u64, rate: f64, playing: bool) {
        // The engine plays the tempo this app sent it.
        let clock = Clock {
            frame,
            rate,
            tempo: self.tempo(),
            playing,
        };
        let effects = self.session.transport_step(Input::Clock(clock));
        self.follow_transport(&effects);
        self.link.effects(&effects, None, &mut self.out);
    }

    /// The engine's status as its host reported it at the host's clock
    /// `now_ms`: its load shows on the screen until it goes stale, and a
    /// kick played since the last rings the grille.
    pub fn status(&mut self, status: Status, now_ms: f64) {
        if self.kicks.heard(self.session.project(), &status) {
            self.messages.pulse(now_ms);
        }
        self.saver.heard(&self.session, &status, now_ms);
        let rested = self.engine.is_some_and(|(before, _)| before.resting());
        if status.resting() && !rested {
            self.take_a_break(now_ms);
        }
        let desk = self.link.set().map(|set| set.mixer);
        (self.views.mixer.meters).hear(self.session.project(), &status, desk, now_ms);
        self.lead(&status);
        self.engine = Some((status, now_ms));
        self.stats.load(status.load);
        let changed = match (self.recording).heard(&mut self.session, &status, now_ms) {
            Ok(changed) => changed,
            Err(e) => self.refused(&e, now_ms),
        };
        let mend = (self.trips).heard(self.session.project(), &status.trip, now_ms);
        let mended = mend.is_some_and(|edit| {
            let done = self.session.apply(Actor::User, None, edit, now_ms);
            done.unwrap_or_else(|e| self.refused(&e, now_ms))
        });
        if changed || mended {
            self.ctx.request_repaint();
        }
    }

    /// Gear the song follows started or stopped the engine: the transport
    /// goes with it. A count that is back at none is a new engine's.
    fn lead(&mut self, status: &Status) {
        let turns = |status: &Status| status.led.turns;
        let before = self.engine.as_ref().map_or(0, |(before, _)| turns(before));
        if !matches!(turns(status), now if now != before && now != 0) {
            return;
        }
        let playing = status.flags & confu_engine::status::PLAYING != 0;
        let effects = self.session.transport_step(Input::Led(playing));
        self.follow_transport(&effects);
        self.link.effects(&effects, None, &mut self.out);
        self.ctx.request_repaint();
    }

    /// A transport key: Play ends the engine's break as closing its sheet does.
    pub(super) fn roll(&mut self, input: Input, now_ms: f64) -> bool {
        if self.sheet == Some(Sheet::Break) {
            self.wake_engine();
        }
        self.session.set_tape(self.tape_stop());
        (self.session).set_count_in(self.settings.metronome.count_in);
        let effects = self.session.transport_step(input);
        self.follow_transport(&effects);
        let playhead = self.playhead(now_ms);
        self.link.effects(&effects, playhead, &mut self.out);
        if effects.contains(&Effect::Silence) {
            self.messages.say(Text::SoundOff.name(), now_ms);
        }
        !effects.is_empty()
    }

    /// The engine stopped under too much load (B10): the transport pauses
    /// where it is, so nothing recorded is lost, and a sheet says so.
    fn take_a_break(&mut self, now_ms: f64) {
        let state = self.session.transport().state();
        self.paused = matches!(state, State::Playing | State::CountingIn);
        if self.paused {
            self.apply(Action::Transport(Input::PlayPause), now_ms);
        }
        self.saver.wake(None, now_ms);
        self.sheet = Some(Sheet::Break);
        self.ctx.request_repaint();
    }

    /// Ends the engine's break: the page hands it the settings' power
    /// again, whether or not that changed.
    pub(super) fn wake_engine(&mut self) {
        self.kept = Some(self.settings.write());
        self.sheet = None;
    }

    /// Ends the break in the light sound, playing on if it played.
    pub(super) fn go_on_in_light(&mut self, now_ms: f64) {
        self.set(Settings {
            power: Power::Light,
            ..self.settings.clone()
        });
        self.wake_engine();
        if core::mem::take(&mut self.paused) {
            self.apply(Action::Transport(Input::PlayPause), now_ms);
        }
    }

    /// How long the page spent running and painting the last frame, for
    /// the stats.
    pub fn work(&mut self, ms: f32) {
        self.stats.work(ms);
    }

    /// A press and its sound, as the page timed them: the stats and the
    /// status card read them.
    pub fn press(&mut self, timing: &Timing) {
        self.stats.press(timing);
        if let Some(pressed) = self.stats.pressed() {
            self.note(u32::from(crate::wire::note::PRESS), card::pressed(&pressed));
        }
        if self.sheet == Some(Sheet::Stats) {
            self.ctx.request_repaint();
        }
    }

    /// The page says `text` in the status card's `slot` (one of
    /// [`crate::wire::note`]).
    pub fn note(&mut self, slot: u32, text: String) {
        let shown = self.settings.status || slot == u32::from(crate::wire::note::TOLD);
        if self.notes.set(slot, text) && shown {
            self.ctx.request_repaint();
        }
    }

    /// The page's hidden "Screen reader" button switched a screen
    /// reader's touch through the mirror on or off: kept in the settings.
    pub fn reader(&mut self, on: bool) {
        let settings = Settings {
            reader: on,
            ..self.settings.clone()
        };
        if self.set(settings) {
            self.ctx.request_repaint();
        }
    }

    /// Whether the person asked their system for less motion, from the
    /// host's clock `now_ms`: the dot display holds its lines still and
    /// no ring of light sets out, and what would slide or fade jumps.
    pub fn motion(&mut self, reduced: bool, now_ms: f64) {
        self.less = reduced;
        self.hold(now_ms);
    }

    /// Holds the device still, or lets it move, as the settings and the
    /// system ask at `now_ms`.
    pub(super) fn hold(&mut self, now_ms: f64) {
        let still = self.settings.motion.still(self.less);
        if still == self.still {
            return;
        }
        self.still = still;
        self.messages.hold_still(still, now_ms);
        dress(&self.ctx, &self.looks.all.tokens, still);
        self.ctx.request_repaint();
    }

    /// A transport key from outside the views, such as a media key.
    pub fn transport(&mut self, input: Input) {
        if self.act(vec![Action::Transport(input)], 0.0) {
            self.ctx.request_repaint();
        }
    }

    /// The engine lost its state (a rebuilt processor, a missed message):
    /// queues the whole song as a live load.
    pub fn resync(&mut self) {
        self.views.perform.release();
        self.recording = Recording::default();
        self.link.resync(&mut self.out);
    }

    /// Takes the messages queued for the engine, in order.
    pub fn messages(&mut self) -> Vec<Message> {
        self.out.take()
    }
}
