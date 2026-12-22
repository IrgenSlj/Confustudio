//! `roll.scale-feeds-pads`: a song's key and scale.

use confu_song::{Command, Project, Scale, Shape, SongId};

const SONG: SongId = SongId(0);

fn set(scale: Option<Scale>) -> Command {
    Command::SetScale { song: SONG, scale }
}

fn on(key: u8, shape: Shape) -> Scale {
    Scale { key, shape }
}

#[test]
fn roll_scale_shapes_spell_what_their_names_say() {
    for (i, a) in Shape::ALL.into_iter().enumerate() {
        let notes = a.notes();
        assert_eq!(notes[0], 0, "{a:?} starts on its key");
        assert!(notes.is_sorted_by(|a, b| a < b) && notes.iter().all(|n| (0..12).contains(n)));
        for b in &Shape::ALL[i + 1..] {
            assert_ne!(notes, b.notes(), "{a:?} and {b:?}");
        }
        if a != Shape::Chromatic && a != Shape::Blues {
            let within = |n: &i32| a.sevens().contains(n);
            assert!(notes.iter().all(within), "{a:?} chords stay on it");
        }
    }
    // The seven modes are the major scale from each of its notes.
    let major = Shape::Major.notes();
    let from = |degree: usize| -> Vec<i32> {
        let mut notes: Vec<i32> = (major.iter())
            .map(|n| (n - major[degree]).rem_euclid(12))
            .collect();
        notes.sort_unstable();
        notes
    };
    let modes = [
        Shape::Major,
        Shape::Dorian,
        Shape::Phrygian,
        Shape::Lydian,
        Shape::Mixolydian,
        Shape::Minor,
        Shape::Locrian,
    ];
    for (degree, mode) in modes.into_iter().enumerate() {
        assert_eq!(mode.notes(), from(degree), "{mode:?}");
    }
    let a_minor = on(9, Shape::Minor);
    assert!(a_minor.is_key(69) && a_minor.contains(60) && !a_minor.contains(61));
}

#[test]
fn roll_scale_follows_the_first_melodic_track_until_it_is_set() {
    let mut project = Project::factory();
    let before = project.clone();
    assert_eq!(project.scale(SONG), on(9, Shape::Minor), "the bass's");
    assert!(!project.to_json().contains("scale"), "and saves nothing");

    let undo = set(Some(on(2, Shape::Dorian)))
        .apply(&mut project)
        .expect("a song");
    assert_eq!(project.scale(SONG), on(2, Shape::Dorian));
    assert_eq!(project.tracks(), before.tracks(), "no track, no note moves");
    undo.apply(&mut project).expect("its inverse");
    assert_eq!(project, before);

    // Rows that spell no known scale read as chromatic.
    let odd = project.to_json().replace("[0,2,3,5,7,8,10,12]", "[0,1]");
    let odd = Project::from_json(&odd).expect("a song");
    assert_eq!(odd.scale(SONG), on(9, Shape::Chromatic));
}

#[test]
fn roll_scale_is_saved_with_its_song_and_copied_with_it() {
    let mut project = Project::factory();
    let blues = on(4, Shape::Blues);
    set(Some(blues)).admit(&mut project).expect("admitted");
    let saved = project.to_json();
    assert!(
        saved.contains(r#""scale":{"key":4,"shape":"blues"}"#),
        "{saved}"
    );
    assert!(
        saved.contains(r#""minReader":22"#),
        "older readers refuse it"
    );
    assert_eq!(Project::from_json(&saved).as_ref(), Ok(&project));
    for (good, bad) in [(r#""key":4"#, r#""key":12"#), ("blues", "bluesy")] {
        assert!(
            Project::from_json(&saved.replace(good, bad)).is_err(),
            "{bad}"
        );
    }

    let copy = SongId(1);
    let add = Command::AddSong {
        song: copy,
        name: "Copy".into(),
        copy: Some(SONG),
        at: 1,
    };
    add.apply(&mut project).expect("a copy");
    assert_eq!(project.scale(copy), blues);
    let whole = project.clone();
    let undo = Command::RemoveSong(copy)
        .apply(&mut project)
        .expect("removed");
    undo.apply(&mut project).expect("brought back");
    assert_eq!(project, whole, "with its scale");
}
