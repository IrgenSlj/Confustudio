//! The native audition keeps deck cue separate from the recorded program.

use std::{fs, path::Path};

use confu_media::wav::{self, Encoding, Spec};
use confu_song::{Command, Project, Steps};

use crate::{load::confu, support::folder};

const RATE: u32 = 48_000;

fn write_wav(path: &Path, samples: &[f32]) {
    let spec = Spec::new(RATE, 1, Encoding::Float32);
    fs::write(path, wav::write(spec, samples, &[]).unwrap()).unwrap();
}

fn read_wav(path: &Path) -> Vec<f32> {
    let audio = wav::read(&fs::read(path).unwrap()).unwrap();
    assert_eq!(audio.spec, Spec::new(RATE, 2, Encoding::Float32));
    audio.samples
}

#[test]
fn studio_audition_keeps_the_sampled_kick_and_routes_the_deck() {
    let dir = folder("audition");
    let mut project = Project::factory();
    let pattern = project.patterns()[0].id;
    let other_tracks: Vec<_> = project.tracks()[1..].iter().map(|t| t.seq).collect();
    for track in other_tracks {
        Command::SetSteps {
            track,
            pattern,
            steps: Steps::default(),
        }
        .apply(&mut project)
        .unwrap();
    }
    let bar = (f64::from(RATE) * 240.0 / project.songs()[0].tempo).round() as usize;
    fs::write(dir.join("kick.json"), project.to_json()).unwrap();
    let kick: Vec<_> = (0..4096)
        .map(|i| (i as f32 * 0.02).sin() * (-i as f32 / 800.0).exp() * 0.5)
        .collect();
    write_wav(&dir.join("kick.wav"), &kick);
    confu(
        &dir,
        &[
            "load",
            "kick.json",
            "Kick",
            "kick.wav",
            "--out",
            "kick.confu",
        ],
    )
    .unwrap();
    let deck: Vec<_> = (0..bar * 2)
        .map(|i| ((i % 100) as f32 * std::f32::consts::TAU / 100.0).sin() * 0.125)
        .collect();
    write_wav(&dir.join("deck.wav"), &deck);
    write_wav(&dir.join("silent.wav"), &vec![0.0; deck.len()]);

    confu(&dir, &["audition-blend", "deck.wav", "factory"]).unwrap();
    confu(&dir, &["audition-blend", "deck.wav", "blend", "kick.confu"]).unwrap();
    confu(&dir, &["audition-blend", "silent.wav", "dry", "kick.confu"]).unwrap();
    let program = read_wav(&dir.join("blend/program.wav"));
    let dry = read_wav(&dir.join("dry/program.wav"));
    let cue = read_wav(&dir.join("blend/cue.wav"));
    let split = read_wav(&dir.join("blend/split.wav"));
    let peak = |pcm: &[f32]| pcm.iter().fold(0.0_f32, |p, x| p.max(x.abs()));
    assert_eq!(program.len(), bar * 4);
    assert_eq!(
        &program[..bar * 2],
        &dry[..bar * 2],
        "closed fader keeps the deck out"
    );
    assert!(
        peak(&program[..bar * 2]) > 0.05,
        "the only voice is a sampled kick"
    );
    let cue_peak = peak(&cue[bar..bar * 2]);
    assert!(
        (cue_peak - 0.125 * 10_f32.powf(-6.0 / 20.0)).abs() < 0.001,
        "cue peak {cue_peak}"
    );
    for ((split, cue), program) in split
        .chunks_exact(2)
        .zip(cue.chunks_exact(2))
        .zip(program.chunks_exact(2))
    {
        assert_eq!(
            split,
            [(cue[0] + cue[1]) * 0.5, (program[0] + program[1]) * 0.5]
        );
    }
    let difference: Vec<_> = program
        .iter()
        .zip(dry)
        .map(|(heard, dry)| heard - dry)
        .collect();
    assert!(peak(&difference[bar * 2..bar * 2 + 2048]) < 0.01);
    assert!(
        peak(&difference[bar * 4 - 2048..]) > 0.04,
        "the deck fades into the program"
    );

    let packed = fs::read(dir.join("kick.confu")).unwrap();
    let project = confu_legacy::file::open(&packed).unwrap().project;
    fs::write(dir.join("missing.json"), project.to_json()).unwrap();
    let error = confu(
        &dir,
        &["audition-blend", "deck.wav", "missing", "missing.json"],
    )
    .unwrap_err();
    assert!(error.contains("recordings are not in the file"), "{error}");
    assert!(!dir.join("missing").exists());
    fs::remove_dir_all(dir).unwrap();
}
