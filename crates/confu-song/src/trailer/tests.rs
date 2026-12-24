use super::*;
use crate::compile::{Cue, compile};
use confu_engine::{Engine, Patch, status::Playheads};
use confu_modules::MODULES;

/// Its bars in quarter notes: the half bar counts as two.
fn beats(section: usize) -> u32 {
    if section == STOP {
        2
    } else {
        4 * SECTIONS[section].1
    }
}

#[test]
fn the_trailer_reads_back_and_plays_every_section() {
    let project = Project::trailer();
    project.validate().expect("it holds");
    let names: Vec<_> = project.patterns.iter().map(|p| p.name.as_str()).collect();
    assert_eq!(names, SECTIONS.map(|(name, _)| name));
    let song = &project.songs[0];
    let seconds = f64::from((0..SECTIONS.len()).map(beats).sum::<u32>()) * 60.0 / song.tempo;
    assert!((120.0..=180.0).contains(&seconds), "{seconds} s");
    let compiled = compile(&project, Cue::arrangement(&project));
    let patch = Patch::from_json(&compiled.to_json(), &MODULES).unwrap();
    let mut engine = Engine::with_patch(&MODULES, 8_000.0, 128, &patch);
    let (mut l, mut r) = ([0.0; 128], [0.0; 128]);
    let mut heads = Playheads::default();
    engine.play();
    let frames_per_beat = 8_000.0 * 60.0 / song.tempo;
    let mut beat = 0;
    for i in 0..SECTIONS.len() {
        let frame = ((f64::from(beat) + 1.0) * frames_per_beat).round() as u64;
        while engine.frame() < frame {
            engine.process(&mut l, &mut r);
        }
        engine.playheads(&mut heads);
        let heads = heads.as_slice();
        assert_eq!(heads.len(), project.tracks.len());
        assert!(heads.iter().all(|head| usize::from(head.pattern) == i));
        beat += beats(i);
    }
}
