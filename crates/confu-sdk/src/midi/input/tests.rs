use super::*;

mod mpe;
use crate::midi::{key, velocity};
use std::vec::Vec;

/// A map and the frame its last message came on.
struct Rig {
    m: MidiIn,
    frame: u64,
}

impl Rig {
    fn new(ports: usize) -> Self {
        Self {
            m: MidiIn::new(ports),
            frame: 0,
        }
    }

    /// Sends `message` on the next frame.
    fn send(&mut self, port: u8, message: &[u8]) -> Vec<MidiInput> {
        self.at(self.frame + 1, port, message)
    }

    fn at(&mut self, frame: u64, port: u8, message: &[u8]) -> Vec<MidiInput> {
        self.frame = frame;
        let mut out = Vec::new();
        self.m.receive(port, frame, message, &mut |i| out.push(i));
        out
    }

    fn release_port(&mut self, port: u8) -> Vec<MidiInput> {
        self.frame += 1;
        let mut out = Vec::new();
        self.m.release_port(port, self.frame, &mut |i| out.push(i));
        out
    }
}

fn kinds(inputs: &[MidiInput]) -> Vec<EventKind> {
    timed(inputs).into_iter().map(|(_, k)| k).collect()
}

fn timed(inputs: &[MidiInput]) -> Vec<(u64, EventKind)> {
    inputs
        .iter()
        .map(|i| match *i {
            MidiInput::Note { frame, kind, .. } => (frame, kind),
            MidiInput::Control { .. } => panic!("a controller: {i:?}"),
        })
        .collect()
}

fn id(key: u8) -> NoteId {
    NoteId::midi(0, 0, key)
}

fn on(key: u8, velocity: f32) -> EventKind {
    EventKind::NoteOn {
        id: id(key),
        pitch: pitch(key),
        velocity,
    }
}

fn off(key: u8) -> EventKind {
    EventKind::NoteOff {
        id: id(key),
        pitch: pitch(key),
    }
}

fn choke(key: u8) -> EventKind {
    EventKind::NoteChoke { id: id(key) }
}

fn expr(key: u8, expr: Expr, value: f32) -> EventKind {
    EventKind::NoteExpr {
        id: id(key),
        expr,
        value,
    }
}

#[test]
fn values_keep_their_lowest_centre_and_highest() {
    assert_eq!((unit7(0), unit7(64), unit7(127)), (0.0, 0.5, 1.0));
    assert_eq!(unit7(1), 1.0 / 128.0);
    assert_eq!(
        (bipolar14(0), bipolar14(8192), bipolar14(16383)),
        (-1.0, 0.0, 1.0)
    );
    assert!((0..127).all(|v| unit7(v) < unit7(v + 1)));
    assert!((0..16383).all(|v| bipolar14(v) < bipolar14(v + 1)));
}

#[test]
fn a_key_and_velocity_come_back_out_unchanged() {
    for k in 0..128 {
        assert_eq!(key(pitch(k)), k);
    }
    for v in 1..128 {
        assert_eq!(velocity(unit7(v)), v);
    }
}

#[test]
fn notes_start_and_end_on_their_frame_with_both_kinds_of_off() {
    let mut r = Rig::new(1);
    assert_eq!(timed(&r.at(7, 0, &[0x90, 60, 127])), [(7, on(60, 1.0))]);
    assert_eq!(timed(&r.at(9, 0, &[0x90, 60, 0])), [(9, off(60))]);
    r.send(0, &[0x90, 62, 64]);
    assert_eq!(kinds(&r.send(0, &[0x80, 62, 40])), [off(62)]);
    // A release for a key nobody holds is nothing.
    assert!(r.send(0, &[0x80, 62, 40]).is_empty());
    assert_eq!(r.m.sounding(0, 0), 0);
}

#[test]
fn a_note_lasts_at_least_one_frame() {
    let mut r = Rig::new(1);
    r.at(5, 0, &[0x90, 60, 100]);
    assert!(r.at(5, 0, &[0x90, 60, 127]).is_empty(), "a second start");
    assert_eq!(timed(&r.at(5, 0, &[0x80, 60, 0])), [(6, off(60))]);
    // Struck again on that next frame, it starts after the end.
    assert_eq!(timed(&r.at(6, 0, &[0x90, 60, 64])), [(6, on(60, 0.5))]);
    // A key that started before ends where asked.
    r.at(7, 0, &[0x90, 62, 100]);
    assert_eq!(timed(&r.at(7, 0, &[0x80, 60, 0])), [(7, off(60))]);
    // So do ends from the pedal, a choke and a lost port.
    r.at(8, 0, &[0x90, 64, 100]);
    r.at(8, 0, &[0xB0, 64, 127]);
    r.at(8, 0, &[0x80, 64, 0]);
    assert_eq!(timed(&r.at(8, 0, &[0xB0, 64, 0])), [(9, off(64))]);
    r.at(9, 0, &[0x90, 65, 100]);
    assert_eq!(
        timed(&r.at(9, 0, &[0xB0, 120, 0])),
        [(9, choke(62)), (10, choke(65))]
    );
    r.at(10, 0, &[0x90, 67, 100]);
    r.frame = 9;
    assert_eq!(timed(&r.release_port(0)), [(11, off(67))]);
}

#[test]
fn ports_and_channels_keep_their_notes_apart() {
    let mut r = Rig::new(2);
    let mut started = Vec::new();
    for (port, status) in [(0, 0x90), (0, 0x93), (1, 0x90)] {
        match r.send(port, &[status, 60, 100])[..] {
            [
                MidiInput::Note {
                    port,
                    channel,
                    kind: EventKind::NoteOn { id, .. },
                    ..
                },
            ] => started.push((port, channel, id)),
            ref other => panic!("{other:?}"),
        }
    }
    assert_eq!(
        started,
        [
            (0, 0, NoteId::midi(0, 0, 60)),
            (0, 3, NoteId::midi(0, 3, 60)),
            (1, 0, NoteId::midi(1, 0, 60))
        ]
    );
    // All-notes-off on one channel leaves the others sounding.
    assert_eq!(r.send(0, &[0xB3, 123, 0]).len(), 1);
    assert_eq!(
        (r.m.sounding(0, 0), r.m.sounding(0, 3), r.m.sounding(1, 0)),
        (1, 0, 1)
    );
    // A port beyond the ones made is ignored.
    assert!(r.send(2, &[0x90, 60, 100]).is_empty());
}

#[test]
fn a_second_start_on_a_sounding_key_ends_the_first() {
    let mut r = Rig::new(1);
    r.send(0, &[0x90, 60, 64]);
    assert_eq!(
        timed(&r.at(4, 0, &[0x90, 60, 127])),
        [(4, off(60)), (4, on(60, 1.0))]
    );
    assert_eq!(kinds(&r.send(0, &[0x80, 60, 0])), [off(60)]);
    assert!(r.send(0, &[0x80, 60, 0]).is_empty());
}

#[test]
fn the_pedal_keeps_released_notes_until_it_lifts() {
    let mut r = Rig::new(1);
    r.send(0, &[0x90, 64, 100]);
    r.send(0, &[0x90, 60, 100]);
    assert!(r.send(0, &[0xB0, 64, 64]).is_empty(), "64 is down");
    assert!(r.send(0, &[0x80, 64, 0]).is_empty());
    // All-notes-off waits for the pedal too.
    assert!(r.send(0, &[0xB0, 123, 0]).is_empty());
    assert_eq!(r.m.sounding(0, 0), 2);
    // A kept key struck again restarts, and is held, not kept.
    assert_eq!(kinds(&r.send(0, &[0x90, 60, 127])), [off(60), on(60, 1.0)]);
    assert!(r.send(0, &[0xB0, 64, 100]).is_empty(), "still down");
    assert_eq!(kinds(&r.send(0, &[0xB0, 64, 63])), [off(64)]);
    assert_eq!(r.m.sounding(0, 0), 1);
    assert_eq!(kinds(&r.send(0, &[0x80, 60, 0])), [off(60)]);
}

#[test]
fn the_mode_messages_also_release_every_held_note() {
    for mode in 123..=127 {
        let mut r = Rig::new(1);
        r.send(0, &[0x90, 67, 100]);
        r.send(0, &[0x90, 60, 100]);
        let out = r.send(0, &[0xB0, mode, 0]);
        assert_eq!(kinds(&out), [off(60), off(67)], "{mode}");
        assert_eq!(r.m.sounding(0, 0), 0);
    }
}

#[test]
fn all_sound_off_chokes_held_and_kept_notes_alike() {
    let mut r = Rig::new(1);
    r.send(0, &[0x90, 60, 100]);
    r.send(0, &[0xB0, 64, 127]);
    r.send(0, &[0x80, 60, 0]);
    r.send(0, &[0x90, 62, 100]);
    assert_eq!(kinds(&r.send(0, &[0xB0, 120, 0])), [choke(60), choke(62)]);
    assert_eq!(r.m.sounding(0, 0), 0);
    assert!(r.send(0, &[0x80, 62, 0]).is_empty());
}

#[test]
fn bend_reaches_every_sounding_note_and_each_new_one() {
    let mut r = Rig::new(1);
    r.send(0, &[0x90, 60, 100]);
    r.send(0, &[0xB0, 64, 127]);
    r.send(0, &[0x80, 60, 0]);
    r.send(0, &[0x90, 62, 100]);
    // Full up, at the default range of two semitones.
    let up = 2.0 / 12.0;
    assert_eq!(
        kinds(&r.send(0, &[0xE0, 0x7F, 0x7F])),
        [expr(60, Expr::Pitch, up), expr(62, Expr::Pitch, up)]
    );
    assert_eq!(
        kinds(&r.send(0, &[0x90, 64, 64])),
        [on(64, 0.5), expr(64, Expr::Pitch, up)]
    );
    // Back to the centre: every note hears it; a new one hears nothing.
    assert_eq!(r.send(0, &[0xE0, 0x00, 0x40]).len(), 3);
    assert_eq!(kinds(&r.send(0, &[0x90, 65, 64])), [on(65, 0.5)]);
}

#[test]
fn the_bend_range_follows_registered_parameter_zero_only() {
    let mut r = Rig::new(1);
    r.send(0, &[0x90, 60, 100]);
    r.send(0, &[0xE0, 0x00, 0x00]);
    let range = |r: &mut Rig, message: &[u8]| -> Option<f32> {
        match r.send(0, message)[..] {
            [] => None,
            [
                MidiInput::Note {
                    kind: EventKind::NoteExpr { value, .. },
                    ..
                },
            ] => Some(-value * 12.0),
            ref other => panic!("{other:?}"),
        }
    };
    // Data entry with nothing selected changes nothing.
    assert_eq!(range(&mut r, &[0xB0, 6, 12]), None);
    r.send(0, &[0xB0, 101, 0]);
    r.send(0, &[0xB0, 100, 0]);
    assert_eq!(range(&mut r, &[0xB0, 6, 12]), Some(12.0));
    assert_eq!(range(&mut r, &[0xB0, 38, 50]), Some(12.5));
    // A new MSB zeroes the cents.
    assert_eq!(range(&mut r, &[0xB0, 6, 1]), Some(1.0));
    // Another registered parameter, or a non-registered one, is not the
    // range.
    r.send(0, &[0xB0, 100, 1]);
    assert_eq!(range(&mut r, &[0xB0, 6, 24]), None);
    r.send(0, &[0xB0, 100, 0]);
    r.send(0, &[0xB0, 99, 0]);
    assert_eq!(range(&mut r, &[0xB0, 6, 24]), None);
    r.send(0, &[0xB0, 101, 0]);
    r.send(0, &[0xB0, 100, 0]);
    assert_eq!(range(&mut r, &[0xB0, 6, 24]), Some(24.0));
    // At rest, a new range has nothing to move.
    r.send(0, &[0xE0, 0x00, 0x40]);
    assert_eq!(range(&mut r, &[0xB0, 6, 12]), None);
}

#[test]
fn pressure_reaches_its_channel_or_its_key() {
    let mut r = Rig::new(1);
    r.send(0, &[0x90, 60, 100]);
    r.send(0, &[0x90, 62, 100]);
    assert_eq!(
        kinds(&r.send(0, &[0xD0, 127])),
        [expr(60, Expr::Pressure, 1.0), expr(62, Expr::Pressure, 1.0)]
    );
    assert_eq!(
        kinds(&r.send(0, &[0xA0, 62, 64])),
        [expr(62, Expr::Pressure, 0.5)]
    );
    assert!(r.send(0, &[0xA0, 61, 64]).is_empty());
    assert_eq!(
        kinds(&r.send(0, &[0x90, 64, 127])),
        [on(64, 1.0), expr(64, Expr::Pressure, 1.0)]
    );
}

#[test]
fn reset_lifts_the_pedal_and_rests_bend_and_pressure_but_keeps_the_range() {
    let mut r = Rig::new(1);
    for message in [
        [0xB0, 101, 0],
        [0xB0, 100, 0],
        [0xB0, 6, 12],
        [0x90, 60, 100],
        [0xB0, 64, 127],
        [0x80, 60, 0],
        [0x90, 62, 100],
        [0xE0, 0, 0],
    ] {
        r.send(0, &message);
    }
    r.send(0, &[0xD0, 100]);
    assert_eq!(
        kinds(&r.send(0, &[0xB0, 121, 0])),
        [
            off(60),
            expr(62, Expr::Pitch, 0.0),
            expr(62, Expr::Pressure, 0.0)
        ]
    );
    assert_eq!(kinds(&r.send(0, &[0x80, 62, 0])), [off(62)]);
    // The range stays; the selection does not.
    r.send(0, &[0x90, 62, 100]);
    assert!(r.send(0, &[0xB0, 6, 2]).is_empty());
    assert_eq!(
        kinds(&r.send(0, &[0xE0, 0, 0])),
        [expr(62, Expr::Pitch, -1.0)]
    );
}

#[test]
fn reset_rests_each_key_its_own_pressure_left_up() {
    let mut r = Rig::new(1);
    for message in [
        [0x90, 60, 100],
        [0x90, 62, 100],
        [0x90, 64, 100],
        [0xA0, 62, 90],
        [0xA0, 64, 90],
        [0xA0, 64, 0],
        // A note that ended is not reset.
        [0xA0, 60, 90],
        [0x80, 60, 0],
    ] {
        r.send(0, &message);
    }
    assert_eq!(
        kinds(&r.send(0, &[0xB0, 121, 0])),
        [expr(62, Expr::Pressure, 0.0)]
    );
    assert!(r.send(0, &[0xB0, 121, 0]).is_empty());
    // Channel pressure overrides every key's own.
    r.send(0, &[0xA0, 62, 90]);
    r.send(0, &[0xD0, 0]);
    assert!(r.send(0, &[0xB0, 121, 0]).is_empty());
    // A key struck again starts at the channel's pressure.
    r.send(0, &[0xA0, 62, 90]);
    r.send(0, &[0x90, 62, 100]);
    assert!(r.send(0, &[0xB0, 121, 0]).is_empty());
}

#[test]
fn other_controllers_pass_on_scaled() {
    let mut r = Rig::new(1);
    assert_eq!(
        r.at(5, 0, &[0xB2, 74, 64]),
        [MidiInput::Control {
            port: 0,
            channel: 2,
            frame: 5,
            controller: 74,
            value: 0.5
        }]
    );
}

#[test]
fn a_lost_port_releases_everything_it_held_and_starts_over() {
    let mut r = Rig::new(2);
    r.send(1, &[0x90, 60, 100]);
    r.send(1, &[0xB0, 64, 127]);
    r.send(1, &[0x80, 60, 0]);
    r.send(1, &[0x95, 61, 100]);
    r.send(1, &[0xE5, 0, 0]);
    r.send(0, &[0x90, 60, 100]);
    let ends: Vec<_> = r
        .release_port(1)
        .into_iter()
        .map(|i| match i {
            MidiInput::Note {
                port,
                channel,
                frame,
                kind: EventKind::NoteOff { id, .. },
            } => (port, channel, frame, id),
            other => panic!("{other:?}"),
        })
        .collect();
    assert_eq!(
        ends,
        [
            (1, 0, 7, NoteId::midi(1, 0, 60)),
            (1, 5, 7, NoteId::midi(1, 5, 61))
        ]
    );
    assert_eq!(
        (r.m.sounding(0, 0), r.m.sounding(1, 0), r.m.sounding(1, 5)),
        (1, 0, 0)
    );
    // The pedal and bend went with it: a new note starts unbent and
    // ends on release.
    assert_eq!(r.send(1, &[0x95, 61, 127]).len(), 1);
    r.send(1, &[0x90, 60, 127]);
    assert_eq!(r.send(1, &[0x80, 60, 0]).len(), 1);
    assert!(r.release_port(9).is_empty());
}

proptest::proptest! {
    /// Whatever arrives, the events played in block order (by frame,
    /// then kind) pair up: every note that starts ends once, after its
    /// start and by the time its port goes; nothing ends that is not
    /// sounding, and expression reaches only notes sounding or ending on
    /// that frame (block order plays its end first; the release rings).
    #[test]
    fn every_started_note_ends_once_in_block_order(
        noise in proptest::collection::vec(
            (0u8..3, proptest::collection::vec(proptest::prelude::any::<u8>(), 0..4)),
            0..100,
        ),
        messages in proptest::collection::vec(
            (0u64..3, 0u8..3, 0x80u8..0xF0, 0u8..4, 0u8..128),
            0..300,
        ),
    ) {
        let mut m = MidiIn::new(2);
        let events = core::cell::RefCell::new(Vec::new());
        let mut frame = 0;
        let mut push = |i: MidiInput| {
            if let MidiInput::Note { frame, kind, .. } = i {
                events.borrow_mut().push((frame, kind));
            }
        };
        for (port, bytes) in &noise {
            m.receive(*port, 0, bytes, &mut push);
        }
        // Well-formed messages, biased to notes and the controllers
        // that end them, often several on one frame.
        for &(step, port, status, pick, data) in &messages {
            frame += step;
            let control = [64, 120, 121, 123, 127, 6, 101, 100][usize::from(data & 7)];
            let message = match pick {
                0 => [status & 0x9F, data & 7, data & 1],
                1 => [0xB0 | status & 15, control, data],
                _ => [status, data & 7, data],
            };
            m.receive(port, frame, &message, &mut push);
        }
        let left: usize = (0..2)
            .flat_map(|p| (0..16).map(move |c| (p, c)))
            .map(|(p, c)| m.sounding(p, c))
            .sum();
        let emitted = events.borrow().clone();
        let started = emitted.iter().filter(|(_, k)| matches!(k, EventKind::NoteOn { .. })).count();
        let ended = emitted.iter().filter(|(_, k)| matches!(k, EventKind::NoteOff { .. } | EventKind::NoteChoke { .. })).count();
        proptest::prop_assert_eq!(left, started - ended);
        for port in 0..3 {
            m.release_port(port, frame, &mut push);
        }
        // A stable sort by frame and kind is how blocks play them.
        let mut events = events.into_inner();
        events.sort_by_key(|(frame, kind)| (*frame, kind.order()));
        let mut sounding = std::collections::BTreeMap::new();
        let mut ended = std::collections::BTreeMap::new();
        for (frame, kind) in events {
            match kind {
                EventKind::NoteOn { id, .. } => {
                    proptest::prop_assert!(sounding.insert(id.0, frame).is_none());
                }
                EventKind::NoteOff { id, .. } | EventKind::NoteChoke { id } => {
                    let start = sounding.remove(&id.0);
                    proptest::prop_assert!(start.is_some_and(|s| s < frame));
                    ended.insert(id.0, frame);
                }
                EventKind::NoteExpr { id, value, .. } => {
                    proptest::prop_assert!(
                        sounding.contains_key(&id.0) || ended.get(&id.0) == Some(&frame)
                    );
                    proptest::prop_assert!(value.is_finite());
                }
                other => proptest::prop_assert!(false, "{other:?}"),
            }
        }
        proptest::prop_assert!(sounding.is_empty());
    }
}

#[test]
fn malformed_and_system_messages_are_ignored() {
    let mut r = Rig::new(1);
    for message in [
        &[][..],
        &[0x40, 60, 100],
        &[0x90, 60],
        &[0x90, 60, 100, 0],
        &[0x90, 0x80, 100],
        &[0x90, 60, 0x80],
        &[0xD0, 1, 2],
        &[0xC0, 5],
        &[0xF8],
        &[0xF0, 0x7E, 0xF7],
        &[0xB0, 200, 0],
    ] {
        assert!(r.send(0, message).is_empty(), "{message:?}");
    }
    assert_eq!(r.m.sounding(0, 0), 0);
}
