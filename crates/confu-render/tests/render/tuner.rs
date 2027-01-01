//! The tuner on the screen reads what an instrument plays: a note a known
//! number of cents off reads so, on each one that has keys.

use confu_engine::Engine;
use confu_engine::status::{Picture, Show};

use crate::pitch::{INSTRUMENTS, SINE_HZ, cents, engine, sampler, sine, tuned_hz};
use crate::support::on_every_core;

/// What the tuner reads, in hertz, of half a second of a note from the
/// module in slot 0, `off` cents from its key.
fn read(mut e: Engine, key: i32, off: f32) -> Option<f32> {
    e.prepare_watch();
    e.look(Some(0), Show::Pitch);
    assert!(e.set_fine(0, off));
    e.note(0, true, key as f32 / 12.0, 0.8);
    let _ = confu_render::render_engine(&mut e, 36_000);
    match e.sight()?.picture {
        Picture::Pitch(hz) => hz,
        other => panic!("no pitch: {other:?}"),
    }
}

/// The bow of one player, who holds still.
const BOW: (&str, &str) = (
    "confu.strings",
    r#"{"players": 0, "vibrato": 0, "drift": 0}"#,
);

#[test]
fn studio_tuner_reads_a_note_a_known_number_of_cents_off() {
    let mut notes = Vec::new();
    for &(id, params) in INSTRUMENTS.iter().chain([&BOW]) {
        for key in [-24, -12, 0, 12] {
            notes.extend([-37.0_f32, 0.0, 21.0].map(|off| (id, params, key, off)));
        }
    }
    let errors = on_every_core(&notes, |&(id, params, key, off)| {
        let hz = read(engine(id, params, "", 48_000.0), key, off);
        let hz = hz.unwrap_or_else(|| panic!("{id}, key {key:+}: no pitch"));
        cents(hz.into(), tuned_hz(id, f64::from(key) / 12.0)) - f64::from(off)
    });
    for ((id, _, key, off), error) in notes.iter().zip(errors) {
        // The bow holds a string a little flat, and the tuner says so.
        let most = if *id == BOW.0 { 4.0 } else { 1.0 };
        assert!(
            error.abs() <= most,
            "{id}, key {key:+}, {off:+} cents: {error:+.2} off"
        );
    }
}

#[test]
fn studio_tuner_reads_a_recording_by_its_sound() {
    let e = sampler(r#"{"level": 1}"#, sine(), 48_000.0);
    let hz = read(e, 0, 12.0).expect("a pitch");
    let off = cents(hz.into(), SINE_HZ);
    assert!((off - 12.0).abs() < 0.5, "{off:+.2} cents");
}
