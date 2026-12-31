//! MIDI receive (B6): which tracks a MIDI note plays.
//!
//! The patch lists a [`Route`] per track MIDI can play: the slot it plays,
//! the channel it claims and, for a track of one sound such as a drum
//! voice, the pitch it plays on every key. The host names the selected
//! track and sets, per input port, whether the port plays notes and its
//! auto channel. A start plays every route that claims its channel; on a
//! channel no route claims, it plays the selected route when the channel is
//! the port's auto channel (any channel when the port is omni). So one
//! keyboard plays whatever is selected, and two keyboards on two claimed
//! channels play two tracks.
//!
//! Each start remembers where it went, and its release and expression
//! follow it there whatever changes in between: the selection, the claims,
//! the port's settings or the graph (a live edit moves them with their
//! module; a module that leaves, or a fresh load, takes them). A note on
//! several routes plays one copy on each ([`NoteId::copy`]), so two tracks
//! on one instrument sound twice and end apart. A route with a fixed pitch
//! ignores pitch bend. An MPE keyboard's fingers are its zone's master
//! channel here, whichever channels they come on.
//!
//! A keyboard's modulation wheel pushes what its track's [`Route::wheel`]
//! names, on the tracks a key of it would play, until it comes to rest. It
//! goes along where the selection, the claims or the graph take those.

use confu_sdk::midi::{MidiIn, MidiInput};
use confu_sdk::{EventKind, Expr, NoteId};

/// MIDI input ports, numbered from 0.
pub const MIDI_INPUTS: usize = 16;

/// Notes MIDI holds on tracks at once, one on three tracks counting three.
/// Past it a start is lost; releases never are.
pub const MIDI_HELD: usize = 512;

/// A track MIDI can play.
#[derive(Clone, Copy, Debug, PartialEq)]
pub struct Route {
    /// The host's name for the track, as [`crate::Engine::select_track`]
    /// gives it.
    pub track: u32,
    /// The slot it plays.
    pub slot: usize,
    /// The channel it claims, 0–15.
    pub channel: Option<u8>,
    /// The pitch it plays on every key, in octaves from C4.
    pub pitch: Option<f32>,
    /// How far above its own pitch a key plays, in octaves; nothing where
    /// the pitch is fixed.
    pub up: f32,
    /// The param the modulation wheel moves, and how much of its range all
    /// the way up.
    pub wheel: Option<(usize, f32)>,
}

/// The auto channel, past the sixteen, of a port whose keyboard gives each
/// finger a channel (MPE).
pub const MPE: u8 = 16;

/// The controller number of the modulation wheel.
const WHEEL: u8 = 1;
/// Params wheels push at once.
const PUSHED: usize = 64;

/// One input port's settings.
#[derive(Clone, Copy, Debug)]
struct Input {
    notes: bool,
    /// `None` is omni.
    auto: Option<u8>,
    /// Whether the host made it one zone.
    mpe: bool,
}

/// Where one start went.
#[derive(Clone, Copy, Debug)]
struct Held {
    /// The note as MIDI in named it.
    from: NoteId,
    slot: usize,
    /// The copy the slot plays.
    id: NoteId,
    pitch: f32,
    fixed: bool,
}

/// Which tracks a key plays.
#[derive(Clone, Copy)]
struct From {
    channel: u8,
    /// Whether a track claims the channel.
    claimed: bool,
    /// The track it plays where none does.
    selected: Option<u32>,
}

impl From {
    fn plays(self, route: &Route) -> bool {
        if self.claimed {
            route.channel == Some(self.channel)
        } else {
            Some(route.track) == self.selected
        }
    }
}

/// The engine's MIDI receive state, kept beside its graph.
pub(crate) struct Receive {
    input: MidiIn,
    targets: Targets,
}

/// What `Receive` knows besides the ports' own state.
struct Targets {
    inputs: [Input; MIDI_INPUTS],
    routes: Vec<Route>,
    selected: Option<u32>,
    held: Vec<Held>,
    /// Where each port's wheel is, and the channel it turned on last.
    wheels: [(u8, f32); MIDI_INPUTS],
    /// The slots and params they push now.
    pushed: Vec<(usize, usize)>,
    /// Whether that may have to change.
    turned: bool,
    lost: u64,
}

impl Receive {
    /// Every port plays notes, omni. Allocates.
    pub(crate) fn new() -> Self {
        Self {
            input: MidiIn::new(MIDI_INPUTS),
            targets: Targets {
                inputs: [Input {
                    notes: true,
                    auto: None,
                    mpe: false,
                }; MIDI_INPUTS],
                routes: Vec::new(),
                selected: None,
                held: Vec::with_capacity(MIDI_HELD),
                wheels: [(0, 0.0); MIDI_INPUTS],
                pushed: Vec::with_capacity(PUSHED),
                turned: false,
                lost: 0,
            },
        }
    }

    /// Reads one channel message from `port` due at `frame`, handing each
    /// note event it plays to `deliver(slot, frame, kind)`, which returns
    /// whether the event was taken.
    pub(crate) fn receive(
        &mut self,
        port: u8,
        frame: u64,
        message: &[u8],
        deliver: &mut impl FnMut(usize, u64, EventKind) -> bool,
    ) {
        let targets = &mut self.targets;
        self.input
            .receive(port, frame, message, &mut |m| targets.note(m, deliver));
    }

    /// Sets whether `port` plays notes and its auto channel (0–15, `None`
    /// omni). Turning a port off ends the notes it holds at `frame`.
    /// Returns false for a port or channel out of range.
    pub(crate) fn set_input(
        &mut self,
        port: u8,
        notes: bool,
        auto: Option<u8>,
        frame: u64,
        deliver: &mut impl FnMut(usize, u64, EventKind) -> bool,
    ) -> bool {
        if usize::from(port) >= MIDI_INPUTS || auto.is_some_and(|c| c > 15) {
            return false;
        }
        if !notes {
            let targets = &mut self.targets;
            self.input
                .release_port(port, frame, &mut |m| targets.note(m, deliver));
        }
        let input = &mut self.targets.inputs[usize::from(port)];
        let mpe = input.mpe && notes;
        *input = Input { notes, auto, mpe };
        self.targets.turned = true;
        true
    }

    /// Makes all of `port` one MPE zone, or undoes that; a zone its device
    /// made by itself stays.
    pub(crate) fn set_mpe(
        &mut self,
        port: u8,
        on: bool,
        frame: u64,
        deliver: &mut impl FnMut(usize, u64, EventKind) -> bool,
    ) {
        let targets = &mut self.targets;
        let Some(input) = targets.inputs.get_mut(usize::from(port)) else {
            return;
        };
        if core::mem::replace(&mut input.mpe, on) != on {
            let members = if on { 15 } else { 0 };
            self.input.set_zone(port, false, members, frame, &mut |m| {
                targets.note(m, deliver);
            });
        }
    }

    /// Sets how far `port`'s pitch wheels bend, in semitones.
    pub(crate) fn set_range(
        &mut self,
        port: u8,
        semitones: u8,
        frame: u64,
        deliver: &mut impl FnMut(usize, u64, EventKind) -> bool,
    ) {
        let targets = &mut self.targets;
        self.input
            .set_range(port, semitones, frame, &mut |m| targets.note(m, deliver));
    }

    /// Has the wheels push what they should now, by `push(slot, param,
    /// offset)`, if that may have changed.
    pub(crate) fn settle(&mut self, push: &mut impl FnMut(usize, usize, f32)) {
        let targets = &mut self.targets;
        if !core::mem::take(&mut targets.turned) {
            return;
        }
        for (slot, param) in targets.pushed.drain(..) {
            push(slot, param, 0.0);
        }
        for port in 0..MIDI_INPUTS {
            let (channel, value) = targets.wheels[port];
            let Some(from) = targets.from(port, channel).filter(|_| value > 0.0) else {
                continue;
            };
            for route in targets.routes.iter().filter(|r| from.plays(r)) {
                let Some((param, amount)) = route.wheel else {
                    continue;
                };
                if targets.pushed.len() < PUSHED {
                    push(route.slot, param, amount * value);
                    targets.pushed.push((route.slot, param));
                }
            }
        }
    }

    /// Names the selected track.
    pub(crate) fn select(&mut self, track: Option<u32>) {
        self.targets.selected = track;
        self.targets.turned = true;
    }

    /// The routes in use; a graph switch swaps in its own.
    pub(crate) fn routes(&mut self) -> &mut Vec<Route> {
        &mut self.targets.routes
    }

    /// Moves each held note to its module's slot in a new graph, given by
    /// `new_for_old`, and what wheels push; those of a module that left go
    /// with it.
    pub(crate) fn remap(&mut self, new_for_old: &[Option<usize>]) {
        self.targets.held.retain_mut(|h| {
            let Some(slot) = new_for_old.get(h.slot).copied().flatten() else {
                return false;
            };
            h.slot = slot;
            true
        });
        self.targets.pushed.retain_mut(|p| {
            let slot = new_for_old.get(p.0).copied().flatten();
            p.0 = slot.unwrap_or(p.0);
            slot.is_some()
        });
        self.targets.turned = true;
    }

    /// Forgets where held notes went, as their voices are gone (a panic).
    /// The ports keep what their keys and pedals hold.
    pub(crate) fn forget(&mut self) {
        self.targets.held.clear();
    }

    /// Starts lost since the engine was created.
    pub(crate) fn lost(&self) -> u64 {
        self.targets.lost
    }
}

impl Targets {
    fn note(
        &mut self,
        message: MidiInput,
        deliver: &mut impl FnMut(usize, u64, EventKind) -> bool,
    ) {
        let (port, channel, frame, kind) = match message {
            MidiInput::Note {
                port,
                channel,
                frame,
                kind,
            } => (port, channel, frame, kind),
            MidiInput::Control {
                port,
                channel,
                controller: WHEEL,
                value,
                ..
            } => {
                if let Some(wheel) = self.wheels.get_mut(usize::from(port)) {
                    *wheel = (channel, value);
                    self.turned = true;
                }
                return;
            }
            // Other controllers wait for learn.
            MidiInput::Control { .. } => return,
        };
        match kind {
            EventKind::NoteOn { .. } => self.start(port, channel, frame, kind, deliver),
            EventKind::NoteOff { id: from, .. } | EventKind::NoteChoke { id: from } => {
                self.held.retain(|h| {
                    if h.from != from {
                        return true;
                    }
                    let end = match kind {
                        EventKind::NoteOff { .. } => EventKind::NoteOff {
                            id: h.id,
                            pitch: h.pitch,
                        },
                        _ => EventKind::NoteChoke { id: h.id },
                    };
                    deliver(h.slot, frame, end);
                    false
                });
            }
            EventKind::NoteExpr {
                id: from,
                expr,
                value,
            } => {
                for h in &self.held {
                    if h.from == from && !(h.fixed && expr == Expr::Pitch) {
                        let kind = EventKind::NoteExpr {
                            id: h.id,
                            expr,
                            value,
                        };
                        deliver(h.slot, frame, kind);
                    }
                }
            }
            _ => {}
        }
    }

    /// What a key of `port` plays on `channel`; `None` where it plays none.
    fn from(&self, port: usize, channel: u8) -> Option<From> {
        let input = self.inputs.get(port).filter(|i| i.notes)?;
        Some(From {
            channel,
            claimed: self.routes.iter().any(|r| r.channel == Some(channel)),
            selected: (self.selected).filter(|_| input.auto.is_none_or(|a| a == channel)),
        })
    }

    fn start(
        &mut self,
        port: u8,
        channel: u8,
        frame: u64,
        kind: EventKind,
        deliver: &mut impl FnMut(usize, u64, EventKind) -> bool,
    ) {
        let EventKind::NoteOn {
            id,
            pitch,
            velocity,
        } = kind
        else {
            return;
        };
        let Some(from) = self.from(usize::from(port), channel) else {
            return;
        };
        let plays = |r: &&Route| from.plays(r);
        let count = self.routes.iter().filter(plays).count();
        if count == 0 {
            return;
        }
        if self.held.len() + count > MIDI_HELD {
            self.lost += 1;
            return;
        }
        for (n, route) in (0..).zip(self.routes.iter().filter(plays)) {
            let held = Held {
                from: id,
                slot: route.slot,
                id: id.copy(n),
                pitch: route.pitch.unwrap_or(pitch + route.up),
                fixed: route.pitch.is_some(),
            };
            let kind = EventKind::NoteOn {
                id: held.id,
                pitch: held.pitch,
                velocity,
            };
            if deliver(held.slot, frame, kind) {
                self.held.push(held);
            } else {
                self.lost += 1;
            }
        }
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    const C4: u8 = 60;

    fn route(track: u32, slot: usize, channel: Option<u8>) -> Route {
        Route {
            track,
            slot,
            channel,
            pitch: None,
            up: 0.0,
            wheel: None,
        }
    }

    /// Plays `messages` (port, bytes), each on a later frame than any
    /// before, and returns what reached the slots.
    fn play(r: &mut Receive, messages: &[(u8, &[u8])]) -> Vec<(usize, EventKind)> {
        static FRAME: core::sync::atomic::AtomicU64 = core::sync::atomic::AtomicU64::new(0);
        let mut out = Vec::new();
        for &(port, bytes) in messages {
            let frame = FRAME.fetch_add(10, core::sync::atomic::Ordering::Relaxed);
            r.receive(port, frame, bytes, &mut |slot, _, kind| {
                out.push((slot, kind));
                true
            });
        }
        out
    }

    fn receive(routes: &[Route]) -> Receive {
        let mut r = Receive::new();
        r.routes().extend_from_slice(routes);
        r
    }

    fn on(slot: usize, id: NoteId, pitch: f32) -> (usize, EventKind) {
        (
            slot,
            EventKind::NoteOn {
                id,
                pitch,
                velocity: 1.0,
            },
        )
    }

    fn off(slot: usize, id: NoteId, pitch: f32) -> (usize, EventKind) {
        (slot, EventKind::NoteOff { id, pitch })
    }

    #[test]
    fn claimed_channels_play_their_tracks_and_the_rest_the_selection() {
        let mut r = receive(&[
            route(10, 1, None),
            route(11, 2, Some(1)),
            route(12, 3, Some(1)),
        ]);
        // Nothing selected: channel 0 plays nothing; channel 1 both claimants.
        let ch1 = NoteId::midi(0, 1, C4);
        assert_eq!(
            play(&mut r, &[(0, &[0x90, C4, 127]), (0, &[0x91, C4, 127])]),
            [on(2, ch1, 0.0), on(3, ch1.copy(1), 0.0)]
        );
        r.select(Some(10));
        let ch0 = NoteId::midi(0, 0, C4 + 12);
        assert_eq!(
            play(&mut r, &[(0, &[0x90, C4 + 12, 127])]),
            [on(1, ch0, 1.0)]
        );
        // A claimed track selected still answers unclaimed channels.
        r.select(Some(11));
        let ch5 = NoteId::midi(3, 5, C4);
        assert_eq!(play(&mut r, &[(3, &[0x95, C4, 127])]), [on(2, ch5, 0.0)]);
        // A selection naming no route plays nothing.
        r.select(Some(99));
        assert_eq!(play(&mut r, &[(0, &[0x92, C4, 127])]), []);
    }

    #[test]
    fn the_auto_channel_limits_what_the_selection_hears() {
        let mut r = receive(&[route(7, 4, None), route(8, 5, Some(2))]);
        r.select(Some(7));
        assert!(r.set_input(1, true, Some(3), 0, &mut |_, _, _| true));
        let played = play(
            &mut r,
            &[
                (1, &[0x90, C4, 127]),
                (1, &[0x93, C4, 127]),
                (0, &[0x90, C4, 127]),
                (1, &[0x92, C4, 127]),
            ],
        );
        assert_eq!(
            played,
            [
                on(4, NoteId::midi(1, 3, C4), 0.0),
                on(4, NoteId::midi(0, 0, C4), 0.0),
                // Claims ignore the auto channel.
                on(5, NoteId::midi(1, 2, C4), 0.0),
            ]
        );
        assert!(!r.set_input(MIDI_INPUTS as u8, true, None, 0, &mut |_, _, _| true));
        assert!(!r.set_input(0, true, Some(16), 0, &mut |_, _, _| true));
    }

    #[test]
    fn releases_and_expression_follow_the_start() {
        let mut r = receive(&[route(1, 0, None), route(2, 6, None)]);
        r.select(Some(1));
        let id = NoteId::midi(0, 0, C4);
        assert_eq!(play(&mut r, &[(0, &[0x90, C4, 127])]), [on(0, id, 0.0)]);
        r.select(Some(2));
        let bend = EventKind::NoteExpr {
            id,
            expr: Expr::Pitch,
            value: 2.0 / 12.0,
        };
        assert_eq!(
            play(&mut r, &[(0, &[0xE0, 0x7F, 0x7F]), (0, &[0x80, C4, 0])]),
            [(0, bend), off(0, id, 0.0)]
        );
        // Released: nothing is left to follow.
        assert_eq!(play(&mut r, &[(0, &[0xE0, 0, 0x40])]), []);
    }

    #[test]
    fn a_fixed_pitch_plays_on_every_key_and_ignores_bend() {
        let drum = Route {
            pitch: Some(2.0 / 12.0),
            ..route(3, 2, Some(9))
        };
        let mut r = receive(&[drum, route(4, 2, Some(9))]);
        let (a, b) = (NoteId::midi(0, 9, 36), NoteId::midi(0, 9, 50));
        let played = play(
            &mut r,
            &[
                (0, &[0x99, 36, 127]),
                (0, &[0x99, 50, 127]),
                (0, &[0xE9, 0, 0]),
                (0, &[0x89, 36, 0]),
            ],
        );
        let bent = |id| {
            (
                2,
                EventKind::NoteExpr {
                    id,
                    expr: Expr::Pitch,
                    value: -2.0 / 12.0,
                },
            )
        };
        let (key36, key50) = (-2.0, (50.0 - 60.0) / 12.0);
        assert_eq!(
            played,
            [
                on(2, a, 2.0 / 12.0),
                on(2, a.copy(1), key36),
                on(2, b, 2.0 / 12.0),
                on(2, b.copy(1), key50),
                bent(a.copy(1)),
                bent(b.copy(1)),
                off(2, a, 2.0 / 12.0),
                off(2, a.copy(1), key36),
            ]
        );
    }

    #[test]
    fn a_port_turned_off_ends_its_notes_and_plays_no_more() {
        let mut r = receive(&[route(1, 0, None)]);
        r.select(Some(1));
        let id = NoteId::midi(2, 0, C4);
        assert_eq!(play(&mut r, &[(2, &[0x90, C4, 127])]), [on(0, id, 0.0)]);
        let mut out = vec![];
        assert!(r.set_input(2, false, None, 9, &mut |slot, _, kind| {
            out.push((slot, kind));
            true
        }));
        assert_eq!(out, [off(0, id, 0.0)]);
        assert_eq!(
            play(&mut r, &[(2, &[0x90, C4, 127]), (2, &[0x80, C4, 0])]),
            []
        );
        assert!(r.set_input(2, true, None, 0, &mut |_, _, _| true));
        assert_eq!(play(&mut r, &[(2, &[0x90, C4, 127])]), [on(0, id, 0.0)]);
    }

    #[test]
    fn held_notes_follow_their_module_or_leave_with_it() {
        let mut r = receive(&[route(1, 0, None), route(2, 1, None), route(3, 2, None)]);
        for (track, key) in [(1, C4), (2, C4 + 1), (3, C4 + 2)] {
            r.select(Some(track));
            play(&mut r, &[(0, &[0x90, key, 127])]);
        }
        r.remap(&[Some(5), None, Some(0)]);
        let ends = play(
            &mut r,
            &[
                (0, &[0x80, C4, 0]),
                (0, &[0x80, C4 + 1, 0]),
                (0, &[0x80, C4 + 2, 0]),
            ],
        );
        let id = |key| NoteId::midi(0, 0, key);
        assert_eq!(ends, [off(5, id(C4), 0.0), off(0, id(C4 + 2), 2.0 / 12.0)]);

        play(&mut r, &[(0, &[0x90, C4, 127])]);
        r.forget();
        assert_eq!(play(&mut r, &[(0, &[0x80, C4, 0])]), []);
    }

    #[test]
    fn a_full_store_loses_starts_never_releases() {
        let routes: Vec<_> = (0..4).map(|t| route(t, t as usize, Some(0))).collect();
        let mut r = receive(&routes);
        // 128 keys on four routes fill the store; the last start is lost.
        let starts: Vec<_> = (0..128).map(|key| [0x90, key, 127]).collect();
        let messages: Vec<(u8, &[u8])> = starts.iter().map(|m| (0, &m[..])).collect();
        assert_eq!(play(&mut r, &messages).len(), MIDI_HELD);
        assert_eq!(r.lost(), 0);
        assert_eq!(play(&mut r, &[(1, &[0x90, C4, 127])]), []);
        assert_eq!(r.lost(), 1);
        // A start the engine refuses is lost too, and nothing is held.
        let mut r = receive(&routes[..1]);
        r.receive(0, 0, &[0x90, C4, 127], &mut |_, _, _| false);
        assert_eq!(r.lost(), 1);
        assert_eq!(play(&mut r, &[(0, &[0x80, C4, 0])]), []);
        // All notes off ends every one of the full store's notes.
        let mut r = receive(&routes);
        play(&mut r, &messages);
        assert_eq!(play(&mut r, &[(0, &[0xB0, 123, 0])]).len(), MIDI_HELD);
    }

    #[test]
    fn a_route_moves_its_keys_up() {
        let mut r = receive(&[Route {
            up: 2.0,
            ..route(0, 4, None)
        }]);
        r.targets.selected = Some(0);
        let played = play(&mut r, &[(0, &[0x90, C4 + 12, 127])]);
        assert!(
            matches!(played[..], [(4, EventKind::NoteOn { pitch, .. })] if pitch == 3.0),
            "{played:?}"
        );
    }

    /// Half a turn moves a param half as far, and the wheels push no more
    /// params than their list holds, so it never grows while sound plays.
    #[test]
    fn a_wheel_pushes_by_how_far_it_is_turned_and_no_more_than_fits() {
        let one_more = PUSHED as u32 + 1;
        let routes: Vec<_> = (0..one_more)
            .map(|t| Route {
                wheel: Some((3, 0.5)),
                ..route(t, t as usize, Some(0))
            })
            .collect();
        let mut r = receive(&routes);
        let mut pushed = Vec::new();
        play(&mut r, &[(0, &[0xB0, WHEEL, 127])]);
        r.settle(&mut |slot, param, by| pushed.push((slot, param, by)));
        let all: Vec<_> = (0..PUSHED).map(|slot| (slot, 3, 0.5)).collect();
        assert_eq!(pushed, all);

        pushed.clear();
        play(&mut r, &[(0, &[0xB0, WHEEL, 64])]);
        r.settle(&mut |slot, param, by| pushed.push((slot, param, by)));
        let (back, now) = pushed.split_at(PUSHED);
        assert!(back.iter().all(|&(_, _, by)| by == 0.0));
        let half: Vec<_> = (0..PUSHED).map(|slot| (slot, 3, 0.25)).collect();
        assert_eq!(now, half);
    }
}
