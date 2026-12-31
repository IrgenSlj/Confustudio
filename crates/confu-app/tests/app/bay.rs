//! Tests of the instrument and the pedals on the pads' place, as a setting
//! has them.

use super::groups::pick;
use super::returns::press;
use super::*;
use confu_song::{Block, BlockId, Chain};

/// Settings with the panels on the pads.
const ON: &str = r#"{"version":1,"on_pads":true}"#;

/// The machines there are to choose.
const MACHINES: [&str; 13] = [
    "Kit",
    "Sampler",
    "Piano",
    "Strings",
    "Kick",
    "Snare",
    "Hat",
    "Synth",
    "PolyPragmon",
    "MonoCeros",
    "AcidLove",
    "MIDI",
    "Clap",
];

fn driver(window: Vec2) -> Driver {
    let mut d = Driver::sized(window);
    d.app.settings(ON);
    d.frame(Vec::new());
    d
}

/// The device in a tall window, `track` in hand and its effects on the
/// pads.
fn effects(track: &str) -> Driver {
    let mut d = driver(vec2(1000.0, 1340.0));
    d.focus_track(track);
    d.key("KeyT", Modifiers::NONE);
    d.frame(Vec::new());
    d
}

/// The names of `track`'s pedals.
fn chain(d: &Driver, track: &str) -> Vec<&'static str> {
    pedals(d, track).iter().map(named).collect()
}

fn named(block: &Block) -> &'static str {
    descriptor(block.module).map_or(block.module, |d| d.name)
}

fn pedals(d: &Driver, track: &str) -> Vec<Block> {
    let project = d.app.session().project();
    let voice = project.tracks()[d.track(track)].target;
    (project.topology().chain(Chain::Voice(voice))).map_or_else(Vec::new, <[Block]>::to_vec)
}

/// The picked pedal's name.
fn picked(d: &Driver) -> Option<String> {
    let picked = |n: &&Node| n.toggled() == Some(Toggled::True) || n.is_selected() == Some(true);
    let mut all = (d.nodes.iter().map(|(_, n)| n)).filter(picked);
    all.find_map(|n| d.name(n)?.strip_prefix("Pick ").map(str::to_owned))
}

/// What turns or switches a param.
const TURNS: &[Role] = &[Role::Slider, Role::RadioGroup, Role::CheckBox, Role::Switch];

/// Every control of one of `roles` inside the node `label`, with where it
/// is.
fn controls(d: &Driver, label: &str, roles: &[Role]) -> Vec<(String, Rect)> {
    let of = |id: NodeId| d.nodes.iter().find(|(at, _)| *at == id).map(|(_, n)| n);
    let mut left: Vec<NodeId> = d.node(label).children().to_vec();
    let mut all = Vec::new();
    while let Some(id) = left.pop() {
        let Some(node) = of(id) else { continue };
        if roles.contains(&node.role())
            && let (Some(name), Some(b)) = (d.name(node), node.bounds())
        {
            let at = Rect::from_min_max(
                pos2(b.x0 as f32, b.y0 as f32),
                pos2(b.x1 as f32, b.y1 as f32),
            );
            all.push((name, at));
            continue;
        }
        left.extend(node.children());
    }
    all.sort_by(|a, b| a.0.cmp(&b.0));
    all
}

/// With the setting on, the instrument and the effects come to the pads'
/// place and a second press brings the pads back, one at a time, while the
/// song plays on.
#[test]
fn pattern_d5_the_panels_take_the_pads_place_and_give_it_back() {
    let mut d = driver(vec2(1000.0, 1340.0));
    let pad = "Step 1";
    assert!(d.shows(pad));
    d.tap(Text::Play.name());
    for (open, shut) in [
        (Text::InstrumentKey, Text::Fx),
        (Text::Fx, Text::InstrumentKey),
    ] {
        press(&mut d, open.name());
        assert!(!d.shows(pad), "{open:?} takes the pads' place");
        assert!(!d.shows(Text::InstrumentDrawer.name()) && !d.shows(Text::EffectsDrawer.name()));
        press(&mut d, shut.name());
        assert!(!d.shows(pad), "{shut:?} takes the other's");
        press(&mut d, shut.name());
        assert!(d.shows(pad), "a second press brings the pads back");
        assert!(d.hear(24_000) > 0.0 && d.playing(), "the song plays on");
    }
    // A view's tab brings it, as ever.
    press(&mut d, Text::Fx.name());
    press(&mut d, Text::Sequencer.name());
    assert!(d.shows(pad));
}

/// Every machine is on the pads to choose, and the page of each has every
/// control of its panel, all in sight and none over another.
#[test]
fn pattern_d5_an_instruments_page_has_every_control_of_its_panel() {
    for machine in MACHINES {
        let mut d = driver(vec2(1500.0, 2010.0));
        d.focus_track("Bass");
        press(&mut d, Text::InstrumentKey.name());
        if machine != "Synth" {
            press(&mut d, Text::ReplaceInstrument.name());
            let list = controls(&d, Text::MachinePicker.name(), &[Role::Button]);
            let tile = list.iter().find(|(name, _)| name == machine);
            let (_, at) = tile.unwrap_or_else(|| panic!("no {machine} in {list:?}"));
            d.tap_at(at.center() * d.scale());
        }
        d.frame(Vec::new());
        let project = d.app.session().project();
        let target = project.tracks()[d.track("Bass")].target;
        let voice = project.topology().voice(target).expect("a voice");
        let name = named(&voice.instrument);
        let page = controls(&d, name, TURNS);
        assert!(page.len() > 2, "{machine}: {page:?}");
        let plate = d.node(name).bounds().expect("bounds");
        let plate = Rect::from_min_max(
            pos2(plate.x0 as f32, plate.y0 as f32),
            pos2(plate.x1 as f32, plate.y1 as f32),
        );
        for (i, (label, at)) in page.iter().enumerate() {
            assert!(plate.contains_rect(*at), "{machine}: {label} is in sight");
            for (other, over) in &page[i + 1..] {
                let shared = at.intersect(*over);
                // The corner of a round knob's box may touch a fader's.
                let clear = shared.width() < 0.25 * at.width() || shared.height() < 1.0;
                assert!(clear, "{machine}: {label} {at:?} and {other} {over:?}");
            }
        }

        let project = d.app.session().project().clone();
        let mut side = Driver::with(project, vec2(1500.0, 4000.0));
        side.focus_track("Bass");
        press(&mut side, Text::InstrumentKey.name());
        for (label, _) in controls(&side, Text::InstrumentDrawer.name(), TURNS) {
            // The track's fine tune is a key beside the page.
            assert!(d.shows(&label), "{machine}: {label} is lost");
        }
    }
}

/// The keys beside the pedals act on the picked one: a copy keeps its
/// settings, it moves, is switched, is replaced in its place and goes with
/// a second press. Each is one step to undo.
#[test]
fn pattern_d5_the_keys_beside_the_pedals_act_on_the_picked_one() {
    let mut d = effects("Bass");
    press(&mut d, Text::AddEffect.name());
    press(&mut d, "Partizan");
    let before = chain(&d, "Bass");
    press(&mut d, Text::AddEffect.name());
    press(&mut d, "BadDog");
    let mut now = before.clone();
    now.push("BadDog");
    assert_eq!(chain(&d, "Bass"), now);
    assert_eq!(picked(&d).as_deref(), Some("BadDog"));

    d.assist(
        "Drive",
        Action::SetValue,
        Some(ActionData::NumericValue(0.9)),
    );
    d.frame(Vec::new());
    press(&mut d, Text::CopyPedal.name());
    now.push("BadDog");
    assert_eq!(chain(&d, "Bass"), now);
    let project = d.app.session().project();
    let two: Vec<BlockId> = (pedals(&d, "Bass").iter().rev().take(2))
        .map(|block| block.id)
        .collect();
    let params = descriptor("confu.overdrive").expect("registered").params;
    for param in params {
        let [copy, first] = [two[0], two[1]].map(|id| project.param(id, param.id));
        assert_eq!(copy, first, "{}", param.id);
    }
    d.key("KeyZ", Modifiers::COMMAND);
    d.frame(Vec::new());
    now.pop();
    assert_eq!(chain(&d, "Bass"), now, "one step");

    press(&mut d, "Pick BadDog");
    press(&mut d, Text::MoveEarlier.name());
    let last = now.len() - 1;
    now.swap(last, last - 1);
    assert_eq!(chain(&d, "Bass"), now);
    press(&mut d, Text::MoveLater.name());
    now.swap(last, last - 1);
    assert_eq!(chain(&d, "Bass"), now);
    press(&mut d, Text::MoveEarlier.name());
    now.swap(last, last - 1);

    press(&mut d, Text::SwapPedal.name());
    press(&mut d, "Ensemble");
    now[last - 1] = "Ensemble";
    assert_eq!(chain(&d, "Bass"), now, "in its place");
    assert_eq!(picked(&d).as_deref(), Some("Ensemble"));

    press(&mut d, &Text::RemoveSaid.with("Ensemble"));
    assert_eq!(chain(&d, "Bass"), now, "it asks first");
    press(&mut d, Text::ConfirmDelete.name());
    now.remove(last - 1);
    assert_eq!(chain(&d, "Bass"), now);
}

/// Three pedals show whole and a fourth looks in: a key of the ribbon
/// scrolls three on, and a pick on the screen, where all of them stand in
/// order, as far as it takes.
#[test]
fn pattern_d5_the_screen_shows_the_way_of_the_sound() {
    let mut d = effects("Bass");
    for pedal in [
        "BadDog",
        "Ensemble",
        "Partizan",
        "Marsattack",
        "Delay",
        "BatCat",
    ] {
        press(&mut d, Text::AddEffect.name());
        press(&mut d, pedal);
    }
    let all = chain(&d, "Bass");
    assert!(all.len() > 5);
    let left = |d: &Driver, name: &str| d.centre(&Text::PickSaid.with(name)).x;
    for pair in all.windows(2) {
        assert!(left(&d, pair[0]) < left(&d, pair[1]), "{pair:?}");
    }
    let (first, last) = (all[0], all[all.len() - 1]);
    let shows = |d: &Driver, name: &str| d.shows(&Text::OnSaid.with(name));
    assert!(shows(&d, last) && !shows(&d, first), "the one picked");
    press(&mut d, &Text::PickSaid.with(first));
    assert!(shows(&d, first) && !shows(&d, last));
    press(&mut d, &Text::ShowPads.with("4\u{2013}6"));
    assert!(shows(&d, all[3]) && !shows(&d, all[2]));
}

/// The row of pedals scrolls sideways under a finger on a pedal's face and
/// by the wheel, either way, and picks nothing; a tap there picks.
#[test]
fn pattern_d5_the_row_of_pedals_scrolls_by_finger_and_wheel() {
    let mut d = effects("Bass");
    for pedal in ["BadDog", "BatCat", "Partizan", "Psychotonic"] {
        press(&mut d, Text::AddEffect.name());
        press(&mut d, pedal);
    }
    let all = chain(&d, "Bass");
    press(&mut d, &Text::PickSaid.with(all[0]));
    // The face of the third, between its knobs and its switch.
    let face = |d: &Driver, name: &str| {
        let bounds = d.node(name).bounds().expect("bounds");
        let left = bounds.x0 + bounds.width() * 0.06;
        pos2(left as f32, (bounds.y0 + bounds.height() * 0.5) as f32) * d.scale()
    };
    let left = |d: &Driver, name: &str| face(d, name).x;
    let (at, was) = (face(&d, all[2]), left(&d, all[1]));
    let to = at - vec2(120.0, 0.0);
    d.fingers(&[(1, Phase::Down, at)]);
    d.fingers(&[(1, Phase::Move, at - vec2(60.0, 0.0))]);
    d.fingers(&[(1, Phase::Move, to)]);
    d.fingers(&[(1, Phase::Up, to)]);
    d.frame(Vec::new());
    assert!(
        (was - left(&d, all[1]) - 120.0).abs() < 1.5,
        "with the finger"
    );
    assert_eq!(picked(&d).as_deref(), Some(all[0]), "a slide picks nothing");

    let (at, was) = (face(&d, all[2]), left(&d, all[2]));
    for by in [vec2(40.0, 0.0), vec2(0.0, 40.0)] {
        d.wheel(at, by);
        d.frame(Vec::new());
    }
    assert!(left(&d, all[2]) > was + 60.0, "back by the wheel");

    let (at, was) = (face(&d, all[2]), left(&d, all[2]));
    d.down(at);
    d.up(at);
    d.frame(Vec::new());
    assert_eq!(picked(&d).as_deref(), Some(all[2]));
    assert_eq!(left(&d, all[2]), was, "it stays under the finger");
}

/// The master's chain ends on the limiter, which no key here changes; a
/// group is renamed, folded and let go behind its name.
#[test]
fn pattern_d5_the_ribbon_turns_to_the_group_and_the_master() {
    let mut d = effects("Bass");
    pick(&mut d, "Bass", &["Lead"]);
    press(&mut d, Text::GroupTracks.name());
    press(&mut d, Text::Master.name());
    let limiter = descriptor("confu.limiter").expect("registered").name;
    press(&mut d, &Text::PickSaid.with(limiter));
    for key in [Text::SwapPedal, Text::CopyPedal, Text::MoveEarlier] {
        assert!(!d.enabled(key.name()), "{key:?}");
    }
    d.focus_track("Bass");
    press(&mut d, Text::TargetGroup.name());
    let groups = |d: &Driver| d.app.session().project().topology().groups.clone();
    let was = groups(&d);
    let named = was[0].name.clone();
    press(&mut d, &named);
    press(&mut d, Text::RenamePattern.name());
    d.key("KeyA", Modifiers::COMMAND);
    d.type_text("Beats");
    d.key("Enter", Modifiers::NONE);
    d.frame(Vec::new());
    assert_eq!(groups(&d)[0].name, "Beats");
    press(&mut d, "Beats");
    press(&mut d, Text::Ungroup.name());
    assert_eq!(groups(&d).len(), was.len(), "it asks first");
    press(&mut d, Text::UngroupSure.name());
    assert_eq!(groups(&d).len(), was.len() - 1);
}

/// While a step is held the knobs lock it, its locks lie on the pads to
/// take away, and DONE lets go of the step.
#[test]
fn pattern_d5_a_held_steps_locks_lie_on_the_pads() {
    let mut d = driver(vec2(1000.0, 1340.0));
    d.focus_track("Bass");
    let at = d.dark_row();
    let pad = d.pad(at);
    d.tap_at(pad);
    d.down(pad);
    d.idle(700.0);
    d.up(pad);
    d.frame(Vec::new());
    press(&mut d, Text::InstrumentKey.name());
    assert!(d.shows(Text::Done.name()), "the step stays in hand");
    assert!(!d.enabled(Text::StepLocks.name()), "nothing locked yet");
    d.assist(
        "Resonance, step lock",
        Action::SetValue,
        Some(ActionData::NumericValue(0.8)),
    );
    d.frame(Vec::new());
    let locks = |d: &Driver| d.step_at(at).map_or(0, |step| step.locks.len());
    assert_eq!(locks(&d), 1);
    press(&mut d, Text::StepLocks.name());
    press(&mut d, &Text::RemoveStepLockOf.with("Resonance"));
    assert_eq!(locks(&d), 0);
    press(&mut d, Text::Done.name());
    assert!(!d.shows(Text::Done.name()));
}
