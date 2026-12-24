//! Auto chop against beats whose every hit is known: ours, rendered.

use std::fmt::Write;

use confu_assets::cuts;
use confu_engine::Patch;
use confu_render::Mixdown;

const RATE: u32 = 48_000;
/// How far a cut may be from its hit, in milliseconds.
const NEAR_MS: usize = 5;
const TEMPOS: [u32; 3] = [90, 122, 174];

const KICK: u32 = 0;
const SNARE: u32 = 1;
const HAT: u32 = 2;
const OPEN: u32 = 3;
const CLAP: u32 = 4;

/// (drum, its steps and how hard each is hit).
type Beat = &'static [(u32, &'static [(u32, f32)])];

const BEATS: &[(&str, Beat)] = &[
    (
        "four to the floor",
        &[
            (KICK, &[(0, 1.0), (4, 1.0), (8, 1.0), (12, 1.0)]),
            (CLAP, &[(4, 0.9), (12, 0.9)]),
            (OPEN, &[(2, 0.7), (6, 0.7), (10, 0.7), (14, 0.7)]),
        ],
    ),
    (
        "a break",
        &[
            (KICK, &[(0, 1.0), (2, 0.8), (10, 0.9), (11, 0.7)]),
            (SNARE, &[(4, 1.0), (7, 0.4), (9, 0.4), (12, 1.0), (15, 0.5)]),
            (
                HAT,
                &[(0, 0.7), (2, 0.7), (4, 0.7), (6, 0.7), (8, 0.7), (14, 0.7)],
            ),
        ],
    ),
    (
        "sixteenths",
        &[
            (KICK, &[(0, 1.0), (6, 0.9), (10, 0.9)]),
            (SNARE, &[(4, 1.0), (12, 1.0)]),
            (
                HAT,
                &[
                    (0, 0.8),
                    (1, 0.5),
                    (2, 0.8),
                    (3, 0.5),
                    (4, 0.8),
                    (5, 0.5),
                    (6, 0.8),
                    (7, 0.5),
                    (8, 0.8),
                    (9, 0.5),
                    (10, 0.8),
                    (11, 0.5),
                    (12, 0.8),
                    (13, 0.5),
                    (14, 0.8),
                    (15, 0.5),
                ],
            ),
        ],
    ),
];

/// The bass's steps, all of them on a hit of every beat or between two.
const BASS: &[(u32, f32)] = &[
    (0, -1.25),
    (3, -1.25),
    (6, -0.25),
    (8, -1.0),
    (11, -1.4),
    (14, -1.7),
];

/// `beat` as a patch, with a bass under it.
fn patch(beat: Beat, tempo: u32, bass: bool) -> String {
    let mut modules = String::new();
    let mut cables = String::new();
    let mut notes = |slot: usize, data: String, to: usize| {
        let data = data.trim_end_matches(',');
        write!(
            modules,
            r#"{{"slot":{slot},"type":"confu.seq","params":{{"swing":0}},"data":[{data}]}},"#
        )
        .unwrap();
        write!(
            cables,
            r#"{{"from":[{slot},"events"],"to":[{to},"events"]}},"#
        )
        .unwrap();
    };
    for (i, (drum, steps)) in beat.iter().enumerate() {
        let pitch = f64::from(*drum) / 12.0;
        let data = steps
            .iter()
            .map(|(at, hard)| format!("[{at},{pitch},{hard},1,0,0.5],"))
            .collect();
        notes(i, data, 5);
    }
    if bass {
        let data = BASS
            .iter()
            .map(|(at, pitch)| format!("[{at},{pitch},0.8,1,0,0.6],"))
            .collect();
        notes(3, data, 6);
    }
    format!(
        r#"{{"tempo":{tempo},"output":[11,"l","r"],"modules":[{modules}
        {{"slot":5,"type":"confu.drums"}},
        {{"slot":6,"type":"confu.synth","params":{{"waveform":0,"cutoff":260,"resonance":0.45,"env_amount":3.5,"filter_decay":180,"attack":1,"decay":250,"sustain":0.4,"release":80,"level":1.0}}}},
        {{"slot":8,"type":"confu.mixer"}},{{"slot":11,"type":"confu.master"}}],
        "cables":[{cables}
        {{"from":[5,"out"],"to":[8,"ch1"]}},{{"from":[6,"out"],"to":[8,"ch2"]}},
        {{"from":[8,"l"],"to":[11,"l"]}},{{"from":[8,"r"],"to":[11,"r"]}}]}}"#
    )
}

/// Two bars, both sides in one.
fn render(text: &str, tempo: u32, rate: u32) -> Vec<f32> {
    let patch = Patch::from_json(text, &confu_modules::MODULES).unwrap();
    let frames = (f64::from(rate) * 60.0 / f64::from(tempo) * 8.0) as usize;
    let mut mix = Mixdown::new(&patch, rate, frames, 0);
    let (mut left, mut right) = (vec![0.0; frames], vec![0.0; frames]);
    let mut at = 0;
    while at < frames {
        at += mix.next(&mut left[at..], &mut right[at..]);
    }
    left.iter()
        .zip(&right)
        .map(|(l, r)| (l + r) / 2.0)
        .collect()
}

/// Where the steps that sound begin, over the two bars.
fn planned(steps: impl Iterator<Item = u32>, tempo: u32, rate: u32) -> Vec<usize> {
    let mut steps: Vec<u32> = steps.flat_map(|s| [s, s + 16]).collect();
    steps.sort_unstable();
    steps.dedup();
    let step = f64::from(rate) * 15.0 / f64::from(tempo);
    steps
        .iter()
        .map(|&s| (f64::from(s) * step) as usize)
        .collect()
}

/// How far the nearest of `list` is from `at`.
fn nearest(list: &[usize], at: usize) -> usize {
    (list.iter().map(|x| x.abs_diff(at)).min()).unwrap_or(usize::MAX)
}

/// Those of `these` that are more than `near` frames from all of `those`.
fn far(these: &[usize], those: &[usize], near: usize) -> Vec<usize> {
    let away = |&at: &usize| nearest(those, at) > near;
    these.iter().copied().filter(away).collect()
}

/// Chops every beat, dry and with a bass, at `rate` after `recorded` has
/// had its way with it, and tells what was wrong.
fn chop_all(rate: u32, recorded: impl Fn(&mut [f32])) -> String {
    let mut wrong = String::new();
    let mut furthest = 0;
    let ms = |at: &[usize]| {
        at.iter()
            .map(|a| a * 1000 / rate as usize)
            .collect::<Vec<_>>()
    };
    for &(name, beat) in BEATS {
        for (tempo, bass) in TEMPOS.iter().flat_map(|&t| [(t, false), (t, true)]) {
            let mut pcm = render(&patch(beat, tempo, bass), tempo, rate);
            recorded(&mut pcm);
            let drums = beat.iter().flat_map(|(_, steps)| steps.iter().map(|s| s.0));
            let hits = planned(drums, tempo, rate);
            let found = cuts::hits(&pcm, rate, cuts::AMOUNT);
            let near = rate as usize * NEAR_MS / 1000;
            let missed = far(&hits, &found, near);
            let mut invented = far(&found, &hits, near);
            if bass {
                // A bass note of its own is a start too, and a slower one.
                let line = planned(BASS.iter().map(|b| b.0), tempo, rate);
                invented = far(&invented, &line, 4 * near);
            }
            furthest = furthest.max(hits.iter().map(|&h| nearest(&found, h)).max().unwrap());
            if !missed.is_empty() || !invented.is_empty() {
                let (missed, invented) = (ms(&missed), ms(&invented));
                writeln!(
                    wrong,
                    "{name}, {tempo}, bass {bass}: missed {missed:?}, invented {invented:?} ms"
                )
                .unwrap();
            }
        }
    }
    eprintln!(
        "at {rate}: at most {:.1} ms off",
        furthest as f64 * 1000.0 / f64::from(rate)
    );
    wrong
}

#[test]
fn auto_chop_finds_every_hit_of_our_beats_and_invents_none() {
    let wrong = chop_all(RATE, |_| ());
    assert!(wrong.is_empty(), "\n{wrong}");
}

/// As a take would be: another rate, a level of its own, hiss 50 dB under
/// the peak.
#[test]
fn auto_chop_finds_them_in_a_quiet_hissing_take() {
    let wrong = chop_all(44_100, |pcm| {
        let mut x = 0x2545_f491_u32;
        for s in pcm {
            x ^= x << 13;
            x ^= x >> 17;
            x ^= x << 5;
            *s = *s * 0.1 + 0.000_3 * (x as f32 / 2_147_483_648.0 - 1.0);
        }
    });
    assert!(wrong.is_empty(), "\n{wrong}");
}
