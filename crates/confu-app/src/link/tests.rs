//! The performance's place over the song, through the wire a host uses.

use std::collections::BTreeMap;

use confu_engine::{Engine, protocol};
use confu_song::{Command, Cue, Project, Slot, compile, morph};

use super::*;

const RATE: f32 = 48_000.0;

/// The bass's cutoff locked at 300 Hz on its steps, when `stepped`; the
/// scene on `locked` holds it at 4 kHz, the other one nothing.
fn song(stepped: bool, locked: usize) -> Project {
    let mut project = Project::factory();
    if stepped {
        let track = (project.tracks().iter()).find(|t| t.target == Slot::BASS);
        let track = track.expect("the bass").seq;
        let pattern = Cue::first(&project).pattern;
        let sequence = project.sequence(track, pattern).expect("its steps");
        let steps = sequence.steps.clone();
        for (step, value) in steps.iter().enumerate() {
            let Some(mut value) = value.clone() else {
                continue;
            };
            value.locks = vec![("cutoff".to_owned(), 300.0)];
            let set = Command::SetStep {
                track,
                pattern,
                step,
                value: Some(value),
            };
            set.admit(&mut project).unwrap();
        }
    }
    let lock = Command::LockScene {
        index: locked,
        block: Slot::BASS,
        id: "cutoff".to_owned(),
        value: Some(4_000.0),
    };
    lock.admit(&mut project).unwrap();
    project
}

/// Two bars of `project` with the fader at `x`, or with no fader.
fn heard(project: &Project, x: Option<f32>) -> Vec<f32> {
    let (mut link, mut out) = (Link::default(), Outbox::default());
    link.sync(compile(project, Cue::first(project)), &mut out);
    let values = x.map_or(Vec::new(), |x| morph(project, project.ends(), x));
    let params: BTreeMap<_, _> = (values.into_iter())
        .map(|(block, id, value)| ((block, id), value))
        .collect();
    let live = Performance {
        params,
        ..Performance::default()
    };
    link.perform(live, &mut out);
    out.records(|e| {
        e.play();
    });
    let mut engine: Option<Engine> = None;
    for message in out.take() {
        match message {
            Message::Load(text) => {
                let patch = confu_engine::Patch::from_json(&text, &confu_modules::MODULES);
                let patch = patch.expect("a patch");
                engine = Some(Engine::with_patch(
                    &confu_modules::MODULES,
                    RATE,
                    128,
                    &patch,
                ));
            }
            Message::Records(bytes) => {
                let engine = engine.as_mut().expect("a load first");
                assert!(protocol::apply(engine, &bytes).is_ok());
            }
        }
    }
    let mut engine = engine.expect("a load");
    let mut left = vec![0.0; 4 * 48_000 / 128 * 128];
    let mut right = [0.0; 128];
    for block in left.chunks_mut(128) {
        engine.process(block, &mut right);
    }
    left
}

#[test]
fn perform_scene_locks_beat_step_locks_off_the_ends_only() {
    for (locked, end) in [(1, 0.0), (0, 1.0)] {
        let (stepped, plain) = (song(true, locked), song(false, locked));
        let written = heard(&stepped, None);
        assert!(written != heard(&plain, None), "the steps' locks sound");
        assert!(heard(&stepped, Some(end)) == written, "at {end}");
        let fading = heard(&stepped, Some(0.5));
        assert!(fading != written);
        assert!(fading == heard(&plain, Some(0.5)), "from {end}");
        // A scene's own end is the scene.
        let far = heard(&stepped, Some(1.0 - end));
        assert!(far == heard(&plain, Some(1.0 - end)));
    }
}
