//! Where each pedal's parts stand and which colours they have, in its two
//! forms: as tall as the pads on their place, with room for its print over
//! its controls; and in a side panel only as tall as its controls need, its
//! knobs in one row.

use confu_widgets::strings::Text;
use egui::Color32;

use super::{LED, SWITCH, eq};
use crate::fittings::{CREAM, INK, IVORY, MILK, hex};

/// How tall every pedal stands on the pads' place.
pub const TALL: f32 = 563.2;
/// The knob beside the footswitch: its left and size, and the footswitch's
/// top on the pads.
const FOOT_X: f32 = 209.0;
const FOOT: f32 = 60.0;
const FOOT_Y: f32 = 471.2;
/// The trails key's top under the footswitch's.
const TRAILS: f32 = 37.0;
/// The names' tops on the pads; in a side panel they share one line, and
/// what is under them starts here.
const NAMES: [f32; 2] = [42.5, 63.0];
const NAMES_SHORT: f32 = 20.0;
const UNDER: f32 = 46.0;
/// The gap under a short face's screen, over its lamps and over its foot,
/// a knob's name with its gap, and the room under the foot with a name in
/// it, without, and under lamps.
const GAP: f32 = 8.0;
const LAMPS_GAP: f32 = 4.0;
const NAME: f32 = 25.5;
const ENDS: [f32; 3] = [32.0, 14.0, 12.0];
/// How tall a plate of lamps is.
const LAMPS: f32 = 54.0;
/// The LED's left where the lamps of a pedal that stays on are over it.
const ALWAYS_X: f32 = 43.0;
/// A short face's row: the lefts and size of four knobs, of three, of one,
/// and of one beside the LED.
const FOUR: ([f32; 4], f32) = ([14.0, 78.5, 143.0, 207.0], 62.0);
const THREE: ([f32; 4], f32) = ([19.0, 100.5, 182.5, 0.0], 81.5);
const ONE: ([f32; 4], f32) = ([100.8, 0.0, 0.0, 0.0], 81.5);
const ALONE: ([f32; 4], f32) = ([106.25, 0.0, 0.0, 0.0], 70.5);

/// The echo's keys that are on.
const LIME: Color32 = hex(0xa6_d60a);

/// Which of a pedal's two faces shows.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum Form {
    /// As short as its controls allow: in a side panel.
    Short,
    /// As tall as the pads: on their place.
    Tall,
}

/// A pedal's face on the pads, in its units from its top left. The app
/// shows it [`Laid`] in one of two forms.
#[derive(Clone, Copy, Debug, PartialEq)]
pub struct Face {
    /// Its module.
    pub module: &'static str,
    /// What it does, printed with its name.
    pub kind: Text,
    /// Its pictures' name.
    pub print: &'static str,
    /// Its own colour: its name's plate, and its coat with the artwork off.
    pub coat: Color32,
    /// Its name's plate, where its coat would not read on its print.
    pub plate: Option<Color32>,
    /// Its caps and its keys that are on, and what is printed on them.
    pub cap: Color32,
    pub ink: Color32,
    /// The footswitch's top, if it has one: a pedal that guards the
    /// output stays on.
    pub footswitch: Option<f32>,
    /// The top of its screen or its keys, and of its lamps.
    pub screen: Option<f32>,
    pub lamps: Option<f32>,
    /// Its knobs.
    pub knobs: &'static [Knob],
}

/// A knob on a face.
#[derive(Clone, Copy, Debug, PartialEq)]
pub struct Knob {
    /// The param it turns.
    pub param: &'static str,
    /// Its body's top left.
    pub at: [f32; 2],
    /// Its body's size across.
    pub size: f32,
    /// What is printed with it, if not its param's name.
    pub words: Option<&'static str>,
    /// In a close column: its name stands nearer.
    pub near: bool,
    /// Its cap's colour, if not the pedal's.
    pub cap: Option<Color32>,
}

impl Knob {
    const fn new(param: &'static str, at: [f32; 2], size: f32) -> Self {
        Self {
            param,
            at,
            size,
            words: None,
            near: false,
            cap: None,
        }
    }

    const fn called(self, words: &'static str) -> Self {
        Self {
            words: Some(words),
            ..self
        }
    }

    const fn capped(self, cap: Color32) -> Self {
        Self {
            cap: Some(cap),
            ..self
        }
    }

    /// The one beside the footswitch.
    pub(super) const fn foot(param: &'static str, words: &'static str) -> Self {
        Self::new(param, [FOOT_X, FOOT_Y], FOOT).called(words)
    }

    /// One in a column.
    pub(super) const fn stacked(
        param: &'static str,
        at: [f32; 2],
        size: f32,
        words: &'static str,
    ) -> Self {
        Self {
            near: true,
            ..Self::new(param, at, size).called(words)
        }
    }

    /// Whether it stands beside the footswitch.
    pub(super) fn is_foot(&self) -> bool {
        self.at[0] == FOOT_X
    }
}

/// Each pedal's face.
pub const FACES: &[Face] = &[
    Face {
        module: "confu.delay",
        kind: Text::HouseDelay,
        print: "delay",
        coat: hex(0xcf_5524),
        plate: None,
        cap: hex(0xfc_eccc),
        ink: INK,
        footswitch: Some(FOOT_Y),
        screen: None,
        lamps: None,
        knobs: &[
            Knob::new("time", [34.0, 336.7], 84.5),
            Knob::new("feedback", [99.0, 226.7], 84.5),
            Knob::new("tone", [164.5, 336.7], 84.5),
            Knob::foot("mix", "Mix"),
        ],
    },
    Face {
        module: "confu.reverb",
        kind: Text::HouseReverb,
        print: "reverb",
        coat: hex(0x6f_726f),
        plate: None,
        cap: hex(0xd7_f241),
        ink: INK,
        footswitch: Some(FOOT_Y),
        screen: None,
        lamps: None,
        knobs: &[
            Knob::new("size", [34.0, 226.7], 84.5),
            Knob::new("decay", [99.0, 336.7], 84.5),
            Knob::new("damping", [164.5, 226.7], 84.5),
            Knob::foot("mix", "Mix"),
        ],
    },
    Face {
        module: "confu.punch",
        kind: Text::PerformanceFx,
        print: "punch",
        coat: hex(0xc9_3a78),
        plate: None,
        cap: hex(0x78_3bcb),
        ink: MILK,
        footswitch: Some(FOOT_Y),
        screen: None,
        lamps: None,
        knobs: &[
            Knob::new("repeat_div", [85.0, 207.7], 113.0),
            Knob::foot("tape_time", "Time").capped(hex(0x27_a547)),
        ],
    },
    Face {
        module: "confu.eq",
        kind: Text::EightBandEq,
        print: "eq",
        coat: hex(0x1b_2b57),
        plate: None,
        cap: hex(0xf4_e0bb),
        ink: INK,
        footswitch: Some(FOOT_Y),
        screen: Some(317.2),
        lamps: None,
        knobs: eq::KNOBS[eq::FIRST],
    },
    Face {
        module: "confu.compressor",
        kind: Text::Compressor,
        print: "compressor",
        coat: hex(0xc9_3a28),
        plate: None,
        cap: hex(0x15_1318),
        ink: CREAM,
        footswitch: Some(FOOT_Y),
        screen: None,
        lamps: Some(392.7),
        knobs: &[
            Knob::new("suppress", [32.0, 296.2], 70.5),
            Knob::new("output", [106.0, 296.2], 70.5),
            Knob::new("regime", [180.5, 296.2], 70.5),
            Knob::foot("mix", "Mix"),
        ],
    },
    Face {
        module: "confu.echo",
        kind: Text::TapeEcho,
        print: "echo",
        coat: hex(0x35_203f),
        plate: None,
        cap: hex(0xee_582c),
        ink: INK,
        footswitch: Some(FOOT_Y),
        screen: Some(388.7),
        lamps: None,
        knobs: &[
            Knob::new("intensity", [131.6, 102.3], 81.5),
            Knob::new("time", [214.5, 208.7], 54.5),
            Knob::new("wear", [214.5, 294.7], 54.5),
            Knob::foot("echo", "Echo"),
        ],
    },
    Face {
        module: "confu.saturator",
        kind: Text::Saturator,
        print: "saturator",
        coat: hex(0xe6_bd2c),
        plate: None,
        cap: hex(0x85_2f1f),
        ink: CREAM,
        footswitch: Some(FOOT_Y),
        screen: None,
        lamps: None,
        knobs: &[
            Knob::new("mode", [17.25, 353.45], 64.0),
            Knob::new("drive", [81.75, 353.45], 64.0),
            Knob::new("tone", [146.25, 353.45], 64.0),
            Knob::new("output", [210.75, 353.45], 64.0),
            Knob::foot("mix", "Mix"),
        ],
    },
    Face {
        module: "confu.overdrive",
        kind: Text::Overdrive,
        print: "overdrive",
        coat: hex(0xdd_9320),
        plate: None,
        cap: hex(0x27_a547),
        ink: MILK,
        footswitch: Some(488.7),
        screen: None,
        lamps: None,
        knobs: &[
            Knob::new("drive", [32.0, 385.2], 70.5),
            Knob::new("tone", [106.0, 385.2], 70.5),
            Knob::new("level", [180.5, 385.2], 70.5),
        ],
    },
    Face {
        module: "confu.distortion",
        kind: Text::Distortion,
        print: "distortion",
        coat: hex(0x54_288c),
        plate: None,
        cap: hex(0xfb_b01b),
        ink: INK,
        footswitch: Some(488.7),
        screen: None,
        lamps: None,
        knobs: &[
            Knob::new("dist", [32.0, 385.2], 70.5),
            Knob::new("tone", [106.0, 385.2], 70.5),
            Knob::new("level", [180.5, 385.2], 70.5),
        ],
    },
    Face {
        module: "confu.fuzz",
        kind: Text::Fuzz,
        print: "fuzz",
        coat: hex(0x25_407c),
        plate: None,
        cap: hex(0x2e_a24a),
        ink: CREAM,
        footswitch: Some(FOOT_Y),
        screen: None,
        lamps: None,
        knobs: &[
            Knob::new("fuzz", [17.25, 353.45], 64.0),
            Knob::new("bias", [81.75, 353.45], 64.0),
            Knob::new("tone", [146.25, 353.45], 64.0),
            Knob::new("octave", [210.75, 353.45], 64.0),
            Knob::foot("mix", "Mix"),
        ],
    },
    Face {
        module: "confu.ensemble",
        kind: Text::EnsembleChorus,
        print: "ensemble",
        coat: hex(0x3b_4c93),
        plate: None,
        cap: hex(0x3e_bcae),
        ink: INK,
        footswitch: Some(FOOT_Y),
        screen: None,
        lamps: None,
        knobs: &[
            Knob::new("mode", [17.25, 353.45], 64.0),
            Knob::new("rate", [81.75, 353.45], 64.0),
            Knob::new("depth", [146.25, 353.45], 64.0),
            Knob::new("shimmer", [210.75, 353.45], 64.0),
            Knob::foot("mix", "Mix"),
        ],
    },
    Face {
        module: "confu.ducker",
        kind: Text::Ducker,
        print: "ducker",
        coat: hex(0x36_a79c),
        plate: None,
        cap: hex(0x16_2a5b),
        ink: IVORY,
        footswitch: Some(FOOT_Y),
        screen: Some(323.0),
        lamps: None,
        knobs: &[
            Knob::new("depth", [19.0, 226.7], 81.5),
            Knob::new("rate", [100.5, 226.7], 81.5),
            Knob::new("shape", [182.5, 226.7], 81.5).called("Curve"),
            Knob::foot("mix", "Mix"),
        ],
    },
    Face {
        module: "confu.autopan",
        kind: Text::Autopan,
        print: "autopan",
        coat: hex(0x23_5f49),
        plate: None,
        cap: hex(0xf4_e2c0),
        ink: INK,
        footswitch: Some(FOOT_Y),
        screen: None,
        lamps: None,
        knobs: &[
            Knob::new("rate", [17.25, 353.45], 64.0),
            Knob::new("depth", [81.75, 353.45], 64.0),
            Knob::new("width", [146.25, 353.45], 64.0),
            Knob::new("wave", [210.75, 353.45], 64.0),
        ],
    },
    Face {
        module: "confu.multiband",
        kind: Text::Multiband,
        print: "multiband",
        coat: hex(0xc9_601f),
        plate: Some(hex(0x23_714a)),
        cap: hex(0xf4_e2c0),
        ink: INK,
        footswitch: Some(FOOT_Y),
        screen: None,
        lamps: Some(392.7),
        knobs: &[
            Knob::new("low", [32.0, 296.2], 70.5),
            Knob::new("mid", [106.0, 296.2], 70.5),
            Knob::new("high", [180.5, 296.2], 70.5),
            Knob::foot("level", "Level"),
        ],
    },
    Face {
        module: "confu.limiter",
        kind: Text::Limiter,
        print: "limiter",
        coat: hex(0x3a_87b8),
        plate: None,
        cap: hex(0xfb_b01b),
        ink: INK,
        footswitch: None,
        screen: Some(89.0),
        lamps: Some(427.7),
        knobs: &[Knob::new("ceiling", [106.0, 331.2], 70.5)],
    },
];

/// `module`'s face, if it is a pedal.
pub fn face(module: &str) -> Option<&'static Face> {
    FACES.iter().find(|f| f.module == module)
}

/// How tall the screen or the keys on `module`'s face are.
pub(super) fn screen(module: &str) -> f32 {
    match module {
        "confu.echo" => 58.0,
        "confu.ducker" => 132.0,
        "confu.limiter" => 40.0,
        "confu.eq" => 129.5,
        _ => 0.0,
    }
}

/// A pedal's face in one of its forms, in its units from its top left.
#[derive(Clone, Debug, PartialEq)]
pub struct Laid {
    pub face: Face,
    pub form: Form,
    pub height: f32,
    /// The tops of its name and, unless it is beside it, its kind.
    pub names: (f32, Option<f32>),
    /// The LED's top left.
    pub led: [f32; 2],
    /// The footswitch's top, if it has one.
    pub footswitch: Option<f32>,
    /// The trails key's top, on the pedals that ring out.
    pub trails: Option<f32>,
    /// The top of its screen or its keys.
    pub screen: Option<f32>,
    /// The top of its lamps.
    pub lamps: Option<f32>,
    pub knobs: Vec<Knob>,
}

impl Face {
    /// Its keys while they are on.
    pub(super) fn keys(&self) -> Color32 {
        match self.module {
            "confu.delay" => IVORY,
            "confu.echo" => LIME,
            _ => self.cap,
        }
    }

    /// The face in `form`.
    pub fn laid(&self, form: Form) -> Laid {
        match form {
            Form::Short => self.short(),
            Form::Tall => self.tall(),
        }
    }

    fn tall(&self) -> Laid {
        Laid {
            face: *self,
            form: Form::Tall,
            height: TALL,
            names: (NAMES[0], Some(NAMES[1])),
            led: self.led(self.footswitch, FOOT_Y + 30.0),
            footswitch: self.footswitch,
            trails: self.trails(self.footswitch),
            screen: self.screen,
            lamps: self.lamps,
            knobs: self.knobs.to_vec(),
        }
    }

    /// Its screen, its knobs in a row, its lamps and its foot, each right
    /// under the last.
    fn short(&self) -> Laid {
        let mut y = UNDER;
        let screen = self.screen.map(|_| {
            // Under the limiter's readings its print shows.
            let (top, room) = match self.footswitch {
                Some(_) => (y, screen(self.module)),
                None => (y - 1.0, 96.0),
            };
            y += room + GAP;
            top
        });
        let (foot, row): (Vec<Knob>, Vec<Knob>) =
            self.knobs.iter().partition(|knob| knob.is_foot());
        // An EQ's cut has a knob less, and those it has stay in place.
        let (lefts, size) = match row.len() {
            1 if self.footswitch.is_none() => ALONE,
            1 => ONE,
            4 => FOUR,
            _ => THREE,
        };
        let knobs = y;
        let mut laid: Vec<Knob> = (row.iter().zip(lefts))
            .map(|(knob, left)| Knob {
                at: [left, knobs],
                size,
                near: false,
                ..*knob
            })
            .collect();
        y += size + NAME;
        let lamps = self.lamps.map(|_| {
            let top = y + LAMPS_GAP;
            y = top + LAMPS;
            top
        });
        let footswitch = self.footswitch.map(|_| y + GAP);
        laid.extend(foot.iter().map(|knob| Knob {
            at: [FOOT_X, footswitch.unwrap_or(y)],
            ..*knob
        }));
        let end = match footswitch {
            None => y + ENDS[2],
            Some(top) => top + SWITCH + ENDS[usize::from(foot.is_empty())],
        };
        Laid {
            face: *self,
            form: Form::Short,
            height: end,
            names: (NAMES_SHORT, None),
            // Beside its only knob.
            led: self.led(footswitch, knobs + (size - LED) / 2.0),
            footswitch,
            trails: self.trails(footswitch),
            screen,
            lamps,
            knobs: laid,
        }
    }

    /// Where the LED stands: over the trails key, beside the footswitch, or,
    /// without one, at `alone`.
    fn led(&self, footswitch: Option<f32>, alone: f32) -> [f32; 2] {
        match footswitch {
            None => [ALWAYS_X, alone],
            Some(top) if confu_song::has_trails(self.module) => [33.5, top - 2.0],
            Some(top) => [18.0, top + 12.5],
        }
    }

    fn trails(&self, footswitch: Option<f32>) -> Option<f32> {
        (footswitch.filter(|_| confu_song::has_trails(self.module))).map(|top| top + TRAILS)
    }
}
