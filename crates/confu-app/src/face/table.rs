//! Where the instruments' controls stand beside the device: the printed
//! faces as the owner's design has them, and Strings', which has no print
//! yet.

use confu_widgets::strings::Text;

use super::coat::{ACID, MONO, PIANO, POLY};
use super::{Face, Item, Section};

/// The faces.
pub const FACES: &[Face] = &[
    Face {
        module: "confu.piano",
        kind: Text::ModelledGrand,
        height: 682.5,
        coat: Some(&PIANO),
        sections: &[
            Section {
                top: 197.5,
                height: 315.0,
                screen: false,
                items: &[
                    Item::knob("hardness", [16.0, 255.0], 96.5),
                    Item::knob("body", [122.0, 255.0], 92.0),
                    Item::knob("bridge_coupling", [225.5, 255.0], 92.0),
                    Item::knob("width", [44.0, 395.0], 92.0),
                    Item::knob("level", [200.0, 395.0], 92.0),
                ],
            },
            Section {
                top: 512.5,
                height: 164.5,
                screen: false,
                items: &[Item::keys(
                    "sustain",
                    [139.5, 570.0],
                    [57.0, 39.0],
                    (1, 3.5),
                )],
            },
        ],
    },
    Face {
        module: "confu.poly",
        kind: Text::PolySynth,
        height: 3894.5,
        coat: Some(&POLY),
        sections: &[
            Section {
                top: 197.5,
                height: 284.5,
                screen: false,
                items: &[
                    Item::fader("lfo_rate", [35.0, 255.0], [58.5, 201.5]),
                    Item::fader("lfo_delay", [139.0, 255.0], [58.5, 201.5]),
                    Item::knob("lfo_sync", [225.5, 242.5], 92.0),
                ],
            },
            Section {
                top: 482.0,
                height: 576.5,
                screen: false,
                items: &[
                    Item::keys("range", [67.0, 539.5], [46.5, 39.0], (1, 3.5)),
                    Item::keys("pwm_source", [210.5, 539.5], [71.0, 39.0], (1, 3.5)),
                    Item::keys("saw", [65.5, 707.0], [49.0, 39.0], (1, 3.0)),
                    Item::keys("pulse", [221.0, 707.0], [49.0, 39.0], (1, 3.0)),
                    Item::fader("osc_lfo", [22.0, 831.5], [58.5, 201.5]),
                    Item::fader("pw", [100.0, 831.5], [58.5, 201.5]),
                    Item::fader("sub", [177.5, 831.5], [58.5, 201.5]),
                    Item::fader("noise", [255.5, 831.5], [58.5, 201.5]),
                ],
            },
            Section {
                top: 1058.5,
                height: 190.0,
                screen: false,
                items: &[Item::knob("hpf", [122.0, 1103.5], 92.0)],
            },
            Section {
                top: 1249.0,
                height: 653.5,
                screen: true,
                items: &[
                    Item::knob("cutoff", [16.0, 1430.0], 96.5),
                    Item::fader("resonance", [139.0, 1430.0], [58.5, 201.5]),
                    Item::keys("env_polarity", [234.0, 1430.0], [40.0, 39.0], (1, 3.5)),
                    Item::knob("vel_cutoff", [197.0, 1526.5], 92.0),
                    Item::fader("env_amount", [35.0, 1675.0], [58.5, 201.5]),
                    Item::fader("filter_lfo", [139.0, 1675.0], [58.5, 201.5]),
                    Item::fader("key_track", [242.5, 1675.0], [58.5, 201.5]),
                ],
            },
            Section {
                top: 1902.0,
                height: 284.5,
                screen: false,
                items: &[
                    Item::keys("amp_mode", [16.0, 1959.5], [58.0, 39.0], (1, 3.5)),
                    Item::knob("vel_amp", [-10.5, 2056.0], 92.0),
                    Item::fader("amp_level", [216.5, 1959.5], [58.5, 201.5]),
                ],
            },
            Section {
                top: 2187.0,
                height: 350.0,
                screen: false,
                items: &[
                    Item::fader("attack", [22.0, 2244.5], [58.5, 267.0]),
                    Item::fader("decay", [100.0, 2244.5], [58.5, 267.0]),
                    Item::fader("sustain", [177.5, 2244.5], [58.5, 267.0]),
                    Item::fader("release", [255.5, 2244.5], [58.5, 267.0]),
                ],
            },
            Section {
                top: 2537.0,
                height: 207.0,
                screen: false,
                items: &[
                    Item::keys("voice_mode", [30.0, 2594.5], [68.0, 39.0], (1, 3.5)),
                    Item::knob("detune", [122.0, 2594.5], 92.0),
                    Item::knob("glide", [225.5, 2594.5], 92.0),
                ],
            },
            Section {
                top: 2744.0,
                height: 288.5,
                screen: false,
                items: &[
                    Item::knob("arp", [44.0, 2789.0], 92.0),
                    Item::knob("arp_range", [199.5, 2789.0], 92.0),
                    Item::knob("arp_rate", [44.0, 2913.0], 92.0),
                    Item::keys("arp_hold", [221.0, 2925.5], [49.0, 39.0], (1, 3.0)),
                ],
            },
            Section {
                top: 3032.0,
                height: 287.5,
                screen: true,
                items: &[Item::knob("chorus", [122.0, 3201.0], 92.0)],
            },
            Section {
                top: 3319.5,
                height: 284.5,
                screen: false,
                items: &[
                    Item::knob("bend", [18.5, 3377.0], 92.0),
                    Item::knob("bend_range", [122.0, 3364.5], 92.0),
                    Item::fader("bend_filter", [242.5, 3377.0], [58.5, 201.5]),
                ],
            },
            Section {
                top: 3604.5,
                height: 284.5,
                screen: false,
                items: &[Item::fader("level", [139.0, 3662.0], [58.5, 201.5])],
            },
        ],
    },
    Face {
        module: "confu.mono",
        kind: Text::MonoSynth,
        height: 3530.0,
        coat: Some(&MONO),
        sections: &[
            Section {
                top: 197.5,
                height: 175.0,
                screen: false,
                items: &[
                    Item::knob("glide", [18.5, 255.0], 92.0),
                    Item::knob("mod_mix", [122.0, 255.0], 92.0),
                    Item::knob("mod_amount", [225.5, 255.0], 92.0),
                ],
            },
            Section {
                top: 372.5,
                height: 556.5,
                screen: false,
                items: &[
                    Item::knob("osc1_range", [30.5, 433.5], 67.0),
                    Item::knob("drift", [134.5, 430.0], 67.0),
                    Item::knob("osc1_wave", [238.0, 433.5], 67.0),
                    Item::knob("osc2_range", [30.5, 551.0], 67.0),
                    Item::knob("osc2_tune", [122.0, 547.5], 92.0),
                    Item::knob("osc2_wave", [238.0, 551.0], 67.0),
                    Item::knob("osc3_range", [30.5, 686.5], 67.0),
                    Item::knob("osc3_tune", [122.0, 683.0], 92.0),
                    Item::knob("osc3_wave", [238.0, 686.5], 67.0),
                    Item::keys("osc3_keys", [146.0, 821.0], [43.5, 39.0], (1, 1.5)),
                ],
            },
            Section {
                top: 929.0,
                height: 445.5,
                screen: false,
                items: &[
                    Item::knob("osc1_level", [44.0, 986.5], 92.0),
                    Item::knob("noise_level", [200.0, 986.5], 92.0),
                    Item::knob("osc2_level", [44.0, 1121.5], 92.0),
                    Item::keys("noise_color", [217.0, 1124.5], [57.5, 39.0], (1, 1.5)),
                    Item::knob("osc3_level", [44.0, 1257.0], 92.0),
                    Item::knob("loop", [200.0, 1257.0], 92.0),
                ],
            },
            Section {
                top: 1374.5,
                height: 574.0,
                screen: true,
                items: &[
                    Item::knob("cutoff", [16.0, 1556.0], 96.5),
                    Item::knob("emphasis", [122.0, 1556.0], 92.0),
                    Item::knob("contour", [225.5, 1556.0], 92.0),
                    Item::knob("key_track", [30.5, 1696.0], 67.0),
                    Item::keys("mod_filter", [146.0, 1698.5], [43.5, 39.0], (1, 1.5)),
                    Item::knob("f_attack", [225.5, 1696.0], 92.0),
                    Item::knob("f_decay", [44.0, 1831.0], 92.0),
                    Item::knob("f_sustain", [200.0, 1831.0], 92.0),
                ],
            },
            Section {
                top: 1949.0,
                height: 310.5,
                screen: false,
                items: &[
                    Item::knob("a_attack", [44.0, 2006.5], 92.0),
                    Item::knob("a_decay", [200.0, 2006.5], 92.0),
                    Item::knob("a_sustain", [44.0, 2141.5], 92.0),
                    Item::keys("decay_release", [224.0, 2144.5], [43.5, 39.0], (1, 1.5)),
                ],
            },
            Section {
                top: 2259.0,
                height: 175.0,
                screen: false,
                items: &[Item::knob("level", [122.0, 2316.5], 92.0)],
            },
            Section {
                top: 2434.5,
                height: 1090.5,
                screen: false,
                items: &[
                    Item::keys("mod_osc", [42.5, 2521.0], [43.5, 39.0], (1, 1.5)),
                    Item::keys("mod_a", [133.5, 2521.0], [69.0, 39.0], (1, 1.5)),
                    Item::keys("mod_b", [243.5, 2521.0], [56.5, 39.0], (1, 1.8)),
                    Item::knob("lfo_rate", [18.5, 2714.0], 92.0),
                    Item::keys("lfo_shape", [133.5, 2716.5], [69.0, 39.0], (1, 1.5)),
                    Item::keys("lfo_sync", [246.0, 2716.5], [51.0, 39.0], (1, 1.6)),
                    Item::keys("priority", [64.5, 3115.0], [51.0, 39.0], (1, 1.8)),
                    Item::keys("retrigger", [214.0, 3115.0], [63.0, 39.0], (1, 2.0)),
                    Item::knob("bend", [56.5, 3281.5], 67.0),
                    Item::knob("bend_range", [212.0, 3281.5], 67.0),
                    Item::knob("vel_cutoff", [30.5, 3431.5], 67.0),
                    Item::knob("vel_contour", [134.5, 3431.5], 67.0),
                    Item::knob("vel_loudness", [238.0, 3431.5], 67.0),
                ],
            },
        ],
    },
    Face {
        module: "confu.acid",
        kind: Text::BassSynth,
        height: 1320.5,
        coat: Some(&ACID),
        sections: &[
            Section {
                top: 197.5,
                height: 303.5,
                screen: false,
                items: &[
                    Item::knob("tuning", [44.0, 255.0], 92.0),
                    Item::knob("slide", [200.0, 255.0], 92.0),
                    Item::keys("waveform", [58.0, 393.0], [64.0, 39.0], (1, 1.5)),
                    Item::keys("voicing", [212.5, 393.0], [67.0, 39.0], (1, 1.5)),
                ],
            },
            Section {
                top: 501.0,
                height: 464.0,
                screen: true,
                items: &[
                    Item::knob("cutoff", [29.0, 682.0], 122.0),
                    Item::knob("resonance", [200.0, 682.0], 92.0),
                    Item::knob("env_mod", [44.0, 847.5], 92.0),
                    Item::knob("decay", [200.0, 847.5], 92.0),
                ],
            },
            Section {
                top: 965.0,
                height: 175.0,
                screen: false,
                items: &[
                    Item::knob("accent", [44.0, 1022.5], 92.0),
                    Item::lamp("accented", [226.5, 1022.5], 39.0),
                ],
            },
            Section {
                top: 1140.0,
                height: 175.0,
                screen: false,
                items: &[Item::knob("level", [122.0, 1197.5], 92.0)],
            },
        ],
    },
    Face {
        module: "confu.strings",
        kind: Text::ModelledStrings,
        height: 1323.0,
        coat: None,
        sections: &[
            Section {
                top: 197.5,
                height: 455.0,
                screen: false,
                items: &[
                    Item::keys("instrument", [48.0, 255.0], [84.0, 48.0], (1, 3.5)),
                    Item::knob("pressure", [200.0, 255.0], 92.0),
                    Item::knob("place", [200.0, 395.0], 92.0),
                    Item::knob("body", [44.0, 535.0], 92.0),
                    Item::knob("level", [200.0, 535.0], 92.0),
                ],
            },
            Section {
                top: 652.5,
                height: 315.0,
                screen: false,
                items: &[
                    Item::keys("stroke", [48.0, 710.0], [84.0, 39.0], (1, 3.5)),
                    Item::knob("attack", [200.0, 710.0], 92.0),
                    Item::knob("release", [44.0, 850.0], 92.0),
                    Item::knob("glide", [200.0, 850.0], 92.0),
                ],
            },
            Section {
                top: 967.5,
                height: 175.0,
                screen: false,
                items: &[
                    Item::knob("players", [18.5, 1025.0], 92.0),
                    Item::knob("drift", [122.0, 1025.0], 92.0),
                    Item::knob("width", [225.5, 1025.0], 92.0),
                ],
            },
            Section {
                top: 1142.5,
                height: 175.0,
                screen: false,
                items: &[
                    Item::knob("vibrato", [44.0, 1200.0], 92.0),
                    Item::knob("vibrato_speed", [200.0, 1200.0], 92.0),
                ],
            },
        ],
    },
];
