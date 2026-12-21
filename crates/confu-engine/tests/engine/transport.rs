//! The transport and the click as a host drives them.

use confu_engine::{Engine, Patch};

fn engine() -> Engine {
    let patch = Patch::from_json(r#"{"modules":[]}"#, &confu_modules::MODULES).unwrap();
    Engine::with_patch(&confu_modules::MODULES, 48_000.0, 128, &patch)
}

fn clicked(engine: &mut Engine) -> bool {
    let (mut l, mut r) = ([0.0; 128], [0.0; 128]);
    engine.process(&mut l, &mut r);
    engine.click_buffer().iter().any(|&x| x != 0.0)
}

#[test]
fn the_click_sounds_on_the_beat_only_while_switched_on() {
    let mut on = engine();
    assert!(!on.click());
    on.set_click(true);
    assert!(on.click());
    on.play();
    assert!(clicked(&mut on), "the downbeat");
    let mut off = engine();
    off.play();
    assert!(!clicked(&mut off));
    off.set_click(true);
    off.set_click(false);
    assert!(!off.click());
    off.seek(0.0);
    assert!(!clicked(&mut off));
}

#[test]
fn a_bar_line_inside_a_block_is_cued_at_its_frame() {
    // 120 BPM at 3840 Hz: half a tick per frame, 3840 ticks to a bar.
    let mut engine = Engine::new(&confu_modules::MODULES, 3_840.0, 128);
    engine.set_tempo(120.0);
    engine.seek(3_830.0);
    engine.play();
    let (mut l, mut r) = ([0.0; 64], [0.0; 64]);
    engine.process(&mut l, &mut r);
    assert_eq!(engine.last_bar_offset(64), Some(20));
    assert_eq!(engine.last_bar_offset(44), Some(0));
    assert_eq!(engine.last_bar_offset(43), None, "the line is before them");
}

#[test]
fn the_click_starts_on_its_beat_frame() {
    // 187.5 BPM at 48 kHz: a sixteenth of a tick per frame.
    let mut engine = engine();
    engine.set_tempo(187.5);
    engine.set_click(true);
    engine.seek(960.0 - 20.0 / 16.0);
    engine.play();
    let (mut l, mut r) = ([0.0; 128], [0.0; 128]);
    engine.process(&mut l, &mut r);
    // A sine from zero phase: the beat's own frame is 0.
    let click = engine.click_buffer();
    assert_eq!(click.iter().position(|&x| x != 0.0), Some(21));
    assert!(click[21] > 0.0);
}

#[test]
fn a_seek_back_past_where_play_began_plays_the_step_it_lands_on() {
    // A kick on step 0 only. Play starts at step 8 (tick 1920), then seeks
    // back to the top: the kick is a step from before play began.
    let patch = Patch::from_json(
        r#"{"tempo": 187.5, "modules": [
            {"slot": 0, "type": "confu.seq", "data": [[0, 0, 1, 1, 0, 0.5]]},
            {"slot": 1, "type": "confu.drums", "params": {"drive": 0}}],
        "cables": [{"from": [0, "events"], "to": [1, "events"]}],
        "output": [1, "out"]}"#,
        &confu_modules::MODULES,
    )
    .unwrap();
    let mut engine = Engine::with_patch(&confu_modules::MODULES, 48_000.0, 128, &patch);
    engine.seek(1_920.0);
    engine.play();
    let (mut l, mut r) = ([0.0; 128], [0.0; 128]);
    for _ in 0..10 {
        engine.process(&mut l, &mut r);
        assert!(l.iter().all(|&x| x == 0.0));
    }
    engine.seek(0.0);
    engine.process(&mut l, &mut r);
    assert!(l.iter().any(|x| x.abs() > 0.1), "the kick on step 0");
}
