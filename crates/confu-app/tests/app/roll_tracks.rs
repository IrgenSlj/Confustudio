//! The piano roll of a drum, a group and the master: a row a track.

use super::*;
use confu_song::BlockId;

fn rect(d: &Driver, label: &str) -> Rect {
    let b = d.node(label).bounds().expect("bounds");
    let k = d.scale() as f64;
    let [x0, y0, x1, y1] = [b.x0, b.y0, b.x1, b.y1].map(|v| (v * k) as f32);
    Rect::from_min_max(pos2(x0, y0), pos2(x1, y1))
}

/// The roll with the kick in hand.
fn drums() -> Driver {
    let mut d = Driver::new();
    d.focus_track("Kick");
    d.tap(Text::ShowRoll.name());
    d.frame(Vec::new());
    d.sent();
    d
}

/// The names of the rows, from the lowest: the piano's keys that play.
fn rows(d: &Driver) -> Vec<String> {
    let tracks = d.app.session().project().tracks().iter();
    let names = tracks.map(|t| t.name.clone());
    names
        .filter(|n| (d.nodes.iter()).any(|(_, k)| d.name(k) == Some(Text::PianoKey.with(n))))
        .collect()
}

/// The middle of `step` on row `row` of `of`, from the lowest.
fn cell(d: &Driver, step: usize, row: usize, of: usize) -> Pos2 {
    let r = rect(d, Text::RollNotes.name());
    pos2(
        r.left() + (step as f32 + 0.5) * r.width() / 16.0,
        r.bottom() - (row as f32 + 0.5) * r.height() / of as f32,
    )
}

fn id(d: &Driver, name: &str) -> BlockId {
    d.app.session().project().tracks()[d.track(name)].seq
}

/// The steps `name` plays, and how hard.
fn hits(d: &Driver, name: &str) -> Vec<(usize, f64)> {
    let session = d.app.session();
    let pattern = session.selection().pattern();
    let all = session.project().sequence(id(d, name), pattern);
    let steps = all.expect("a sequence").steps.iter().enumerate();
    steps
        .filter_map(|(i, s)| Some((i, s.as_ref()?.velocity)))
        .collect()
}

fn on(d: &Driver, name: &str) -> Vec<usize> {
    hits(d, name).iter().map(|h| h.0).collect()
}

fn touch(d: &mut Driver, id: u64, at: Pos2) {
    d.fingers(&[(id, Phase::Down, at)]);
    d.frame(Vec::new());
    d.fingers(&[(id, Phase::Up, at)]);
    d.frame(Vec::new());
}

/// A drum's rows are its group's drums, the kick at the bottom. A touch on
/// an empty place puts a hit there, plays it and takes the drum in hand; one
/// on a hit picks it, and two at once take it away; each is one undo step.
#[test]
fn roll_tracks_a_touch_puts_a_drums_hit_and_takes_it_away() {
    let mut d = drums();
    let all = rows(&d);
    assert!(all.len() > 3 && all[0] == "Kick", "{all:?}");
    assert!(!all.contains(&"Bass".to_owned()), "{all:?}");
    let (row, name) = (1, all[1].clone());
    let before = d.app.session().project().clone();
    let was = on(&d, &name);
    let step = (0..16).find(|s| !was.contains(s)).expect("an empty one");

    let at = cell(&d, step, row, all.len());
    touch(&mut d, 1, at);
    assert!(on(&d, &name).contains(&step), "{:?}", on(&d, &name));
    assert_eq!(d.app.session().selection().track(), Some(id(&d, &name)));
    assert_eq!(rows(&d), all, "the same rows");
    assert!(d.sent().iter().any(|n| n.1), "it is heard");
    d.key("KeyZ", Modifiers::COMMAND);
    d.frame(Vec::new());
    assert_eq!(*d.app.session().project(), before, "one undo step");
    d.key("KeyZ", Modifiers::COMMAND | Modifiers::SHIFT);
    d.frame(Vec::new());
    let with = on(&d, &name);
    for wait in [1000.0, 1000.0, 0.0] {
        assert_eq!(on(&d, &name), with, "one tap, or two far apart, keep it");
        d.idle(wait);
        touch(&mut d, 1, at);
    }
    assert_eq!(on(&d, &name), was, "away again");
    d.key("KeyZ", Modifiers::COMMAND);
    d.frame(Vec::new());
    assert_eq!(on(&d, &name), with, "one undo step");

    // A tap on one hit and then on another takes neither away.
    let kick = on(&d, "Kick");
    for &step in &kick[..2] {
        let at = cell(&d, step, 0, all.len());
        touch(&mut d, 1, at);
        assert_eq!(d.picks(), [step]);
    }
    assert_eq!(on(&d, "Kick"), kick);
}

/// Dragged from an empty place, hits go on along the row; a hit dragged
/// moves with all it holds; two fingers work two drums; and a finger called
/// off leaves its drum as it was.
#[test]
fn roll_tracks_drags_draw_and_move_hits_each_finger_its_own() {
    let mut d = drums();
    let n = rows(&d).len();
    let clear = |d: &mut Driver, row: usize, name: &str| {
        for step in on(d, name) {
            let at = cell(d, step, row, n);
            touch(d, 1, at);
            touch(d, 1, at);
        }
        assert!(on(d, name).is_empty());
    };
    let snare = rows(&d)[1].clone();
    clear(&mut d, 1, &snare);
    clear(&mut d, 0, "Kick");

    let [a, b, c] = [2, 5, 3].map(|s| cell(&d, s, 1, n));
    let kick = cell(&d, 8, 0, n);
    d.fingers(&[(1, Phase::Down, a), (2, Phase::Down, kick)]);
    d.fingers(&[(1, Phase::Move, b)]);
    d.fingers(&[(1, Phase::Up, b), (2, Phase::Up, kick)]);
    d.frame(Vec::new());
    assert_eq!(on(&d, &snare), [2, 3, 4, 5]);
    assert_eq!(on(&d, "Kick"), [8]);

    // In the lane first, so that it moves with how hard it plays.
    d.focus_track(&snare);
    d.frame(Vec::new());
    let lane = rect(&d, Text::VelocityLane.name());
    let soft = pos2(cell(&d, 5, 1, n).x, lane.bottom() - lane.height() * 0.3);
    touch(&mut d, 1, soft);
    let hard = |d: &Driver, step| hits(d, &snare).iter().find(|h| h.0 == step).map(|h| h.1);
    let set = hard(&d, 5).expect("a hit");
    assert!(set < 0.4, "{set}");
    d.fingers(&[(1, Phase::Down, b)]);
    d.fingers(&[(1, Phase::Move, cell(&d, 10, 1, n))]);
    d.fingers(&[(1, Phase::Up, cell(&d, 10, 1, n))]);
    d.frame(Vec::new());
    assert_eq!(on(&d, &snare), [2, 3, 4, 10]);
    assert_eq!(hard(&d, 10), Some(set));

    d.fingers(&[(1, Phase::Down, c)]);
    d.fingers(&[(1, Phase::Move, cell(&d, 12, 1, n))]);
    assert_eq!(on(&d, &snare), [2, 4, 10, 12]);
    d.fingers(&[(1, Phase::Cancel, c)]);
    d.frame(Vec::new());
    assert_eq!(on(&d, &snare), [2, 3, 4, 10]);
}

/// The arrow keys move a hit along its row, and a finger on a drum's key
/// plays it until it lifts.
#[test]
fn roll_tracks_answer_the_keyboard_and_hold_a_key() {
    let mut d = drums();
    let was = on(&d, "Kick");
    assert!(!was.contains(&(was[0] + 1)));
    let hit =
        |step: usize| (Text::NoteOnStep.with("Kick")).replace("{step}", &(step + 1).to_string());
    d.focus_on(&hit(was[0]));
    d.key("ArrowRight", Modifiers::NONE);
    d.frame(Vec::new());
    assert_eq!(on(&d, "Kick")[0], was[0] + 1);
    d.key("ArrowLeft", Modifiers::NONE);
    d.frame(Vec::new());
    assert_eq!(on(&d, "Kick"), was, "it kept the keyboard");

    let snare = rows(&d)[1].clone();
    let at = rect(&d, &Text::PianoKey.with(&snare)).center();
    d.sent();
    d.fingers(&[(1, Phase::Down, at)]);
    d.idle(600.0);
    let held = d.sent();
    assert!(
        held.iter().any(|n| n.1) && held.iter().all(|n| n.1),
        "{held:?}"
    );
    d.fingers(&[(1, Phase::Up, at)]);
    d.frame(Vec::new());
    assert!(d.sent().iter().any(|n| !n.1), "let go");
}

/// A group in hand shows its tracks and the master every one, whatever they
/// play, and stays in hand while its rows are worked.
#[test]
fn roll_tracks_a_group_and_the_master_show_a_row_a_track() {
    let mut d = Driver::new();
    let group = groups::grouped(&mut d);
    d.tap(Text::ShowRoll.name());
    d.frame(Vec::new());
    d.tap(&group);
    d.frame(Vec::new());
    assert_eq!(rows(&d), ["Bass", "Lead"]);

    returns::press(&mut d, Text::MasterKey.name());
    d.frame(Vec::new());
    let tracks = d.app.session().project().tracks().iter();
    let all: Vec<_> = tracks.map(|t| t.name.clone()).collect();
    assert_eq!(rows(&d), all);
    let bass = d.track("Bass");
    let was = on(&d, "Bass");
    let step = (0..16).find(|s| !was.contains(s)).expect("an empty one");
    let at = cell(&d, step, bass, all.len());
    touch(&mut d, 1, at);
    assert!(on(&d, "Bass").contains(&step));
    assert_eq!(rows(&d), all, "the master stays in hand");
    touch(&mut d, 1, at);
    touch(&mut d, 1, at);
    assert_eq!(on(&d, "Bass"), was);

    // Its key plays it, and assistive tools reach a hit.
    d.sent();
    d.assist(&Text::PianoKey.with("Kick"), Action::Click, None);
    d.frame(Vec::new());
    assert!(d.sent().iter().any(|n| n.1));
    let kick = on(&d, "Kick");
    let hit = (Text::NoteOnStep.with("Kick")).replace("{step}", &(kick[0] + 1).to_string());
    d.assist(&hit, Action::Click, None);
    d.frame(Vec::new());
    assert_eq!(on(&d, "Kick"), kick[1..]);
}
