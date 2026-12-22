//! Tests of single pedals on a track's board: their knobs, switches and
//! screens, each through the app with the engine playing.

use super::returns::{WIDE, press};
use super::*;
use confu_song::{Block, Chain, Command, TopologyEdit};

/// The rack open on the track called `track`, with the pedal called
/// `name` put last on its board.
fn with_pedal(track: &str, name: &str) -> Driver {
    on_board(Project::legacy_factory(), track, name)
}

/// The same on `song`.
fn on_board(song: Project, track: &str, name: &str) -> Driver {
    let mut d = Driver::with(song, WIDE);
    d.focus_track(track);
    d.key("KeyT", Modifiers::NONE);
    d.frame(Vec::new());
    press(&mut d, Text::AddEffect.name());
    press(&mut d, name);
    assert!(d.shows(&Text::RemoveSaid.with(name)), "{name} is on");
    d
}

/// The pedals on the board of the track in focus.
fn board(d: &Driver) -> Vec<Block> {
    let session = d.app.session();
    let topology = session.project().topology();
    let track = session.selection().track().expect("a track in focus");
    let track = (session.project().tracks().iter()).find(|t| t.seq == track);
    let voice = topology.voice(track.expect("in the song").target);
    let chain = Chain::Voice(voice.expect("a voice").instrument.id);
    topology.chain(chain).expect("a board").to_vec()
}

/// `param` of the last pedal on the board.
fn last(d: &Driver, param: &str) -> f64 {
    let pedal = *board(d).last().expect("a pedal");
    let module = descriptor(pedal.module).expect("registered");
    let param = &module.params[module.param_index(param).expect("its setting")];
    let project = d.app.session().project();
    let stored = project.param(pedal.id, param.id);
    stored.unwrap_or_else(|| project.parameter_default(pedal.id, param))
}

/// D1: one undo takes back one edit, whether on the board or in the song.
#[test]
fn the_board_and_the_song_undo_one_edit_at_a_time() {
    let mut d = Driver::sized(WIDE);
    d.focus_track("Bass");
    d.key("KeyT", Modifiers::NONE);
    d.frame(Vec::new());
    let rows = |d: &Driver| {
        let session = d.app.session();
        let song = session.project().song(session.selection().song());
        song.expect("a song").rows.clone()
    };
    let (bare, unarranged) = (board(&d), rows(&d));
    press(&mut d, Text::AddEffect.name());
    press(&mut d, "Delay");
    let pedal = board(&d);
    assert_eq!(pedal.len(), bare.len() + 1);

    press(&mut d, Text::ShowProject.name());
    press(&mut d, &Text::AddRow.with("A01"));
    let arranged = rows(&d);
    let n = arranged.len();
    assert_eq!(n, unarranged.len() + 1);
    press(&mut d, &Text::SongRow.with(format!("{n} A01, 1 bar")));
    press(&mut d, Text::MoreBars.name());
    assert_eq!(rows(&d)[n - 1].bars, 2);

    d.key("KeyZ", Modifiers::COMMAND);
    assert_eq!((rows(&d), board(&d)), (arranged.clone(), pedal.clone()));
    d.key("KeyZ", Modifiers::COMMAND);
    assert_eq!((rows(&d), board(&d)), (unarranged.clone(), pedal.clone()));
    d.key("KeyZ", Modifiers::COMMAND);
    assert_eq!((rows(&d), board(&d)), (unarranged, bare));
    for _ in 0..3 {
        d.key("KeyZ", Modifiers::COMMAND | Modifiers::SHIFT);
    }
    assert_eq!(board(&d), pedal);
    assert_eq!(rows(&d)[n - 1].bars, 2);
}

/// D1: a pedal this build doesn't know keeps its place and says so; the
/// sound goes through, the song keeps its settings through other edits,
/// and Remove takes it off.
#[test]
fn a_pedal_from_a_newer_version_keeps_its_place_and_passes_sound() {
    // A song with a fuzz on the bass, whose fuzz a later version renamed.
    let mut d = with_pedal("Bass", "Psychotonic");
    let pedal = board(&d).last().expect("the fuzz").id.to_string();
    d.drag_by("Fuzz", vec2(0.0, -40.0));
    let plain = Project::legacy_factory();
    let song = d.app.session().project().to_json();
    assert!(!plain.to_json().contains("confu.fuzz"));
    let song = song
        .replace("confu.fuzz", "confu.wah")
        .replace("\"fuzz\"", "\"sweep\"");
    let song = Project::from_json(&song).expect("a song with a newer pedal opens");

    let mut d = Driver::with(song, WIDE);
    d.focus_track("Bass");
    d.key("KeyT", Modifiers::NONE);
    d.frame(Vec::new());
    let name = "Missing pedal";
    assert_eq!(d.node(name).role(), Role::Group);
    assert!(d.shows(&Text::NewerPedal.with("confu.wah")), "it says why");
    assert!(!d.shows(&Text::OnSaid.with(name)), "nothing to switch");

    // It sounds as the song does without it.
    let mut without = Driver::with(plain, WIDE);
    let heard = |d: &mut Driver| -> Vec<f32> {
        d.key("Space", Modifiers::NONE);
        (0..16).map(|_| d.hear(6000)).collect()
    };
    let through = heard(&mut d);
    assert!(through.iter().any(|&p| p > 0.01), "{through:?}");
    assert_eq!(through, heard(&mut without));

    let kept = |d: &Driver| {
        let text = d.app.session().project().to_json();
        let song = confu_json::parse(&text).expect("the song reads");
        let params = song.get("params").and_then(|p| p.get(&pedal)).cloned();
        (text.contains("\"confu.wah\""), params)
    };
    let before = kept(&d);
    let sweep = before.1.as_ref().and_then(|p| p.get("sweep"));
    assert!(before.0 && sweep.is_some(), "{before:?}");
    press(&mut d, Text::AddEffect.name());
    press(&mut d, "Delay");
    assert_eq!(kept(&d), before, "another edit leaves it alone");
    press(&mut d, &Text::RemoveSaid.with(name));
    assert_eq!(kept(&d), (false, None));
    assert!(!d.shows(name));
}

/// D1: a bypassed Delay is cut at once; with its trails on, its echoes
/// ring out.
#[test]
fn a_time_pedal_cuts_when_bypassed_unless_its_trails_are_on() {
    // No return rings on beside the pedal.
    let mut song = Project::legacy_factory();
    for send in 0..confu_song::MAX_RETURNS {
        if song.topology().return_on(send).is_some() {
            let close = Command::Topology(TopologyEdit::RemoveReturn(send));
            close.apply(&mut song).expect("a return closes");
        }
    }
    let left = |trails: bool| {
        let mut d = on_board(song.clone(), "Bass", "Delay");
        let toggle = Text::TrailsOf.with("Delay");
        assert!(!d.on(&toggle), "off at first");
        if trails {
            press(&mut d, &toggle);
        }
        assert_eq!(d.on(&toggle), trails);
        d.key("Space", Modifiers::NONE);
        for _ in 0..16 {
            d.hear(d.sixteenth());
        }
        d.key("Space", Modifiers::NONE);
        press(&mut d, &Text::OnSaid.with("Delay"));
        // The last notes let go.
        for _ in 0..4 {
            d.hear(d.sixteenth());
        }
        (0..8).fold(0.0_f32, |p, _| p.max(d.hear(d.sixteenth())))
    };
    let (cut, rung) = (left(false), left(true));
    assert!(cut < 1e-3 && rung > 0.02, "cut {cut}, rung out {rung}");
    let d = with_pedal("Bass", "BatCat");
    assert!(
        !d.shows(&Text::TrailsOf.with("BatCat")),
        "no time, no trails"
    );
}

/// D1: each pedal's four knobs stand in order over its foot, each on its
/// own setting, and its blend beside the footswitch.
#[test]
fn a_pedals_four_knobs_and_its_blend_turn_their_settings() {
    for (name, knobs) in [
        (
            "BananaMontana",
            [
                ("Mode", "mode"),
                ("Drive", "drive"),
                ("Tone", "tone"),
                ("Output", "output"),
            ],
        ),
        (
            "Psychotonic",
            [
                ("Fuzz", "fuzz"),
                ("Bias", "bias"),
                ("Tone", "tone"),
                ("Octave", "octave"),
            ],
        ),
        (
            "Ensemble",
            [
                ("Mode", "mode"),
                ("Rate", "rate"),
                ("Depth", "depth"),
                ("Shimmer", "shimmer"),
            ],
        ),
    ] {
        let mut d = with_pedal("Bass", name);
        let pedal = d.node(name).bounds().expect("bounds");
        let on = |d: &Driver, label: &str| {
            let find = |(_, n): &&(NodeId, Node)| {
                n.role() == Role::Slider
                    && d.name(n).as_deref() == Some(label)
                    && n.bounds()
                        .is_some_and(|b| b.y0 >= pedal.y0 && b.x0 >= pedal.x0)
            };
            let node = d.nodes.iter().find(find);
            let node = node.unwrap_or_else(|| panic!("{name} has no {label}"));
            node.1.bounds().expect("bounds")
        };
        let foot = d.node(&Text::OnSaid.with(name)).bounds().expect("bounds");
        let mut left = pedal.x0;
        for (label, param) in knobs.into_iter().chain([("Mix", "mix")]) {
            let at = on(&d, label);
            if param == "mix" {
                assert!(at.x0 >= foot.x1 && at.y0 < foot.y1 && at.y1 > foot.y0);
            } else {
                assert!(at.x0 > left, "{name}: {label} in its order");
                assert!(at.y1 <= foot.y0, "{name}: {label} over the foot");
                left = at.x0;
            }
            let was = last(&d, param);
            let others = |d: &Driver| -> Vec<f64> {
                let all = knobs.iter().map(|k| k.1).chain(["mix"]);
                all.filter(|p| *p != param).map(|p| last(d, p)).collect()
            };
            let rest = others(&d);
            // Drawn up, or down from the top of its travel.
            let from = pos2(
                ((at.x0 + at.x1) / 2.0) as f32,
                ((at.y0 + at.y1) / 2.0) as f32,
            ) * d.scale();
            for way in [-1.0, 1.0] {
                if last(&d, param) == was {
                    d.down(from);
                    for k in 1..=8 {
                        d.moved(from + vec2(0.0, way * 15.0 * k as f32));
                    }
                    d.up(from + vec2(0.0, way * 120.0));
                }
            }
            assert!(last(&d, param) != was, "{name}: {label} turns {param}");
            assert_eq!(others(&d), rest, "{name}: {label} turns nothing else");
        }
    }
}

/// D1: Marsattacks's keys switch its tape heads, never the last one, and
/// its mode.
#[test]
fn marsattacks_switches_its_heads_and_its_mode() {
    let mut d = with_pedal("Bass", "Marsattacks");
    let name = "Marsattacks";
    assert_eq!(d.node(&Text::HeadsOf.with(name)).role(), Role::Group);
    assert_eq!(d.node(&Text::ModeOf.with(name)).role(), Role::RadioGroup);
    let heads = |d: &mut Driver| [1, 2, 3].map(|n| d.on(&Text::Head.with(n)));
    assert_eq!(heads(&mut d), [true, false, true]);
    for (press_on, on) in [
        (2, [true, true, true]),
        (1, [false, true, true]),
        (3, [false, true, false]),
        (2, [false, true, false]),
        (1, [true, true, false]),
        (2, [true, false, false]),
    ] {
        press(&mut d, &Text::Head.with(press_on));
        assert_eq!(heads(&mut d), on, "after Head {press_on}");
        let set = confu_modules::echo::heads(last(&d, "heads") as f32);
        assert_eq!([1, 2, 4].map(|bit| set & bit != 0), on, "in the song");
    }
    assert!(d.on("Tape") && !d.on("BBD"));
    press(&mut d, "BBD");
    assert!(d.on("BBD") && !d.on("Tape"));
    assert_eq!(last(&d, "mode"), 1.0);
    d.key("KeyZ", Modifiers::COMMAND);
    assert_eq!(last(&d, "mode"), 0.0, "one press, one undo");
}

/// The number of the slider called `label`.
fn number(d: &Driver, label: &str) -> f64 {
    let node = d.node(label);
    assert_eq!(node.role(), Role::Slider, "{label}");
    node.numeric_value().expect("a slider's number")
}

/// Where the white dot is along the RonaldDuck's curve, if it shows one:
/// it is the last thing painted there.
fn dot(d: &Driver) -> Option<f32> {
    let screen = d.node(&Text::CurveOf.with("RonaldDuck")).bounds()?;
    let (left, width) = (screen.x0 as f32, screen.width() as f32);
    let inside = Rect::from_min_max(
        pos2(left, screen.y0 as f32),
        pos2(left + width, screen.y1 as f32),
    );
    let dot = (d.painted.iter().rev())
        .filter_map(|p| match &p.primitive {
            egui::epaint::Primitive::Mesh(mesh) => Some(mesh.vertices.iter().rev()),
            _ => None,
        })
        .flatten()
        .filter(|v| v.color.a() == 255 && inside.contains(v.pos))
        .take_while(|v| v.color == Color32::WHITE)
        .fold(Rect::NOTHING, |r, v| r.union(Rect::from_pos(v.pos)));
    (dot.is_positive() && dot.width() < width / 4.0).then(|| (dot.center().x - left) / width)
}

/// D1, D2: the curve on the RonaldDuck's screen is the one that plays, its
/// dot rides it in time, and its handles, its knobs and its trigger all
/// edit the one pedal.
#[test]
fn ronaldduck_draws_its_curve_rides_it_in_time_and_reshapes_from_a_handle() {
    let name = "RonaldDuck";
    let mut d = with_pedal("Bass", name);
    assert_eq!(d.node(&Text::CurveOf.with(name)).role(), Role::Group);
    let [floor, middle, end] = [Text::DepthAndHoldOf, Text::ShapeOf, Text::ReleaseOf];
    let [floor, middle, end] = [floor, middle, end].map(|t| t.with(name));
    let near = |a: f64, b: f64| (a - b).abs() < 1.0e-6;
    assert!(near(number(&d, &floor), 0.6));

    // A handle goes the way of the arrow, and the knob follows.
    d.focus_on(&floor);
    d.key("ArrowDown", Modifiers::NONE);
    assert!(near(last(&d, "depth"), 0.62), "{}", last(&d, "depth"));
    assert!(near(number(&d, "Depth"), 0.62), "its knob follows");
    let hold = last(&d, "hold");
    d.key("ArrowRight", Modifiers::SHIFT);
    assert!(near(last(&d, "hold"), hold + 0.1));
    d.focus_on(&middle);
    let release = last(&d, "release");
    d.key("ArrowRight", Modifiers::NONE);
    assert!(near(last(&d, "release"), release + 0.02));
    let shape = last(&d, "shape");
    d.key("ArrowUp", Modifiers::NONE);
    assert!(near(last(&d, "shape"), shape + 0.04));

    // One finger takes the floor both ways, one undo takes it back.
    let was = (last(&d, "depth"), last(&d, "hold"));
    d.drag_by(&floor, vec2(-20.0, -15.0));
    let now = (last(&d, "depth"), last(&d, "hold"));
    assert!(
        now.0 < was.0 - 0.05 && now.1 < was.1 - 0.02,
        "{was:?} {now:?}"
    );
    d.key("KeyZ", Modifiers::COMMAND);
    assert_eq!((last(&d, "depth"), last(&d, "hold")), was);
    d.drag_by(&end, vec2(-20.0, 0.0));
    assert!(last(&d, "release") < release - 0.02);

    // The dot is where the song is in the beat, and rests with it.
    assert_eq!(dot(&d), None);
    press(&mut d, Text::Play.name());
    let mut seen = Vec::new();
    for _ in 0..8 {
        d.hear(d.sixteenth() * 3 / 4);
        let beat = d.engine.position() / confu_sdk::PPQ;
        let at = dot(&d).expect("the dot rides");
        let along = beat.fract() as f32;
        assert!((at - along).abs() < 0.05, "{at} at {along} of the beat");
        seen.push(at);
    }
    assert!(seen.iter().any(|&x| x < 0.3) && seen.iter().any(|&x| x > 0.7));

    // Keyed to the kick, it follows its notes: a level in the dot's place.
    let trigger = Text::TriggerOf.with(name);
    assert_eq!(d.node(&trigger).value(), Some("Beat"));
    let tracks = d.app.session().project().tracks();
    let (kick, choices) = (tracks[d.track("Kick")].seq, tracks.len());
    for _ in 0..choices {
        if board(&d).last().expect("the duck").key == Some(kick) {
            break;
        }
        press(&mut d, &trigger);
    }
    assert_eq!(d.node(&trigger).value(), Some("Kick notes"));
    assert_eq!(last(&d, "source"), 1.0);
    assert_eq!(dot(&d), None);
    let level = Text::LevelOf.with(name);
    let mut lows = f64::INFINITY;
    for _ in 0..64 {
        d.hear(d.sixteenth() / 4);
        lows = lows.min(d.node(&level).numeric_value().expect("its level"));
    }
    assert!(lows < 0.6, "the kick turns it down: {lows}");
    // The keys turn the trigger back to the beat.
    d.focus_on(&trigger);
    while last(&d, "source") != 0.0 {
        d.key("ArrowUp", Modifiers::NONE);
    }
    assert_eq!(board(&d).last().expect("the duck").key, None);
    d.hear(128);
    assert!(dot(&d).is_some());
}
