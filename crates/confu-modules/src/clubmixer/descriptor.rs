//! Stable parameter and bus contract for the club mixer.
use super::{CHANNELS, CROSSFADE, FADE_MS, PARAMS_PER_STRIP};
use confu_sdk::{
    Block, Curve, Family, ModuleDescriptor, ModuleKind, Notch, Page, ParamDescriptor,
    PortDescriptor, PortKind, Smoothing, Unit,
};

pub(super) const STRIP_EFX: usize = CROSSFADE + 1;
pub(super) const STRIP_EFX_LEN: usize = 5;
pub(super) const MASTER: usize = STRIP_EFX + CHANNELS * STRIP_EFX_LEN;

const STRIP_IDS: [[&str; STRIP_EFX_LEN]; CHANNELS] = [
    [
        "ch1_eq_low",
        "ch1_eq_mid",
        "ch1_eq_hi",
        "ch1_filter",
        "ch1_mute",
    ],
    [
        "ch2_eq_low",
        "ch2_eq_mid",
        "ch2_eq_hi",
        "ch2_filter",
        "ch2_mute",
    ],
    [
        "ch3_eq_low",
        "ch3_eq_mid",
        "ch3_eq_hi",
        "ch3_filter",
        "ch3_mute",
    ],
    [
        "ch4_eq_low",
        "ch4_eq_mid",
        "ch4_eq_hi",
        "ch4_filter",
        "ch4_mute",
    ],
];

const MASTER_PARAMS: [ParamDescriptor; 17] = [
    choice(
        "ch_curve",
        "Channel fader curve",
        &["Long", "Middle", "Fast"],
        1.0,
    ),
    choice(
        "xf_curve",
        "Crossfader curve",
        &["Smooth", "Middle", "Cut"],
        0.0,
    ),
    position("master_level", "Master level", 1.0),
    db("master_att", "Master attenuation", -6.0, 0.0, 0.0),
    filter_control("master_filter", "Master filter"),
    position("booth_level", "Booth level", 1.0),
    choice("master_cue", "Master cue", &["Off", "On"], 0.0),
    choice("mic", "Microphone mode", &["Off", "On", "Talk"], 0.0),
    position("mic_level", "Microphone level", 1.0),
    choice("mic_low_cut", "Microphone low cut", &["Off", "On"], 1.0),
    db("mic_low", "Microphone low EQ", -12.0, 12.0, 0.0),
    db("mic_hi", "Microphone high EQ", -12.0, 12.0, 0.0),
    choice("talk_over_mode", "Talk over bands", &["Mids", "All"], 0.0),
    ParamDescriptor {
        curve: Curve::Stepped(4),
        smoothing: Smoothing::None,
        ..db("talk_over_depth", "Talk over depth", -24.0, -6.0, -18.0)
    },
    position("phones_level", "Headphones level", 0.0),
    position("phones_mixing", "Headphones mixing", 0.0),
    choice(
        "phones_mono",
        "Headphones mode",
        &["Stereo", "Mono split", "Mono split, cue right"],
        0.0,
    ),
];
/// The beat effects' settings in the rack's order, then the colour effects'.
pub(super) const RACK: usize = MASTER + MASTER_PARAMS.len();
const RACK_PARAMS: [ParamDescriptor; 11] = [
    choice(
        "bfx_effect",
        "Beat effect",
        &["Delay", "Echo", "Reverb", "Trans", "Flanger", "Phaser"],
        0.0,
    ),
    choice(
        "bfx_slot",
        "Beat effect on",
        &["1", "2", "3", "4", "Master"],
        0.0,
    ),
    choice("bfx_on", "Beat effect", &["Off", "On"], 0.0),
    position("bfx_level", "Beat effect level", 0.5),
    choice(
        "bfx_beats",
        "Beat effect beats",
        &["1/4", "1/2", "3/4", "1", "3/2", "2"],
        3.0,
    ),
    choice("bfx_band_low", "Beat effect low", &["Off", "On"], 1.0),
    choice("bfx_band_mid", "Beat effect mid", &["Off", "On"], 1.0),
    choice("bfx_band_hi", "Beat effect high", &["Off", "On"], 1.0),
    // The tempo tapped; 0 follows what plays in the slot.
    ParamDescriptor {
        max: 300.0,
        ..position("bfx_tempo", "Beat effect tempo", 0.0)
    },
    choice(
        "scfx_effect",
        "Sound colour",
        &["Off", "Filter", "Sweep", "Noise", "Dub echo"],
        0.0,
    ),
    position("scfx_parameter", "Sound colour parameter", 0.5),
];
/// The sound colour effects' settings: which key is lit, and PARAMETER.
pub(super) const COLOUR: usize = RACK + 9;
pub(super) const PARAMS: usize = RACK + RACK_PARAMS.len();

const fn db(
    id: &'static str,
    name: &'static str,
    min: f32,
    max: f32,
    default: f32,
) -> ParamDescriptor {
    ParamDescriptor {
        unit: Unit::Db,
        min,
        max,
        ..position(id, name, default)
    }
}

pub(super) const fn choice(
    id: &'static str,
    name: &'static str,
    labels: &'static [&'static str],
    default: f32,
) -> ParamDescriptor {
    ParamDescriptor {
        unit: Unit::None,
        max: (labels.len() - 1) as f32,
        curve: Curve::Stepped(labels.len() as u16),
        smoothing: Smoothing::None,
        labels,
        ..position(id, name, default)
    }
}

const fn filter_control(id: &'static str, name: &'static str) -> ParamDescriptor {
    ParamDescriptor {
        min: -1.0,
        unit: Unit::None,
        ..position(id, name, 0.0)
    }
}

const fn channel_params(
    ids: [&'static str; PARAMS_PER_STRIP],
) -> [ParamDescriptor; PARAMS_PER_STRIP] {
    [
        ParamDescriptor {
            id: ids[0],
            name: "Trim",
            unit: Unit::Db,
            min: -24.0,
            max: 12.0,
            default: 0.0,
            curve: Curve::Linear,
            smoothing: Smoothing::Linear { ms: FADE_MS },
            labels: &[],
        },
        position(ids[1], "Fader", 1.0),
        ParamDescriptor {
            id: ids[2],
            name: "Cue",
            curve: Curve::Stepped(2),
            smoothing: Smoothing::None,
            labels: &["Off", "On"],
            ..position(ids[2], "Cue", 0.0)
        },
        ParamDescriptor {
            id: ids[3],
            name: "Crossfader assign",
            unit: Unit::None,
            min: 0.0,
            max: 2.0,
            default: 1.0,
            curve: Curve::Stepped(3),
            smoothing: Smoothing::None,
            labels: &["A", "Thru", "B"],
        },
    ]
}

const fn position(id: &'static str, name: &'static str, default: f32) -> ParamDescriptor {
    ParamDescriptor {
        id,
        name,
        unit: Unit::Percent,
        min: 0.0,
        max: 1.0,
        default,
        curve: Curve::Linear,
        smoothing: Smoothing::Linear { ms: FADE_MS },
        labels: &[],
    }
}

const fn params() -> [ParamDescriptor; PARAMS] {
    let mut bank = [position("crossfader", "Crossfader", 0.5); PARAMS];
    let channels = [
        channel_params(["ch1_trim", "ch1_fader", "ch1_cue", "ch1_assign"]),
        channel_params(["ch2_trim", "ch2_fader", "ch2_cue", "ch2_assign"]),
        channel_params(["ch3_trim", "ch3_fader", "ch3_cue", "ch3_assign"]),
        channel_params(["ch4_trim", "ch4_fader", "ch4_cue", "ch4_assign"]),
    ];
    let mut i = 0;
    while i < CROSSFADE {
        bank[i] = channels[i / PARAMS_PER_STRIP][i % PARAMS_PER_STRIP];
        i += 1;
    }
    let mut i = 0;
    while i < CHANNELS {
        let [lo, mid, hi, filter, mute] = STRIP_IDS[i];
        let offset = STRIP_EFX + i * STRIP_EFX_LEN;
        bank[offset] = db(lo, "Low isolator", -27.0, 6.0, 0.0);
        bank[offset + 1] = db(mid, "Mid isolator", -27.0, 6.0, 0.0);
        bank[offset + 2] = db(hi, "High isolator", -27.0, 6.0, 0.0);
        bank[offset + 3] = filter_control(filter, "Filter");
        bank[offset + 4] = choice(mute, "Mute", &["Off", "On"], 0.0);
        i += 1;
    }
    let mut i = 0;
    while i < MASTER_PARAMS.len() {
        bank[MASTER + i] = MASTER_PARAMS[i];
        i += 1;
    }
    i = 0;
    while i < RACK_PARAMS.len() {
        bank[RACK + i] = RACK_PARAMS[i];
        i += 1;
    }
    bank
}

pub(super) const fn port(id: &'static str, name: &'static str) -> PortDescriptor {
    PortDescriptor {
        id,
        name,
        kind: PortKind::Audio,
        channels: 1,
    }
}

/// A source's tempo in BPM, 0 while it has none to say.
const fn tempo(id: &'static str, name: &'static str) -> PortDescriptor {
    PortDescriptor {
        kind: PortKind::Control,
        ..port(id, name)
    }
}

/// The mixer has program and cue outputs. Output protection is a later graph stage.
pub static DESCRIPTOR: ModuleDescriptor = ModuleDescriptor {
    id: "confu.clubmixer",
    name: "MX-1",
    version: 4,
    kind: ModuleKind::Mixer,
    params: &params(),
    inputs: &[
        port("ch1_l", "Channel 1 left"),
        port("ch1_r", "Channel 1 right"),
        port("ch2_l", "Channel 2 left"),
        port("ch2_r", "Channel 2 right"),
        port("ch3_l", "Channel 3 left"),
        port("ch3_r", "Channel 3 right"),
        port("ch4_l", "Channel 4 left"),
        port("ch4_r", "Channel 4 right"),
        port("mic", "Microphone"),
        tempo("ch1_tempo", "Channel 1 tempo"),
        tempo("ch2_tempo", "Channel 2 tempo"),
        tempo("ch3_tempo", "Channel 3 tempo"),
        tempo("ch4_tempo", "Channel 4 tempo"),
        tempo("tempo", "Leading tempo"),
    ],
    outputs: &[
        port("l", "Program left"),
        port("r", "Program right"),
        port("cue_l", "Cue left"),
        port("cue_r", "Cue right"),
        port("booth_l", "Booth left"),
        port("booth_r", "Booth right"),
        port("phones_l", "Headphones left"),
        port("phones_r", "Headphones right"),
    ],
    block: Block {
        family: Family::Utility,
        input: Some(Notch::Sound),
        output: Some(Notch::Sound),
        controls: &[
            "ch1_fader",
            "ch2_fader",
            "ch3_fader",
            "ch4_fader",
            "crossfader",
        ],
        pages: &[
            Page {
                name: "Channel 1",
                params: &[
                    "ch1_trim",
                    "ch1_fader",
                    "ch1_cue",
                    "ch1_assign",
                    "ch1_eq_low",
                    "ch1_eq_mid",
                    "ch1_eq_hi",
                    "ch1_filter",
                    "ch1_mute",
                ],
            },
            Page {
                name: "Channel 2",
                params: &[
                    "ch2_trim",
                    "ch2_fader",
                    "ch2_cue",
                    "ch2_assign",
                    "ch2_eq_low",
                    "ch2_eq_mid",
                    "ch2_eq_hi",
                    "ch2_filter",
                    "ch2_mute",
                ],
            },
            Page {
                name: "Channel 3",
                params: &[
                    "ch3_trim",
                    "ch3_fader",
                    "ch3_cue",
                    "ch3_assign",
                    "ch3_eq_low",
                    "ch3_eq_mid",
                    "ch3_eq_hi",
                    "ch3_filter",
                    "ch3_mute",
                ],
            },
            Page {
                name: "Channel 4",
                params: &[
                    "ch4_trim",
                    "ch4_fader",
                    "ch4_cue",
                    "ch4_assign",
                    "ch4_eq_low",
                    "ch4_eq_mid",
                    "ch4_eq_hi",
                    "ch4_filter",
                    "ch4_mute",
                ],
            },
            Page {
                name: "Crossfader",
                params: &["crossfader", "ch_curve", "xf_curve"],
            },
            Page {
                name: "Program",
                params: &[
                    "master_level",
                    "master_att",
                    "master_filter",
                    "booth_level",
                    "master_cue",
                ],
            },
            Page {
                name: "Microphone",
                params: &[
                    "mic",
                    "mic_level",
                    "mic_low_cut",
                    "mic_low",
                    "mic_hi",
                    "talk_over_mode",
                    "talk_over_depth",
                ],
            },
            Page {
                name: "Headphones",
                params: &["phones_level", "phones_mixing", "phones_mono"],
            },
            Page {
                name: "Beat effects",
                params: &[
                    "bfx_effect",
                    "bfx_slot",
                    "bfx_on",
                    "bfx_level",
                    "bfx_beats",
                    "bfx_tempo",
                    "bfx_band_low",
                    "bfx_band_mid",
                    "bfx_band_hi",
                ],
            },
            Page {
                name: "Sound colour",
                params: &["scfx_effect", "scfx_parameter"],
            },
        ],
    },
};
