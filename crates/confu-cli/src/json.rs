//! Minimal JSON output for descriptors. Hand-written to keep the dependency
//! count at zero; the shape is the contract the web app generates code from.

use std::fmt::Write;

use confu_sdk::{Block, Curve, ModuleDescriptor, ParamDescriptor, PortDescriptor, Smoothing};

/// Serializes the registry as `{"modules":[...]}`.
pub fn descriptors(registry: &[&ModuleDescriptor]) -> String {
    let modules: Vec<String> = registry.iter().map(|m| module(m)).collect();
    format!("{{\"modules\":[{}]}}", modules.join(","))
}

fn module(m: &ModuleDescriptor) -> String {
    let params: Vec<String> = m.params.iter().map(param).collect();
    let inputs: Vec<String> = m.inputs.iter().map(port).collect();
    let outputs: Vec<String> = m.outputs.iter().map(port).collect();
    format!(
        "{{\"id\":{},\"name\":{},\"version\":{},\"kind\":{},\"params\":[{}],\"inputs\":[{}],\"outputs\":[{}],\"block\":{}}}",
        string(m.id),
        string(m.name),
        m.version,
        string(m.kind.as_str()),
        params.join(","),
        inputs.join(","),
        outputs.join(","),
        block(&m.block),
    )
}

fn block(b: &Block) -> String {
    let notch = |n: Option<confu_sdk::Notch>| n.map_or("null".to_owned(), |n| string(n.as_str()));
    let pages: Vec<String> = b
        .pages
        .iter()
        .map(|p| {
            format!(
                "{{\"name\":{},\"params\":{}}}",
                string(p.name),
                strings(p.params)
            )
        })
        .collect();
    format!(
        "{{\"family\":{},\"input\":{},\"output\":{},\"controls\":{},\"pages\":[{}]}}",
        string(b.family.as_str()),
        notch(b.input),
        notch(b.output),
        strings(b.controls),
        pages.join(","),
    )
}

fn strings(items: &[&str]) -> String {
    let items: Vec<String> = items.iter().map(|s| string(s)).collect();
    format!("[{}]", items.join(","))
}

fn param(p: &ParamDescriptor) -> String {
    let curve = match p.curve {
        Curve::Linear => "{\"type\":\"linear\"}".to_owned(),
        Curve::Exponential => "{\"type\":\"exponential\"}".to_owned(),
        Curve::Cubic => "{\"type\":\"cubic\"}".to_owned(),
        Curve::Fader => "{\"type\":\"fader\"}".to_owned(),
        Curve::Stepped(n) => format!("{{\"type\":\"stepped\",\"steps\":{n}}}"),
    };
    let smoothing = match p.smoothing {
        Smoothing::None => "{\"type\":\"none\"}".to_owned(),
        Smoothing::Exponential { ms } => {
            format!("{{\"type\":\"exponential\",\"ms\":{}}}", number(ms))
        }
        Smoothing::Linear { ms } => format!("{{\"type\":\"linear\",\"ms\":{}}}", number(ms)),
        Smoothing::Multiplicative { ms } => {
            format!("{{\"type\":\"multiplicative\",\"ms\":{}}}", number(ms))
        }
    };
    format!(
        "{{\"id\":{},\"name\":{},\"unit\":{},\"min\":{},\"max\":{},\"default\":{},\"curve\":{},\"smoothing\":{},\"labels\":{}}}",
        string(p.id),
        string(p.name),
        string(p.unit.as_str()),
        number(p.min),
        number(p.max),
        number(p.default),
        curve,
        smoothing,
        strings(p.labels),
    )
}

fn port(p: &PortDescriptor) -> String {
    format!(
        "{{\"id\":{},\"name\":{},\"kind\":{},\"channels\":{}}}",
        string(p.id),
        string(p.name),
        string(p.kind.as_str()),
        p.channels
    )
}

fn number(x: f32) -> String {
    // Descriptors are validated finite by the registry tests; guard anyway so
    // the output is always valid JSON.
    if x.is_finite() {
        format!("{x}")
    } else {
        "null".to_owned()
    }
}

fn string(s: &str) -> String {
    let mut out = String::with_capacity(s.len() + 2);
    out.push('"');
    for c in s.chars() {
        match c {
            '"' => out.push_str("\\\""),
            '\\' => out.push_str("\\\\"),
            c if (c as u32) < 0x20 => {
                let _ = write!(out, "\\u{:04x}", c as u32);
            }
            c => out.push(c),
        }
    }
    out.push('"');
    out
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn escapes_strings() {
        assert_eq!(string("a\"b\\c\n"), "\"a\\\"b\\\\c\\u000a\"");
    }

    #[test]
    fn emits_the_registry() {
        let out = descriptors(confu_modules::REGISTRY);
        assert!(out.starts_with("{\"modules\":[{\"id\":\"confu.osc\""));
        assert!(out.contains("\"curve\":{\"type\":\"exponential\"}"));
        assert!(out.contains("\"labels\":[\"saw\",\"pulse\",\"tri\",\"sine\"]"));
        assert!(
            out.contains("\"block\":{\"family\":\"time\",\"input\":null,\"output\":\"events\"")
        );
    }
}
