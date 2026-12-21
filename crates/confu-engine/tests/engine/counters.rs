//! The engine's counters (G3) read every count it keeps.

use confu_engine::{Engine, MIDI_HELD, Patch, counters::Counters};
use confu_sdk::{EventKind, NoteId};

#[test]
fn pattern_g3_the_engine_counts_what_went_wrong() {
    // Track 10 plays slot 0, a MIDI out to host port 1.
    let patch = Patch::from_json(
        r#"{"tempo":120,"modules":[{"slot":0,"type":"confu.midi_out"}],
            "midi":[{"track":10,"slot":0}]}"#,
        &confu_modules::MODULES,
    )
    .unwrap();
    let mut e = Engine::with_patch(&confu_modules::MODULES, 48_000.0, 128, &patch);
    assert_eq!(e.counters(), Counters::default());
    assert!(e.set_midi_input(0, true, None));
    e.select_track(Some(10));
    let (mut l, mut r) = ([0.0; 128], [0.0; 128]);
    e.process(&mut l, &mut r);
    e.process(&mut l, &mut r);

    // One held start more than the store keeps, a block apart from frame
    // 300 so no block's queue fills: the last is lost.
    for i in 0..=MIDI_HELD {
        let status = 0x90 | (i / 128) as u8;
        let frame = 300 + 128 * i as u64;
        e.receive_midi(0, frame, &[status, (i % 128) as u8, 100]);
    }
    // A live note stamped with a frame already rendered plays late.
    let late = EventKind::NoteOn {
        id: NoteId(NoteId::LIVE.0 | 1),
        pitch: 0.0,
        velocity: 1.0,
    };
    assert!(e.live(0, 10, late));
    e.process(&mut l, &mut r);
    assert_eq!(e.drain_midi().count(), 2, "the late note and frame 300's");

    assert_eq!(
        e.counters(),
        Counters {
            frames: 384,
            late_events: 1,
            dropped_events: 0,
            dropped_midi: 0,
            lost_midi: 1,
            trips: 0,
        }
    );
}
