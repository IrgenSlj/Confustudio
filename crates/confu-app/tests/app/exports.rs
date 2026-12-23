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
    let row = |bars| Row {
        pattern: PatternId(0),
        bars,
        signature: None,
    };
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
    let rows = vec![
        Row {
            pattern: PatternId(0),
            bars: 64,
            signature: None,
        };
        15
    ];
    for command in [
        Command::SetTempo { song, tempo: 60.0 },
        Command::SetRows { song, rows },
    ] {
        command.apply(&mut project).expect("the edit is good");
    }
    let mut d = Driver::with(project, vec2(1440.0, 900.0));
    d.tap(Text::ShowProject.name());
    d.tap(Text::ExportSound.name());
    assert_eq!(d.app.asks(), None);
    assert_eq!(d.said().as_deref(), Some(Text::SongTooLong.name()));
}
