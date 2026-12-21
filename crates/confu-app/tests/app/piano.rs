//! The Piano touch drawer, from audition through saving a pedal lock.

use super::*;

#[test]
fn instruments_piano_plays_preserves_touch_controls() {
    let phone = vec2(375.0, 812.0);
    let mut d = Driver::sized(phone);
    d.key("Insert", Modifiers::NONE);
    d.frame(Vec::new());
    d.tap("Piano");
    d.frame(Vec::new());
    assert_eq!(d.node(Text::InstrumentDrawer.name()).role(), Role::Dialog);
    assert_eq!(d.hear(512), 0.0, "transport starts silent");
    d.tap("Audition track Piano");
    assert!(d.hear(4096) > 0.001, "the track cap plays Piano");
    assert!(!d.playing(), "audition leaves the transport stopped");

    let edit = |d: &mut Driver, label| {
        d.assist(label, Action::SetValue, Some(ActionData::NumericValue(1.0)));
        d.frame(Vec::new());
        assert_eq!(d.node(label).numeric_value(), Some(1.0));
    };
    assert_eq!(d.node("Bridge Coupling").numeric_value(), Some(0.0));
    edit(&mut d, "Bridge Coupling");
    edit(&mut d, "Felt Hardness");
    let scroll = |d: &mut Driver| {
        d.wheel(pos2(270.0, 570.0), vec2(0.0, -690.0));
        d.frame(Vec::new());
    };
    let close = Text::ClosePanel.name();
    let open = Text::InstrumentKey.name();
    scroll(&mut d);
    d.tap("Sustain Pedal: Down");
    d.frame(Vec::new());
    assert!(d.on("Sustain Pedal: Down"));
    d.tap(close);
    d.frame(Vec::new());

    let step = d.pad(0);
    d.tap_at(step);
    d.fingers(&[(1, Phase::Down, step)]);
    d.idle(400.0);
    d.fingers(&[(1, Phase::Up, step)]);
    assert_eq!(d.picks(), [0]);
    d.tap(open);
    d.frame(Vec::new());
    scroll(&mut d);
    d.tap("Sustain Pedal: Up");
    d.frame(Vec::new());
    assert!(d.on("Sustain Pedal: Up"));
    assert_eq!(d.step_at(0).unwrap().locks, [("sustain".into(), 0.0)]);
    assert!(d.shows(Text::RemoveStepLock.name()));
    d.tap(Text::Done.name());
    d.frame(Vec::new());
    assert!(d.on("Sustain Pedal: Down"));
    assert!(!d.shows("Play instrument pattern"));

    d.tap(close);
    d.frame(Vec::new());
    d.tap(Text::Play.name());
    assert!(d.hear(4096) > 0.001);
    assert!(d.playing());
    d.tap(Text::Pause.name());
    d.frame(Vec::new());
    assert!(!d.playing());

    let project = Project::from_json(&d.app.session().project().to_json()).unwrap();
    let mut d = Driver::with(project, phone);
    d.focus_track("Piano");
    assert_eq!(d.step_at(0).unwrap().locks, [("sustain".into(), 0.0)]);
    d.tap(open);
    d.frame(Vec::new());
    assert_eq!(d.node("Bridge Coupling").numeric_value(), Some(1.0));
    assert_eq!(d.node("Felt Hardness").numeric_value(), Some(1.0));
    scroll(&mut d);
    assert!(d.on("Sustain Pedal: Down"));
}
