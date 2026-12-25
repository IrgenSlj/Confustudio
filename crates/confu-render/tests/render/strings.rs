//! What `confu.strings` promises, measured on its sound.

use confu_render::spectrum::{mean_power, power_spectrum};
use confu_sdk::{
    Event, EventKind, EventQueue, Expr, NoteId, PrepareContext, ProcessContext, Transport,
};

const RATE: f32 = 48_000.0;
const BLOCK: usize = 96;

/// One player with a still hand, where a test asks for nothing else.
const PLAIN: [(&str, f32); 2] = [("vibrato", 0.0), ("drift", 0.0)];

/// A note's start or end, or its expression, `at` seconds in.
type Score<'a> = &'a [(f32, EventKind)];

fn on(note: f32, velocity: f32) -> EventKind {
    let pitch = (note - 60.0) / 12.0;
    EventKind::NoteOn {
        id: NoteId::live(pitch),
        pitch,
        velocity,
    }
}

fn off(note: f32) -> EventKind {
    let pitch = (note - 60.0) / 12.0;
    EventKind::NoteOff {
        id: NoteId::live(pitch),
        pitch,
    }
}

/// Plays `score` for `seconds`: left and right.
fn play(params: &[(&str, f32)], score: Score, seconds: f32) -> [Vec<f32>; 2] {
    let mut strings = confu_modules::create("confu.strings").unwrap();
    let d = strings.descriptor();
    let mut values: Vec<f32> = d.params.iter().map(|p| p.default).collect();
    for (id, value) in PLAIN.iter().chain(params) {
        values[d.param_index(id).unwrap()] = *value;
    }
    strings.prepare(&PrepareContext {
        sample_rate: RATE,
        max_block: BLOCK,
    });
    strings.reset(&values);
    let mut out = [Vec::new(), Vec::new()];
    let mut events_out = EventQueue::new();
    for start in (0..(seconds * RATE) as usize).step_by(BLOCK) {
        let events: Vec<Event> = (score.iter())
            .map(|&(at, kind)| ((at * RATE) as usize, kind))
            .filter(|(at, _)| (start..start + BLOCK).contains(at))
            .map(|(at, kind)| Event::new((at - start) as u32, kind))
            .collect();
        let (mut left, mut right) = ([0.0; BLOCK], [0.0; BLOCK]);
        strings.process(&mut ProcessContext {
            frames: BLOCK,
            params: &values,
            events: &events,
            events_out: &mut events_out,
            transport: &Transport::default(),
            connected_inputs: 0,
            inputs: &[],
            outputs: &mut [&mut left, &mut right],
        });
        out[0].extend(left);
        out[1].extend(right);
    }
    out
}

/// The seconds `from..to` of `x`.
fn part(x: &[f32], from: f32, to: f32) -> &[f32] {
    &x[(from * RATE) as usize..(to * RATE) as usize]
}

fn db(x: &[f32]) -> f64 {
    10.0 * (mean_power(x) + 1e-20).log10()
}

/// How far `x` is from `note` in cents, within a tone and a half: the lag at
/// which it repeats best.
fn cents(x: &[f32], note: f32) -> f32 {
    let period = RATE / (440.0 * ((note - 69.0) / 12.0).exp2());
    let like = |lag: usize| -> f64 {
        let pairs = || {
            x.iter()
                .zip(&x[lag..])
                .map(|(a, b)| (f64::from(*a), f64::from(*b)))
        };
        let both: f64 = pairs().map(|(a, b)| a * b).sum();
        both / (pairs().map(|(a, _)| a * a).sum::<f64>() * pairs().map(|(_, b)| b * b).sum::<f64>())
            .sqrt()
    };
    // Several periods at once make a high note's lag long enough.
    let rounds = (400.0 / period).ceil();
    let near = |c: f32| (rounds * period * (c / 1200.0).exp2()) as usize;
    let best = (near(-300.0 / rounds.min(3.0))..=near(300.0 / rounds.min(3.0)))
        .max_by(|&a, &b| like(a).total_cmp(&like(b)))
        .unwrap();
    let (a, b, c) = (like(best - 1), like(best), like(best + 1));
    let top = best as f64 + 0.5 * (a - c) / (a - 2.0 * b + c);
    -1200.0 * (top as f32 / (rounds * period)).log2()
}

/// The middle of the sound's power, in Hz: how bright it is.
fn bright(x: &[f32]) -> f64 {
    let power = power_spectrum(&x[..16_384]);
    let hz = |k: usize| k as f64 * f64::from(RATE) / 16_384.0;
    let sum: f64 = power.iter().sum();
    power
        .iter()
        .enumerate()
        .map(|(k, p)| p * hz(k))
        .sum::<f64>()
        / sum
}

/// The notes each instrument is played in, from its lowest string up.
const RANGES: [(&str, [u8; 5]); 4] = [
    ("violin", [55, 62, 69, 76, 88]),
    ("viola", [48, 55, 62, 69, 81]),
    ("cello", [36, 43, 50, 57, 72]),
    ("bass", [28, 33, 38, 43, 60]),
];

#[test]
fn strings_every_instrument_holds_its_notes_in_tune_soft_and_loud() {
    for (i, (name, notes)) in RANGES.iter().enumerate() {
        for note in notes.map(f32::from) {
            let loudness = [0.1, 0.5, 1.0].map(|velocity| {
                let score = [(0.0, on(note, velocity))];
                let [x, _] = play(&[("instrument", i as f32)], &score, 3.0);
                let off = cents(part(&x, 0.6, 1.0), note);
                assert!(off.abs() < 10.0, "{name} {note} at {velocity}: {off} cents");
                let (early, late) = (db(part(&x, 0.6, 1.1)), db(part(&x, 2.4, 2.9)));
                assert!(
                    (early - late).abs() < 3.5,
                    "{name} {note}: {early} to {late} dB"
                );
                let soon = db(part(&x, 0.03, 0.08));
                assert!(
                    soon > late - 9.0,
                    "{name} {note}: {soon} of {late} dB after 50 ms"
                );
                late
            });
            assert!(
                loudness[1] > loudness[0] + 5.0 && loudness[2] > loudness[1] + 3.0,
                "{name} {note}: {loudness:?} dB"
            );
        }
    }
}

#[test]
fn strings_a_released_note_rings_out_and_a_plucked_one_dies_by_itself() {
    let score = [(0.0, on(62.0, 0.8)), (1.0, off(62.0))];
    let levels = [100.0, 1_500.0].map(|release| {
        let [x, _] = play(&[("release", release)], &score, 2.0);
        db(part(&x, 1.15, 1.25)) - db(part(&x, 0.8, 1.0))
    });
    assert!(
        levels[0] < levels[1] - 20.0,
        "{levels:?} dB after the release"
    );

    let [plucked, _] = play(&[("stroke", 1.0)], &score[..1], 1.5);
    let [bowed, _] = play(&[], &score[..1], 1.5);
    let falls = |x: &[f32]| db(part(x, 0.02, 0.1)) - db(part(x, 0.9, 1.0));
    assert!(falls(&plucked) > 25.0, "{} dB", falls(&plucked));
    assert!(falls(&bowed) < 0.0, "{} dB", falls(&bowed));
    let off = cents(part(&plucked, 0.05, 0.4), 62.0);
    assert!(off.abs() < 5.0, "plucked {off} cents");
}

#[test]
fn strings_vibrato_sets_in_after_the_note() {
    let [x, _] = play(&[("vibrato", 1.0)], &[(0.0, on(69.0, 0.7))], 1.6);
    // Thirty windows a second see each turn of a hand at 5.7 Hz.
    let sway = |from: f32, to: f32| {
        let windows = ((to - from) * 30.0) as usize;
        let seen = (0..windows).map(|k| {
            let at = from + k as f32 / 30.0;
            cents(part(&x, at, at + 0.04), 69.0)
        });
        seen.fold([f32::MAX, f32::MIN], |[lo, hi], c| [lo.min(c), hi.max(c)])
    };
    let [low, high] = sway(0.6, 1.5);
    assert!(high > 20.0 && low < -20.0, "{low} to {high} cents");
    let [low, high] = sway(0.05, 0.15);
    assert!(high - low < 15.0, "{low} to {high} cents at the start");
}

#[test]
fn strings_glide_joins_held_notes_and_leaves_chords_alone() {
    let glide = [("glide", 300.0)];
    let early = |score: Score, note: f32| {
        let [x, _] = play(&glide, score, 1.5);
        cents(part(&x, 0.53, 0.57), note)
    };
    // From the held note a tone below, and from none.
    let slid = [
        (0.0, on(67.0, 0.7)),
        (0.5, on(69.0, 0.7)),
        (0.501, off(67.0)),
    ];
    assert!(early(&slid, 68.0).abs() < 100.0 && early(&slid, 69.0) < -60.0);
    let apart = [(0.0, on(67.0, 0.7)), (0.4, off(67.0)), (0.5, on(69.0, 0.7))];
    let off_note = early(&apart, 69.0);
    assert!(off_note.abs() < 15.0, "{off_note} cents");
    // A chord's notes start together: the same as without a glide.
    let chord = [(0.0, on(60.0, 0.7)), (0.0, on(67.0, 0.7))];
    assert!(play(&glide, &chord, 0.5) == play(&[], &chord, 0.5));
}

#[test]
fn strings_bow_pressure_and_place_brighten_the_tone() {
    let tone = |id: &str| {
        [0.0, 1.0].map(|v| {
            let [x, _] = play(&[(id, v), ("body", 0.0)], &[(0.0, on(57.0, 0.6))], 1.2);
            bright(part(&x, 0.6, 1.1))
        })
    };
    for (id, more) in [("pressure", 1.4), ("place", 1.15)] {
        let [low, high] = tone(id);
        assert!(high > low * more, "{id}: {low} to {high} Hz");
    }
}

#[test]
fn strings_a_section_is_wider_and_less_alike_than_one_player() {
    let play = |players: f32, drift: f32| {
        let params = [
            ("players", players - 1.0),
            ("drift", drift),
            ("width", 1.0),
            ("body", 0.0),
        ];
        play(&params, &[(0.0, on(64.0, 0.7))], 2.0)
    };
    // How alike the two sides are, 1 the same.
    let alike = |[l, r]: &[Vec<f32>; 2]| {
        let (l, r) = (part(l, 0.8, 1.8), part(r, 0.8, 1.8));
        let both: f64 = l.iter().zip(r).map(|(a, b)| f64::from(a * b)).sum();
        both / l.len() as f64 / (mean_power(l) * mean_power(r)).sqrt()
    };
    let (one, six) = (play(1.0, 0.0), play(6.0, 0.8));
    assert!(alike(&one) > 0.999, "{}", alike(&one));
    assert!(alike(&six) < 0.8, "{}", alike(&six));
    // Six play about as loud as one, not six times.
    let more = db(part(&six[0], 0.8, 1.8)) - db(part(&one[0], 0.8, 1.8));
    assert!(more.abs() < 3.0, "{more} dB");
}

#[test]
fn strings_a_note_follows_its_own_bend_and_level() {
    let id = NoteId::live(0.0);
    let express = |expr, value| EventKind::NoteExpr { id, expr, value };
    let bent = [
        (0.0, on(60.0, 0.6)),
        (0.5, express(Expr::Pitch, 2.0 / 12.0)),
    ];
    let [x, _] = play(&[], &bent, 1.2);
    let off = cents(part(&x, 0.7, 1.1), 62.0);
    assert!(off.abs() < 10.0, "{off} cents from the bent note");
    let swell = [(0.0, on(60.0, 0.4)), (0.7, express(Expr::Gain, 2.0))];
    let [x, _] = play(&[], &swell, 1.6);
    let more = db(part(&x, 1.1, 1.5)) - db(part(&x, 0.4, 0.7));
    assert!((4.0..9.0).contains(&more), "{more} dB");
}

#[test]
fn strings_a_full_chord_stays_below_full_scale() {
    for (i, (name, _)) in RANGES.iter().enumerate() {
        let chord = [48.0, 55.0, 60.0, 64.0, 67.0, 72.0].map(|n| (0.0, on(n, 1.0)));
        let params = [
            ("instrument", i as f32),
            ("players", 5.0),
            ("level", 1.0),
            ("vibrato", 1.0),
        ];
        let out = play(&params, &chord, 2.0);
        let peak = out.iter().flatten().fold(0.0f32, |m, x| m.max(x.abs()));
        assert!((0.25..1.0).contains(&peak), "{name}: {peak}");
    }
}
