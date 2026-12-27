//! Native file and task renders use the same timeline; patches use engine time.

use std::{fs, path::Path};

use confu_engine::{DEFAULT_MAX_BLOCK, Engine, Patch};
use confu_media::wav::{self, Encoding, Spec};
use confu_render::{interleave, render_engine};
use confu_song::{Block, Chain, Command, Cue, Project, Step, TopologyEdit, compile};

use crate::{
    load::confu,
    support::{Client, at, folder, text, until_done},
};

fn read(dir: &Path, name: &str) -> Vec<f32> {
    wav::read(&fs::read(dir.join(name)).unwrap())
        .unwrap()
        .samples
}

fn equal_samples(a: &[f32], b: &[f32]) {
    assert_eq!(a.len(), b.len());
    assert_eq!(
        a.iter()
            .zip(b)
            .position(|(a, b)| a.to_bits() != b.to_bits()),
        None
    );
}

/// One loop with an opening impulse and a note held across its last step.
fn write_song(dir: &Path) -> f64 {
    let mut project = Project::factory();
    let cue = Cue::first(&project);
    let bass = project.tracks().last().unwrap().clone();
    let block = Block::new(project.fresh_ids().next().unwrap(), "confu.overdrive");
    Command::Topology(TopologyEdit::InsertBlock {
        chain: Chain::Voice(bass.target),
        index: 0,
        block,
    })
    .apply(&mut project)
    .unwrap();
    let mut note = Step::on_note(0.65, 0);
    note.length = Some(2.0);
    let length = project.patterns()[0].sequence(bass.seq).unwrap().length;
    Command::SetStep {
        track: bass.seq,
        pattern: cue.pattern,
        step: length as usize - 1,
        value: Some(note),
    }
    .apply(&mut project)
    .unwrap();
    let duration = cue.seconds(&project);
    fs::write(dir.join("song.json"), project.to_json()).unwrap();

    let mut impulse = vec![0.0; 2048];
    impulse[0] = 0.8;
    let spec = Spec::new(48_000, 1, Encoding::Float32);
    fs::write(
        dir.join("impulse.wav"),
        wav::write(spec, &impulse, &[]).unwrap(),
    )
    .unwrap();
    confu(
        dir,
        &[
            "load",
            "song.json",
            "Kick",
            "impulse.wav",
            "--out",
            "song.confu",
        ],
    )
    .unwrap();
    duration
}

#[test]
fn capture_render_origin_matches_song_jobs_and_retains_the_export_tail() {
    let dir = folder("render-origin");
    let duration = write_song(&dir);
    let mut c = Client::start(&["serve", "--song", "song.confu"], &dir);
    c.ask(r#"{"id":1,"method":"session.hello","params":{"client":"test"}}"#);
    for rate in [44_100, 48_000, 96_000] {
        let rate_arg = rate.to_string();
        let duration_arg = duration.to_string();
        confu(
            &dir,
            &[
                "render",
                "song.confu",
                "--sample-rate",
                &rate_arg,
                "--seconds",
                &duration_arg,
                "--out",
                "direct.wav",
            ],
        )
        .unwrap();
        let reply = c.ask(&format!(
            r#"{{"id":2,"method":"render","params":{{"path":"job.wav","bits":32,"sampleRate":{rate},"seconds":{duration}}}}}"#,
        ));
        let (_, done) = until_done(&mut c, &text(&reply, "result.job"));
        assert_eq!(text(&done, "result.state"), "succeeded");
        let direct = read(&dir, "direct.wav");
        let frames = (duration * f64::from(rate)).round() as usize;
        assert_eq!(direct.len(), 2 * frames);
        equal_samples(&direct, &read(&dir, "job.wav"));
        assert!(
            direct[..256].iter().any(|x| x.abs() > 0.0001),
            "audio on the opening beat"
        );

        confu(
            &dir,
            &[
                "export",
                "song.confu",
                "--sample-rate",
                &rate_arg,
                "--tail",
                "0.125",
                "--bits",
                "32",
                "--out",
                "export.wav",
            ],
        )
        .unwrap();
        let export = read(&dir, "export.wav");
        assert_eq!(
            export.len(),
            2 * (frames + (0.125 * f64::from(rate)).round() as usize)
        );
        equal_samples(&direct, &export[..direct.len()]);
        assert!(
            export[direct.len()..].iter().any(|x| x.abs() > 0.0001),
            "audible release in the export tail"
        );

        let reply = c.ask(&format!(
            r#"{{"id":3,"method":"analyze","params":{{"sampleRate":{rate},"seconds":{duration}}}}}"#,
        ));
        let (_, done) = until_done(&mut c, &text(&reply, "result.job"));
        assert_eq!(
            at(&done, "result.result.frames").as_f64(),
            Some(frames as f64)
        );
        let peak = direct.iter().fold(0.0_f32, |p, x| p.max(x.abs()));
        let peak_db = 20.0 * f64::from(peak).log10();
        let measured = at(&done, "result.result.peakDb").as_f64().unwrap();
        assert!(
            (peak_db - measured).abs() <= 0.05,
            "peak {measured} vs {peak_db}"
        );
    }
    assert!(c.close().1);
    fs::remove_dir_all(dir).unwrap();
}

#[test]
fn capture_render_origin_keeps_raw_patch_latency() {
    let dir = folder("raw-patch");
    let project = Project::factory();
    let json = compile(&project, Cue::first(&project)).to_json();
    fs::write(dir.join("patch.json"), &json).unwrap();
    let patch = Patch::from_json(&json, &confu_modules::MODULES).unwrap();
    let mut engine =
        Engine::with_patch(&confu_modules::MODULES, 48_000.0, DEFAULT_MAX_BLOCK, &patch);
    assert!(engine.latency() > 0);
    engine.reset();
    engine.play();
    let raw = render_engine(&mut engine, 48_000);
    confu(
        &dir,
        &["render", "patch.json", "--seconds", "1", "--out", "raw.wav"],
    )
    .unwrap();
    equal_samples(&read(&dir, "raw.wav"), &interleave(&raw.0, &raw.1));
    fs::remove_dir_all(dir).unwrap();
}
