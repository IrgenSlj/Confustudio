//! The EQ's params and its descriptor: every band's four, the output, the
//! dynamics, then the part of the sound each band works on.

use confu_sdk::{
    Block, Curve, Family, ModuleDescriptor, ModuleKind, Notch, Page, ParamDescriptor,
    PortDescriptor, PortKind, Smoothing, Unit,
};

use super::{BANDS, DYN_BASE, Kind, OUTPUT, PART_BASE, PER_BAND, RANGE_DB};

macro_rules! band {
    ($n:literal, $kind:expr, $freq:expr, $q:expr) => {
        [
            ParamDescriptor {
                id: concat!("b", $n, "_on"),
                name: concat!("Band ", $n),
                unit: Unit::None,
                min: 0.0,
                max: 1.0,
                default: 0.0,
                curve: Curve::Stepped(2),
                smoothing: Smoothing::None,
                labels: &["Off", "On"],
            },
            ParamDescriptor {
                id: concat!("b", $n, "_freq"),
                name: concat!("Band ", $n, " Freq"),
                unit: Unit::Hz,
                min: 20.0,
                max: 20_000.0,
                default: $freq,
                curve: Curve::Exponential,
                smoothing: Smoothing::None,
                labels: &[],
            },
            match $kind {
                Kind::LowCut | Kind::HighCut => ParamDescriptor {
                    id: concat!("b", $n, "_slope"),
                    name: concat!("Band ", $n, " Slope"),
                    unit: Unit::None,
                    min: 0.0,
                    max: 2.0,
                    default: 1.0,
                    curve: Curve::Stepped(3),
                    smoothing: Smoothing::None,
                    labels: &["12 dB", "24 dB", "48 dB"],
                },
                _ => ParamDescriptor {
                    id: concat!("b", $n, "_gain"),
                    name: concat!("Band ", $n, " Gain"),
                    unit: Unit::Db,
                    min: -RANGE_DB,
                    max: RANGE_DB,
                    default: 0.0,
                    curve: Curve::Linear,
                    smoothing: Smoothing::None,
                    labels: &[],
                },
            },
            ParamDescriptor {
                id: concat!("b", $n, "_q"),
                name: concat!("Band ", $n, " Q"),
                unit: Unit::None,
                min: 0.1,
                max: 18.0,
                default: $q,
                curve: Curve::Exponential,
                smoothing: Smoothing::None,
                labels: &[],
            },
        ]
    };
}

const fn flatten(
    bands: [[ParamDescriptor; PER_BAND]; BANDS],
    output: ParamDescriptor,
) -> [ParamDescriptor; OUTPUT + 1] {
    let mut out = [output; OUTPUT + 1];
    let mut b = 0;
    while b < BANDS {
        let mut p = 0;
        while p < PER_BAND {
            out[b * PER_BAND + p] = bands[b][p];
            p += 1;
        }
        b += 1;
    }
    out
}

const STATIC: [ParamDescriptor; OUTPUT + 1] = flatten(
    [
        band!("1", Kind::LowCut, 30.0, core::f32::consts::FRAC_1_SQRT_2),
        band!("2", Kind::LowShelf, 100.0, core::f32::consts::FRAC_1_SQRT_2),
        band!("3", Kind::Bell, 250.0, 1.0),
        band!("4", Kind::Bell, 800.0, 1.0),
        band!("5", Kind::Bell, 2_500.0, 1.0),
        band!("6", Kind::Bell, 6_000.0, 1.0),
        band!(
            "7",
            Kind::HighShelf,
            8_000.0,
            core::f32::consts::FRAC_1_SQRT_2
        ),
        band!(
            "8",
            Kind::HighCut,
            18_000.0,
            core::f32::consts::FRAC_1_SQRT_2
        ),
    ],
    ParamDescriptor {
        id: "output",
        name: "Output",
        unit: Unit::Db,
        min: -RANGE_DB,
        max: RANGE_DB,
        default: 0.0,
        curve: Curve::Linear,
        smoothing: Smoothing::Exponential { ms: 20.0 },
        labels: &[],
    },
);

macro_rules! dynamics {
    ($n:literal) => {
        [
            ParamDescriptor {
                id: concat!("b", $n, "_dyn"),
                name: concat!("Band ", $n, " Dyn"),
                unit: Unit::Db,
                min: -RANGE_DB,
                max: RANGE_DB,
                default: 0.0,
                curve: Curve::Linear,
                smoothing: Smoothing::None,
                labels: &[],
            },
            ParamDescriptor {
                id: concat!("b", $n, "_thresh"),
                name: concat!("Band ", $n, " Thresh"),
                unit: Unit::Db,
                min: -60.0,
                max: 0.0,
                default: -30.0,
                curve: Curve::Linear,
                smoothing: Smoothing::None,
                labels: &[],
            },
        ]
    };
}

const DYNAMICS: [[ParamDescriptor; 2]; 6] = [
    dynamics!("2"),
    dynamics!("3"),
    dynamics!("4"),
    dynamics!("5"),
    dynamics!("6"),
    dynamics!("7"),
];

const fn with_dynamics() -> [ParamDescriptor; PART_BASE] {
    let mut out = [STATIC[0]; PART_BASE];
    let mut i = 0;
    while i < DYN_BASE {
        out[i] = STATIC[i];
        i += 1;
    }
    let mut b = 0;
    while b < 6 {
        out[DYN_BASE + 2 * b] = DYNAMICS[b][0];
        out[DYN_BASE + 2 * b + 1] = DYNAMICS[b][1];
        b += 1;
    }
    out
}

macro_rules! parts {
    ($($n:literal)*) => {
        [$(ParamDescriptor {
            id: concat!("b", $n, "_part"),
            name: concat!("Band ", $n, " Part"),
            unit: Unit::None,
            min: 0.0,
            max: 2.0,
            default: 0.0,
            curve: Curve::Stepped(3),
            smoothing: Smoothing::None,
            labels: &["Stereo", "Mid", "Side"],
        },)*]
    };
}

pub(super) const PARAMS: [ParamDescriptor; PART_BASE + BANDS] = {
    let (first, parts) = (with_dynamics(), parts!("1" "2" "3" "4" "5" "6" "7" "8"));
    let mut out = [parts[0]; PART_BASE + BANDS];
    let mut i = 0;
    while i < out.len() {
        out[i] = if i < PART_BASE {
            first[i]
        } else {
            parts[i - PART_BASE]
        };
        i += 1;
    }
    out
};

const fn port(id: &'static str, name: &'static str) -> PortDescriptor {
    PortDescriptor {
        id,
        name,
        kind: PortKind::Audio,
        channels: 1,
    }
}

const PORTS: [PortDescriptor; 2] = [port("l", "Left"), port("r", "Right")];

/// Descriptor for `confu.eq`.
pub static DESCRIPTOR: ModuleDescriptor = ModuleDescriptor {
    id: "confu.eq",
    name: "Fabulous EQ",
    version: 3,
    kind: ModuleKind::Effect,
    params: &PARAMS,
    inputs: &PORTS,
    outputs: &PORTS,
    block: Block {
        family: Family::Effect,
        input: Some(Notch::Sound),
        output: Some(Notch::Sound),
        // The pedal face is the curve; these are its fallback knobs.
        controls: &["b4_freq", "b4_gain", "b4_q", "output"],
        pages: &[
            Page {
                name: "Low",
                params: &[
                    "b1_on", "b1_freq", "b1_slope", "b1_q", "b2_on", "b2_freq", "b2_gain", "b2_q",
                    "b3_on", "b3_freq", "b3_gain", "b3_q", "b4_on", "b4_freq", "b4_gain", "b4_q",
                ],
            },
            Page {
                name: "High",
                params: &[
                    "b5_on", "b5_freq", "b5_gain", "b5_q", "b6_on", "b6_freq", "b6_gain", "b6_q",
                    "b7_on", "b7_freq", "b7_gain", "b7_q", "b8_on", "b8_freq", "b8_slope", "b8_q",
                ],
            },
            Page {
                name: "Dynamics",
                params: &[
                    "b2_dyn",
                    "b2_thresh",
                    "b3_dyn",
                    "b3_thresh",
                    "b4_dyn",
                    "b4_thresh",
                    "b5_dyn",
                    "b5_thresh",
                    "b6_dyn",
                    "b6_thresh",
                    "b7_dyn",
                    "b7_thresh",
                ],
            },
            Page {
                name: "Mid/Side",
                params: &[
                    "b1_part", "b2_part", "b3_part", "b4_part", "b5_part", "b6_part", "b7_part",
                    "b8_part",
                ],
            },
            Page {
                name: "Output",
                params: &["output"],
            },
        ],
    },
};
