//! Render checks for the mixer core and its independent output buses.

use confu_dsp::math;
use confu_modules::clubmixer::{ClubMixer, DESCRIPTOR};
use confu_sdk::{EventQueue, Module, PrepareContext, ProcessContext, Transport};

const RATE: f32 = 48_000.0;
const FRAMES: usize = 1024;

fn render<const N: usize>(input: [&[f32]; N], controls: &[(&str, f32)]) -> Vec<Vec<f32>> {
    let mut mixer = ClubMixer::default();
    let mut params: Vec<_> = DESCRIPTOR.params.iter().map(|p| p.default).collect();
    for &(id, value) in controls {
        let index = DESCRIPTOR
            .param_index(id)
            .unwrap_or_else(|| panic!("missing {id}"));
        params[index] = value;
    }
    mixer.prepare(&PrepareContext {
        sample_rate: RATE,
        max_block: FRAMES,
    });
    mixer.reset(&params);
    let silence = [0.0; FRAMES];
    let mut connected = 0;
    let inputs: Vec<_> = (0..DESCRIPTOR.inputs.len())
        .map(|port| {
            if let Some(&signal) = input.get(port).filter(|signal| !signal.is_empty()) {
                connected |= 1 << port;
                signal
            } else {
                &silence[..]
            }
        })
        .collect();
    let mut output = vec![vec![f32::NAN; FRAMES]; DESCRIPTOR.outputs.len()];
    let mut outputs: Vec<_> = output.iter_mut().map(Vec::as_mut_slice).collect();
    mixer.process(&mut ProcessContext {
        frames: FRAMES,
        params: &params,
        events: &[],
        events_out: &mut EventQueue::new(),
        transport: &Transport {
            sample_rate: f64::from(RATE),
            ..Transport::default()
        },
        connected_inputs: connected,
        inputs: &inputs,
        outputs: &mut outputs,
    });
    assert!(output.iter().flatten().all(|sample| sample.is_finite()));
    output
}

fn output<'a>(rendered: &'a [Vec<f32>], id: &str) -> &'a [f32] {
    let index = DESCRIPTOR
        .outputs
        .iter()
        .position(|port| port.id == id)
        .unwrap_or_else(|| panic!("missing {id}"));
    &rendered[index]
}

fn close(got: f32, expected: f32) {
    assert!((got - expected).abs() < 1e-5, "{got} vs {expected}");
}

#[test]
fn mx1_core_flat_channel_renders_the_input_bit_for_bit() {
    let left: Vec<_> = (0..FRAMES)
        .map(|i| (i as f32 * 0.031).sin() * 0.5)
        .collect();
    let mut right: Vec<_> = (0..FRAMES)
        .map(|i| (i as f32 * 0.071).cos() * 0.3)
        .collect();
    right[1] = -0.0;
    let result = render([&left, &right], &[("ch1_filter", 0.02)]);
    for (id, signal) in [("l", &left), ("r", &right)] {
        assert!(
            output(&result, id)
                .iter()
                .zip(signal)
                .all(|(actual, input)| actual.to_bits() == input.to_bits())
        );
    }
}

#[test]
fn mx1_core_stepped_curves_and_pre_fader_cue_reach_separate_outputs() {
    let tone = [0.32; FRAMES];
    let result = render(
        [&tone, &tone],
        &[
            ("ch1_trim", -6.0),
            ("ch1_fader", 0.5),
            ("ch1_cue", 1.0),
            ("ch1_assign", 0.0),
            ("ch_curve", 0.0),
            ("xf_curve", 2.0),
            ("crossfader", 0.985),
            ("phones_mono", 1.0),
            ("phones_level", 1.0),
        ],
    );
    let tap = tone[0] * math::db_to_gain(-6.0);
    close(output(&result, "l")[FRAMES - 1], tap * 0.125 * 0.5);
    close(output(&result, "cue_l")[FRAMES - 1], tap);
    close(output(&result, "phones_l")[FRAMES - 1], tap);
    close(output(&result, "phones_r")[FRAMES - 1], tap * 0.125 * 0.5);
}

#[test]
fn mx1_core_split_cue_goes_to_either_ear() {
    let (master, cue) = ([0.125; FRAMES], [0.375; FRAMES]);
    for (mode, heard) in [(1.0, [cue[0], master[0]]), (2.0, [master[0], cue[0]])] {
        let result = render(
            [&master, &master, &cue, &cue],
            &[
                ("ch2_cue", 1.0),
                ("ch2_fader", 0.0),
                ("phones_mono", mode),
                ("phones_level", 1.0),
            ],
        );
        for (ear, level) in ["phones_l", "phones_r"].into_iter().zip(heard) {
            close(output(&result, ear)[FRAMES - 1], level);
        }
    }
}

#[test]
fn mx1_core_headphones_blend_stereo_cue_and_master_without_changing_program() {
    let master_l = [0.125; FRAMES];
    let master_r = [-0.25; FRAMES];
    let cue_l = [0.375; FRAMES];
    let cue_r = [0.5; FRAMES];
    let input = [&master_l[..], &master_r, &cue_l, &cue_r];
    for mix in [0.0, 0.5, 1.0] {
        let result = render(
            input,
            &[
                ("ch2_cue", 1.0),
                ("ch2_fader", 0.0),
                ("phones_mixing", mix),
                ("phones_level", 0.5),
            ],
        );
        for (program, phones, master, cue) in [
            ("l", "phones_l", master_l[0], cue_l[0]),
            ("r", "phones_r", master_r[0], cue_r[0]),
        ] {
            close(
                output(&result, phones)[FRAMES - 1],
                0.5 * (cue * (1.0 - mix) + master * mix),
            );
            close(output(&result, program)[FRAMES - 1], master);
        }
    }
}

#[test]
fn mx1_core_talk_over_ducks_only_music_and_master_attenuation_spares_booth() {
    let music = [0.2; FRAMES];
    let mic = [0.4; FRAMES];
    let result = render(
        [&music, &music, &[], &[], &[], &[], &[], &[], &mic],
        &[
            ("mic", 2.0),
            ("mic_low_cut", 0.0),
            ("talk_over_mode", 1.0),
            ("talk_over_depth", -12.0),
            ("master_att", -6.0),
        ],
    );
    let mix = music[0] * math::db_to_gain(-12.0) + mic[0];
    close(output(&result, "booth_l")[FRAMES - 1], mix);
    close(
        output(&result, "l")[FRAMES - 1],
        mix * math::db_to_gain(-6.0),
    );
    close(output(&result, "cue_l")[FRAMES - 1], 0.0);
}

fn tone(hz: f32, level: f32) -> Vec<f32> {
    (0..FRAMES)
        .map(|n| level * (std::f32::consts::TAU * hz * n as f32 / RATE).sin())
        .collect()
}

fn power(signal: &[f32]) -> f32 {
    signal[FRAMES / 2..].iter().map(|x| x * x).sum()
}

#[test]
fn mx1_core_the_isolator_kills_each_band_and_the_filter_sweeps_both_directions() {
    for (hz, band) in [
        (80.0, "ch1_eq_low"),
        (800.0, "ch1_eq_mid"),
        (9_000.0, "ch1_eq_hi"),
    ] {
        let signal = tone(hz, 0.3);
        let killed = render([&signal[..], &signal[..]], &[(band, -27.0)]);
        let floor = render([&signal[..], &signal[..]], &[(band, -26.0)]);
        let boosted = render([&signal[..], &signal[..]], &[(band, 6.0)]);
        let off = power(output(&killed, "l"));
        let cut = power(output(&floor, "l"));
        assert!(
            off < cut && cut < power(&signal) * 0.01,
            "{band}: {off} {cut}"
        );
        assert!(
            power(output(&boosted, "l")) > 2.8 * power(&signal),
            "{band}"
        );
    }
    for (hz, position) in [(7_000.0, -1.0), (80.0, 1.0)] {
        let signal = tone(hz, 0.3);
        let filtered = render([&signal[..], &signal[..]], &[("ch1_filter", position)]);
        assert!(power(output(&filtered, "l")) < 0.002 * power(&signal));
    }
}

#[test]
fn mx1_core_a_stereo_io_pair_reaches_its_own_cue_while_muted() {
    let l = [0.125; FRAMES];
    let r = [0.25; FRAMES];
    let program = [0.0625; FRAMES];
    let result = render(
        [&program, &program, &[], &[], &[], &[], &l, &r],
        &[("ch4_mute", 1.0), ("ch4_cue", 1.0), ("phones_level", 1.0)],
    );
    for (id, signal) in [
        ("l", &program),
        ("r", &program),
        ("cue_l", &l),
        ("cue_r", &r),
        ("phones_l", &l),
        ("phones_r", &r),
    ] {
        assert_eq!(output(&result, id), signal, "{id}");
    }
}
