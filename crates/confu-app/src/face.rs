//! An instrument's face in the instrument panel, laid out as the first
//! version drew it (`tests/oracle/faces.json` holds its measures): a slot
//! for its art under its name and what it is, then one section for each
//! of its pages, top to bottom, with each param's control where it stood.
//! Knobs turn with a finger drawn up or down, faders the same way; a
//! switch has a key for each of its settings, and a lamp turns on and
//! off. A section with a screen shows a plain plate until the screen is
//! drawn, as each art slot does until its art is.

use confu_song::{Block, Project, descriptor};
use confu_widgets::strings::Text;
use confu_widgets::style::{colour, round};
use confu_widgets::tokens::Tokens;
use egui::accesskit::Role;
use egui::{Align2, Color32, Id, Rect, Sense, Stroke, StrokeKind, Ui, WidgetInfo, pos2, vec2};

use crate::app::Action;
use crate::control::{Control, Param, Target};
use crate::order;
use crate::pedal::{Cap, decal, font, ring, screw, turn, under};
use crate::view::{Asks, Sideways, pressed, steer};

/// A face's width, in its units.
pub const WIDTH: f32 = 336.0;
/// The rim round the art slot and the sections.
const RIM: f32 = 5.5;
const RADIUS: f32 = 12.0;
/// The art slot's height under the rim.
const ART: f32 = 192.0;
/// The name's decal and what it is, under it: left, tops, heights, type.
const TITLE_X: f32 = 17.0;
const TITLE: [f32; 3] = [21.0, 22.0, 15.0];
const KIND: [f32; 3] = [47.0, 17.0, 11.0];
/// The two screws at the top, their inset and size.
const SCREW_INSET: f32 = 9.0;
const SCREW: f32 = 10.5;
/// A section's head: its inset, its distance below the section's top,
/// its height and type; the screen's top under the section's.
const HEAD_X: f32 = 16.0 - RIM;
const HEAD_Y: f32 = 11.5;
const HEAD: f32 = 23.0;
const HEAD_TYPE: f32 = 12.0;
const SCREEN_Y: f32 = 43.0;
const SCREEN: f32 = 115.0;
/// A legend's height under a fader, and its type.
const LEGEND: f32 = 23.0;
const LEGEND_TYPE: f32 = 11.0;
/// A fader's cap.
const CAP: [f32; 2] = [40.0, 22.0];

/// An instrument's face.
#[derive(Clone, Copy, Debug)]
pub struct Face {
    /// The module it shows.
    pub module: &'static str,
    /// What it is, under its name.
    pub kind: Text,
    /// Its height, in its units.
    pub height: f32,
    /// A dark enclosure, with light ink.
    pub dark: bool,
    /// Its caps, print and sky.
    pub kit: Kit,
    /// One section for each of its pages, in order.
    pub sections: &'static [Section],
}

/// One of a face's sections: the page of the same place in its module.
#[derive(Clone, Copy, Debug)]
pub struct Section {
    /// Its top and height in the face.
    pub top: f32,
    pub height: f32,
    /// Whether a screen sits at its top.
    pub screen: bool,
    /// Its controls.
    pub items: &'static [Item],
}

/// A control on a face, at its top left in the face.
#[derive(Clone, Copy, Debug)]
pub struct Item {
    /// The param it sets.
    pub param: &'static str,
    pub at: [f32; 2],
    pub size: [f32; 2],
    pub kind: Kind,
}

impl Item {
    /// A knob `size` wide.
    const fn knob(param: &'static str, at: [f32; 2], size: f32) -> Self {
        let size = [size, size];
        let kind = Kind::Knob;
        Self {
            param,
            at,
            size,
            kind,
        }
    }

    /// A lamp `size` wide.
    const fn lamp(param: &'static str, at: [f32; 2], size: f32) -> Self {
        let size = [size, size];
        let kind = Kind::Lamp;
        Self {
            param,
            at,
            size,
            kind,
        }
    }

    /// A fader.
    const fn fader(param: &'static str, at: [f32; 2], size: [f32; 2]) -> Self {
        let kind = Kind::Fader;
        Self {
            param,
            at,
            size,
            kind,
        }
    }

    /// The key for setting `index`.
    const fn pick(param: &'static str, index: u8, at: [f32; 2], size: [f32; 2]) -> Self {
        let kind = Kind::Option(index);
        Self {
            param,
            at,
            size,
            kind,
        }
    }
}

/// Which instrument's kit a face wears: its knob caps and its print.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum Kit {
    /// The piano: a stage under spotlights.
    Piano,
    /// PolyPragmon: an archer drawing a bow.
    Poly,
    /// MonoCeros: a charging rhino.
    Mono,
    /// AcidLove: a melting smiley beside a heart.
    Acid,
}

impl Kit {
    /// Its knob caps: their share of the knob's width, and colour.
    fn cap(self, tokens: &Tokens) -> Cap {
        let p = &tokens.pedal;
        let (inset, fill) = match self {
            Kit::Piano => (0.17, p.piano_cap),
            Kit::Poly => (0.17, p.poly_cap),
            Kit::Mono => (0.12, p.mono_cap),
            Kit::Acid => (0.17, p.acid_cap),
        };
        Cap(1.0 - 2.0 * inset, colour(fill))
    }

    /// The colour of its print's top: its art slot's plate until the
    /// print is drawn.
    pub(crate) fn sky(self, tokens: &Tokens) -> Color32 {
        let p = &tokens.pedal;
        colour(match self {
            Kit::Piano => p.piano_sky,
            Kit::Poly => p.poly_sky,
            Kit::Mono => p.mono_sky,
            Kit::Acid => p.acid_sky,
        })
    }
}

/// What a control is.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum Kind {
    /// A round knob, turned.
    Knob,
    /// An upright fader.
    Fader,
    /// The key for one setting of a stepped param.
    Option(u8),
    /// A lamp, on or off.
    Lamp,
}

/// The first version's faces.
pub const FACES: &[Face] = &[
    Face {
        module: "confu.piano",
        kind: Text::ModelledGrand,
        height: 682.5,
        dark: true,
        kit: Kit::Piano,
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
                items: &[
                    Item::pick("sustain", 0, [139.5, 570.0], [57.0, 39.0]),
                    Item::pick("sustain", 1, [139.5, 612.5], [57.0, 39.0]),
                ],
            },
        ],
    },
    Face {
        module: "confu.poly",
        kind: Text::PolySynth,
        height: 3894.5,
        dark: false,
        kit: Kit::Poly,
        sections: &[
            Section {
                top: 197.5,
                height: 284.5,
                screen: false,
                items: &[
                    Item::fader("lfo_rate", [35.0, 255.0], [58.5, 201.5]),
                    Item::fader("lfo_delay", [139.0, 255.0], [58.5, 201.5]),
                    Item::knob("lfo_sync", [238.0, 255.0], 67.0),
                ],
            },
            Section {
                top: 482.0,
                height: 576.5,
                screen: false,
                items: &[
                    Item::pick("range", 0, [67.0, 539.5], [46.5, 39.0]),
                    Item::pick("range", 1, [67.0, 582.0], [46.5, 39.0]),
                    Item::pick("range", 2, [67.0, 624.5], [46.5, 39.0]),
                    Item::pick("pwm_source", 0, [210.5, 539.5], [71.0, 39.0]),
                    Item::pick("pwm_source", 1, [210.5, 582.0], [71.0, 39.0]),
                    Item::pick("pwm_source", 2, [210.5, 624.5], [71.0, 39.0]),
                    Item::pick("saw", 0, [65.5, 707.0], [49.0, 39.0]),
                    Item::pick("saw", 1, [65.5, 749.0], [49.0, 39.0]),
                    Item::pick("pulse", 0, [221.0, 707.0], [49.0, 39.0]),
                    Item::pick("pulse", 1, [221.0, 749.0], [49.0, 39.0]),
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
                items: &[Item::knob("hpf", [134.5, 1116.0], 67.0)],
            },
            Section {
                top: 1249.0,
                height: 653.5,
                screen: true,
                items: &[
                    Item::knob("cutoff", [16.0, 1430.0], 96.5),
                    Item::fader("resonance", [139.0, 1430.0], [58.5, 201.5]),
                    Item::pick("env_polarity", 0, [234.0, 1430.0], [40.0, 39.0]),
                    Item::pick("env_polarity", 1, [234.0, 1472.5], [40.0, 39.0]),
                    Item::knob("vel_cutoff", [223.5, 1553.0], 39.0),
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
                    Item::pick("amp_mode", 0, [16.0, 1959.5], [58.0, 39.0]),
                    Item::pick("amp_mode", 1, [16.0, 2002.0], [58.0, 39.0]),
                    Item::knob("vel_amp", [16.0, 2082.5], 39.0),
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
                    Item::pick("voice_mode", 0, [30.0, 2594.5], [68.0, 39.0]),
                    Item::pick("voice_mode", 1, [30.0, 2637.0], [68.0, 39.0]),
                    Item::pick("voice_mode", 2, [30.0, 2679.5], [68.0, 39.0]),
                    Item::knob("detune", [122.0, 2594.5], 92.0),
                    Item::knob("glide", [225.5, 2594.5], 92.0),
                ],
            },
            Section {
                top: 2744.0,
                height: 288.5,
                screen: false,
                items: &[
                    Item::knob("arp", [56.5, 2801.5], 67.0),
                    Item::knob("arp_range", [212.0, 2801.5], 67.0),
                    Item::knob("arp_rate", [56.5, 2925.5], 67.0),
                    Item::pick("arp_hold", 0, [221.0, 2925.5], [49.0, 39.0]),
                    Item::pick("arp_hold", 1, [221.0, 2967.5], [49.0, 39.0]),
                ],
            },
            Section {
                top: 3032.0,
                height: 287.5,
                screen: true,
                items: &[Item::knob("chorus", [134.5, 3213.5], 67.0)],
            },
            Section {
                top: 3319.5,
                height: 284.5,
                screen: false,
                items: &[
                    Item::knob("bend", [18.5, 3377.0], 92.0),
                    Item::knob("bend_range", [134.5, 3377.0], 67.0),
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
        dark: true,
        kit: Kit::Mono,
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
                    Item::pick("osc3_keys", 0, [146.0, 821.0], [43.5, 39.0]),
                    Item::pick("osc3_keys", 1, [146.0, 861.5], [43.5, 39.0]),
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
                    Item::pick("noise_color", 0, [217.0, 1124.5], [57.5, 39.0]),
                    Item::pick("noise_color", 1, [217.0, 1165.0], [57.5, 39.0]),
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
                    Item::pick("mod_filter", 0, [146.0, 1698.5], [43.5, 39.0]),
                    Item::pick("mod_filter", 1, [146.0, 1739.0], [43.5, 39.0]),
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
                    Item::pick("decay_release", 0, [224.0, 2144.5], [43.5, 39.0]),
                    Item::pick("decay_release", 1, [224.0, 2185.0], [43.5, 39.0]),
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
                    Item::pick("mod_osc", 0, [42.5, 2521.0], [43.5, 39.0]),
                    Item::pick("mod_osc", 1, [42.5, 2561.5], [43.5, 39.0]),
                    Item::pick("mod_a", 0, [133.5, 2521.0], [69.0, 39.0]),
                    Item::pick("mod_a", 1, [133.5, 2561.5], [69.0, 39.0]),
                    Item::pick("mod_b", 0, [243.5, 2521.0], [56.5, 39.0]),
                    Item::pick("mod_b", 1, [243.5, 2561.5], [56.5, 39.0]),
                    Item::pick("mod_b", 2, [243.5, 2602.5], [56.5, 39.0]),
                    Item::knob("lfo_rate", [18.5, 2714.0], 92.0),
                    Item::pick("lfo_shape", 0, [133.5, 2716.5], [69.0, 39.0]),
                    Item::pick("lfo_shape", 1, [133.5, 2757.0], [69.0, 39.0]),
                    Item::pick("lfo_sync", 0, [246.0, 2716.5], [51.0, 39.0]),
                    Item::pick("lfo_sync", 1, [246.0, 2757.0], [51.0, 39.0]),
                    Item::pick("lfo_sync", 2, [246.0, 2797.5], [51.0, 39.0]),
                    Item::pick("lfo_sync", 3, [246.0, 2838.5], [51.0, 39.0]),
                    Item::pick("lfo_sync", 4, [246.0, 2879.0], [51.0, 39.0]),
                    Item::pick("lfo_sync", 5, [246.0, 2919.5], [51.0, 39.0]),
                    Item::pick("lfo_sync", 6, [246.0, 2960.5], [51.0, 39.0]),
                    Item::pick("lfo_sync", 7, [246.0, 3001.0], [51.0, 39.0]),
                    Item::pick("priority", 0, [64.5, 3115.0], [51.0, 39.0]),
                    Item::pick("priority", 1, [64.5, 3156.0], [51.0, 39.0]),
                    Item::pick("priority", 2, [64.5, 3196.5], [51.0, 39.0]),
                    Item::pick("retrigger", 0, [214.0, 3115.0], [63.0, 39.0]),
                    Item::pick("retrigger", 1, [214.0, 3156.0], [63.0, 39.0]),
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
        dark: false,
        kit: Kit::Acid,
        sections: &[
            Section {
                top: 197.5,
                height: 303.5,
                screen: false,
                items: &[
                    Item::knob("tuning", [44.0, 255.0], 92.0),
                    Item::knob("slide", [200.0, 255.0], 92.0),
                    Item::pick("waveform", 0, [58.0, 393.0], [64.0, 39.0]),
                    Item::pick("waveform", 1, [58.0, 433.5], [64.0, 39.0]),
                    Item::pick("voicing", 0, [212.5, 393.0], [67.0, 39.0]),
                    Item::pick("voicing", 1, [212.5, 433.5], [67.0, 39.0]),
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
];

/// The face showing `module`, if one does.
pub fn face(module: &str) -> Option<&'static Face> {
    FACES.iter().find(|f| f.module == module)
}

/// Draws `block`'s face with its top left at `at`, `u` points a unit,
/// clipped to `clip`, its sections in the player's `order`; asks for the
/// edits its controls make. Returns the sections' names in their new
/// order, when the player moved one by its grip.
pub fn show(
    ui: &mut Ui,
    (at, u, clip): (egui::Pos2, f32, Rect),
    (project, block, face): (&Project, &Block, &Face),
    order: &[String],
    tokens: &Tokens,
    asks: &mut Asks,
) -> Option<Vec<String>> {
    let c = &tokens.colours;
    let place = |x: f32, y: f32| at + vec2(x, y) * u;
    let rect = Rect::from_min_size(at, vec2(WIDTH, face.height) * u);
    if !clip.intersects(rect) {
        return None;
    }
    let module = descriptor(block.module)?;
    let painter = ui.painter_at(clip);
    let (body, well, ink) = if face.dark {
        (c.ink_950, c.ink_900, c.milk_100)
    } else {
        (c.grey_400, c.grey_300, c.ink)
    };
    let ink = colour(ink);
    painter.rect_filled(rect, round(RADIUS * u), colour(body));
    let art = Rect::from_min_size(place(RIM, RIM), vec2(WIDTH - 2.0 * RIM, ART) * u);
    painter.rect_filled(art, round((RADIUS - RIM) * u), face.kit.sky(tokens));
    for x in [SCREW_INSET, WIDTH - SCREW_INSET - SCREW] {
        let centre = place(x + SCREW / 2.0, SCREW_INSET + SCREW / 2.0);
        screw(&painter, (centre, SCREW * u, 45.0), u, tokens);
    }
    let title = colour(c.ink);
    let words = [
        (module.name.to_owned(), TITLE),
        (face.kind.name().to_owned(), KIND),
    ];
    for (words, [top, tall, size]) in words {
        let at = place(TITLE_X, top);
        decal(
            &painter,
            (at, words.to_uppercase()),
            (u, size, tall, title),
            tokens,
        );
    }
    crate::sliders::node(
        ui,
        rect.intersect(clip),
        module.name,
        (Role::Group, module.name),
    );
    // Each section keeps its height and the gap after it, in its new place.
    let sections = face
        .sections
        .iter()
        .enumerate()
        .zip(module.block.pages.iter());
    let sections = order::ordered(sections.collect(), |((_, _), page)| page.name, order);
    let mut top = face.sections.first().map_or(0.0, |s| s.top);
    let placed: Vec<(f32, &Section, &str)> = (sections.iter())
        .map(|&((index, section), page)| {
            let next = face.sections.get(index + 1);
            let gap = next.map_or(0.0, |n| n.top - section.top - section.height);
            let at = top;
            top += section.height + gap;
            (at, section, page.name)
        })
        .collect();
    let slots: Vec<Rect> = (placed.iter())
        .map(|&(top, section, _)| {
            Rect::from_min_size(place(RIM, top), vec2(WIDTH - 2.0 * RIM, section.height) * u)
        })
        .collect();
    let mut moved = None;
    for (index, (&(top, section, name), &frame)) in placed.iter().zip(&slots).enumerate() {
        let shift = (top - section.top) * u;
        if !clip.intersects(frame) {
            continue;
        }
        painter.rect(
            frame.shrink(RIM / 2.0 * u),
            round((RADIUS - RIM) * u),
            colour(well),
            Stroke::new(u, Color32::from_black_alpha(40)),
            StrokeKind::Inside,
        );
        let head = pos2(
            frame.left() + HEAD_X * u,
            frame.top() + (HEAD_Y + HEAD / 2.0) * u,
        );
        let galley = painter.layout_no_wrap(name.to_uppercase(), font(HEAD_TYPE * u), ink);
        let rule = head.x + galley.size().x + HEAD_X * u;
        painter.galley(pos2(head.x, head.y - galley.size().y / 2.0), galley, ink);
        let grip = Rect::from_min_size(
            pos2(
                frame.right() - (HEAD_X + HEAD) * u,
                frame.top() + HEAD_Y * u,
            ),
            vec2(HEAD, HEAD) * u,
        );
        let end = if slots.len() > 1 {
            grip.left() - HEAD_X / 2.0 * u
        } else {
            frame.right() - HEAD_X * u
        };
        if slots.len() > 1 {
            let label = Text::MoveSection.with(name);
            if let Some(to) = order::grip(ui, grip, (name, index, &slots), &label, tokens) {
                let names: Vec<&str> = placed.iter().map(|&(_, _, name)| name).collect();
                moved = Some(order::moved(&names, index, to));
            }
        }
        if rule < end {
            painter.line_segment(
                [pos2(rule, head.y), pos2(end, head.y)],
                Stroke::new(u, ink.gamma_multiply(0.4)),
            );
        }
        if section.screen {
            let screen = Rect::from_min_size(
                pos2(head.x, frame.top() + SCREEN_Y * u),
                vec2(WIDTH - 2.0 * (RIM + HEAD_X), SCREEN) * u,
            );
            painter.rect(
                screen,
                round(6.0 * u),
                colour(c.screen),
                Stroke::new(2.0 * u, colour(c.screen_bezel)),
                StrokeKind::Outside,
            );
        }
        crate::sliders::node(ui, frame.intersect(clip), name, (Role::Group, name));
        for item in section.items {
            let Some(param) = Param::of(project, block.id, item.param) else {
                continue;
            };
            let at = Rect::from_min_size(
                place(item.at[0], item.at[1]) + vec2(0.0, shift),
                vec2(item.size[0], item.size[1]) * u,
            );
            if !clip.intersects(at.expand(LEGEND * u)) {
                continue;
            }
            match item.kind {
                Kind::Knob => turn(
                    ui,
                    (at, clip, u),
                    (project, param, true),
                    (ink, face.kit.cap(tokens), tokens),
                    asks,
                ),
                Kind::Fader => fader(ui, (at, clip, u), (project, param), (ink, tokens), asks),
                Kind::Option(index) => option(
                    ui,
                    (at, clip, u),
                    (project, param, index),
                    (ink, tokens),
                    asks,
                ),
                Kind::Lamp => lamp(ui, (at, clip, u), (project, param), tokens, asks),
            }
            // A switch's name under its last key, and a lamp's under it.
            let last = |i: u8| usize::from(i) + 1 == param.descriptor.labels.len();
            if matches!(item.kind, Kind::Lamp) || matches!(item.kind, Kind::Option(i) if last(i)) {
                under(&painter, (at, param.descriptor.name), u, ink);
            }
        }
    }
    moved
}

/// An upright fader: a slot, its cap at the value, its name under it.
fn fader(
    ui: &mut Ui,
    (rect, clip, u): (Rect, Rect, f32),
    (project, param): (&Project, Param),
    (ink, tokens): (Color32, &Tokens),
    asks: &mut Asks,
) {
    let c = &tokens.colours;
    let painter = ui.painter_at(clip);
    let target = Target::Param(param);
    let value = target.value(project);
    let travel = target.travel(project) as f32;
    let name = param.descriptor.name;
    let legend = rect.bottom() - LEGEND * u;
    let reach = (legend - rect.top() - CAP[1] * u).max(u);
    let x = rect.center().x;
    let slot = Rect::from_center_size(
        pos2(x, (rect.top() + legend) / 2.0),
        vec2(4.0 * u, legend - rect.top() - CAP[1] * u / 2.0),
    );
    painter.rect_filled(slot, round(2.0 * u), colour(c.ink_900));
    let cap = Rect::from_min_size(
        pos2(x - CAP[0] / 2.0 * u, rect.top() + (1.0 - travel) * reach),
        vec2(CAP[0], CAP[1]) * u,
    );
    painter.rect(
        cap,
        round(4.0 * u),
        colour(c.ink_800),
        Stroke::new(u, colour(tokens.pedal.chrome_edge)),
        StrokeKind::Inside,
    );
    painter.line_segment(
        [
            pos2(cap.left() + 4.0 * u, cap.center().y),
            pos2(cap.right() - 4.0 * u, cap.center().y),
        ],
        Stroke::new(2.0 * u, colour(c.milk_50)),
    );
    let below = pos2(x, legend + LEGEND / 2.0 * u);
    painter.text(
        below,
        Align2::CENTER_CENTER,
        name,
        font(LEGEND_TYPE * u),
        ink,
    );
    let shown = rect.intersect(clip);
    if !shown.is_positive() {
        return;
    }
    let id = Id::unique(("face fader", param.block, name));
    let r = ui.interact(shown, id, Sense::drag() | Sense::focusable_noninteractive());
    r.widget_info(|| WidgetInfo::slider(true, value, name));
    ui.ctx().accesskit_node_builder(r.id, |node| {
        node.set_value(target.reads(project, value));
    });
    steer(ui, &r, target, f64::from(travel), Sideways::Upright, asks);
    if r.has_focus() {
        let stroke = Stroke::new(tokens.sizes.stroke_bold, colour(c.focus_led));
        ui.painter().rect_stroke(
            r.rect.expand(2.0),
            round(4.0 * u),
            stroke,
            StrokeKind::Outside,
        );
    }
    asks.controls.push(Control {
        owner: r.id.value(),
        rect: shown,
        policy: confu_surface::Policy::Newest,
        per_point: [0.0, -1.0 / f64::from(reach)],
        target,
        swipes: false,
    });
}

/// The key for setting `index` of a stepped param: lit while it is set.
fn option(
    ui: &mut Ui,
    (rect, clip, u): (Rect, Rect, f32),
    (project, param, index): (&Project, Param, u8),
    (ink, tokens): (Color32, &Tokens),
    asks: &mut Asks,
) {
    let target = Target::Param(param);
    let setting = f64::from(param.descriptor.min) + f64::from(index);
    let on = (target.value(project) - setting).abs() < 0.5;
    let words = (param.descriptor.labels.get(usize::from(index)))
        .copied()
        .unwrap_or_default();
    key(ui, (rect, clip, u), (on, words), (ink, tokens));
    let shown = rect.intersect(clip);
    if !shown.is_positive() {
        return;
    }
    let label = format!("{}: {words}", param.descriptor.name);
    let id = Id::unique(("face option", param.block, param.descriptor.id, index));
    let r = ui.interact(shown, id, Sense::click());
    r.widget_info(|| WidgetInfo::selected(Role::RadioButton, true, on, &label));
    if pressed(ui, &r) {
        asks.actions.push(Action::Edit(target.set(setting)));
    }
    focus(ui, &r, u, tokens);
}

/// A lamp: lit while its param is on; a press turns it over.
fn lamp(
    ui: &mut Ui,
    (rect, clip, u): (Rect, Rect, f32),
    (project, param): (&Project, Param),
    tokens: &Tokens,
    asks: &mut Asks,
) {
    let c = &tokens.colours;
    let target = Target::Param(param);
    let (min, max) = target.range();
    let on = target.value(project) > min;
    let painter = ui.painter_at(clip);
    let light = if on { c.led_red } else { c.led_socket };
    painter.circle(
        rect.center(),
        rect.width() / 2.0,
        colour(light),
        Stroke::new(2.0 * u, colour(tokens.pedal.chrome_edge)),
    );
    let shown = rect.intersect(clip);
    if !shown.is_positive() {
        return;
    }
    let name = param.descriptor.name;
    let id = Id::unique(("face lamp", param.block, name));
    let r = ui.interact(shown, id, Sense::click());
    r.widget_info(|| WidgetInfo::selected(Role::CheckBox, true, on, name));
    if pressed(ui, &r) {
        asks.actions
            .push(Action::Edit(target.set(if on { min } else { max })));
    }
    ring(ui, &r, tokens);
}

/// A key's body and its words, lit when `on`.
fn key(
    ui: &Ui,
    (rect, clip, u): (Rect, Rect, f32),
    (on, words): (bool, &str),
    (ink, tokens): (Color32, &Tokens),
) {
    let painter = ui.painter_at(clip);
    let corner = round(6.0 * u);
    let edge = Stroke::new(u, colour(tokens.pedal.chrome_edge));
    let body = rect.shrink(u);
    let words_ink = if on {
        painter.rect_filled(body, corner, colour(tokens.pedal.paper));
        painter.rect_stroke(
            body.shrink(u),
            corner,
            Stroke::new(u, colour(tokens.colours.led_red)),
            StrokeKind::Inside,
        );
        colour(tokens.colours.ink)
    } else {
        painter.rect_stroke(body, corner, edge, StrokeKind::Inside);
        ink.gamma_multiply(0.7)
    };
    painter.text(
        rect.center(),
        Align2::CENTER_CENTER,
        words,
        font(LEGEND_TYPE * u),
        words_ink,
    );
}

/// A ring round a key that has the keyboard's focus.
fn focus(ui: &Ui, r: &egui::Response, u: f32, tokens: &Tokens) {
    if r.has_focus() {
        let stroke = Stroke::new(tokens.sizes.stroke_bold, colour(tokens.colours.focus_led));
        ui.painter().rect_stroke(
            r.rect.expand(2.0),
            round(6.0 * u),
            stroke,
            StrokeKind::Outside,
        );
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::mode::tests::Harness;
    use crate::mode::{Cx, Mode};
    use crate::pedal::tests::{SLACK, drawn, sides};
    use crate::seq::Focus;
    use crate::settings::Settings;
    use confu_json::Value;
    use confu_session::Actor;
    use confu_song::{Command, TopologyEdit};
    use egui::{Event, accesskit};

    /// The focused track's instrument, drawn at the top left a point a
    /// unit, in a rect tall enough for any face.
    struct One;

    const TALL: Rect = Rect::from_min_max(pos2(0.0, 0.0), pos2(WIDTH, 4000.0));

    impl Mode for One {
        fn show(&mut self, cx: &Cx, ui: &mut Ui, rect: Rect, asks: &mut Asks) {
            let project = cx.session.project();
            let focus = Focus::of(cx.session).expect("a track in focus");
            let voice = (project.topology().voice(focus.track.target)).expect("a voice");
            let block = &voice.instrument;
            let face = face(block.module).expect("a face");
            let order = cx.settings.order(block.module);
            let look = (project, block, face);
            if let Some(order) = show(ui, (rect.min, 1.0, rect), look, order, cx.tokens, asks) {
                let mut settings = cx.settings.clone();
                settings.orders.insert(block.module.to_owned(), order);
                asks.actions.push(Action::Settings(settings));
            }
        }
    }

    #[test]
    fn pattern_d5_each_instrument_keeps_the_first_versions_controls() {
        let text = include_str!("../../../tests/oracle/faces.json");
        let oracle = confu_json::parse(text).expect("the oracle reads");
        let faces = (oracle.get("faces").and_then(Value::as_array)).expect("faces");
        assert_eq!(
            faces.len(),
            FACES.len(),
            "a face for each instrument measured"
        );
        let str_of = |v: &Value, key: &str| v.get(key).and_then(Value::as_str).map(str::to_owned);
        for want in faces {
            let name = str_of(want, "name").expect("a name");
            let face = (FACES.iter())
                .find(|f| descriptor(f.module).is_some_and(|d| d.name == name))
                .unwrap_or_else(|| panic!("no face for {name}"));
            let mut h = Harness::new();
            let focus = Focus::of(&h.session).expect("a track in focus");
            let project = h.session.project();
            let voice = (project.topology().voice(focus.track.target)).expect("a voice");
            let edit = TopologyEdit::ReplaceInstrument {
                block: voice.instrument.id,
                module: face.module,
            };
            (h.session
                .apply(Actor::User, None, Command::Topology(edit), 0.0))
            .expect("the instrument goes in");
            h.frame_in(&mut One, TALL, Vec::new());
            let find = |label: &str, role: accesskit::Role| {
                (h.nodes.iter())
                    .find(|(_, n)| n.role() == role && h.name(n).as_deref() == Some(label))
                    .map(|(_, n)| n)
                    .unwrap_or_else(|| panic!("{name}: no {role:?} named {label:?}"))
            };
            let bounds = find(&name, accesskit::Role::Group)
                .bounds()
                .expect("bounds");
            let size = (want.get("size").and_then(Value::as_array)).expect("a size");
            let tall = size[1].as_f64().expect("a height");
            assert!((bounds.height() - tall).abs() <= SLACK, "{name}: height");
            let origin = bounds.origin();
            let mut count = 0;
            for section in (want.get("sections").and_then(Value::as_array)).expect("sections") {
                let title = str_of(section, "name").expect("a section name");
                let box_ = sides(section.get("box").expect("a box"));
                let got = drawn(find(&title, accesskit::Role::Group), origin);
                let near = (got.iter().zip(box_)).all(|(g, w)| (g - w).abs() <= SLACK);
                assert!(near, "{name} {title}: drawn {got:?}, legacy {box_:?}");
                for control in
                    (section.get("controls").and_then(Value::as_array)).expect("controls")
                {
                    let label = str_of(control, "name").expect("a control name");
                    let role = match str_of(control, "role").as_deref() {
                        Some("slider") => accesskit::Role::Slider,
                        Some("button") => accesskit::Role::RadioButton,
                        _ => accesskit::Role::CheckBox,
                    };
                    let box_ = sides(control.get("box").expect("a box"));
                    let got = drawn(find(&label, role), origin);
                    let near = (got.iter().zip(box_)).all(|(g, w)| (g - w).abs() <= SLACK);
                    assert!(near, "{name} {label}: drawn {got:?}, legacy {box_:?}");
                    count += 1;
                }
            }
            let items: usize = face.sections.iter().map(|s| s.items.len()).sum();
            assert_eq!(count, items, "{name}: every control measured");
        }
    }

    #[test]
    fn instruments_synth_face_keeps_section_order_player() {
        let mut h = Harness::new();
        let focus = Focus::of(&h.session).expect("a track in focus");
        let project = h.session.project();
        let voice = (project.topology().voice(focus.track.target)).expect("a voice");
        let block = voice.instrument.id;
        let edit = TopologyEdit::ReplaceInstrument {
            block,
            module: "confu.acid",
        };
        (h.session
            .apply(Actor::User, None, Command::Topology(edit), 0.0))
        .expect("the acid goes in");
        let names = ["Voice", "Filter", "Accent", "Output"];
        // The sections, top to bottom, and where each one's centre is.
        let order = |h: &Harness| {
            let mut at: Vec<(f64, &str)> = (names.iter())
                .map(|&name| {
                    let b = (h.find(name, accesskit::Role::Group))
                        .and_then(|n| n.bounds())
                        .expect("drawn");
                    (b.y0, name)
                })
                .collect();
            at.sort_by(|a, b| a.0.total_cmp(&b.0));
            at.into_iter().map(|(_, name)| name).collect::<Vec<_>>()
        };
        let centre = |h: &Harness, name: &str, role| {
            let b = (h.find(name, role).and_then(|n| n.bounds())).expect("drawn");
            pos2(((b.x0 + b.x1) / 2.0) as f32, ((b.y0 + b.y1) / 2.0) as f32)
        };
        let settle = |h: &mut Harness, actions: &[Action]| {
            let [Action::Settings(settings)] = actions else {
                panic!("asked {actions:?}");
            };
            h.settings = settings.clone();
            h.frame_in(&mut One, TALL, Vec::new());
        };
        h.frame_in(&mut One, TALL, Vec::new());
        assert_eq!(order(&h), names);
        // Alt and an arrow move the focused section, and its knobs with it.
        let cutoff = centre(&h, "Cutoff", accesskit::Role::Slider);
        let grip = Text::MoveSection.with("Filter");
        let on = Event::AccessKitActionRequest(accesskit::ActionRequest {
            action: accesskit::Action::Focus,
            target_tree: accesskit::TreeId::ROOT,
            target_node: h.node(&grip),
            data: None,
        });
        h.frame_in(&mut One, TALL, vec![on]);
        let alt_up = Event::Key {
            key: egui::Key::ArrowUp,
            physical_key: None,
            pressed: true,
            repeat: false,
            modifiers: egui::Modifiers::ALT,
        };
        let actions = h.frame_in(&mut One, TALL, vec![alt_up]);
        settle(&mut h, &actions);
        assert_eq!(order(&h), ["Filter", "Voice", "Accent", "Output"]);
        let voice = centre(&h, "Voice", accesskit::Role::Group);
        assert!(centre(&h, "Cutoff", accesskit::Role::Slider).y < voice.y.min(cutoff.y));
        // A drag drops a section on the one under the pointer.
        let from = centre(
            &h,
            &Text::MoveSection.with("Output"),
            accesskit::Role::Button,
        );
        let to = (h
            .find("Voice", accesskit::Role::Group)
            .and_then(|n| n.bounds()))
        .map(|b| b.y0 as f32 + 10.0)
        .expect("drawn");
        let press = |pos, pressed| Event::PointerButton {
            pos,
            button: egui::PointerButton::Primary,
            pressed,
            modifiers: egui::Modifiers::NONE,
        };
        h.frame_in(
            &mut One,
            TALL,
            vec![Event::PointerMoved(from), press(from, true)],
        );
        for step in 1..=6 {
            let y = from.y + (to - from.y) * step as f32 / 6.0;
            h.frame_in(&mut One, TALL, vec![Event::PointerMoved(pos2(from.x, y))]);
        }
        let actions = h.frame_in(&mut One, TALL, vec![press(pos2(from.x, to), false)]);
        settle(&mut h, &actions);
        assert_eq!(order(&h), ["Filter", "Output", "Voice", "Accent"]);
        // The order outlives a reload, and the face keeps its height.
        h.settings = Settings::read(&h.settings.write());
        h.frame_in(&mut One, TALL, Vec::new());
        assert_eq!(order(&h), ["Filter", "Output", "Voice", "Accent"]);
        let module = descriptor("confu.acid").expect("the acid").name;
        let tall = (h
            .find(module, accesskit::Role::Group)
            .and_then(|n| n.bounds()))
        .expect("drawn")
        .height();
        let last = (h
            .find("Accent", accesskit::Role::Group)
            .and_then(|n| n.bounds()))
        .expect("drawn");
        let face = face("confu.acid").expect("a face");
        let bottom = face
            .sections
            .last()
            .map(|s| s.top + s.height)
            .expect("sections");
        assert!(
            (last.y1 - f64::from(bottom)).abs() <= SLACK,
            "ends where it did"
        );
        assert!((tall - f64::from(face.height)).abs() <= SLACK);
    }
}
