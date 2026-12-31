//! What a section of a song has of its own (A5): the pattern a track plays
//! there, and curves over the whole of it.

use confu_engine::{Engine, Patch, status};
use confu_modules::{MODULES, seq};
use confu_song::automation::{Knot, Then};
use confu_song::{
    BlockId, Command, Cue, FILL, PatternId, Project, Row, SONG_FILLS, Slot, SongId, Span,
    TopologyEdit, compile, slot_of,
};

const SONG: SongId = SongId(0);
const P1: PatternId = PatternId(0);
const P2: PatternId = PatternId(1);
/// A sixteenth in ticks.
const SIXTEENTH: f64 = confu_sdk::PPQ / 4.0;

const fn section(row: usize) -> Span {
    Span::Section { song: SONG, row }
}

fn line(at: f64, value: f64) -> Knot {
    let then = Then::Line { value, bend: 0.0 };
    Knot { at, then }
}

fn draw(over: Span, block: BlockId, param: &str, points: Vec<Knot>) -> Command {
    Command::SetCurve {
        block,
        param: param.into(),
        over,
        points: Some(points.into()),
    }
}

fn track(project: &Project, name: &str) -> BlockId {
    let mut tracks = project.tracks().iter();
    tracks.find(|t| t.name == name).unwrap().seq
}

/// The factory song with a second pattern, and a bar of the first before two
/// of the second.
fn song() -> Project {
    let mut project = Project::factory();
    let commands = vec![
        Command::AddPattern {
            pattern: P2,
            name: "B".into(),
            copy: Some(P1),
            at: 1,
        },
        Command::SetRows {
            song: SONG,
            rows: vec![Row::new(P1, 1), Row::new(P2, 2)],
        },
    ];
    Command::Batch(commands).apply(&mut project).unwrap();
    project
}

fn own_pattern(project: &mut Project, row: usize, track: BlockId, pattern: PatternId) {
    let mut rows = project.song(SONG).unwrap().rows.clone();
    rows[row].tracks.insert(track, pattern);
    let set = Command::SetRows { song: SONG, rows };
    set.apply(project).unwrap();
}

/// The engine playing `project`, `sixteenths` into the song or the pattern.
fn at(project: &Project, song_mode: bool, sixteenths: f64) -> Engine {
    let cue = Cue {
        song_mode,
        ..Cue::first(project)
    };
    let patch = compile(project, cue).to_json();
    let patch = Patch::from_json(&patch, &MODULES).expect("the engine takes it");
    let mut engine = Engine::with_patch(&MODULES, 48_000.0, 32, &patch);
    engine.seek(sixteenths * SIXTEENTH);
    engine.play();
    let (mut left, mut right) = ([0.0; 32], [0.0; 32]);
    engine.process(&mut left, &mut right);
    engine
}

/// What `block`'s `param` is moved to, if by anything.
fn moved(engine: &Engine, project: &Project, block: BlockId, param: &str) -> Option<f32> {
    let slot = slot_of(project, block).unwrap() as usize;
    let params = engine.descriptor(slot).unwrap().params;
    let mut pairs = vec![[0.0; 2]; params.len()];
    let count = engine.modulated(slot, &mut pairs);
    let mut all = pairs[..count].iter();
    let found = all.find(|[id, _]| params[*id as usize].id == param);
    found.map(|v| v[1])
}

/// The pattern each track plays.
fn plays(engine: &Engine, project: &Project, track: BlockId) -> u8 {
    let mut heads = status::Playheads::default();
    engine.playheads(&mut heads);
    let slot = slot_of(project, track).unwrap();
    heads.of(slot as u16).expect("its playhead").pattern
}

#[test]
fn song_section_a_track_plays_its_own_pattern() {
    let mut project = song();
    let (kick, bass) = (track(&project, "Kick"), track(&project, "Bass"));
    own_pattern(&mut project, 1, bass, P1);
    for (sixteenth, both) in [
        (0.0, (0, 0)),
        (16.0, (1, 0)),
        (47.0, (1, 0)),
        (48.0, (0, 0)),
    ] {
        let engine = at(&project, true, sixteenth);
        let now = (
            plays(&engine, &project, kick),
            plays(&engine, &project, bass),
        );
        assert_eq!(now, both, "sixteenth {sixteenth}");
    }
    assert_eq!(plays(&at(&project, false, 20.0), &project, bass), 0);
}

/// The mixes go by the section's pattern, also where the track they count by
/// plays another.
#[test]
fn song_section_a_mixs_curve_follows_the_sections_pattern() {
    let mut project = song();
    let (bass, master) = (track(&project, "Bass"), project.topology().bus);
    let set = [
        Command::SetLength {
            track: bass,
            pattern: P2,
            length: 32,
        },
        draw(P1.into(), master, "gain", vec![line(0.0, -3.0)]),
        draw(
            P2.into(),
            master,
            "gain",
            vec![line(0.0, -12.0), line(16.0, -6.0)],
        ),
    ];
    Command::Batch(set.into()).apply(&mut project).unwrap();
    own_pattern(&mut project, 1, bass, P1);
    let gain = |sixteenth| moved(&at(&project, true, sixteenth), &project, master, "gain");
    let near = |now: Option<f32>, want: f32| now.is_some_and(|v| (v - want).abs() < 0.05);
    assert!(near(gain(4.0), -3.0), "{:?}", gain(4.0));
    assert!(near(gain(16.0), -12.0), "{:?}", gain(16.0));
    assert!(near(gain(40.0), -6.0), "{:?}", gain(40.0));
}

/// A section's curve runs once over the whole of it, over the pattern's own,
/// which plays on where it lets go and in every other section.
#[test]
fn song_section_a_curve_plays_over_the_patterns() {
    let mut project = song();
    let level = |value| vec![line(0.0, value)];
    let block = (project.tracks().iter())
        .find(|t| t.name == "Bass")
        .unwrap()
        .target;
    let over = vec![
        line(0.0, 0.2),
        line(24.0, 0.8),
        Knot {
            at: 28.0,
            then: Then::Rest,
        },
    ];
    let set = [
        draw(P1.into(), block, "level", level(0.5)),
        draw(P2.into(), block, "level", level(0.4)),
        draw(section(1), block, "level", over),
    ];
    Command::Batch(set.into()).apply(&mut project).unwrap();
    let now = |song, sixteenth| {
        let engine = at(&project, song, sixteenth);
        moved(&engine, &project, block, "level").expect("a curve")
    };
    // A line is straight on the control's travel.
    let p = project.drawable(block, "level").unwrap();
    let (from, to) = (p.to_normalized(0.2), p.to_normalized(0.8));
    let drawn = p.from_normalized(from + (to - from) * 20.0 / 24.0);
    for (song, sixteenth, want) in [
        (true, 8.0, 0.5),
        (true, 16.0, 0.2),
        // 20 sixteenths in: the pattern has looped, the section has not.
        (true, 36.0, drawn),
        (true, 45.0, 0.4),
        (true, 48.0, 0.5),
        (false, 20.0, 0.5),
    ] {
        let now = now(song, sixteenth);
        assert!((now - want).abs() < 0.01, "{sixteenth}: {now}, not {want}");
    }
}

#[test]
fn song_section_holds_fill_over_its_patterns() {
    let mut project = song();
    let mixer = project.topology().mixer;
    let hold = |at, value| Knot {
        at,
        then: Then::Hold(value),
    };
    let set = draw(
        section(1),
        mixer,
        FILL,
        vec![hold(0.0, 0.0), hold(28.0, 1.0)],
    );
    set.apply(&mut project).unwrap();
    let patch = compile(&project, Cue::first(&project));
    let sent = |m: &confu_song::Module| {
        let found = (m.data.iter()).find(|(at, _)| *at == seq::SONG_FILL_BASE as u32);
        found.map(|(_, data)| data.clone())
    };
    let sequencers = || patch.modules.iter().filter(|m| m.kind == "confu.seq");
    assert_eq!(sequencers().count(), project.tracks().len());
    let says = vec![1.0, 0.0, 0.0, 1.0, 28.0, 1.0];
    assert!(sequencers().all(|m| sent(m).as_ref() == Some(&says)));
}

/// A save names the format only when a section has something of its own; it
/// opens again as it was, and so does every command.
#[test]
fn song_section_saves_what_is_its_own() {
    let mut project = song();
    let bass = track(&project, "Bass");
    let reader = |p: &Project| p.to_value().get("minReader").and_then(|v| v.as_f64());
    assert!(reader(&project) < Some(25.0), "nothing of its own");
    own_pattern(&mut project, 1, bass, P1);
    assert_eq!(reader(&project), Some(25.0));
    let set = draw(section(1), Slot::MIXER, "ch1_gain", vec![line(31.5, -6.0)]);
    let spoken = Command::from_value(&set.to_value()).unwrap();
    assert_eq!(spoken, set);
    let undo = spoken.admit(&mut project).unwrap();
    assert_eq!(Project::from_json(&project.to_json()).unwrap(), project);
    let rows = project.song(SONG).unwrap().rows.clone();
    let again = Command::SetRows { song: SONG, rows };
    assert_eq!(Command::from_value(&again.to_value()).unwrap(), again);
    let before = project.clone();
    again.admit(&mut project).unwrap();
    assert_eq!(project, before);
    undo.admit(&mut project).unwrap();
    assert!(project.curves(section(1)).unwrap().is_empty());
}

#[test]
fn song_section_refuses_what_it_cannot_play() {
    let mut project = song();
    let refuses = |project: &mut Project, command: Command| {
        let before = project.clone();
        assert!(command.clone().admit(project).is_err(), "{command:?}");
        assert_eq!(*project, before);
    };
    let gain = |over, at| draw(over, Slot::MIXER, "ch1_gain", vec![line(at, -6.0)]);
    // No such row or song, past the longest section, past a pattern.
    refuses(&mut project, gain(section(2), 0.0));
    let song = SongId(3);
    refuses(&mut project, gain(Span::Section { song, row: 0 }, 0.0));
    refuses(&mut project, gain(section(0), 1_920.0));
    refuses(&mut project, gain(P1.into(), 64.0));
    // Tracks and patterns the project does not have, and a control nothing
    // has.
    let rows = project.song(SONG).unwrap().rows.clone();
    let with = |edit: &dyn Fn(&mut Row)| {
        let mut rows = rows.clone();
        edit(&mut rows[0]);
        Command::SetRows { song: SONG, rows }
    };
    let kick = track(&project, "Kick");
    refuses(&mut project, with(&|r| r.tracks.extend([(999, P1)])));
    let gone = PatternId(9);
    refuses(&mut project, with(&|r| r.tracks.extend([(kick, gone)])));
    let nothing = |r: &mut Row| {
        let of = r.curves.entry(Slot::MIXER).or_default();
        of.insert("nope".into(), vec![line(0.0, 0.0)].into());
    };
    refuses(&mut project, with(&nothing));
    // Both places at once, and more FILL than the sequencers hold.
    let both = r#"{"type":"setCurve","block":1,"param":"x","over":{"pattern":0,"song":0,"row":0},"points":null}"#;
    assert!(Command::from_value(&confu_json::parse(both).unwrap()).is_err());
    let hold = |i| Knot {
        at: f64::from(i),
        then: Then::Hold(f64::from(i % 2)),
    };
    let fills = |n| (0..n as i32).map(hold).collect::<Vec<_>>();
    let mixer = project.topology().mixer;
    let all = draw(section(0), mixer, FILL, fills(SONG_FILLS));
    all.admit(&mut project).unwrap();
    refuses(&mut project, draw(section(1), mixer, FILL, fills(1)));
}

/// What a section has of its own goes with the track, the control and the
/// pattern it is for, and comes back with them.
#[test]
fn song_section_forgets_what_leaves_the_song() {
    let mut project = song();
    let bass = project.tracks().iter().find(|t| t.name == "Bass").unwrap();
    let (bass, voice) = (bass.seq, bass.target);
    own_pattern(&mut project, 0, bass, P2);
    let set = draw(section(0), voice, "level", vec![line(0.0, 0.5)]);
    set.apply(&mut project).unwrap();
    let row = |p: &Project| p.song(SONG).unwrap().rows[0].clone();

    let before = project.clone();
    let undo = Command::RemovePattern(P2).apply(&mut project).unwrap();
    assert!(row(&project).tracks.is_empty(), "it plays its row's again");
    assert_eq!(project.song(SONG).unwrap().rows.len(), 1);
    undo.apply(&mut project).unwrap();
    assert_eq!(project, before);

    let gone = [
        TopologyEdit::RemoveTrack(bass),
        TopologyEdit::RemoveVoice(voice),
    ];
    let gone = Command::Batch(gone.map(Command::Topology).into());
    let undo = gone.admit(&mut project).unwrap();
    assert_eq!(row(&project), Row::new(P1, 1));
    undo.apply(&mut project).unwrap();
    assert_eq!(project, before);
}
