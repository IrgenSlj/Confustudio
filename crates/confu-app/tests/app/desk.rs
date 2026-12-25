//! Tests of the mixer beside the groovebox: a control moves what is heard
//! with no take loaded, and an untouched one costs nothing.

use super::*;

/// The mixer on the bench, its board drawn, and the song playing.
fn mixing() -> Driver {
    use confu_app::product::give;
    let board = include_str!("../../../../assets/boards/mx1-2ch.json");
    let controls = include_str!("../../../../assets/boards/mx1-controls.json");
    assert!(give("mx1-2ch", board) && give("mx1-controls", controls));
    let mut d = Driver::sized(vec2(1400.0, 1400.0));
    d.frame(Vec::new());
    d.tap("Play");
    d.tap("MIXER");
    d.frame(Vec::new());
    d
}

/// What a headphone socket gives for `blocks`: the left side, and whether
/// it is the headphones' mix.
fn listen(d: &mut Driver, blocks: usize) -> (Vec<u32>, bool) {
    let mut heard = Vec::new();
    let mut phones = false;
    for _ in 0..blocks {
        let [mut l, mut r, mut cl, mut cr] = [[0.0; 128]; 4];
        phones = d
            .engine
            .process_with_cue([&mut l, &mut r], [&mut cl, &mut cr]);
        let side = if phones { cl } else { l };
        heard.extend(side.map(f32::to_bits));
    }
    (heard, phones)
}

#[test]
fn mx1_channel_controls_work_on_the_groovebox_without_a_take() {
    // What it sounds like when nobody touches the mixer.
    let mut untouched = mixing();
    let loads = untouched.loads;
    let start = listen(&mut untouched, 100);
    let plain = listen(&mut untouched, 300);
    assert!(!plain.1 && plain.0.iter().any(|&x| f32::from_bits(x) > 0.05));
    assert_eq!(untouched.loads, loads, "looked at, it is not in the way");

    let after = |act: &dyn Fn(&mut Driver)| {
        let mut d = mixing();
        assert_eq!(listen(&mut d, 100), start);
        act(&mut d);
        assert_eq!(d.loads, loads + 1, "the mixer comes in once");
        listen(&mut d, 300)
    };
    // The channel answers to both sides of the crossfader until it is given
    // one: the mixer comes in while the song plays, and nothing is heard of it.
    let through = after(&|d| d.drag("Crossfader", 40.0));
    assert!(through == plain, "bit for bit");
    for (name, by) in [
        ("Channel 1 trim", vec2(0.0, 40.0)),
        ("Channel 1 high EQ", vec2(0.0, 40.0)),
        ("Channel 1 mid EQ", vec2(0.0, 40.0)),
        ("Channel 1 low EQ", vec2(0.0, 40.0)),
        ("Channel 1 filter", vec2(0.0, 40.0)),
        ("Channel 1 fader", vec2(0.0, 60.0)),
        ("Master fader", vec2(0.0, 60.0)),
        ("Master filter", vec2(0.0, 40.0)),
    ] {
        let moved = after(&|d| d.drag_by(name, by));
        assert!(!moved.1 && moved.0 != plain.0, "{name} changes the sound");
    }
    let other = after(&|d| d.drag_by("Channel 2 fader", vec2(0.0, 60.0)));
    assert!(other == plain, "an empty channel changes nothing");
    let cued = after(&|d| d.tap("Channel 1 cue"));
    assert!(cued.1, "CUE brings the headphones in");
    assert!(cued.0.iter().any(|&x| f32::from_bits(x) > 0.05));
}

/// A key whose work is still to come says so and stays dark.
#[test]
fn mx1_effect_keys_that_do_nothing_yet_do_not_light() {
    let mut d = mixing();
    for key in ["Beat effects echo", "Beat effects on", "Sound colour sweep"] {
        assert!(d.node(key).is_disabled(), "{key}");
        let dark = d.ink(key).1;
        d.tap(key);
        d.idle(300.0);
        assert_eq!(d.ink(key).1, dark, "{key}");
    }
}
