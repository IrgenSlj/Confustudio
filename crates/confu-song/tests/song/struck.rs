//! The 16 drums recorded: a sampler kit made on the device.

use std::collections::BTreeMap;

use confu_assets::{Sample, canonical, parse_key};
use confu_engine::{Engine, Patch};
use confu_modules::{MODULES, kit};
use confu_song::{Project, SampleRef, Struck, compile};

const RATE: usize = 48_000;
const HASH: &str = "c1c1c1c1c1c1c1c1c1c1c1c1c1c1c1c1c1c1c1c1c1c1c1c1c1c1c1c1c1c1c1c1";

/// `frames` of `song` from its first beat, with its recording.
fn play(struck: &Struck, song: &Project, recording: Option<Sample>) -> [Vec<f32>; 2] {
    let patch = compile(song, struck.cue()).to_json();
    let patch = Patch::from_json(&patch, &MODULES).unwrap();
    let mut engine = Engine::with_patch(&MODULES, RATE as f32, 512, &patch);
    if let Some(recording) = recording {
        assert!(engine.install_sample(parse_key(HASH).unwrap(), recording));
    }
    let late = engine.latency();
    let mut out = [Vec::new(), Vec::new()];
    engine.play();
    while out[0].len() < late + struck.frames as usize {
        let [mut l, mut r] = [[0.0; 512]; 2];
        engine.process(&mut l, &mut r);
        out[0].extend(l);
        out[1].extend(r);
    }
    out.map(|side| side[late..late + struck.frames as usize].to_vec())
}

fn peak(x: &[f32]) -> f32 {
    x.iter().fold(0.0, |peak, x| peak.max(x.abs()))
}

/// Every kit of ours: each drum of the recording starts on its cut, has rung
/// out by the next, and sounds from its pad as the drum itself does.
#[test]
fn sampler_drums_recorded_sound_as_the_drums_do() {
    for setup in kit::KITS {
        let knobs = (setup.knobs.iter()).map(|&(id, v)| (id.to_owned(), f64::from(v)));
        let struck = Struck::new(&knobs.collect::<BTreeMap<_, _>>()).unwrap();
        assert_eq!(struck.starts.len(), 16);
        let seconds = struck.frames as usize / RATE;
        assert!(seconds < 40, "{}: {seconds} s", setup.name);
        let drums = play(&struck, &struck.song, None);
        let bytes = canonical(RATE as u32, &[&drums[0], &drums[1]]).unwrap();
        let recording = SampleRef {
            hash: HASH.to_owned(),
            name: setup.name.to_owned(),
            bytes: bytes.len(),
        };
        // The same steps, on the sampler. Its pads have the recording's
        // levels made up, so its channel takes them down again.
        let mut song = struck.song.clone();
        let track = song.tracks()[0].seq;
        let load = struck.on_track(&song, track, recording).unwrap();
        load.apply(&mut song).unwrap();
        let sound = song.sounds().values().next().unwrap();
        assert_eq!(sound.name, setup.name);
        let pads: Vec<_> = sound.regions.iter().map(|r| r.pad).collect();
        assert_eq!(pads, (0..16).map(Some).collect::<Vec<_>>());
        let pads = play(
            &struck,
            &song,
            Some(Sample::from_canonical(&bytes).unwrap()),
        );
        let ends = struck.starts.iter().skip(1).chain([&struck.frames]);
        for (pad, (&from, &to)) in struck.starts.iter().zip(ends).enumerate() {
            let what = format!("{}, {}", setup.name, kit::PADS[pad].name);
            let part =
                |out: &[Vec<f32>; 2], side: usize| out[side][from as usize..to as usize].to_vec();
            for side in [0, 1] {
                let (drum, piece) = (part(&drums, side), part(&pads, side));
                let loud = peak(&drum);
                assert!(loud > 0.01, "{what}: silent");
                let left = peak(&drum[drum.len() - 256..]);
                // Six seconds are the most.
                let rest = if drum.len() < 6 * RATE { 0.003 } else { 0.01 };
                assert!(left < rest * loud, "{what}: {left} left of {loud}");
                // The engine strikes on the first frame from the step on, so
                // a piece can start one frame before its drum.
                let off = |late: usize| {
                    let both = drum.iter().zip(&piece[late..]);
                    both.map(|(a, b)| (a - b).abs()).fold(0.0, f32::max)
                };
                let off = off(0).min(off(1));
                assert!(off < 0.001 * loud, "{what}: {off} off at {loud}");
            }
        }
    }
}

/// A drum that rings longer than it is recorded for does not run on into the
/// piece of the next.
#[test]
fn sampler_drums_recorded_keep_to_their_own_pieces() {
    let level = |pad: usize| kit::DESCRIPTOR.params[kit::PADS[pad].level].id;
    for (pad, knob, value) in [
        (0, "deep_decay", 1_500.0),
        (12, "crash_decay", 4_000.0),
        (13, "ride_decay", 3_000.0),
        (13, "ride_decay", 300.0),
    ] {
        // The next drum is mute, so all that its piece holds is this one.
        let knobs = [(knob, value), (level(pad + 1), 0.0)];
        let knobs = knobs.map(|(id, v)| (id.to_owned(), v)).into();
        let struck = Struck::new(&knobs).unwrap();
        let [left, _] = play(&struck, &struck.song, None);
        let at = |pad: usize| struck.starts[pad] as usize;
        let own = peak(&left[at(pad)..at(pad + 1)]);
        let rest = peak(&left[at(pad + 1) + RATE / 50..at(pad + 2)]);
        let what = kit::PADS[pad].name;
        assert!(
            rest < 0.001 * own,
            "{what}, {knob} {value}: {rest} of {own}"
        );
    }
}

/// A knob the drums do not have is refused.
#[test]
fn sampler_drums_recorded_take_only_their_own_knobs() {
    let wrong = [("cutoff".to_owned(), 0.5)].into();
    assert!(Struck::new(&wrong).is_err());
}
