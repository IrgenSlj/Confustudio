//! `confu.mixer`: sixteen mono or stereo channels to a stereo bus plus eight
//! mono sends (A–H), one per return channel.
//!
//! Per channel: gain (dB), pan, mute, solo, sends A–H,
//! and a three-band console EQ (low shelf, mid bell, high shelf, each with
//! a sweepable frequency; the bell's width is adjustable) before the fader. Sends are post-fader. If any channel is soloed,
//! unsoloed channels are silent. Every gain change, including mute, solo and
//! EQ, is smoothed, so nothing clicks. A band resting at 0 dB is skipped, so
//! a flat channel is bit-exact with no EQ at all. After the EQ, one FILTER
//! knob sweeps a low-pass (left of centre) or a high-pass (right); at the
//! centre it is skipped too.
//!
//! Pan is constant power on a mono channel (−3 dB per side at centre) and a
//! balance on a stereo channel: centre passes both sides at unity, and
//! turning the knob only lowers the opposite side, never boosts.
//!
//! A stereo channel can be marked *mono-origin* (module data, see
//! [`Mixer::write_data`]): a mono voice that became stereo through its
//! inserts. It keeps the mono pan law, so adding a pedal never changes the
//! level, and panning folds the far side into the near one, so hard left
//! carries the whole signal (a dual-mono input is bit-exact with the mono
//! channel).

use confu_dsp::{
    eq::{Band, Coefs, Shape},
    math,
    smooth::OnePole,
};
use confu_sdk::{
    Block, Curve, Family, Module, ModuleDescriptor, ModuleKind, Notch, Page, ParamDescriptor,
    PortDescriptor, PortKind, PrepareContext, ProcessContext, Smoothing, Unit,
};

/// Channels.
pub const CHANNELS: usize = 16;
/// Params per channel, in order: gain, pan, mute, solo, send_a, send_b,
/// eq_low, eq_mid, eq_mid_freq, eq_high, eq_low_freq, eq_mid_q,
/// eq_high_freq, bus, filter, send_c … send_h (v10 appended them, so the
/// first fifteen keep their places).
pub const PER_CHANNEL: usize = 21;
/// Post-fader sends per channel and group, one per return channel.
pub const SENDS: usize = 8;
/// Send letters, in send order.
pub const SEND_LETTERS: [&str; SENDS] = ["a", "b", "c", "d", "e", "f", "g", "h"];
/// Outputs per destination (the main sum or a group bus): left, right,
/// then the sends.
pub const STRIDE: usize = 2 + SENDS;
/// Group buses a channel can be routed to instead of the main sum.
pub const BUSES: usize = 4;
/// Display labels of the output switch: the main sum, then buses A–D.
pub const BUS_LABELS: [&str; BUSES + 1] = ["Main", "A", "B", "C", "D"];

const GAIN: usize = 0;
const PAN: usize = 1;
const MUTE: usize = 2;
const SOLO: usize = 3;
const SEND_A: usize = 4;
#[cfg(test)]
const SEND_B: usize = 5;
/// Each send's param, in send order.
const SEND_PARAMS: [usize; SENDS] = [SEND_A, 5, 15, 16, 17, 18, 19, 20];
const EQ_LOW: usize = 6;
const EQ_MID: usize = 7;
const EQ_MID_FREQ: usize = 8;
const EQ_HIGH: usize = 9;
const EQ_LOW_FREQ: usize = 10;
const EQ_MID_Q: usize = 11;
const EQ_HIGH_FREQ: usize = 12;
const BUS: usize = 13;
const FILTER: usize = 14;

/// The filter's low-pass corner at full left, and high-pass corner at full right.
pub const FILTER_LOW_HZ: f32 = 80.0;
/// See [`FILTER_LOW_HZ`].
pub const FILTER_HIGH_HZ: f32 = 8_000.0;
/// The filter's quality: a slight lift at the corner, like a DJ filter.
pub const FILTER_Q: f32 = 1.0;
/// Half-width of the filter knob's off zone around the centre, so a knob
/// dragged back by hand switches the filter off.
pub const FILTER_DEAD: f32 = 0.03;

/// Default low shelf corner.
pub const LOW_HZ: f32 = 120.0;
/// Default high shelf corner.
pub const HIGH_HZ: f32 = 8_000.0;
/// Shelf quality: Butterworth, no overshoot.
pub const SHELF_Q: f32 = core::f32::consts::FRAC_1_SQRT_2;
/// Default mid bell quality: broad and musical, like a console's mid.
pub const MID_Q: f32 = 0.8;
/// EQ coefficients are recomputed this often while a band moves.
const EQ_CHUNK: usize = 16;
/// Range of each EQ band, in dB either way.
pub const EQ_RANGE_DB: f32 = 15.0;

/// Gain smoothing time constant.
const SMOOTH_MS: f32 = 8.0;

macro_rules! channel {
    ($n:literal) => {
        [
            ParamDescriptor {
                id: concat!("ch", $n, "_gain"),
                name: concat!("Ch ", $n, " Gain"),
                unit: Unit::Db,
                min: -60.0,
                max: 12.0,
                default: 0.0,
                curve: Curve::Fader,
                smoothing: Smoothing::Exponential { ms: SMOOTH_MS },
                labels: &[],
            },
            ParamDescriptor {
                id: concat!("ch", $n, "_pan"),
                name: concat!("Ch ", $n, " Pan"),
                unit: Unit::None,
                min: -1.0,
                max: 1.0,
                default: 0.0,
                curve: Curve::Linear,
                smoothing: Smoothing::Exponential { ms: SMOOTH_MS },
                labels: &[],
            },
            ParamDescriptor {
                id: concat!("ch", $n, "_mute"),
                name: concat!("Ch ", $n, " Mute"),
                unit: Unit::None,
                min: 0.0,
                max: 1.0,
                default: 0.0,
                curve: Curve::Stepped(2),
                smoothing: Smoothing::None,
                labels: &[],
            },
            ParamDescriptor {
                id: concat!("ch", $n, "_solo"),
                name: concat!("Ch ", $n, " Solo"),
                unit: Unit::None,
                min: 0.0,
                max: 1.0,
                default: 0.0,
                curve: Curve::Stepped(2),
                smoothing: Smoothing::None,
                labels: &[],
            },
            ParamDescriptor {
                id: concat!("ch", $n, "_send_a"),
                name: concat!("Ch ", $n, " Send A"),
                unit: Unit::Percent,
                min: 0.0,
                max: 1.0,
                default: 0.0,
                curve: Curve::Fader,
                smoothing: Smoothing::Exponential { ms: SMOOTH_MS },
                labels: &[],
            },
            ParamDescriptor {
                id: concat!("ch", $n, "_send_b"),
                name: concat!("Ch ", $n, " Send B"),
                unit: Unit::Percent,
                min: 0.0,
                max: 1.0,
                default: 0.0,
                curve: Curve::Fader,
                smoothing: Smoothing::Exponential { ms: SMOOTH_MS },
                labels: &[],
            },
            ParamDescriptor {
                id: concat!("ch", $n, "_eq_low"),
                name: concat!("Ch ", $n, " Low"),
                unit: Unit::Db,
                min: -EQ_RANGE_DB,
                max: EQ_RANGE_DB,
                default: 0.0,
                curve: Curve::Linear,
                smoothing: Smoothing::Exponential { ms: SMOOTH_MS },
                labels: &[],
            },
            ParamDescriptor {
                id: concat!("ch", $n, "_eq_mid"),
                name: concat!("Ch ", $n, " Mid"),
                unit: Unit::Db,
                min: -EQ_RANGE_DB,
                max: EQ_RANGE_DB,
                default: 0.0,
                curve: Curve::Linear,
                smoothing: Smoothing::Exponential { ms: SMOOTH_MS },
                labels: &[],
            },
            ParamDescriptor {
                id: concat!("ch", $n, "_eq_mid_freq"),
                name: concat!("Ch ", $n, " Mid Freq"),
                unit: Unit::Hz,
                min: 200.0,
                max: 6_000.0,
                default: 1_000.0,
                curve: Curve::Exponential,
                smoothing: Smoothing::Exponential { ms: SMOOTH_MS },
                labels: &[],
            },
            ParamDescriptor {
                id: concat!("ch", $n, "_eq_high"),
                name: concat!("Ch ", $n, " High"),
                unit: Unit::Db,
                min: -EQ_RANGE_DB,
                max: EQ_RANGE_DB,
                default: 0.0,
                curve: Curve::Linear,
                smoothing: Smoothing::Exponential { ms: SMOOTH_MS },
                labels: &[],
            },
            ParamDescriptor {
                id: concat!("ch", $n, "_eq_low_freq"),
                name: concat!("Ch ", $n, " Low Freq"),
                unit: Unit::Hz,
                min: 30.0,
                max: 450.0,
                default: LOW_HZ,
                curve: Curve::Exponential,
                smoothing: Smoothing::Exponential { ms: SMOOTH_MS },
                labels: &[],
            },
            ParamDescriptor {
                id: concat!("ch", $n, "_eq_mid_q"),
                name: concat!("Ch ", $n, " Mid Q"),
                unit: Unit::None,
                min: 0.3,
                max: 6.0,
                default: MID_Q,
                curve: Curve::Exponential,
                smoothing: Smoothing::Exponential { ms: SMOOTH_MS },
                labels: &[],
            },
            ParamDescriptor {
                id: concat!("ch", $n, "_eq_high_freq"),
                name: concat!("Ch ", $n, " High Freq"),
                unit: Unit::Hz,
                min: 1_500.0,
                max: 16_000.0,
                default: HIGH_HZ,
                curve: Curve::Exponential,
                smoothing: Smoothing::Exponential { ms: SMOOTH_MS },
                labels: &[],
            },
            ParamDescriptor {
                id: concat!("ch", $n, "_bus"),
                name: concat!("Ch ", $n, " Output"),
                unit: Unit::None,
                min: 0.0,
                max: BUSES as f32,
                default: 0.0,
                curve: Curve::Stepped(BUSES as u16 + 1),
                smoothing: Smoothing::None,
                labels: &BUS_LABELS,
            },
            ParamDescriptor {
                id: concat!("ch", $n, "_filter"),
                name: concat!("Ch ", $n, " Filter"),
                unit: Unit::None,
                min: -1.0,
                max: 1.0,
                default: 0.0,
                curve: Curve::Linear,
                smoothing: Smoothing::Exponential { ms: SMOOTH_MS },
                labels: &[],
            },
            ParamDescriptor {
                id: concat!("ch", $n, "_send_c"),
                name: concat!("Ch ", $n, " Send C"),
                unit: Unit::Percent,
                min: 0.0,
                max: 1.0,
                default: 0.0,
                curve: Curve::Fader,
                smoothing: Smoothing::Exponential { ms: SMOOTH_MS },
                labels: &[],
            },
            ParamDescriptor {
                id: concat!("ch", $n, "_send_d"),
                name: concat!("Ch ", $n, " Send D"),
                unit: Unit::Percent,
                min: 0.0,
                max: 1.0,
                default: 0.0,
                curve: Curve::Fader,
                smoothing: Smoothing::Exponential { ms: SMOOTH_MS },
                labels: &[],
            },
            ParamDescriptor {
                id: concat!("ch", $n, "_send_e"),
                name: concat!("Ch ", $n, " Send E"),
                unit: Unit::Percent,
                min: 0.0,
                max: 1.0,
                default: 0.0,
                curve: Curve::Fader,
                smoothing: Smoothing::Exponential { ms: SMOOTH_MS },
                labels: &[],
            },
            ParamDescriptor {
                id: concat!("ch", $n, "_send_f"),
                name: concat!("Ch ", $n, " Send F"),
                unit: Unit::Percent,
                min: 0.0,
                max: 1.0,
                default: 0.0,
                curve: Curve::Fader,
                smoothing: Smoothing::Exponential { ms: SMOOTH_MS },
                labels: &[],
            },
            ParamDescriptor {
                id: concat!("ch", $n, "_send_g"),
                name: concat!("Ch ", $n, " Send G"),
                unit: Unit::Percent,
                min: 0.0,
                max: 1.0,
                default: 0.0,
                curve: Curve::Fader,
                smoothing: Smoothing::Exponential { ms: SMOOTH_MS },
                labels: &[],
            },
            ParamDescriptor {
                id: concat!("ch", $n, "_send_h"),
                name: concat!("Ch ", $n, " Send H"),
                unit: Unit::Percent,
                min: 0.0,
                max: 1.0,
                default: 0.0,
                curve: Curve::Fader,
                smoothing: Smoothing::Exponential { ms: SMOOTH_MS },
                labels: &[],
            },
        ]
    };
}

const fn flatten(
    ch: [[ParamDescriptor; PER_CHANNEL]; CHANNELS],
) -> [ParamDescriptor; CHANNELS * PER_CHANNEL] {
    let mut out = [ch[0][0]; CHANNELS * PER_CHANNEL];
    let mut i = 0;
    while i < CHANNELS * PER_CHANNEL {
        out[i] = ch[i / PER_CHANNEL][i % PER_CHANNEL];
        i += 1;
    }
    out
}

static PARAMS: [ParamDescriptor; CHANNELS * PER_CHANNEL] = flatten([
    channel!(1),
    channel!(2),
    channel!(3),
    channel!(4),
    channel!(5),
    channel!(6),
    channel!(7),
    channel!(8),
    channel!(9),
    channel!(10),
    channel!(11),
    channel!(12),
    channel!(13),
    channel!(14),
    channel!(15),
    channel!(16),
]);

const fn port(id: &'static str, name: &'static str) -> PortDescriptor {
    PortDescriptor {
        id,
        name,
        kind: PortKind::Audio,
        channels: 1,
    }
}

const INPUTS: [PortDescriptor; 3 * CHANNELS] = [
    port("ch1", "Ch 1"),
    port("ch2", "Ch 2"),
    port("ch3", "Ch 3"),
    port("ch4", "Ch 4"),
    port("ch5", "Ch 5"),
    port("ch6", "Ch 6"),
    port("ch7", "Ch 7"),
    port("ch8", "Ch 8"),
    port("ch9", "Ch 9"),
    port("ch10", "Ch 10"),
    port("ch11", "Ch 11"),
    port("ch12", "Ch 12"),
    port("ch13", "Ch 13"),
    port("ch14", "Ch 14"),
    port("ch15", "Ch 15"),
    port("ch16", "Ch 16"),
    port("ch1_l", "Ch 1 Left"),
    port("ch1_r", "Ch 1 Right"),
    port("ch2_l", "Ch 2 Left"),
    port("ch2_r", "Ch 2 Right"),
    port("ch3_l", "Ch 3 Left"),
    port("ch3_r", "Ch 3 Right"),
    port("ch4_l", "Ch 4 Left"),
    port("ch4_r", "Ch 4 Right"),
    port("ch5_l", "Ch 5 Left"),
    port("ch5_r", "Ch 5 Right"),
    port("ch6_l", "Ch 6 Left"),
    port("ch6_r", "Ch 6 Right"),
    port("ch7_l", "Ch 7 Left"),
    port("ch7_r", "Ch 7 Right"),
    port("ch8_l", "Ch 8 Left"),
    port("ch8_r", "Ch 8 Right"),
    port("ch9_l", "Ch 9 Left"),
    port("ch9_r", "Ch 9 Right"),
    port("ch10_l", "Ch 10 Left"),
    port("ch10_r", "Ch 10 Right"),
    port("ch11_l", "Ch 11 Left"),
    port("ch11_r", "Ch 11 Right"),
    port("ch12_l", "Ch 12 Left"),
    port("ch12_r", "Ch 12 Right"),
    port("ch13_l", "Ch 13 Left"),
    port("ch13_r", "Ch 13 Right"),
    port("ch14_l", "Ch 14 Left"),
    port("ch14_r", "Ch 14 Right"),
    port("ch15_l", "Ch 15 Left"),
    port("ch15_r", "Ch 15 Right"),
    port("ch16_l", "Ch 16 Left"),
    port("ch16_r", "Ch 16 Right"),
];

const OUTPUTS: [PortDescriptor; STRIDE * (1 + BUSES)] = [
    port("l", "Left"),
    port("r", "Right"),
    port("send_a", "Send A"),
    port("send_b", "Send B"),
    port("send_c", "Send C"),
    port("send_d", "Send D"),
    port("send_e", "Send E"),
    port("send_f", "Send F"),
    port("send_g", "Send G"),
    port("send_h", "Send H"),
    port("bus_a_l", "Bus A Left"),
    port("bus_a_r", "Bus A Right"),
    port("bus_a_send_a", "Bus A Send A"),
    port("bus_a_send_b", "Bus A Send B"),
    port("bus_a_send_c", "Bus A Send C"),
    port("bus_a_send_d", "Bus A Send D"),
    port("bus_a_send_e", "Bus A Send E"),
    port("bus_a_send_f", "Bus A Send F"),
    port("bus_a_send_g", "Bus A Send G"),
    port("bus_a_send_h", "Bus A Send H"),
    port("bus_b_l", "Bus B Left"),
    port("bus_b_r", "Bus B Right"),
    port("bus_b_send_a", "Bus B Send A"),
    port("bus_b_send_b", "Bus B Send B"),
    port("bus_b_send_c", "Bus B Send C"),
    port("bus_b_send_d", "Bus B Send D"),
    port("bus_b_send_e", "Bus B Send E"),
    port("bus_b_send_f", "Bus B Send F"),
    port("bus_b_send_g", "Bus B Send G"),
    port("bus_b_send_h", "Bus B Send H"),
    port("bus_c_l", "Bus C Left"),
    port("bus_c_r", "Bus C Right"),
    port("bus_c_send_a", "Bus C Send A"),
    port("bus_c_send_b", "Bus C Send B"),
    port("bus_c_send_c", "Bus C Send C"),
    port("bus_c_send_d", "Bus C Send D"),
    port("bus_c_send_e", "Bus C Send E"),
    port("bus_c_send_f", "Bus C Send F"),
    port("bus_c_send_g", "Bus C Send G"),
    port("bus_c_send_h", "Bus C Send H"),
    port("bus_d_l", "Bus D Left"),
    port("bus_d_r", "Bus D Right"),
    port("bus_d_send_a", "Bus D Send A"),
    port("bus_d_send_b", "Bus D Send B"),
    port("bus_d_send_c", "Bus D Send C"),
    port("bus_d_send_d", "Bus D Send D"),
    port("bus_d_send_e", "Bus D Send E"),
    port("bus_d_send_f", "Bus D Send F"),
    port("bus_d_send_g", "Bus D Send G"),
    port("bus_d_send_h", "Bus D Send H"),
];

/// The output port IDs of a group bus, zero based (A = 0): left, right,
/// sends A–H. Its members' sends go to the group, not the returns, so
/// the group's fader and mute govern everything its members make.
pub fn bus_ports(bus: usize) -> Option<[&'static str; STRIDE]> {
    (bus < BUSES).then(|| core::array::from_fn(|i| OUTPUTS[STRIDE * (bus + 1) + i].id))
}

/// The main output port of a send, zero based (A = 0).
pub fn send_port(send: usize) -> Option<&'static str> {
    (send < SENDS).then(|| OUTPUTS[2 + send].id)
}

macro_rules! page {
    ($n:literal) => {
        Page {
            name: concat!("Ch ", $n),
            params: &[
                concat!("ch", $n, "_gain"),
                concat!("ch", $n, "_pan"),
                concat!("ch", $n, "_mute"),
                concat!("ch", $n, "_solo"),
                concat!("ch", $n, "_send_a"),
                concat!("ch", $n, "_send_b"),
                concat!("ch", $n, "_eq_low"),
                concat!("ch", $n, "_eq_mid"),
                concat!("ch", $n, "_eq_mid_freq"),
                concat!("ch", $n, "_eq_high"),
                concat!("ch", $n, "_eq_low_freq"),
                concat!("ch", $n, "_eq_mid_q"),
                concat!("ch", $n, "_eq_high_freq"),
                concat!("ch", $n, "_bus"),
                concat!("ch", $n, "_filter"),
                concat!("ch", $n, "_send_c"),
                concat!("ch", $n, "_send_d"),
                concat!("ch", $n, "_send_e"),
                concat!("ch", $n, "_send_f"),
                concat!("ch", $n, "_send_g"),
                concat!("ch", $n, "_send_h"),
            ],
        }
    };
}

/// Descriptor for `confu.mixer`.
pub static DESCRIPTOR: ModuleDescriptor = ModuleDescriptor {
    id: "confu.mixer",
    name: "Mixer",
    version: 10,
    kind: ModuleKind::Mixer,
    params: &PARAMS,
    inputs: &INPUTS,
    outputs: &OUTPUTS,
    block: Block {
        family: Family::Utility,
        input: Some(Notch::Sound),
        output: Some(Notch::Sound),
        controls: &[
            "ch1_gain", "ch2_gain", "ch3_gain", "ch4_gain", "ch5_gain", "ch6_gain", "ch7_gain",
            "ch8_gain",
        ],
        pages: &[
            page!(1),
            page!(2),
            page!(3),
            page!(4),
            page!(5),
            page!(6),
            page!(7),
            page!(8),
            page!(9),
            page!(10),
            page!(11),
            page!(12),
            page!(13),
            page!(14),
            page!(15),
            page!(16),
        ],
    },
};

/// Smoothed linear gains of one channel: mono left, mono right, stereo
/// left, stereo right; then how much of the right side a mono-origin
/// channel folds into the left, and the left into the right.
#[derive(Clone, Copy, Debug)]
struct Strip {
    gains: [OnePole; 6],
    /// Post-fader send gains, A–H.
    sends: [OnePole; SENDS],
    /// Where the fader and pan go: 0 the main sum, 1.. a group bus.
    route: usize,
    /// The route asked for; differs from `route` while switching.
    next: usize,
    /// Samples into a route switch: the channel fades out over
    /// [`SWITCH`] samples, moves, and fades back in, so it never clicks.
    switching: Option<usize>,
}

/// Length of each half of a route switch (~5 ms at 48 kHz).
const SWITCH: usize = 256;

impl Strip {
    const NEW: Self = Self {
        gains: [OnePole::new(0.0); 6],
        sends: [OnePole::new(0.0); SENDS],
        route: 0,
        next: 0,
        switching: None,
    };

    /// Gain of the route-switch fade at `pos` samples in.
    fn fade(pos: usize) -> f32 {
        let half = SWITCH as f32;
        if pos < SWITCH {
            1.0 - pos as f32 / half
        } else {
            ((pos - SWITCH) as f32 / half).min(1.0)
        }
    }
}

fn route(params: &[f32], ch: usize) -> usize {
    let v = params[ch * PER_CHANNEL + BUS];
    if v.is_finite() {
        ((v.max(0.0) + 0.5) as usize).min(BUSES)
    } else {
        0
    }
}

/// One channel's EQ settings: gains in dB, frequencies in Hz.
#[derive(Clone, Copy, Debug, PartialEq)]
pub struct EqSettings {
    /// Low shelf gain.
    pub low: f32,
    /// Mid bell gain.
    pub mid: f32,
    /// Mid bell centre.
    pub mid_freq: f32,
    /// High shelf gain.
    pub high: f32,
    /// Low shelf corner.
    pub low_freq: f32,
    /// Mid bell quality.
    pub mid_q: f32,
    /// High shelf corner.
    pub high_freq: f32,
    /// Filter sweep: below zero a low-pass, above zero a high-pass, zero off.
    pub filter: f32,
}

impl EqSettings {
    /// Flat, at the default frequencies.
    pub const FLAT: Self = Self {
        low: 0.0,
        mid: 0.0,
        mid_freq: 1_000.0,
        high: 0.0,
        low_freq: LOW_HZ,
        mid_q: MID_Q,
        high_freq: HIGH_HZ,
        filter: 0.0,
    };

    const fn to_array(self) -> [f32; 8] {
        [
            self.low,
            self.mid,
            self.mid_freq,
            self.high,
            self.low_freq,
            self.mid_q,
            self.high_freq,
            self.filter,
        ]
    }

    const fn from_array(a: [f32; 8]) -> Self {
        Self {
            low: a[0],
            mid: a[1],
            mid_freq: a[2],
            high: a[3],
            low_freq: a[4],
            mid_q: a[5],
            high_freq: a[6],
            filter: a[7],
        }
    }

    /// The filter's coefficients: flat at the centre.
    fn filter_coefs(self, sample_rate: f32) -> Coefs {
        let raw = self.filter.clamp(-1.0, 1.0);
        // The sweep starts at the edge of the off zone, so it is continuous.
        let f = raw.signum() * ((raw.abs() - FILTER_DEAD).max(0.0) / (1.0 - FILTER_DEAD));
        if f < 0.0 {
            let hz = 20_000.0 * math::pow(FILTER_LOW_HZ / 20_000.0, -f);
            Coefs::new(Shape::LowPass, hz, FILTER_Q, 0.0, sample_rate)
        } else if f > 0.0 {
            let hz = 20.0 * math::pow(FILTER_HIGH_HZ / 20.0, f);
            Coefs::new(Shape::HighPass, hz, FILTER_Q, 0.0, sample_rate)
        } else {
            Coefs::FLAT
        }
    }

    /// The three bands' coefficients (low shelf, bell, high shelf), then the filter's.
    fn coefs(self, sample_rate: f32) -> [Coefs; 4] {
        [
            Coefs::new(
                Shape::LowShelf,
                self.low_freq,
                SHELF_Q,
                self.low,
                sample_rate,
            ),
            Coefs::new(
                Shape::Bell,
                self.mid_freq,
                self.mid_q,
                self.mid,
                sample_rate,
            ),
            Coefs::new(
                Shape::HighShelf,
                self.high_freq,
                SHELF_Q,
                self.high,
                sample_rate,
            ),
            self.filter_coefs(sample_rate),
        ]
    }

    /// Exact response at `freq_hz`, in dB: the curve the mixer draws.
    pub fn response_db(self, freq_hz: f32, sample_rate: f32) -> f32 {
        Self::eval_response(&self.coefs(sample_rate), freq_hz, sample_rate)
    }

    /// Gets the exact response across a set of frequencies, reusing one
    /// set of filter coefficients and evaluating the same curve as the DSP.
    pub fn response_curve(
        self,
        frequencies: impl IntoIterator<Item = f32>,
        sample_rate: f32,
    ) -> impl Iterator<Item = f32> {
        let coefficients = self.coefs(sample_rate);
        frequencies
            .into_iter()
            .map(move |freq_hz| Self::eval_response(&coefficients, freq_hz, sample_rate))
    }

    fn eval_response(coefs: &[Coefs; 4], freq_hz: f32, sample_rate: f32) -> f32 {
        coefs
            .iter()
            .map(|c| c.response_db(freq_hz, sample_rate))
            .sum()
    }
}

/// One channel's EQ: smoothed settings (in [`EqSettings`] order), the
/// coefficients they give, and filter state for left and right.
#[derive(Clone, Copy, Debug)]
struct ChannelEq {
    settings: [OnePole; 8],
    coefs: [Coefs; 4],
    bands: [[Band; 4]; 2],
    /// Settings the coefficients were computed from.
    computed: [f32; 8],
}

impl ChannelEq {
    const NEW: Self = Self {
        settings: {
            let flat = EqSettings::FLAT.to_array();
            let mut s = [OnePole::new(0.0); 8];
            let mut i = 0;
            while i < 8 {
                s[i] = OnePole::new(flat[i]);
                i += 1;
            }
            s
        },
        coefs: [Coefs::FLAT; 4],
        bands: [[Band::ZERO; 4]; 2],
        computed: EqSettings::FLAT.to_array(),
    };

    fn targets(params: &[f32], ch: usize) -> [f32; 8] {
        let p = &params[ch * PER_CHANNEL..(ch + 1) * PER_CHANNEL];
        [
            p[EQ_LOW],
            p[EQ_MID],
            p[EQ_MID_FREQ],
            p[EQ_HIGH],
            p[EQ_LOW_FREQ],
            p[EQ_MID_Q],
            p[EQ_HIGH_FREQ],
            p[FILTER],
        ]
    }

    /// Recomputes coefficients if the settings moved; resets the state of a
    /// band that just went flat, so it restarts cleanly.
    fn update(&mut self, sample_rate: f32) {
        let now = self.settings.map(|s| s.value());
        if now == self.computed {
            return;
        }
        self.computed = now;
        let next = EqSettings::from_array(now).coefs(sample_rate);
        for (band, c) in next.iter().enumerate() {
            if c.is_flat() {
                for side in &mut self.bands {
                    side[band].reset();
                }
            }
        }
        self.coefs = next;
    }

    #[inline]
    fn tick(&mut self, side: usize, mut x: f32) -> f32 {
        for (band, c) in self.bands[side].iter_mut().zip(&self.coefs) {
            if !c.is_flat() {
                x = band.tick(x, c);
            }
        }
        x
    }

    fn is_flat(&self) -> bool {
        self.coefs.iter().all(Coefs::is_flat)
    }
}

/// The mixer.
#[derive(Debug)]
pub struct Mixer {
    strips: [Strip; CHANNELS],
    eqs: [ChannelEq; CHANNELS],
    sample_rate: f32,
    /// Mono-origin stereo channels, one bit per channel.
    origin: u32,
    /// Post-fader `[peak_l, peak_r, energy]` per channel for the last block.
    meters: [[f32; 3]; CHANNELS],
}

impl Default for Mixer {
    fn default() -> Self {
        Self::new()
    }
}

/// Target gains for one channel, in [`Strip`] order, then its sends.
fn targets(params: &[f32], ch: usize, any_solo: bool) -> ([f32; 6], [f32; SENDS]) {
    let p = &params[ch * PER_CHANNEL..(ch + 1) * PER_CHANNEL];
    let audible = p[MUTE] < 0.5 && (!any_solo || p[SOLO] >= 0.5);
    let gain = if audible {
        confu_sdk::fader_gain(p[GAIN])
    } else {
        0.0
    };
    // Constant power: -3 dB per side at centre.
    let angle = (p[PAN] + 1.0) * core::f32::consts::FRAC_PI_4;
    let (left, right) = (math::cos(angle), math::sin(angle));
    // Balance: the same law scaled to unity at centre; the side the knob
    // turns towards stays at exactly unity.
    let sqrt2 = core::f32::consts::SQRT_2;
    let balance_left = if p[PAN] <= 0.0 { 1.0 } else { sqrt2 * left };
    let balance_right = if p[PAN] >= 0.0 { 1.0 } else { sqrt2 * right };
    (
        [
            gain * left,
            gain * right,
            gain * balance_left,
            gain * balance_right,
            // Fold: half of the far side at the hard pan, so a dual-mono
            // input stays whole.
            (-p[PAN]).max(0.0) * 0.5,
            p[PAN].max(0.0) * 0.5,
        ],
        SEND_PARAMS.map(|k| gain * p[k]),
    )
}

fn any_solo(params: &[f32]) -> bool {
    (0..CHANNELS).any(|ch| params[ch * PER_CHANNEL + SOLO] >= 0.5)
}

impl Mixer {
    /// A mixer at default params.
    pub fn new() -> Self {
        let mut m = Self {
            strips: [Strip::NEW; CHANNELS],
            eqs: [ChannelEq::NEW; CHANNELS],
            sample_rate: 48_000.0,
            origin: 0,
            meters: [[0.0; 3]; CHANNELS],
        };
        m.prepare(&PrepareContext {
            sample_rate: 48_000.0,
            max_block: 128,
        });
        m
    }
}

impl Module for Mixer {
    fn descriptor(&self) -> &'static ModuleDescriptor {
        &DESCRIPTOR
    }

    fn prepare(&mut self, ctx: &PrepareContext) {
        self.sample_rate = ctx.sample_rate;
        for s in &mut self.strips {
            for g in s.gains.iter_mut().chain(&mut s.sends) {
                g.set_time(SMOOTH_MS, ctx.sample_rate);
            }
        }
        for eq in &mut self.eqs {
            for s in &mut eq.settings {
                s.set_time(SMOOTH_MS, ctx.sample_rate);
            }
            // Force a recompute at the new rate.
            eq.computed = [f32::NAN; 8];
            eq.update(ctx.sample_rate);
        }
    }

    /// Offset 0: the mono-origin flags, one value per channel from
    /// channel 1 (non-zero marks it); channels past the data are plain
    /// stereo, so a short write clears the rest.
    fn write_data(&mut self, offset: usize, data: &[f32]) -> bool {
        if offset != 0 || data.len() > CHANNELS {
            return false;
        }
        self.origin = data
            .iter()
            .enumerate()
            .filter(|&(_, &v)| v != 0.0)
            .fold(0, |bits, (ch, _)| bits | 1 << ch);
        true
    }

    fn reset(&mut self, params: &[f32]) {
        let solo = any_solo(params);
        for (ch, s) in self.strips.iter_mut().enumerate() {
            let (gains, sends) = targets(params, ch, solo);
            for (g, t) in s.gains.iter_mut().zip(gains) {
                g.reset(t);
            }
            for (g, t) in s.sends.iter_mut().zip(sends) {
                g.reset(t);
            }
            s.route = route(params, ch);
            s.next = s.route;
            s.switching = None;
        }
        for (ch, eq) in self.eqs.iter_mut().enumerate() {
            for (s, t) in eq.settings.iter_mut().zip(ChannelEq::targets(params, ch)) {
                s.reset(t);
            }
            eq.bands = [[Band::ZERO; 4]; 2];
            eq.computed = [f32::NAN; 8];
            eq.update(self.sample_rate);
        }
    }

    fn process(&mut self, ctx: &mut ProcessContext<'_, '_>) {
        let n = ctx.frames;
        let solo = any_solo(ctx.params);
        let connected = ctx.connected_inputs;
        let outputs = &mut *ctx.outputs;
        if outputs.len() < 2 {
            return;
        }
        for out in outputs.iter_mut() {
            out[..n].fill(0.0);
        }
        let rate = self.sample_rate;
        let origin = self.origin;
        self.meters = [[0.0; 3]; CHANNELS];
        let inv_n = 1.0 / n.max(1) as f32;
        for (ch, (strip, eq)) in self.strips.iter_mut().zip(&mut self.eqs).enumerate() {
            let meter = &mut self.meters[ch];
            let (gains, sends) = targets(ctx.params, ch, solo);
            for (g, t) in strip.gains.iter_mut().zip(gains) {
                g.set_target(t);
            }
            for (g, t) in strip.sends.iter_mut().zip(sends) {
                g.set_target(t);
            }
            for (s, t) in eq
                .settings
                .iter_mut()
                .zip(ChannelEq::targets(ctx.params, ch))
            {
                s.set_target(t);
            }
            strip.next = route(ctx.params, ch);
            let stereo = CHANNELS + 2 * ch;
            if connected & ((1 << ch) | (3 << stereo)) == 0 {
                // Nothing plugged in: silent, so only the settings move, and
                // they land exactly where a later connection expects them.
                for g in strip.gains.iter_mut().chain(&mut strip.sends) {
                    g.reset(g.target());
                }
                for s in &mut eq.settings {
                    s.reset(s.target());
                }
                strip.route = strip.next;
                strip.switching = None;
                continue;
            }
            let mono = connected & (3 << stereo) == 0;
            let mut start = 0;
            while start < n {
                let mut end = (start + EQ_CHUNK).min(n);
                if strip.switching.is_none() && strip.next != strip.route {
                    strip.switching = Some(0);
                }
                match strip.switching {
                    // Faded out: move to the new route, then fade back in.
                    Some(SWITCH) => strip.route = strip.next,
                    // Never cross the midpoint inside one chunk.
                    Some(pos) if pos < SWITCH => end = end.min(start + SWITCH - pos),
                    _ => {}
                }
                // Settings advance per sample but are applied per chunk.
                for s in &mut eq.settings {
                    for _ in start..end {
                        s.tick();
                    }
                }
                eq.update(rate);
                let flat = eq.is_flat();
                // A host may give fewer outputs (no buses): stay on the main sum.
                let count = outputs.len();
                let base = match strip.route {
                    bus if STRIDE * (bus + 1) > count => 0,
                    bus => STRIDE * bus,
                };
                let dest = &mut outputs[base..(base + STRIDE).min(count)];
                let switching = strip.switching;
                let fade = |i: usize| Strip::fade(switching.unwrap_or(0) + i - start);
                // The post-fade, pre-send signal of this chunk.
                let mut send = [0.0f32; EQ_CHUNK];
                let [dl, dr, ..] = dest else {
                    unreachable!("two main outputs")
                };
                if mono {
                    let input = &ctx.inputs[ch][start..end];
                    for ((i, &x), s) in (start..end).zip(input).zip(&mut send) {
                        let mut x = if flat { x } else { eq.tick(0, x) };
                        let [gl, gr, ..] = strip.gains.each_mut().map(OnePole::tick);
                        if switching.is_some() {
                            x *= fade(i);
                        }
                        let (l, r) = (x * gl, x * gr);
                        dl[i] += l;
                        dr[i] += r;
                        meter.measure(l, r);
                        *s = x;
                    }
                } else {
                    let folded = origin & (1 << ch) != 0;
                    for (i, s) in (start..end).zip(&mut send) {
                        let (mut left, mut right) =
                            (ctx.inputs[stereo][i], ctx.inputs[stereo + 1][i]);
                        if !flat {
                            left = eq.tick(0, left);
                            right = eq.tick(1, right);
                        }
                        let [ml, mr, sl, sr, fl, fr] = strip.gains.each_mut().map(OnePole::tick);
                        let (gl, gr) = if folded {
                            // Fold the far side in; centre (both 0) leaves
                            // the sides untouched, bit for bit.
                            if fl != 0.0 {
                                left += fl * (right - left);
                            }
                            if fr != 0.0 {
                                right += fr * (left - right);
                            }
                            (ml, mr)
                        } else {
                            (sl, sr)
                        };
                        if switching.is_some() {
                            let f = fade(i);
                            left *= f;
                            right *= f;
                        }
                        let (l, r) = (left * gl, right * gr);
                        dl[i] += l;
                        dr[i] += r;
                        meter.measure(l, r);
                        *s = (left + right) * 0.5;
                    }
                }
                // Sends at rest cost nothing: only a live gain is run.
                for (k, g) in strip.sends.iter_mut().enumerate() {
                    if g.value() == 0.0 && g.target() == 0.0 {
                        continue;
                    }
                    match dest.get_mut(2 + k) {
                        Some(d) => {
                            for (i, &x) in (start..end).zip(&send) {
                                d[i] += x * g.tick();
                            }
                        }
                        None => {
                            for _ in start..end {
                                g.tick();
                            }
                        }
                    }
                }
                if let Some(pos) = switching {
                    let pos = pos + end - start;
                    strip.switching = (pos < 2 * SWITCH).then_some(pos);
                }
                start = end;
            }
            meter[2] *= inv_n;
        }
    }

    fn channel_meter(&self, channel: usize) -> Option<[f32; 3]> {
        self.meters.get(channel).copied()
    }

    fn at_rest(&self) -> bool {
        self.meters.iter().flatten().all(|&m| m == 0.0)
            && self.strips.iter().all(|s| {
                s.switching.is_none()
                    && s.next == s.route
                    && s.gains.iter().chain(&s.sends).all(OnePole::settled)
            })
            && self.eqs.iter().all(|e| {
                e.settings.iter().all(OnePole::settled)
                    && e.computed == e.settings.map(|s| s.value())
                    && e.bands.iter().flatten().all(Band::is_silent)
            })
    }
}

/// Accumulates one post-fader stereo sample into `[peak_l, peak_r, energy]`.
trait Measure {
    fn measure(&mut self, l: f32, r: f32);
}

impl Measure for [f32; 3] {
    #[inline(always)]
    fn measure(&mut self, l: f32, r: f32) {
        self[0] = self[0].max(l.abs());
        self[1] = self[1].max(r.abs());
        self[2] += (l * l + r * r) * 0.5;
    }
}

/// The mono and stereo input port IDs for a zero-based channel.
pub fn channel_ports(channel: usize) -> Option<(&'static str, &'static str, &'static str)> {
    if channel >= CHANNELS {
        return None;
    }
    let stereo = CHANNELS + channel * 2;
    Some((INPUTS[channel].id, INPUTS[stereo].id, INPUTS[stereo + 1].id))
}

#[cfg(test)]
mod tests {
    extern crate std;
    use std::vec;
    use std::vec::Vec;

    use super::*;

    const SR: f32 = 48_000.0;
    const N: usize = 4_800;

    /// Renders a sine at `freq` into channel 1 (mono) and returns the left bus.
    fn render(params: &[f32], freq: f32) -> Vec<f32> {
        let mut m = Mixer::new();
        m.prepare(&PrepareContext {
            sample_rate: SR,
            max_block: N,
        });
        m.reset(params);
        let tone: Vec<f32> = (0..N)
            .map(|i| math::sin(core::f32::consts::TAU * freq * i as f32 / SR))
            .collect();
        let silence = vec![0.0; N];
        let mut inputs: Vec<&[f32]> = vec![&silence[..]; 3 * CHANNELS];
        inputs[0] = &tone;
        let (mut l, mut r, mut a, mut b) = (vec![0.0; N], vec![0.0; N], vec![0.0; N], vec![0.0; N]);
        let mut outputs: [&mut [f32]; 4] = [&mut l, &mut r, &mut a, &mut b];
        let mut q = confu_sdk::EventQueue::new();
        let transport = confu_sdk::Transport::default();
        m.process(&mut ProcessContext {
            frames: N,
            params,
            events: &[],
            events_out: &mut q,
            transport: &transport,
            connected_inputs: 1,
            inputs: &inputs,
            outputs: &mut outputs,
        });
        l
    }

    /// Channel 1 (mono) through `blocks`-sized blocks with all twelve
    /// outputs; `params_at(frame)` gives the params for each block.
    fn render_routed(
        n: usize,
        block: usize,
        params_at: impl Fn(usize) -> Vec<f32>,
    ) -> [Vec<f32>; STRIDE * (1 + BUSES)] {
        let mut m = Mixer::new();
        m.reset(&params_at(0));
        let tone: Vec<f32> = (0..n).map(|i| math::sin(i as f32 * 0.02) * 0.5).collect();
        let silence = vec![0.0; n];
        let mut outs: [Vec<f32>; STRIDE * (1 + BUSES)] = core::array::from_fn(|_| vec![0.0; n]);
        let mut q = confu_sdk::EventQueue::new();
        let transport = confu_sdk::Transport::default();
        let mut start = 0;
        while start < n {
            let end = (start + block).min(n);
            let params = params_at(start);
            let mut inputs: Vec<&[f32]> = vec![&silence[start..end]; 3 * CHANNELS];
            inputs[0] = &tone[start..end];
            let mut outputs: Vec<&mut [f32]> =
                outs.iter_mut().map(|o| &mut o[start..end]).collect();
            m.process(&mut ProcessContext {
                frames: end - start,
                params: &params,
                events: &[],
                events_out: &mut q,
                transport: &transport,
                connected_inputs: 1,
                inputs: &inputs,
                outputs: &mut outputs,
            });
            start = end;
        }
        outs
    }

    fn routed_to(bus: f32) -> Vec<f32> {
        let mut p = defaults();
        p[BUS] = bus;
        p
    }

    #[test]
    fn a_routed_channel_moves_whole_from_the_main_sum_to_its_bus() {
        let mut p = routed_to(0.0);
        p[SEND_A] = 0.5;
        p[SEND_B] = 0.25;
        let main = render_routed(2_048, 128, |_| p.clone());
        p[BUS] = 2.0;
        let on_b = render_routed(2_048, 128, |_| p.clone());
        // Bus B is outputs 20 to 29; the main sum and main sends stay empty.
        for (bus, out) in (20..30).zip(0..4) {
            assert_eq!(on_b[bus], main[out], "output {bus}");
            assert!(
                main[out].iter().any(|&x| x != 0.0),
                "output {out} carries sound"
            );
        }
        for other in (0..20).chain(30..50) {
            assert!(on_b[other].iter().all(|&x| x == 0.0), "output {other}");
        }
    }

    #[test]
    fn switching_route_fades_through_silence_at_any_block_size() {
        let switch = |frame: usize| routed_to(if frame >= 1_000 { 1.0 } else { 0.0 });
        let reference = render_routed(4_096, 1, switch);
        // Any block size gives the same audio once the switch lands on a block edge.
        for block in [8, 125, 250] {
            let outs = render_routed(4_096, block, switch);
            for (o, (x, y)) in outs.iter().zip(&reference).enumerate() {
                let first = x.iter().zip(y).position(|(a, b)| a != b);
                assert_eq!(first, None, "block {block} output {o}");
            }
        }
        // Main fades out over SWITCH samples, then bus A fades in.
        let (main, bus) = (&reference[0], &reference[STRIDE]);
        assert!(
            reference[STRIDE + 2..2 * STRIDE]
                .iter()
                .all(|o| o.iter().all(|&x| x == 0.0))
        );
        let total: Vec<f32> = main.iter().zip(bus).map(|(a, b)| a + b).collect();
        let max_step = total
            .windows(2)
            .map(|w| (w[1] - w[0]).abs())
            .fold(0.0, f32::max);
        assert!(max_step < 0.02, "the switch clicks: step {max_step}");
        assert!(main[1_000 + SWITCH..].iter().all(|&x| x == 0.0));
        assert!(bus[..1_000 + SWITCH].iter().all(|&x| x == 0.0));
        assert!(bus[1_000 + 2 * SWITCH..].iter().any(|&x| x.abs() > 0.1));
    }

    /// Feeds `left`/`right` into channel 1's stereo inputs; returns the bus.
    fn render_stereo(params: &[f32], left: &[f32], right: &[f32]) -> (Vec<f32>, Vec<f32>) {
        render_origin(params, left, right, false)
    }

    /// [`render_stereo`], with channel 1 marked mono-origin or not.
    fn render_origin(
        params: &[f32],
        left: &[f32],
        right: &[f32],
        origin: bool,
    ) -> (Vec<f32>, Vec<f32>) {
        let mut m = Mixer::new();
        m.reset(params);
        if origin {
            assert!(m.write_data(0, &[1.0]));
        }
        let n = left.len();
        let silence = vec![0.0; n];
        let mut inputs: Vec<&[f32]> = vec![&silence[..]; 3 * CHANNELS];
        inputs[CHANNELS] = left;
        inputs[CHANNELS + 1] = right;
        let (mut l, mut r, mut a, mut b) = (vec![0.0; n], vec![0.0; n], vec![0.0; n], vec![0.0; n]);
        let mut outputs: [&mut [f32]; 4] = [&mut l, &mut r, &mut a, &mut b];
        let mut q = confu_sdk::EventQueue::new();
        let transport = confu_sdk::Transport::default();
        m.process(&mut ProcessContext {
            frames: n,
            params,
            events: &[],
            events_out: &mut q,
            transport: &transport,
            connected_inputs: 3 << CHANNELS,
            inputs: &inputs,
            outputs: &mut outputs,
        });
        (l, r)
    }

    #[test]
    fn stereo_pan_is_a_balance_that_never_boosts() {
        let left = [0.5_f32; 64];
        let right = [-0.25_f32; 64];
        let pan = DESCRIPTOR.param_index("ch1_pan").unwrap();
        let mut p = defaults();
        let (l, r) = render_stereo(&p, &left, &right);
        assert_eq!((l[63], r[63]), (0.5, -0.25), "centre is unity");
        for (value, expect_l, expect_r) in [(-1.0, 0.5, 0.0), (1.0, 0.0, -0.25)] {
            p[pan] = value;
            let (l, r) = render_stereo(&p, &left, &right);
            assert!(
                (l[63] - expect_l).abs() < 1e-6,
                "pan {value}: left {}",
                l[63]
            );
            assert!(
                (r[63] - expect_r).abs() < 1e-6,
                "pan {value}: right {}",
                r[63]
            );
        }
    }

    #[test]
    fn a_mono_origin_channel_keeps_the_mono_pan_law_and_folds_when_panned() {
        let x: Vec<f32> = (0..256).map(|i| math::sin(i as f32 * 0.05) * 0.5).collect();
        let pan = DESCRIPTOR.param_index("ch1_pan").unwrap();
        let mut p = defaults();
        for value in [0.0, -0.4, 1.0] {
            p[pan] = value;
            // Dual mono into a mono-origin stereo channel is the mono channel.
            let mono = {
                let mut m = Mixer::new();
                m.reset(&p);
                let silence = vec![0.0; x.len()];
                let mut inputs: Vec<&[f32]> = vec![&silence[..]; 3 * CHANNELS];
                inputs[0] = &x;
                let n = x.len();
                let (mut l, mut r, mut a, mut b) =
                    (vec![0.0; n], vec![0.0; n], vec![0.0; n], vec![0.0; n]);
                let mut outputs: [&mut [f32]; 4] = [&mut l, &mut r, &mut a, &mut b];
                let mut q = confu_sdk::EventQueue::new();
                m.process(&mut ProcessContext {
                    frames: n,
                    params: &p,
                    events: &[],
                    events_out: &mut q,
                    transport: &confu_sdk::Transport::default(),
                    connected_inputs: 1,
                    inputs: &inputs,
                    outputs: &mut outputs,
                });
                (l, r)
            };
            assert_eq!(render_origin(&p, &x, &x, true), mono, "pan {value}");
        }
        // Hard left carries both sides of a real stereo signal.
        p[pan] = -1.0;
        let (l, r) = render_origin(&p, &[0.5; 64], &[-0.25; 64], true);
        assert!(
            (l[63] - 0.125).abs() < 1e-6 && r[63].abs() < 1e-6,
            "{} {}",
            l[63],
            r[63]
        );
        // A short write clears the flags past it.
        let mut m = Mixer::new();
        assert!(m.write_data(0, &[0.0, 1.0, 1.0]));
        assert_eq!(m.origin, 0b110);
        assert!(m.write_data(0, &[0.0, 0.0]));
        assert_eq!(m.origin, 0);
        assert!(!m.write_data(1, &[1.0]));
    }

    #[test]
    fn channel_meters_read_the_post_fader_post_pan_signal() {
        let measure = |params: &[f32]| {
            let mut m = Mixer::new();
            m.reset(params);
            let tone: Vec<f32> = (0..N).map(|i| 0.5 * math::sin(i as f32 * 0.05)).collect();
            let silence = vec![0.0; N];
            let mut inputs: Vec<&[f32]> = vec![&silence[..]; 3 * CHANNELS];
            inputs[0] = &tone;
            let (mut l, mut r) = (vec![0.0; N], vec![0.0; N]);
            let mut outputs: [&mut [f32]; 2] = [&mut l, &mut r];
            let mut q = confu_sdk::EventQueue::new();
            let transport = confu_sdk::Transport::default();
            m.process(&mut ProcessContext {
                frames: N,
                params,
                events: &[],
                events_out: &mut q,
                transport: &transport,
                connected_inputs: 1,
                inputs: &inputs,
                outputs: &mut outputs,
            });
            let peak = |x: &[f32]| x.iter().fold(0.0f32, |p, s| p.max(s.abs()));
            let energy = l
                .iter()
                .zip(&r)
                .map(|(a, b)| (a * a + b * b) * 0.5)
                .sum::<f32>()
                / N as f32;
            (
                m.channel_meter(0).unwrap(),
                [peak(&l), peak(&r), energy],
                m.channel_meter(1).unwrap(),
            )
        };
        let mut params = defaults();
        params[PAN] = -0.5;
        let (meter, out, idle) = measure(&params);
        assert_eq!(meter[0], out[0]);
        assert_eq!(meter[1], out[1]);
        assert!(meter[0] > meter[1], "pan moves the meter");
        assert!(
            (meter[2] - out[2]).abs() < 1e-6 * out[2],
            "{} {}",
            meter[2],
            out[2]
        );
        assert_eq!(idle, [0.0; 3]);
        params[MUTE] = 1.0;
        assert_eq!(measure(&params).0, [0.0; 3], "mute silences the meter");
        assert_eq!(Mixer::new().channel_meter(CHANNELS), None);
    }

    fn defaults() -> Vec<f32> {
        DESCRIPTOR.params.iter().map(|p| p.default).collect()
    }

    fn rms_db(x: &[f32]) -> f32 {
        let tail = &x[x.len() / 2..];
        let e: f32 = tail.iter().map(|s| s * s).sum::<f32>() / tail.len() as f32;
        10.0 * math::log10(e)
    }

    #[test]
    fn filter_sweeps_low_pass_left_and_high_pass_right() {
        let level = |params: &[f32], freq: f32| {
            let out = render(params, freq);
            let tail = &out[N / 2..];
            math::sqrt(tail.iter().map(|x| x * x).sum::<f32>() / tail.len() as f32)
        };
        let set = |p: &mut Vec<f32>, id: &str, v: f32| {
            p[DESCRIPTOR.param_index(id).unwrap()] = v;
        };
        let flat = defaults();
        let mut lp = defaults();
        set(&mut lp, "ch1_filter", -1.0);
        let mut hp = defaults();
        set(&mut hp, "ch1_filter", 1.0);
        // Low-pass at 80 Hz: 5 kHz falls by more than 40 dB, 40 Hz passes.
        assert!(level(&lp, 5_000.0) < level(&flat, 5_000.0) * 0.01);
        assert!(level(&lp, 40.0) > level(&flat, 40.0) * 0.8);
        // High-pass at 8 kHz: 200 Hz falls by more than 40 dB, 16 kHz passes.
        assert!(level(&hp, 200.0) < level(&flat, 200.0) * 0.01);
        assert!(level(&hp, 16_000.0) > level(&flat, 16_000.0) * 0.8);
        // The drawn curve is the DSP's.
        let curve = |f: f32| {
            EqSettings {
                filter: -1.0,
                ..EqSettings::FLAT
            }
            .response_db(f, SR)
        };
        assert!(curve(5_000.0) < -40.0 && curve(30.0).abs() < 1.0);
        // A knob left just off centre is off: bit-exact with no filter.
        let mut near = defaults();
        set(&mut near, "ch1_filter", FILTER_DEAD * 0.5);
        assert_eq!(render(&near, 100.0), render(&flat, 100.0));
    }

    #[test]
    fn flat_eq_is_bit_exact() {
        let flat = render(&defaults(), 100.0);
        let gain = math::cos(core::f32::consts::FRAC_PI_4);
        let tone: Vec<f32> = (0..N)
            .map(|i| math::sin(core::f32::consts::TAU * 100.0 * i as f32 / SR) * gain)
            .collect();
        assert_eq!(flat, tone);
    }

    #[test]
    fn swept_bands_and_mid_width_match_the_drawn_curve() {
        let set = |p: &mut Vec<f32>, id: &str, v: f32| {
            p[DESCRIPTOR.param_index(id).unwrap()] = v;
        };
        let mut p = defaults();
        set(&mut p, "ch1_eq_low", 9.0);
        set(&mut p, "ch1_eq_low_freq", 300.0);
        set(&mut p, "ch1_eq_mid", -12.0);
        set(&mut p, "ch1_eq_mid_q", 4.0);
        set(&mut p, "ch1_eq_high", 6.0);
        set(&mut p, "ch1_eq_high_freq", 3_000.0);
        let settings = EqSettings::from_array(ChannelEq::targets(&p, 0));
        for freq in [150.0, 400.0, 900.0, 1_000.0, 1_300.0, 2_500.0, 6_000.0] {
            let change = rms_db(&render(&p, freq)) - rms_db(&render(&defaults(), freq));
            let curve = settings.response_db(freq, SR);
            assert!(
                (change - curve).abs() < 0.15,
                "{freq} Hz: measured {change} dB, curve {curve} dB"
            );
        }
        // A narrow bell leaves an octave away nearly untouched.
        assert!(settings.response_db(1_000.0, SR) < -11.0);
        let wide = EqSettings {
            mid_q: 0.5,
            ..settings
        };
        assert!(settings.response_db(500.0, SR) > wide.response_db(500.0, SR) + 3.0);
    }

    #[test]
    fn bands_shape_the_channel_like_the_drawn_curve() {
        for (param, freq, db) in [
            ("ch1_eq_low", 50.0, 9.0),
            ("ch1_eq_mid", 1_000.0, -9.0),
            ("ch1_eq_high", 15_000.0, 6.0),
        ] {
            let mut p = defaults();
            p[DESCRIPTOR.param_index(param).unwrap()] = db;
            let change = rms_db(&render(&p, freq)) - rms_db(&render(&defaults(), freq));
            let curve = EqSettings::from_array(ChannelEq::targets(&p, 0)).response_db(freq, SR);
            assert!(
                (change - curve).abs() < 0.1,
                "{param}: measured {change} dB, curve {curve} dB"
            );
        }
    }
}
