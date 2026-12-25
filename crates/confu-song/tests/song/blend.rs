//! The first two-source monitoring and performance path.

use confu_assets::{Sample, parse_key};
use confu_engine::{Activity, Engine, Patch};
use confu_modules::{MODULES, deck};
use confu_song::blend::{Player, Slots, compile_blend, join, mixed};
use confu_song::{Cue, Project, SampleRef, compile};

const RATE: u32 = 48_000;
const SOURCE_FRAMES: u32 = 96_000;
const FRAMES: usize = 256;
type Stereo = [[f32; FRAMES]; 2];

fn asset() -> (SampleRef, Sample) {
    take("b0", |i| if i < 10_000 { 0.125 } else { -0.125 })
}

/// A mono take, its digest `byte` over and over.
fn take(byte: &str, at: impl Fn(u32) -> f32) -> (SampleRef, Sample) {
    let mut pcm = b"CFP1".to_vec();
    for word in [RATE, 1, SOURCE_FRAMES] {
        pcm.extend_from_slice(&word.to_le_bytes());
    }
    for i in 0..SOURCE_FRAMES {
        pcm.extend_from_slice(&at(i).to_le_bytes());
    }
    let take = SampleRef {
        hash: byte.repeat(32),
        name: "Take".to_owned(),
        bytes: pcm.len(),
    };
    (take, Sample::from_canonical(&pcm).unwrap())
}

fn render(engine: &mut Engine) -> [Stereo; 3] {
    let mut buses = [[[0.0; FRAMES]; 2]; 3];
    let [[l, r], [cl, cr], [rl, rr]] = &mut buses;
    engine.process_buses([l, r], [cl, cr], [rl, rr]);
    buses
}

/// The frame of its take the deck is at.
fn head(engine: &Engine, deck: u32) -> u32 {
    engine.tracks().of(deck as u16).expect("a deck").head
}

#[test]
fn set_first_blend_preserves_gb1_and_keeps_closed_deck_cue_out_of_capture() {
    let project = Project::factory();
    let cue = Cue::first(&project);
    let (take, sample) = asset();
    let blend = compile_blend(&project, cue, &take).unwrap();
    let patch = Patch::from_json(&blend.patch.to_json(), &MODULES).unwrap();
    let plain = Patch::from_json(&compile(&project, cue).to_json(), &MODULES).unwrap();
    let mut engine = Engine::with_patch(&MODULES, RATE as f32, 128, &patch);
    let mut reference = Engine::with_patch(&MODULES, RATE as f32, 128, &plain);
    assert!(engine.install_sample(parse_key(&take.hash).unwrap(), sample));
    engine.play();
    reference.play();

    let [program, cue, capture] = render(&mut engine);
    assert_eq!(cue, [[0.0; FRAMES]; 2], "PL-1 loads paused");
    assert_eq!(program, render(&mut reference)[0]);
    assert_eq!(capture, program);

    assert!(engine.set_param_by_id(blend.deck as usize, "play", 1.0));
    let [program, cue, capture] = render(&mut engine);
    assert!(
        cue[0].iter().any(|&x| x > 0.1),
        "cue is audible with the fader closed"
    );
    assert_eq!(cue[0], cue[1]);
    assert_eq!(program, render(&mut reference)[0]);
    assert_eq!(capture, program);
    // The play fade ends a little late: the mixer lines the deck up with
    // GB-1's oversampled tracks (B5).
    let [program, cue, _] = render(&mut engine);
    assert!(cue[0][..64].iter().any(|&x| x < 0.125));
    assert_eq!(program, render(&mut reference)[0]);

    assert!(engine.set_param_by_id(blend.mixer as usize, "ch2_fader", 1.0));
    let [program, cue, capture] = render(&mut engine);
    assert_ne!(
        program,
        render(&mut reference)[0],
        "the deck reaches program after fading in"
    );
    assert_eq!(capture, program);
    assert!(cue[0].iter().all(|&x| x == 0.125));
    engine.stop();
    let before = head(&engine, blend.deck);
    assert!(render(&mut engine)[1][0].iter().all(|&x| x == 0.125));
    assert_eq!(
        head(&engine, blend.deck),
        before + FRAMES as u32,
        "GB-1 Stop does not stop PL-1"
    );
}

#[test]
fn set_deck_seek_crossfades_during_play_and_queues_the_latest_position() {
    let project = Project::factory();
    let (take, sample) = asset();
    let blend = compile_blend(&project, Cue::first(&project), &take).unwrap();
    let patch = Patch::from_json(&blend.patch.to_json(), &MODULES).unwrap();
    let mut engine = Engine::with_patch(&MODULES, RATE as f32, 128, &patch);
    let slot = blend.deck as usize;
    assert!(engine.install_sample(parse_key(&take.hash).unwrap(), sample));
    assert!(engine.set_param_by_id(slot, "play", 1.0));
    render(&mut engine);
    render(&mut engine); // the play fade, late by the mixer's alignment (B5)
    assert!(engine.write_data(slot, deck::SEEK, &[20_000.0]));
    let mut hot = [[0.0; 128]; 6];
    let [l, r, cl, cr, rl, rr] = &mut hot;
    engine.process_buses([l, r], [cl, cr], [rl, rr]);
    assert_eq!(cl[0], 0.125);
    assert!(
        cl[127] < 0.1,
        "a crossfade towards the new place is under way"
    );
    assert!(cl.windows(2).all(|pair| (pair[1] - pair[0]).abs() < 0.002));
    assert!(engine.write_data(slot, deck::SEEK, &[30_000.0]));
    assert!(engine.write_data(slot, deck::SEEK, &[1_000.0]));
    let cue = render(&mut engine)[1][0];
    assert!(cue.windows(2).all(|pair| (pair[1] - pair[0]).abs() < 0.002));
    render(&mut engine);
    assert!((1_300..1_512).contains(&head(&engine, blend.deck)));

    let next = compile_blend(&project, Cue::first(&project), &take).unwrap();
    let carry = blend.carry(&next);
    assert!(carry.contains(&(blend.deck, next.deck)));
    let mut other = take;
    other.hash = "e8".repeat(32);
    let different = compile_blend(&project, Cue::first(&project), &other).unwrap();
    assert!(
        !blend
            .carry(&different)
            .contains(&(blend.deck, different.deck))
    );
}

#[test]
fn set_the_deck_sleeps_at_eof_and_wakes_for_a_cue() {
    let project = Project::factory();
    let (take, sample) = asset();
    let blend = compile_blend(&project, Cue::first(&project), &take).unwrap();
    let patch = Patch::from_json(&blend.patch.to_json(), &MODULES).unwrap();
    let mut engine = Engine::with_patch(&MODULES, RATE as f32, 128, &patch);
    let slot = blend.deck as usize;
    assert!(engine.install_sample(parse_key(&take.hash).unwrap(), sample));
    assert!(engine.set_param_by_id(slot, "play", 1.0));
    assert!(engine.write_data(slot, deck::SEEK, &[SOURCE_FRAMES as f32 - 40.0]));
    for _ in 0..4 {
        render(&mut engine);
    }
    assert_eq!(engine.activity(slot), Some(Activity::Asleep));
    assert_eq!(render(&mut engine)[1], [[0.0; FRAMES]; 2]);
    assert!(engine.write_data(slot, deck::SEEK, &[100.0]));
    assert!(render(&mut engine)[1][0].iter().any(|&x| x > 0.05));
    assert_ne!(engine.activity(slot), Some(Activity::Asleep));
}

#[test]
fn studio_blend_monitor_reads_program_and_cue_on_the_capture_clock() {
    let project = Project::factory();
    let cue = Cue::first(&project);
    let (take, _) = asset();
    let mut blend = compile_blend(&project, cue, &take).unwrap();
    blend.patch.cue = Some((blend.mixer, "phones_l", "phones_r"));
    let patch = Patch::from_json(&blend.patch.to_json(), &MODULES).unwrap();
    let engine = || {
        let mut engine = Engine::with_patch(&MODULES, RATE as f32, 128, &patch);
        assert!(engine.install_sample(parse_key(&take.hash).unwrap(), asset().1));
        assert!(engine.set_param_by_id(blend.deck as usize, "play", 1.0));
        assert!(engine.set_param_by_id(blend.mixer as usize, "phones_level", 1.0));
        engine.play();
        engine
    };
    let mut monitor = engine();
    let mut capture = engine();
    let [[mut l, mut r], [mut cl, mut cr]] = [[[0.0; FRAMES]; 2]; 2];
    assert!(monitor.process_with_cue([&mut l, &mut r], [&mut cl, &mut cr]));
    let [program, cue, recording] = render(&mut capture);
    assert_eq!([l, r], program);
    assert_eq!(recording, program);
    assert_eq!([cl, cr], cue);
    assert!(cl.iter().any(|&value| value > 0.1));

    let mut plain = Engine::new(&MODULES, RATE as f32, 128);
    assert!(!plain.process_with_cue([&mut l, &mut r], [&mut cl, &mut cr]));
    assert_eq!([l, r], [[0.0; FRAMES]; 2]);
    assert_eq!([cl, cr], cue);
}

/// Two players on MX-1 beside a silent GB-1, one patch: the second leads, the
/// first keeps its beat, both reach the program, and the split headphones
/// have the first alone on the left and the program on the right.
#[test]
fn studio_set_two_decks_mix_in_sync_and_cue_on_split_phones() {
    // A soft pulse on every beat: 100 beats a minute, and 120.
    const BEATS: [u32; 2] = [28_800, 24_000];
    let pulse = |beat: u32, level: f32| {
        move |i: u32| {
            let off = ((i + beat / 2) % beat) as f32 - (beat / 2) as f32;
            let t = (off / 2_400.0).clamp(-1.0, 1.0);
            level * 0.5 * (1.0 + (t * std::f32::consts::PI).cos())
        }
    };
    let takes = [
        take("a1", pulse(BEATS[0], 0.1)),
        take("a2", pulse(BEATS[1], 0.2)),
    ];
    let project = Project::factory();
    let (mut patch, mixer) = mixed(compile(&project, Cue::first(&project)), Some(0)).unwrap();
    let mut set = Slots {
        mixer,
        decks: [None; 4],
    };
    for (id, (take, _)) in takes.iter().enumerate() {
        let slot = join(&mut patch, mixer, id + 1, take).unwrap();
        set.decks[id + 1] = Some(Player { id: id as u8, slot });
        // A line on every bar of four beats, 960 ticks each.
        let next = f64::from(4 * BEATS[id]);
        let words = vec![960.0, 0.0, 3_840.0, next, 3_840.0];
        patch.modules[slot as usize]
            .data
            .push((deck::GRID as u32, words));
    }
    set.lead(&mut patch, 1);
    patch.cue = Some((mixer, "phones_l", "phones_r"));
    let patch = Patch::from_json(&patch.to_json(), &MODULES).unwrap();
    let mut engine = Engine::with_patch(&MODULES, RATE as f32, 128, &patch);
    let [follower, leader] = [0, 1].map(|id| set.deck(id).unwrap() as usize);
    for (id, value) in [
        ("ch2_cue", 1.0),
        ("phones_level", 1.0),
        ("phones_mono", 1.0),
    ] {
        assert!(engine.set_param_by_id(mixer as usize, id, value));
    }
    assert!(engine.set_param_by_id(leader, "master", 1.0));
    assert!(engine.set_param_by_id(follower, "sync", 1.0));
    for (take, sample) in takes {
        assert!(engine.install_sample(parse_key(&take.hash).unwrap(), sample));
    }
    // The follower comes in off the beat.
    assert!(engine.set_param_by_id(leader, "play", 1.0));
    for _ in 0..13 {
        render(&mut engine);
    }
    assert!(engine.set_param_by_id(follower, "play", 1.0));
    let mut heard: [Vec<f32>; 3] = Default::default();
    for _ in 0..FRAMES {
        let [[program, _], phones, _] = render(&mut engine);
        for (all, bus) in heard.iter_mut().zip([program, phones[0], phones[1]]) {
            all.extend(bus);
        }
    }
    let [program, cue, master] = heard;
    // Half a beat of the leader's each side of its third.
    let from = 36_000 - 13 * FRAMES;
    let window = from..from + 24_000;
    let centre = |of: &dyn Fn(usize) -> f32| {
        let sum = |by: &dyn Fn(usize) -> f64| window.clone().map(by).sum::<f64>();
        let weight = |i: usize| f64::from(of(i));
        sum(&|i| weight(i) * i as f64) / sum(&weight)
    };
    let first = centre(&|i| cue[i]);
    let second = centre(&|i| master[i] - cue[i]);
    assert!((first - second).abs() < 3.0, "{first} and {second}");
    let top = |of: &[f32]| of[window.clone()].iter().copied().fold(0.0, f32::max);
    assert!((top(&cue) - 0.1).abs() < 0.001, "{}", top(&cue));
    assert!((top(&master) - 0.3).abs() < 0.001, "{}", top(&master));
    assert!((top(&program) - 0.3).abs() < 0.001, "{}", top(&program));
}

/// A beat effect repeats at the deck's own tempo, 100, beside a song at
/// another: on the deck's channel, and on the whole set while it leads.
#[test]
fn mx1_rack_an_echo_repeats_at_the_tempo_of_its_deck() {
    const BEAT: usize = 28_800;
    let project = Project::factory();
    for (on, leads) in [(1.0, false), (4.0, true)] {
        let (take, sample) = take("a4", |i| {
            let t = i as f32 - 40_000.0;
            if t.abs() < 1_000.0 {
                0.5 * (t * 0.1).sin() * (-t * t / 80_000.0).exp()
            } else {
                0.0
            }
        });
        let key = parse_key(&take.hash).unwrap();
        let (mut patch, mixer) = mixed(compile(&project, Cue::first(&project)), Some(0)).unwrap();
        let slot = join(&mut patch, mixer, 1, &take).unwrap();
        let mut set = Slots {
            mixer,
            decks: [None; 4],
        };
        set.decks[1] = Some(Player { id: 1, slot });
        if leads {
            set.lead(&mut patch, 1);
        }
        let bar = 4.0 * BEAT as f64;
        let words = vec![960.0, 0.0, 3_840.0, bar, 3_840.0];
        (patch.modules[slot as usize].data).push((deck::GRID as u32, words));
        let patch = Patch::from_json(&patch.to_json(), &MODULES).unwrap();
        let mut engine = Engine::with_patch(&MODULES, RATE as f32, 128, &patch);
        assert!((patch.tempo - 100.0).abs() > 5.0);
        let (mixer, deck) = (mixer as usize, slot as usize);
        for (id, value) in [("bfx_slot", on), ("bfx_on", 1.0), ("bfx_level", 1.0)] {
            assert!(engine.set_param_by_id(mixer, id, value));
        }
        assert!(engine.install_sample(key, sample));
        assert!(engine.set_param_by_id(deck, "play", 1.0));
        let heard: Vec<f32> = (0..90_000 / FRAMES)
            .flat_map(|_| render(&mut engine)[0][0])
            .collect();
        let loudest = |from: usize, to: usize| {
            let energy = |i: usize| heard[i..i + 800].iter().map(|x| x * x).sum::<f32>();
            (from..to)
                .step_by(50)
                .max_by(|&a, &b| energy(a).total_cmp(&energy(b)))
        };
        let knock = loudest(0, 44_000).unwrap();
        let repeat = loudest(knock + 4_000, 80_000).unwrap() - knock;
        assert!(repeat.abs_diff(BEAT) < 300, "{repeat}, led: {leads}");
    }
}

/// The set as it opens is not heard: GB-1 through MX-1 is GB-1 alone, bit for
/// bit, behind the same limiter and as late; and a flat channel gives a
/// player's sound back before that limiter.
#[test]
fn studio_default_set_nulls_at_rest() {
    let project = Project::factory();
    let plain = compile(&project, Cue::first(&project));
    let (take, _) = take("a3", |i| (i as f32 * 0.071).sin() * 0.4);
    let set = |cue: &dyn Fn(u32, u32) -> u32| {
        let (mut patch, mixer) = mixed(plain.clone(), Some(0)).unwrap();
        let deck = join(&mut patch, mixer, 1, &take).unwrap();
        patch.cue = Some((cue(mixer, deck), "l", "r"));
        (patch, deck as usize)
    };
    let start = |patch: &confu_song::Patch| {
        let patch = Patch::from_json(&patch.to_json(), &MODULES).unwrap();
        Engine::with_patch(&MODULES, RATE as f32, 128, &patch)
    };
    let (mut alone, mut through) = (start(&plain), start(&set(&|mixer, _| mixer).0));
    assert_eq!(alone.latency(), through.latency());
    alone.play();
    through.play();
    let mut loudest = 0.0_f32;
    for block in 0..750 {
        let program = render(&mut alone)[0];
        assert_eq!(program, render(&mut through)[0], "block {block}");
        loudest = program
            .iter()
            .flatten()
            .fold(loudest, |a, x| a.max(x.abs()));
    }
    assert!(loudest > 0.1, "the song plays");

    let played = |cue: &dyn Fn(u32, u32) -> u32| {
        let (patch, deck) = set(cue);
        let mut engine = start(&patch);
        let sample = self::take("a3", |i| (i as f32 * 0.071).sin() * 0.4).1;
        assert!(engine.install_sample(parse_key(&take.hash).unwrap(), sample));
        assert!(engine.set_param_by_id(deck, "play", 1.0));
        let blocks = (0..64).flat_map(|_| render(&mut engine)[1][0]);
        blocks.skip_while(|&x| x == 0.0).collect::<Vec<_>>()
    };
    let (own, mixed) = (played(&|_, deck| deck), played(&|mixer, _| mixer));
    assert!(mixed.len() > 60 * FRAMES);
    assert_eq!(
        own[..mixed.len().min(own.len())],
        mixed[..mixed.len().min(own.len())]
    );
}
