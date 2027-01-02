//! The song on PROJECT's screen under a finger: a touch picks a part, a
//! drag takes it to another place, and a tap on the picked one puts the
//! needle there.

use super::*;
use confu_song::{Row, SongId};

const LONG: [u32; 4] = [2, 4, 2, 4];

/// PROJECT with a song of four parts, each a pattern of its own.
fn open() -> Driver {
    let mut project = Project::legacy_factory();
    let first = project.patterns()[0].id;
    let mut rows = Vec::new();
    for (i, bars) in LONG.into_iter().enumerate() {
        let pattern = PatternId(i as u32);
        if i > 0 {
            let add = Command::AddPattern {
                pattern,
                name: format!("Part {}", i + 1),
                copy: Some(first),
                at: i,
            };
            add.apply(&mut project).expect("a pattern");
        }
        rows.push(Row::new(pattern, bars));
    }
    let song = SongId(0);
    (Command::SetRows { song, rows }.apply(&mut project)).expect("four parts");
    let mut d = Driver::with(project, vec2(1400.0, 900.0));
    d.tap(Text::ShowProject.name());
    d.frame(Vec::new());
    d
}

/// The patterns of the song in order.
fn order(d: &Driver) -> Vec<u32> {
    let rows = &d.app.session().project().songs()[0].rows;
    rows.iter().map(|r| r.pattern.0).collect()
}

/// The middle of the `bar`th bar of the song on the screen, a line of 16.
fn bar(d: &Driver, bar: u32) -> Pos2 {
    let map = d.node(Text::SongMap.name()).bounds().expect("a place");
    let wide = (map.x1 - map.x0) as f32 / 16.0;
    let at = pos2(map.x0 as f32 + (bar as f32 + 0.5) * wide, map.y0 as f32);
    (at + vec2(0.0, 20.0)) * d.scale()
}

fn slide(d: &mut Driver, from: Pos2, to: Pos2, last: Phase) {
    d.fingers(&[(1, Phase::Down, from)]);
    d.frame(Vec::new());
    for step in 1..=4 {
        d.fingers(&[(1, Phase::Move, from.lerp(to, step as f32 / 4.0))]);
        d.frame(Vec::new());
    }
    d.fingers(&[(1, last, to)]);
    d.frame(Vec::new());
}

/// The part that is picked, by its place from 1.
fn picked(d: &Driver) -> Option<String> {
    let mut nodes = d.nodes.iter().map(|(_, n)| n);
    let on = nodes.find(|n| {
        let row = d.name(n).is_some_and(|name| name.starts_with("Row "));
        row && n.toggled() == Some(Toggled::True)
    })?;
    Some(d.name(on)?.split(' ').nth(1)?.to_owned())
}

#[test]
fn a_drag_takes_a_part_along_and_undo_brings_it_back() {
    let mut d = open();
    let (from, to) = (bar(&d, 3), bar(&d, 6));
    slide(&mut d, from, to, Phase::Up);
    assert_eq!(order(&d), [0, 2, 1, 3], "past the third");
    assert_eq!(picked(&d).as_deref(), Some("3"), "and still picked");
    let (from, to) = (bar(&d, 5), bar(&d, 0));
    slide(&mut d, from, to, Phase::Up);
    assert_eq!(order(&d), [1, 0, 2, 3], "to the front");
    d.key("KeyZ", Modifiers::COMMAND);
    d.key("KeyZ", Modifiers::COMMAND);
    assert_eq!(order(&d), [0, 1, 2, 3], "each drag one step");
}

#[test]
fn a_short_slide_or_one_taken_away_changes_nothing() {
    let mut d = open();
    let (from, to) = (bar(&d, 3), bar(&d, 4));
    slide(&mut d, from, to - vec2(10.0, 0.0), Phase::Up);
    assert_eq!(order(&d), [0, 1, 2, 3]);
    let to = bar(&d, 12);
    slide(&mut d, from, to, Phase::Cancel);
    assert_eq!(order(&d), [0, 1, 2, 3]);
    assert!(!d.can_undo());
}

/// The first tap only picks; the next on the same part puts the needle on
/// the bar under the finger, and the song starts there.
#[test]
fn a_tap_on_the_picked_part_puts_the_needle_there() {
    let mut d = open();
    d.hear(4_800);
    let at = bar(&d, 4);
    d.tap_at(at);
    d.frame(Vec::new());
    assert_eq!(picked(&d).as_deref(), Some("2"));
    assert!(!d.app.session().cue().song_mode, "only picked");
    d.idle(600.0);
    d.tap_at(at);
    d.frame(Vec::new());
    assert!(d.app.session().cue().song_mode);
    assert!(!d.playing(), "it waits there");
    let ticks = d.play(480).ticks;
    assert_eq!(ticks, 4.0 * 3_840.0, "the fifth bar");
    d.tap(Text::Play.name());
    d.frame(Vec::new());
    let ticks = d.play(4_800).ticks;
    assert!((15_360.0..16_320.0).contains(&ticks), "from there: {ticks}");
}
