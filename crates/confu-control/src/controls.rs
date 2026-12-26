//! What can be set: the controls of a block or a module with their ranges
//! and choices, for `doc.controls`.

use alloc::format;
use alloc::string::String;
use alloc::vec;
use alloc::vec::Vec;

use confu_json::Value;
use confu_sdk::{Curve, ParamDescriptor, Unit};
use confu_song::{BlockId, MISSING, Project, check_param_value};

use crate::envelope::Params;
use crate::error::{Code, Error};
use crate::preset;
use crate::server::object;

/// The most controls one answer holds: every module's but the mixer's.
const MAX_CONTROLS: usize = 64;

/// The block `value` names.
pub(crate) fn block_id(value: &Value) -> Result<BlockId, Error> {
    let whole = |b: &f64| b.fract() == 0.0 && (0.0..=f64::from(u32::MAX)).contains(b);
    let id = value.as_f64().filter(whole);
    id.map(|id| id as BlockId)
        .ok_or_else(|| Error::params("block", "a block's ID"))
}

/// The value a person would write for `value`: 0.35, not 0.3499999940395355.
fn plain(value: f32) -> f64 {
    format!("{value}").parse().unwrap_or(f64::from(value))
}

/// The answer to `doc.controls`: the controls of `block` with the values
/// they stand at, or of any block of `module`; with `query`, those whose ID
/// or name holds every word of it. A module that comes with sounds of its own
/// names them in `presets`.
pub(crate) fn controls(
    project: &Project,
    revision: Value,
    params: &[(String, Value)],
) -> Result<Value, Error> {
    let p = Params::new(params, &["block", "module", "query"])?;
    let (block, module) = match (p.get("block"), p.string("module")?) {
        (Some(block), None) => {
            let id = block_id(block)?;
            let module = project.block_descriptor(id).ok_or_else(|| {
                Error::new(Code::NotFound, format!("the project has no block {id}")).at("block")
            })?;
            (Some(id), module)
        }
        (None, Some(id)) => {
            let known = confu_song::descriptor(id).filter(|d| d.id != MISSING.id);
            let module = known.ok_or_else(|| {
                Error::new(Code::NotFound, format!("no module `{id}`")).at("module")
            })?;
            (None, module)
        }
        _ => return Err(Error::params("", "give `block` or `module`, not both")),
    };
    let query = p.string("query")?.unwrap_or_default().to_lowercase();
    let asked = |c: &&ParamDescriptor| {
        let text = format!("{} {}", c.id, c.name).to_lowercase();
        query.split_whitespace().all(|word| text.contains(word))
    };
    // Some follow the rest of the project, as a channel's output its group.
    let settable =
        |c: &&ParamDescriptor| check_param_value(module, c.id, f64::from(c.default)).is_ok();
    let found = module.params.iter().filter(settable).filter(asked);
    let found: Vec<&ParamDescriptor> = found.collect();
    let rows = found.iter().take(MAX_CONTROLS);
    let rows = rows.map(|c| row(c, block.map(|b| value(project, b, c))));
    let mut answer = vec![("revision", revision)];
    answer.extend(block.map(|b| ("block", Value::from(f64::from(b)))));
    answer.extend([
        ("module", Value::from(module.id)),
        ("name", Value::from(module.name)),
        ("controls", Value::Array(rows.collect())),
        (
            "more",
            Value::from(found.len().saturating_sub(MAX_CONTROLS) as f64),
        ),
    ]);
    let presets: Vec<Value> = preset::names(module.id)
        .into_iter()
        .map(Value::from)
        .collect();
    if !presets.is_empty() {
        answer.push(("presets", Value::Array(presets)));
    }
    Ok(object(answer))
}

/// What `control` of `block` stands at.
fn value(project: &Project, block: BlockId, control: &ParamDescriptor) -> f64 {
    (project.param(block, control.id))
        .unwrap_or_else(|| plain(project.parameter_default(block, control) as f32))
}

fn row(control: &ParamDescriptor, value: Option<f64>) -> Value {
    let mut fields = vec![
        ("id", Value::from(control.id)),
        ("name", Value::from(control.name)),
    ];
    if control.unit != Unit::None {
        fields.push(("unit", Value::from(control.unit.as_str())));
    }
    fields.extend([
        ("min", Value::from(plain(control.min))),
        ("max", Value::from(plain(control.max))),
        ("default", Value::from(plain(control.default))),
    ]);
    fields.extend(value.map(|value| ("value", Value::from(value))));
    if let Curve::Stepped(steps) = control.curve {
        let step = (control.max - control.min) / f32::from(steps.max(2) - 1);
        if control.labels.is_empty() {
            fields.push(("step", Value::from(plain(step))));
        } else {
            let choice = |(i, name): (usize, &&str)| {
                object(vec![
                    ("value", Value::from(plain(control.min + step * i as f32))),
                    ("name", Value::from(*name)),
                ])
            };
            let choices = control.labels.iter().enumerate().map(choice);
            fields.push(("choices", Value::Array(choices.collect())));
        }
    }
    object(fields)
}
