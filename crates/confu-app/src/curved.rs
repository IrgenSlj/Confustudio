//! What a curve does to a control now, and how the control shows it: it goes
//! with a curve that moves it, and has a dot; where the curve waits it has a
//! ring, and stands where the hand left it.

use confu_song::{BlockId, Project};
use confu_widgets::strings::Text;
use egui::{Color32, Painter, Rect, Response, Stroke, Ui, vec2};

use crate::control::{Param, Target};

/// The mark's radius, and the stroke of the ring.
const DOT: f32 = 3.5;
const RING: f32 = 1.5;

/// What a curve does to a control now.
#[derive(Clone, Copy, Debug, PartialEq)]
pub enum Curved {
    /// It moves the control, and has it here of its range.
    Moves(f64),
    /// It waits: the hand has the control.
    Waits,
}

/// The controls curves have a say in now.
#[derive(Clone, Debug, Default, PartialEq)]
pub struct Curves(Vec<(BlockId, &'static str, Curved)>);

impl Curves {
    /// Adds the param `id` of `block`, unless it is there: the first says it.
    pub fn add(&mut self, block: BlockId, id: &'static str, curved: Curved) {
        if !self.0.iter().any(|c| (c.0, c.1) == (block, id)) {
            self.0.push((block, id, curved));
        }
    }

    /// What a curve does to `target`; none where a held step or scene has
    /// its own value for it.
    pub fn on(&self, target: &Target) -> Option<Curved> {
        let param = target.param().filter(|p| p.lock.is_none())?;
        let at = (param.block, param.descriptor.id);
        self.0.iter().find(|c| (c.0, c.1) == at).map(|c| c.2)
    }

    /// The value `target` shows, and its travel: where a curve has it, or
    /// else its own.
    pub fn shown(&self, target: &Target, project: &Project) -> (f64, f64) {
        match (self.on(target), target.param()) {
            (Some(Curved::Moves(at)), Some(p)) => {
                (p.descriptor.from_normalized(at as f32).into(), at)
            }
            _ => (target.value(project), target.travel(project)),
        }
    }

    /// The value `param` shows.
    pub fn value(&self, param: &Param, project: &Project) -> f64 {
        self.shown(&Target::Param(*param), project).0
    }

    /// Where on its travel `param` shows.
    pub fn along(&self, param: &Param, project: &Project) -> f64 {
        self.shown(&Target::Param(*param), project).1
    }

    /// Has a screen reader say of `r` what a curve does to its `target`.
    pub fn say(&self, ui: &Ui, r: &Response, target: &Target) {
        let Some(curved) = self.on(target) else {
            return;
        };
        let words = match curved {
            Curved::Moves(_) => Text::CurveMoves,
            Curved::Waits => Text::CurveWaits,
        };
        (ui.ctx()).accesskit_node_builder(r.id, |node| node.set_description(words.name()));
    }

    /// Paints what a curve does to `target` in the upper right corner of its
    /// control's `rect`, `u` points to the design's.
    pub fn mark(&self, painter: &Painter, rect: Rect, u: f32, ink: Color32, target: &Target) {
        let at = rect.right_top() + vec2(-DOT, DOT) * u;
        match self.on(target) {
            Some(Curved::Moves(_)) => painter.circle_filled(at, DOT * u, ink),
            Some(Curved::Waits) => {
                let stroke = Stroke::new(RING * u, ink);
                painter.circle_stroke(at, (DOT - RING / 2.0) * u, stroke)
            }
            None => return,
        };
    }

    /// Whether a curve waits.
    pub fn wait(&self) -> bool {
        self.0.iter().any(|c| c.2 == Curved::Waits)
    }
}
