//! The kit's params: every drum's knobs, its level and its pan together.

use confu_sdk::{Curve, ParamDescriptor, Smoothing, Unit};

/// The level and the place of a drum, and the level of the kit, glide.
pub(super) const GLIDE: Smoothing = Smoothing::Linear { ms: 10.0 };

const fn hz(
    id: &'static str,
    name: &'static str,
    range: [f32; 2],
    default: f32,
) -> ParamDescriptor {
    ParamDescriptor {
        id,
        name,
        unit: Unit::Hz,
        min: range[0],
        max: range[1],
        default,
        curve: Curve::Exponential,
        smoothing: Smoothing::None,
        labels: &[],
    }
}

/// A length: the time to fall 20 dB, but for the clap's spread.
const fn ms(
    id: &'static str,
    name: &'static str,
    range: [f32; 2],
    default: f32,
) -> ParamDescriptor {
    ParamDescriptor {
        unit: Unit::Ms,
        ..hz(id, name, range, default)
    }
}

/// How much of something.
const fn share(id: &'static str, name: &'static str, default: f32) -> ParamDescriptor {
    ParamDescriptor {
        unit: Unit::Percent,
        curve: Curve::Linear,
        ..hz(id, name, [0.0, 1.0], default)
    }
}

/// A pitch over the drum's own.
const fn part(
    id: &'static str,
    name: &'static str,
    range: [f32; 2],
    default: f32,
) -> ParamDescriptor {
    ParamDescriptor {
        unit: Unit::None,
        ..hz(id, name, range, default)
    }
}

/// Moves all pitches of a drum, up by `up` semitones at most.
const fn tune(id: &'static str, name: &'static str, up: f32) -> ParamDescriptor {
    ParamDescriptor {
        unit: Unit::Semitones,
        curve: Curve::Linear,
        ..hz(id, name, [-12.0, up], 0.0)
    }
}

const fn level(id: &'static str, name: &'static str) -> ParamDescriptor {
    ParamDescriptor {
        curve: Curve::Fader,
        smoothing: GLIDE,
        ..share(id, name, 0.8)
    }
}

const fn pan(id: &'static str, name: &'static str) -> ParamDescriptor {
    ParamDescriptor {
        unit: Unit::None,
        curve: Curve::Linear,
        smoothing: GLIDE,
        ..hz(id, name, [-1.0, 1.0], 0.0)
    }
}

/// The most up for the hats and the crash. Above it the slow sample rates
/// lose their top, and a song is not the same on every device.
const BRIGHT: f32 = 6.0;

pub(super) const PARAMS: [ParamDescriptor; 90] = [
    hz("deep_tune", "Deep Kick Tune", [40.0, 80.0], 50.0),
    ms("deep_decay", "Deep Kick Decay", [50.0, 1_500.0], 300.0),
    hz("deep_tone", "Deep Kick Tone", [200.0, 8_000.0], 1_000.0),
    share("deep_drive", "Deep Kick Drive", 0.0),
    level("deep_level", "Deep Kick Level"),
    pan("deep_pan", "Deep Kick Pan"),
    hz("hard_tune", "Hard Kick Tune", [40.0, 80.0], 56.0),
    ms("hard_sweep", "Hard Kick Sweep", [7.0, 40.0], 20.0),
    ms("hard_decay", "Hard Kick Decay", [35.0, 800.0], 150.0),
    share("hard_click", "Hard Kick Click", 0.4),
    level("hard_level", "Hard Kick Level"),
    pan("hard_pan", "Hard Kick Pan"),
    hz("snare_tune", "Snare Tune", [100.0, 300.0], 180.0),
    share("snare_wires", "Snare Wires", 0.5),
    ms("snare_decay", "Snare Decay", [110.0, 650.0], 230.0),
    share("snare_body", "Snare Body", 0.5),
    part("snare_spread", "Snare Spread", [1.2, 2.4], 1.47),
    share("snare_snap", "Snare Snap", 0.5),
    level("snare_level", "Snare Level"),
    pan("snare_pan", "Snare Pan"),
    hz("clap_colour", "Clap Colour", [600.0, 2_000.0], 960.0),
    ms("clap_spread", "Clap Spread", [6.0, 20.0], 10.0),
    ms("clap_decay", "Clap Decay", [40.0, 400.0], 100.0),
    share("clap_tail", "Clap Tail", 0.6),
    level("clap_level", "Clap Level"),
    pan("clap_pan", "Clap Pan"),
    tune("hat_tune", "Hat Tune", BRIGHT),
    share("hat_colour", "Hat Colour", 0.0),
    share("hat_noise", "Hat Noise", 0.3),
    share("hat_grit", "Hat Grit", 0.0),
    ms("closed_decay", "Closed Hat Decay", [20.0, 150.0], 50.0),
    ms("pedal_decay", "Pedal Hat Decay", [20.0, 150.0], 80.0),
    ms("open_decay", "Open Hat Decay", [90.0, 1_000.0], 450.0),
    level("closed_level", "Closed Hat Level"),
    pan("closed_pan", "Closed Hat Pan"),
    level("pedal_level", "Pedal Hat Level"),
    pan("pedal_pan", "Pedal Hat Pan"),
    level("open_level", "Open Hat Level"),
    pan("open_pan", "Open Hat Pan"),
    tune("rim_tune", "Rim Tune", 12.0),
    ms("rim_decay", "Rim Decay", [12.0, 100.0], 25.0),
    share("rim_bite", "Rim Bite", 0.48),
    level("rim_level", "Rim Level"),
    pan("rim_pan", "Rim Pan"),
    hz("low_tune", "Low Tom Tune", [40.0, 455.0], 80.0),
    share("low_sweep", "Low Tom Sweep", 0.25),
    ms("low_decay", "Low Tom Decay", [40.0, 800.0], 200.0),
    share("low_skin", "Low Tom Skin", 0.5),
    level("low_level", "Low Tom Level"),
    pan("low_pan", "Low Tom Pan"),
    hz("mid_tune", "Mid Tom Tune", [40.0, 455.0], 120.0),
    share("mid_sweep", "Mid Tom Sweep", 0.25),
    ms("mid_decay", "Mid Tom Decay", [40.0, 800.0], 130.0),
    share("mid_skin", "Mid Tom Skin", 0.5),
    level("mid_level", "Mid Tom Level"),
    pan("mid_pan", "Mid Tom Pan"),
    hz("high_tune", "High Tom Tune", [40.0, 455.0], 165.0),
    share("high_sweep", "High Tom Sweep", 0.25),
    ms("high_decay", "High Tom Decay", [40.0, 800.0], 100.0),
    share("high_skin", "High Tom Skin", 0.5),
    level("high_level", "High Tom Level"),
    pan("high_pan", "High Tom Pan"),
    tune("bell_tune", "Cowbell Tune", 12.0),
    ms("bell_decay", "Cowbell Decay", [50.0, 1_000.0], 400.0),
    hz("bell_colour", "Cowbell Colour", [800.0, 2_700.0], 880.0),
    level("bell_level", "Cowbell Level"),
    pan("bell_pan", "Cowbell Pan"),
    tune("crash_tune", "Crash Tune", BRIGHT),
    ms("crash_decay", "Crash Decay", [300.0, 4_000.0], 1_200.0),
    share("crash_colour", "Crash Colour", 0.5),
    share("crash_grit", "Crash Grit", 0.0),
    level("crash_level", "Crash Level"),
    pan("crash_pan", "Crash Pan"),
    tune("ride_tune", "Ride Tune", 12.0),
    ms("ride_decay", "Ride Decay", [300.0, 3_000.0], 900.0),
    share("ride_bell", "Ride Bell", 0.5),
    share("ride_grit", "Ride Grit", 0.0),
    level("ride_level", "Ride Level"),
    pan("ride_pan", "Ride Pan"),
    hz("claves_tune", "Claves Tune", [800.0, 3_500.0], 2_500.0),
    ms("claves_decay", "Claves Decay", [10.0, 200.0], 25.0),
    share("claves_bite", "Claves Bite", 0.0),
    level("claves_level", "Claves Level"),
    pan("claves_pan", "Claves Pan"),
    hz(
        "shaker_colour",
        "Shaker Colour",
        [2_000.0, 9_000.0],
        5_500.0,
    ),
    ms("shaker_attack", "Shaker Attack", [1.0, 40.0], 12.0),
    ms("shaker_decay", "Shaker Decay", [20.0, 300.0], 40.0),
    level("shaker_level", "Shaker Level"),
    pan("shaker_pan", "Shaker Pan"),
    level("level", "Level"),
];
