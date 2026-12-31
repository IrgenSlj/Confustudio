//! Curves that go round each beat or bar, and curves that are off.

use confu_song::automation::{Drawing, Every, Knot, Then};
use confu_song::{
    BlockId, Command, Cue, FILL, PatternId, Project, Row, SongId, Span, compile, slot_of,
};

const P1: PatternId = PatternId(0);

fn drawing(every: Every, off: bool) -> Drawing {
    let knot = |(at, value)| Knot {
        at,
        then: Then::Line { value, bend: 0.0 },
    };
    Drawing {
        points: [(0.0, 9000.0), (3.0, 300.0), (20.0, 700.0)]
            .map(knot)
            .into(),
        every,
        off,
    }
}

fn set(block: BlockId, over: Span, points: Option<Drawing>) -> Command {
    Command::SetCurve {
        block,
        param: "cutoff".into(),
        over,
        points,
    }
}

fn bass(project: &Project) -> BlockId {
    let track = project.tracks().iter().find(|t| t.name == "Bass");
    track.expect("the factory's").target
}

/// How many steps the bass's curve goes round in as the engine gets it, and
/// how many of its points.
fn lane(project: &Project) -> Option<(Option<u8>, usize)> {
    let slot = slot_of(project, bass(project)).expect("a slot");
    let patch = compile(project, Cue::first(project));
    let module = patch.modules.iter().find(|m| m.slot == slot)?;
    let spec = module.modulation.iter().find(|m| m.param == "cutoff")?;
    spec.lanes.first().map(|l| (l.every, l.points.len()))
}

#[test]
fn automation_a_curve_goes_round_each_bar_or_beat_and_can_be_off() {
    let mut project = Project::factory();
    let block = bass(&project);
    let take = set(block, P1.into(), None);
    take.apply(&mut project).unwrap();
    let bare = project.to_json();

    // Drawn over the loop it is kept as it always was.
    let put = |project: &mut Project, every, off| {
        let command = set(block, P1.into(), Some(drawing(every, off)));
        command.apply(project).unwrap();
        project.validate().unwrap();
        let saved = project.to_json();
        assert_eq!(Project::from_json(&saved).unwrap(), *project);
        saved
    };
    let looped = put(&mut project, Every::Loop, false);
    assert!(looped.contains(r#""cutoff":[[0,9000],[3,300],[20,700]]"#));
    assert!(looped.contains(r#""minReader":24"#));
    let whole = lane(&project).expect("it plays");
    assert_eq!(whole.0, None);

    // A beat is four steps, a bar sixteen, and the points past it wait.
    for (every, name, steps, points) in [(Every::Beat, "beat", 4, 2), (Every::Bar, "bar", 16, 2)] {
        let saved = put(&mut project, every, false);
        assert!(saved.contains(&format!(r#""every":"{name}""#)), "{saved}");
        assert!(saved.contains(r#""minReader":31"#), "older ones refuse it");
        assert_eq!(lane(&project), Some((Some(steps), points)));
    }

    // Off it does not play; on, off, on changes nothing.
    let on = project.to_json();
    let off = put(&mut project, Every::Bar, true);
    assert!(off.contains(r#""off":true"#));
    assert_eq!(lane(&project), None);
    assert_eq!(put(&mut project, Every::Bar, false), on);
    assert_eq!(put(&mut project, Every::Loop, false), looped);

    let none = set(block, P1.into(), None);
    none.apply(&mut project).unwrap();
    assert_eq!(project.to_json(), bare);
}

/// The bar and the beat are the song's: seven eighths have fourteen steps,
/// and an eighth has two.
#[test]
fn automation_a_curve_goes_round_the_songs_own_bar_and_beat() {
    let mut project = Project::factory();
    let block = bass(&project);
    let song = Command::SetSignature {
        song: SongId(0),
        signature: confu_sdk::Signature::new(7, 8).expect("one"),
    };
    song.apply(&mut project).unwrap();
    for (every, steps) in [(Every::Beat, 2), (Every::Bar, 14)] {
        let curve = set(block, P1.into(), Some(drawing(every, false)));
        curve.apply(&mut project).unwrap();
        assert_eq!(lane(&project).expect("it plays").0, Some(steps));
    }
}

#[test]
fn automation_a_sections_curve_runs_over_all_of_it() {
    let mut project = Project::factory();
    let (block, over) = (
        bass(&project),
        Span::Section {
            song: SongId(0),
            row: 0,
        },
    );
    let rows = Command::SetRows {
        song: SongId(0),
        rows: vec![Row::new(P1, 2)],
    };
    rows.apply(&mut project).unwrap();
    let before = project.clone();
    let command = set(block, over, Some(drawing(Every::Beat, false)));
    assert!(command.apply(&mut project).is_err());
    assert_eq!(project, before);
    set(block, over, Some(drawing(Every::Loop, true)))
        .apply(&mut project)
        .expect("one that is off");
}

#[test]
fn automation_fill_goes_round_and_goes_off() {
    let mut project = Project::factory();
    let mixer = project.topology().mixer;
    let fills = |project: &Project| {
        let patch = compile(project, Cue::first(project));
        let seq = slot_of(project, project.tracks()[0].seq).expect("a slot");
        let module = patch.modules.iter().find(|m| m.slot == seq);
        module.expect("the track's").data.clone()
    };
    let bare = fills(&project);
    let hold = |at, value| Knot {
        at,
        then: Then::Hold(value),
    };
    let mut put = |every, off| {
        let command = Command::SetCurve {
            block: mixer,
            param: FILL.into(),
            over: P1.into(),
            points: Some(Drawing {
                points: vec![hold(0.0, 0.0), hold(3.0, 1.0)],
                every,
                off,
            }),
        };
        command.apply(&mut project).unwrap();
        fills(&project)
    };
    let (once, beats) = (put(Every::Loop, false), put(Every::Beat, false));
    assert_ne!(once, bare);
    let steps = |data: &[(u32, Vec<f64>)]| {
        let own = data.iter().find(|d| !bare.contains(d));
        own.expect("the fills").1[1..].to_vec()
    };
    assert!(steps(&once).contains(&4.0));
    assert!(steps(&beats).iter().all(|step| step % 4.0 == 3.0));
    assert!(steps(&beats).len() > 1);
    assert_eq!(put(Every::Beat, true), bare);
}
