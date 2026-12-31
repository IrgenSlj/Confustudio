//! Tests of single pedals on a track's board: their knobs, switches and
//! screens, each through the app with the engine playing.

use super::returns::{WIDE, press};
use super::*;
use confu_song::{Block, Chain, Command, KeySource, TopologyEdit};

/// The rack open on the track called `track`, with the pedal called
/// `name` put last on its board.
pub fn with_pedal(track: &str, name: &str) -> Driver {
    on_board((Project::legacy_factory(), WIDE), track, name)
}

/// The same on `song` in `window`.
fn on_board((song, window): (Project, Vec2), track: &str, name: &str) -> Driver {
    let mut d = Driver::with(song, window);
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
    press(&mut d, Text::SongTab.name());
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
        let mut d = on_board((song.clone(), WIDE), "Bass", "Delay");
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

/// D1: Marsattack's keys switch its tape heads, never the last one, and
/// its mode.
#[test]
fn marsattack_switches_its_heads_and_its_mode() {
    let mut d = with_pedal("Bass", "Marsattack");
    let name = "Marsattack";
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

/// The owner's wish: the wheel turns the knob under it, down as well as
/// up. Beside the knobs it scrolls the rack, and goes on doing so when a
/// knob comes under the pointer.
#[test]
fn the_wheel_turns_a_pedals_knob_and_beside_it_scrolls_the_rack() {
    let mut d = with_pedal("Bass", "Delay");
    for pedal in ["Reverb", "Fabulous EQ", "Delay"] {
        press(&mut d, Text::AddEffect.name());
        press(&mut d, pedal);
    }
    scroll(&mut d, "Fabulous EQ", 0.0);
    let knob = "Band 4 Dyn";
    let (at, was) = (d.centre(knob), last(&d, "b4_dyn"));
    d.wheel(at, vec2(0.0, -40.0));
    d.frame(Vec::new());
    assert!(last(&d, "b4_dyn") < was, "it turns down");
    assert_eq!(d.centre(knob), at, "and the rack stays");
    d.idle(300.0);

    let was = last(&d, "b4_dyn");
    let pedal = d.node("Fabulous EQ").bounds().expect("bounds");
    let bare = pos2((pedal.x0 as f32 + 4.0) * d.scale(), at.y);
    d.wheel(bare, vec2(0.0, -20.0));
    d.frame(Vec::new());
    let on = d.centre(knob);
    assert!(on.y < at.y - 10.0, "{on:?} from {at:?}");
    d.wheel(on, vec2(0.0, -60.0));
    d.frame(Vec::new());
    assert!(d.centre(knob).y < on.y - 10.0, "the scroll goes on");
    assert_eq!(last(&d, "b4_dyn"), was);
}

/// Every point painted on the screen of the Fabulous EQ, not under it.
fn on_glass(d: &Driver) -> Vec<Pos2> {
    let b = d.node(&Text::CurveOf.with("Fabulous EQ")).bounds();
    let b = b.expect("bounds");
    let glass = Rect::from_min_max(
        pos2(b.x0 as f32, b.y0 as f32),
        pos2(b.x1 as f32, b.y1 as f32),
    );
    let rack = d.node(Text::EffectsRack.name()).bounds().expect("bounds");
    let over = |p: &&egui::ClippedPrimitive| p.clip_rect.left() >= rack.x0 as f32;
    (d.painted().iter().filter(over))
        .filter_map(|p| match &p.primitive {
            egui::epaint::Primitive::Mesh(mesh) => Some(&mesh.vertices),
            _ => None,
        })
        .flatten()
        .filter(|v| v.color.a() > 0 && glass.contains(v.pos))
        .map(|v| ((v.pos - glass.min) / glass.size()).to_pos2())
        .collect()
}

/// Turns the wheel by `by` beside the knobs of `pedal`, which shows in the
/// middle of the rack.
fn scroll(d: &mut Driver, pedal: &str, by: f32) {
    let left = d.node(pedal).bounds().expect("bounds").x0 as f32;
    let y = d.centre(Text::EffectsRack.name()).y;
    d.wheel(pos2((left + 4.0) * d.scale(), y), vec2(0.0, by));
    d.frame(Vec::new());
    d.frame(Vec::new());
}

/// D1, D2: the sound of the EQ on the board in view stands behind its
/// curve, and the engine measures none while no EQ shows.
#[test]
fn the_engine_measures_a_spectrum_only_for_the_eq_in_view() {
    let song = include_str!("../../../../examples/gb1-stress.confu-song.json");
    let song = confu_legacy::open(song).expect("the heaviest demo opens");
    let mut d = Driver::with(song, vec2(414.0, 715.0));
    let slot = |d: &Driver, block| {
        confu_song::slot_of(d.app.session().project(), block).map(|slot| slot as usize)
    };
    press(&mut d, Text::Play.name());
    d.hear(4800);
    assert_eq!(d.engine.watching(), None);

    d.key("KeyT", Modifiers::NONE);
    d.frame(Vec::new());
    assert_eq!(d.engine.watching(), slot(&d, 300), "the first track's");
    let bare = on_glass(&d);
    d.hear(9600);
    let bands: Vec<f32> = d.engine.bands().expect("bands").db().collect();
    let loudest = (0..bands.len()).max_by(|&a, &b| bands[a].total_cmp(&bands[b]));
    let loudest = (loudest.expect("a band") as f32 + 0.5) / bands.len() as f32;
    let bars: Vec<Pos2> = (on_glass(&d).into_iter())
        .filter(|p| !bare.contains(p))
        .collect();
    let top = bars.iter().min_by(|a, b| a.y.total_cmp(&b.y));
    let top = top.expect("bars behind the curve");
    assert!((top.x - loudest).abs() < 0.06, "{top:?} for {loudest}");

    // Scrolled out of view, it is let go.
    let curve = Text::CurveOf.with("Fabulous EQ");
    scroll(&mut d, "Fabulous EQ", -2000.0);
    assert!(!d.shows(&curve));
    assert_eq!(d.engine.watching(), None);
    scroll(&mut d, "BadDog", 2000.0);
    assert_eq!(d.engine.watching(), slot(&d, 300));
    // The master's chain has its own.
    press(&mut d, Text::Master.name());
    assert_eq!(d.engine.watching(), slot(&d, 390), "the master's");

    d.key("KeyT", Modifiers::NONE);
    d.frame(Vec::new());
    assert_eq!(d.engine.watching(), None, "the rack is shut");
}

/// The number of the slider called `label`.
fn number(d: &Driver, label: &str) -> f64 {
    let node = d.node(label);
    assert_eq!(node.role(), Role::Slider, "{label}");
    node.numeric_value().expect("a slider's number")
}

/// The dot's ink.
const IVORY: Color32 = Color32::from_rgb(0xff, 0xf3, 0xd6);

/// Where the ivory dot is along the RonaldDuck's curve, if it shows one:
/// it is the last thing painted there.
fn dot(d: &Driver) -> Option<f32> {
    let screen = d.node(&Text::CurveOf.with("RonaldDuck")).bounds()?;
    let (left, width) = (screen.x0 as f32, screen.width() as f32);
    let inside = Rect::from_min_max(
        pos2(left, screen.y0 as f32),
        pos2(left + width, screen.y1 as f32),
    );
    let dot = (d.painted().iter().rev())
        .filter_map(|p| match &p.primitive {
            egui::epaint::Primitive::Mesh(mesh) => Some(mesh.vertices.iter().rev()),
            _ => None,
        })
        .flatten()
        .filter(|v| v.color.a() == 255 && inside.contains(v.pos))
        .take_while(|v| v.color == IVORY)
        .fold(Rect::NOTHING, |r, v| r.union(Rect::from_pos(v.pos)));
    (dot.is_positive() && dot.width() < width / 4.0).then(|| (dot.center().x - left) / width)
}

/// Each of the RonaldDuck's three knobs has its name on a plate over the
/// knob's foot, above the pedal's.
#[test]
fn ronaldduck_names_its_knobs() {
    let d = with_pedal("Bass", "RonaldDuck");
    let of = |label: &str| {
        let b = d.node(label).bounds().expect("bounds");
        Rect::from_min_max(
            pos2(b.x0 as f32, b.y0 as f32),
            pos2(b.x1 as f32, b.y1 as f32),
        )
    };
    let foot = of("Mix");
    for id in ["depth", "rate", "shape"] {
        let mut params = confu_modules::ducker::DESCRIPTOR.params.iter();
        let name = params.find(|p| p.id == id).expect("a param").name;
        let knob = of(name);
        let under = Rect::from_min_max(knob.left_center(), pos2(knob.right(), foot.top()));
        let letters = (d.painted().iter())
            .filter_map(|p| match &p.primitive {
                egui::epaint::Primitive::Mesh(mesh) => Some(&mesh.vertices),
                _ => None,
            })
            .flatten()
            .filter(|v| v.uv != egui::epaint::WHITE_UV && under.contains(v.pos))
            .count();
        assert!(letters >= 4 * name.len(), "{name}: {letters} corners");
    }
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
        if board(&d).last().expect("the duck").key == Some(KeySource::Notes(kick)) {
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
    // Further on, it follows the kick's sound, which turns it down too, and
    // never its own track's.
    let mut said = Vec::new();
    while d.node(&trigger).value() != Some("Kick sound") {
        press(&mut d, &trigger);
        said.push(d.node(&trigger).value().unwrap_or_default().to_owned());
        assert!(said.len() < 40, "no kick sound among {said:?}");
    }
    assert_eq!(
        board(&d).last().expect("the duck").key,
        Some(KeySource::Sound(kick))
    );
    let mut lows = f64::INFINITY;
    for _ in 0..64 {
        d.hear(d.sixteenth() / 4);
        lows = lows.min(d.node(&level).numeric_value().expect("its level"));
    }
    assert!(lows < 0.6, "the kick's sound turns it down: {lows}");
    for _ in 0..choices {
        press(&mut d, &trigger);
        said.push(d.node(&trigger).value().unwrap_or_default().to_owned());
    }
    assert!(!said.iter().any(|s| s == "Bass sound"), "{said:?}");
    // The keys turn the trigger back to the beat.
    d.focus_on(&trigger);
    while last(&d, "source") != 0.0 {
        d.key("ArrowUp", Modifiers::NONE);
    }
    assert_eq!(board(&d).last().expect("the duck").key, None);
    d.hear(128);
    assert!(dot(&d).is_some());
}

/// D1, D2: a tap on the Fabulous EQ's screen puts a bell there, its point
/// moves by keys, wheel and finger, and the knobs turn the band last
/// touched.
#[test]
fn fabulous_eq_adds_a_bell_where_you_tap_and_its_knobs_follow_the_band() {
    let name = "Fabulous EQ";
    let mut d = with_pedal("Bass", name);
    let screen = Text::CurveOf.with(name);
    assert_eq!(d.node(&screen).role(), Role::Group);
    let switch = |n: usize| Text::BandOn.with(n);
    let on = |d: &mut Driver| {
        let on = (1..=8).filter(|&n| d.on(&switch(n)));
        on.collect::<Vec<_>>()
    };
    let points = |d: &Driver| {
        let sliders = (d.nodes.iter()).filter(|(_, n)| n.role() == Role::Slider);
        let named = sliders.filter_map(|(_, n)| d.name(n));
        named.filter(|n| n.starts_with(name)).count()
    };
    let near = |a: f64, b: f64| (a / b - 1.0).abs() < 1.0e-3;

    // Only the bands that are on have a point.
    assert_eq!(on(&mut d), [1, 3, 6, 8]);
    assert_eq!(points(&d), 4);
    press(&mut d, &switch(1));
    assert_eq!(on(&mut d), [3, 6, 8]);
    assert_eq!(points(&d), 3);
    assert!(!d.shows(&Text::LowCutOf.with(name)));

    // A tap over the middle: the nearest free bell goes on there, in one
    // step, and the curve rises under it.
    let b = d.node(&screen).bounds().expect("bounds");
    let at = |x: f64, y: f64| {
        pos2(
            (b.x0 + x * b.width()) as f32,
            (b.y0 + y * b.height()) as f32,
        )
    };
    let crest = |d: &Driver| {
        let column = Rect::from_min_max(at(0.45, 0.02), at(0.55, 0.98));
        (d.painted().iter())
            .filter_map(|p| match &p.primitive {
                egui::epaint::Primitive::Mesh(mesh) => Some(mesh.vertices.iter()),
                _ => None,
            })
            .flatten()
            .filter(|v| (1..255).contains(&v.color.a()) && column.contains(v.pos))
            .fold(f32::INFINITY, |y, v| y.min(v.pos.y))
    };
    let flat = crest(&d);
    d.tap_at(at(0.5, 0.2) * d.scale());
    assert_eq!(on(&mut d), [3, 4, 6, 8]);
    let (hz, db) = (last(&d, "b4_freq"), last(&d, "b4_gain"));
    assert!((600.0..665.0).contains(&hz), "{hz} Hz");
    assert!((14.0..18.0).contains(&db), "{db} dB");
    assert!(crest(&d) < flat - 10.0, "{} under {flat}", crest(&d));
    d.key("KeyZ", Modifiers::COMMAND);
    assert_eq!(on(&mut d), [3, 6, 8]);
    assert_eq!(last(&d, "b4_gain"), 0.0);
    d.key("KeyZ", Modifiers::COMMAND | Modifiers::SHIFT);
    assert_eq!((last(&d, "b4_freq"), last(&d, "b4_gain")), (hz, db));

    // Its knobs keep the Q and the dynamics; the point has the rest.
    for (n, shown) in [(4, true), (3, false)] {
        for knob in ["Q", "Dyn", "Thresh"] {
            assert_eq!(d.shows(&format!("Band {n} {knob}")), shown, "{n} {knob}");
        }
    }
    assert!(!d.shows("Band 4 Gain"));
    let bell = |n: usize| format!("{} {n}", Text::BellOf.with(name));
    d.focus_on(&bell(2));
    d.key("ArrowDown", Modifiers::SHIFT);
    assert!(near(last(&d, "b4_gain"), db - 3.0));
    d.key("ArrowRight", Modifiers::NONE);
    assert!(near(last(&d, "b4_freq"), hz * 2.0_f64.powf(1.0 / 12.0)));
    let q = last(&d, "b4_q");
    d.key("ArrowUp", Modifiers::ALT);
    assert!(near(last(&d, "b4_q"), q * 1.1));
    assert!(near(last(&d, "b4_gain"), db - 3.0), "only its Q");
    d.wheel(d.centre(&bell(2)), vec2(0.0, 40.0));
    assert!(last(&d, "b4_gain") > db - 2.8, "the wheel lifts it");

    // One finger drags it both ways in one step.
    let was = (last(&d, "b4_freq"), last(&d, "b4_gain"));
    d.drag_by(&bell(2), vec2(30.0, 20.0));
    assert!(last(&d, "b4_freq") > was.0 * 1.2 && last(&d, "b4_gain") < was.1 - 3.0);
    d.key("KeyZ", Modifiers::COMMAND);
    assert_eq!((last(&d, "b4_freq"), last(&d, "b4_gain")), was);

    // The knobs follow another band: a cut has a slope and no gain.
    d.focus_on(&Text::HighCutOf.with(name));
    d.frame(Vec::new());
    assert!(d.shows("Band 8 Slope") && d.shows("Band 8 Q"));
    assert!(!d.shows("Band 4 Q") && !d.shows("Band 8 Dyn"));
    d.key("Enter", Modifiers::NONE);
    assert_eq!(on(&mut d), [3, 4, 6]);
    assert_eq!(points(&d), 3);
}

/// The key in the EQ screen's corner turns the band in hand from the whole
/// sound to its middle and its side, and the side's curve parts from the
/// middle's.
#[test]
fn mixer_master_dynamics_a_key_on_the_eq_turns_a_band_to_mid_and_side() {
    let name = "Fabulous EQ";
    let mut d = with_pedal("Bass", name);
    let on = |n: usize, part: &str| format!("{}: {part}", Text::BandPart.with(n));
    d.focus_on(&format!("{} 1", Text::BellOf.with(name)));
    d.key("ArrowUp", Modifiers::SHIFT);
    d.frame(Vec::new());
    let lines = |d: &Driver| {
        let meshes = d.painted().iter().filter_map(|p| match &p.primitive {
            egui::epaint::Primitive::Mesh(mesh) => Some(mesh.vertices.len()),
            _ => None,
        });
        meshes.sum::<usize>()
    };
    let whole = lines(&d);
    press(&mut d, &on(3, "Stereo"));
    assert_eq!(last(&d, "b3_part"), 1.0);
    press(&mut d, &on(3, "Mid"));
    assert_eq!(last(&d, "b3_part"), 2.0);
    assert!(lines(&d) > whole + 100, "a second curve");
    press(&mut d, &on(3, "Side"));
    assert_eq!(last(&d, "b3_part"), 0.0);
    // It follows the band in hand, and goes with it.
    d.focus_on(&Text::HighCutOf.with(name));
    d.frame(Vec::new());
    assert!(d.shows(&on(8, "Stereo")) && !d.shows(&on(3, "Stereo")));
    d.key("Enter", Modifiers::NONE);
    d.frame(Vec::new());
    assert!(!d.shows(&on(8, "Stereo")));
}

/// A board takes any pedal as often as asked, each copy with keys of its
/// own, and a chain longer than a song once held loads and sounds.
#[test]
fn a_board_takes_any_number_of_pedals_two_of_a_kind_too() {
    let mut d = with_pedal("Kick", "Delay");
    let first = board(&d)[0];
    press(&mut d, Text::AddEffect.name());
    let card = (d.nodes.iter())
        .find(|(_, n)| n.role() == Role::Button && d.name(n).as_deref() == Some("Delay"));
    let at = card.expect("the list offers it again").1.bounds();
    let at = at.expect("a place");
    d.tap_at(pos2(at.x0 as f32 + 4.0, at.y0 as f32 + 4.0) * d.scale());
    d.frame(Vec::new());
    assert_eq!(board(&d).len(), 2);
    for name in ["Delay", "Delay 2"] {
        assert!(d.shows(&Text::RemoveSaid.with(name)), "{name}'s own key");
        assert!(d.shows(&Text::OnSaid.with(name)), "{name}'s own switch");
    }
    // The second goes, the first stays as it was.
    press(&mut d, &Text::RemoveSaid.with("Delay 2"));
    assert_eq!(board(&d), [first]);

    let mut song = Project::legacy_factory();
    let kick = song.tracks()[0].target;
    let full = loop {
        let id = song.fresh_ids().next().expect("an id");
        let edit = Command::Topology(TopologyEdit::InsertBlock {
            chain: Chain::Voice(kick),
            index: 0,
            block: Block::new(id, "confu.overdrive"),
        });
        if let Err(full) = edit.apply(&mut song) {
            break full;
        }
    };
    assert!(full.to_string().contains("256 blocks"), "{full}");
    let mut d = Driver::with(song, WIDE);
    d.focus_track("Kick");
    assert!(board(&d).len() > 200);
    d.key("Space", Modifiers::NONE);
    assert!(d.hear(12_000) > 0.01, "the kick sounds through them all");
}

/// Live playing (B5): the switch in Settings names the pedals it holds back
/// and takes their latency out while the song plays on; switched off, both
/// come back. The song never hears of it, and the next visit starts with it.
#[test]
fn mixer_live_playing_names_the_pedals_it_holds_back_and_gives_them_back() {
    let mut d = with_pedal("Bass", "BadDog");
    let song = d.app.session().project().clone();
    let switch = Text::LivePlaying.name();
    let shown = |d: &Driver| d.node(switch).value().map(str::to_owned);
    d.tap(Text::Play.name());
    d.hear(4_800);
    let aligned = d.engine.latency();

    d.tap(Text::ShowSettings.name());
    d.frame(Vec::new());
    assert!(!d.on(switch), "off at first");
    assert_eq!(shown(&d).as_deref(), Some(Text::Off.name()));
    d.tap(switch);
    assert!(d.on(switch));
    assert_eq!(shown(&d).as_deref(), Some("BadDog, Limiter"));
    let limiter = confu_modules::limiter::Limiter::latency(48_000.0);
    assert!(aligned > d.engine.latency() + limiter);
    assert!(d.engine.playing(), "the song plays on");
    assert!(d.hear(24_000) > 0.0);

    let mut next = with_pedal("Bass", "BadDog");
    next.app.settings(d.kept.last().expect("kept"));
    next.frame(Vec::new());
    assert_eq!(next.engine.latency(), d.engine.latency(), "the next visit");

    d.tap(switch);
    assert!(!d.on(switch));
    assert_eq!(d.engine.latency(), aligned, "compensated again");
    assert!(d.engine.playing());
    assert!(*d.app.session().project() == song, "no edit");
}
