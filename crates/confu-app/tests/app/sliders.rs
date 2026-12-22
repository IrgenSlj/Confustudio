//! Tests of screen sliders, the bank rail and held-step locks.

use super::*;

/// The stopped screen's slider wheel: the selected track's sliders, slid from where they stand, never jumping to the touch; a sideways
/// drag, a tab, an arrow or a sideways wheel turns the bank and leaves the
/// sound alone; the wheel steps a slider; only real edits are undo steps.
#[test]
fn stopped_screen_sliders_slide_swipe_and_turn_banks() {
    let mut d = Driver::new();
    let tune = |d: &Driver| d.node("Kick Tune").numeric_value().expect("a value");
    let bank = Driver::bank;
    assert_eq!(bank(&d), "Perform");
    let before = tune(&d);
    assert!(
        d.node("Kick Tune")
            .value()
            .is_some_and(|v| v.ends_with(" Hz"))
    );

    let at = d.centre("Kick Tune");
    d.tap_at(at + vec2(0.0, -30.0));
    assert_eq!(tune(&d), before, "a touch does not jump the value");
    d.drag_by("Kick Tune", vec2(0.0, -60.0));
    let up = tune(&d);
    assert!(up > before, "{before} → {up}");
    d.key("KeyZ", Modifiers::COMMAND);
    assert_eq!(tune(&d), before);
    assert!(!d.can_undo());

    d.drag_by("Kick Tune", vec2(-8.0, 0.0));
    assert_eq!(bank(&d), "Perform", "a short swipe springs back");
    d.drag_by("Kick Tune", vec2(-80.0, 2.0));
    assert_eq!(bank(&d), "Voice", "left turns to the next bank");
    assert_eq!(tune(&d), before, "the sound stays");
    assert!(!d.can_undo(), "a swipe is no step");
    d.drag_by("Kick Tune", vec2(80.0, -2.0));
    assert_eq!(bank(&d), "Perform", "right turns back");

    d.tap("Next bank");
    assert_eq!(bank(&d), "Voice");
    d.tap("Perform bank");
    d.frame(Vec::new());
    assert_eq!(bank(&d), "Perform");
    d.tap("Previous bank");
    assert_ne!(bank(&d), "Perform", "the wheel wraps");
    let last = bank(&d);
    let arrow = d.centre("Next bank");
    d.down(arrow);
    d.idle(700.0);
    d.up(arrow);
    assert_eq!(last, "Sends");
    assert_eq!(bank(&d), "EQ gain", "a held arrow turns on");
    assert!(
        d.nodes
            .iter()
            .all(|(_, n)| d.name(n).as_deref() != Some("Perform bank"))
    );

    d.tap("Voice bank");
    d.frame(Vec::new());
    d.tap("Perform bank");
    d.frame(Vec::new());
    assert_eq!(bank(&d), "Perform");
    let at = d.centre("Kick Tune");
    d.wheel(at, vec2(-60.0, 0.0));
    d.frame(Vec::new());
    assert_eq!(bank(&d), "Voice", "a sideways wheel turns the bank");
    d.wheel(at, vec2(30.0, 0.0));
    d.frame(Vec::new());
    assert_eq!(bank(&d), "Voice", "half a turn waits");
    d.wheel(at, vec2(30.0, 0.0));
    d.frame(Vec::new());
    assert_eq!(bank(&d), "Perform");
    assert!(!d.can_undo());
    d.wheel(at, vec2(0.0, 40.0));
    d.frame(Vec::new());
    assert!(tune(&d) > before, "the wheel steps a slider up");
    assert!(d.can_undo());

    let tempo = |d: &Driver| d.app.session().project().songs()[0].tempo;
    let bpm = tempo(&d);
    let at = d.centre("Tempo");
    d.wheel(at, vec2(0.0, 80.0));
    assert_eq!(tempo(&d), bpm.round() + 2.0, "a notch a beat a minute");
    d.wheel(at, vec2(0.0, -40.0));
    assert_eq!(tempo(&d), bpm.round() + 1.0);
}

/// A drag along the bank rail turns it while the finger goes, one bank
/// each most of a bank's width, and edits no sound; the tab let go on is
/// not picked.
#[test]
fn a_drag_on_the_bank_rail_turns_it_as_it_goes() {
    let mut d = Driver::new();
    let selected = |d: &Driver| {
        let tab = (d.nodes.iter().map(|(_, n)| n))
            .find(|n| n.role() == Role::Tab && n.is_selected() == Some(true));
        d.name(tab.expect("a bank showing")).expect("a name")
    };
    let tune = |d: &Driver| d.node("Kick Tune").numeric_value();
    let (name, before) = (selected(&d), tune(&d));
    assert_eq!(name, "Perform bank");
    let b = d.node(&name).bounds().expect("bounds");
    let width = b.width() as f32 * d.scale();
    let at = d.centre(&name);
    d.down(at);
    for k in 1..=4 {
        d.moved(at - vec2(width * 0.83 * k as f32 / 4.0, 0.0));
    }
    d.frame(Vec::new());
    assert_eq!(
        selected(&d),
        "Voice bank",
        "it turns before the finger lifts"
    );
    d.up(at - vec2(width * 0.83, 0.0));
    d.frame(Vec::new());
    assert_eq!(selected(&d), "Voice bank", "the release picks no tab");
    d.tap(&name);
    d.frame(Vec::new());
    assert_eq!(selected(&d), name);
    assert_eq!(tune(&d), before, "the sound stays");
    assert!(!d.can_undo());

    d.drag_by(&name, vec2(-width * 2.0, 0.0));
    d.frame(Vec::new());
    assert_eq!(selected(&d), "EQ shape bank", "two widths, three banks");
}

/// Legacy e2e: holding a step turns sound edits into that step's locks.
/// The instrument's sliders lock the held step and say so; the track's
/// own sound stays; Escape lets go; Delete takes the lock away; undo
/// brings it back, and a drag is one step.
#[test]
fn holding_a_step_turns_sound_edits_into_its_locks() {
    let mut d = Driver::new();
    d.focus_track("Bass");
    let cutoff = |d: &Driver| {
        let p = d.app.session().project();
        let bass = &p.tracks()[d.track("Bass")];
        p.param(bass.target, "cutoff")
    };
    let lock = |d: &Driver| {
        let step = d.step_at(0).expect("step 1 plays");
        step.locks
            .iter()
            .find(|(k, _)| k == "cutoff")
            .map(|&(_, v)| v)
    };
    let own = cutoff(&d);
    let base = d.node("Cutoff").value().map(str::to_owned);
    let hold = |d: &mut Driver| {
        let at = d.pad(0);
        d.fingers(&[(1, Phase::Down, at)]);
        d.idle(400.0);
        d.fingers(&[(1, Phase::Up, at)]);
        d.frame(Vec::new());
        assert_eq!(d.bank(), "Step", "a step held shows its own values");
        d.tap("Note & condition bank");
        d.frame(Vec::new());
        d.tap("Perform bank");
        d.frame(Vec::new());
    };
    hold(&mut d);
    assert_eq!(d.picks(), [0]);
    let name = "Cutoff, step lock";
    assert!(d.node(name).description().is_none(), "no lock yet");
    d.focus_on(name);
    d.key("End", Modifiers::NONE);
    d.frame(Vec::new());
    assert_eq!(lock(&d), Some(20_000.0));
    assert_eq!(d.node(name).value(), Some("20.0 kHz"));
    assert_eq!(d.node(name).description(), Some(Text::StepLocked.name()));
    assert_eq!(cutoff(&d), own, "the track's own cutoff stays");

    d.key("Escape", Modifiers::NONE);
    d.frame(Vec::new());
    assert!(d.picks().is_empty(), "Escape lets go");
    assert_eq!(d.node("Cutoff").value().map(str::to_owned), base);

    hold(&mut d);
    d.focus_on(name);
    d.key("Delete", Modifiers::NONE);
    d.frame(Vec::new());
    assert_eq!(lock(&d), None, "Delete takes the lock away");
    assert!(d.step_at(0).is_some(), "and leaves the step");
    assert_eq!(d.picks(), [0]);
    d.key("KeyZ", Modifiers::COMMAND);
    d.frame(Vec::new());
    assert_eq!(lock(&d), Some(20_000.0), "undo brings it back");

    d.drag_by(name, vec2(0.0, 60.0));
    let dragged = lock(&d).expect("a lock");
    assert!(dragged < 20_000.0, "{dragged}");
    d.key("KeyZ", Modifiers::COMMAND);
    d.frame(Vec::new());
    assert_eq!(lock(&d), Some(20_000.0), "a drag is one step");
    assert_eq!(cutoff(&d), own);
}

/// A held step's own values come first on the slider wheel, as the first
/// version laid them: its velocity, timing, chance and ratchet, then its
/// note, length and condition. Each key turns one stop and edits that
/// step alone; Escape lets go and the banks go with it.
#[test]
fn a_held_step_shows_its_own_values_first() {
    let mut d = Driver::new();
    d.focus_track("Bass");
    let step = |d: &Driver| d.step_at(0).expect("step 1 plays").clone();
    let at = d.pad(0);
    d.fingers(&[(1, Phase::Down, at)]);
    d.idle(400.0);
    d.fingers(&[(1, Phase::Up, at)]);
    d.frame(Vec::new());
    assert_eq!(d.bank(), "Step");
    let ratchet = "Held step ratchet";
    d.focus_on(ratchet);
    for (hits, said) in [(2, "2X"), (3, "3X")] {
        d.key("ArrowUp", Modifiers::NONE);
        d.frame(Vec::new());
        assert_eq!(step(&d).ratchet, hits);
        assert_eq!(d.node(ratchet).value(), Some(said));
    }
    d.key("KeyZ", Modifiers::COMMAND);
    d.frame(Vec::new());
    assert_eq!(step(&d).ratchet, 2, "each press is a step of undo");

    d.tap("Note & condition bank");
    d.frame(Vec::new());
    let condition = "Held step condition";
    d.focus_on(condition);
    for (code, said) in [(3, "1st"), (4, "!1st"), (1, "Fill"), (2, "!Fill")] {
        d.key("ArrowUp", Modifiers::NONE);
        d.frame(Vec::new());
        assert_eq!(step(&d).condition, code);
        assert_eq!(d.node(condition).value(), Some(said));
    }
    let length = "Held note length";
    assert!(
        d.node(length)
            .value()
            .is_some_and(|v| v.starts_with("Trk "))
    );
    d.focus_on(length);
    d.key("ArrowUp", Modifiers::NONE);
    d.frame(Vec::new());
    assert_eq!(step(&d).length, Some(0.25));
    d.key("Delete", Modifiers::NONE);
    d.frame(Vec::new());
    assert_eq!(step(&d).length, None, "Delete plays the track's gate again");
    assert!(d.step_at(0).is_some(), "and leaves the step");

    d.key("Escape", Modifiers::NONE);
    d.frame(Vec::new());
    assert_eq!(d.bank(), "Perform", "Escape lets go of the step's banks");
    assert!(!d.shows("Step bank"));

    // A drum step takes a pitch in place of the note, and no length.
    d.focus_track("Kick");
    let at = d.pad(0);
    d.fingers(&[(1, Phase::Down, at)]);
    d.idle(400.0);
    d.fingers(&[(1, Phase::Up, at)]);
    d.frame(Vec::new());
    d.tap("Note & condition bank");
    d.frame(Vec::new());
    let pitch = "Held step pitch";
    d.focus_on(pitch);
    d.key("ArrowUp", Modifiers::NONE);
    d.frame(Vec::new());
    assert_eq!(d.node(pitch).value(), Some("+1"));
    assert!(!d.shows("Held note length"));
}
