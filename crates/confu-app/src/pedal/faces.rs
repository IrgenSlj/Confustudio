//! Where each pedal's controls stand, in its two forms: as tall as the pads
//! where it is on their place, the first version's face with the room it
//! gains over its controls left to its print; and in a side panel only as
//! tall as its controls need, its knobs in one row.

use confu_widgets::strings::Text;

use super::{LED, SWITCH, eq};

/// How tall every pedal stands on the pads' place.
pub const TALL: f32 = 563.2;
/// The knob beside the footswitch: its left and size.
const FOOT_X: f32 = 209.0;
const FOOT: f32 = 60.0;
/// The trails toggle's top under the footswitch's.
const TRAILS: f32 = 37.0;
/// The names of a short face: their top, and where what is under them
/// starts.
const NAMES: f32 = 20.0;
const UNDER: f32 = 46.0;
/// The gap under a short face's screen, over its lamps and over its foot,
/// a knob's legend with its gap, and the room under the foot with a legend
/// in it, without, and under lamps.
const GAP: f32 = 8.0;
const LAMPS_GAP: f32 = 4.0;
const LEGEND: f32 = 25.5;
const ENDS: [f32; 3] = [32.0, 14.0, 12.0];
/// How tall a well of lamps is.
const LAMPS: f32 = 54.0;
/// A short face's row: the lefts and size of four knobs, of three, and of
/// one.
const FOUR: ([f32; 4], f32) = ([14.0, 78.5, 143.0, 207.0], 62.0);
const THREE: ([f32; 4], f32) = ([19.0, 100.5, 182.5, 0.0], 81.5);
const ONE: ([f32; 4], f32) = ([106.25, 0.0, 0.0, 0.0], 70.5);

/// Which of a pedal's two faces shows.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum Form {
    /// As short as its controls allow: in a side panel.
    Short,
    /// As tall as the pads: on their place.
    Tall,
}

/// A pedal's face as the first version drew it, in its units from its top
/// left. The app shows it [`Laid`] in one of two forms.
#[derive(Clone, Copy, Debug, PartialEq)]
pub struct Face {
    /// Its module.
    pub module: &'static str,
    /// What it does, printed under its name.
    pub kind: Text,
    /// Its height.
    pub height: f32,
    /// A dark print, with light ink.
    pub dark: bool,
    /// The LED's top left.
    pub led: [f32; 2],
    /// The footswitch's top, if it has one: a pedal that guards the
    /// output stays on.
    pub footswitch: Option<f32>,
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
    /// Printed on a decal to its left, where knobs stand in a column.
    pub beside: bool,
}

impl Knob {
    const fn new(param: &'static str, at: [f32; 2], size: f32) -> Self {
        Self {
            param,
            at,
            size,
            words: None,
            beside: false,
        }
    }

    /// The one beside the footswitch, `top` down the face.
    pub(super) const fn foot(param: &'static str, top: f32, words: &'static str) -> Self {
        Self {
            words: Some(words),
            ..Self::new(param, [FOOT_X, top], FOOT)
        }
    }

    /// One in a column, its `words` on a decal to its left.
    pub(super) const fn stacked(
        param: &'static str,
        at: [f32; 2],
        size: f32,
        words: &'static str,
    ) -> Self {
        Self {
            words: Some(words),
            beside: true,
            ..Self::new(param, at, size)
        }
    }
}

/// Each pedal's face.
pub const FACES: &[Face] = &[
    Face {
        module: "confu.delay",
        kind: Text::HouseDelay,
        height: 479.0,
        dark: false,
        led: [33.5, 385.0],
        footswitch: Some(387.0),
        knobs: &[
            Knob::new("time", [34.0, 252.5], 84.5),
            Knob::new("feedback", [99.0, 142.5], 84.5),
            Knob::new("tone", [164.5, 252.5], 84.5),
            Knob::foot("mix", 387.0, "Mix"),
        ],
    },
    Face {
        module: "confu.reverb",
        kind: Text::HouseReverb,
        height: 479.0,
        dark: false,
        led: [33.5, 385.0],
        footswitch: Some(387.0),
        knobs: &[
            Knob::new("size", [34.0, 142.5], 84.5),
            Knob::new("decay", [99.0, 252.5], 84.5),
            Knob::new("damping", [164.5, 142.5], 84.5),
            Knob::foot("mix", 387.0, "Mix"),
        ],
    },
    Face {
        module: "confu.punch",
        kind: Text::PerformanceFx,
        height: 479.0,
        dark: false,
        led: [18.0, 399.5],
        footswitch: Some(387.0),
        knobs: &[
            Knob::new("repeat_div", [85.0, 123.5], 113.0),
            Knob::foot("tape_time", 387.0, "Time"),
        ],
    },
    Face {
        module: "confu.eq",
        kind: Text::EightBandEq,
        height: 556.5,
        dark: true,
        led: [18.0, 477.0],
        footswitch: Some(464.5),
        knobs: eq::KNOBS[eq::FIRST],
    },
    Face {
        module: "confu.compressor",
        kind: Text::Compressor,
        height: 479.0,
        dark: false,
        led: [18.0, 399.5],
        footswitch: Some(387.0),
        knobs: &[
            Knob::new("suppress", [32.0, 212.0], 70.5),
            Knob::new("output", [106.0, 212.0], 70.5),
            Knob::new("regime", [180.5, 212.0], 70.5),
            Knob::foot("mix", 387.0, "Mix"),
        ],
    },
    Face {
        module: "confu.echo",
        kind: Text::TapeEcho,
        height: 479.0,
        dark: true,
        led: [33.5, 385.0],
        footswitch: Some(387.0),
        knobs: &[
            Knob::new("intensity", [132.5, 99.5], 81.5),
            Knob::new("time", [214.5, 98.0], 54.5),
            Knob::new("wear", [214.5, 182.5], 54.5),
            Knob::foot("echo", 387.0, "Echo"),
        ],
    },
    Face {
        module: "confu.saturator",
        kind: Text::Saturator,
        height: 479.0,
        dark: false,
        led: [18.0, 399.5],
        footswitch: Some(387.0),
        knobs: &[
            Knob::new("mode", [14.0, 266.0], 70.5),
            Knob::new("drive", [78.5, 266.0], 70.5),
            Knob::new("tone", [143.0, 266.0], 70.5),
            Knob::new("output", [207.5, 266.0], 70.5),
            Knob::foot("mix", 387.0, "Mix"),
        ],
    },
    Face {
        module: "confu.overdrive",
        kind: Text::Overdrive,
        height: 479.0,
        dark: false,
        led: [18.0, 417.0],
        footswitch: Some(404.5),
        knobs: &[
            Knob::new("drive", [32.0, 301.0], 70.5),
            Knob::new("tone", [106.0, 301.0], 70.5),
            Knob::new("level", [180.5, 301.0], 70.5),
        ],
    },
    Face {
        module: "confu.distortion",
        kind: Text::Distortion,
        height: 479.0,
        dark: true,
        led: [18.0, 417.0],
        footswitch: Some(404.5),
        knobs: &[
            Knob::new("dist", [32.0, 301.0], 70.5),
            Knob::new("tone", [106.0, 301.0], 70.5),
            Knob::new("level", [180.5, 301.0], 70.5),
        ],
    },
    Face {
        module: "confu.fuzz",
        kind: Text::Fuzz,
        height: 479.0,
        dark: false,
        led: [18.0, 399.5],
        footswitch: Some(387.0),
        knobs: &[
            Knob::new("fuzz", [14.0, 266.0], 70.5),
            Knob::new("bias", [78.5, 266.0], 70.5),
            Knob::new("tone", [143.0, 266.0], 70.5),
            Knob::new("octave", [207.5, 266.0], 70.5),
            Knob::foot("mix", 387.0, "Mix"),
        ],
    },
    Face {
        module: "confu.ensemble",
        kind: Text::EnsembleChorus,
        height: 479.0,
        dark: false,
        led: [18.0, 399.5],
        footswitch: Some(387.0),
        knobs: &[
            Knob::new("mode", [14.0, 266.0], 70.5),
            Knob::new("rate", [78.5, 266.0], 70.5),
            Knob::new("depth", [143.0, 266.0], 70.5),
            Knob::new("shimmer", [207.5, 266.0], 70.5),
            Knob::foot("mix", 387.0, "Mix"),
        ],
    },
    Face {
        module: "confu.ducker",
        kind: Text::Ducker,
        height: 479.0,
        dark: false,
        led: [18.0, 399.5],
        footswitch: Some(387.0),
        knobs: &[
            Knob::new("depth", [19.0, 142.5], 81.5),
            Knob::new("rate", [100.5, 142.5], 81.5),
            Knob::new("shape", [182.5, 142.5], 81.5),
            Knob::foot("mix", 387.0, "Mix"),
        ],
    },
    Face {
        module: "confu.autopan",
        kind: Text::Autopan,
        height: 479.0,
        dark: false,
        led: [18.0, 399.5],
        footswitch: Some(387.0),
        knobs: &[
            Knob::new("rate", [14.0, 266.0], 70.5),
            Knob::new("depth", [78.5, 266.0], 70.5),
            Knob::new("width", [143.0, 266.0], 70.5),
            Knob::new("wave", [207.5, 266.0], 70.5),
        ],
    },
    Face {
        module: "confu.limiter",
        kind: Text::Limiter,
        height: 479.0,
        dark: false,
        led: [43.0, 417.0],
        footswitch: None,
        knobs: &[Knob::new("ceiling", [106.0, 247.0], 70.5)],
    },
];

/// `module`'s face, if it is a pedal.
pub fn face(module: &str) -> Option<&'static Face> {
    FACES.iter().find(|f| f.module == module)
}

/// The top and height of the screen or the keys on `module`'s face.
fn screen(module: &str) -> Option<[f32; 2]> {
    match module {
        "confu.echo" => Some([268.5, 94.0]),
        "confu.ducker" => Some([245.5, 117.0]),
        "confu.limiter" => Some([122.0, 96.0]),
        "confu.eq" => Some([310.5, 129.5]),
        _ => None,
    }
}

/// The top of the lamps on `module`'s face.
fn lamps(module: &str) -> Option<f32> {
    match module {
        "confu.compressor" => Some(308.5),
        "confu.limiter" => Some(343.5),
        _ => None,
    }
}

/// A pedal's face in one of its forms, in its units from its top left.
#[derive(Clone, Debug, PartialEq)]
pub struct Laid {
    pub module: &'static str,
    /// What it does, printed with its name.
    pub kind: Text,
    pub height: f32,
    /// A dark print, with light ink.
    pub dark: bool,
    /// The tops of its name and its kind: on one line if they are the same.
    pub names: [f32; 2],
    /// The LED's top left.
    pub led: [f32; 2],
    /// The footswitch's top, if it has one.
    pub footswitch: Option<f32>,
    /// The trails toggle's top, on the pedals that ring out.
    pub trails: Option<f32>,
    /// The top of its screen or its keys.
    pub screen: Option<f32>,
    /// The top of its lamps.
    pub lamps: Option<f32>,
    pub knobs: Vec<Knob>,
}

impl Face {
    /// The face in `form`.
    pub fn laid(&self, form: Form) -> Laid {
        match form {
            Form::Short => self.short(),
            Form::Tall => self.tall(),
        }
    }

    /// Its controls let down to the foot of the pads.
    fn tall(&self) -> Laid {
        let down = TALL - self.height;
        let let_down = |knob: &Knob| Knob {
            at: [knob.at[0], knob.at[1] + down],
            ..*knob
        };
        let footswitch = self.footswitch.map(|top| top + down);
        Laid {
            module: self.module,
            kind: self.kind,
            height: TALL,
            dark: self.dark,
            names: super::TITLE_Y,
            led: [self.led[0], self.led[1] + down],
            footswitch,
            trails: self.trails(footswitch),
            screen: screen(self.module).map(|[top, _]| top + down),
            lamps: lamps(self.module).map(|top| top + down),
            knobs: self.knobs.iter().map(let_down).collect(),
        }
    }

    /// Its screen, its knobs in a row, its lamps and its foot, each right
    /// under the last.
    fn short(&self) -> Laid {
        let mut y = UNDER;
        let screen = screen(self.module).map(|[_, tall]| {
            let top = y;
            y += tall + GAP;
            top
        });
        let (foot, row): (Vec<Knob>, Vec<Knob>) =
            self.knobs.iter().partition(|knob| knob.at[0] == FOOT_X);
        // An EQ's cut has a knob less, and those it has stay in place.
        let (lefts, size) = match row.len() {
            1 => ONE,
            4 => FOUR,
            _ => THREE,
        };
        let knobs = y;
        let mut laid: Vec<Knob> = (row.iter().zip(lefts))
            .map(|(knob, left)| Knob {
                at: [left, knobs],
                size,
                beside: false,
                ..*knob
            })
            .collect();
        y += size + LEGEND;
        let lamps = lamps(self.module).map(|_| {
            let top = y + LAMPS_GAP;
            y = top + LAMPS;
            top
        });
        let footswitch = self.footswitch.map(|_| y + GAP);
        let trails = self.trails(footswitch);
        laid.extend(foot.iter().map(|knob| Knob {
            at: [FOOT_X, footswitch.unwrap_or(y)],
            ..*knob
        }));
        let (led, end) = match footswitch {
            // Beside its only knob.
            None => ([self.led[0], knobs + (size - LED) / 2.0], y + ENDS[2]),
            Some(top) => {
                let led = match trails {
                    Some(_) => [33.5, top - 2.0],
                    None => [18.0, top + 12.5],
                };
                (led, top + SWITCH + ENDS[usize::from(foot.is_empty())])
            }
        };
        Laid {
            module: self.module,
            kind: self.kind,
            height: end,
            dark: self.dark,
            names: [NAMES; 2],
            led,
            footswitch,
            trails,
            screen,
            lamps,
            knobs: laid,
        }
    }

    fn trails(&self, footswitch: Option<f32>) -> Option<f32> {
        (footswitch.filter(|_| confu_song::has_trails(self.module))).map(|top| top + TRAILS)
    }
}
