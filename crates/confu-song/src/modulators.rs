//! Modulators and their routes (A5): blocks that make no sound and move
//! other blocks' params.
//!
//! A modulator is a block like any other, so its params are edited, undone
//! and sent to the engine as every block's are. A route joins one of its
//! outputs to a param, by an amount. Both are saved with the routing.

use alloc::borrow::ToOwned;
use alloc::format;
use alloc::string::String;
use alloc::vec;
use alloc::vec::Vec;

use confu_json::Value;
use confu_json::few::sort_few_by;
use confu_sdk::{ModuleKind, PortKind};

use crate::automation::{Breakpoint, MAX_POINTS, points_value, read_points, sorted};
use crate::error::ProjectError;
use crate::project::{Reader, registered};
use crate::topology::{Block, BlockId, Topology};
use crate::write;

/// Most routes into one param.
pub const ROUTES: usize = 8;

/// A block whose outputs move params.
#[derive(Clone, Debug, PartialEq)]
pub struct Modulator {
    /// Its block.
    pub block: Block,
    /// The track whose notes it hears. It goes when the track does.
    pub track: BlockId,
    /// One cycle of its wave: `at` in `0..1`, values in `-1..=1`.
    pub shape: Vec<Breakpoint>,
}

/// A modulator's output joined to a param.
#[derive(Clone, Debug, PartialEq)]
pub struct Route {
    /// The modulator.
    pub from: BlockId,
    /// Its output.
    pub output: &'static str,
    /// The block it moves.
    pub to: BlockId,
    /// The param it moves.
    pub param: String,
    /// How much of the param's range a full output moves it, `-1..=1`.
    pub amount: f64,
}

impl Route {
    /// What tells two routes apart, in saved order.
    pub fn ends(&self) -> (BlockId, &str, BlockId, &str) {
        (self.to, &self.param, self.from, self.output)
    }
}

/// Checks a wave: 1 to 32 sorted points in range.
pub fn check_shape(shape: &[Breakpoint]) -> Result<(), String> {
    if sorted(shape, 1.0, -1.0) {
        Ok(())
    } else {
        Err(format!(
            "a shape needs 1 to {} sorted points in range",
            MAX_POINTS
        ))
    }
}

/// The control output `id` of the modulator `module`.
pub fn output(module: &str, id: &str) -> Option<&'static str> {
    let ports = registered(module)?.outputs.iter();
    let mut control = ports.filter(|p| p.kind == PortKind::Control);
    control.find(|p| p.id == id).map(|p| p.id)
}

impl Topology {
    /// The modulator with this block.
    pub fn modulator(&self, id: BlockId) -> Option<&Modulator> {
        self.modulators.iter().find(|m| m.block.id == id)
    }

    /// Checks every modulator and route but the tracks they hear.
    pub(crate) fn check_modulators(&self) -> Result<(), String> {
        for Modulator { block, shape, .. } in &self.modulators {
            let known = registered(block.module);
            if known.is_none_or(|d| d.kind != ModuleKind::Modulator) {
                return Err(format!("{} is not a modulator", block.module));
            }
            if *block != Block::new(block.id, block.module) {
                return Err(format!("modulator {} is not an insert", block.id));
            }
            check_shape(shape)?;
        }
        if !self.routes.windows(2).all(|w| w[0].ends() < w[1].ends()) {
            return Err("routes are not one per param and output, in order".into());
        }
        for route in &self.routes {
            let from = (self.modulator(route.from))
                .ok_or_else(|| format!("no modulator {}", route.from))?;
            if output(from.block.module, route.output) != Some(route.output) {
                let module = from.block.module;
                return Err(format!("{module} has no output `{}`", route.output));
            }
            let to = (self.blocks().find(|b| b.id == route.to))
                .ok_or_else(|| format!("no block {}", route.to))?;
            // A pedal this build doesn't know keeps the routes it came with.
            if let Some(d) = registered(to.module)
                && d.param_index(&route.param).is_none()
            {
                return Err(format!("{} has no param `{}`", to.module, route.param));
            }
            if !(-1.0..=1.0).contains(&route.amount) {
                return Err(format!("route amount {} outside -1..=1", route.amount));
            }
        }
        let same = |a: &Route, b: &Route| (a.to, &a.param) == (b.to, &b.param);
        if self.routes.chunk_by(same).any(|into| into.len() > ROUTES) {
            return Err(format!("a param takes at most {ROUTES} routes"));
        }
        self.check_loops()
    }

    /// Refuses modulators that move themselves, round any number of others.
    fn check_loops(&self) -> Result<(), String> {
        let mut left: Vec<BlockId> = self.modulators.iter().map(|m| m.block.id).collect();
        loop {
            let before = left.len();
            let moved: Vec<BlockId> = (self.routes.iter())
                .filter(|r| left.contains(&r.from))
                .map(|r| r.to)
                .collect();
            left.retain(|id| moved.contains(id));
            match left.first() {
                None => return Ok(()),
                Some(id) if left.len() == before => {
                    return Err(format!("modulator {id} would move itself"));
                }
                Some(_) => {}
            }
        }
    }

    /// Forgets the routes into and out of a block.
    pub(crate) fn unroute(&mut self, id: BlockId) {
        self.routes.retain(|r| r.from != id && r.to != id);
    }

    /// Restores the saved order after a route changed its ends.
    pub(crate) fn sort_routes(&mut self) {
        sort_few_by(&mut self.routes, |a, b| a.ends() > b.ends());
    }
}

/// Modulators as saved.
pub(crate) fn modulator_value(modulator: &Modulator) -> Value {
    write::object(vec![
        ("id", write::id(modulator.block.id)),
        ("module", Value::from(modulator.block.module)),
        ("track", write::id(modulator.track)),
        ("shape", points_value(&modulator.shape)),
    ])
}

/// A route as saved.
pub(crate) fn route_value(route: &Route) -> Value {
    write::object(vec![
        ("from", write::id(route.from)),
        ("output", Value::from(route.output)),
        ("to", write::id(route.to)),
        ("param", Value::from(route.param.as_str())),
        ("amount", Value::Number(route.amount)),
    ])
}

impl Reader<'_> {
    /// A modulator; the routing's check validates it.
    pub(crate) fn modulator(&self) -> Result<Modulator, ProjectError> {
        Ok(Modulator {
            block: self.block()?,
            track: self.field("track")?.block_id()?,
            shape: read_points(self.field("shape")?)?,
        })
    }

    /// The output `output` names on a modulator of any kind.
    pub(crate) fn control_output(&self) -> Result<&'static str, ProjectError> {
        let r = self.field("output")?;
        let id = r.string()?;
        crate::project::project_descriptors()
            .filter(|d| d.kind == ModuleKind::Modulator)
            .find_map(|d| output(d.id, id))
            .ok_or_else(|| r.error("unknown output"))
    }

    /// A route; the routing's check validates it.
    pub(crate) fn route(&self) -> Result<Route, ProjectError> {
        Ok(Route {
            from: self.field("from")?.block_id()?,
            output: self.control_output()?,
            to: self.field("to")?.block_id()?,
            param: self.field("param")?.string()?.to_owned(),
            amount: self.field("amount")?.number()?,
        })
    }
}

#[cfg(test)]
mod tests;
