//! A loop cut into pieces and laid on the steps sounds like the loop.

use std::f32::consts::TAU;

use confu_assets::cuts::{AMOUNT, How, starts};
use confu_assets::{Sample, canonical};
use confu_engine::Patch;
use confu_render::Mixdown;
use confu_song::{Command, Cue, Place, Project, SampleRef, TopologyEdit, TrackKind, compile};

const RATE: u32 = 48_000;
/// A bar at 120 beats a minute.
const FRAMES: usize = 2 * RATE as usize;

/// A bar of low strokes, some off the steps: a frame's shift, which no one
/// hears, hardly shows in them.
fn beat() -> Vec<f32> {
    let mut pcm = vec![0.0; FRAMES];
    let strokes = [0, 13_000, 24_000, 31_400, 48_000, 61_500, 72_000, 79_000];
    for (n, at) in strokes.into_iter().enumerate() {
        let (level, hz) = [(0.7, 90.0), (0.4, 210.0), (0.6, 140.0), (0.5, 180.0)][n % 4];
        for i in 0..6_000 {
            let turn = i as f32 * hz / RATE as f32;
            pcm[at + i] = level * (turn * TAU).sin() * (-(i as f32) / 1_200.0).exp();
        }
    }
    pcm
}

/// The song's first bar.
fn heard(project: &Project, key: [u8; 32], bytes: &[u8]) -> Vec<f32> {
    let cue = Cue::first(project);
    let patch = compile(project, cue).to_json();
    let patch = Patch::from_json(&patch, &confu_modules::MODULES).unwrap();
    let mix = Mixdown::new(&patch, RATE, FRAMES, 0);
    let sample = Sample::from_canonical(bytes).unwrap();
    let mut mix = mix.playing(vec![(key, sample)]).unwrap();
    let (mut left, mut right) = (vec![0.0; FRAMES], vec![0.0; FRAMES]);
    let mut done = 0;
    while done < FRAMES {
        done += mix.next(&mut left[done..], &mut right[done..]);
    }
    left
}

fn power(x: impl Iterator<Item = f32>) -> f64 {
    x.map(|x| f64::from(x) * f64::from(x)).sum()
}

#[test]
fn sampler_steps_a_loop_cut_and_laid_sounds_like_the_loop() {
    let bytes = canonical(RATE, &[&beat()]).unwrap();
    let sample = Sample::from_canonical(&bytes).unwrap();
    let key = [7; 32];
    let file = SampleRef {
        hash: "07".repeat(32),
        name: "Loop".into(),
        bytes: bytes.len(),
    };

    let mut project = Project::factory();
    let track = project.tracks().last().unwrap().seq;
    let others: Vec<_> = project.tracks().iter().map(|t| t.seq).collect();
    for other in others.into_iter().filter(|&t| t != track) {
        let gone = Command::Topology(TopologyEdit::RemoveTrack(other));
        gone.apply(&mut project).unwrap();
    }
    let Cue { song, pattern, .. } = Cue::first(&project);
    let tempo = Command::SetTempo { song, tempo: 120.0 };
    tempo.apply(&mut project).unwrap();

    // Swing would move the pieces off the steps.
    let swing = Command::SetSwing { song, swing: 0.4 };
    swing.apply(&mut project).unwrap();

    let play = |cuts: &[u32]| {
        let mut project = project.clone();
        let cut = project.sampled(track, file.clone(), Place::Cuts(cuts));
        cut.unwrap().apply(&mut project).unwrap();
        assert_eq!(project.tracks()[0].kind, TrackKind::Kit);
        let recording = *project.recordings().keys().next().unwrap();
        let laid = project.lay(song, (track, pattern), (recording, FRAMES as u32), 16);
        laid.unwrap().apply(&mut project).unwrap();
        heard(&project, key, &bytes)
    };
    let whole = play(&[0]);
    let loud = power(whole.iter().copied());
    assert!(loud > 1.0, "{loud}");
    let cuts = starts(&sample, How::Hits(AMOUNT));
    assert!(cuts.len() >= 7, "{cuts:?}");
    let pieces = play(&cuts);
    let off = power(whole.iter().zip(&pieces).map(|(a, b)| a - b));
    let db = 10.0 * (off / loud).log10();
    assert!(db < -30.0, "{db:.1} dB from the loop");
}
