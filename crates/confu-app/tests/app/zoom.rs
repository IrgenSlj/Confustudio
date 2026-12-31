//! Tests of zoom, pan and the bar: pinch, wheel, fit and the transport keys.

use super::*;

/// D4: the device fits the window. The zoom keys move in and out about
/// its centre; Fit, the fit key and CONFU bring it back. The view is no
/// edit.
#[test]
fn pattern_d4_the_device_zooms_and_comes_back_to_fit() {
    let mut d = Driver::new();
    let song = d.app.session().project().clone();
    let fitted = d.scale();
    let fit = Text::Fit.name();
    assert!(!d.shows(fit), "no Fit at fit");
    let play = d.centre(Text::Play.name());
    d.key("Equal", Modifiers::COMMAND);
    d.frame(Vec::new());
    assert!((d.scale() / fitted - 1.25).abs() < 1e-4, "{}", d.scale());
    let centre = (d.window / 2.0).to_pos2();
    let moved = d.centre(Text::Play.name()) - centre;
    assert!(
        (moved - (play - centre) * 1.25).length() < 0.5,
        "about the centre"
    );
    assert!(d.shows(fit));
    d.key("Minus", Modifiers::COMMAND);
    d.frame(Vec::new());
    assert!((d.scale() - fitted).abs() < 1e-4);
    assert!(!d.shows(fit));
    for back in [0, 1, 2] {
        d.key("Equal", Modifiers::COMMAND);
        d.key("Equal", Modifiers::COMMAND);
        d.frame(Vec::new());
        assert!(d.scale() > fitted * 1.5);
        match back {
            0 => d.tap(fit),
            1 => d.key("Digit0", Modifiers::COMMAND),
            _ => {
                // The wordmark is above the window: a plain wheel no
                // control takes brings the device's top down to it, drawn
                // from the next frame.
                d.frame(vec![Event::MouseWheel {
                    unit: MouseWheelUnit::Point,
                    delta: vec2(0.0, 1000.0),
                    phase: TouchPhase::Move,
                    source: MouseWheelSource::Unknown,
                    modifiers: Modifiers::NONE,
                }]);
                d.frame(Vec::new());
                assert!(d.centre(Text::Confu.name()).y > 0.0);
                d.tap(Text::Confu.name());
            }
        }
        d.frame(Vec::new());
        assert!((d.scale() - fitted).abs() < 1e-4, "back {back}");
        assert!((d.centre(Text::Play.name()) - play).length() < 0.01);
        assert!(!d.shows(fit));
    }
    assert_eq!(*d.app.session().project(), song);
    assert!(!d.can_undo(), "a view is no edit");
}

/// D4: zoomed in, a drag on the bench pans and a double tap there fits,
/// and fitted, zooms in; a drag that starts on a key leaves the view
/// alone, a key's double tap is the key's, and a drag is no tap.
#[test]
fn pattern_d4_the_bench_pans_and_a_double_tap_fits_or_zooms_in() {
    let mut d = Driver::new();
    let fitted = d.scale();
    d.key("Equal", Modifiers::COMMAND);
    let play = d.centre(Text::Play.name());
    // Left of the device, which reaches past the window's top and bottom.
    let bench = pos2(40.0, d.window.y / 2.0);
    d.down(bench);
    for k in 1..=5 {
        d.moved(bench + vec2(0.0, 10.0 * k as f32));
    }
    d.up(bench + vec2(0.0, 50.0));
    d.frame(Vec::new());
    let panned = d.centre(Text::Play.name());
    assert!(
        (panned - play - vec2(0.0, 50.0)).length() < 0.5,
        "{panned:?} from {play:?}"
    );
    let key = d.centre(Text::Fill.name());
    assert!(key.y > 0.0, "on screen");
    d.down(key);
    d.moved(key + vec2(30.0, 30.0));
    d.up(key + vec2(30.0, 30.0));
    d.frame(Vec::new());
    assert!(
        (d.centre(Text::Play.name()) - panned).length() < 0.01,
        "a key holds its finger"
    );
    d.down(bench);
    d.moved(bench + vec2(0.0, 20.0));
    d.up(bench + vec2(0.0, 20.0));
    d.tap_at(bench);
    d.frame(Vec::new());
    assert!(d.scale() > fitted, "a drag then a tap is no double tap");
    d.idle(400.0);
    d.tap_at(bench);
    d.idle(400.0);
    d.tap_at(bench);
    d.frame(Vec::new());
    assert!(d.scale() > fitted, "taps apart are no double tap");
    d.tap_at(bench);
    d.frame(Vec::new());
    assert!((d.scale() - fitted).abs() < 1e-4, "a double tap fits");
    d.idle(400.0);
    let key = d.centre(Text::Fill.name());
    d.tap_at(key);
    d.tap_at(key);
    d.frame(Vec::new());
    assert!(
        (d.scale() - fitted).abs() < 1e-4,
        "a key's double tap is the key's"
    );
    d.idle(400.0);
    d.tap_at(bench);
    d.tap_at(bench);
    d.frame(Vec::new());
    assert!(d.scale() > fitted, "a double tap on bare space zooms in");
}

/// The set's bar: a deck's cross asks to be pressed again before it
/// takes the deck away, and a finger elsewhere takes the question back;
/// a double tap never confirms. The plus drops the kinds of deck to add.
#[test]
fn the_bar_asks_before_it_takes_a_deck_away() {
    let mut d = Driver::new();
    // The bar's area lays itself out unseen on its first frame.
    d.frame(Vec::new());
    let (remove, confirm) = ("Remove PLAYER", "Confirm delete: PLAYER");
    d.tap(remove);
    d.frame(Vec::new());
    assert!(d.shows(confirm), "the cross asks");
    d.tap("GROOVER");
    d.frame(Vec::new());
    assert!(
        d.shows(remove),
        "a finger elsewhere takes the question back"
    );
    d.tap(remove);
    d.frame(Vec::new());
    assert!(
        !d.shows("PLAYER") && !d.shows(&Text::MoveTape.with("PLAYER")),
        "nothing on it but its two answers"
    );
    let half = |d: &Driver, name: &str| d.node(name).bounds().expect("drawn");
    let (delete, cancel) = (half(&d, confirm), half(&d, "Cancel"));
    assert!((delete.x1 - cancel.x0).abs() < 0.1 && delete.x0 < cancel.x0);
    assert!(
        (delete.width() - cancel.width()).abs() < 0.1,
        "half and half"
    );
    d.tap(confirm);
    d.frame(Vec::new());
    assert!(d.shows(confirm), "a double tap does not confirm");
    d.idle(400.0);
    d.tap("Cancel");
    d.frame(Vec::new());
    assert!(d.shows("PLAYER") && !d.shows(confirm));
    d.tap(remove);
    d.frame(Vec::new());
    d.idle(400.0);
    d.tap(confirm);
    d.frame(Vec::new());
    assert!(
        !d.shows("PLAYER") && !d.shows(remove),
        "the deck is gone, and the last cross"
    );
    d.tap("Add a deck");
    d.frame(Vec::new());
    d.tap("+ PLAYER");
    d.frame(Vec::new());
    assert!(
        d.shows("PLAYER") && !d.shows("+ GROOVER"),
        "PL-1 is added and the plus closes"
    );
}

/// The bar is a tape a kind: a row centred on the console, or as near as
/// the plus at its end lets it, whole over a mixer narrower than it. A tape's grip takes it past the others, with
/// a finger or an arrow, and a console still shows from its new place.
#[test]
fn the_tapes_centre_on_the_console_and_their_grips_reorder_them() {
    let mut d = Driver::new();
    d.frame(Vec::new());
    let middle = d.window.x / 2.0;
    let grip = |name: &str| Text::MoveTape.with(name);
    // The first grip and the last tape's end stand as far from its middle.
    let centre = |d: &Driver, first: &str| {
        let end = |name: &str| d.node(name).bounds().expect("drawn");
        (end(&grip(first)).x0 + end("Remove PLAYER").x1) as f32 / 2.0 * d.scale() - middle
    };
    let off = centre(&d, "GROOVER");
    let end = |name: &str| d.node(name).bounds().expect("drawn");
    let left = (end("Add a deck").x0 - end("Remove PLAYER").x1) as f32 * d.scale();
    // In the middle, or as near as the plus at the console's end lets them.
    assert!(off.abs() < 8.0 || off < 0.0 && left < 24.0, "{off}, {left}");
    d.tap("MIXER");
    d.frame(Vec::new());
    assert!(d.on("MIXER"), "the mixer is on the bench");
    assert!((centre(&d, "GROOVER") - off).abs() < 1.0, "on the mixer");
    let order = |d: &Driver| {
        let mut at = ["GROOVER", "PLAYER", "MIXER"].map(|name| (d.centre(name).x as i32, name));
        at.sort_unstable();
        at.map(|(_, name)| name)
    };
    let past = d.centre("GROOVER").x - d.centre("MIXER").x - 20.0;
    d.drag(&grip("MIXER"), past);
    d.frame(Vec::new());
    assert_eq!(order(&d), ["MIXER", "GROOVER", "PLAYER"]);
    d.focus_on(&grip("GROOVER"));
    d.key("ArrowRight", Modifiers::NONE);
    d.frame(Vec::new());
    assert_eq!(order(&d), ["MIXER", "PLAYER", "GROOVER"]);
    // A short pull puts it back, and it brings up no console.
    d.drag(&grip("PLAYER"), 12.0);
    d.frame(Vec::new());
    assert_eq!(order(&d), ["MIXER", "PLAYER", "GROOVER"]);
    assert!(d.on("MIXER") && !d.on("PLAYER"));
    d.tap("GROOVER");
    d.frame(Vec::new());
    assert!(d.on("GROOVER"));
}

/// With two of a kind, a button beside the screen goes from one to the
/// other; with one, or on the mixer, there is none.
#[test]
fn a_button_beside_the_screen_switches_between_two_of_a_kind() {
    let mut d = Driver::sized(vec2(1400.0, 900.0));
    d.frame(Vec::new());
    let switches = |d: &Driver| {
        (d.nodes.iter())
            .filter_map(|(_, n)| d.name(n))
            .filter(|n| n.starts_with("Switch to "))
            .collect::<Vec<_>>()
    };
    assert!(switches(&d).is_empty(), "one of each");
    for (kind, first, second) in [
        ("+ GROOVER", "GROOVER A", "GROOVER B"),
        ("+ PLAYER", "PLAYER 1", "PLAYER 2"),
    ] {
        d.tap("Add a deck");
        d.frame(Vec::new());
        d.tap(kind);
        d.frame(Vec::new());
        assert!(d.on(second), "the new one shows");
        for (from, to) in [(second, first), (first, second)] {
            assert_eq!(switches(&d), [format!("Switch to {to}")], "on {from}");
            d.tap(&format!("Switch to {to}"));
            d.frame(Vec::new());
            assert!(d.on(to));
        }
    }
    d.tap("MIXER");
    d.frame(Vec::new());
    assert!(switches(&d).is_empty(), "none on the mixer");
}

/// A pan moves a board-drawn face without building it again; a zoom
/// builds it once more.
#[test]
fn a_pan_moves_a_face_without_building_it_again() {
    use confu_app::product::{give, painted};
    assert!(give(
        "pl1",
        include_str!("../../../../assets/boards/pl1.json")
    ));
    let controls = include_str!("../../../../assets/boards/pl1-controls.json");
    assert!(give("pl1-controls", controls));
    let mut d = Driver::new();
    // The bar's area lays itself out unseen on its first frame.
    d.frame(Vec::new());
    d.tap("PLAYER");
    d.key("Equal", Modifiers::COMMAND);
    d.frame(Vec::new());
    let built = painted();
    assert!(built > 0, "PL-1's face is drawn");
    // Left of the device, which reaches past the window's top and bottom.
    let bench = pos2(40.0, d.window.y / 2.0);
    d.down(bench);
    for k in 1..=5 {
        d.moved(bench + vec2(0.0, 10.0 * k as f32));
    }
    d.up(bench + vec2(0.0, 50.0));
    d.frame(Vec::new());
    assert_eq!(painted(), built, "a pan moves the face");
    d.key("Equal", Modifiers::COMMAND);
    d.frame(Vec::new());
    assert_eq!(painted(), built + 1, "a zoom paints it afresh");
}

#[test]
fn perf_resize_keeps_face() {
    use confu_app::product::painted;

    let mut d = Driver::sized(vec2(1024.0, 780.0));
    d.frame(Vec::new());
    d.tap("MIXER");
    d.frame(Vec::new());
    let built = painted();
    assert!(d.shows("Channel 1 fader"));
    let before = d.centre("Channel 1 fader");
    for height in 781..=800 {
        d.window.y = height as f32;
        d.frame(Vec::new());
    }
    let compact_builds = painted() - built;
    assert!(d.centre("Channel 1 fader").distance(before) > 2.0);

    d.window = vec2(414.0, 660.0);
    d.frame(Vec::new());
    let stretched = painted();
    let stretched_builds = stretched - built - compact_builds;
    for height in 661..=670 {
        d.window.y = height as f32;
        d.frame(Vec::new());
    }
    let steady_stretched_builds = painted() - stretched;

    let before_tall = painted();
    d.window = vec2(414.0, 2000.0);
    d.frame(Vec::new());
    let tall_builds = painted() - before_tall;
    assert!(d.shows("Channel 1 fader"));
    for height in 2001..=2020 {
        d.window.y = height as f32;
        d.frame(Vec::new());
    }
    assert_eq!(
        (
            compact_builds,
            stretched_builds,
            steady_stretched_builds,
            tall_builds,
            painted() - before_tall - tall_builds,
        ),
        (0, 1, 0, 1, 0),
        "face builds in compact, crossing to stretched, in stretched, crossing to tall, and in tall"
    );
    let value = d.node("Channel 1 fader").numeric_value().unwrap();
    d.drag_by("Channel 1 fader", vec2(0.0, 15.0));
    assert!(d.node("Channel 1 fader").numeric_value().unwrap() < value);
}

/// D4: two fingers on the bench pinch the device about them, the point
/// between them staying put; Ctrl and the wheel zoom about the pointer.
#[test]
fn pattern_d4_a_pinch_and_the_wheel_zoom_about_the_fingers() {
    let mut d = Driver::new();
    let fitted = d.scale();
    // On the plain part above the strip's keys, whatever the middle shows,
    // one finger above the other: a wide window holds the device still
    // across for the first zooms. Each step zooms half the fit again, past
    // the few where it keeps its side keys in view.
    let (a, b) = (pos2(512.0, 236.0), pos2(512.0, 316.0));
    let pin = d.centre(Text::Play.name());
    d.fingers(&[(10, Phase::Down, a), (11, Phase::Down, b)]);
    for k in 1..=4 {
        let spread = 20.0 * k as f32;
        d.fingers(&[
            (10, Phase::Move, a - vec2(0.0, spread)),
            (11, Phase::Move, b + vec2(0.0, spread)),
        ]);
    }
    d.fingers(&[
        (10, Phase::Up, a - vec2(0.0, 80.0)),
        (11, Phase::Up, b + vec2(0.0, 80.0)),
    ]);
    d.frame(Vec::new());
    let zoom = d.scale() / fitted;
    assert!((zoom - 240.0 / 80.0).abs() < 1e-3, "{zoom}");
    let about = pos2(512.0, 276.0);
    let moved = d.centre(Text::Play.name()) - about;
    assert!(
        (moved - (pin - about) * zoom).length() < 1.0,
        "about the fingers"
    );

    // Off centre, though not so far that the device's edge would leave
    // more bench than the margin.
    let mut d = Driver::new();
    let at = pos2(600.0, 300.0);
    let pin = d.centre(Text::Play.name());
    let wheel = |dy| Event::MouseWheel {
        unit: MouseWheelUnit::Point,
        delta: vec2(0.0, dy),
        phase: TouchPhase::Move,
        source: MouseWheelSource::Unknown,
        modifiers: Modifiers::COMMAND,
    };
    d.frame(vec![Event::PointerMoved(at), wheel(100.0)]);
    let zoom = d.scale() / fitted;
    assert!((zoom - 1.0_f32.exp()).abs() < 1e-3, "{zoom}");
    let moved = d.centre(Text::Play.name()) - at;
    assert!(
        (moved - (pin - at) * zoom).length() < 1.0,
        "about the pointer"
    );
    d.frame(vec![wheel(-400.0)]);
    assert!((d.scale() - fitted).abs() < 1e-4, "out past fit is fit");
}

/// D4: a narrow window keeps a band below the device for Zoom in, which
/// moves in by half; Zoom in goes once the closest zoom is reached.
#[test]
fn pattern_d4_a_narrow_window_has_a_zoom_key() {
    let mut d = Driver::sized(vec2(600.0, 900.0));
    // A key's first frame only measures it.
    d.frame(Vec::new());
    let fitted = d.scale();
    let zoom_in = Text::ZoomIn.name();
    let key = d.centre(zoom_in);
    assert!(key.y > d.window.y - 52.0, "{key:?} in the band");
    let device = d.centre(Text::Confu.name());
    assert!(device.y < key.y);
    d.tap(zoom_in);
    d.frame(Vec::new());
    assert!((d.scale() / fitted - 1.5).abs() < 1e-4);
    while d.shows(zoom_in) {
        d.tap(zoom_in);
        d.frame(Vec::new());
    }
    assert!(
        (d.scale() / fitted - 4.0).abs() < 1e-4,
        "{}",
        d.scale() / fitted
    );
    assert!(!Driver::new().shows(zoom_in), "a wide window has the room");
}

/// D4: the transport keys stand down the screen's left, Play over Stop,
/// each a thumb target; the tempo sits under the screen. Play sounds on
/// the press and reads Pause while the song plays.
#[test]
fn pattern_d4_the_transport_keys_stand_down_the_screen() {
    let mut d = Driver::new();
    let bounds = |d: &Driver, label: &str| d.node(label).bounds().expect("bounds");
    let play = bounds(&d, Text::Play.name());
    let stop = bounds(&d, Text::Stop.name());
    assert!(play.height() >= 56.0 && play.width() >= 100.0, "{play:?}");
    let same = |a: f64, b: f64| (a - b).abs() < 0.01;
    assert!(
        same(play.x0, stop.x0) && same(play.width(), stop.width()),
        "one column"
    );
    assert!(same(play.height(), stop.height()), "one size");
    assert!(stop.y0 > play.y1, "Play over Stop");
    assert!(bounds(&d, Text::Tempo.name()).y0 > stop.y1 + stop.height() * 2.0);
    assert!(
        bounds(&d, Text::Confu.name()).y1 < play.y0,
        "the wordmark heads it"
    );
    let at = d.centre(Text::Play.name());
    d.down(at);
    assert!(d.playing(), "on the press");
    d.up(at);
    let named = |d: &Driver, label: &str| {
        d.nodes
            .iter()
            .any(|(_, n)| d.name(n).as_deref() == Some(label))
    };
    assert!(named(&d, Text::Pause.name()) && !named(&d, Text::Play.name()));
    d.tap(Text::Stop.name());
    assert!(!d.playing());
}

#[test]
fn studio_views_scroll_live_faces_at_the_same_scale() {
    use confu_app::product::painted;

    let mut d = Driver::sized(vec2(1000.0, 900.0));
    d.frame(Vec::new());
    d.tap("MIXER");
    d.frame(Vec::new());
    d.tap("Decks");
    d.frame(Vec::new());
    assert!(d.shows("Console") && d.shows(Text::Play.name()));
    assert!(d.shows("Channel 1 fader") && d.shows("Jog weight"));
    let overview = d.scale();
    d.tap(Text::ZoomIn.name());
    d.frame(Vec::new());
    let close = d.scale();
    assert!(close > overview);
    let at = d.centre("Channel 1 fader");
    let value = d.node("Channel 1 fader").numeric_value().unwrap();
    let dy = if value > 0.5 { 25.0 } else { -25.0 };
    d.drag_by("Channel 1 fader", vec2(0.0, dy));
    let adjusted = d.node("Channel 1 fader").numeric_value().unwrap();
    assert!(
        (adjusted - value).abs() > 0.03,
        "the finger moved the fader"
    );
    assert_eq!(d.centre("Channel 1 fader"), at, "the stage stayed put");

    let count = painted();
    d.tap("PLAYER");
    d.frame(Vec::new());
    assert_eq!(d.scale(), close);
    d.focus_on("Jog weight");
    assert_eq!(d.focused().as_deref(), Some("Jog weight"));
    d.tap("MIXER");
    d.frame(Vec::new());
    assert_eq!(d.node("Channel 1 fader").numeric_value(), Some(adjusted));
    assert_eq!(painted(), count, "bar scroll reuses the warmed faces");

    d.tap(Text::Fit.name());
    d.frame(Vec::new());
    assert_eq!(d.scale(), overview);
    assert!(d.shows("Jog weight") && d.shows("Channel 1 fader"));
    d.tap("Console");
    d.frame(Vec::new());
    assert!(d.shows("Decks") && d.shows("Channel 1 fader"));
    assert!(!d.shows("Jog weight"));
}

#[test]
fn studio_views_move_shared_groovebox_controls_to_the_picked_face() {
    let mut d = Driver::sized(vec2(1200.0, 900.0));
    d.frame(Vec::new());
    d.tap("Add a deck");
    d.frame(Vec::new());
    d.tap("+ GROOVER");
    d.frame(Vec::new());
    assert!(d.on("GROOVER B"));
    d.tap("Decks");
    d.frame(Vec::new());

    let play_on_third = d.centre(Text::Play.name());
    d.tap("Show GROOVER A");
    d.frame(Vec::new());
    assert!(d.on("GROOVER A"));
    assert!(d.centre(Text::Play.name()).x < play_on_third.x);
    d.tap(Text::Play.name());
    assert!(d.playing());
    d.tap("Show GROOVER B");
    d.frame(Vec::new());
    assert_eq!(d.centre(Text::Pause.name()), play_on_third);
    assert!(d.playing());
}

/// The square key over the switch key shows two of a kind side by side,
/// both live, under one tape that names them; the one key in their place
/// goes back to the one that was on show.
#[test]
fn the_switch_key_expands_to_two_consoles_and_back() {
    let mut d = Driver::sized(vec2(1800.0, 900.0));
    d.frame(Vec::new());
    d.tap("Add a deck");
    d.frame(Vec::new());
    d.tap("+ PLAYER");
    d.frame(Vec::new());
    let (pair, back) = (Text::ShowPair.name(), Text::Minimize.name());
    let jogs = |d: &Driver| {
        (d.nodes.iter())
            .filter(|(_, n)| d.name(n).as_deref() == Some("Jog weight"))
            .count()
    };
    let (one, single) = (d.scale(), jogs(&d));
    assert!(single == 1 && !d.shows(back) && d.on("PLAYER 2"));
    d.tap(pair);
    d.frame(Vec::new());
    assert_eq!(jogs(&d), 2, "both players");
    assert!(d.on("PLAYER 1 + 2") && !d.shows(pair) && !d.shows("Switch to PLAYER 1"));
    // Here both fit as large as one alone.
    assert!(!d.shows("Channel 1 fader") && (d.scale() - one).abs() < 1e-4);
    assert!(d.shows("Decks"), "one kind of console still");
    d.tap(back);
    d.frame(Vec::new());
    assert_eq!((jogs(&d), d.scale()), (1, one));
    assert!(d.on("PLAYER 2") && d.shows(pair));
    // A console with no other of its kind shows alone, and so does the
    // last of a kind.
    d.tap(pair);
    d.frame(Vec::new());
    d.tap("GROOVER");
    d.frame(Vec::new());
    assert_eq!(d.scale(), one);
    d.tap("PLAYER 2");
    d.frame(Vec::new());
    d.tap("Remove PLAYER 2");
    d.frame(Vec::new());
    d.idle(400.0);
    d.tap("Confirm delete: PLAYER 2");
    d.frame(Vec::new());
    assert!(d.scale() == one && !d.shows(pair));
}

/// P4: zoomed in, the bench's keys lie over the device. They go while a
/// finger plays the pads and come back a second after the last one lifts.
#[test]
fn the_zoom_keys_make_way_for_a_finger_on_the_pads() {
    let mut d = Driver::sized(vec2(390.0, 664.0));
    d.frame(Vec::new());
    d.tap(Text::ZoomIn.name());
    d.frame(Vec::new());
    let keys = [Text::Fit, Text::ZoomIn, Text::DecksView].map(|t| t.name());
    let shown = |d: &Driver| keys.map(|k| d.shows(k));
    assert_eq!(shown(&d), [true; 3]);
    let pad = d.centre("Step 6");
    d.fingers(&[(1, Phase::Down, pad)]);
    d.frame(Vec::new());
    assert_eq!(shown(&d), [false; 3], "a finger plays");
    d.later(3000.0);
    assert_eq!(shown(&d), [false; 3], "for as long as it holds");
    d.fingers(&[(1, Phase::Up, pad)]);
    d.later(900.0);
    assert_eq!(shown(&d), [false; 3], "between two hits");
    d.later(200.0);
    d.frame(Vec::new());
    assert_eq!(shown(&d), [true; 3]);
}

/// Two side by side leave no bench beside them for DECKS and ZOOM IN: they
/// keep a band for them below, as one alone in a narrow window does.
#[test]
fn the_zoom_keys_cover_no_key_of_a_pair() {
    let mut d = Driver::sized(vec2(1400.0, 900.0));
    d.frame(Vec::new());
    d.tap("Add a deck");
    d.frame(Vec::new());
    d.tap("+ PLAYER");
    d.frame(Vec::new());
    d.tap(Text::ShowPair.name());
    d.frame(Vec::new());
    let edges = |d: &Driver, name: &str| {
        let all = d
            .nodes
            .iter()
            .filter(|(_, n)| d.name(n).as_deref() == Some(name));
        let all = all.map(|(_, n)| n.bounds().expect("drawn"));
        all.map(|b| (b.y0 as f32, b.y1 as f32))
            .fold((f32::MAX, 0.0_f32), |a, b| (a.0.min(b.0), a.1.max(b.1)))
    };
    let (keys, cues) = (edges(&d, Text::ZoomIn.name()), edges(&d, "Hot cue H"));
    assert!(keys.0 >= cues.1, "{keys:?} over {cues:?}");
}

/// From two groovers straight to two players, which stand closer: the
/// bench fits them as it does from one player.
#[test]
fn one_pair_after_another_fits_the_bench() {
    let mut d = Driver::sized(vec2(1100.0, 900.0));
    d.frame(Vec::new());
    for kind in ["+ GROOVER", "+ PLAYER"] {
        d.tap("Add a deck");
        d.frame(Vec::new());
        d.tap(kind);
        d.frame(Vec::new());
    }
    d.tap(Text::ShowPair.name());
    d.frame(Vec::new());
    let players = d.scale();
    d.tap("GROOVER B");
    d.frame(Vec::new());
    assert!(d.on("GROOVER A + B"));
    assert_eq!(d.scale(), players, "one gap between any two");
    d.tap("PLAYER 2");
    d.frame(Vec::new());
    assert!(d.on("PLAYER 1 + 2"));
    assert_eq!(d.scale(), players);
}

/// At the size a console has alone, several scroll along the row and never
/// up and down, however the wheel or the fingers stray: a swipe keeps to
/// the row over any control, and fingers that scroll hold the size. One
/// zoom further in, they go both ways. The tapes keep one size against the
/// consoles: here, as large as over one alone.
#[test]
fn the_decks_view_scrolls_along_the_row_and_never_up_and_down() {
    let mut d = Driver::sized(vec2(490.0, 899.0));
    d.frame(Vec::new());
    let tape = |d: &Driver| {
        let b = d.node("MIXER").bounds().expect("a tape");
        (b.x1 - b.x0) as f32 * d.scale()
    };
    let (alone, paper) = (d.scale(), tape(&d));
    d.tap("Decks");
    d.frame(Vec::new());
    assert!(d.scale() < alone);
    let part = tape(&d) / paper;
    let consoles = d.scale() / alone;
    assert!((part - consoles).abs() < 0.03, "{part} of {consoles}");
    d.tap(Text::ZoomIn.name());
    d.frame(Vec::new());
    let held = |d: &Driver| (d.scale() - alone).abs() < 1e-4;
    assert!(held(&d), "as large as alone");
    assert!((tape(&d) - paper).abs() < 0.5, "{} not {paper}", tape(&d));

    let play = |d: &Driver| d.centre(Text::Play.name());
    let rest = play(&d);
    let sound = d.app.session().project().clone();
    // Over a knob, setting out sideways and ending in a slant.
    let knob = d.centre("Tempo");
    for by in [vec2(-20.0, 3.0), vec2(-9.0, -8.0), vec2(-2.0, -7.0)] {
        d.wheel(knob, by);
    }
    d.frame(Vec::new());
    let near = |at: Pos2, to: Pos2| (at - to).length() < 0.5;
    assert!(near(play(&d), rest - vec2(31.0, 0.0)), "{:?}", play(&d));
    assert_eq!(*d.app.session().project(), sound, "no knob turned");

    // Two fingers on the bench under the console, never quite level.
    let (a, b) = (pos2(60.0, 880.0), pos2(200.0, 880.0));
    d.fingers(&[(1, Phase::Down, a), (2, Phase::Down, b)]);
    for (x, stray) in [(8.0, 3.0), (20.0, -4.0), (31.0, 5.0)] {
        d.fingers(&[
            (1, Phase::Move, a + vec2(x, stray)),
            (2, Phase::Move, b + vec2(x + stray, -9.0)),
        ]);
    }
    d.fingers(&[(1, Phase::Up, a), (2, Phase::Up, b)]);
    d.frame(Vec::new());
    assert!(held(&d), "the fingers hold the size");
    assert!((play(&d).y - rest.y).abs() < 0.01, "{:?}", play(&d));
    assert!((play(&d).x - rest.x).abs() < 5.0, "and take the row along");

    d.tap(Text::ZoomIn.name());
    d.frame(Vec::new());
    assert!(d.scale() > alone * 1.2);
    let close = play(&d);
    d.idle(300.0);
    d.wheel(pos2(2.0, 2.0), vec2(10.0, -30.0));
    d.frame(Vec::new());
    assert!(near(play(&d), close + vec2(10.0, -30.0)), "both ways");
}

/// Two of a kind side by side wear two bodies, the groovebox drawn once and
/// repeated among them.
#[test]
fn two_of_a_kind_side_by_side_wear_two_bodies() {
    let mut d = Driver::sized(vec2(1400.0, 900.0));
    d.app.theme(STAGE);
    d.frame(Vec::new());
    for kind in ["+ GROOVER", "+ PLAYER"] {
        d.tap("Add a deck");
        d.frame(Vec::new());
        d.tap(kind);
        d.frame(Vec::new());
    }
    // Where the second body's colour is painted, across, in pixels: the one
    // drawn to be repeated may be a few steps of 255 off it. In the dark
    // look, for the bright one's orange is on every console's lamps too.
    let second = Color32::from_rgb(0x00, 0x28, 0x18);
    let body = |c: Color32| {
        let off = |i: usize| c.to_array()[i].abs_diff(second.to_array()[i]);
        (0..4).all(|i| off(i) <= 3)
    };
    let across = |d: &Driver| {
        let meshes = d.painted.iter().filter_map(|p| match &p.primitive {
            egui::epaint::Primitive::Mesh(mesh) => Some(&mesh.vertices),
            _ => None,
        });
        let drawn = meshes.flatten().filter(|v| body(v.color));
        let scale = d.scale();
        drawn.fold(egui::Rangef::NOTHING, |r, v| {
            let x = v.pos.x * scale;
            egui::Rangef::new(r.min.min(x), r.max.max(x))
        })
    };
    for kind in ["PLAYER 2", "GROOVER B"] {
        if !d.on(kind) {
            d.tap(kind);
            d.frame(Vec::new());
        }
        assert!(across(&d).contains(700.0), "{kind} alone");
        d.tap(Text::ShowPair.name());
        d.frame(Vec::new());
        let right = across(&d);
        assert!(
            right.min > 690.0 && right.span() > 500.0,
            "{kind}: {right:?}"
        );
        d.tap(Text::Minimize.name());
        d.frame(Vec::new());
    }
}

/// Two of each deck take no tape from its place: not a switch to another
/// console, nor to the other of a kind, nor two side by side.
#[test]
fn no_tape_moves_when_another_console_shows() {
    let mut d = Driver::sized(vec2(1400.0, 900.0));
    d.frame(Vec::new());
    for kind in ["+ GROOVER", "+ PLAYER"] {
        d.tap("Add a deck");
        d.frame(Vec::new());
        d.tap(kind);
        d.frame(Vec::new());
    }
    // Where each tape's grip is, by its kind.
    let grips = |d: &Driver| {
        ["GROOVER", "PLAYER", "MIXER"].map(|kind| {
            let grip = Text::MoveTape.with(kind);
            let names = d.nodes.iter().filter_map(|(_, n)| d.name(n));
            let name = names.into_iter().find(|n| n.starts_with(&grip));
            d.centre(&name.expect("its grip"))
        })
    };
    let stay = |d: &Driver, at: [Pos2; 3], says: &str| {
        for (was, now) in at.into_iter().zip(grips(d)) {
            assert!((now - was).length() < 0.5, "{says}: {was} to {now}");
        }
    };
    let at = grips(&d);
    for to in [
        "Switch to PLAYER 1",
        "MIXER",
        "GROOVER B",
        "Switch to GROOVER A",
    ] {
        d.tap(to);
        d.frame(Vec::new());
        stay(&d, at, to);
    }
    d.tap(Text::ShowPair.name());
    d.frame(Vec::new());
    stay(&d, at, "two side by side");
}

/// On a phone the row is wider than its room beside the plus: it is
/// cropped, slides under a finger on a tape and holds there whichever
/// console shows; the keyboard brings a tape into it. The plus stays whole
/// at the console's right end.
#[test]
fn a_row_of_tapes_wider_than_the_console_slides_and_stays() {
    let mut d = Driver::sized(vec2(390.0, 844.0));
    d.frame(Vec::new());
    let grip = Text::MoveTape.with("GROOVER");
    let place = |d: &Driver| d.centre("PLAYER").x;
    let ends = |d: &Driver| {
        let end = |name: &str| d.node(name).bounds().expect("drawn");
        let (left, right) = (end(&grip).x0 as f32, end("Add a deck").x1 as f32);
        (left * d.scale(), right * d.scale())
    };
    let console = d.node("Clear").bounds().expect("drawn").x1 as f32 * d.scale();
    let (left, plus) = ends(&d);
    assert!(left < 12.0, "cropped: {left}");
    assert!(
        plus > console && plus < console + 14.0,
        "{plus} by {console}"
    );

    let (was, on) = (place(&d), d.centre("PLAYER"));
    d.fingers(&[(1, Phase::Down, on)]);
    for k in 1..=4 {
        d.fingers(&[(1, Phase::Move, on - vec2(4.0 * k as f32, 0.0))]);
    }
    d.fingers(&[(1, Phase::Up, on - vec2(16.0, 0.0))]);
    d.frame(Vec::new());
    assert!(!d.on("PLAYER"), "a slide is no tap");
    let slid = place(&d);
    assert!((slid - was + 16.0).abs() < 1.0, "{was} to {slid}");
    assert_eq!(ends(&d).1, plus, "the plus stays");
    for console in ["PLAYER", "MIXER"] {
        d.tap(console);
        d.frame(Vec::new());
        assert!(d.on(console));
        assert!((place(&d) - slid).abs() < 0.5, "{console} moved the row");
    }
    d.focus_on(&grip);
    d.frame(Vec::new());
    d.frame(Vec::new());
    let (left, right) = ends(&d);
    assert!(left > 0.0, "in whole: {left} to {right}");
}

/// Where the whole set shows, each console has its tape in its middle on
/// its top edge, at every zoom, and its own plus; the keys below stand in
/// a band no console reaches, and one gear shows.
#[test]
fn each_console_of_the_decks_view_has_its_tape_and_the_keys_their_band() {
    for window in [vec2(1920.0, 906.0), vec2(493.0, 907.0)] {
        let mut d = Driver::sized(window);
        d.frame(Vec::new());
        d.tap("Decks");
        d.frame(Vec::new());
        for zoom in ["whole", "near"] {
            let on = d.centre("PLAYER").x;
            // From its first page key to AUTO CUE: its padding inside
            // its two edges.
            let edge = |name: &str| d.node(name).bounds().expect("drawn");
            let middle = (edge("Deck page").x0 + edge("Auto cue").x1) as f32 / 2.0 * d.scale();
            assert!((on - middle).abs() < 2.0, "{zoom}: {on} over {middle}");
            let gears = (d.nodes.iter())
                .filter(|(_, n)| d.name(n).as_deref() == Some(Text::ShowSettings.name()))
                .count();
            assert_eq!(gears, 1);
            let keys = d.centre("Console").y;
            let foot = d.node("Hot cue H").bounds().expect("drawn").y1 as f32 * d.scale();
            assert!(foot + 10.0 < keys, "{zoom}: {foot} over {keys}");
            if window.x > 500.0 {
                // The whole set is as large here as one alone.
                break;
            }
            // Its tape goes to it.
            d.tap("PLAYER");
            d.idle(500.0);
        }
    }
}

/// A tape dragged in the decks view takes its console along the row while
/// the finger is down, past the others once it pushes over their middle;
/// the plus beside a tape puts a deck there; an arrow moves one place.
#[test]
fn a_dragged_tape_takes_its_console_along() {
    let mut d = Driver::sized(vec2(1920.0, 906.0));
    d.frame(Vec::new());
    d.tap("Decks");
    d.frame(Vec::new());
    let order = |d: &Driver, names: &[&str]| {
        let mut at: Vec<_> = (names.iter())
            .map(|name| (d.centre(name).x as i32, name.to_string()))
            .collect();
        at.sort_unstable();
        at.into_iter().map(|(_, name)| name).collect::<Vec<_>>()
    };
    let set = ["GROOVER", "MIXER", "PLAYER"];
    assert_eq!(order(&d, &set), set);
    let (from, jog) = (d.centre("PLAYER"), d.centre("Jog wheel").x);
    d.down(from);
    for k in 1..=4 {
        d.moved(from - vec2(110.0 * k as f32, 0.0));
    }
    d.frame(Vec::new());
    assert!(
        (d.centre("Jog wheel").x - (jog - 440.0)).abs() < 1.0,
        "the console goes with the finger"
    );
    assert_eq!(order(&d, &set), ["GROOVER", "PLAYER", "MIXER"]);
    d.up(from - vec2(440.0, 0.0));
    d.frame(Vec::new());
    assert_eq!(order(&d, &set), ["GROOVER", "PLAYER", "MIXER"]);
    assert!(d.on("GROOVER"), "a drag is no press");
    assert!(d.centre("Channel 1 fader").x > d.centre("Jog wheel").x);
    d.focus_on(&Text::MoveTape.with("MIXER"));
    d.key("ArrowLeft", Modifiers::NONE);
    d.frame(Vec::new());
    assert_eq!(order(&d, &set), set);
    d.tap("Add a deck beside GROOVER");
    d.frame(Vec::new());
    d.tap("+ PLAYER");
    d.frame(Vec::new());
    let set = ["GROOVER", "PLAYER 2", "MIXER", "PLAYER 1"];
    assert_eq!(order(&d, &set), set);
}
