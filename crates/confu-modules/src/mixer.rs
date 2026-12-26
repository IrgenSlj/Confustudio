//! `confu.mixer`: sixteen mono or stereo channels to a stereo bus plus eight
//! stereo sends (A–H), one per return channel.
//!
//! Per channel: input trim, polarity, a low cut, stereo width and mono bass,
//! first in the strip and skipped while unused; gain (dB), pan, mute, solo, sends A–H,
//! and a three-band console EQ (low shelf, mid bell, high shelf, each with
//! a sweepable frequency; the bell's width is adjustable) before the fader.
//! A send follows the pan. It leaves after the fader, or before it by its own choice. If any
//! channel is soloed, unsoloed channels are silent. Every gain change, including mute, solo and
//! EQ, is smoothed, so nothing clicks. A band resting at 0 dB is skipped, so
//! a flat channel is bit-exact with no EQ at all. After the EQ, one FILTER
//! knob sweeps a low-pass (left of centre) or a high-pass (right); at the
//! centre it is skipped too.
//!
//! Pan follows the song's law on a mono channel (what each side loses at the
//! centre: 0, −3, −4.5 or −6 dB; −3 is constant power) and is a balance on a
//! stereo channel in every law: centre passes both sides at unity, and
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
    PortDescriptor, PortKind, PrepareContext, ProcessContext, Smoothing, Taps, Unit,
};

/// Channels.
pub const CHANNELS: usize = 16;
/// Params per channel, in order: gain, pan, mute, solo, send_a, send_b,
/// eq_low, eq_mid, eq_mid_freq, eq_high, eq_low_freq, eq_mid_q,
/// eq_high_freq, bus, filter, send_c … send_h, then the utilities: trim,
/// polarity, low_cut, low_cut_freq, width, mono_below, and where each send
/// leaves: send_a_pre … send_h_pre. After the last channel comes the song's
/// pan law.
pub const PER_CHANNEL: usize = 27 + SENDS;
/// Where a channel's tap before the fader follows its tap after it, among
/// the mixer's own channels ([`confu_sdk::Module::taps`]).
pub const PRE: usize = CHANNELS;
/// Sends per channel and group, one per return channel.
pub const SENDS: usize = 8;
/// Send letters, in send order.
pub const SEND_LETTERS: [&str; SENDS] = ["a", "b", "c", "d", "e", "f", "g", "h"];
/// Outputs per destination (the main sum or a group bus): left, right,
/// then the sends.
pub const STRIDE: usize = 2 + SENDS;
/// Where the sends' right sides start among the outputs, eight a bus.
const RIGHT: usize = STRIDE * (1 + BUSES);
/// All outputs.
const OUTS: usize = RIGHT + SENDS * (1 + BUSES);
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
const TRIM: usize = 21;
const POLARITY: usize = 22;
const LOW_CUT: usize = 23;
const LOW_CUT_FREQ: usize = 24;
const WIDTH: usize = 25;
const MONO_BELOW: usize = 26;
/// Whether each send leaves before the fader, in send order.
const SEND_PRE: usize = 27;
const PAN_LAW: usize = CHANNELS * PER_CHANNEL;

pub use confu_dsp::eq::{FILTER_DEAD, FILTER_HIGH_HZ, FILTER_LOW_HZ, FILTER_Q};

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

/// Smoothed linear gains of one channel: mono left, mono right, stereo
/// left, stereo right; then how much of the right side a mono-origin
/// channel folds into the left, and the left into the right; then what the
/// pan leaves of each side in the sends.
#[derive(Clone, Copy, Debug)]
struct Strip {
    gains: [OnePole; 8],
    /// Send gains, A–H, the fader in those that leave after it.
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
        gains: [OnePole::new(0.0); 8],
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
        confu_dsp::eq::sweep(self.filter, sample_rate)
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

    /// Runs one side through every band that is not flat.
    fn process(&mut self, side: usize, sound: &mut [f32]) {
        for (band, c) in self.bands[side].iter_mut().zip(&self.coefs) {
            if !c.is_flat() {
                for x in &mut *sound {
                    *x = band.tick(*x, c);
                }
            }
        }
    }
}

/// What one channel's settings ask of its gains, worked out again only when
/// they change.
#[derive(Clone, Copy, Debug)]
struct Aim {
    /// The settings, the pan law and whether any channel is soloed.
    from: ([u32; PER_CHANNEL], u32, bool),
    gains: [f32; 8],
    sends: [f32; SENDS],
    /// The input trim, linear.
    trim: f32,
}

impl Aim {
    /// No settings are all NaN: the first look works everything out.
    const NEW: Self = Self {
        from: ([u32::MAX; PER_CHANNEL], u32::MAX, false),
        gains: [0.0; 8],
        sends: [0.0; SENDS],
        trim: 1.0,
    };

    fn follow(&mut self, params: &[f32], ch: usize, any_solo: bool) {
        let own = &params[ch * PER_CHANNEL..(ch + 1) * PER_CHANNEL];
        let from = (
            core::array::from_fn(|k| own[k].to_bits()),
            params[PAN_LAW].to_bits(),
            any_solo,
        );
        if from != self.from {
            self.from = from;
            (self.gains, self.sends) = targets(params, ch, any_solo);
            self.trim = math::db_to_gain(own[TRIM]);
        }
    }
}

/// The mixer.
#[derive(Debug)]
pub struct Mixer {
    aims: [Aim; CHANNELS],
    strips: [Strip; CHANNELS],
    eqs: [ChannelEq; CHANNELS],
    utilities: [Utility; CHANNELS],
    sample_rate: f32,
    /// Mono-origin stereo channels, one bit per channel.
    origin: u32,
    /// `[peak_l, peak_r, energy]` per channel for the last block.
    meters: [[f32; 3]; CHANNELS],
    /// The meters measure before the faders.
    prefader: bool,
    /// Who listens to the channels: `ch` after the fader, `PRE + ch` before.
    taps: Option<Box<Taps>>,
}

impl Default for Mixer {
    fn default() -> Self {
        Self::new()
    }
}

/// Target gains for one channel, in [`Strip`] order, then its sends.
fn targets(params: &[f32], ch: usize, any_solo: bool) -> ([f32; 8], [f32; SENDS]) {
    let p = &params[ch * PER_CHANNEL..(ch + 1) * PER_CHANNEL];
    let audible = p[MUTE] < 0.5 && (!any_solo || p[SOLO] >= 0.5);
    let heard = f32::from(audible);
    let gain = if audible {
        confu_sdk::fader_gain(p[GAIN])
    } else {
        0.0
    };
    let sends = core::array::from_fn(|send| {
        let early = p[SEND_PRE + send] >= 0.5;
        (if early { heard } else { gain }) * p[SEND_PARAMS[send]]
    });
    // Constant power: -3 dB per side at centre.
    let angle = (p[PAN] + 1.0) * core::f32::consts::FRAC_PI_4;
    let (left, right) = (math::cos(angle), math::sin(angle));
    // Balance: the same law scaled to unity at centre; the side the knob
    // turns towards stays at exactly unity.
    let sqrt2 = core::f32::consts::SQRT_2;
    let balance_left = if p[PAN] <= 0.0 { 1.0 } else { sqrt2 * left };
    let balance_right = if p[PAN] >= 0.0 { 1.0 } else { sqrt2 * right };
    // What a mono channel keeps per side, by the song's law; at the far end
    // the cosine is a hair below zero.
    let power = |x: f32| x.max(0.0) * math::sqrt(x.max(0.0));
    let (left, right) = match params[PAN_LAW] {
        law if law < 0.5 => (balance_left, balance_right),
        law if law < 1.5 => (left, right),
        law if law < 2.5 => (power(left), power(right)),
        _ => (left * left, right * right),
    };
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
            balance_left,
            balance_right,
        ],
        sends,
    )
}

fn any_solo(params: &[f32]) -> bool {
    (0..CHANNELS).any(|ch| params[ch * PER_CHANNEL + SOLO] >= 0.5)
}

impl Mixer {
    /// A mixer at default params.
    pub fn new() -> Self {
        let mut m = Self {
            aims: [Aim::NEW; CHANNELS],
            strips: [Strip::NEW; CHANNELS],
            eqs: [ChannelEq::NEW; CHANNELS],
            utilities: [Utility::NEW; CHANNELS],
            sample_rate: 48_000.0,
            origin: 0,
            meters: [[0.0; 3]; CHANNELS],
            prefader: false,
            taps: None,
        };
        m.prepare(&PrepareContext {
            sample_rate: 48_000.0,
            max_block: 128,
        });
        m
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

mod descriptor;
mod process;
mod utility;
use descriptor::INPUTS;
pub use descriptor::{DESCRIPTOR, bus_ports, bus_rights, send_ports};
pub(crate) use process::Measure;
use utility::Utility;

#[cfg(test)]
mod tests;
