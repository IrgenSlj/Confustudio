//! Tests of the song as sound, from Project's Export WAV key.

use super::*;
use confu_app::{Ask, Export};
use confu_engine::protocol;
use confu_song::{Row, SongId};

/// The parts of the job the page is given (`App::export_job`).
struct Job {
    play: u32,
    tail: u32,
    rate: u32,
    parts: Vec<Vec<u8>>,
}

fn job(app: &App) -> Job {
    let bytes = app.export_job();
    let n = |at: usize| u32::from_le_bytes(bytes[at..at + 4].try_into().unwrap());
    let (mut at, mut parts) = (12, Vec::new());
    while at < bytes.len() {
        let end = at + 4 + n(at) as usize;
        parts.push(bytes[at + 4..end].to_vec());
        at = end;
    }
    Job {
        play: n(0),
        tail: n(4),
        rate: n(8),
        parts,
    }
}

/// The song of two rows, two bars of 4/4 at 120: four seconds.
fn arranged() -> Project {
    let mut project = Project::factory();
    let row = |bars| Row::new(PatternId(0), bars);
    let song = SongId(0);
    for command in [
        Command::SetTempo { song, tempo: 120.0 },
        Command::RenameSong {
            song,
            name: "Night / Day".into(),
        },
        Command::SetRows {
            song,
            rows: vec![row(1), row(1)],
        },
    ] {
        command.apply(&mut project).expect("the edit is good");
    }
    project
}

#[test]
fn capture_exports_arrangement_stereo_24_bit_wav_without_starting_playback() {
    let mut d = Driver::with(arranged(), vec2(1440.0, 900.0));
    d.tap(Text::ShowProject.name());
    d.tap(Text::FileTab.name());
    d.tap(Text::ExportSound.name());
    assert_eq!(d.app.asks(), Some(Ask::ExportSound));
    assert!(!d.engine.playing(), "nothing starts to play");

    let job = job(&d.app);
    assert_eq!((job.play, job.tail, job.rate), (192_000, 192_000, 48_000));
    let [name, play, stop, patch] = &job.parts[..] else {
        panic!("{} parts", job.parts.len())
    };
    assert_eq!(name, b"Night - Day.wav");
    // The page's engine plays it from the first beat and stops on the last.
    let patch = Patch::from_json(std::str::from_utf8(patch).unwrap(), &confu_modules::MODULES);
    let mut engine = Engine::with_patch(&confu_modules::MODULES, 48_000.0, 1024, &patch.unwrap());
    protocol::apply(&mut engine, play).unwrap();
    let mut sides = [vec![0.0; job.play as usize], vec![0.0; job.play as usize]];
    let [left, right] = &mut sides;
    engine.process(left, right);
    assert!(left.iter().any(|x| x.abs() > 0.01), "it sounds");
    assert!(engine.playing());
    protocol::apply(&mut engine, stop).unwrap();
    assert!(!engine.playing());

    // The key counts, and a press then stops it.
    d.app.exported(Export::Running(42));
    d.frame(Vec::new());
    assert!(d.shows("42%"));
    d.tap(Text::StopExport.name());
    assert_eq!(d.app.asks(), Some(Ask::StopSound));
    // Once rendered it saves the file.
    d.app.exported(Export::Ready);
    d.frame(Vec::new());
    d.tap(Text::SaveExport.name());
    assert_eq!(d.app.asks(), Some(Ask::SaveSound));
    d.app.exported(Export::Idle);
    d.frame(Vec::new());
    assert!(d.enabled(Text::ExportSound.name()));
    assert!(!d.engine.playing());
    assert!(!d.can_undo(), "the song is as it was");
}

#[test]
fn a_song_over_half_an_hour_says_so_and_is_not_exported() {
    let mut project = arranged();
    let song = SongId(0);
    let rows = vec![Row::new(PatternId(0), 64); 15];
    for command in [
        Command::SetTempo { song, tempo: 60.0 },
        Command::SetRows { song, rows },
    ] {
        command.apply(&mut project).expect("the edit is good");
    }
    let mut d = Driver::with(project, vec2(1440.0, 900.0));
    d.tap(Text::ShowProject.name());
    d.tap(Text::FileTab.name());
    d.tap(Text::ExportSound.name());
    assert_eq!(d.app.asks(), None);
    assert_eq!(d.said().as_deref(), Some(Text::SongTooLong.name()));
}

/// Export stems hands the page the same job with a list of what to hear:
/// each is a place in that very patch, and one of them plays.
#[test]
fn capture_stems_are_asked_for_on_the_project_page() {
    let mut d = Driver::with(arranged(), vec2(1440.0, 900.0));
    d.tap(Text::ShowProject.name());
    d.tap(Text::FileTab.name());
    d.tap(Text::ExportStems.name());
    assert_eq!(d.app.asks(), Some(Ask::ExportStems));
    let bytes = d.app.export_job();
    let n = |at: usize| u32::from_le_bytes(bytes[at..at + 4].try_into().unwrap());
    let mut at = 12;
    let mut part = || {
        let from = at + 4;
        at = from + n(at) as usize;
        (at, std::str::from_utf8(&bytes[from..at]).unwrap_or(""))
    };
    assert_eq!(part().1, "Night - Day stems.zip");
    part();
    part();
    let (mut at, patch) = part();
    let patch = Patch::from_json(patch, &confu_modules::MODULES).unwrap();
    let (mut points, mut names) = (Vec::new(), Vec::new());
    while at < bytes.len() {
        let end = at + 12 + n(at + 8) as usize;
        points.push(confu_sdk::TapPoint {
            slot: n(at) as usize,
            channel: usize::try_from(n(at + 4) as i32).ok(),
        });
        names.push(std::str::from_utf8(&bytes[at + 12..end]).unwrap());
        at = end;
    }
    assert_eq!(names.len(), d.app.session().project().stems().len());
    assert!(names[0].starts_with("Night - Day stems/01 "), "{names:?}");
    let mut engine = Engine::with_patch(&confu_modules::MODULES, 48_000.0, 1024, &patch);
    engine.tap(&points, 48_000);
    engine.play();
    let mut sides = [vec![0.0; 48_000], vec![0.0; 48_000]];
    let [left, right] = &mut sides;
    engine.process(left, right);
    let heard = |i| {
        engine
            .tapped(i)
            .unwrap()
            .left
            .iter()
            .any(|x| x.abs() > 0.01)
    };
    assert!((0..points.len()).any(heard), "one is heard");

    // Its own key counts, stops and saves; the other waits.
    d.app.exported(Export::Running(42));
    d.frame(Vec::new());
    assert!(d.shows("42%"));
    assert!(!d.enabled(Text::ExportSound.name()));
    d.app.exported(Export::Ready);
    d.frame(Vec::new());
    assert!(d.enabled(Text::ExportSound.name()));
    d.tap(Text::SaveStems.name());
    assert_eq!(d.app.asks(), Some(Ask::SaveSound));
}
