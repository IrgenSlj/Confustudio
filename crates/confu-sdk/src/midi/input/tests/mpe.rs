//! MPE's zones: a finger on each member channel, one keyboard to the tracks.

use super::*;

const A: u8 = 60;
const B: u8 = 64;

/// Parameter 6 on `channel`: a zone of `members`.
fn zone(rig: &mut Rig, channel: u8, members: u8) -> Vec<MidiInput> {
    rpn(rig, channel, 6, members)
}

fn rpn(rig: &mut Rig, channel: u8, lsb: u8, value: u8) -> Vec<MidiInput> {
    let status = 0xB0 | channel;
    rig.send(0, &[status, 101, 0]);
    rig.send(0, &[status, 100, lsb]);
    rig.send(0, &[status, 6, value])
}

/// A lower zone of all fifteen.
fn mpe() -> Rig {
    let mut rig = Rig::new(1);
    zone(&mut rig, 0, 15);
    rig
}

fn of(channel: u8, key: u8) -> NoteId {
    NoteId::midi(0, channel, key)
}

fn says(channel: u8, key: u8, expr: Expr, value: f32) -> EventKind {
    EventKind::NoteExpr {
        id: of(channel, key),
        expr,
        value,
    }
}

fn ends(channel: u8, key: u8) -> EventKind {
    EventKind::NoteOff {
        id: of(channel, key),
        pitch: pitch(key),
    }
}

/// The channels a message's results are reported on.
fn heard(inputs: &[MidiInput]) -> Vec<u8> {
    let channel = |i: &MidiInput| match *i {
        MidiInput::Note { channel, .. } | MidiInput::Control { channel, .. } => channel,
    };
    inputs.iter().map(channel).collect()
}

#[test]
fn proto_mpe_in_each_finger_bends_and_presses_its_own_note() {
    let mut rig = mpe();
    let first = rig.send(0, &[0x91, A, 100]);
    let second = rig.send(0, &[0x92, B, 100]);
    assert_eq!((heard(&first), heard(&second)), (vec![0], vec![0]));

    // All the way up is 48 semitones: four octaves.
    let bent = rig.send(0, &[0xE1, 0x7F, 0x7F]);
    assert_eq!(kinds(&bent), [says(1, A, Expr::Pitch, 4.0)]);
    let pressed = rig.send(0, &[0xD2, 127]);
    assert_eq!(kinds(&pressed), [says(2, B, Expr::Pressure, 1.0)]);
    let slid = rig.send(0, &[0xB2, 74, 0]);
    assert_eq!(kinds(&slid), [says(2, B, Expr::Timbre, 0.0)]);
    assert_eq!(kinds(&rig.send(0, &[0x81, A, 0])), [ends(1, A)]);
    // Outside a zone controller 74 stays a controller, and 2 semitones.
    let mut plain = Rig::new(1);
    plain.send(0, &[0x91, A, 100]);
    let passed = plain.send(0, &[0xB1, 74, 0]);
    assert!(matches!(
        passed[..],
        [MidiInput::Control {
            controller: 74,
            channel: 1,
            ..
        }]
    ));
    let bent = plain.send(0, &[0xE1, 0x7F, 0x7F]);
    assert_eq!(kinds(&bent), [says(1, A, Expr::Pitch, 2.0 / 12.0)]);
}

#[test]
fn proto_mpe_in_what_came_before_a_note_sets_its_start() {
    let mut rig = mpe();
    for message in [&[0xE1, 0, 0x60][..], &[0xD1, 64], &[0xB1, 74, 127]] {
        assert_eq!(rig.send(0, message), []);
    }
    let start = kinds(&rig.send(0, &[0x91, A, 100]));
    assert_eq!(
        start[1..],
        [
            says(1, A, Expr::Pitch, bipolar14(0x3000) * 4.0),
            says(1, A, Expr::Pressure, 0.5),
            says(1, A, Expr::Timbre, 1.0),
        ]
    );
}

#[test]
fn proto_mpe_in_the_master_moves_every_finger() {
    let mut rig = mpe();
    rig.send(0, &[0x91, A, 100]);
    rig.send(0, &[0x92, B, 100]);
    rig.send(0, &[0xE1, 0x7F, 0x7F]);
    let both = kinds(&rig.send(0, &[0xE0, 0x7F, 0x7F]));
    let up = 2.0 / 12.0;
    assert_eq!(
        both,
        [
            says(1, A, Expr::Pitch, 4.0 + up),
            says(2, B, Expr::Pitch, up)
        ]
    );
    // The greater pressure counts; the timbres add from the middle.
    rig.send(0, &[0xD1, 100]);
    let pressed = kinds(&rig.send(0, &[0xD0, 64]));
    assert_eq!(
        pressed,
        [
            says(1, A, Expr::Pressure, unit7(100)),
            says(2, B, Expr::Pressure, 0.5)
        ]
    );
    rig.send(0, &[0xB1, 74, 84]);
    let slid = kinds(&rig.send(0, &[0xB0, 74, 74]));
    assert_eq!(
        slid,
        [
            says(1, A, Expr::Timbre, unit7(94)),
            says(2, B, Expr::Timbre, unit7(74))
        ]
    );
    // All notes off, on the master, ends the zone's.
    assert_eq!(
        kinds(&rig.send(0, &[0xB0, 123, 0])),
        [ends(1, A), ends(2, B)]
    );
}

#[test]
fn proto_mpe_in_the_pedal_keeps_a_note_and_frees_its_finger() {
    let mut rig = mpe();
    rig.send(0, &[0xB0, 64, 127]);
    rig.send(0, &[0x91, A, 100]);
    rig.send(0, &[0xE1, 0x7F, 0x7F]);
    assert_eq!(rig.send(0, &[0x81, A, 0]), []);
    // The next finger on the channel leaves the kept note alone.
    assert_eq!(rig.send(0, &[0xE1, 0, 0x40]), []);
    rig.send(0, &[0x91, B, 100]);
    let bent = kinds(&rig.send(0, &[0xE1, 0, 0]));
    assert_eq!(bent, [says(1, B, Expr::Pitch, -4.0)]);
    // The master's bend still reaches both.
    let both = kinds(&rig.send(0, &[0xE0, 0, 0]));
    let down = -2.0 / 12.0;
    assert_eq!(
        both,
        [
            says(1, A, Expr::Pitch, 4.0 + down),
            says(1, B, Expr::Pitch, -4.0 + down)
        ]
    );
    assert_eq!(kinds(&rig.send(0, &[0xB0, 64, 0])), [ends(1, A)]);
}

#[test]
fn proto_mpe_in_a_zone_ends_what_it_takes_and_starts_at_rest() {
    let mut rig = Rig::new(1);
    rig.send(0, &[0x91, A, 100]);
    rig.send(0, &[0x9A, B, 100]);
    // Channels 1 to 4: the eleventh plays on, and is a channel of its own.
    assert_eq!(kinds(&zone(&mut rig, 0, 3)), [ends(1, A)]);
    assert_eq!(rig.m.sounding(0, 10), 1);
    assert_eq!(heard(&rig.send(0, &[0x94, A, 1])), [4]);

    // The upper zone counts down, and the newest wins an overlap.
    zone(&mut rig, 15, 5);
    assert_eq!(heard(&rig.send(0, &[0x9A, B, 1])), [15]);
    assert_eq!(heard(&rig.send(0, &[0x93, B, 1])), [0]);
    assert_eq!(
        kinds(&zone(&mut rig, 15, 12)),
        [ends(3, B), ends(4, A), ends(10, B)]
    );
    assert_eq!(heard(&rig.send(0, &[0x93, B, 1])), [15]);
    assert_eq!(heard(&rig.send(0, &[0x92, B, 1])), [0]);

    // None is no zone: 2 semitones on each channel again.
    zone(&mut rig, 0, 0);
    zone(&mut rig, 15, 0);
    rig.send(0, &[0x91, A, 100]);
    let bent = rig.send(0, &[0xE1, 0x7F, 0x7F]);
    assert_eq!(
        (heard(&bent), kinds(&bent)),
        (vec![1], vec![says(1, A, Expr::Pitch, 2.0 / 12.0)])
    );
}

#[test]
fn proto_mpe_in_the_members_bend_alike_and_the_port_sets_the_master() {
    let mut rig = mpe();
    rig.send(0, &[0x92, B, 100]);
    rig.send(0, &[0xE2, 0x7F, 0x7F]);
    let all = kinds(&rpn(&mut rig, 1, 0, 24));
    assert_eq!(all, [says(2, B, Expr::Pitch, 2.0)]);
    // The setting is the master's.
    let mut out = Vec::new();
    rig.m.set_range(0, 12, 900, &mut |i| out.push(i));
    assert_eq!(out, []);
    let led = kinds(&rig.at(901, 0, &[0xE0, 0, 0]));
    assert_eq!(led, [says(2, B, Expr::Pitch, 1.0)]);
}

#[test]
fn proto_mpe_in_a_device_that_goes_takes_its_zone() {
    let mut rig = mpe();
    rig.send(0, &[0x91, A, 100]);
    rig.send(0, &[0xB0, 64, 127]);
    assert_eq!(kinds(&rig.release_port(0)), [ends(1, A)]);
    assert_eq!(heard(&rig.send(0, &[0x91, A, 100])), [1]);
    // The host can make one, for a sender that never says.
    let mut out = Vec::new();
    rig.m.set_zone(0, false, 15, 900, &mut |i| out.push(i));
    assert_eq!(kinds(&out), [ends(1, A)]);
    assert_eq!(heard(&rig.at(901, 0, &[0x91, A, 100])), [0]);
}
