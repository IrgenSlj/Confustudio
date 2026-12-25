//! Render checks for the mixer's beat effects.

use confu_modules::clubmixer::{ClubMixer, DESCRIPTOR};
use confu_sdk::{EventQueue, Module, PrepareContext, ProcessContext, Transport};

pub const RATE: usize = 48_000;

/// A mixer that hears `signal` on both sides of channel 1.
pub struct Desk {
    mixer: ClubMixer,
    params: Vec<f32>,
    frame: u64,
    pub block: usize,
    /// What the source on channel 1 says of its tempo, if it says any.
    pub tempo: Option<f32>,
}

impl Desk {
    pub fn new(controls: &[(&str, f32)]) -> Self {
        let mut desk = Self {
            mixer: ClubMixer::default(),
            params: DESCRIPTOR.params.iter().map(|p| p.default).collect(),
            frame: 0,
            block: 128,
            tempo: None,
        };
        controls
            .iter()
            .for_each(|&(id, value)| desk.turn(id, value));
        desk.mixer.prepare(&PrepareContext {
            sample_rate: RATE as f32,
            max_block: 1_024,
        });
        desk.mixer.reset(&desk.params);
        desk
    }

    pub fn turn(&mut self, id: &str, value: f32) {
        self.params[DESCRIPTOR.param_index(id).expect(id)] = value;
    }

    /// The program's left side for `signal`, the song at 120.
    pub fn hear(&mut self, signal: &[f32]) -> Vec<f32> {
        let mut heard = Vec::new();
        let port = |id: &str| DESCRIPTOR.inputs.iter().position(|p| p.id == id).unwrap();
        for part in signal.chunks(self.block) {
            let silence = vec![0.0; part.len()];
            let tempo = vec![self.tempo.unwrap_or(0.0); part.len()];
            let mut inputs = vec![&silence[..]; DESCRIPTOR.inputs.len()];
            (inputs[0], inputs[1]) = (part, part);
            inputs[port("ch1_tempo")] = &tempo;
            let says = u64::from(self.tempo.is_some()) << port("ch1_tempo");
            let mut out = vec![vec![f32::NAN; part.len()]; DESCRIPTOR.outputs.len()];
            let mut outputs: Vec<_> = out.iter_mut().map(Vec::as_mut_slice).collect();
            self.mixer.process(&mut ProcessContext {
                frames: part.len(),
                params: &self.params,
                events: &[],
                events_out: &mut EventQueue::new(),
                transport: &Transport {
                    sample_rate: RATE as f64,
                    frame: self.frame,
                    ..Transport::default()
                },
                connected_inputs: 0b11 | says,
                inputs: &inputs,
                outputs: &mut outputs,
            });
            self.frame += part.len() as u64;
            heard.append(&mut out[0]);
        }
        heard
    }
}

/// Silence, but for a short knock at `at`.
pub fn knock(frames: usize, at: usize) -> Vec<f32> {
    let mut signal = vec![0.0; frames];
    for (i, x) in signal[at..at + 480].iter_mut().enumerate() {
        *x = (i as f32 * 0.13).sin() * 0.5;
    }
    signal
}

/// Where the first repeat after the knock at `at` is loudest.
pub fn repeat(heard: &[f32], at: usize) -> usize {
    let from = at + 2_400;
    let energy = |i: usize| heard[i..i + 480].iter().map(|x| x * x).sum::<f32>();
    let best = (from..heard.len() - 480).step_by(48);
    // The first to come near the loudest of all, not a later one.
    let most = best.clone().map(energy).fold(0.0, f32::max);
    assert!(most > 1e-3, "nothing comes back: {most}");
    best.into_iter().find(|&i| energy(i) > 0.7 * most).unwrap() - at
}

const ON: [(&str, f32); 2] = [("bfx_on", 1.0), ("bfx_level", 1.0)];

pub fn near(got: usize, seconds: f32) {
    let want = seconds * RATE as f32;
    assert!((got as f32 - want).abs() < 600.0, "{got} for {want}");
}

#[test]
fn mx1_rack_a_synced_echo_follows_its_channels_tempo() {
    for effect in [0.0, 1.0] {
        let mut desk = Desk::new(&ON);
        desk.turn("bfx_effect", effect);
        // The pedal's time glides from the start's tempo first.
        let after = |desk: &mut Desk| {
            desk.hear(&vec![0.0; 4 * RATE]);
            repeat(&desk.hear(&knock(2 * RATE, 100)), 100)
        };
        near(after(&mut desk), 0.5); // The song's 120.
        desk.tempo = Some(80.0);
        near(after(&mut desk), 0.75);
        desk.tempo = Some(0.0); // A deck that stops keeps the last.
        near(after(&mut desk), 0.75);
        desk.turn("bfx_beats", 1.0);
        near(after(&mut desk), 0.375);
        desk.turn("bfx_tempo", 150.0); // Tapped.
        near(after(&mut desk), 0.2);
    }
}

#[test]
fn mx1_rack_knows_the_tempo_of_a_deck_that_stopped_before() {
    let mut desk = Desk::new(&[("bfx_effect", 1.0), ("bfx_level", 1.0)]);
    desk.tempo = Some(80.0);
    desk.hear(&vec![0.0; 1_000]);
    desk.tempo = Some(0.0);
    desk.hear(&vec![0.0; 1_000]);
    desk.turn("bfx_on", 1.0);
    desk.hear(&vec![0.0; 4 * RATE]);
    near(repeat(&desk.hear(&knock(2 * RATE, 100)), 100), 0.75);
}

#[test]
fn mx1_rack_off_and_rung_out_the_mixer_is_what_it_was() {
    let signal = knock(RATE, 100);
    let plain = Desk::new(&[]).hear(&signal);
    for effect in 0..6 {
        let mut desk = Desk::new(&[("bfx_level", 1.0), ("bfx_effect", effect as f32)]);
        desk.turn("bfx_beats", 0.0);
        assert!(desk.hear(&signal) == plain, "{effect} was never on");
        desk.turn("bfx_on", 1.0);
        assert!(desk.hear(&vec![0.5; RATE]) != plain, "{effect}");
        desk.turn("bfx_on", 0.0);
        let tail = desk.hear(&vec![0.0; RATE]);
        let rings = tail.iter().any(|x| x.abs() > 1e-3);
        assert!(rings || effect == 3, "{effect} rings out");
        desk.hear(&vec![0.0; 60 * RATE]);
        assert!(desk.hear(&signal) == plain, "{effect} has rung out");
    }
}

#[test]
fn mx1_rack_a_closed_fader_lets_the_echo_ring_and_the_crossfader_cuts_it() {
    let after = |id: &str, value: f32| {
        let mut desk = Desk::new(&ON);
        desk.turn("ch1_assign", 0.0);
        desk.turn("crossfader", 0.0);
        desk.hear(&knock(RATE / 4, 100));
        desk.turn(id, value);
        let heard = desk.hear(&vec![0.0; RATE]);
        heard[480..]
            .iter()
            .fold(0.0_f32, |most, x| most.max(x.abs()))
    };
    assert!(after("ch1_fader", 0.0) > 0.05);
    assert!(after("ch1_mute", 1.0) > 0.05);
    assert_eq!(after("crossfader", 1.0), 0.0);
}

#[test]
fn mx1_rack_bands_choose_what_the_effect_hears() {
    let returned = |hz: f32, bands: [f32; 3]| {
        let mut desk = Desk::new(&ON);
        for (id, open) in ["bfx_band_low", "bfx_band_mid", "bfx_band_hi"]
            .iter()
            .zip(bands)
        {
            desk.turn(id, open);
        }
        let step = hz * core::f32::consts::TAU / RATE as f32;
        let tone: Vec<_> = (0..RATE / 5)
            .map(|i| (i as f32 * step).sin() * 0.5)
            .collect();
        desk.hear(&tone);
        desk.hear(&vec![0.0; RATE])
            .iter()
            .map(|x| x * x)
            .sum::<f32>()
    };
    let low = returned(60.0, [1.0, 0.0, 0.0]);
    assert!(low > 100.0 * returned(60.0, [0.0, 1.0, 1.0]), "{low}");
    let high = returned(3_800.0, [0.0, 0.0, 1.0]);
    assert!(high > 20.0 * returned(3_800.0, [1.0, 0.0, 0.0]), "{high}");
}

#[test]
fn mx1_rack_sounds_the_same_in_blocks_of_any_size_and_without_clicks() {
    let render = |block: usize| {
        let mut desk = Desk::new(&ON);
        desk.block = block;
        desk.tempo = Some(100.0);
        let step = 220.0 * core::f32::consts::TAU / RATE as f32;
        let tone: Vec<_> = (0..RATE / 2)
            .map(|i| (i as f32 * step).sin() * 0.3)
            .collect();
        let mut heard = desk.hear(&tone);
        for (id, value) in [
            ("bfx_slot", 4.0),
            ("bfx_effect", 2.0),
            ("bfx_effect", 3.0),
            ("bfx_effect", 4.0),
            ("bfx_band_low", 0.0),
            ("bfx_effect", 5.0),
            ("bfx_effect", 1.0),
            ("bfx_on", 0.0),
        ] {
            desk.turn(id, value);
            heard.extend(desk.hear(&tone));
        }
        heard
    };
    let whole = render(960);
    for block in [1, 32, 96] {
        assert!(render(block) == whole, "blocks of {block}");
    }
}

/// How loud a steady tone is over time with the effect on, 100 values a
/// second, against the tone alone.
fn over_time(effect: f32, controls: &[(&str, f32)], seconds: usize) -> Vec<f32> {
    let mut desk = Desk::new(&ON);
    desk.turn("bfx_effect", effect);
    controls.iter().for_each(|&(id, v)| desk.turn(id, v));
    let step = 1_000.0 * core::f32::consts::TAU / RATE as f32;
    let tone: Vec<_> = (0..seconds * RATE)
        .map(|i| (i as f32 * step).sin() * 0.3)
        .collect();
    let loud = |part: &[f32]| part.iter().map(|x| x * x).sum::<f32>().sqrt();
    let plain = Desk::new(&[]).hear(&tone);
    (desk.hear(&tone).chunks(480).zip(plain.chunks(480)))
        .map(|(on, off)| loud(on) / loud(off))
        .collect()
}

#[test]
fn mx1_rack_trans_cuts_the_second_half_of_each_beat() {
    // The song at 120: a beat is 50 of these.
    let heard = over_time(3.0, &[], 2);
    for beat in 0..4 {
        let (open, shut) = heard[50 * beat..50 * (beat + 1)].split_at(25);
        assert!(open[1..].iter().all(|x| (x - 1.0).abs() < 0.01), "{open:?}");
        assert!(shut[1..].iter().all(|&x| x < 0.001), "{shut:?}");
    }
    let half = over_time(3.0, &[("bfx_level", 0.5)], 1);
    assert!((half[40] - 0.5).abs() < 0.01, "LEVEL is the depth");
    let quick = over_time(3.0, &[("bfx_beats", 0.0)], 1);
    assert!(quick[3] > 0.99 && quick[9] < 0.001 && quick[15] > 0.99);
    // With MID shut the tone in the middle goes on.
    let past = over_time(3.0, &[("bfx_band_mid", 0.0)], 1);
    assert!(past[40] > 0.7, "{}", past[40]);
}

#[test]
fn mx1_rack_flanger_and_phaser_sweep_once_in_four_times_the_beats() {
    for effect in [4.0, 5.0] {
        // 1 beat at 120: a sweep in 2 seconds, 200 of these.
        let heard = over_time(effect, &[], 6);
        let round = &heard[200..400];
        let least = round.iter().copied().fold(f32::MAX, f32::min);
        let most = round.iter().copied().fold(0.0, f32::max);
        assert!(most > 1.4 && least < 0.5, "{effect}: {least} to {most}");
        assert!(most < 3.5, "{effect} stays in hand: {most}");
        let apart = |by: usize| {
            let steps = (0..200).map(|i| (heard[200 + i] - heard[200 + by + i]).abs());
            steps.sum::<f32>() / 200.0
        };
        assert!(
            apart(200) < 0.02 && apart(77) > 0.2,
            "{effect}: {}",
            apart(200)
        );
    }
}
