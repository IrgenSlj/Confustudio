//! What a finger, the mouse and the trackpad reach on a phone and on a
//! desk: a control turns under them, and only bare space moves the view.

use super::*;
use confu_surface::FINGER;

/// A phone held upright and on its side, in the page's pixels.
const UPRIGHT: Vec2 = vec2(414.0, 715.0);
const SIDEWAYS: Vec2 = vec2(844.0, 340.0);
const DESK: Vec2 = vec2(1180.0, 820.0);

/// A thumb pushing up: it rolls to the side as it starts, and arcs.
const PUSH: [Vec2; 9] = [
    vec2(2.0, -1.0),
    vec2(4.0, -2.0),
    vec2(6.0, -5.0),
    vec2(7.0, -10.0),
    vec2(8.0, -16.0),
    vec2(9.0, -22.0),
    vec2(9.0, -28.0),
    vec2(9.0, -34.0),
    vec2(9.0, -40.0),
];

const VIEWS: [&str; 4] = ["mixer", "sequencer", "instrument", "effects"];

/// The heaviest demo in `window` with `view` open, zoomed in `zooms` steps.
fn open(window: Vec2, view: &str, zooms: usize) -> Driver {
    let song = include_str!("../../../../examples/gb1-stress.confu-song.json");
    let song = confu_legacy::open(song).expect("the heaviest demo opens");
    let mut d = Driver::with(song, window);
    d.frame(Vec::new());
    match view {
        "mixer" => {
            d.key("KeyE", Modifiers::NONE);
            d.open_returns();
        }
        "instrument" => d.tap(Text::InstrumentKey.name()),
        "effects" => d.tap(Text::Fx.name()),
        "sequencer" => {}
        // Another product, by its tab.
        product => {
            let names = d.nodes.iter().filter_map(|(_, n)| d.name(n));
            let tab = names.into_iter().find(|n| n.contains(product));
            d.tap(&tab.expect("the product's tab"));
        }
    }
    for _ in 0..zooms {
        d.key("Equal", Modifiers::COMMAND);
    }
    d.idle(500.0);
    d
}

/// A knob, a fader or a slider: where it shows, in the page's pixels, and
/// how far it is turned.
#[derive(Clone, Debug)]
struct Turns {
    id: NodeId,
    name: String,
    at: Rect,
    travel: f64,
}

/// Those whose middle is on the page, and not under the mixer's strips that
/// stay at its right.
fn turning(d: &Driver) -> Vec<Turns> {
    let page = Rect::from_min_size(Pos2::ZERO, d.window);
    let sliders = d.nodes.iter().filter(|(_, n)| n.role() == Role::Slider);
    let mut all: Vec<Turns> = sliders
        .filter_map(|(id, n)| {
            let (min, max) = (n.min_numeric_value()?, n.max_numeric_value()?);
            Some(Turns {
                id: *id,
                name: d.name(n)?,
                at: shows(d, n)?,
                travel: (n.numeric_value()? - min) / (max - min),
            })
        })
        .filter(|t| page.contains(t.at.center()))
        .collect();
    if let Some(first) = find(&all, "Delay return level") {
        let edge = first.at.center().x - 37.0 * d.scale();
        let fixed = ["Delay", "Reverb", "Master"];
        let stays = |t: &Turns| fixed.iter().any(|name| t.name.starts_with(name));
        all.retain(|t| t.at.center().x < edge || stays(t));
    }
    all
}

/// Where `node` shows, in the page's pixels.
fn shows(d: &Driver, node: &Node) -> Option<Rect> {
    let b = node.bounds()?;
    let r = Rect::from_min_max(
        pos2(b.x0 as f32, b.y0 as f32),
        pos2(b.x1 as f32, b.y1 as f32),
    );
    Some(r * d.scale())
}

fn find(all: &[Turns], name: &str) -> Option<Turns> {
    all.iter().find(|t| t.name == name).cloned()
}

/// The device's own sliders, which lie under the veil of a phone's drawer.
fn veiled(window: Vec2, view: &str, zooms: usize) -> Vec<NodeId> {
    if window == DESK || !["instrument", "effects"].contains(&view) {
        return Vec::new();
    }
    let under = turning(&open(window, "sequencer", zooms));
    under.into_iter().map(|t| t.id).collect()
}

/// Whether what shows both `before` and `after` is still where it was. A
/// point on a curve goes with its value, so what was turned may move, and
/// a picture's points ride one another: the Q's stands by its band.
fn still(before: &[Turns], after: &[Turns]) -> bool {
    let both = before.iter().filter_map(|b| {
        let a = after.iter().find(|a| a.id == b.id)?;
        (a.travel == b.travel && !b.name.ends_with(" point")).then_some(())?;
        Some((a.at.min - b.at.min).length() < 0.5)
    });
    let both: Vec<bool> = both.collect();
    !both.is_empty() && both.into_iter().all(|same| same)
}

impl Driver {
    /// A finger as the page sends it: a touch for the kernel, and egui's
    /// pointer.
    fn thumb(&mut self, phase: Phase, at: Pos2) {
        let mut events = vec![Event::PointerMoved(at)];
        match phase {
            Phase::Down => events.push(button(at, true)),
            Phase::Move => {}
            Phase::Up => events.extend([button(at, false), Event::PointerGone]),
            Phase::Cancel => events = vec![Event::PointerGone],
        }
        let touch = Touch {
            reach: FINGER,
            ..touch(5, phase, at)
        };
        self.step(events, vec![touch]);
    }

    /// A tap that rolls `roll` while it is down.
    fn dab(&mut self, at: Pos2, roll: Vec2) {
        self.thumb(Phase::Down, at);
        self.thumb(Phase::Move, at + roll);
        self.thumb(Phase::Up, at + roll);
    }
}

/// The owner's report: on a phone a knob or a slider turns under a thumb
/// that rolls, and nothing else goes with it, not the view, the strips,
/// the bank or the panel.
#[test]
fn a_rolling_thumb_turns_its_control_and_moves_nothing_else() {
    let windows = [(UPRIGHT, 0), (UPRIGHT, 1), (SIDEWAYS, 0)];
    let wrong: Vec<String> = std::thread::scope(|scope| {
        let views =
            |(window, zooms)| VIEWS.map(|view| scope.spawn(move || roll(window, view, zooms)));
        let runs = windows.map(views);
        let runs = runs.into_iter().flatten();
        runs.flat_map(|run| run.join().unwrap()).collect()
    });
    assert!(wrong.is_empty(), "{} wrong: {wrong:#?}", wrong.len());
}

/// Rolls a thumb over every control that `view` shows; a line for each that
/// did not turn alone.
fn roll(window: Vec2, view: &str, zooms: usize) -> Vec<String> {
    let mut wrong = Vec::new();
    let mut d = open(window, view, zooms);
    let all = turning(&d);
    let under = veiled(window, view, zooms);
    assert!(all.len() > under.len(), "{view} has something to turn");
    for t in all {
        let (all, bank) = (turning(&d), d.bank());
        let mut before = all.clone();
        let hidden = under.contains(&t.id);
        if hidden {
            // The thumb is on the drawer or its veil: the drawer may
            // scroll, the device may not.
            before.retain(|b| under.contains(&b.id));
        }
        // Down where it is already turned up.
        let way = if t.travel > 0.5 { -1.0 } else { 1.0 };
        let from = t.at.center();
        d.thumb(Phase::Down, from);
        for by in PUSH {
            d.thumb(Phase::Move, from + by * way);
        }
        d.frame(Vec::new());
        let after = turning(&d);
        let now = after.iter().find(|a| a.id == t.id);
        let turned = now.is_some_and(|a| a.travel != t.travel);
        // Under a drawer nothing answers.
        if turned == hidden || !still(&before, &after) || d.bank() != bank {
            wrong.push(format!("{window} ×{zooms} {view}: {} {turned}", t.name));
        }
        d.thumb(Phase::Cancel, from);
        d.idle(400.0);
        // A key under the thumb may have changed what is there.
        let now = turning(&d);
        let gone = |a: &Turns| now.iter().all(|n| n.id != a.id);
        if now.len() != all.len() || all.iter().any(gone) || !still(&all, &now) {
            d = open(window, view, zooms);
        }
    }
    wrong
}

/// The places just beside a control of `view` where a finger moves the view.
fn moved_beside(window: Vec2, view: &str) -> Vec<String> {
    let mut wrong = Vec::new();
    let mut d = open(window, view, 1);
    let page = Rect::from_min_size(Pos2::ZERO, window);
    let under = veiled(window, view, 1);
    // The tree lists them in no fixed order.
    let mut all = turning(&d);
    all.sort_by(|a, b| a.name.cmp(&b.name));
    // A finger on one of the keys under the device does what it says.
    let keys: Vec<Rect> = (d.nodes.iter())
        .filter(|(_, n)| {
            let name = d.name(n);
            (["Decks", "Zoom in", "Fit", "Move the view"].iter())
                .any(|k| name.as_deref() == Some(*k))
        })
        .filter_map(|(_, n)| shows(&d, n))
        .collect();
    for t in all {
        let hidden = under.contains(&t.id);
        let off = FINGER / 3.0;
        for from in [
            t.at.center_top() - vec2(0.0, off),
            t.at.center_bottom() + vec2(0.0, off),
            t.at.left_center() - vec2(off, 0.0),
            t.at.right_center() + vec2(off, 0.0),
        ] {
            let shown = turning(&d);
            if !page.contains(from)
                || shown.iter().any(|t| t.at.contains(from))
                || keys.iter().any(|k| k.contains(from))
            {
                continue;
            }
            let mut before = shown.clone();
            if hidden {
                before.retain(|b| under.contains(&b.id));
            }
            d.thumb(Phase::Down, from);
            for by in PUSH {
                d.thumb(Phase::Move, from + by);
            }
            d.frame(Vec::new());
            if !still(&before, &turning(&d)) {
                wrong.push(format!("{window} {view}: beside {} at {from:?}", t.name));
            }
            d.thumb(Phase::Cancel, from);
            d.idle(400.0);
            // A key under the finger may have changed what is there.
            let now = turning(&d);
            if now.len() != shown.len() || !still(&shown, &now) {
                d = open(window, view, 1);
            }
        }
    }
    wrong
}

/// A finger that lands just beside a control is on it, or on one nearer,
/// and never pans; zoomed in, a third as far from it. The mouse is exact: there it pans. Beside a
/// control under a drawer it is on the drawer, which may scroll.
#[test]
fn a_finger_just_beside_a_control_never_moves_the_view() {
    // Each window on a core of its own: they share nothing.
    std::thread::scope(|scope| {
        for (window, view) in [
            (UPRIGHT, "mixer"),
            (UPRIGHT, "sequencer"),
            (UPRIGHT, "effects"),
            (SIDEWAYS, "mixer"),
        ] {
            scope.spawn(move || {
                let wrong = moved_beside(window, view);
                assert!(
                    wrong.is_empty(),
                    "{} moved the view: {wrong:#?}",
                    wrong.len()
                );
            });
        }
    });

    // The control it is beside is the one that turns.
    let mut d = open(UPRIGHT, "mixer", 1);
    let name = Text::Level.with("Kick");
    let level = find(&turning(&d), &name).expect("the fader");
    let beside = level.at.center_bottom() + vec2(0.0, 4.0);
    d.thumb(Phase::Down, beside);
    d.thumb(Phase::Move, beside - vec2(0.0, 30.0));
    d.frame(Vec::new());
    let turned = find(&turning(&d), &name).expect("the fader");
    assert!(turned.travel > level.travel, "the fader it is beside moves");
}

/// The performance strip's keys are small on a phone held upright: a finger
/// that lands just under one does all that a finger on its middle does.
#[test]
fn a_finger_just_under_a_perform_key_is_on_it() {
    for key in ["Fill", "Repeat 1/16", "Arp UP 1/16"] {
        let [on, under] = [false, true].map(|under| {
            let mut d = open(UPRIGHT, "sequencer", 0);
            let face = shows(&d, d.node(key)).expect("the key");
            let at = if under {
                face.center_bottom() + vec2(0.0, FINGER / 2.0)
            } else {
                face.center()
            };
            d.thumb(Phase::Down, at);
            let held = d.on(key);
            d.thumb(Phase::Up, at);
            [held, d.on(key)]
        });
        assert!(on.contains(&true), "{key} answers");
        assert_eq!(under, on, "{key} from under it");
    }
}

/// P2: the small keys of the screen and the ribbon are 17 pixels high on a
/// phone: a finger that lands just beside one presses it. One that clears
/// or writes over steps is pressed only where it is. The nearest control
/// has the finger, so a knob close by may be nearer.
#[test]
fn a_finger_just_beside_a_small_key_presses_it() {
    let all = |d: &Driver| -> Vec<_> {
        let said = |n: &Node| (d.name(n), n.numeric_value(), n.is_selected(), n.toggled());
        d.nodes.iter().map(|(_, n)| said(n)).collect()
    };
    let near = FINGER / 2.0;
    for (key, off, takes) in [
        ("Next bank", vec2(0.0, near), true),
        ("Sends bank", vec2(0.0, near), true),
        ("Click", vec2(0.0, -near), true),
        ("Longer length preset", vec2(0.0, -near), true),
        ("Shorter length preset", vec2(0.0, -near / 2.0), true),
        ("One step shorter", vec2(0.0, -near / 2.0), true),
        ("Copy", vec2(0.0, -near), true),
        ("Clear", vec2(0.0, -near), false),
    ] {
        let [before, on, beside] = [None, Some(false), Some(true)].map(|beside| {
            let mut d = open(UPRIGHT, "sequencer", 0);
            let face = shows(&d, d.node(key)).expect("the key");
            let at = match beside {
                Some(true) => face.center() + off + off.normalized() * face.height() / 2.0,
                _ => face.center(),
            };
            if beside.is_some() {
                d.dab(at, Vec2::ZERO);
            }
            d.idle(100.0);
            (all(&d), d.app.session().project().clone(), d.status())
        });
        assert!(on != before, "{key} answers");
        let same = if takes { on } else { before };
        assert!(beside == same, "{key} from beside it");
    }
}

/// The owner's report: two quick taps on the pads never zoom, whether on
/// a pad, between pads, at the edge of the block or on a pad past the
/// pattern's end. On bare space they do, if they are near each other and
/// nothing was tapped between them.
#[test]
fn a_double_tap_zooms_on_bare_space_only() {
    for window in [UPRIGHT, SIDEWAYS] {
        let mut d = open(window, "sequencer", 0);
        let fitted = d.scale();
        let tile = |d: &Driver, n| shows(d, d.node(&Text::Pad.with(n))).expect("a pad");
        let (first, next, under) = (tile(&d, 1), tile(&d, 2), tile(&d, 5));
        let spots = [
            first.center(),
            first.right_center().lerp(next.left_center(), 0.5),
            first.center_bottom().lerp(under.center_top(), 0.5),
            first.right_bottom().lerp(under.right_top(), 0.5),
            first.left_center() - vec2(FINGER / 2.0, 0.0),
            first.center_top() - vec2(0.0, FINGER / 2.0),
        ];
        for at in spots {
            d.dab(at, Vec2::ZERO);
            d.dab(at, Vec2::ZERO);
            d.frame(Vec::new());
            assert_eq!(d.scale(), fitted, "{window}: two taps at {at:?} zoomed");
            d.idle(400.0);
        }
    }

    let mut d = open(UPRIGHT, "sequencer", 0);
    let fitted = d.scale();
    // Under the console, left of the keys.
    let bare = pos2(60.0, UPRIGHT.y - 6.0);
    d.dab(bare, Vec2::ZERO);
    d.dab(bare + vec2(52.0, 0.0), Vec2::ZERO);
    d.frame(Vec::new());
    assert_eq!(d.scale(), fitted, "two taps far apart are two fingers'");
    d.idle(400.0);
    d.dab(bare, Vec2::ZERO);
    d.dab(d.centre(&Text::Pad.with(1)), Vec2::ZERO);
    d.dab(bare, Vec2::ZERO);
    d.frame(Vec::new());
    assert_eq!(d.scale(), fitted, "nor with a pad's between them");
    d.idle(400.0);
    d.dab(bare, vec2(3.0, 3.0));
    d.dab(bare + vec2(6.0, -9.0), vec2(-3.0, 2.0));
    d.frame(Vec::new());
    assert!(d.scale() > fitted, "a rough double tap on bare space zooms");
}

/// Beside a key a finger presses nothing: it may be about to scroll the
/// drawer, and this key takes a pedal away.
#[test]
fn a_finger_beside_a_key_does_not_press_it() {
    let mut d = open(UPRIGHT, "effects", 0);
    let key = |d: &Driver| {
        let mut nodes = d.nodes.iter().map(|(_, n)| n);
        let gone = Text::RemoveSaid.with("Fabulous EQ");
        nodes.find_map(|n| (d.name(n)? == gone).then(|| shows(d, n))?)
    };
    let at = key(&d).expect("the first pedal's remove key");
    d.dab(at.left_center() - vec2(FINGER / 2.0, 0.0), Vec2::ZERO);
    d.frame(Vec::new());
    assert!(key(&d).is_some(), "beside it");
    d.dab(at.center(), Vec2::ZERO);
    d.frame(Vec::new());
    assert!(key(&d).is_none(), "on it");
}

/// A pad past the pattern's end is no bare space.
#[test]
fn a_double_tap_on_a_pad_past_the_end_leaves_the_view() {
    let was = Driver::new();
    let selection = was.app.session().selection();
    let mut song = was.app.session().project().clone();
    let cut = Command::SetLength {
        track: selection.track().expect("a track"),
        pattern: selection.pattern(),
        length: 12,
    };
    cut.apply(&mut song).expect("a shorter pattern");
    let mut d = Driver::with(song, UPRIGHT);
    d.idle(400.0);
    let (fitted, at) = (d.scale(), d.pad(14));
    d.dab(at, Vec2::ZERO);
    d.dab(at, Vec2::ZERO);
    d.frame(Vec::new());
    assert_eq!(d.scale(), fitted);
}

/// A tap rolls by a few pixels on the glass, whatever the scale, and is
/// still a tap.
#[test]
fn a_tap_that_rolls_is_still_a_tap() {
    let roll = vec2(4.0, -5.0);
    let mut d = open(UPRIGHT, "sequencer", 0);
    d.dab(d.centre(Text::Play.name()), roll);
    d.frame(Vec::new());
    assert!(d.playing(), "PLAY takes it");
    let lit = d.lit(0);
    d.dab(d.pad(0), roll);
    assert_ne!(d.lit(0), lit, "a pad takes it");
    let was = d.app.session().selection().track();
    d.dab(d.centre("Bass"), roll);
    assert_ne!(d.app.session().selection().track(), was, "a track key");

    let mut d = open(UPRIGHT, "mixer", 0);
    let mute = Text::MuteOf.with("Kick");
    d.dab(d.centre(&mute), roll);
    assert!(d.on(&mute), "MUTE takes it");
}

/// The owner's wish: the wheel, or two fingers on a trackpad, turn the
/// knob or the slider under the pointer with no press, on every product.
#[test]
fn the_wheel_turns_every_knob_and_slider() {
    let mut wrong = Vec::new();
    for view in VIEWS.into_iter().chain(["PLAYER", "MIXER"]) {
        let mut d = open(DESK, view, 0);
        let all = turning(&d);
        assert!(!all.is_empty(), "{view} has something to turn");
        for t in all {
            let at = t.at.center();
            let up = if t.travel > 0.5 { -1.0 } else { 1.0 };
            d.wheel(at, vec2(0.0, 120.0 * up));
            d.frame(Vec::new());
            let now = turning(&d)
                .iter()
                .find(|a| a.id == t.id)
                .map_or(t.travel, |a| a.travel);
            if (now - t.travel) * f64::from(up) <= 0.0 {
                wrong.push(format!("{view}: {} at {at:?}, {}", t.name, t.travel));
            }
        }
    }
    assert!(wrong.is_empty(), "{} did not turn: {wrong:#?}", wrong.len());
}

/// The system can take a finger away mid-turn. The next one scrolls the
/// panel it lands on, as after any other.
#[test]
fn a_swipe_after_a_cancelled_finger_scrolls_the_panel() {
    for end in [Phase::Up, Phase::Cancel] {
        let mut d = open(UPRIGHT, "effects", 1);
        let knob = |d: &Driver| find(&turning(d), "Band 4 Q").expect("the pedal's knob");
        let at = knob(&d).at.center();
        d.thumb(Phase::Down, at);
        d.thumb(Phase::Move, at + vec2(0.0, 40.0));
        d.thumb(end, at + vec2(0.0, 40.0));
        let was = knob(&d).at.center().y;
        // The pedal's left edge, beside its knobs.
        let pedals = d.nodes.iter().filter(|(_, n)| n.role() == Role::Group);
        let pedal = pedals
            .filter_map(|(_, n)| shows(&d, n))
            .find(|r| r.contains(at));
        let bare = pos2(pedal.expect("the pedal").left() + 4.0, at.y);
        d.thumb(Phase::Down, bare);
        for y in [-20.0, -40.0] {
            d.thumb(Phase::Move, bare + vec2(0.0, y));
        }
        d.thumb(Phase::Up, bare + vec2(0.0, -40.0));
        d.frame(Vec::new());
        let moved = knob(&d).at.center().y - was;
        assert!(moved < -10.0, "after {end:?} it moved {moved}");
    }
}

/// A finger that lands on a pedal's key and goes on scrolls the rack, as
/// one beside it does; one that only rolls scrolls nothing.
#[test]
fn a_finger_on_a_key_scrolls_the_panel_it_is_in() {
    let mut d = open(UPRIGHT, "effects", 0);
    let key = "Band 4 enabled";
    let at = d.centre(key);
    d.dab(at, vec2(0.0, -5.0));
    d.frame(Vec::new());
    assert_eq!(d.centre(key), at, "a tap that rolls");
    d.fingers(&[(3, Phase::Down, at)]);
    for y in [-20.0, -40.0] {
        d.fingers(&[(3, Phase::Move, at + vec2(0.0, y))]);
    }
    d.fingers(&[(3, Phase::Up, at + vec2(0.0, -40.0))]);
    d.frame(Vec::new());
    let gone = d.centre(key).y - at.y;
    assert!((gone + 40.0).abs() < 1.0, "it moved {gone}");
}

/// The owner's choice: 16 pixels of a trackpad's glide are a step of the
/// knob or the fader under it. A mouse that counts in lines still goes a
/// step a line.
#[test]
fn sixteen_pixels_of_glide_step_a_knob_or_a_fader() {
    let named = [
        ("mixer", "Open level"),
        ("effects", "Band 4 Q"),
        ("MIXER", "Crossfader"),
    ];
    for (view, name) in named {
        let turned = |by: Vec2, unit| {
            let mut d = open(DESK, view, 0);
            let t = find(&turning(&d), name).expect(name);
            assert!(t.travel < 0.9, "{name} has room to turn");
            d.wheel_in(t.at.center(), by, unit);
            d.frame(Vec::new());
            find(&turning(&d), &t.name).expect("still there").travel - t.travel
        };
        let line = turned(vec2(0.0, 1.0), MouseWheelUnit::Line);
        let glide = |px| turned(vec2(0.0, px), MouseWheelUnit::Point);
        assert!(line > 0.0, "{view}: a line steps it");
        assert_eq!(glide(15.0), 0.0, "{view}: short of a step");
        assert_eq!(glide(16.0), line, "{view}: a step");
        assert!((glide(48.0) - 3.0 * line).abs() < 1e-3, "{view}: three");
    }
}

/// The owner's choice: on a phone a thumb goes about 200 pixels to turn a
/// knob from end to end, however large the device is drawn. The knobs here
/// have even scales, so their values tell how far they turned.
#[test]
fn a_phones_knob_turns_through_in_about_two_hundred_pixels() {
    let mut wrong = Vec::new();
    for (window, view, name) in [
        (UPRIGHT, "effects", "Band 4 Dyn"),
        (UPRIGHT, "mixer", "pan"),
        (UPRIGHT, "MIXER", "trim"),
        (SIDEWAYS, "MIXER", "trim"),
    ] {
        let mut d = open(window, view, 0);
        let all = turning(&d);
        let t = all
            .iter()
            .find(|t| t.name.to_lowercase().contains(&name.to_lowercase()));
        let Some(t) = t.cloned() else {
            let names: Vec<_> = all.iter().map(|t| &t.name).collect();
            panic!("{view} has no {name}: {names:?}");
        };
        let up = if t.travel > 0.5 { 1.0 } else { -1.0 };
        let at = t.at.center();
        d.thumb(Phase::Down, at);
        for k in 1..=10 {
            d.thumb(Phase::Move, at + vec2(0.0, up * 6.0 * k as f32));
        }
        let now = find(&turning(&d), &t.name).expect("still there");
        d.thumb(Phase::Up, at + vec2(0.0, up * 60.0));
        let whole = 60.0 / (now.travel - t.travel).abs();
        if !(180.0..=240.0).contains(&whole) {
            wrong.push(format!("{window:?} {view} {}: {whole:.0} px", t.name));
        }
    }
    assert!(wrong.is_empty(), "{wrong:#?}");
}

/// The owner's report: zoomed in on a phone, a finger that means to move
/// the view always pressed something. Beside a control it now drags the
/// view; a tap there still presses a small key, and with the whole device in
/// view a control keeps its reach.
#[test]
fn zoomed_in_a_finger_beside_a_control_moves_the_view() {
    let at = |d: &Driver, name: &str| shows(d, d.node(name)).expect(name);
    let drag = |d: &mut Driver, from: Pos2| {
        d.thumb(Phase::Down, from);
        for by in PUSH {
            d.thumb(Phase::Move, from + by);
        }
        d.thumb(Phase::Up, from + PUSH[8]);
        d.frame(Vec::new());
    };
    // Over a knob, further than it reaches now and nearer than it did.
    let above = |d: &Driver| at(d, "Tempo").center_top() - vec2(0.0, FINGER * 0.8);
    for (zooms, pans) in [(0, false), (1, true)] {
        let mut d = open(UPRIGHT, "sequencer", zooms);
        let (was, from) = (at(&d, "Tempo"), above(&d));
        let turned = |d: &Driver| find(&turning(d), "Tempo").expect("it").travel;
        let tempo = turned(&d);
        drag(&mut d, from);
        assert_eq!(
            (at(&d, "Tempo").min - was.min).length() > 20.0,
            pans,
            "×{zooms}"
        );
        assert_eq!(turned(&d) == tempo, pans, "×{zooms}");
    }

    // Over a small key: a drag moves the view, a tap presses the key.
    let mut d = open(UPRIGHT, "sequencer", 1);
    let over = |d: &Driver| at(d, "Click").center_top() - vec2(0.0, 3.0);
    let (was, from) = (at(&d, "Click"), over(&d));
    drag(&mut d, from);
    let now = at(&d, "Click");
    assert!(
        (now.min - was.min).length() > 20.0,
        "{was} {now}, from {from}"
    );
    assert!(!d.on("Click"), "a drag presses nothing");
    let mut d = open(UPRIGHT, "sequencer", 1);
    d.dab(from, Vec2::ZERO);
    d.frame(Vec::new());
    assert!(d.on("Click"), "a tap presses it");
}

/// How much of a phone's page moves the view under a dragged finger one
/// step in, of a point every 46 pixels: 26, 16, 26 and 39 in a hundred
/// before keys let go of what is beside them.
#[test]
fn zoomed_in_enough_of_the_page_moves_the_view() {
    std::thread::scope(|scope| {
        for (view, least) in [
            ("sequencer", 0.3),
            ("mixer", 0.17),
            ("PLAYER", 0.3),
            ("MIXER", 0.45),
        ] {
            scope.spawn(move || {
                let mut d = open(UPRIGHT, view, 1);
                let gear = |d: &Driver| shows(d, d.node("Settings"));
                let (mut all, mut moved) = (0, 0);
                for i in 0..9 * 15 {
                    let at = pos2((i % 9) as f32 + 0.5, (i / 9) as f32 + 0.5);
                    let at = pos2(at.x * 46.0, at.y * 46.0);
                    let was = gear(&d);
                    d.thumb(Phase::Down, at);
                    d.thumb(Phase::Move, at + vec2(9.0, 12.0));
                    d.frame(Vec::new());
                    all += 1;
                    let pans = gear(&d) != was;
                    moved += usize::from(pans);
                    d.thumb(Phase::Cancel, at);
                    if !pans {
                        d = open(UPRIGHT, view, 1);
                    }
                }
                let share = moved as f32 / all as f32;
                assert!(share >= least, "{view}: {share:.2}");
            });
        }
    });
}
