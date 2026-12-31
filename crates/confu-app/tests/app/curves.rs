//! The player's hand on a control a curve moves (A5): it has the last word
//! till BACK, the next PLAY, undo or an edit of the curve.

use super::lanes::Lane;
use super::moves::{base, beat, lanes, plays, roll, song, step, until};
use super::*;
use confu_song::automation::{Breakpoint, lane_at};

/// A curve on the bass's cutoff that climbs through the loop, over the
/// cutoff's own value.
fn climb() -> Vec<Lane> {
    let point = |at, value| Breakpoint {
        at,
        value,
        tension: 0.0,
    };
    vec![Lane {
        param: "cutoff".into(),
        points: vec![point(0.0, 0.45), point(15.5, 0.85)],
    }]
}

/// The factory song with that curve, its bass in hand, playing or not.
fn open(playing: bool) -> Driver {
    let mut d = Driver::with(song(climb()), vec2(1440.0, 900.0));
    d.focus_track("Bass");
    if playing {
        d.tap(Text::Play.name());
    }
    beat(&mut d, None);
    d
}

/// Where the curve has the cutoff in the last frames played.
fn drawn(d: &Driver) -> f64 {
    lane_at(&climb()[0].points, step(d).rem_euclid(16.0)).expect("a curve")
}

/// The cutoff the engine plays.
fn heard(d: &Driver) -> f64 {
    plays(d).expect("a curve on it")
}

fn close(a: f64, b: f64) -> bool {
    (a - b).abs() < 0.02
}

/// Whether the key shows that lets the curves go on.
fn waits(d: &Driver) -> bool {
    d.shows(Text::BackToCurves.name())
}

/// A finger turns the cutoff by `up` points. Returns how far of its range
/// that moved what is heard, beside what the curve did meanwhile.
fn turn(d: &mut Driver, up: f32) {
    let home = d.centre("Cutoff");
    beat(d, Some((Phase::Down, home)));
    for n in 1..=8 {
        let at = home - vec2(0.0, up * n as f32 / 8.0);
        beat(d, Some((Phase::Move, at)));
    }
    beat(d, Some((Phase::Up, home - vec2(0.0, up))));
}

/// The hand is heard at once and goes on from where the curve had the
/// control; the curve waits, as drawn, till BACK.
#[test]
fn automation_hand_takes_over_from_where_the_curve_is_until_back() {
    for playing in [true, false] {
        let mut d = open(playing);
        if playing {
            until(&mut d, 6.0);
        }
        assert!(close(heard(&d), drawn(&d)), "{} {}", heard(&d), drawn(&d));
        assert!(!waits(&d));
        let own = base(&d);
        let home = d.centre("Cutoff");
        beat(&mut d, Some((Phase::Down, home)));
        assert!(!waits(&d), "a finger that rests turns nothing");
        // Past the slop it turns: from the curve, not from the knob.
        let mut last = heard(&d);
        for n in 1..=12 {
            beat(
                &mut d,
                Some((Phase::Move, home - vec2(0.0, 3.0 * n as f32))),
            );
            let now = heard(&d);
            assert!((now - last).abs() < 0.06, "{now} after {last}");
            last = now;
        }
        assert!(waits(&d));
        assert!(!close(base(&d), own));
        assert!(last > drawn(&d) + 0.05, "{last} over {}", drawn(&d));
        beat(&mut d, Some((Phase::Up, home - vec2(0.0, 36.0))));
        for _ in 0..40 {
            beat(&mut d, None);
            assert!((heard(&d) - base(&d)).abs() < 1e-4, "the hand's value");
        }
        assert_eq!(lanes(&d), climb(), "the curve is as it was");
        let left = base(&d);
        assert!((left - last).abs() < 0.03, "{left} after {last}");
        d.tap(Text::BackToCurves.name());
        beat(&mut d, None);
        assert!(close(heard(&d), drawn(&d)));
        assert!(!waits(&d));
        assert_eq!(base(&d), left, "the knob stays where it was left");
    }
}

/// The next PLAY brings the curves back, a pause or a stop does not.
#[test]
fn automation_hand_takes_over_until_the_next_play() {
    let mut d = open(true);
    until(&mut d, 2.0);
    turn(&mut d, 40.0);
    assert!(waits(&d));
    d.tap(Text::Stop.name());
    // The tape runs down first.
    while d.shows(Text::Pause.name()) {
        beat(&mut d, None);
    }
    assert!(waits(&d), "stopped, pads still play what the hand set");
    assert!((heard(&d) - base(&d)).abs() < 1e-4);
    d.tap(Text::Play.name());
    beat(&mut d, None);
    assert!(!waits(&d));
    assert!(close(heard(&d), drawn(&d)));
}

/// Undoing the turn brings the curve back, and redoing it the hand; undoing
/// something else leaves the hand on.
#[test]
fn automation_hand_takes_over_undo_and_redo_go_with_the_turn() {
    let mut d = open(true);
    let own = base(&d);
    turn(&mut d, 30.0);
    let first = base(&d);
    turn(&mut d, 20.0);
    let second = base(&d);
    assert!(second > first && !close(first, own));
    let (undo, redo) = (Modifiers::COMMAND, Modifiers::COMMAND | Modifiers::SHIFT);
    let go = |d: &mut Driver, by, stands: f64, on: bool| {
        d.key("KeyZ", by);
        beat(d, None);
        assert!((base(d) - stands).abs() < 1e-6);
        assert_eq!(waits(d), on);
        let plays = if on { stands } else { drawn(d) };
        assert!(close(heard(d), plays), "{} for {plays}", heard(d));
    };
    go(&mut d, undo, first, true);
    go(&mut d, undo, own, false);
    go(&mut d, redo, first, true);
    go(&mut d, redo, second, true);
    // A step is no turn: undone, the hand stays.
    d.tap(&Text::Pad.with(2));
    beat(&mut d, None);
    go(&mut d, undo, second, true);
}

/// A finger the system takes away leaves no hand behind.
#[test]
fn automation_hand_takes_over_nothing_when_called_off() {
    let mut d = open(true);
    let own = base(&d);
    let home = d.centre("Cutoff");
    beat(&mut d, Some((Phase::Down, home)));
    for n in 1..=6 {
        beat(
            &mut d,
            Some((Phase::Move, home - vec2(0.0, 6.0 * n as f32))),
        );
    }
    assert!(waits(&d));
    beat(&mut d, Some((Phase::Cancel, home)));
    beat(&mut d, None);
    assert!(!waits(&d));
    assert_eq!(base(&d), own);
    assert!(close(heard(&d), drawn(&d)));
}

/// An edit of the curve is heard at once.
#[test]
fn automation_hand_takes_over_until_its_curve_is_edited() {
    let mut d = open(true);
    turn(&mut d, 40.0);
    assert!(waits(&d));
    d.tap(Text::ShowAutomation.name());
    d.frame(Vec::new());
    assert!(waits(&d), "looking at it is no edit");
    d.focus_on(&Text::AutomationPoint.with(1));
    d.key("ArrowUp", Modifiers::NONE);
    beat(&mut d, None);
    assert_ne!(lanes(&d), climb());
    assert!(!waits(&d));
    let points = &lanes(&d)[0].points;
    let now = lane_at(points, step(&d).rem_euclid(16.0)).expect("a curve");
    assert!(close(heard(&d), now), "{} {now}", heard(&d));
}

/// Where no curve moves the control now, a turn is a turn: here the pattern
/// that plays has none. As one that has comes under the finger, the hand
/// goes on, with no moment of the curve between.
#[test]
fn automation_hand_takes_over_only_where_a_curve_plays() {
    let mut project = song(climb());
    let add = Command::AddPattern {
        pattern: PatternId(9),
        name: "P9".into(),
        copy: None,
        at: 0,
    };
    add.apply(&mut project).expect("a pattern");
    let mut d = Driver::with(project, vec2(1440.0, 900.0));
    d.focus_track("Bass");
    assert_eq!(d.app.session().cue().pattern, PatternId(9));
    d.tap(Text::Play.name());
    beat(&mut d, None);
    turn(&mut d, 20.0);
    assert!(!waits(&d));
    until(&mut d, 8.0);
    d.key("BracketRight", Modifiers::NONE);
    assert_eq!(d.app.session().cue().pattern, PatternId(0));
    until(&mut d, 13.0);
    let home = d.centre("Cutoff");
    beat(&mut d, Some((Phase::Down, home)));
    let mut up = 0.0;
    while step(&d) < 20.0 {
        // The engine plays what the finger set by the last beat.
        let set = base(&d);
        up += 1.5;
        beat(&mut d, Some((Phase::Move, home - vec2(0.0, up))));
        let shown = plays(&d).unwrap_or(set);
        assert!((shown - set).abs() < 1e-4, "at {}", step(&d));
        // It shows as soon as the song is heard to be there.
        let there = step(&d) - 16.0;
        assert!(waits(&d) == (there > 0.0) || (0.0..0.7).contains(&there));
    }
    beat(&mut d, Some((Phase::Up, home - vec2(0.0, up))));
    assert!(waits(&d));
    d.tap(Text::BackToCurves.name());
    beat(&mut d, None);
    assert!(close(heard(&d), drawn(&d)));
}

/// The wheel and the arrow keys step from the curve; a value typed or
/// chosen is that value; a sound loaded over it all is no hand.
#[test]
fn automation_hand_takes_over_by_wheel_keys_and_typing() {
    let knob = |d: &Driver| d.centre("Cutoff");
    for way in 0..2 {
        let mut d = open(false);
        let from = heard(&d);
        if way == 0 {
            let at = knob(&d);
            d.wheel(at, vec2(0.0, 60.0));
        } else {
            d.focus_on("Cutoff");
            d.key("ArrowUp", Modifiers::NONE);
        }
        beat(&mut d, None);
        assert!(waits(&d), "{way}");
        assert!(heard(&d) > from, "{way}");
        assert!(heard(&d) - from < 0.1, "{way}: from the curve");
        assert!((heard(&d) - base(&d)).abs() < 1e-4);
    }
    let mut d = open(false);
    let value = Some(ActionData::NumericValue(900.0));
    d.assist("Cutoff", Action::SetValue, value);
    beat(&mut d, None);
    assert!(waits(&d));
    let project = d.app.session().project();
    let bass = project.tracks()[d.track("Bass")].target;
    assert_eq!(project.param(bass, "cutoff"), Some(900.0));
    assert!((heard(&d) - base(&d)).abs() < 1e-4);

    let mut d = open(false);
    let module = d.app.session().project().tracks()[d.track("Bass")]
        .target_descriptor()
        .id;
    let sound = r#"{"name":"Dark","module":"MODULE","params":{"cutoff":120}}"#;
    let sound = sound.replace("MODULE", module);
    d.app.settings(&format!(r#"{{"presets":[{sound}]}}"#));
    d.tap(Text::InstrumentKey.name());
    d.idle(500.0);
    let before = base(&d);
    d.tap(&Text::NextPreset.with("Bass"));
    beat(&mut d, None);
    assert!(base(&d) < before, "another sound");
    assert!(!waits(&d));
    assert!(close(heard(&d), drawn(&d)));
}

/// A take begun with the hand on goes on from the hand's value, and what it
/// writes is the curve from there on.
#[test]
fn automation_hand_takes_over_and_a_take_goes_on_from_it() {
    let mut d = open(false);
    roll(&mut d);
    until(&mut d, 1.0);
    d.tap(Text::Record.name());
    beat(&mut d, None);
    turn(&mut d, 50.0);
    let left = base(&d);
    assert!(waits(&d));
    d.tap(Text::Record.name());
    beat(&mut d, None);
    assert!(d.app.session().transport().recording());
    assert!(waits(&d), "recording alone brings no curve back");
    let from = step(&d);
    turn(&mut d, -10.0);
    beat(&mut d, None);
    assert!(!waits(&d));
    let points = lanes(&d)[0].points.clone();
    let written = points.iter().filter(|p| (from..step(&d)).contains(&p.at));
    let top = written.map(|p| p.value).fold(0.0, f64::max);
    assert!((left - 0.05..left + 0.01).contains(&top), "{top} by {left}");
    assert_eq!(base(&d), left, "its own value stays");
}

/// What a screen reader says of the control.
#[test]
fn automation_hand_takes_over_and_says_so() {
    let says = |d: &Driver| d.node("Cutoff").description().map(str::to_owned);
    let mut d = open(false);
    d.frame(Vec::new());
    assert_eq!(says(&d).as_deref(), Some(Text::CurveMoves.name()));
    turn(&mut d, 30.0);
    d.frame(Vec::new());
    assert_eq!(says(&d).as_deref(), Some(Text::CurveWaits.name()));
    let mut d = Driver::with(song(Vec::new()), vec2(1440.0, 900.0));
    d.focus_track("Bass");
    beat(&mut d, None);
    assert_eq!(says(&d), None);
}

/// A pedal's knob and the mixer's faders and knobs go with their curves too,
/// say so, and are the hand's once it turns them.
#[test]
fn automation_reaches_the_mixer_and_the_pedals_on_the_screen() {
    let mut project = Project::factory();
    let bass = (project.tracks().iter().find(|t| t.name == "Bass"))
        .expect("a bass")
        .clone();
    let voice = project.topology().voice(bass.target).expect("its voice");
    let channel = voice.channel + 1;
    let pedal = project.fresh_ids().next().expect("an ID");
    let insert = Command::Topology(confu_song::TopologyEdit::InsertBlock {
        chain: confu_song::Chain::Voice(bass.target),
        index: 0,
        block: confu_song::Block::new(pedal, "confu.overdrive"),
    });
    insert.apply(&mut project).expect("a pedal");
    let mixer = project.topology().mixer;
    let (gain, pan) = (format!("ch{channel}_gain"), format!("ch{channel}_pan"));
    let half = |param: &str| Lane {
        param: param.into(),
        points: vec![Breakpoint {
            at: 0.0,
            value: 0.5,
            tension: 0.0,
        }],
    };
    let bare = project.clone();
    super::lanes::draw(
        &mut project,
        mixer,
        PatternId(0),
        &[half(&gain), half(&pan)],
    );
    super::lanes::draw(&mut project, pedal, PatternId(0), &[half("drive")]);
    let heard = |d: &Driver, block, param: &str| {
        let slot = confu_song::slot_of(d.app.session().project(), block);
        let slot = slot.expect("in the engine") as usize;
        let mut pairs = [[0.0; 2]; 16];
        let count = d.engine.modulated(slot, &mut pairs);
        let descriptor = d.engine.descriptor(slot).expect("a module");
        let index = descriptor.param_index(param).expect("a param");
        let pair = pairs[..count].iter().find(|p| p[0] == index as f32);
        descriptor.params[index].to_normalized(pair.expect("a curve on it")[1])
    };
    let sheet = [
        (mixer, &*gain, "KeyE"),
        (mixer, &*pan, "KeyE"),
        (pedal, "drive", "KeyT"),
    ];
    for (block, param, key) in sheet {
        let mut d = Driver::with(project.clone(), vec2(1440.0, 900.0));
        // The same song before it plays its curves: the knobs as they are.
        let mut resting = Driver::with(bare.clone(), vec2(1440.0, 900.0));
        for d in [&mut d, &mut resting] {
            d.focus_track("Bass");
            d.key(key, Modifiers::NONE);
            beat(d, None);
            beat(d, None);
        }
        let says = |d: &Driver| {
            let said = [Text::CurveMoves, Text::CurveWaits].map(|t| Some(t.name()));
            let of = |said| {
                d.nodes
                    .iter()
                    .filter(|(_, n)| n.description() == said)
                    .count()
            };
            said.map(of)
        };
        let [moves, 0] = says(&d) else {
            panic!("{param}: nothing waits")
        };
        assert!(moves > 0, "{param}: it says so");
        let label = match param {
            "drive" => "Drive".to_owned(),
            p if p == gain => Text::Level.with("Bass"),
            _ => Text::PanOf.with("Bass"),
        };
        let home = d.centre(&label);
        assert_ne!(picture(&d, &label), picture(&resting, &label), "{param}");
        assert!((heard(&d, block, param) - 0.5).abs() < 1e-3);
        beat(&mut d, Some((Phase::Down, home)));
        for n in 1..=6 {
            beat(
                &mut d,
                Some((Phase::Move, home - vec2(0.0, 5.0 * n as f32))),
            );
        }
        beat(&mut d, Some((Phase::Up, home - vec2(0.0, 30.0))));
        beat(&mut d, None);
        let left = heard(&d, block, param);
        assert!(
            (0.52..0.95).contains(&left),
            "{param}: {left}, on from the curve"
        );
        assert_eq!(says(&d), [moves - 1, 1], "{param} waits");
        d.tap(Text::BackToCurves.name());
        beat(&mut d, None);
        assert!((heard(&d, block, param) - 0.5).abs() < 1e-3);
    }
}

/// Where the paint of the control called `label` lies.
fn picture(d: &Driver, label: &str) -> Vec<[u32; 2]> {
    let b = d.node(label).bounds().expect("bounds");
    let from = pos2(b.x0 as f32, b.y0 as f32);
    let at = Rect::from_min_max(from, pos2(b.x1 as f32, b.y1 as f32));
    let meshes = d.painted().iter().filter_map(|p| match &p.primitive {
        egui::epaint::Primitive::Mesh(mesh) => Some(mesh.vertices.iter()),
        _ => None,
    });
    let within = meshes.flatten().filter(|v| at.contains(v.pos));
    within
        .map(|v| [v.pos.x.to_bits(), v.pos.y.to_bits()])
        .collect()
}

/// How much of the cutoff's slider on the glass is lit.
fn lit(d: &Driver) -> usize {
    let b = d.node("Cutoff").bounds().expect("bounds");
    let at = Rect::from_min_max(
        pos2(b.x0 as f32, b.y0 as f32),
        pos2(b.x1 as f32, b.y1 as f32),
    );
    let bright = |c: egui::Color32| c.a() == 255 && c.r().max(c.g()).max(c.b()) > 130;
    (d.painted().iter())
        .filter_map(|p| match &p.primitive {
            egui::epaint::Primitive::Mesh(mesh) => Some(mesh.vertices.iter()),
            _ => None,
        })
        .flatten()
        .filter(|v| bright(v.color) && at.contains(v.pos))
        .count()
}

/// The control goes with its curve while that plays, and stands where the
/// hand left it while the curve waits.
#[test]
fn automation_control_moves_with_its_curve() {
    let mut d = open(true);
    until(&mut d, 1.0);
    let low = lit(&d);
    until(&mut d, 14.0);
    let high = lit(&d);
    assert!(high > low + 8, "{low} lit, then {high}");
    turn(&mut d, -60.0);
    until(&mut d, 17.0);
    let left = lit(&d);
    until(&mut d, 28.0);
    assert!(waits(&d));
    assert_eq!(lit(&d), left, "the hand's");
}

/// The picture on the glass goes with the curve too: its point, and what a
/// screen reader says of it.
#[test]
fn automation_control_takes_its_picture_along() {
    let mut d = open(true);
    let point = |d: &Driver| {
        let node = d.node("Cutoff point");
        let at = node.bounds().expect("bounds");
        (f64::midpoint(at.x0, at.x1), node.value().map(str::to_owned))
    };
    until(&mut d, 1.0);
    let low = point(&d);
    until(&mut d, 14.0);
    let high = point(&d);
    assert!(high.0 > low.0 + 40.0, "{low:?}, then {high:?}");
    assert_ne!(low.1, high.1);
}

/// A curve that goes round each beat is heard and shown so; one that is
/// off leaves the control to its knob.
#[test]
fn automation_a_beats_curve_pumps_and_one_that_is_off_is_not_heard() {
    use confu_song::automation::{Drawing, Every, kept};
    let point = |at, value| Breakpoint {
        at,
        value,
        tension: 0.0,
    };
    let points = [point(0.0, 0.2), point(3.5, 0.9)];
    let mut project = song(climb());
    let bass = project.tracks().iter().find(|t| t.name == "Bass");
    let block = bass.expect("a bass").target;
    let cutoff = project.drawable(block, "cutoff").expect("a control");
    let set = |project: &mut Project, off| {
        let command = Command::SetCurve {
            block,
            param: "cutoff".into(),
            over: PatternId(0).into(),
            points: Some(Drawing {
                points: kept(cutoff, &points),
                every: Every::Beat,
                off,
            }),
        };
        command.apply(project).expect("a curve");
    };
    set(&mut project, false);
    let mut d = Driver::with(project.clone(), vec2(1440.0, 900.0));
    d.focus_track("Bass");
    d.tap(Text::Play.name());
    beat(&mut d, None);
    let (mut least, mut most) = (1.0_f64, 0.0_f64);
    for _ in 0..60 {
        beat(&mut d, None);
        let at = step(&d).rem_euclid(4.0);
        // Next to where it starts over, the block may be on either side.
        if (0.2..3.8).contains(&at) {
            let drawn = lane_at(&points, at).expect("a curve");
            assert!(close(heard(&d), drawn), "{at}: {} {drawn}", heard(&d));
        }
        least = least.min(heard(&d));
        most = most.max(heard(&d));
    }
    assert!(least < 0.3 && most > 0.8, "{least} {most}");

    set(&mut project, true);
    let mut d = Driver::with(project, vec2(1440.0, 900.0));
    d.focus_track("Bass");
    d.tap(Text::Play.name());
    beat(&mut d, None);
    assert_eq!(plays(&d), None);
}
