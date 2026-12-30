use std::{fs, path::Path};

use confu_json::Value;
use confu_media::wav;
use confu_song::{Command, Cue, PatternId, Project, Row, Steps};

use crate::support::{Client, at, folder, text, until_done};

fn job(c: &mut Client, method: &str, params: &str) -> Value {
    let reply = c.ask(&format!(
        r#"{{"id":1,"method":"{method}","params":{params}}}"#
    ));
    let (_, done) = until_done(c, &text(&reply, "result.job"));
    assert_eq!(text(&done, "result.state"), "succeeded", "{done}");
    at(&done, "result.result").clone()
}

fn fixture(dir: &Path) {
    let mut project = Project::legacy_factory();
    let cue = Cue::first(&project);
    let blank = PatternId(1);
    for edit in [
        Command::SetTempo {
            song: cue.song,
            tempo: 120.0,
        },
        Command::AddPattern {
            pattern: blank,
            name: "Rest".into(),
            copy: None,
            at: 1,
        },
        Command::SetRows {
            song: cue.song,
            rows: vec![Row::new(cue.pattern, 1), Row::new(blank, 2)],
        },
    ] {
        edit.apply(&mut project).unwrap();
    }
    fs::write(dir.join("song.json"), project.to_json()).unwrap();
}

fn peak_of_window(path: &Path, start: usize, frames: usize) -> f64 {
    let wav = wav::read(&fs::read(path).unwrap()).unwrap();
    let peak = wav.samples[2 * start..2 * (start + frames)]
        .iter()
        .fold(0.0_f32, |p, x| p.max(x.abs()));
    20.0 * f64::from(peak.max(1e-10)).log10()
}

#[test]
fn capture_analysis_matches_the_arranged_export_and_aligned_return() {
    let dir = folder("analysis-window");
    fixture(&dir);
    let mut c = Client::start(&["serve", "--song", "song.json"], &dir);
    c.ask(r#"{"id":0,"method":"session.hello","params":{"client":"test"}}"#);
    let bounce = job(
        &mut c,
        "export",
        r#"{"path":"arrangement.wav","bits":32,"tail":1,"stems":true}"#,
    );
    let analysis = job(
        &mut c,
        "analyze",
        r#"{"mode":"arrangement","startFrame":96000,"frames":24000,"tail":1}"#,
    );
    for (field, expected) in [
        ("revision", 0),
        ("startFrame", 96_000),
        ("frames", 24_000),
        ("playInFrames", 96_000),
        ("tailFrames", 48_000),
    ] {
        assert_eq!(at(&analysis, field).as_f64(), Some(f64::from(expected)));
    }
    assert_eq!(text(&analysis, "mode"), "arrangement");
    assert_eq!(text(&analysis, "tap"), "master");
    let peak = peak_of_window(&dir.join("arrangement.wav"), 96_000, 24_000);
    assert!(peak > -65.0, "effect state from the first row is audible");
    let measured = at(&analysis, "peakDb").as_f64().unwrap();
    assert!((peak - measured).abs() <= 0.05, "{peak} vs {measured}");
    let Value::Array(sources) = at(&analysis, "sources") else {
        panic!("{analysis}")
    };
    assert!(
        sources.iter().any(|source| {
            text(source, "tap") == "post" && at(source, "tracks").as_array().unwrap().len() > 1
        }),
        "shared drum channel is one source"
    );
    let stems = at(&bounce, "stems").as_array().unwrap();
    let heard_return = sources
        .iter()
        .filter(|s| text(s, "tap") == "return")
        .any(|source| {
            let name = text(source, "name");
            let stem = stems
                .iter()
                .map(|s| text(s, "path"))
                .find(|path| path.ends_with(&format!("/{name}.wav")));
            stem.is_some_and(|stem| {
                let file = wav::read(&fs::read(dir.join(&stem)).unwrap()).unwrap();
                assert_eq!(file.place, Some(0), "it starts with the song");
                let peak = peak_of_window(&dir.join(stem), 96_000, 24_000);
                let measured = at(source, "peakDb").as_f64().unwrap();
                assert!(
                    (peak - measured).abs() <= 0.05,
                    "{name}: {peak} vs {measured}"
                );
                peak > -65.0
            })
        });
    assert!(heard_return, "an aligned return carries the ring-out");
    assert!(c.close().1);
    fs::remove_dir_all(dir).unwrap();
}

#[test]
fn capture_analysis_distinguishes_short_audio_silence_and_loudness() {
    let dir = folder("analysis-validity");
    let mut c = Client::start(&["serve"], &dir);
    c.ask(r#"{"id":0,"method":"session.hello","params":{"client":"test"}}"#);
    let hit = job(&mut c, "analyze", r#"{"seconds":0.25}"#);
    assert!(at(&hit, "peakDb").as_f64().unwrap() > -40.0);
    assert_eq!(at(&hit, "integratedLufs"), &Value::Null);
    assert_eq!(
        text(&hit, "loudnessStatus.integratedLufs"),
        "insufficient_window"
    );
    let long = job(&mut c, "analyze", r#"{"seconds":3}"#);
    assert!(at(&long, "integratedLufs").as_f64().is_some());
    assert!(at(&long, "maxShortTermLufs").as_f64().is_some());
    assert_eq!(text(&long, "loudnessStatus.integratedLufs"), "measured");
    assert!(c.close().1);

    let mut project = Project::factory();
    let cue = Cue::first(&project);
    let tracks: Vec<_> = project.tracks().iter().map(|t| t.seq).collect();
    for track in tracks {
        Command::SetSteps {
            track,
            pattern: cue.pattern,
            steps: Steps::default(),
        }
        .apply(&mut project)
        .unwrap();
    }
    fs::write(dir.join("silence.json"), project.to_json()).unwrap();
    let mut c = Client::start(&["serve", "--song", "silence.json"], &dir);
    c.ask(r#"{"id":0,"method":"session.hello","params":{"client":"test"}}"#);
    let silent = job(&mut c, "analyze", r#"{"seconds":1}"#);
    assert_eq!(text(&silent, "loudnessStatus.integratedLufs"), "silence");
    assert_eq!(at(&silent, "integratedLufs"), &Value::Null);
    assert!(c.close().1);
    fs::remove_dir_all(dir).unwrap();
}
