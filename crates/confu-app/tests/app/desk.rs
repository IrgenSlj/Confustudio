//! Tests of the mixer beside the groovebox: a control moves what is heard
//! with no take loaded, and an untouched one costs nothing.

use super::*;

/// The mixer on the bench, its board drawn, and the song playing.
fn mixing() -> Driver {
    mixing_in(vec2(1400.0, 1400.0))
}

/// The same in a window of `size` pixels.
pub(crate) fn mixing_in(size: Vec2) -> Driver {
    use confu_app::product::give;
    let board = include_str!("../../../../assets/boards/mx1-2ch.json");
    let controls = include_str!("../../../../assets/boards/mx1-controls.json");
    assert!(give("mx1-2ch", board) && give("mx1-controls", controls));
    let mut d = Driver::sized(size);
    d.frame(Vec::new());
    d.tap("Play");
    d.tap("MIXER");
    d.frame(Vec::new());
    d
}

/// What a headphone socket gives for `blocks`: the left side, and whether
/// it is the headphones' mix.
pub(crate) fn listen(d: &mut Driver, blocks: usize) -> (Vec<u32>, bool) {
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
    let key = "Beat effects utility";
    assert!(d.node(key).is_disabled());
    let dark = d.ink(key).1;
    d.tap(key);
    d.idle(300.0);
    assert_eq!(d.ink(key).1, dark);
}

/// Every control of the beat effects changes what is heard, once one is on.
#[test]
fn mx1_rack_every_beat_effect_control_changes_the_sound() {
    let heard = |act: &dyn Fn(&mut Driver)| {
        let mut d = mixing();
        d.tap("Beat effects on channel 1");
        listen(&mut d, 100);
        act(&mut d);
        listen(&mut d, 600).0
    };
    let off = heard(&|_| {});
    assert!(off == heard(&|d| d.tap("Beat effects echo")), "none is on");
    let on = heard(&|d| d.tap("Beat effects on"));
    assert!(on != off);
    for (name, by) in [
        ("Beat effects echo", 0.0),
        ("Beat effects reverb", 0.0),
        ("Beat effects trans", 0.0),
        ("Beat effects flanger", 0.0),
        ("Beat effects phaser", 0.0),
        ("Beat effects on channel 2", 0.0),
        ("Beat effects low band", 0.0),
        ("Beat effects mid band", 0.0),
        ("Beat effects high band", 0.0),
        ("Shorten beat effect", 0.0),
        ("Lengthen beat effect", 0.0),
        ("Beat effects level", 60.0),
    ] {
        let moved = heard(&|d| {
            d.tap("Beat effects on");
            match by {
                0.0 => d.tap(name),
                by => d.drag_by(name, vec2(0.0, by)),
            }
        });
        assert!(moved != on, "{name} changes the sound");
    }
    // On an empty channel it has nothing to play; on the master, it all.
    let slot = |to: &'static str| {
        heard(&|d| {
            d.tap("Beat effects on");
            d.tap("Beat effects on channel 2");
            d.tap(to);
        })
    };
    assert!(slot("Beat effects on master") != slot("Beat effects on channel 2"));
}

/// The screen says what the effect goes by: the song's tempo or the one
/// tapped, and the beats chosen.
#[test]
fn mx1_rack_the_screen_says_the_tempo_and_the_beats() {
    let mut d = mixing();
    let says = |d: &Driver| d.node("Beat effects display").value().unwrap().to_owned();
    let song = says(&d);
    assert!(song.starts_with("AUTO ") && song.ends_with(" 1"), "{song}");
    d.tap("Shorten beat effect");
    d.frame(Vec::new());
    assert!(says(&d).ends_with(" 3/4"), "{}", says(&d));
    for _ in 0..9 {
        d.tap("Shorten beat effect");
    }
    d.frame(Vec::new());
    assert!(says(&d).ends_with(" 1/4"), "{}", says(&d));
    // Four taps, 400 ms apart, and back to the song.
    for _ in 0..4 {
        d.tap("Tap beat effects tempo");
        d.idle(24.0 * 1000.0 / 60.0 - 1.0);
    }
    let tapped = says(&d);
    let bpm: f32 = tapped["TAP ".len()..]
        .split(' ')
        .next()
        .unwrap()
        .parse()
        .unwrap();
    assert!(
        tapped.starts_with("TAP ") && (bpm - 150.0).abs() < 20.0,
        "{tapped}"
    );
    d.tap("Automatic beat effects tempo");
    d.frame(Vec::new());
    let bpm = |says: &str| says.split(' ').nth(1).unwrap().to_owned();
    assert!(says(&d).starts_with("AUTO ") && bpm(&says(&d)) == bpm(&song));
}

/// Each sound colour key gives the channel's filter knob its own work, and a
/// second tap gives the filter back.
#[test]
fn mx1_colour_every_key_changes_what_the_filter_knob_does() {
    let heard = |act: &dyn Fn(&mut Driver)| {
        let mut d = mixing();
        d.drag_by("Channel 1 filter", vec2(0.0, 60.0));
        listen(&mut d, 50);
        act(&mut d);
        listen(&mut d, 400).0
    };
    let mut all = vec![heard(&|_| {})];
    for key in ["filter", "sweep", "noise", "dub echo"] {
        let key = format!("Sound colour {key}");
        all.push(heard(&|d| d.tap(&key)));
        let more = heard(&|d| {
            d.tap(&key);
            d.drag_by("Sound colour parameter", vec2(0.0, -60.0));
        });
        assert!(all.last() != Some(&more), "PARAMETER of {key}");
    }
    for (i, one) in all.iter().enumerate() {
        assert!(!all[..i].contains(one), "{i} is its own");
    }
    let twice = heard(&|d| {
        d.tap("Sound colour sweep");
        d.tap("Sound colour sweep");
    });
    assert!(twice == all[0], "none is lit again");
    let mut d = mixing();
    let dark = d.ink("Sound colour sweep").1;
    d.tap("Sound colour sweep");
    d.idle(300.0);
    assert_ne!(d.ink("Sound colour sweep").1, dark);
}
