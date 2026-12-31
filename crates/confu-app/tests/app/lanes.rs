//! A pattern's curves as the Automation page shows them: each control's
//! points as shares of its travel.

use confu_song::automation::{Breakpoint, Drawing, kept, traced};
use confu_song::{BlockId, Command, PatternId, Project};

#[derive(Clone, Debug, PartialEq)]
pub(super) struct Lane {
    pub param: String,
    pub points: Vec<Breakpoint>,
}

/// The curves of `block` in `pattern`, by param. A share is rounded to a
/// millionth, for the way through the control's own unit and back.
pub(super) fn drawn(project: &Project, block: BlockId, pattern: PatternId) -> Vec<Lane> {
    let of = &project.pattern(pattern).expect("a pattern").curves;
    let lane = |(param, drawing): (&String, &Drawing)| {
        let p = project.drawable(block, param).expect("a control");
        let mut points = traced(p, &drawing.points);
        for point in &mut points {
            point.value = (point.value * 1e6).round() / 1e6;
        }
        let param = param.clone();
        Lane { param, points }
    };
    of.get(&block).into_iter().flatten().map(lane).collect()
}

/// Draws `lanes` on `block` in `pattern`.
pub(super) fn draw(project: &mut Project, block: BlockId, pattern: PatternId, lanes: &[Lane]) {
    for Lane { param, points } in lanes {
        let p = project.drawable(block, param).expect("a control");
        let set = Command::SetCurve {
            block,
            param: param.clone(),
            over: pattern.into(),
            points: Some(kept(p, points).into()),
        };
        set.apply(project).expect("a curve");
    }
}
