//! What Play, Stop and Record do (C8), as one pure state machine. The host
//! feeds in presses and the engine's clock; each transition answers with
//! what the engine must do. Nothing here is ever saved.
//!
//! Time is the engine's: a tape stop ends on an engine frame, not a host
//! timer, so a busy page cannot stretch it.

use alloc::vec::Vec;
/// Seconds after the tape has run down before the transport stops under
/// it, so the engine's own run-down always finishes first.
pub const TAPE_SLACK: f64 = 0.06;
/// Seconds the stopped tape stays engaged, so the instruments' short tails
/// die under it instead of returning at speed.
pub const TAPE_HOLD: f64 = 0.4;

/// Where the transport is.
#[derive(Clone, Copy, Debug, PartialEq)]
pub enum State {
    /// Stopped, paused or at the start; tails may ring.
    Stopped,
    /// The click counts in; the engine starts playback on the bar line.
    CountingIn,
    /// Playing.
    Playing,
    /// The tape is running down; the transport stops under it at `end`.
    TapeStopping {
        /// The pedal whose tape runs down.
        block: u32,
        /// Engine frame at which the transport stops.
        end: u64,
    },
    /// Stopped with the tape still engaged until `until`.
    TapeHeld {
        /// The pedal holding the tape.
        block: u32,
        /// Engine frame at which the tape lets go.
        until: u64,
    },
}

/// A tape stop: Stop runs the tape of this pedal down over `beats`.
#[derive(Clone, Copy, Debug, PartialEq)]
pub struct Tape {
    /// The pedal (a punch block, usually on the master).
    pub block: u32,
    /// How long the tape takes to stop.
    pub beats: f64,
}

/// What the engine reported about its clock.
#[derive(Clone, Copy, Debug, PartialEq)]
pub struct Clock {
    /// Frames rendered since the engine started.
    pub frame: u64,
    /// Frames per second.
    pub rate: f64,
    /// Tempo in BPM.
    pub tempo: f64,
    /// Whether the transport is playing (false during a count-in).
    pub playing: bool,
}

/// A press, or a report from the engine.
#[derive(Clone, Copy, Debug, PartialEq)]
pub enum Input {
    /// Play, or pause where it is.
    PlayPause,
    /// Stop and return to the start; when already stopped, silence.
    Stop,
    /// Playing: Stop. Stopped: play from the start.
    Restart,
    /// Arm or disarm recording.
    Arm(bool),
    /// Gear the song follows started or stopped the engine.
    Led(bool),
    /// The engine's clock. Send it every display frame, stopped or not:
    /// the end of a tape stop and of its hold wait for it.
    Clock(Clock),
}

/// What the engine must do, in order.
#[derive(Clone, Copy, Debug, PartialEq)]
pub enum Effect {
    /// Start playback where the playhead is.
    Play,
    /// Click `bars` bars of the signature at the playhead, then start.
    CountIn {
        /// How many, at least one.
        bars: u16,
    },
    /// Stop playback where it is and release every note; tails ring.
    Stop,
    /// Move the playhead to the start.
    Rewind,
    /// Cut all sound at once: held notes, latches and tails.
    Silence,
    /// Run this pedal's tape down over `beats`.
    TapeStop {
        /// The pedal.
        block: u32,
        /// Run-down length.
        beats: f64,
    },
    /// Let this pedal's tape go.
    TapeRelease {
        /// The pedal.
        block: u32,
    },
}

/// The transport and record state machine.
#[derive(Clone, Debug, PartialEq)]
pub struct Transport {
    state: State,
    armed: bool,
    /// The tape stop Stop uses, from the person's settings; `None` stops at
    /// once.
    tape: Option<Tape>,
    /// Bars counted in before a recording, from the person's settings.
    count_in: u16,
    /// The newest clock report.
    clock: Option<Clock>,
}

impl Default for Transport {
    fn default() -> Self {
        Self::new()
    }
}

impl Transport {
    /// Stopped and disarmed, with no tape stop and one bar to count in.
    pub const fn new() -> Self {
        Self {
            state: State::Stopped,
            armed: false,
            tape: None,
            count_in: 1,
            clock: None,
        }
    }

    /// Where the transport is.
    pub fn state(&self) -> State {
        self.state
    }

    /// Whether recording is armed.
    pub fn armed(&self) -> bool {
        self.armed
    }

    /// Whether played notes are being recorded: armed while playing.
    pub fn recording(&self) -> bool {
        self.armed && self.state == State::Playing
    }

    /// Sets the tape stop Stop uses; takes effect on the next Stop.
    pub fn set_tape(&mut self, tape: Option<Tape>) {
        self.tape = tape.filter(|t| t.beats > 0.0);
    }

    /// Sets how many bars count in a recording, 0 for none; takes effect on
    /// the next start.
    pub fn set_count_in(&mut self, bars: u16) {
        self.count_in = bars;
    }

    /// Applies `input` and returns what the engine must do.
    pub fn step(&mut self, input: Input) -> Vec<Effect> {
        let mut out = Vec::new();
        match (self.state, input) {
            (State::Playing | State::CountingIn, Input::PlayPause) => {
                out.push(Effect::Stop);
                self.state = State::Stopped;
            }
            (_, Input::PlayPause) => {
                self.let_go(&mut out);
                self.start(&mut out);
            }
            (State::Playing, Input::Stop | Input::Restart) => match (self.tape, self.clock) {
                (Some(tape), Some(clock)) => {
                    let seconds = tape.beats * 60.0 / clock.tempo + TAPE_SLACK;
                    out.push(Effect::TapeStop {
                        block: tape.block,
                        beats: tape.beats,
                    });
                    self.state = State::TapeStopping {
                        block: tape.block,
                        end: clock.frame.saturating_add(frames(seconds, clock.rate)),
                    };
                }
                _ => self.halt(&mut out),
            },
            (State::CountingIn, Input::Stop | Input::Restart) => self.halt(&mut out),
            (State::Stopped, Input::Stop) => out.extend([Effect::Silence, Effect::Rewind]),
            (_, Input::Stop) => {
                self.let_go(&mut out);
                out.push(Effect::Silence);
            }
            (state, Input::Restart) => {
                self.let_go(&mut out);
                if state == State::Stopped {
                    out.push(Effect::Rewind);
                }
                self.start(&mut out);
            }
            (_, Input::Arm(on)) => self.armed = on,
            (state, Input::Led(playing)) => {
                // The engine went ahead: only a tape is left to let go.
                if let State::TapeStopping { block, .. } | State::TapeHeld { block, .. } = state {
                    out.push(Effect::TapeRelease { block });
                }
                self.state = if playing {
                    State::Playing
                } else {
                    State::Stopped
                };
            }
            (state, Input::Clock(clock)) => {
                self.clock = Some(clock);
                match state {
                    State::CountingIn if clock.playing => self.state = State::Playing,
                    State::TapeStopping { block, end } if clock.frame >= end => {
                        out.extend([Effect::Stop, Effect::Rewind]);
                        self.state = State::TapeHeld {
                            block,
                            until: clock.frame.saturating_add(frames(TAPE_HOLD, clock.rate)),
                        };
                    }
                    State::TapeHeld { until, .. } if clock.frame >= until => self.let_go(&mut out),
                    _ => {}
                }
            }
        }
        out
    }

    /// Starts playback where the playhead is: after the count-in when armed.
    fn start(&mut self, out: &mut Vec<Effect>) {
        if self.armed && self.count_in > 0 {
            out.push(Effect::CountIn {
                bars: self.count_in,
            });
            self.state = State::CountingIn;
        } else {
            out.push(Effect::Play);
            self.state = State::Playing;
        }
    }

    /// Stops at once and returns to the start; tails ring.
    fn halt(&mut self, out: &mut Vec<Effect>) {
        out.extend([Effect::Stop, Effect::Rewind]);
        self.state = State::Stopped;
    }

    /// Ends a tape stop early: the transport stops at the start, then the
    /// tape lets go.
    fn let_go(&mut self, out: &mut Vec<Effect>) {
        match self.state {
            State::TapeStopping { block, .. } => {
                out.extend([Effect::Stop, Effect::Rewind, Effect::TapeRelease { block }]);
            }
            State::TapeHeld { block, .. } => out.push(Effect::TapeRelease { block }),
            _ => {}
        }
        self.state = State::Stopped;
    }
}

/// `seconds` at `rate`, in whole frames, rounded up so a deadline is never
/// early. Casts saturate: a nonsense clock gives 0 or the end of time.
fn frames(seconds: f64, rate: f64) -> u64 {
    let n = seconds * rate;
    let whole = n as u64;
    if (whole as f64) < n {
        whole.saturating_add(1)
    } else {
        whole
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    const TAPE: Tape = Tape {
        block: 9,
        beats: 2.0,
    };
    const RATE: f64 = 48_000.0;
    /// 2 beats at 120 BPM plus the slack, in frames.
    const RUN_DOWN: u64 = 50_880;
    /// The hold, in frames.
    const HOLD: u64 = 19_200;

    fn clock(frame: u64, playing: bool) -> Clock {
        Clock {
            frame,
            rate: RATE,
            tempo: 120.0,
            playing,
        }
    }

    fn at(state: State, armed: bool) -> Transport {
        Transport {
            state,
            armed,
            tape: Some(TAPE),
            count_in: 1,
            clock: Some(clock(0, state == State::Playing)),
        }
    }

    /// C8: every state's answer to every press, as a table.
    #[test]
    fn pattern_c8_the_transport_follows_its_table() {
        use Effect as E;
        use Input as I;
        use State::*;
        let stopping = TapeStopping {
            block: 9,
            end: RUN_DOWN,
        };
        let held = TapeHeld {
            block: 9,
            until: RUN_DOWN + HOLD,
        };
        let release = E::TapeRelease { block: 9 };
        #[rustfmt::skip]
        let table: &[(State, bool, Input, State, &[Effect])] = &[
            (Stopped, false, I::PlayPause, Playing, &[E::Play]),
            (Stopped, true, I::PlayPause, CountingIn, &[E::CountIn { bars: 1 }]),
            (Stopped, false, I::Stop, Stopped, &[E::Silence, E::Rewind]),
            (Stopped, false, I::Restart, Playing, &[E::Rewind, E::Play]),
            (Stopped, true, I::Restart, CountingIn, &[E::Rewind, E::CountIn { bars: 1 }]),
            (Stopped, false, I::Clock(clock(10, false)), Stopped, &[]),
            (CountingIn, true, I::PlayPause, Stopped, &[E::Stop]),
            (CountingIn, true, I::Stop, Stopped, &[E::Stop, E::Rewind]),
            (CountingIn, true, I::Restart, Stopped, &[E::Stop, E::Rewind]),
            (CountingIn, true, I::Clock(clock(10, false)), CountingIn, &[]),
            (CountingIn, true, I::Clock(clock(10, true)), Playing, &[]),
            (Playing, false, I::PlayPause, Stopped, &[E::Stop]),
            (Playing, false, I::Stop, stopping, &[E::TapeStop { block: 9, beats: 2.0 }]),
            (Playing, false, I::Restart, stopping, &[E::TapeStop { block: 9, beats: 2.0 }]),
            (Playing, false, I::Clock(clock(10, true)), Playing, &[]),
            (stopping, false, I::Clock(clock(RUN_DOWN - 1, true)), stopping, &[]),
            (stopping, false, I::Clock(clock(RUN_DOWN, true)), held, &[E::Stop, E::Rewind]),
            (stopping, false, I::PlayPause, Playing, &[E::Stop, E::Rewind, release, E::Play]),
            (stopping, true, I::PlayPause, CountingIn, &[E::Stop, E::Rewind, release, E::CountIn { bars: 1 }]),
            (stopping, false, I::Stop, Stopped, &[E::Stop, E::Rewind, release, E::Silence]),
            (stopping, false, I::Restart, Playing, &[E::Stop, E::Rewind, release, E::Play]),
            (held, false, I::Clock(clock(RUN_DOWN + HOLD - 1, false)), held, &[]),
            (held, false, I::Clock(clock(RUN_DOWN + HOLD, false)), Stopped, &[release]),
            (held, false, I::PlayPause, Playing, &[release, E::Play]),
            (held, false, I::Stop, Stopped, &[release, E::Silence]),
            (held, false, I::Restart, Playing, &[release, E::Play]),
        ];
        for &(from, armed, input, to, effects) in table {
            let mut t = at(from, armed);
            assert_eq!(t.step(input), effects, "{from:?} {input:?}");
            assert_eq!(t.state(), to, "{from:?} {input:?}");
        }
        for state in [Stopped, CountingIn, Playing, stopping, held] {
            for on in [false, true] {
                let mut t = at(state, !on);
                assert_eq!(t.step(I::Arm(on)), []);
                assert_eq!((t.state(), t.armed()), (state, on));
            }
        }
    }

    #[test]
    fn without_a_tape_stop_stop_is_immediate() {
        for tape in [
            None,
            Some(Tape {
                block: 9,
                beats: 0.0,
            }),
        ] {
            let mut t = at(State::Playing, false);
            t.set_tape(tape);
            assert_eq!(t.step(Input::Stop), [Effect::Stop, Effect::Rewind]);
            assert_eq!(t.state(), State::Stopped);
        }
    }

    #[test]
    fn recording_is_armed_while_playing() {
        let mut t = Transport::new();
        t.step(Input::Arm(true));
        assert!(!t.recording());
        t.step(Input::PlayPause);
        assert!(!t.recording(), "not during the count-in");
        t.step(Input::Clock(clock(1, true)));
        assert!(t.recording());
        t.step(Input::Arm(false));
        assert!(!t.recording());
        t.step(Input::Arm(true));
        assert!(t.recording(), "arming while playing records at once");
        t.step(Input::PlayPause);
        assert!(!t.recording() && t.armed());
    }

    /// The person's own count-in: two bars, or none, which records from
    /// the press.
    #[test]
    fn settings_metronome_sets_the_count_in() {
        let mut t = at(State::Stopped, true);
        t.set_count_in(2);
        assert_eq!(t.step(Input::PlayPause), [Effect::CountIn { bars: 2 }]);
        let mut t = at(State::Stopped, true);
        t.set_count_in(0);
        assert_eq!(t.step(Input::PlayPause), [Effect::Play]);
        assert!(t.recording());
    }

    /// The engine as the effects drive it: what it plays and whether a tape
    /// is engaged, with a count-in that ends at the next report.
    #[derive(Default)]
    struct Engine {
        frame: u64,
        playing: bool,
        counting: bool,
        tape: Option<u32>,
    }

    impl Engine {
        fn run(&mut self, effects: &[Effect]) {
            for effect in effects {
                match *effect {
                    Effect::Play => (self.playing, self.counting) = (true, false),
                    Effect::CountIn { .. } => {
                        assert!(!self.playing, "a count-in while playing is ignored");
                        self.counting = true;
                    }
                    Effect::Stop => (self.playing, self.counting) = (false, false),
                    Effect::Rewind | Effect::Silence => {}
                    Effect::TapeStop { block, .. } => {
                        assert!(self.playing && self.tape.is_none());
                        self.tape = Some(block);
                    }
                    Effect::TapeRelease { block } => {
                        assert_eq!(self.tape.take(), Some(block));
                    }
                }
            }
        }

        /// Gear starts or stops the engine before the machine hears of it.
        fn led(&mut self, playing: bool) -> Input {
            (self.playing, self.counting) = (playing, false);
            Input::Led(playing)
        }

        fn report(&mut self, frames: u64) -> Input {
            self.frame += frames;
            if self.counting {
                (self.playing, self.counting) = (true, false);
            }
            Input::Clock(clock(self.frame, self.playing))
        }
    }

    fn agrees(t: &Transport, e: &Engine) {
        let engaged = matches!(
            t.state(),
            State::TapeStopping { .. } | State::TapeHeld { .. }
        );
        assert_eq!(engaged, e.tape.is_some());
        match t.state() {
            State::Stopped | State::TapeHeld { .. } => assert!(!e.playing && !e.counting),
            State::CountingIn => assert!(e.counting && !e.playing),
            State::Playing | State::TapeStopping { .. } => assert!(e.playing),
        }
        assert_eq!(t.recording(), t.armed() && t.state() == State::Playing);
    }

    /// Every sequence of six presses and reports keeps the machine and the
    /// engine in step, and the tape is always let go once time moves on.
    #[test]
    fn pattern_c8_every_path_keeps_the_engine_in_step() {
        const INPUTS: usize = 9;
        const DEPTH: u32 = 6;
        for path in 0..INPUTS.pow(DEPTH) {
            let mut t = Transport::new();
            t.set_tape(Some(TAPE));
            let mut e = Engine::default();
            let mut code = path;
            for _ in 0..DEPTH {
                let input = match code % INPUTS {
                    0 => Input::PlayPause,
                    1 => Input::Stop,
                    2 => Input::Restart,
                    3 => Input::Arm(true),
                    4 => Input::Arm(false),
                    5 => e.report(1_000),
                    6 => e.led(true),
                    7 => e.led(false),
                    _ => e.report(RUN_DOWN),
                };
                code /= INPUTS;
                e.run(&t.step(input));
                agrees(&t, &e);
            }
            for _ in 0..3 {
                let input = e.report(RUN_DOWN);
                e.run(&t.step(input));
                agrees(&t, &e);
            }
            assert!(e.tape.is_none(), "path {path} left the tape engaged");
            assert!(matches!(t.state(), State::Stopped | State::Playing));
        }
    }

    #[test]
    fn deadlines_round_up_and_saturate() {
        assert_eq!(frames(1.0, 48_000.0), 48_000);
        assert_eq!(frames(1.0 / 48_000.0 * 1.5, 48_000.0), 2);
        assert_eq!(frames(f64::NAN, 48_000.0), 0);
        assert_eq!(frames(f64::INFINITY, 48_000.0), u64::MAX);
        let mut t = at(State::Playing, false);
        t.clock = Some(Clock {
            frame: u64::MAX - 1,
            ..clock(0, true)
        });
        t.step(Input::Stop);
        assert_eq!(
            t.state(),
            State::TapeStopping {
                block: 9,
                end: u64::MAX
            }
        );
    }
}
