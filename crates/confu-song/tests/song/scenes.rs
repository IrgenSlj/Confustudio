//! The scenes' fader, by what the song's engine plays.

use confu_engine::{Engine, Patch};
use confu_modules::MODULES;
use confu_sdk::FADER_OFF_DB;
use confu_song::{Command, Cue, Project, Slot, compile, morph};

/// Two tracks whose notes share no harmonic, so their powers add.
/// The track, its gain and the pitch it holds.
const TRACKS: [(u32, &str, f32); 2] = [
    (Slot::BASS, "ch2_gain", 0.0),
    (Slot::LEAD, "ch3_gain", 0.58),
];

/// The power, in dB, of both tracks' held notes with the fader at `x`.
fn power(project: &Project, x: f32) -> f64 {
    let mut faded = project.clone();
    for (block, id, value) in morph(project, project.ends(), x) {
        let set = Command::SetParam {
            block,
            id: id.to_owned(),
            value: Some(value.into()),
        };
        set.admit(&mut faded).unwrap();
    }
    let patch = compile(&faded, Cue::first(&faded));
    let loaded = Patch::from_json(&patch.to_json(), &MODULES).unwrap();
    let mut engine = Engine::with_patch(&MODULES, 48_000.0, 128, &loaded);
    for (block, _, pitch) in TRACKS {
        assert!(engine.note(patch.slots[&block] as usize, true, pitch, 0.5));
    }
    let (mut left, mut right) = ([0.0; 128], [0.0; 128]);
    let mut sum = 0.0;
    for block in 0..750 {
        engine.process(&mut left, &mut right);
        // From half a second on, for a second and a half.
        if block >= 188 {
            let both = left.iter().chain(&right);
            sum += both.map(|s| f64::from(*s).powi(2)).sum::<f64>();
        }
    }
    10.0 * (sum / (562.0 * 256.0)).log10()
}

/// The song with each track's level in a scene, or off.
fn locked(levels: [[f64; 2]; 2]) -> Project {
    let mut project = Project::factory();
    for (index, scene) in levels.into_iter().enumerate() {
        for ((_, id, _), value) in TRACKS.into_iter().zip(scene) {
            let lock = Command::LockScene {
                index,
                block: Slot::MIXER,
                id: id.to_owned(),
                value: Some(value),
            };
            lock.admit(&mut project).unwrap();
        }
    }
    project
}

/// Two tracks as loud as each other trade places without a dip.
#[test]
fn perform_scene_level_fade_two_tracks_trade_places_without_a_dip() {
    const OFF: f64 = FADER_OFF_DB as f64;
    let alone = locked([[-18.0, OFF], [OFF, -18.0]]);
    let even = -18.0 + power(&alone, 0.0) - power(&alone, 1.0);
    let song = locked([[-18.0, OFF], [OFF, even]]);
    let ends = [power(&song, 0.0), power(&song, 1.0)];
    assert!((ends[0] - ends[1]).abs() < 0.1, "as loud: {ends:?}");
    for x in [0.1, 0.25, 0.5, 0.75, 0.9] {
        let off = power(&song, x) - ends[0];
        assert!(off.abs() < 0.3, "{off} dB at {x}");
    }
}
