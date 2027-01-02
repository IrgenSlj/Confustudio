//! The bench's row under the consoles: its keys and the joystick.

use super::*;

/// Under the console: DECKS, FIT and ZOOM IN, equally wide, and ZOOM IN stays where it is as FIT comes and goes. At the closest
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

/// The keys are as tall as the joystick beside them, and as wide as their
/// words need.
#[test]
fn the_keys_are_as_tall_as_the_joystick() {
    for window in [
        vec2(390.0, 844.0),
        vec2(1180.0, 820.0),
        vec2(1500.0, 1000.0),
    ] {
        let mut d = Driver::sized(window);
        d.frame(Vec::new());
        let key = d.centre(Text::ZoomIn.name());
        let row = confu_app::stage::Stage::keys(window);
        assert!((row.height() - 36.0).abs() < 0.1, "{row:?}");
        let (shapes, _) = &d.drawn;
        let boxes = shapes.iter().filter_map(|s| match &s.shape {
            egui::Shape::Rect(b) => Some(b.rect * d.scale()),
            _ => None,
        });
        let on_key = |b: &Rect| b.contains(pos2(key.x, row.center().y)) && b.width() < 200.0;
        let face = boxes.filter(on_key).last().expect("the key's face");
        assert!((face.height() - 36.0).abs() < 0.1, "{face:?} in {window:?}");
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

/// What a page sends for a finger: its contact for the kernel, and egui's
/// pointer and touch.
fn finger(d: &mut Driver, phases: &[Phase], at: Pos2) {
    let mut events = Vec::new();
    for &phase in phases {
        let (touch, pressed) = match phase {
            Phase::Down => (egui::TouchPhase::Start, true),
            _ => (egui::TouchPhase::End, false),
        };
        events.extend([
            Event::Touch {
                device_id: egui::TouchDeviceId(1),
                id: egui::TouchId(7),
                phase: touch,
                pos: at,
                force: None,
            },
            Event::PointerMoved(at),
            button(at, pressed),
        ]);
        if !pressed {
            events.push(Event::PointerGone);
        }
    }
    let touches = phases.iter().map(|&p| touch(7, p, at)).collect();
    d.step(events, touches);
}

/// A key under the device and PLAY take their press from any finger, while
/// another one plays a pad, holds a knob or rests on the bench.
#[test]
fn a_key_takes_its_press_while_another_finger_rests() {
    for window in [vec2(390.0, 844.0), vec2(1180.0, 820.0)] {
        for rests in ["Step 6", "Tempo"] {
            for key in [Text::ZoomIn, Text::DecksView, Text::Play] {
                let mut d = Driver::sized(window);
                d.frame(Vec::new());
                let (first, at) = (d.centre(rests), d.centre(key.name()));
                let was = d.scale();
                finger(&mut d, &[Phase::Down], first);
                d.idle(100.0);
                let second = |phase, touch_phase| {
                    let event = Event::Touch {
                        device_id: egui::TouchDeviceId(1),
                        id: egui::TouchId(8),
                        phase: touch_phase,
                        pos: at,
                        force: None,
                    };
                    (vec![event], vec![touch(8, phase, at)])
                };
                let (events, touches) = second(Phase::Down, egui::TouchPhase::Start);
                d.step(events, touches);
                d.idle(50.0);
                let (events, touches) = second(Phase::Up, egui::TouchPhase::End);
                d.step(events, touches);
                d.idle(50.0);
                let done = match key {
                    // Closer, the keys make way for the finger on a pad.
                    Text::ZoomIn => d.scale() > was,
                    Text::DecksView => d.shows(Text::ConsoleView.name()),
                    _ => d.playing(),
                };
                assert!(done, "{key:?} in {window:?} with a finger on {rests}");
            }
        }
    }
}

/// A finger on a key under the device or on PLAY acts once, where it lands,
/// however short or long it stays and wherever on the key it is.
#[test]
fn a_finger_that_stands_still_presses_a_key_once() {
    for window in [vec2(390.0, 844.0), vec2(1180.0, 820.0)] {
        for held in [0.0, 60.0, 400.0, 1500.0] {
            for key in [Text::ZoomIn, Text::DecksView, Text::Play] {
                let mut d = Driver::sized(window);
                d.frame(Vec::new());
                let at = d.centre(key.name());
                if held == 0.0 {
                    finger(&mut d, &[Phase::Down, Phase::Up], at);
                } else {
                    finger(&mut d, &[Phase::Down], at);
                    d.frame(Vec::new());
                    d.frame(Vec::new());
                    let once = (d.scale(), d.playing());
                    d.idle(held);
                    let now = (d.scale(), d.playing());
                    assert_eq!(now, once, "{key:?} held {held} ms");
                    finger(&mut d, &[Phase::Up], at);
                }
                d.frame(Vec::new());
                d.frame(Vec::new());
                let done = match key {
                    Text::ZoomIn => d.shows(Text::Fit.name()),
                    Text::DecksView => d.shows(Text::ConsoleView.name()),
                    _ => d.playing(),
                };
                assert!(done, "{key:?} held {held} ms in {window:?}");
            }
        }
    }
}
