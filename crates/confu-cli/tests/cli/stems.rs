//! Stems (`capture.stems`): one pass gives every channel, group and return
//! in the mix's own time.

use confu_engine::{DEFAULT_MAX_BLOCK, Engine, Patch};
use confu_json::Value;
use confu_modules::MODULES;
use confu_render::Mixdown;
use confu_song::{Block, Chain, Command, Cue, Project, Tap, TopologyEdit, compile};

use crate::load::confu;
use crate::support::{at, folder, text};

const RATE: u32 = 48_000;
const PLAY: usize = 90_000;
const TAIL: usize = 30_000;

type Stereo = [Vec<f32>; 2];

/// The trailer's busiest part with two tracks in a group, and pedals that
/// look ahead on a member, on the group and on the master, so that every
/// kind of place runs late by an amount of its own.
fn song() -> (Project, Patch) {
    let mut song = Project::trailer();
    let tracks = song.tracks()[..2].iter().map(|t| t.seq).collect();
    let strip = song.fresh_ids().next().expect("an id");
    let mut edits = vec![TopologyEdit::GroupTracks {
        tracks,
        strip,
        name: "Drums".into(),
    }];
    Command::Topology(edits.remove(0))
        .apply(&mut song)
        .expect("a group");
    let member = song.topology().voices.iter().find(|v| v.group.is_some());
    let member = Chain::Voice(member.expect("a member").instrument.id);
    for chain in [member, Chain::Group(strip), Chain::Master] {
        let block = Block::new(song.fresh_ids().next().expect("an id"), "confu.overdrive");
        let edit = TopologyEdit::InsertBlock {
            chain,
            index: 0,
            block,
        };
        Command::Topology(edit).apply(&mut song).expect("a pedal");
    }
    let cue = Cue {
        pattern: song.patterns()[10].id,
        ..Cue::first(&song)
    };
    let patch = Patch::from_json(&compile(&song, cue).to_json(), &MODULES).expect("a patch");
    (song, patch)
}

fn points(song: &Project, taps: &[Tap]) -> Vec<confu_sdk::TapPoint> {
    let point = |t: &Tap| t.point(song).unwrap_or_else(|| panic!("{t:?}"));
    taps.iter().map(point).collect()
}

/// The mix and what each tap gave, rendered `chunk` frames at a time.
fn rendered(song: &Project, patch: &Patch, taps: &[Tap], chunk: usize) -> (Stereo, Vec<Stereo>) {
    let mut mix = Mixdown::new(patch, RATE, PLAY, TAIL).listening(&points(song, taps), chunk);
    let mut program = Stereo::default();
    let mut stems = vec![Stereo::default(); taps.len()];
    let (mut left, mut right) = (vec![0.0; chunk], vec![0.0; chunk]);
    loop {
        let n = mix.next(&mut left, &mut right);
        if n == 0 {
            return (program, stems);
        }
        program[0].extend(&left[..n]);
        program[1].extend(&right[..n]);
        for (i, stem) in stems.iter_mut().enumerate() {
            let part = mix.stem(i).expect("a tap");
            for (side, part) in stem.iter_mut().zip(part) {
                side.extend(part);
            }
        }
    }
}

#[test]
fn capture_stems_line_up_with_the_mix_and_add_up_to_it() {
    let (song, patch) = song();
    let listed = song.stems();
    let mut taps: Vec<_> = listed.iter().map(|s| s.tap).collect();
    taps.extend([Tap::Premaster, Tap::Master]);
    let (program, mut stems) = rendered(&song, &patch, &taps, 1024);
    assert_eq!(program[0].len(), PLAY + TAIL);
    for (tap, stem) in taps.iter().zip(&stems) {
        assert!(stem.iter().all(|s| s.len() == PLAY + TAIL), "{tap:?}");
    }
    let again = rendered(&song, &patch, &taps, 700);
    assert!(again == (program.clone(), stems.clone()), "any stretch");

    // Frame 0 of a stem is frame 0 of the mix: the master's tap, taken the
    // same way, is the mix.
    assert!(stems.pop().expect("the master") == program);
    let sum = stems.pop().expect("the premaster");
    for side in 0..2 {
        let peak = sum[side].iter().fold(0.0_f32, |p, x| p.max(x.abs()));
        assert!(peak > 0.1, "it plays");
        let left_over = (0..sum[side].len()).map(|i| {
            let mix = listed.iter().zip(&stems).filter(|(stem, _)| stem.joins());
            let parts: f64 = mix.map(|(_, sound)| f64::from(sound[side][i])).sum();
            (parts - f64::from(sum[side][i])).abs()
        });
        let db = 20.0 * left_over.fold(1e-12, f64::max).log10();
        assert!(db < -120.0, "side {side}: {db:.1} dB left over");
    }
}

/// The stems are what each channel played live.
#[test]
fn capture_stems_are_what_was_played_live() {
    let (song, patch) = song();
    let taps: Vec<_> = song.stems().iter().map(|s| s.tap).collect();
    let (_, stems) = rendered(&song, &patch, &taps, 1024);
    let mut live = Engine::with_patch(&MODULES, RATE as f32, DEFAULT_MAX_BLOCK, &patch);
    live.tap(&points(&song, &taps), PLAY);
    live.play();
    let (mut left, mut right) = ([0.0; 128], [0.0; 128]);
    for _ in 0..PLAY / 128 {
        live.process(&mut left, &mut right);
    }
    for (i, stem) in stems.iter().enumerate() {
        let heard = live.tapped(i).expect("a tap");
        let heard = [heard.left, heard.right].map(|side| &side[heard.late..]);
        for (stem, heard) in stem.iter().zip(heard) {
            assert!(stem[..heard.len()] == *heard, "{:?}", taps[i]);
        }
    }
}

/// The files of an export: the mix is the same as without stems, the stems
/// are as long, and a second export never mixes with the first.
#[test]
fn capture_stems_are_exported_beside_the_mix() {
    let dir = folder("stems");
    let (mut song, _) = song();
    let kick = song.tracks()[0].target;
    let channel = song.topology().voice(kick).expect("a voice").channel;
    let mixer = song.topology().mixer;
    let mute = Command::SetParam {
        block: mixer,
        id: format!("ch{}_mute", channel + 1),
        value: Some(1.0),
    };
    mute.apply(&mut song).expect("a mute");
    // One busy part, not the whole arrangement.
    let mut row = song.songs()[0].rows[0].clone();
    row.pattern = song.patterns()[10].id;
    let short = Command::SetRows {
        song: song.songs()[0].id,
        rows: vec![row],
    };
    short.apply(&mut song).expect("one row");
    std::fs::write(dir.join("song.json"), song.to_json()).unwrap();
    confu(&dir, &["export", "song.json", "--out", "plain.wav"]).unwrap();
    let made = confu(
        &dir,
        &["export", "song.json", "--out", "night.wav", "--stems"],
    )
    .unwrap();
    let read = |name: &str| std::fs::read(dir.join(name)).unwrap();
    assert!(read("plain.wav") == read("night.wav"), "the same mix");

    let made = confu_json::parse(&made).unwrap();
    let frames = at(&made, "frames").as_f64().unwrap() as usize;
    let Value::Array(stems) = at(&made, "stems") else {
        panic!("a list of stems");
    };
    let names: Vec<_> = stems.iter().map(|s| text(s, "path")).collect();
    let quiet = song
        .stems()
        .into_iter()
        .find(|s| s.tap == Tap::Post(channel));
    let quiet = format!("night stems/{}.wav", quiet.expect("a stem").name);
    assert!(!names.contains(&quiet) && !dir.join(&quiet).exists());
    assert!(
        names
            .iter()
            .any(|n| n.contains(" stems/") && n.ends_with("Drums.wav"))
    );
    for name in &names {
        assert_eq!(read(name).len(), read(&names[0]).len(), "{name}");
        assert!(read(name).len() > frames * 8, "float, stereo: {name}");
    }

    let again = confu(
        &dir,
        &["export", "song.json", "--out", "night.wav", "--stems"],
    );
    assert!(again.unwrap_err().contains("is there already"));
    let left: Vec<_> = std::fs::read_dir(&dir).unwrap().collect();
    assert_eq!(left.len(), 4, "nothing half made: {left:?}");
    std::fs::remove_dir_all(dir).unwrap();
}
