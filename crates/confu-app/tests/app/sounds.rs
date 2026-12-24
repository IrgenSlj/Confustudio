//! Tests of a sound loaded on a track.

use super::*;
use confu_app::Ask;
use confu_song::{BlockId, Region, SampleRef};

const WIDE: Vec2 = vec2(1440.0, 900.0);

fn file(name: &str) -> SampleRef {
    SampleRef {
        hash: "ab".repeat(32),
        name: name.into(),
        bytes: 16 + 4 * 48_000,
    }
}

/// A song whose last track is a sampler in focus, its panel open, and that
/// sampler.
fn driver(size: Vec2) -> (Driver, BlockId) {
    let mut project = Project::factory();
    let track = project.tracks().last().unwrap().clone();
    let swap = confu_song::TopologyEdit::ReplaceInstrument {
        block: track.target,
        module: "confu.sampler",
    };
    Command::Topology(swap).apply(&mut project).unwrap();
    let mut d = Driver::with(project, size);
    d.focus_track(&track.name);
    d.tap(Text::InstrumentKey.name());
    d.frame(Vec::new());
    (d, track.target)
}

/// Load sound asks the page for a file; the sampler plays the one it
/// chose, by its name, in one undo step, and the engine is told.
#[test]
fn pattern_e2_a_file_plays_on_the_sampler_that_asked() {
    for size in [WIDE, vec2(390.0, 844.0)] {
        let (mut d, sampler) = driver(size);
        let before = d.app.session().project().clone();
        assert!(d.shows(Text::NoSoundYet.name()));
        d.tap(Text::LoadSound.name());
        assert_eq!(d.app.asks(), Some(Ask::Sound(sampler)));
        d.app.load_sound(file("My\u{7} Break.v2.wav")).unwrap();
        d.frame(Vec::new());
        d.frame(Vec::new());
        assert!(d.shows("My Break.v2") && !d.shows(Text::NoSoundYet.name()));
        let project = d.app.session().project();
        let sound = &project.sounds()[&project.sound_of(sampler).unwrap()];
        assert_eq!(sound.regions, [Region::whole(None, 0)]);
        assert!(
            d.app.patch().unwrap().contains(&"ab".repeat(32)),
            "the engine is told"
        );
        d.key("KeyZ", Modifiers::COMMAND);
        d.idle(50.0);
        assert!(d.app.session().project() == &before, "{size}");
    }
}

/// A file that comes too late is refused with the reason, and changes
/// nothing: its track went, or plays something else by now.
#[test]
fn pattern_e2_a_file_for_a_sampler_that_went_is_refused() {
    let (mut d, block) = driver(WIDE);
    assert!(d.app.load_sound(file("a.wav")).is_err(), "nobody asked");
    d.tap(Text::LoadSound.name());
    let swap = confu_song::TopologyEdit::ReplaceInstrument {
        block,
        module: "confu.synth",
    };
    let mut project = d.app.session().project().clone();
    Command::Topology(swap).apply(&mut project).unwrap();
    d.app.import(project.clone(), false).unwrap();
    let why = d.app.load_sound(file("a.wav")).unwrap_err();
    assert_eq!(why, format!("{}.", Text::SamplerGone.name()));
    assert!(d.app.session().project() == &project);
}
