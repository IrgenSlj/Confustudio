//! MIDI in plays tracks (B6): the patch's routes, the selection and each
//! input port's settings pick them, heard through MIDI outs that send what
//! they receive to host ports.

use confu_engine::{Engine, Patch};

const C4: u8 = 60;
const D4: u8 = 62;

/// MIDI outs to host ports `ports` (from 1) in slots 0, 1, …, with `midi`
/// routes.
fn patch(ports: &[u8], midi: &str) -> Patch {
    let modules: Vec<_> = (0..)
        .zip(ports)
        .map(|(slot, port)| {
            format!(r#"{{"slot":{slot},"type":"confu.midi_out","params":{{"port":{port}}}}}"#)
        })
        .collect();
    let json = format!(
        r#"{{"tempo":120,"modules":[{}],"midi":{midi}}}"#,
        modules.join(",")
    );
    Patch::from_json(&json, &confu_modules::MODULES).unwrap()
}

fn engine(patch: &Patch) -> Engine {
    Engine::with_patch(&confu_modules::MODULES, 48_000.0, 128, patch)
}

/// Renders blocks of 128 until `to`: the MIDI sent, as (host port from 0,
/// frame, status, key), sorted.
fn run(engine: &mut Engine, to: u64) -> Vec<(u8, u64, u8, u8)> {
    let (mut l, mut r) = ([0.0; 128], [0.0; 128]);
    let mut sent = Vec::new();
    while engine.frame() < to {
        engine.process(&mut l, &mut r);
        sent.extend(
            engine
                .drain_midi()
                .map(|m| (m.port, m.frame, m.bytes[0], m.bytes[1])),
        );
    }
    sent.sort_unstable();
    sent
}

#[test]
fn claimed_channels_and_the_selection_pick_the_tracks() {
    let midi = r#"[{"track":10,"slot":0},{"track":11,"slot":1,"channel":2},
        {"track":12,"slot":2,"channel":2}]"#;
    let mut e = engine(&patch(&[1, 2, 3], midi));
    e.select_track(Some(10));
    e.receive_midi(0, 1_000, &[0x90, C4, 100]);
    e.receive_midi(1, 1_500, &[0x91, D4, 100]);
    e.receive_midi(0, 2_000, &[0x80, C4, 0]);
    e.receive_midi(1, 2_000, &[0x81, D4, 0]);
    assert_eq!(
        run(&mut e, 4_096),
        [
            (0, 1_000, 0x90, C4),
            (0, 2_000, 0x80, C4),
            (1, 1_500, 0x90, D4),
            (1, 2_000, 0x80, D4),
            (2, 1_500, 0x90, D4),
            (2, 2_000, 0x80, D4),
        ]
    );
    assert_eq!(e.midi_lost(), 0);
}

#[test]
fn a_held_note_ends_where_it_started_through_a_live_edit() {
    let before = patch(&[1, 2], r#"[{"track":10,"slot":0},{"track":11,"slot":1}]"#);
    let mut e = engine(&before);
    e.select_track(Some(10));
    e.receive_midi(0, 500, &[0x90, C4, 100]);
    assert_eq!(run(&mut e, 1_024), [(0, 500, 0x90, C4)]);
    // The modules swap slots, track 11 claims channel 1 and is selected:
    // the held key still ends on track 10's module, the next one plays 11.
    let after = patch(
        &[2, 1],
        r#"[{"track":10,"slot":1},{"track":11,"slot":0,"channel":1}]"#,
    );
    e.replace(&after, &[(0, 1), (1, 0)]);
    e.select_track(Some(11));
    e.receive_midi(0, 1_500, &[0x80, C4, 0]);
    e.receive_midi(0, 2_000, &[0x90, D4, 100]);
    assert_eq!(
        run(&mut e, 3_072),
        [(0, 1_500, 0x80, C4), (1, 2_000, 0x90, D4)]
    );
}

#[test]
fn a_port_turned_off_ends_its_notes_and_plays_no_more() {
    let mut e = engine(&patch(&[1], r#"[{"track":1,"slot":0}]"#));
    e.select_track(Some(1));
    e.receive_midi(3, 100, &[0x90, C4, 100]);
    e.receive_midi(4, 100, &[0x90, D4, 100]);
    run(&mut e, 1_024);
    assert!(e.set_midi_input(3, false, None));
    e.receive_midi(3, 1_100, &[0x90, D4, 100]);
    assert_eq!(run(&mut e, 2_048), [(0, 1_024, 0x80, C4)]);
    // Back on, with channel 2 as its auto channel.
    assert!(e.set_midi_input(3, true, Some(1)));
    e.receive_midi(3, 2_100, &[0x90, C4, 100]);
    e.receive_midi(3, 2_200, &[0x91, C4, 100]);
    assert_eq!(run(&mut e, 3_072), [(0, 2_200, 0x90, C4)]);
    // The last port, on channel 16, is the last one in range.
    assert!(e.set_midi_input(15, true, Some(15)));
    assert!(!e.set_midi_input(16, true, None));
    assert!(!e.set_midi_input(0, true, Some(16)));
}

#[test]
fn a_fresh_load_and_a_reset_forget_where_notes_went() {
    let midi = r#"[{"track":1,"slot":0}]"#;
    let mut e = engine(&patch(&[1], midi));
    e.select_track(Some(1));
    e.receive_midi(0, 100, &[0x90, C4, 100]);
    run(&mut e, 1_024);
    // The new graph's module never heard the key: its release goes nowhere,
    // and the old module let go of it as it left.
    e.load(&patch(&[2], midi));
    e.receive_midi(0, 1_100, &[0x80, C4, 0]);
    assert_eq!(run(&mut e, 2_048), [(0, 1_024, 0x80, C4)]);

    e.receive_midi(0, 2_100, &[0x90, D4, 100]);
    run(&mut e, 3_072);
    // A panic lets go of the key; its release then has nothing to end.
    e.reset();
    e.receive_midi(0, 3_100, &[0x80, D4, 0]);
    assert_eq!(run(&mut e, 4_096), [(1, 3_072, 0x80, D4)]);
}

#[test]
fn a_drum_route_plays_its_voice_on_every_key() {
    // A pitch of 2/12 plays D4 whatever the key.
    let mut e = engine(&patch(
        &[1],
        r#"[{"track":1,"slot":0,"channel":10,"pitch":0.16666667}]"#,
    ));
    e.receive_midi(0, 100, &[0x99, 36, 100]);
    e.receive_midi(0, 200, &[0x99, 38, 100]);
    e.receive_midi(0, 300, &[0x89, 36, 0]);
    e.receive_midi(0, 400, &[0x89, 38, 0]);
    let sent = run(&mut e, 1_024);
    assert!(sent.iter().all(|m| m.3 == D4), "{sent:?}");
    assert_eq!(sent.len(), 4, "{sent:?}");
}

#[test]
fn the_protocol_records_drive_midi_receive() {
    use confu_engine::protocol::{Encoder, apply};
    let midi = r#"[{"track":10,"slot":0},{"track":11,"slot":1}]"#;
    let mut e = engine(&patch(&[1, 2], midi));
    let mut ops = Encoder::default();
    ops.select(Some(11))
        .midi_input(3, true, Some(4))
        .midi(3, 600, &[0x93, C4, 90])
        .midi(3, 700, &[0x94, D4, 90]) // the auto channel
        .midi(3, 800, &[0xC4, 7]) // a program change: no note
        .midi(3, 900, &[0x84, D4, 0]);
    assert_eq!(apply(&mut e, &ops.bytes), Ok(6));
    assert_eq!(run(&mut e, 1_024), [(1, 700, 0x90, D4), (1, 900, 0x80, D4)]);
}

/// Two synths, each a track whose wheel moves its vibrato.
const WHEELS: &str = r#"{"modules":[{"slot":0,"type":"confu.synth"},{"slot":1,"type":"confu.synth"}],
    "midi":[{"track":10,"slot":0,"wheel":{"param":"vibrato","amount":1}},
            {"track":11,"slot":1,"wheel":{"param":"vibrato","amount":0.5}}]}"#;

/// How far each synth's vibrato is pushed.
fn vibratos(e: &mut Engine) -> [f32; 2] {
    let synth = &confu_modules::synth::DESCRIPTOR;
    let vibrato = synth.param_index("vibrato").unwrap();
    let next = e.frame() + 128;
    run(e, next);
    [0, 1].map(|slot| e.pushed(slot, vibrato))
}

/// The modulation wheel moves the vibrato of the track its keys play: with
/// the selection, on a claimed channel, through an edit, and back to nothing
/// as it rests, its controllers are reset or its device goes.
#[test]
fn midi_expression_the_wheel_moves_the_track_its_keys_play() {
    let read = |json: &str| Patch::from_json(json, &confu_modules::MODULES).unwrap();
    let mut e = engine(&read(WHEELS));
    e.receive_midi(0, 0, &[0xB0, 1, 127]);
    assert_eq!(vibratos(&mut e), [0.0, 0.0], "nothing is selected");
    e.select_track(Some(10));
    assert_eq!(vibratos(&mut e), [1.0, 0.0], "where the wheel is");
    e.select_track(Some(11));
    assert_eq!(vibratos(&mut e), [0.0, 0.5], "it goes along");
    e.receive_midi(0, 0, &[0xB0, 1, 0]);
    assert_eq!(vibratos(&mut e), [0.0, 0.0], "at rest");

    // Track 10 claims channel 2, and the tracks swap slots.
    e.receive_midi(0, 0, &[0xB1, 1, 127]);
    assert_eq!(vibratos(&mut e), [0.0, 0.5]);
    let swapped = WHEELS
        .replace(
            r#""track":10,"slot":0"#,
            r#""track":10,"channel":2,"slot":1"#,
        )
        .replace(r#""track":11,"slot":1"#, r#""track":11,"slot":0"#);
    e.replace(&read(&swapped), &[(0, 1), (1, 0)]);
    assert_eq!(vibratos(&mut e), [0.0, 1.0]);

    e.receive_midi(0, 0, &[0xB1, 121, 0]);
    assert_eq!(vibratos(&mut e), [0.0, 0.0], "reset all controllers");
    e.receive_midi(0, 0, &[0xB1, 1, 127]);
    assert_eq!(vibratos(&mut e), [0.0, 1.0]);
    e.set_midi_input(0, false, None);
    assert_eq!(vibratos(&mut e), [0.0, 0.0], "its device has gone");
}

/// A wheel names a param its instrument has.
#[test]
fn midi_expression_a_wheel_of_no_param_is_refused() {
    let json = WHEELS.replacen("vibrato", "sparkle", 1);
    let refused = Patch::from_json(&json, &confu_modules::MODULES).unwrap_err();
    assert!(refused.contains("sparkle"), "{refused}");
}

/// The pedal holds a key let go until it lifts.
#[test]
fn midi_expression_the_pedal_holds_a_key_let_go() {
    let mut e = engine(&patch(&[1], r#"[{"track":10,"slot":0}]"#));
    e.select_track(Some(10));
    e.receive_midi(0, 100, &[0xB0, 64, 127]);
    e.receive_midi(0, 200, &[0x90, C4, 100]);
    e.receive_midi(0, 300, &[0x80, C4, 0]);
    e.receive_midi(0, 900, &[0xB0, 64, 0]);
    assert_eq!(run(&mut e, 1_024), [(0, 200, 0x90, C4), (0, 900, 0x80, C4)]);
}

/// A keyboard with a channel a finger plays the selected track alone, on
/// whichever channels its fingers come, also where another track claims one.
#[test]
fn proto_mpe_in_a_keyboard_plays_one_track() {
    let midi = r#"[{"track":1,"slot":0},{"track":2,"slot":1,"channel":3}]"#;
    let mut e = engine(&patch(&[1, 2], midi));
    let mut ops = confu_engine::protocol::Encoder::default();
    ops.select(Some(1))
        .midi_input(0, true, Some(confu_engine::MPE));
    assert_eq!(confu_engine::protocol::apply(&mut e, &ops.bytes), Ok(2));
    let played = |e: &mut Engine| {
        let at = e.frame();
        e.receive_midi(0, at, &[0x91, C4, 100]);
        e.receive_midi(0, at, &[0x92, D4, 100]);
        let on = run(e, at + 512);
        e.receive_midi(0, at, &[0x81, C4, 0]);
        e.receive_midi(0, at, &[0x82, D4, 0]);
        run(e, at + 1_024);
        on.iter().map(|m| (m.0, m.3)).collect::<Vec<_>>()
    };
    assert_eq!(played(&mut e), [(0, C4), (0, D4)]);
    // Off and on again keeps it; every channel undoes it.
    e.set_midi_input(0, false, None);
    e.set_mpe(0, true);
    e.set_midi_input(0, true, None);
    assert_eq!(played(&mut e), [(0, C4), (0, D4)]);
    e.set_mpe(0, false);
    assert_eq!(played(&mut e), [(0, C4), (1, D4)]);
}
