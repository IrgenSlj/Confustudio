//! What the printed faces wear: each instrument's picture, its caps and
//! keys and its inks, and where its controls stand on the pads' place.

use egui::Color32;

use super::Item;
use crate::fittings::knob::Make;
use crate::fittings::{INK, IVORY, LINEN, MILK, hex};

/// What a printed face wears.
#[derive(Debug)]
pub struct Coat {
    /// Its pictures' name.
    pub print: &'static str,
    /// Its name plate.
    pub plate: Color32,
    /// Its panel, until the picture of it is there.
    pub ground: Color32,
    /// The ink of the names on it.
    pub ink: Color32,
    pub make: Make,
    /// Its caps, and their pointers.
    pub cap: [Color32; 2],
    /// Its keys while they are on, and those in other colours.
    pub key: Color32,
    pub others: &'static [(&'static str, Color32)],
    /// How its sections and groups are headed.
    pub heads: Heads,
    /// The scale of its names on the pads, and how wide they may be.
    pub names: [f32; 2],
    /// How far under its keys the pads have a name's baseline.
    pub under: f32,
    /// Its controls on the pads.
    pub groups: &'static [Group],
    /// Where the pads have the picture of its chorus.
    pub chorus: Option<[f32; 4]>,
}

impl Coat {
    /// The colour of `param`'s keys while they are on.
    pub fn key(&self, param: &str) -> Color32 {
        let other = self.others.iter().find(|(name, _)| *name == param);
        other.map_or(self.key, |(_, colour)| *colour)
    }
}

/// How the parts of a panel are headed.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum Heads {
    /// Plain, at the left.
    Plain,
    /// In the middle, on the pads at the foot.
    Foot,
    /// White on a band of colour.
    Band,
    /// Light on a dark tab, in the middle.
    Tab,
}

/// Controls that stand together on the pads, on a page [`WIDE`] by [`TALL`].
#[derive(Clone, Copy, Debug)]
pub struct Group {
    pub name: &'static str,
    /// Its left, top, width and height.
    pub rect: [f32; 4],
    pub items: &'static [Item],
}

/// The page on the pads, in its units, and its picture's width at the left.
pub const WIDE: f32 = 732.6;
pub const TALL: f32 = 477.0;
pub const STRIPE: f32 = 151.5;

/// The group that is dark on AcidLove's light panel.
pub const DARK: &str = "Accent";

/// The piano: a stage under spotlights.
pub const PIANO: Coat = Coat {
    print: "piano",
    plate: hex(0xd7_9a3c),
    ground: hex(0x0d_0b0e),
    ink: IVORY,
    make: Make::Brass,
    cap: [hex(0xfc_eccc), INK],
    key: IVORY,
    others: &[],
    heads: Heads::Plain,
    names: [1.0, 150.0],
    under: 15.6,
    groups: &[
        Group {
            name: "Tone",
            rect: [160.0, 8.0, 564.6, 231.0],
            items: &[
                Item::knob("hardness", [198.0, 80.0], 112.0),
                Item::knob("body", [386.0, 80.0], 112.0),
                Item::knob("bridge_coupling", [574.0, 80.0], 112.0),
                Item::knob("width", [198.0, 304.0], 112.0),
                Item::knob("level", [386.0, 304.0], 112.0),
            ],
        },
        Group {
            name: "Pedal",
            rect: [536.0, 239.0, 188.6, 230.0],
            items: &[Item::keys(
                "sustain",
                [555.0, 312.0],
                [150.0, 46.5],
                (1, 3.0),
            )],
        },
    ],
    chorus: None,
};

/// PolyPragmon: a hero in a cape.
pub const POLY: Coat = Coat {
    print: "poly",
    plate: hex(0x21_6c82),
    ground: hex(0x29_282a),
    ink: LINEN,
    make: Make::Step,
    cap: [hex(0x17_151a), hex(0xff_5a36)],
    key: hex(0xf4_e0bb),
    others: &[
        ("saw", hex(0xf7_9523)),
        ("pulse", hex(0xfe_ce2f)),
        ("arp_hold", hex(0xfe_ce2f)),
    ],
    heads: Heads::Band,
    names: [0.88, 66.0],
    under: 13.6,
    groups: &[
        Group {
            name: "Oscillator",
            rect: [153.2, 8.0, 416.0, 154.0],
            items: &[
                Item::keys("range", [158.9, 28.0], [52.0, 35.3], (1, 3.0)),
                Item::keys("pwm_source", [217.9, 28.0], [62.0, 35.3], (1, 3.0)),
                Item::keys("saw", [286.9, 28.0], [45.0, 42.0], (2, 2.0)),
                Item::keys("pulse", [286.9, 90.0], [45.0, 42.0], (2, 2.0)),
                Item::fader("osc_lfo", [392.9, 28.0], [40.0, 112.0]).named("LFO"),
                Item::fader("pw", [435.9, 28.0], [40.0, 112.0]).named("Width"),
                Item::fader("sub", [478.9, 28.0], [40.0, 112.0]),
                Item::fader("noise", [521.9, 28.0], [40.0, 112.0]),
            ],
        },
        Group {
            name: "High-pass",
            rect: [569.2, 8.0, 68.0, 154.0],
            items: &[Item::knob("hpf", [578.2, 53.0], 50.0)],
        },
        Group {
            name: "Chorus",
            rect: [637.2, 8.0, 89.7, 154.0],
            items: &[Item::knob("chorus", [656.9, 28.0], 50.0)],
        },
        Group {
            name: "Filter",
            rect: [153.2, 162.0, 340.0, 154.0],
            items: &[
                Item::knob("cutoff", [157.9, 194.0], 76.0),
                Item::fader("resonance", [236.9, 182.0], [40.0, 112.0]),
                Item::keys("env_polarity", [283.9, 182.0], [38.0, 54.5], (1, 3.0))
                    .named("Polarity"),
                Item::knob("vel_cutoff", [446.9, 209.0], 46.0).named("Velocity"),
                Item::fader("env_amount", [328.9, 182.0], [40.0, 112.0]).named("Env"),
                Item::fader("filter_lfo", [369.9, 182.0], [40.0, 112.0]).named("LFO"),
                Item::fader("key_track", [410.9, 182.0], [40.0, 112.0]).named("Keys"),
            ],
        },
        Group {
            name: "Envelope",
            rect: [493.2, 162.0, 178.0, 154.0],
            items: &[
                Item::fader("attack", [498.9, 182.0], [40.0, 112.0]),
                Item::fader("decay", [541.9, 182.0], [40.0, 112.0]),
                Item::fader("sustain", [584.9, 182.0], [40.0, 112.0]),
                Item::fader("release", [627.9, 182.0], [40.0, 112.0]),
            ],
        },
        Group {
            name: "Output",
            rect: [671.2, 162.0, 55.7, 154.0],
            items: &[Item::fader("level", [681.9, 182.0], [40.0, 112.0])],
        },
        Group {
            name: "LFO",
            rect: [153.2, 316.0, 126.0, 153.0],
            items: &[
                Item::fader("lfo_rate", [159.9, 336.0], [40.0, 112.0]).named("Rate"),
                Item::fader("lfo_delay", [199.9, 336.0], [40.0, 112.0]).named("Delay"),
                Item::knob("lfo_sync", [231.9, 363.0], 46.0).named("Sync"),
            ],
        },
        Group {
            name: "Voice",
            rect: [279.2, 316.0, 118.0, 153.0],
            items: &[
                Item::keys("voice_mode", [284.9, 336.0], [50.0, 35.3], (1, 3.0)),
                Item::knob("detune", [341.9, 336.0], 50.0),
                Item::knob("glide", [341.9, 398.0], 50.0),
            ],
        },
        Group {
            name: "Arpeggio",
            rect: [397.2, 316.0, 118.0, 153.0],
            items: &[
                Item::knob("arp", [402.9, 336.0], 50.0).named("Mode"),
                Item::knob("arp_range", [402.9, 398.0], 50.0).named("Range"),
                Item::knob("arp_rate", [460.9, 336.0], 50.0).named("Rate"),
                Item::keys("arp_hold", [462.9, 398.0], [46.0, 20.0], (1, 2.0)).named("Hold"),
            ],
        },
        Group {
            name: "Bender",
            rect: [515.2, 316.0, 106.0, 153.0],
            items: &[
                Item::knob("bend", [520.9, 336.0], 50.0),
                Item::knob("bend_range", [520.9, 398.0], 50.0).named("Range"),
                Item::fader("bend_filter", [577.9, 336.0], [40.0, 112.0]).named("Filter"),
            ],
        },
        Group {
            name: "Amp",
            rect: [621.2, 316.0, 105.7, 153.0],
            items: &[
                Item::keys("amp_mode", [626.9, 336.0], [48.0, 20.0], (1, 2.0)).named("Mode"),
                Item::knob("vel_amp", [625.9, 398.0], 50.0).named("Velocity"),
                Item::fader("amp_level", [682.9, 336.0], [40.0, 112.0]).named("Level"),
            ],
        },
    ],
    chorus: Some([643.9, 91.0, 76.0, 48.0]),
};

/// MonoCeros' second colour of keys.
const BLUE: Color32 = hex(0x9a_c8c5);

/// MonoCeros: a charging rhino.
pub const MONO: Coat = Coat {
    print: "mono",
    plate: hex(0xe2_572b),
    ground: hex(0x1b_1a1c),
    ink: MILK,
    make: Make::Fluted,
    cap: [hex(0xf8_7039), MILK],
    key: hex(0xf8_7039),
    others: &[
        ("osc3_keys", BLUE),
        ("noise_color", BLUE),
        ("decay_release", BLUE),
        ("mod_filter", BLUE),
        ("lfo_shape", BLUE),
        ("lfo_sync", BLUE),
    ],
    heads: Heads::Foot,
    names: [0.78, 66.0],
    under: 13.0,
    groups: &[
        Group {
            name: "Controllers",
            rect: [152.5, 9.0, 82.0, 459.0],
            items: &[
                Item::knob("glide", [169.5, 22.0], 48.0),
                Item::keys("priority", [167.5, 283.6], [52.0, 12.3], (1, 2.5)),
                Item::keys("retrigger", [167.5, 369.6], [52.0, 15.8], (1, 2.5)),
                Item::knob("bend", [169.5, 100.0], 48.0),
                Item::knob("bend_range", [169.5, 178.0], 48.0),
            ],
        },
        Group {
            name: "Modulation",
            rect: [234.5, 9.0, 118.0, 459.0],
            items: &[
                Item::knob("mod_mix", [240.0, 22.0], 48.0).named("Mix"),
                Item::knob("mod_amount", [299.0, 22.0], 48.0).named("Amount"),
                Item::keys("mod_a", [239.0, 105.6], [50.0, 15.8], (1, 2.5)).named("Source A"),
                Item::keys("mod_b", [298.0, 97.6], [50.0, 12.3], (1, 2.5)).named("Source B"),
                Item::knob("lfo_rate", [240.0, 178.0], 48.0),
                Item::keys("lfo_shape", [298.0, 183.6], [50.0, 15.8], (1, 2.5)),
                Item::keys("lfo_sync", [239.0, 291.6], [25.4, 15.8], (4, 2.5)),
                Item::knob("vel_cutoff", [240.0, 364.0], 48.0),
                Item::knob("vel_contour", [299.0, 364.0], 48.0),
            ],
        },
        Group {
            name: "Oscillators",
            rect: [352.5, 9.0, 206.0, 265.0],
            items: &[
                Item::knob("osc1_range", [357.0, 22.0], 48.0).named("Range 1"),
                Item::knob("drift", [410.5, 22.0], 48.0),
                Item::knob("osc1_wave", [464.0, 22.0], 48.0).named("Wave 1"),
                Item::knob("osc2_range", [357.0, 100.0], 48.0).named("Range 2"),
                Item::knob("osc2_tune", [410.5, 100.0], 48.0).named("Tune 2"),
                Item::knob("osc2_wave", [464.0, 100.0], 48.0).named("Wave 2"),
                Item::knob("osc3_range", [357.0, 178.0], 48.0).named("Range 3"),
                Item::knob("osc3_tune", [410.5, 178.0], 48.0).named("Tune 3"),
                Item::knob("osc3_wave", [464.0, 178.0], 48.0).named("Wave 3"),
                Item::keys("osc3_keys", [518.0, 183.6], [34.0, 15.8], (1, 2.5)).named("Keys 3"),
                Item::keys("mod_osc", [518.0, 27.6], [34.0, 15.8], (1, 2.5)).named("Mod"),
            ],
        },
        Group {
            name: "Mixer",
            rect: [352.5, 274.0, 150.0, 194.0],
            items: &[
                Item::knob("osc1_level", [354.5, 286.0], 48.0).named("Osc 1"),
                Item::knob("noise_level", [354.5, 364.0], 48.0),
                Item::knob("osc2_level", [403.5, 286.0], 48.0).named("Osc 2"),
                Item::keys("noise_color", [407.5, 369.6], [40.0, 15.8], (1, 2.5)).named("Color"),
                Item::knob("osc3_level", [452.5, 286.0], 48.0).named("Osc 3"),
                Item::knob("loop", [452.5, 364.0], 48.0),
            ],
        },
        Group {
            name: "Output",
            rect: [502.5, 274.0, 56.0, 194.0],
            items: &[Item::knob("level", [506.5, 325.0], 48.0)],
        },
        Group {
            name: "Filter",
            rect: [558.5, 9.0, 168.0, 265.0],
            items: &[
                Item::knob("cutoff", [564.5, 22.0], 48.0),
                Item::knob("emphasis", [618.5, 22.0], 48.0),
                Item::knob("contour", [672.5, 22.0], 48.0),
                Item::knob("key_track", [672.5, 178.0], 48.0),
                Item::keys("mod_filter", [566.5, 183.6], [44.0, 15.8], (1, 2.5)).named("Mod"),
                Item::knob("f_attack", [564.5, 100.0], 48.0).named("Attack"),
                Item::knob("f_decay", [618.5, 100.0], 48.0).named("Decay"),
                Item::knob("f_sustain", [672.5, 100.0], 48.0).named("Sustain"),
            ],
        },
        Group {
            name: "Loudness",
            rect: [558.5, 274.0, 168.0, 194.0],
            items: &[
                Item::knob("a_attack", [564.5, 286.0], 48.0).named("Attack"),
                Item::knob("a_decay", [618.5, 286.0], 48.0).named("Decay"),
                Item::knob("a_sustain", [672.5, 286.0], 48.0).named("Sustain"),
                Item::keys("decay_release", [566.5, 369.6], [44.0, 15.8], (1, 2.5))
                    .named("Release"),
                Item::knob("vel_loudness", [672.5, 364.0], 48.0).named("Velocity"),
            ],
        },
    ],
    chorus: None,
};

/// AcidLove: a melting smiley beside a heart.
pub const ACID: Coat = Coat {
    print: "acid",
    plate: hex(0xff_d22e),
    ground: hex(0xbd_bbb3),
    ink: INK,
    make: Make::Silver,
    cap: [hex(0xe4_e4e2), INK],
    key: hex(0xfd_d52c),
    others: &[],
    heads: Heads::Tab,
    names: [1.0, 120.0],
    under: 15.6,
    groups: &[
        Group {
            name: "Voice",
            rect: [160.0, 8.0, 564.6, 150.0],
            items: &[
                Item::knob("tuning", [190.0, 43.0], 80.0),
                Item::knob("slide", [331.0, 43.0], 80.0),
                Item::keys("waveform", [448.0, 42.0], [128.0, 37.0], (1, 3.0)),
                Item::keys("voicing", [589.0, 42.0], [128.0, 37.0], (1, 3.0)),
            ],
        },
        Group {
            name: "Filter",
            rect: [160.0, 158.0, 564.6, 159.0],
            items: &[
                Item::knob("cutoff", [180.0, 189.0], 100.0),
                Item::knob("resonance", [321.0, 189.0], 100.0),
                Item::knob("env_mod", [462.0, 189.0], 100.0),
                Item::knob("decay", [613.0, 199.0], 80.0),
            ],
        },
        Group {
            name: "Accent",
            rect: [160.0, 317.0, 283.0, 152.0],
            items: &[
                Item::knob("accent", [190.0, 354.0], 80.0),
                Item::lamp("accented", [351.5, 374.0], 39.0),
            ],
        },
        Group {
            name: "Output",
            rect: [443.0, 317.0, 281.6, 152.0],
            items: &[Item::knob("level", [543.5, 354.0], 80.0)],
        },
    ],
    chorus: None,
};
