//! The bench's row under the consoles: its keys and the joystick.

use super::*;

/// Under the console: DECKS, FIT and ZOOM IN, equally wide and 52 pixels
/// tall, and ZOOM IN stays where it is as FIT comes and goes. At the closest
/// zoom it rests.
#[test]
fn zoom_in_stays_where_it_is() {
    for window in [vec2(390.0, 844.0), vec2(1400.0, 1000.0)] {
        let mut d = Driver::sized(window);
        d.frame(Vec::new());
        let (zoom, fit) = (Text::ZoomIn.name(), Text::Fit.name());
        let (decks, stick) = (Text::DecksView.name(), Text::MoveView.name());
        assert!(!d.shows(fit) && !d.shows(stick), "all in view");
        let at = d.centre(zoom);
        d.tap(zoom);
        d.frame(Vec::new());
        assert!((d.centre(zoom) - at).length() < 0.6, "{:?}", d.centre(zoom));
        let xs = [stick, decks, fit, zoom].map(|k| d.centre(k).x);
        assert!(xs.is_sorted(), "{xs:?}");
        let gaps = [xs[2] - xs[1], xs[3] - xs[2]];
        assert!((gaps[0] - gaps[1]).abs() < 0.6, "one width: {gaps:?}");
        for _ in 0..4 {
            d.tap(zoom);
            d.frame(Vec::new());
        }
        assert!(!d.enabled(zoom), "the closest");
        assert!((d.centre(zoom) - at).length() < 0.6);
    }
}

/// The joystick glides the view, right as it is pushed right, while a
/// second finger plays the pads; let go, the view stops, and no part of the
/// sound has changed. The arrow keys move it too.
#[test]
fn the_joystick_moves_the_view_while_the_pads_play() {
    let mut d = Driver::sized(vec2(390.0, 844.0));
    d.frame(Vec::new());
    d.tap(Text::ZoomIn.name());
    d.frame(Vec::new());
    let sound = d.app.session().project().clone();
    let stick = Text::MoveView.name();
    let at = d.centre(stick);
    let play = |d: &Driver| d.centre(Text::Play.name());
    d.fingers(&[(1, Phase::Down, at)]);
    d.fingers(&[(1, Phase::Move, at - vec2(40.0, 0.0))]);
    let start = play(&d);
    d.idle(200.0);
    let left = play(&d);
    assert!(
        left.x > start.x + 20.0,
        "{start:?} to {left:?}: it looks left"
    );
    assert!((left.y - start.y).abs() < 0.5);

    d.fingers(&[(1, Phase::Move, at + vec2(40.0, 0.0))]);
    let pad = d.centre("Step 6");
    d.fingers(&[(2, Phase::Down, pad)]);
    d.frame(Vec::new());
    assert!(d.shows(stick), "held, it stays");
    assert!(!d.shows(Text::ZoomIn.name()), "the keys make way");
    let from = play(&d);
    d.idle(150.0);
    assert!(play(&d).x < from.x - 20.0, "it glides on");
    d.fingers(&[(2, Phase::Up, pad)]);
    d.frame(Vec::new());
    assert_ne!(*d.app.session().project(), sound, "the pad was played");
    d.key("KeyZ", Modifiers::COMMAND);
    d.frame(Vec::new());
    assert_eq!(*d.app.session().project(), sound, "and only that");

    d.fingers(&[(1, Phase::Up, at)]);
    d.idle(500.0);
    let rest = play(&d);
    d.idle(200.0);
    assert_eq!(play(&d), rest, "at rest");

    d.later(1500.0);
    d.frame(Vec::new());
    d.assist(stick, Action::Focus, None);
    d.frame(Vec::new());
    d.key("ArrowDown", Modifiers::NONE);
    d.frame(Vec::new());
    assert!(play(&d).y < rest.y - 20.0, "{rest:?} to {:?}", play(&d));
}
