//! Controls the gesture kernel moves (D2). A view records each control as
//! it draws it: where it takes fingers, what a second finger does there and
//! which param its travel moves. The next touches land on what was drawn.

use confu_sdk::ParamDescriptor;
use confu_song::{BlockId, Command, Project};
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
}

impl Param {
    /// `block`'s param `id`, if it has one.
    pub fn of(project: &Project, block: BlockId, id: &str) -> Option<Self> {
        let descriptor = project.block_descriptor(block)?;
        let descriptor = descriptor.params.iter().find(|p| p.id == id)?;
        Some(Self { block, descriptor })
    }

    /// Its value in `project`: the song's, or its default when unset.
    pub fn value(&self, project: &Project) -> f64 {
        project
            .param(self.block, self.descriptor.id)
            .unwrap_or_else(|| project.parameter_default(self.block, self.descriptor))
    }

    /// Its travel `0..=1` in `project`.
    pub fn travel(&self, project: &Project) -> f64 {
        f64::from(self.descriptor.to_normalized(self.value(project) as f32))
    }

    /// The edit that sets it to `value`.
    pub fn set(&self, value: f64) -> Command {
        Command::SetParam {
            block: self.block,
            id: self.descriptor.id.into(),
            value: Some(value),
        }
    }

    /// The edit that moves it to `travel`.
    pub fn to(&self, travel: f64) -> Command {
        self.set(f64::from(self.descriptor.from_normalized(travel as f32)))
    }
}
