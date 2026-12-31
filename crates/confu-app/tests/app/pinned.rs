//! Tests of the strip's pinned keys: the master's at the right end of
//! every screen, and the returns it opens before it.

use super::*;
use confu_song::TopologyEdit;

const TABLET: Vec2 = vec2(1180.0, 820.0);

/// The heaviest demo: twelve tracks and two returns.
fn heavy() -> Driver {
    let song = include_str!("../../../../examples/gb1-stress.confu-song.json");
    let mut d = Driver::with(confu_legacy::open(song).expect("a song"), TABLET);
    d.frame(Vec::new());
    d
}

fn place(d: &Driver, label: &str) -> Rect {
    let b = d.node(label).bounds().expect("a control has bounds");
    let at = |x, y| pos2(x as f32, y as f32) * d.scale();
    Rect::from_min_max(at(b.x0, b.y0), at(b.x1, b.y1))
}

/// Taps the control named `label`, clear of a double tap.
fn press(d: &mut Driver, label: &str) {
    d.later(400.0);
    d.tap(label);
    d.frame(Vec::new());
}

/// The names of the returns' keys, from the left.
const RETURNS: [&str; 2] = ["Return A, Delay", "Return B, Reverb"];

/// The master's key keeps the ninth place on every screen, black at the
/// right end, and no slide moves it: the last track and the key that adds
/// one stop short of it.
#[test]
fn the_masters_key_stays_at_the_right_end() {
    let mut d = heavy();
    let master = Text::MasterKey.name();
    let (at, kick) = (place(&d, master), place(&d, "Kick"));
    let pitch = place(&d, "Snare").left() - kick.left();
    // Before the kick stands its group's key.
    assert!((at.left() - kick.left() - 7.0 * pitch).abs() < 0.5, "{at}");
    for view in ["KeyW", "KeyE", "KeyQ"] {
        d.key(view, Modifiers::NONE);
        d.frame(Vec::new());
        assert_eq!(place(&d, master), at, "{view}");
    }
    for _ in 0..8 {
        d.wheel(at.center() - vec2(4.0 * pitch, 0.0), vec2(-400.0, 0.0));
    }
    d.frame(Vec::new());
    assert_eq!(place(&d, master), at);
    let last = place(&d, "Synth 7");
    assert!(
        (at.left() - last.left() - 2.0 * pitch).abs() < 0.5,
        "{last}"
    );
    // A finger that slides off it does nothing.
    let was = d.app.session().selection().block();
    d.drag_by(master, vec2(-60.0, 0.0));
    d.frame(Vec::new());
    assert_eq!(d.app.session().selection().block(), was);
    assert_eq!(place(&d, "Synth 7"), last);
}

/// A tap on the master's key, or 0, takes the whole mix in hand; the next
/// opens the returns before it, each above its key in the mixer, and one
/// more folds them away. None of it is an edit.
#[test]
fn the_masters_key_opens_and_folds_the_returns() {
    let mut d = heavy();
    let song = d.app.session().project().clone();
    let bus = song.topology().bus;
    let master = Text::MasterKey.name();
    let strips = ["Delay", "Reverb"].map(|r| Text::Level.with(Text::ReturnOf.with(r)));
    let shown = |d: &Driver| RETURNS.map(|key| d.shows(key));
    d.key("KeyE", Modifiers::NONE);
    press(&mut d, "Kick");
    assert!(d.on("Kick") && !d.on(master));
    let level = Text::Level.with(Text::Master.name());
    let over = |d: &Driver, strip: &str, key: &str| {
        let apart = place(d, strip).center().x - place(d, key).center().x;
        assert!(apart.abs() < 0.5, "{strip} stands over {key}: {apart}");
    };

    press(&mut d, master);
    assert_eq!(d.app.session().selection().block(), Some(bus));
    assert_eq!(d.said().as_deref(), Some("Master"));
    assert!(d.on(master) && !d.on("Kick"), "one key at a time");
    assert!(!d.on(&Text::SelectTrack.with("Kick")), "nor its strip");
    assert_eq!(d.node(master).is_expanded(), Some(false));
    assert_eq!(shown(&d), [false; 2]);
    assert!(strips.iter().all(|strip| !d.shows(strip)));
    over(&d, &level, master);
    over(&d, &d.level(7), "Synth 3");

    let at = place(&d, master);
    press(&mut d, master);
    assert_eq!(d.said().as_deref(), Some(Text::ReturnsShown.name()));
    assert_eq!(shown(&d), [true; 2]);
    assert_eq!(d.node(master).is_expanded(), Some(true));
    assert_eq!(place(&d, master), at, "it stays where it is");
    for (strip, key) in strips.iter().zip(RETURNS) {
        over(&d, strip, key);
    }
    assert!(place(&d, RETURNS[0]).left() < place(&d, RETURNS[1]).left());
    assert!(place(&d, RETURNS[1]).right() < at.left());

    // On the other screens too; from a track, the first tap selects.
    d.key("KeyQ", Modifiers::NONE);
    d.frame(Vec::new());
    assert_eq!(shown(&d), [true; 2]);
    press(&mut d, "Kick");
    d.key("Digit0", Modifiers::NONE);
    d.frame(Vec::new());
    assert!(d.on(master) && shown(&d) == [true; 2]);
    d.key("Digit0", Modifiers::NONE);
    d.frame(Vec::new());
    assert_eq!(d.said().as_deref(), Some(Text::ReturnsHidden.name()));
    assert_eq!(shown(&d), [false; 2]);
    assert!(!d.can_undo() && *d.app.session().project() == song);
}

/// The open returns and the master stand in one black bezel, over the
/// tracks, on the track keys and in the mixer: its edge runs in the gap
/// before the first return. Folded, there is none.
#[test]
fn the_open_returns_and_the_master_stand_in_one_bezel() {
    // Without the song's group, whose frame is as black.
    let mut song = heavy().app.session().project().clone();
    let group = song.topology().groups[0].strip.id;
    let ungroup = Command::Topology(TopologyEdit::Ungroup(group));
    ungroup.apply(&mut song).expect("no group");
    let mut d = Driver::with(song, TABLET);
    d.key("KeyE", Modifiers::NONE);
    let master = Text::MasterKey.name();
    press(&mut d, master);
    press(&mut d, master);
    let bounds = |d: &Driver, label: &str| {
        let b = d.node(label).bounds().expect("bounds");
        Rect::from_min_max(
            pos2(b.x0 as f32, b.y0 as f32),
            pos2(b.x1 as f32, b.y1 as f32),
        )
    };
    let key = bounds(&d, RETURNS[0]);
    let fader = bounds(&d, &Text::Level.with(Text::ReturnOf.with("Delay")));
    let black = Tokens::built_in(STUDIO).expect("tokens").colours.chip_dark;
    let black = Color32::from_rgb(black.r, black.g, black.b);
    // How far down the gap, over the fader and beside the key, the edge is.
    let edge = |d: &Driver| {
        let mut found = [false; 2];
        for p in d.painted() {
            if let egui::epaint::Primitive::Mesh(mesh) = &p.primitive {
                for v in &mesh.vertices {
                    let near = (key.left() - 6.0..key.left()).contains(&v.pos.x);
                    if near && v.color == black {
                        found[0] |= v.pos.y < fader.top();
                        found[1] |= (key.center().y..key.bottom() + 6.0).contains(&v.pos.y);
                    }
                }
            }
        }
        found
    };
    assert_eq!(edge(&d), [true; 2]);
    press(&mut d, master);
    assert_eq!(edge(&d), [false; 2]);
}

/// A return's key takes that return in hand, by touch and by assistive
/// tools, without opening a panel; + RTN brings the keys out.
#[test]
fn a_returns_key_selects_it() {
    let mut d = heavy();
    d.open_returns();
    let pedal = |d: &Driver, send| {
        let topology = d.app.session().project().topology();
        topology.return_on(send).expect("a return").effects[0].id
    };
    press(&mut d, RETURNS[1]);
    let chosen = |d: &Driver| d.app.session().selection().block();
    assert_eq!(chosen(&d), Some(pedal(&d, 1)));
    assert_eq!(d.said().as_deref(), Some("Return B"));
    assert!(d.on(RETURNS[1]) && !d.on(RETURNS[0]) && !d.on("Kick"));
    assert!(!d.shows(Text::EffectsRack.name()), "no panel opens");
    d.assist(RETURNS[0], Action::Click, None);
    assert_eq!(chosen(&d), Some(pedal(&d, 0)));
    d.focus_on(Text::MasterKey.name());
    d.key("Enter", Modifiers::NONE);
    d.frame(Vec::new());
    assert!(d.on(Text::MasterKey.name()) && d.shows(RETURNS[0]));
    d.key("Enter", Modifiers::NONE);
    d.frame(Vec::new());
    assert!(!d.shows(RETURNS[0]), "folded");
    d.key("KeyE", Modifiers::NONE);
    d.frame(Vec::new());
    press(&mut d, &Text::AddReturnOn.with('C'));
    assert!(d.shows(RETURNS[0]), "a new one shows them");
}
