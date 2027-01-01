use super::*;

#[test]
fn records_round_trip() {
    let of = |beats, unit| Signature::new(beats, unit).expect("a signature");
    let meter = Meter::new([(2, of(3, 4)), (64, of(7, 8))]);
    let click = Click {
        level: -9.0,
        sound: Sound::Wood,
        accent: false,
        clicks: 3,
    };
    let mut e = Encoder::default();
    e.set_param(3, 1, 0.25)
        .note(2, true, 0.75, 0.5)
        .play()
        .stop()
        .seek(1920.0)
        .tempo(133.0)
        .write_data(0, 4, &[1.0, 2.0])
        .set_param_at(5, 8, 1.0, 3840.0)
        .bypass(6, 2)
        .click(true)
        .count_in(4)
        .repeat(7, 240.0, 0)
        .midi(1, 48_000, &[0x90, 60, 100])
        .midi(2, 1 << 40, &[0xC3, 5])
        .select(Some(7))
        .select(None)
        .midi_input(2, true, Some(9))
        .midi_input(0, false, None)
        .note_expr(4, 0.25, Expr::Gain, 1.5)
        .silence()
        .prefader(true)
        .watch(Some(300))
        .watch(None)
        .measure(true)
        .look(Some(300), Show::Bands)
        .look(Some(3), Show::Pitch)
        .look(None, Show::Bands)
        .meter(&meter)
        .click_as(click)
        .push(9, 4, -0.5)
        .hold(9, 5, Some(0.5))
        .hold(9, 5, None)
        .hear(Some((9, 2)))
        .hear(None)
        .hand(9, 6, true)
        .hand(9, 6, false)
        .fine(9, -12.5)
        .midi_clock(2, true)
        .midi_follow(Some(15))
        .midi_follow(None)
        .tone(true);
    let ops: Vec<Op<'_>> = decode(&e.bytes).map(Result::unwrap).collect();
    assert_eq!(ops.len(), 41);
    let hold = |value| Op::Hold {
        slot: 9,
        param: 5,
        value,
    };
    assert_eq!(ops[30..32], [hold(Some(0.5)), hold(None)]);
    let hear = |slots| Op::Hear { slots };
    assert_eq!(ops[32..34], [hear(Some((9, 2))), hear(None)]);
    let hand = |on| Op::Hand {
        slot: 9,
        param: 6,
        on,
    };
    assert_eq!(ops[34..36], [hand(true), hand(false)]);
    let fine = Op::Fine {
        slot: 9,
        cents: -12.5,
    };
    assert_eq!(ops[36], fine);
    assert_eq!(ops[37], Op::MidiClock { port: 2, on: true });
    let follow = |port| Op::MidiFollow { port };
    assert_eq!(ops[38..40], [follow(Some(15)), follow(None)]);
    assert_eq!(ops[40], Op::Tone { on: true });
    let push = Op::Push {
        slot: 9,
        param: 4,
        offset: -0.5,
    };
    assert_eq!(ops[29], push);
    assert_eq!(ops[28], Op::ClickAs(click));
    let Op::Meter { runs } = ops[27] else {
        panic!("{:?}", ops[27]);
    };
    assert_eq!(super::meter(runs), meter);
    assert_eq!(ops[19], Op::Silence);
    assert_eq!(ops[20], Op::PreFader { on: true });
    assert_eq!(ops[21], Op::Watch { slot: Some(300) });
    assert_eq!(ops[22], Op::Watch { slot: None });
    assert_eq!(ops[23], Op::Measure { on: true });
    let look = |slot, show| Op::Look { slot, show };
    assert_eq!(
        ops[24..27],
        [
            look(Some(300), Show::Bands),
            look(Some(3), Show::Pitch),
            look(None, Show::Wave)
        ]
    );
    assert_eq!(
        ops[18],
        Op::NoteExpr {
            slot: 4,
            expr: Expr::Gain,
            pitch: 0.25,
            value: 1.5
        }
    );
    assert_eq!(
        ops[12..18],
        [
            Op::Midi {
                port: 1,
                frame: 48_000,
                message: &[0x90, 60, 100]
            },
            Op::Midi {
                port: 2,
                frame: 1 << 40,
                message: &[0xC3, 5]
            },
            Op::Select { track: Some(7) },
            Op::Select { track: None },
            Op::MidiInput {
                port: 2,
                notes: true,
                auto: Some(9),
                bend: 0
            },
            Op::MidiInput {
                port: 0,
                notes: false,
                auto: None,
                bend: 0
            },
        ]
    );
    assert_eq!(
        ops[11],
        Op::Repeat {
            slot: 7,
            interval: 240.0,
            pattern: 0
        }
    );
    assert_eq!(ops[8], Op::Bypass { slot: 6, mode: 2 });
    assert_eq!(ops[9], Op::Click { on: true });
    assert_eq!(ops[10], Op::CountIn { beats: 4 });
    assert_eq!(
        ops[7],
        Op::SetParamAt {
            slot: 5,
            param: 8,
            value: 1.0,
            tick: 3840.0
        }
    );
    assert_eq!(
        ops[0],
        Op::SetParam {
            slot: 3,
            param: 1,
            value: 0.25
        }
    );
    assert_eq!(
        ops[1],
        Op::Note {
            slot: 2,
            on: true,
            pitch: 0.75,
            velocity: 0.5
        }
    );
    assert_eq!(ops[4], Op::Seek { tick: 1920.0 });
    assert_eq!(ops[5], Op::Tempo { bpm: 133.0 });
    match &ops[6] {
        Op::WriteData {
            slot,
            offset,
            values,
        } => {
            assert_eq!((*slot, *offset, values.len()), (0, 4, 8));
        }
        other => panic!("{other:?}"),
    }
}

/// The byte fixture shared with the browser host's records test
/// (`crates/confu-web/js/test`): both must produce exactly these bytes.
pub(crate) fn fixture() -> Encoder {
    let mut e = Encoder::default();
    e.set_param(3, 1, 0.25)
        .note(2, true, 0.75, 0.5)
        .play()
        .stop()
        .seek(1920.0)
        .tempo(133.0)
        .write_data(0, 4, &[1.0, 2.0])
        .set_param_at(5, 8, 1.0, 3840.0)
        .bypass(6, 2)
        .click(true)
        .count_in(4)
        .repeat(7, 240.0, 0)
        .midi(1, 48_000, &[0x90, 60, 100])
        .select(Some(7))
        .midi_input(2, true, Some(9));
    e
}

#[test]
fn encoder_matches_the_shared_fixture() {
    let hex: String = fixture().bytes.iter().map(|b| format!("{b:02x}")).collect();
    let stored = include_str!("../../../../tests/protocol/fixture.hex");
    assert_eq!(hex, stored.trim());
}

#[test]
fn pattern_f5_every_record_past_the_version_is_skipped() {
    // A new record without a new VERSION fails here: an engine would
    // claim records it does not apply, or apply ones it does not claim.
    for kind in VERSION + 1..VERSION + 8 {
        for len in 0..=32 {
            let mut e = Encoder::default();
            e.header(kind, len);
            e.bytes.resize(e.bytes.len() + len, 0);
            e.play();
            assert_eq!(decode(&e.bytes).collect::<Vec<_>>(), [Ok(Op::Play)]);
        }
    }
    // And each record up to it is known: a wrong length is an error.
    for kind in 1..=VERSION {
        let mut e = Encoder::default();
        e.header(kind, 2);
        e.bytes.extend_from_slice(&[0, 0]);
        assert_eq!(decode(&e.bytes).collect::<Vec<_>>(), [Err(0)], "{kind}");
    }
}

#[test]
fn unknown_records_are_skipped_and_truncation_is_reported() {
    let mut e = Encoder::default();
    e.bytes.extend_from_slice(&[99, 0, 2, 0, 0xaa, 0xbb]); // unknown type 99
    e.play();
    let ops: Vec<_> = decode(&e.bytes).collect();
    assert_eq!(ops, [Ok(Op::Play)]);

    let mut t = Encoder::default();
    t.play().tempo(120.0);
    t.bytes.pop();
    let ops: Vec<_> = decode(&t.bytes).collect();
    assert_eq!(ops, [Ok(Op::Play), Err(4)]);

    let mut wrong = Encoder::default();
    wrong.header(code::NOTE, 4);
    wrong.bytes.extend_from_slice(&[0; 4]);
    assert_eq!(decode(&wrong.bytes).collect::<Vec<_>>(), [Err(0)]);
}
