//! What the strip holds while recording (A5): the push of the stick plays
//! back as it was heard, in one undo with the rest of the take.

use super::moves::{base, beat, lanes, plays, roll, song, step, until};
use super::perform::STICK;
use super::*;
use confu_song::automation::{Breakpoint, Lane, lane_at};
use confu_song::stick::{Push, Stick};
use confu_song::{Block, BlockId, Chain, FILL, TopologyEdit};

/// The bass's song with `lanes`, its stick on the cutoff up and down and on
/// the resonance to the right.
fn routed(lanes: Vec<Lane>) -> Project {
    let mut project = song(lanes);
    let bass = project.tracks().iter().find(|t| t.name == "Bass");
    let track = bass.expect("a bass").seq;
    let push = |param: &str, amount| {
        let param = param.into();
        Some(Push { param, amount })
    };
    let ways = [
        push("cutoff", 0.4),
        push("cutoff", -0.4),
        None,
        push("resonance", 0.5),
    ];
    let stick = Some(Stick(ways));
    let set = Command::SetStick { track, stick };
    set.apply(&mut project).expect("a stick");
    project
}

/// How far the cutoff is pushed now.
fn pushed(d: &Driver) -> f64 {
    let pushes = d.pushes();
    let cutoff = pushes.iter().find(|p| p.0 == "cutoff");
    cutoff.map_or(0.0, |p| f64::from(p.1))
}

/// A finger swings the stick up and down from step `from` and lets go after
/// `lasts` steps. Returns the push at each place the hand heard.
fn swing(d: &mut Driver, from: f64, lasts: f64) -> Vec<Breakpoint> {
    until(d, from);
    let home = d.centre(STICK);
    let reach = 44.0 * d.scale();
    beat(d, Some((Phase::Down, home)));
    let begun = step(d);
    let mut path = Vec::new();
    let mut at = home;
    while step(d) < begun + lasts {
        let gone = step(d) - begun;
        at.y = home.y - reach * (0.2 + 0.7 * (gone * 0.9).sin() as f32);
        beat(d, Some((Phase::Move, at)));
        path.push(Breakpoint {
            at: d.engine.playhead() / 240.0,
            value: pushed(d),
            tension: 0.0,
        });
    }
    beat(d, Some((Phase::Up, at)));
    path
}

/// The push is a curve over what played, which the song goes back to where
/// the stick was let go; the control's own value stays and one undo takes
/// it all back.
#[test]
fn perform_record_held_effects_a_push_on_a_track_plays_back() {
    let point = |at, value| Breakpoint {
        at,
        value,
        tension: 0.0,
    };
    let old = Lane {
        param: "cutoff".into(),
        points: vec![point(0.0, 0.45), point(15.0, 0.55)],
    };
    for old in [vec![], vec![old]] {
        let mut d = Driver::with(routed(old.clone()), vec2(1440.0, 900.0));
        roll(&mut d);
        let (before, own) = (d.app.session().project().to_json(), base(&d));
        let under = |at| match old.first() {
            Some(lane) => lane_at(&lane.points, at).unwrap(),
            None => own,
        };
        let path = swing(&mut d, 3.0, 8.0);
        assert_eq!((pushed(&d), base(&d)), (0.0, own));
        let widest = |f: fn(f64, f64) -> f64| path.iter().map(|p| p.value).reduce(f).unwrap();
        assert!(widest(f64::max) - widest(f64::min) > 0.3, "{path:?}");
        assert_eq!(lanes(&d).len(), 1);
        let (first, last) = (path[0].at, path[path.len() - 1].at);

        until(&mut d, 16.0);
        d.tap(Text::Record.name());
        let mut checked = 0;
        while step(&d) < 32.0 {
            beat(&mut d, None);
            let Some(shown) = plays(&d) else { continue };
            let at = step(&d) - 16.0 - 32.0 / 6_000.0;
            if (at - first).abs() < 0.5 || (at - last).abs() < 0.5 || at > 15.9 {
                continue;
            }
            let held = at > first && at < last;
            let push = if held {
                lane_at(&path, at).unwrap()
            } else {
                0.0
            };
            let expected = (under(at) + push).clamp(0.0, 1.0);
            assert!(
                (shown - expected).abs() < 0.015,
                "{shown} for {expected} at {at}"
            );
            checked += 1;
        }
        assert!(checked > 40, "{checked}");
        d.key("KeyZ", Modifiers::COMMAND);
        assert_eq!(d.app.session().project().to_json(), before);
        assert!(!d.can_undo());
    }
}

/// Two ways at once are two curves in one undo; a take's end with the stick
/// held writes them and leaves the push to the hand; not recording, a push
/// changes nothing.
#[test]
fn perform_record_held_effects_only_in_a_take() {
    let mut d = Driver::with(routed(Vec::new()), vec2(1440.0, 900.0));
    d.focus_track("Bass");
    let before = d.app.session().project().to_json();
    d.tap(Text::Play.name());
    swing(&mut d, 1.0, 2.0);
    assert_eq!(d.app.session().project().to_json(), before);
    assert!(!d.can_undo());

    let mut d = Driver::with(routed(Vec::new()), vec2(1440.0, 900.0));
    roll(&mut d);
    let home = d.centre(STICK);
    let away = 40.0 * d.scale();
    until(&mut d, 2.0);
    beat(&mut d, Some((Phase::Down, home)));
    for _ in 0..12 {
        beat(&mut d, Some((Phase::Move, home + vec2(away, -away))));
    }
    assert!(lanes(&d).is_empty(), "written when it is let go");
    d.key("KeyR", Modifiers::SHIFT);
    assert!(!d.app.session().transport().recording());
    beat(&mut d, None);
    let written = lanes(&d);
    let mut names: Vec<_> = written.iter().map(|l| l.param.as_str()).collect();
    names.sort_unstable();
    assert_eq!(names, ["cutoff", "resonance"]);
    assert!(pushed(&d) > 0.0, "still pushed");
    beat(&mut d, Some((Phase::Up, home)));
    assert_eq!((lanes(&d), pushed(&d)), (written, 0.0));
    d.key("KeyZ", Modifiers::COMMAND);
    assert_eq!(d.app.session().project().to_json(), before);
}

/// Another track picked with the stick held: each track has the part of the
/// push that was its own.
#[test]
fn perform_record_held_effects_follow_the_selected_track() {
    let mut d = Driver::with(routed(Vec::new()), vec2(1440.0, 900.0));
    roll(&mut d);
    let up = d.centre(STICK) - vec2(0.0, 40.0 * d.scale());
    until(&mut d, 2.0);
    beat(&mut d, Some((Phase::Down, up + vec2(0.0, 40.0))));
    for _ in 0..8 {
        beat(&mut d, Some((Phase::Move, up)));
    }
    d.focus_track("Lead");
    for _ in 0..8 {
        beat(&mut d, Some((Phase::Move, up)));
    }
    beat(&mut d, Some((Phase::Up, up)));
    let bass = lanes(&d);
    let [cutoff] = bass.as_slice() else {
        panic!("{bass:?}");
    };
    assert_eq!(cutoff.param, "cutoff");
    let project = d.app.session().project();
    let lead = project.tracks()[d.track("Lead")].seq;
    let lead = &project.sequence(lead, PatternId(0)).expect("one").lanes;
    let names: Vec<_> = lead.iter().map(|l| l.param.as_str()).collect();
    assert_eq!(names, ["bend"], "the lead's own way up");
    let highest = |lane: &Lane| {
        let top = lane
            .points
            .iter()
            .max_by(|a, b| a.value.total_cmp(&b.value));
        top.expect("a point").at
    };
    assert!(highest(cutoff) < highest(&lead[0]));
}

/// The bass's song with the drums in a group that has Punch FX of its own;
/// the master's, the group's, and the mixer.
fn mixes() -> (Project, [BlockId; 3]) {
    let mut project = song(Vec::new());
    let mut fresh = project.fresh_ids();
    let (strip, id) = (fresh.next().unwrap(), fresh.next().unwrap());
    let topology = project.topology();
    let punch = topology.master.iter().find(|b| b.module == "confu.punch");
    let (punch, mixer) = (*punch.expect("Punch FX"), topology.mixer);
    let tracks = project.tracks()[..2].iter().map(|t| t.seq).collect();
    let name = "Drums".into();
    let own = Block { id, ..punch };
    let edits = [
        TopologyEdit::GroupTracks {
            tracks,
            strip,
            name,
        },
        TopologyEdit::InsertBlock {
            chain: Chain::Group(strip),
            index: 0,
            block: own,
        },
    ];
    for edit in edits {
        Command::Topology(edit).apply(&mut project).expect("a mix");
    }
    (project, [punch.id, id, mixer])
}

/// The curves the first pattern has for a mix.
fn curves(d: &Driver, block: BlockId) -> Vec<Lane> {
    let lanes = d.app.session().project().lanes(block, PatternId(0));
    lanes.expect("a mix").to_vec()
}

/// The value the engine plays a mix's `id` at: a curve's, or its own.
fn sounds(d: &Driver, block: BlockId, id: &str) -> f64 {
    let slot = confu_song::slot_of(d.app.session().project(), block).expect("a slot") as usize;
    let index = d.engine.descriptor(slot).unwrap().param_index(id).unwrap();
    let mut pairs = [[0.0; 2]; 16];
    let count = d.engine.modulated(slot, &mut pairs);
    let curve = pairs[..count].iter().find(|p| p[0] == index as f32);
    curve
        .map_or(d.engine.params(slot).unwrap()[index], |p| p[1])
        .into()
}

/// Picks the mix, the drums' or the master, and counts in.
fn roll_mix(d: &mut Driver, group: bool) {
    if group {
        d.focus_track("Kick");
        d.key("KeyT", Modifiers::NONE);
        d.frame(Vec::new());
        d.tap(Text::TargetGroup.name());
    } else {
        d.key("Digit0", Modifiers::NONE);
    }
    d.frame(Vec::new());
    d.tap(Text::Record.name());
    d.tap(Text::Play.name());
    for _ in 0..70 {
        if d.app.session().transport().recording() {
            return;
        }
        beat(d, None);
    }
    panic!("it never counted in");
}

/// Holds `key` from step `from` to `to`; returns where it was heard.
fn hold(d: &mut Driver, key: Key, from: f64, to: f64) -> [f64; 2] {
    [(from, true), (to, false)].map(|(at, down)| {
        until(d, at);
        // The key's own frame is a sixtieth of a second on.
        let heard = (d.engine.playhead() + 32.0) / 240.0;
        d.keyed(key, down);
        heard
    })
}

/// The stick, REPEAT, ARP and FILL held on the master and on a group play
/// back on that mix where they were heard and as they were, in one undo.
#[test]
fn perform_record_held_effects_a_mix_plays_back_what_was_held() {
    for group in [false, true] {
        let (project, [master, own, mixer]) = mixes();
        let (mix, other) = if group { (own, master) } else { (master, own) };
        let mut d = Driver::with(project, vec2(1440.0, 900.0));
        roll_mix(&mut d, group);
        let before = d.app.session().project().to_json();
        let fill = hold(&mut d, Key::F, 1.0, 2.5);
        // The stick swings the filter.
        until(&mut d, 3.0);
        let home = d.centre(Text::StickMix.name());
        let reach = 44.0 * d.scale();
        beat(&mut d, Some((Phase::Down, home)));
        let mut path = Vec::new();
        let mut at = home;
        while step(&d) < 7.0 {
            at.y = home.y - reach * (0.2 + 0.7 * ((step(&d) - 3.0) * 1.2).sin() as f32);
            beat(&mut d, Some((Phase::Move, at)));
            path.push(Breakpoint {
                at: d.engine.playhead() / 240.0,
                value: sounds(&d, mix, "filter"),
                tension: 0.0,
            });
        }
        beat(&mut d, Some((Phase::Up, at)));
        let widest = |f: fn(f64, f64) -> f64| path.iter().map(|p| p.value).reduce(f).unwrap();
        assert!(widest(f64::max) - widest(f64::min) > 0.6, "{path:?}");
        let repeat = hold(&mut d, Key::G, 8.0, 10.0);
        let arp = hold(&mut d, Key::H, 12.0, 14.0);
        beat(&mut d, None);

        let mut names: Vec<_> = curves(&d, mix).into_iter().map(|l| l.param).collect();
        names.sort_unstable();
        assert_eq!(names, ["arp", "filter", "repeat", "repeat_div"]);
        assert!(curves(&d, other).is_empty() && lanes(&d).is_empty());
        let [filled] = &curves(&d, mixer)[..] else {
            panic!("no fill");
        };
        assert_eq!(filled.param, FILL);
        let [off, on, end] = filled.points[..] else {
            panic!("{filled:?}");
        };
        assert_eq!([off.value, on.value, end.value], [0.0, 1.0, 0.0]);
        let late = (on.at - fill[0]).abs() + (end.at - fill[1]).abs();
        assert!(late < 0.3, "{filled:?} for {fill:?}");

        until(&mut d, 16.0);
        d.tap(Text::Record.name());
        let mut checked = 0;
        while step(&d) < 32.0 {
            beat(&mut d, None);
            let at = step(&d) - 16.0 - 32.0 / 6_000.0;
            let near = |edge: f64| (at - edge).abs() < 0.3;
            let within = |[from, to]: [f64; 2]| at > from && at < to;
            let stick = [path[0].at, path[path.len() - 1].at];
            if at > 15.9 || [fill, stick, repeat, arp].concat().into_iter().any(near) {
                continue;
            }
            let on = within(repeat) || within(arp);
            assert_eq!(sounds(&d, mix, "repeat"), f64::from(u8::from(on)), "{at}");
            let style = f64::from(u8::from(within(arp)));
            assert_eq!(sounds(&d, mix, "arp"), style, "{at}");
            assert_eq!(sounds(&d, other, "repeat"), 0.0);
            let filter = if within(stick) {
                lane_at(&path, at).unwrap()
            } else {
                0.0
            };
            // The filter goes from -1 to 1: 0.015 of its range.
            let shown = sounds(&d, mix, "filter");
            assert!(
                (shown - filter).abs() < 0.03,
                "{shown} for {filter} at {at}"
            );
            checked += 1;
        }
        assert!(checked > 35, "{checked}");
        d.key("KeyZ", Modifiers::COMMAND);
        assert_eq!(d.app.session().project().to_json(), before);
        assert!(!d.can_undo());
    }
}

/// Not recording, what is held on a mix is never the song's; a take's end
/// writes what is still held, and a scene is no hold.
#[test]
fn perform_record_held_effects_a_mix_only_in_a_take() {
    let (project, [master, _, mixer]) = mixes();
    let mut d = Driver::with(project.clone(), vec2(1440.0, 900.0));
    d.key("Digit0", Modifiers::NONE);
    let before = d.app.session().project().to_json();
    d.tap(Text::Play.name());
    hold(&mut d, Key::G, 1.0, 2.0);
    hold(&mut d, Key::F, 3.0, 4.0);
    assert_eq!(d.app.session().project().to_json(), before);
    assert!(!d.can_undo());

    let mut d = Driver::with(project, vec2(1440.0, 900.0));
    roll_mix(&mut d, false);
    until(&mut d, 2.0);
    d.keyed(Key::G, true);
    until(&mut d, 4.0);
    assert!(curves(&d, master).is_empty(), "written when it is let go");
    d.key("KeyR", Modifiers::SHIFT);
    beat(&mut d, None);
    let written = curves(&d, master);
    assert_eq!(written.len(), 2, "{written:?}");
    d.keyed(Key::G, false);
    beat(&mut d, None);
    assert_eq!(curves(&d, master), written);
    assert!(curves(&d, mixer).is_empty());
    d.key("KeyZ", Modifiers::COMMAND);
    assert_eq!(d.app.session().project().to_json(), before);
}

/// CLEAR empties what a take left on the mixes with the pattern's steps, in
/// its one undo.
#[test]
fn perform_record_held_effects_clear_empties_the_mixes() {
    let (mut project, [master, own, mixer]) = mixes();
    for (track, param) in [(master, "gate"), (own, "wash"), (mixer, FILL)] {
        let points = vec![Breakpoint {
            at: 0.0,
            value: 1.0,
            tension: 0.0,
        }];
        let param = param.into();
        let lanes = vec![Lane { param, points }];
        let pattern = PatternId(0);
        let set = Command::SetLanes {
            track,
            pattern,
            lanes,
        };
        set.apply(&mut project).expect("lanes");
    }
    let mut d = Driver::with(project, vec2(1440.0, 900.0));
    let before = d.app.session().project().to_json();
    d.tap(Text::Clear.name());
    for mix in [master, own, mixer] {
        assert!(curves(&d, mix).is_empty());
    }
    d.key("KeyZ", Modifiers::COMMAND);
    assert_eq!(d.app.session().project().to_json(), before);
}
