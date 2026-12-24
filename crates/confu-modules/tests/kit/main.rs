//! The 16 drums, each against the numbers of its recipe.

mod measure;
mod targets;

use confu_modules::kit::{DESCRIPTOR, KITS, Kit, PADS, Pad};
use confu_sdk::{
    Event, EventKind, EventQueue, Module, NoteId, PrepareContext, ProcessContext, Transport,
};
use measure::measure;
use targets::TARGETS;

const RATE: f64 = 48_000.0;
const BLOCK: usize = 128;

fn param(id: &str) -> usize {
    DESCRIPTOR.params.iter().position(|p| p.id == id).unwrap()
}

/// A kit to play in a test.
struct Player {
    kit: Kit,
    params: Vec<f32>,
    transport: Transport,
}

impl Player {
    fn new(rate: f64, changes: &[(&str, f32)]) -> Self {
        let mut params: Vec<f32> = DESCRIPTOR.params.iter().map(|p| p.default).collect();
        for &(id, value) in changes {
            params[param(id)] = value;
        }
        let mut kit = Kit::default();
        kit.prepare(&PrepareContext {
            sample_rate: rate as f32,
            max_block: BLOCK,
        });
        kit.reset(&params);
        let transport = Transport::default();
        Self {
            kit,
            params,
            transport,
        }
    }

    /// Both sides of `frames`, with hits of a pad and a strength at a frame.
    fn play(&mut self, frames: usize, hits: &[(usize, usize, f32)]) -> [Vec<f32>; 2] {
        let mut out = [Vec::new(), Vec::new()];
        let mut queue = EventQueue::new();
        for from in (0..frames).step_by(BLOCK) {
            let n = BLOCK.min(frames - from);
            let events: Vec<Event> = (hits.iter())
                .filter(|(at, ..)| (from..from + n).contains(at))
                .map(|&(at, pad, velocity)| {
                    Event::new(
                        (at - from) as u32,
                        EventKind::NoteOn {
                            id: NoteId(0),
                            pitch: pad as f32 / 12.0,
                            velocity,
                        },
                    )
                })
                .collect();
            let (mut l, mut r) = ([1.0; BLOCK], [1.0; BLOCK]);
            self.kit.process(&mut ProcessContext {
                frames: n,
                params: &self.params,
                events: &events,
                events_out: &mut queue,
                transport: &self.transport,
                connected_inputs: 0,
                inputs: &[],
                outputs: &mut [&mut l[..n], &mut r[..n]],
            });
            self.transport.frame += n as u64;
            out[0].extend(&l[..n]);
            out[1].extend(&r[..n]);
        }
        out
    }

    fn hit(&mut self, pad: usize, seconds: f64, rate: f64) -> Vec<f32> {
        let [left, _] = self.play((seconds * rate) as usize, &[(0, pad, 1.0)]);
        left
    }
}

/// Which pad plays a target, and with what knobs.
fn setting(name: &str) -> (usize, Vec<(&'static str, f32)>) {
    let conga = |[tune, sweep, decay, skin]: [&'static str; 4], hz, ms| {
        vec![(tune, hz), (sweep, 0.08), (decay, ms), (skin, 0.0)]
    };
    let low = ["low_tune", "low_sweep", "low_decay", "low_skin"];
    let mid = ["mid_tune", "mid_sweep", "mid_decay", "mid_skin"];
    let high = ["high_tune", "high_sweep", "high_decay", "high_skin"];
    let pad = match name {
        "kick deep" => 0,
        "kick hard" => 1,
        "snare" => 2,
        "clap" => 3,
        "closed hat" => 4,
        "open hat" => 6,
        "rim" => 7,
        "low tom" => 8,
        "mid tom" => 9,
        "high tom" => 10,
        "low conga" => return (8, conga(low, 190.0, 180.0)),
        "mid conga" => return (9, conga(mid, 280.0, 100.0)),
        "high conga" => return (10, conga(high, 410.0, 80.0)),
        "cowbell" => 11,
        "crash" => 12,
        "ride" => 13,
        "claves" => 14,
        "shaker" => 15,
        _ => panic!("{name}"),
    };
    (pad, Vec::new())
}

#[test]
fn drums_measure_as_their_recipes_at_every_rate() {
    let mut misses = Vec::new();
    for rate in [44_100.0, 48_000.0, 96_000.0] {
        for target in &TARGETS {
            let (pad, knobs) = setting(target.name);
            let mut player = Player::new(rate, &knobs);
            let hits: Vec<Vec<f32>> = (0..target.hits)
                .map(|_| player.hit(pad, target.seconds, rate))
                .collect();
            let missed = target.misses(&hits, rate);
            misses.extend(missed.iter().map(|m| format!("{rate}: {m}")));
        }
    }
    assert!(misses.is_empty(), "{}", misses.join("\n"));
}

#[test]
fn drums_fall_silent_to_the_bit_and_alone() {
    for (pad, Pad { name, .. }) in PADS.iter().enumerate() {
        let mut player = Player::new(RATE, &[]);
        let quiet = player.play(500, &[]);
        assert!(quiet.iter().flatten().all(|x| x.to_bits() == 0), "{name}");
        let [left, right] = player.play(9 * RATE as usize, &[(0, pad, 1.0)]);
        assert!(left.iter().any(|x| x.abs() > 0.1), "{name} sounds");
        assert_eq!(left.len(), right.len());
        let end = left.len() - 100;
        assert!(left[end..].iter().all(|x| x.to_bits() == 0), "{name} ends");
    }
}

#[test]
fn drums_start_and_go_on_without_a_step() {
    // Those with a body: noise has no wave to break.
    let calm = [
        ("deep_tone", 200.0),
        ("hard_click", 0.0),
        ("snare_wires", 0.0),
        ("low_skin", 0.0),
    ];
    for pad in [0, 1, 2, 7, 8, 14] {
        let name = PADS[pad].name;
        let gap = 1_507;
        let [once, _] = Player::new(RATE, &calm).play(gap, &[(0, pad, 1.0)]);
        let hits = [(0, pad, 1.0), (gap, pad, 1.0)];
        let [twice, _] = Player::new(RATE, &calm).play(2 * gap, &hits);
        let step = |x: &[f32]| {
            x.windows(2)
                .map(|w| (w[1] - w[0]).abs())
                .fold(0.0, f32::max)
        };
        assert!(once[0].abs() < 0.01, "{name} starts at {}", once[0]);
        let (alone, again) = (step(&once), step(&twice[gap - 1..gap + 2]));
        assert!(
            again <= 1.2 * alone,
            "{name}: a step of {again}, not {alone}"
        );
    }
}

#[test]
fn drums_follow_the_strength_of_a_hit() {
    let half = |pad: usize, strength: f32| {
        let mut player = Player::new(RATE, &[("rim_bite", 0.0)]);
        let hits: Vec<Vec<f32>> = (0..8)
            .map(|_| player.play(RATE as usize, &[(0, pad, strength)])[0].clone())
            .collect();
        let peak = hits.iter().flatten().fold(0.0f32, |p, x| p.max(x.abs()));
        let middle: f64 = hits.iter().map(|x| measure(x, RATE).middle).sum();
        (peak, middle)
    };
    for (pad, Pad { name, .. }) in PADS.iter().enumerate() {
        let ((soft, dull), (loud, bright)) = (half(pad, 0.5), half(pad, 1.0));
        let ratio = soft / loud;
        assert!((0.15..0.36).contains(&ratio), "{name}: {ratio} as loud");
        if pad < 3 {
            assert!(bright > 1.03 * dull, "{name}: {bright} from {dull}");
        }
    }
}

#[test]
fn drums_closed_and_pedal_hats_stop_the_open_one() {
    let rate = RATE as usize;
    for pad in [4, 5] {
        let id = ["closed_level", "pedal_level"][pad - 4];
        let hits = [(0, 6, 1.0), (rate / 10, pad, 1.0)];
        // Only the open one is heard.
        let [open, _] = Player::new(RATE, &[(id, 0.0)]).play(rate / 5, &hits);
        let peak = |x: &[f32]| x.iter().fold(0.0f32, |p, x| p.max(x.abs()));
        assert!(peak(&open[rate / 10 - 500..rate / 10]) > 0.05);
        assert_eq!(peak(&open[rate / 10 + rate / 50..]), 0.0, "pad {pad}");
        // Struck again it rings its whole length.
        let hits = [(0, pad, 1.0), (rate / 10, 6, 1.0)];
        let [open, _] = Player::new(RATE, &[]).play(rate, &hits);
        let fall = measure(&open[rate / 10..], RATE).t20;
        assert!((405.0..495.0).contains(&fall), "pad {pad}: {fall} ms");
    }
}

#[test]
fn drums_play_the_same_twice_but_no_stroke_like_the_last() {
    let hits: Vec<_> = (0..16).map(|i| (i * 1_000, i, 0.9)).collect();
    let [mut one, mut other] = [(); 2].map(|()| Player::new(RATE, &[]));
    let first = one.play(500_000, &hits);
    assert!(first == other.play(500_000, &hits));
    assert!(first != one.play(500_000, &hits));
}

#[test]
fn drums_stand_where_their_pan_puts_them_as_loud_as_before() {
    let at = |pan: f32| {
        let mut player = Player::new(RATE, &[("rim_pan", pan)]);
        player
            .play(4_800, &[(0, 7, 1.0)])
            .map(|x| x.iter().map(|x| x * x).sum::<f32>())
    };
    let [left, right] = at(0.0);
    assert!((left - right).abs() < 1e-6 * left);
    let [far, none] = at(-1.0);
    assert!(none < 1e-6 * far && (far / (left + right) - 1.0).abs() < 1e-3);
}

#[test]
fn drums_take_a_turned_knob_without_a_click() {
    // Each is thrown to its ends while its drum rings.
    let (rate, pads) = (RATE as usize, [0, 8, 14]);
    for pad in pads {
        for index in [PADS[pad].pitch, PADS[pad].decay, PADS[pad].level] {
            let p = &DESCRIPTOR.params[index];
            let calm = [
                ("deep_decay", 1_500.0),
                ("low_decay", 800.0),
                ("claves_decay", 200.0),
            ];
            let mut player = Player::new(RATE, &calm);
            let [start, _] = player.play(rate / 50, &[(0, pad, 1.0)]);
            player.params[index] = p.min;
            let [low, _] = player.play(rate / 50, &[]);
            player.params[index] = p.max;
            let [high, _] = player.play(rate / 50, &[]);
            let all = [start, low, high].concat();
            // A click bends the wave more than the wave itself does.
            let bend = |x: &[f32]| {
                x.windows(3)
                    .map(|w| (w[2] - 2.0 * w[1] + w[0]).abs())
                    .fold(0.0, f32::max)
            };
            let (before, after) = (bend(&all[..rate / 50]), bend(&all[rate / 50 - 2..]));
            assert!(after <= 2.5 * before, "{}: {after}, not {before}", p.id);
        }
    }
}

#[test]
fn drums_have_a_table_of_pads_that_names_their_knobs() {
    let first = |pad: usize| DESCRIPTOR.params[PADS[pad].level].id;
    for (i, pad) in PADS.iter().enumerate() {
        let own = first(i).strip_suffix("_level").unwrap();
        let ids = [pad.pitch, pad.decay].map(|p| DESCRIPTOR.params[p].id);
        let hat = (4..=6).contains(&i);
        assert_eq!(DESCRIPTOR.params[pad.level + 1].id, format!("{own}_pan"));
        assert_eq!(ids[1], format!("{own}_decay"));
        let of = if hat { "hat" } else { own };
        assert!([format!("{of}_tune"), format!("{of}_colour")].contains(&ids[0].to_string()));
    }
}

/// How loud a hit is: its loudest twentieth of a second, in dB, both sides.
fn loudness([left, right]: &[Vec<f32>; 2]) -> f64 {
    let power = |side: &[f32]| side.iter().map(|x| f64::from(x * x)).sum::<f64>();
    let window = RATE as usize / 20;
    let parts = left.chunks(window).zip(right.chunks(window));
    let most = parts.map(|(l, r)| power(l) + power(r)).fold(0.0, f64::max);
    10.0 * (most / window as f64).log10()
}

#[test]
fn drums_of_every_kit_stand_as_loud_as_the_first_ones() {
    let hits = |knobs| {
        let hit = |pad| loudness(&Player::new(RATE, knobs).play(24_000, &[(0, pad, 1.0)]));
        (0..PADS.len()).map(hit).collect::<Vec<f64>>()
    };
    let plain = hits(&[]);
    for kit in &KITS {
        for &(id, value) in kit.knobs {
            let p = &DESCRIPTOR.params[param(id)];
            assert!((p.min..=p.max).contains(&value), "{}: {id}", kit.name);
            assert!(value != p.default, "{}: {id} says nothing", kit.name);
            let named = kit.knobs.iter().filter(|(other, _)| *other == id).count();
            assert_eq!(named, 1, "{}: {id}", kit.name);
        }
        let own = hits(kit.knobs);
        let off: Vec<String> = (own.iter().zip(&plain).zip(&PADS))
            .map(|((a, b), pad)| format!("{} {:+.1}", pad.name, a - b))
            .collect();
        let far = own.iter().zip(&plain).any(|(a, b)| (a - b).abs() > 3.5);
        assert!(!far, "{}: {}", kit.name, off.join(", "));
    }
}
