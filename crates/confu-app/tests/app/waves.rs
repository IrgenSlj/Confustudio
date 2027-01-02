//! Fingers on the waves of a player's screen.

use crate::Driver;
use crate::deck::{decks, load, player};
use confu_surface::Phase;
use confu_widgets::strings::Text;
use egui::{Pos2, Vec2, pos2, vec2};

/// Points a second of a close wave shows at first.
const SECOND: f32 = 96.0;

/// A player with a take in, paused at its start.
fn loaded() -> Driver {
    let mut d = player();
    load(&mut d);
    d.hear(4_800);
    d.frame(Vec::new());
    d
}

fn head(d: &Driver, deck: usize) -> f64 {
    f64::from(decks(d)[deck].head) / 48_000.0
}

/// The middle of the close wave.
fn close(d: &Driver) -> Pos2 {
    d.centre(Text::WavesNear.name())
}

/// `t` of the way along the whole wave of the DECK page, which lies under the
/// close one and is as wide.
fn whole(d: &Driver, t: f32) -> Pos2 {
    let r = d.node(Text::WavesNear.name()).bounds().expect("a place");
    let unit = r.height() as f32 / 202.0;
    let x = r.x0 as f32 + t * r.width() as f32;
    pos2(x, r.y1 as f32 + 47.0 * unit) * d.scale()
}

/// A finger lands at `at`, is taken past the slop, then `by` points on.
fn drag(d: &mut Driver, finger: u64, at: Pos2, by: f32) -> Pos2 {
    let off = at + vec2(9.0 * by.signum(), 0.0);
    let to = off + vec2(by * d.scale(), 0.0);
    d.fingers(&[(finger, Phase::Down, at)]);
    d.fingers(&[(finger, Phase::Move, off)]);
    d.fingers(&[(finger, Phase::Move, to)]);
    to
}

fn across(d: &Driver) -> String {
    d.node(Text::WavesNear.name()).value().unwrap().to_owned()
}

/// How far up the whole wave the mark under the finger at `at` stands, from 0
/// to 1: none without one.
fn mark(d: &Driver, at: Pos2) -> Option<f32> {
    let ink = confu_widgets::style::colour(d.app.tokens().colours.screen_ink);
    let half = 33.5 / 202.0 * d.node(Text::WavesNear.name()).bounds()?.height() as f32;
    let at = at / d.scale();
    let near = |p: &Pos2| (p.x - at.x).abs() < 2.0 && (p.y - at.y).abs() < half + 1.0;
    (d.painted().iter())
        .filter_map(|p| match &p.primitive {
            egui::epaint::Primitive::Mesh(mesh) => Some(&mesh.vertices),
            _ => None,
        })
        .flatten()
        .filter(|v| v.color == ink && near(&v.pos))
        .map(|v| (at.y + half - v.pos.y) / (2.0 * half))
        .reduce(f32::max)
}

/// Opens the fader of player 1, on the mixer's second channel.
fn on_air(d: &mut Driver) {
    d.tap("MIXER");
    d.frame(Vec::new());
    d.drag_by("Channel 2 fader", vec2(0.0, -300.0));
    d.tap("PLAYER");
    d.frame(Vec::new());
}

/// Paused, the wave stays under the finger: to the left the track goes on,
/// to the right it goes back, and it stays where it was let go.
#[test]
fn studio_wave_touch_a_paused_track_stays_under_the_finger() {
    let mut d = loaded();
    let at = close(&d);
    assert_eq!(head(&d, 0), 0.0);
    let to = drag(&mut d, 1, at, -2.0 * SECOND);
    d.hear(48_000);
    assert!((head(&d, 0) - 2.0).abs() < 0.008, "{}", head(&d, 0));
    let to = to + vec2(0.5 * SECOND * d.scale(), 0.0);
    d.fingers(&[(1, Phase::Move, to)]);
    d.hear(48_000);
    assert!((head(&d, 0) - 1.5).abs() < 0.008, "{}", head(&d, 0));
    d.fingers(&[(1, Phase::Up, to)]);
    d.hear(48_000);
    let rest = head(&d, 0);
    assert!((rest - 1.5).abs() < 0.008, "{rest}");
    d.hear(48_000);
    assert_eq!(head(&d, 0), rest);

    // A finger that only touches it moves nothing.
    d.fingers(&[(1, Phase::Down, at)]);
    d.fingers(&[(1, Phase::Move, at + vec2(7.0, 0.0))]);
    d.hear(4_800);
    d.fingers(&[(1, Phase::Up, at)]);
    d.hear(48_000);
    assert_eq!(head(&d, 0), rest);
}

/// While the deck plays the same finger only nudges its timing: the track
/// plays on a little faster or slower, then at its own speed.
#[test]
fn studio_wave_touch_a_playing_track_is_nudged_and_plays_on() {
    let mut d = loaded();
    d.tap("Play or pause deck");
    d.hear(24_000);
    let ran = |d: &mut Driver| {
        let from = head(d, 0);
        d.hear(24_000);
        head(d, 0) - from
    };
    assert!((ran(&mut d) - 0.5).abs() < 1.0e-4);
    for (by, faster) in [(-0.4 * SECOND, true), (0.4 * SECOND, false)] {
        let at = close(&d);
        let to = drag(&mut d, 1, at, by);
        let nudged = ran(&mut d) - 0.5;
        assert_eq!(nudged > 0.0, faster, "{nudged}");
        assert!((0.005..0.1).contains(&nudged.abs()), "{nudged}");
        d.fingers(&[(1, Phase::Up, to)]);
        d.hear(48_000);
        assert!((ran(&mut d) - 0.5).abs() < 1.0e-4, "its own speed again");
    }
}

/// In reverse the wave runs the other way, and still goes with the finger.
#[test]
fn studio_wave_touch_a_reversed_track_stays_under_the_finger_too() {
    let mut d = loaded();
    let at = whole(&d, 0.5);
    d.tap_at(at);
    d.hear(48_000);
    let lever = d.centre("Playback direction");
    d.down(lever);
    d.moved(lever + vec2(0.0, 60.0));
    d.up(lever + vec2(0.0, 60.0));
    d.hear(48_000);
    let from = head(&d, 0);
    let at = close(&d);
    drag(&mut d, 1, at, -SECOND);
    d.hear(48_000);
    let by = head(&d, 0) - from;
    assert!((by - 1.0).abs() < 0.008, "{by}");
}

/// Two fingers bring the wave nearer by steps and take no track along. The
/// one left on the glass does nothing until it lifts.
#[test]
fn studio_wave_touch_two_fingers_zoom_in_steps() {
    let mut d = loaded();
    let at = close(&d);
    assert_eq!(across(&d), "8 seconds across");
    let pair = |d: &mut Driver, phase, apart: f32| {
        let off = vec2(apart / 2.0, 0.0);
        d.fingers(&[(1, phase, at - off), (2, phase, at + off)]);
        d.frame(Vec::new());
        across(d)
    };
    assert_eq!(pair(&mut d, Phase::Down, 100.0), "8 seconds across");
    // Just past the half and just before it: no flicker between two steps.
    assert_eq!(pair(&mut d, Phase::Move, 146.0), "8 seconds across");
    assert_eq!(pair(&mut d, Phase::Move, 200.0), "4 seconds across");
    assert_eq!(pair(&mut d, Phase::Move, 137.0), "4 seconds across");
    assert_eq!(pair(&mut d, Phase::Move, 90.0), "8 seconds across");
    assert_eq!(pair(&mut d, Phase::Move, 50.0), "16 seconds across");
    assert_eq!(
        pair(&mut d, Phase::Move, 4.0),
        "32 seconds across",
        "no further"
    );
    d.fingers(&[(1, Phase::Up, at)]);
    d.fingers(&[(2, Phase::Move, at + vec2(200.0, 0.0))]);
    d.hear(48_000);
    assert_eq!(head(&d, 0), 0.0);
    // The first is back: they zoom again.
    d.fingers(&[(1, Phase::Down, at + vec2(190.0, 0.0))]);
    d.fingers(&[(1, Phase::Move, at + vec2(140.0, 0.0))]);
    d.frame(Vec::new());
    assert_eq!(across(&d), "4 seconds across");
    d.fingers(&[(1, Phase::Up, at), (2, Phase::Up, at)]);

    // A finger takes the track along at the scale it sees.
    drag(&mut d, 1, at, -2.0 * SECOND);
    d.hear(48_000);
    assert!((head(&d, 0) - 1.0).abs() < 0.008, "{}", head(&d, 0));
    // A second one ends that where it is.
    d.fingers(&[(2, Phase::Down, at)]);
    d.fingers(&[(1, Phase::Move, at + vec2(300.0, 0.0))]);
    d.hear(48_000);
    assert!((head(&d, 0) - 1.0).abs() < 0.008, "{}", head(&d, 0));
    d.fingers(&[(1, Phase::Up, at), (2, Phase::Up, at)]);
}

/// The keyboard and the mouse's wheel zoom too.
#[test]
fn studio_wave_touch_keys_and_a_wheel_zoom_as_well() {
    let mut d = loaded();
    d.focus_on(Text::WavesNear.name());
    d.key("ArrowUp", egui::Modifiers::NONE);
    d.frame(Vec::new());
    assert_eq!(across(&d), "4 seconds across");
    d.key("Home", egui::Modifiers::NONE);
    d.frame(Vec::new());
    assert_eq!(across(&d), "32 seconds across");
    let at = close(&d);
    for _ in 0..12 {
        d.wheel(at, vec2(0.0, 40.0));
        d.frame(Vec::new());
    }
    assert_eq!(across(&d), "4 seconds across");
}

/// A tap on the whole wave jumps there while nobody hears the deck. On air it
/// takes a finger that stays half a second, and says so to a tap.
#[test]
fn studio_wave_touch_a_tap_jumps_and_on_air_a_hold_does() {
    let mut d = loaded();
    let near = |d: &Driver, seconds: f64| {
        let at = head(d, 0);
        assert!((at - seconds).abs() < 0.03, "{at}, not {seconds}");
    };
    let at = whole(&d, 0.5);
    assert_eq!(mark(&d, at), None);
    d.down(at);
    d.frame(Vec::new());
    assert!(
        mark(&d, at).is_some_and(|up| up > 0.95),
        "where it is to jump"
    );
    d.up(at);
    d.hear(4_800);
    near(&d, 4.0);
    assert_eq!(mark(&d, at + vec2(12.0, 0.0)), None);
    // It plays, its fader closed.
    d.tap("Play or pause deck");
    d.hear(4_800);
    let at = whole(&d, 0.25);
    d.tap_at(at);
    d.hear(4_800);
    near(&d, 2.1);
    // A finger that slides, or that the system takes, does not jump.
    let far = whole(&d, 0.8);
    d.fingers(&[(1, Phase::Down, far)]);
    d.fingers(&[(1, Phase::Move, far + Vec2::splat(9.0))]);
    d.fingers(&[(1, Phase::Up, far + Vec2::splat(9.0))]);
    d.fingers(&[(1, Phase::Down, far)]);
    d.fingers(&[(1, Phase::Cancel, far)]);
    d.hear(4_800);
    near(&d, 2.2);

    on_air(&mut d);
    let from = head(&d, 0);
    d.said();
    let far = whole(&d, 0.8);
    d.tap_at(far);
    d.hear(4_800);
    near(&d, from + 0.1);
    assert_eq!(d.said().as_deref(), Some(Text::HoldToJump.name()));
    d.fingers(&[(1, Phase::Down, far)]);
    d.idle(250.0);
    let up = mark(&d, far).expect("it grows until it jumps");
    assert!((0.4..0.7).contains(&up), "{up}");
    d.idle(200.0);
    d.hear(4_800);
    near(&d, from + 0.2);
    d.idle(100.0);
    d.hear(4_800);
    near(&d, 6.5);
    d.hear(4_800);
    d.fingers(&[(1, Phase::Up, far)]);
    d.hear(4_800);
    near(&d, 6.7);
    // Paused, a tap is enough again.
    d.tap("Play or pause deck");
    d.hear(48_000);
    let at = whole(&d, 0.1);
    d.tap_at(at);
    d.hear(4_800);
    near(&d, 0.8);
}

/// With both decks on one screen each wave takes its own finger, at once, and
/// a page that goes away lets go.
#[test]
fn studio_wave_touch_a_finger_on_each_deck() {
    let mut d = loaded();
    d.tap("Add a deck");
    d.frame(Vec::new());
    d.tap("+ PLAYER");
    d.frame(Vec::new());
    load(&mut d);
    d.hear(4_800);
    d.tap(Text::DeckPage.name());
    d.frame(Vec::new());
    // The two close waves stand one over the other in this.
    let r = d.node(Text::WavesNear.name()).bounds().expect("a place");
    let (unit, scale) = (r.height() as f32 / 258.0, d.scale());
    let x = (r.x0 + r.x1) as f32 / 2.0;
    let first = pos2(x, r.y0 as f32 + 56.0 * unit) * scale;
    let second = pos2(x, r.y1 as f32 - 56.0 * unit) * scale;
    drag(&mut d, 3, first, -SECOND);
    drag(&mut d, 2, second, -2.0 * SECOND);
    d.hear(48_000);
    let at = [head(&d, 0), head(&d, 1)];
    assert!((at[0] - 1.0).abs() < 0.008, "{at:?}");
    assert!((at[1] - 2.0).abs() < 0.008, "{at:?}");

    d.tap(Text::BrowsePage.name());
    d.frame(Vec::new());
    d.fingers(&[(3, Phase::Move, first + vec2(200.0, 0.0))]);
    d.hear(48_000);
    assert_eq!([head(&d, 0), head(&d, 1)], at);
}

/// The decks' view is the test screen for the interface's frame time: four
/// players side by side, each with its take close up and whole, all moving;
/// the stats say what 95 in 100 of its frames stay under.
#[test]
fn studio_screen_spike_four_players_show_their_waves_at_once() {
    let mut d = loaded();
    let does = |d: &mut Driver, name: &str| {
        d.tap(name);
        d.frame(Vec::new());
    };
    does(&mut d, "GROOVER");
    does(&mut d, "Remove GROOVER");
    d.idle(400.0);
    does(&mut d, "Confirm delete: GROOVER");
    for _ in 1..4 {
        does(&mut d, "Add a deck");
        does(&mut d, "+ PLAYER");
        load(&mut d);
    }
    does(&mut d, Text::DecksView.name());
    let all = |d: &Driver, name: &str| -> Vec<Pos2> {
        (d.nodes.iter())
            .filter(|(_, n)| d.name(n).as_deref() == Some(name))
            .filter_map(|(_, n)| n.bounds())
            .map(|b| pos2((b.x0 + b.x1) as f32, (b.y0 + b.y1) as f32) * (d.scale() / 2.0))
            .collect()
    };
    for play in all(&d, "Play or pause deck") {
        d.tap_at(play);
        d.frame(Vec::new());
    }
    d.hear(24_000);
    d.frame(Vec::new());
    assert!(decks(&d).iter().all(|deck| deck.head > 10_000), "all play");
    let near = all(&d, Text::WavesNear.name()).len();
    assert_eq!((decks(&d).len(), near), (4, 4), "waves on each screen");
}
