//! A new pedal that distorts plays about as loud as the sound without it.

use confu_dsp::loudness::Meter;
use confu_engine::{Engine, Patch};
use confu_modules::MODULES;
use confu_song::{Block, Chain, Command, Cue, Project, Tap, TopologyEdit, add_pedal, compile};

const RATE: usize = 48_000;
const LENGTH: usize = 4 * RATE;

/// How loud each channel is in the Trailer's busiest pattern, before its
/// fader.
fn loud(song: &Project) -> Vec<f64> {
    let cue = Cue {
        pattern: song.patterns()[10].id,
        ..Cue::first(song)
    };
    let patch = Patch::from_json(&compile(song, cue).to_json(), &MODULES).unwrap();
    let mut engine = Engine::with_patch(&MODULES, RATE as f32, 128, &patch);
    let taps = (song.topology().voices.iter()).map(|v| Tap::Pre(v.channel).point(song).unwrap());
    let taps: Vec<_> = taps.collect();
    engine.tap(&taps, LENGTH);
    engine.play();
    let [mut l, mut r] = [[0.0; 128]; 2];
    for _ in 0..LENGTH / 128 {
        engine.process(&mut l, &mut r);
    }
    let heard = |i| {
        let tap = engine.tapped(i).unwrap();
        let mut meter = Meter::new(RATE as f64);
        meter.process(tap.left, tap.right);
        meter.integrated()
    };
    (0..taps.len()).map(heard).collect()
}

#[test]
fn a_new_distortion_is_about_as_loud_as_the_sound_without_it() {
    let mut clean = Project::trailer();
    let voices = clean.topology().voices.clone();
    for pedal in voices.iter().flat_map(|v| &v.effects) {
        let gone = TopologyEdit::RemoveBlock(pedal.id);
        Command::Topology(gone).apply(&mut clean).unwrap();
    }
    let was = loud(&clean);
    for module in ["confu.overdrive", "confu.distortion", "confu.fuzz"] {
        let mut song = clean.clone();
        for voice in &voices {
            let pedal = Block::new(song.fresh_ids().next().unwrap(), module);
            let chain = Chain::Voice(voice.instrument.id);
            add_pedal(chain, 0, pedal).apply(&mut song).unwrap();
        }
        let mut more: Vec<f64> = loud(&song).iter().zip(&was).map(|(n, w)| n - w).collect();
        more.sort_by(f64::total_cmp);
        let middle = more[more.len() / 2];
        assert!(middle.abs() < 3.0, "{module}: {middle:+.1} dB, {more:.1?}");
    }
}
