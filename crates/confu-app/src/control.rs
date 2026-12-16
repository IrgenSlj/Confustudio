//! Controls the gesture kernel moves (D2). A view records each control as
//! it draws it: where it takes fingers, what a second finger does there and
//! which param its travel moves. The next touches land on what was drawn.

use confu_sdk::{Curve, FADER_OFF_DB, ParamDescriptor, Unit};
use confu_song::{BlockId, Command, PatternId, Project, StepEdit};
use confu_surface::{Point, Policy, Zone};
use egui::Rect;

/// A control as the last frame drew it.
#[derive(Clone, Debug, PartialEq)]
pub struct Control {
    /// Its egui ID's value: the kernel's key for it.
    pub owner: u64,
    /// Where it takes fingers.
    pub rect: Rect,
    /// What a second finger does.
    pub policy: Policy,
    /// Travel gained per point a finger moves right, and down: per pixel
    /// once [`Control::scaled`]. A fader's is its own length, so its thumb
    /// keeps pace with the finger.
    pub per_point: [f64; 2],
    /// What its travel moves.
    pub param: Param,
    /// A sideways drag turns the screen's slider banks instead, and
    /// leaves the value alone.
    pub swipes: bool,
}

impl Control {
    /// Where the kernel hit-tests it.
    pub fn zone(&self) -> Zone {
        let point = |p: egui::Pos2| Point::new(p.x, p.y);
        Zone {
            owner: self.owner,
            rect: confu_surface::Rect {
                min: point(self.rect.min),
                max: point(self.rect.max),
            },
            policy: self.policy,
        }
    }

    /// The control as it shows at `scale` pixels a point, in the page's
    /// pixels: where the kernel meets the fingers, whatever the zoom.
    #[must_use]
    pub fn scaled(mut self, scale: f32) -> Self {
        self.rect = Rect::from_min_max(self.rect.min * scale, self.rect.max * scale);
        self.per_point = self.per_point.map(|p| p / f64::from(scale));
        self
    }

    /// Its travel once the finger that took over at `start`, with the
    /// control at `from`, has moved to `at`.
    pub fn travel(&self, from: f64, start: Point, at: Point) -> f64 {
        let moved = f64::from(at.x - start.x) * self.per_point[0]
            + f64::from(at.y - start.y) * self.per_point[1];
        (from + moved).clamp(0.0, 1.0)
    }
}

/// One block's param, moved along its own curve: a fader's travel follows
/// the console law, fine near unity.
#[derive(Clone, Copy, Debug, PartialEq)]
pub struct Param {
    /// The block.
    pub block: BlockId,
    /// The param.
    pub descriptor: &'static ParamDescriptor,
    /// The held step its edits lock instead, if any.
    pub lock: Option<Held>,
}

/// A held step: while one is held, its instrument's params edit its
/// locks, so the change plays only on that step.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub struct Held {
    /// The track's sequencer.
    pub track: BlockId,
    /// The pattern.
    pub pattern: PatternId,
    /// The step.
    pub step: usize,
}

impl Param {
    /// `block`'s param `id`, if it has one.
    pub fn of(project: &Project, block: BlockId, id: &str) -> Option<Self> {
        let descriptor = project.block_descriptor(block)?;
        let descriptor = descriptor.params.iter().find(|p| p.id == id)?;
        let lock = None;
        Some(Self {
            block,
            descriptor,
            lock,
        })
    }

    /// Its value in `project`: the held step's lock, the song's, or its
    /// default when unset.
    pub fn value(&self, project: &Project) -> f64 {
        (self.locked(project))
            .or_else(|| project.param(self.block, self.descriptor.id))
            .unwrap_or_else(|| project.parameter_default(self.block, self.descriptor))
    }

    /// The held step's lock on it, if it has one.
    pub fn locked(&self, project: &Project) -> Option<f64> {
        let held = self.lock?;
        let sequence = project.sequence(held.track, held.pattern)?;
        let step = sequence.steps.get(held.step)?.as_ref()?;
        let id = self.descriptor.id;
        step.locks.iter().find(|(k, _)| k == id).map(|&(_, v)| v)
    }

    /// Its travel `0..=1` in `project`.
    pub fn travel(&self, project: &Project) -> f64 {
        f64::from(self.descriptor.to_normalized(self.value(project) as f32))
    }

    /// The edit that sets it to `value`: the held step's lock, if one is
    /// held.
    pub fn set(&self, value: f64) -> Command {
        self.put(Some(value))
    }

    /// The edit that takes its value away: the held step's lock goes, or
    /// else the param goes back to its default.
    pub fn unset(&self) -> Command {
        self.put(None)
    }

    fn put(&self, value: Option<f64>) -> Command {
        let id = self.descriptor.id.into();
        match self.lock {
            Some(held) => Command::EditStep {
                track: held.track,
                pattern: held.pattern,
                step: held.step,
                edit: StepEdit::Lock(id, value),
            },
            None => Command::SetParam {
                block: self.block,
                id,
                value,
            },
        }
    }

    /// `value` as the screen reads it: in its unit, a stepped param by
    /// its label, a fader in dB with off at the bottom.
    pub fn reads(&self, value: f64) -> String {
        let d = self.descriptor;
        if let Curve::Stepped(steps) = d.curve {
            let at = (value - f64::from(d.min)).round();
            if let Some(label) = d.labels.get(at as usize).filter(|_| at >= 0.0) {
                return (*label).to_owned();
            }
            if steps == 2 {
                return (if value >= 0.5 { "on" } else { "off" }).to_owned();
            }
        }
        if d.curve == Curve::Fader {
            let db = if d.unit == Unit::Db {
                value
            } else if value <= 0.0 {
                f64::NEG_INFINITY
            } else {
                20.0 * value.log10()
            };
            if db <= f64::from(FADER_OFF_DB) {
                return "−∞ dB".to_owned();
            }
            return signed(db);
        }
        match d.unit {
            Unit::Hz if value >= 10_000.0 => format!("{:.1} kHz", value / 1000.0),
            Unit::Hz if value >= 1000.0 => format!("{:.2} kHz", value / 1000.0),
            Unit::Hz => format!("{value:.0} Hz"),
            Unit::Db => signed(value),
            Unit::Ms if value >= 1000.0 => format!("{:.2} s", value / 1000.0),
            Unit::Ms if value < 10.0 => format!("{value:.1} ms"),
            Unit::Ms => format!("{value:.0} ms"),
            Unit::Percent => format!("{:.0}%", value * 100.0),
            Unit::Semitones => format!("{value:.2} st"),
            _ if value.fract() == 0.0 => format!("{value}"),
            _ => format!("{value:.2}"),
        }
    }

    /// Whether its travel runs both ways from a centre: a pan, an EQ gain.
    pub fn bipolar(&self) -> bool {
        self.descriptor.min < 0.0 && self.descriptor.max > 0.0
    }

    /// The edit that moves it to `travel`.
    pub fn to(&self, travel: f64) -> Command {
        self.set(f64::from(self.descriptor.from_normalized(travel as f32)))
    }
}

/// Decibels to a tenth, signed when above zero.
fn signed(db: f64) -> String {
    let r = (db * 10.0).round() / 10.0;
    let sign = if r > 0.0 { "+" } else { "" };
    format!("{sign}{:.1} dB", r + 0.0)
}
