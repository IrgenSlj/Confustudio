//! Tests of drags on what is no knob or fader: the length, a lock box, a
//! section's grip, the dot display and what scrolls. The kernel follows
//! each finger, so they go at once and a finger taken away undoes its work.

use super::*;

/// A lock box turns under one finger while another slides the bank rail,
/// neither the one egui follows. The box's finger is taken away and gives
/// the value back; one that lifts keeps it, in one undo step.
#[test]
fn slides_go_at_once_each_with_its_finger() {
    let mut d = Driver::new();
    let pad = d.pad(0);
    d.fingers(&[(1, Phase::Down, pad)]);
    d.idle(400.0);
    d.fingers(&[(1, Phase::Up, pad)]);
    d.frame(Vec::new());
    let velocity = |d: &Driver| d.step_at(0).map(|s| s.velocity).expect("a step");
    let selected = |d: &Driver| {
        let tab = (d.nodes.iter().map(|(_, n)| n))
            .find(|n| n.role() == Role::Tab && n.is_selected() == Some(true))
            .expect("a bank showing");
        let b = tab.bounds().expect("bounds");
        (d.name(tab).expect("a name"), b.width() as f32 * d.scale())
    };
    let (was, (bank, width)) = (velocity(&d), selected(&d));
    let (lock, rail) = (d.centre(Text::StepVelocity.name()), d.centre(&bank));
    let (down, left) = (vec2(0.0, 20.0 * d.scale()), vec2(-width * 0.83, 0.0));
    for end in [Phase::Cancel, Phase::Up] {
        let bank = selected(&d).0;
        d.fingers(&[(3, Phase::Down, lock), (4, Phase::Down, rail)]);
        d.fingers(&[(3, Phase::Move, lock + down), (4, Phase::Move, rail + left)]);
        d.frame(Vec::new());
        assert!(velocity(&d) < was, "the box turns");
        assert_ne!(selected(&d).0, bank, "and the rail");
        d.fingers(&[(3, end, lock + down), (4, Phase::Up, rail + left)]);
        d.frame(Vec::new());
        assert_eq!(velocity(&d) == was, end == Phase::Cancel, "{end:?}");
    }
    d.key("KeyZ", Modifiers::COMMAND);
    assert_eq!(velocity(&d), was, "one step");
}

/// A section dragged by its grip drops where the finger lifts, and stays
/// where it was if the finger is taken away.
#[test]
fn slides_move_a_section_unless_taken_away() {
    let mut d = Driver::sized(vec2(414.0, 715.0));
    d.focus_track("Bass");
    d.tap(Text::InstrumentKey.name());
    d.idle(500.0);
    let grips = |d: &Driver| {
        let mut all: Vec<_> = (d.nodes.iter())
            .filter_map(|(_, n)| Some((n.bounds()?.y0, d.name(n)?)))
            .filter(|(_, name)| name.starts_with("Move the "))
            .collect();
        all.sort_by(|a, b| a.0.total_cmp(&b.0));
        all
    };
    let was = grips(&d);
    assert!(was.len() > 1, "{was:?}");
    let (from, to) = (d.centre(&was[0].1), d.centre(&was[1].1));
    for end in [Phase::Cancel, Phase::Up] {
        d.fingers(&[(3, Phase::Down, from)]);
        d.fingers(&[(3, Phase::Move, to)]);
        d.frame(Vec::new());
        d.fingers(&[(3, end, to)]);
        d.frame(Vec::new());
        d.frame(Vec::new());
        assert_eq!(grips(&d)[0].1 == was[0].1, end == Phase::Cancel, "{end:?}");
    }
}

/// A flick that lands, moves and lifts between two frames still counts.
#[test]
fn slides_count_a_flick_within_a_frame() {
    let mut d = Driver::new();
    let at = d.centre(Text::Steps.name());
    let to = at - vec2(0.0, 80.0 * d.scale() + SLOP);
    d.fingers(&[
        (3, Phase::Down, at),
        (3, Phase::Move, to),
        (3, Phase::Up, to),
    ]);
    d.frame(Vec::new());
    assert_eq!(d.length(), 26);
}

/// The system takes a finger away: the length stays as it was, and what
/// the dot display undid comes back.
#[test]
fn slides_taken_away_leave_things_as_they_were() {
    let mut d = Driver::new();
    let up = vec2(0.0, -80.0 * d.scale() - SLOP);
    let at = d.centre(Text::Steps.name());
    d.fingers(&[(3, Phase::Down, at)]);
    d.fingers(&[(3, Phase::Move, at + up)]);
    d.fingers(&[(3, Phase::Cancel, at + up)]);
    d.frame(Vec::new());
    assert_eq!(d.length(), 16);
    assert!(!d.can_undo());

    d.drag_by(Text::Steps.name(), up);
    assert_eq!(d.length(), 26);
    let at = d.centre(Text::DotDisplay.name());
    let left = vec2(-60.0, 0.0);
    d.fingers(&[(3, Phase::Down, at)]);
    d.fingers(&[(3, Phase::Move, at + left)]);
    d.frame(Vec::new());
    assert_eq!(d.length(), 16, "a step back");
    d.fingers(&[(3, Phase::Cancel, at + left)]);
    d.frame(Vec::new());
    assert_eq!(d.length(), 26, "and forward again");
}
