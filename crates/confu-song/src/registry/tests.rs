use alloc::collections::BTreeSet;
use alloc::string::String;
use alloc::vec;
use alloc::vec::Vec;

use super::*;
use crate::project::TRACK_COLOURS;
use crate::request::tests::samples;
use crate::{Command, StepEdit};

/// Values a type accepts, its bounds included, and values just past
/// them that it refuses.
#[derive(Default)]
pub(crate) struct Cases {
    pub(crate) ok: Vec<Value>,
    pub(crate) bad: Vec<Value>,
}

fn num(n: f64) -> Value {
    Value::Number(n)
}

fn repeat(value: &Value, n: usize) -> Value {
    Value::Array(vec![value.clone(); n])
}

fn module(family: Family) -> &'static str {
    crate::project::project_descriptors()
        .find(|d| d.block.family == family)
        .expect("a module of each family a command names")
        .id
}

fn cases(ty: &Type) -> Cases {
    let (ok, bad) = match ty {
        Type::Bool => (vec![false.into(), true.into()], vec![num(1.0)]),
        Type::True => (vec![true.into()], vec![false.into()]),
        Type::Number {
            min, max, below, ..
        } => {
            let mut ok = vec![num(0f64.clamp(*min, *max))];
            let mut bad = vec![Value::from("0")];
            if min.is_finite() {
                ok.push(num(*min));
                bad.push(num(min.next_down()));
            }
            if max.is_finite() {
                if *below {
                    ok.push(num(max.next_down()));
                    bad.push(num(*max));
                } else {
                    ok.push(num(*max));
                    bad.push(num(max.next_up()));
                }
            }
            (ok, bad)
        }
        Type::Id => (
            vec![num(0.0), num(f64::from(u32::MAX))],
            vec![num(-1.0), num(f64::from(u32::MAX) + 1.0), num(0.5)],
        ),
        Type::Integer { min, max, step, .. } => {
            let (min, max) = (*min as f64, *max as f64);
            let base = 0f64.clamp(min, max);
            let mut bad = vec![num(min - 1.0), num(max + 1.0), num(base + 0.5)];
            if *step > 1 {
                bad.push(num(min + 1.0));
            }
            (vec![num(base), num(min), num(max)], bad)
        }
        Type::Among(values) => {
            let (first, last) = (values[0], values[values.len() - 1]);
            let mut bad = vec![num(last as f64 + 1.0), num(first as f64 + 0.5)];
            bad.extend(
                (first..last)
                    .find(|n| !values.contains(n))
                    .map(|gap| num(gap as f64)),
            );
            (values.iter().map(|&v| num(v as f64)).collect(), bad)
        }
        Type::Text { min, max } => {
            let text = |n: usize| Value::from("é".repeat(n));
            let mut bad = vec![text(max + 1), Value::from("a\u{7}")];
            bad.extend(min.checked_sub(1).map(text));
            (vec![text(*min), text(*max)], bad)
        }
        Type::Hash => (
            vec![Value::from("0a".repeat(32))],
            vec![Value::from("0A".repeat(32)), Value::from("0".repeat(63))],
        ),
        Type::Choice(choices) => (
            choices.iter().map(|&c| Value::from(c)).collect(),
            vec![Value::from("")],
        ),
        Type::Literal(literal) => (
            vec![Value::from(*literal)],
            vec![Value::from(format!("{literal}s"))],
        ),
        Type::Colour => {
            let mut ok: Vec<Value> = TRACK_COLOURS.iter().map(|&c| Value::from(c)).collect();
            ok.push(Value::from("#a1b2c3"));
            let bad = ["#A1B2C3", "#a1b2c", "red"].map(Value::from).to_vec();
            (ok, bad)
        }
        Type::Module(family) => {
            let other = match family {
                Family::Sound => Family::Effect,
                _ => Family::Sound,
            };
            (
                vec![Value::from(module(*family))],
                vec![Value::from(module(other)), Value::from("confu.none")],
            )
        }
        Type::Param => (vec![Value::from("cutoff")], vec![Value::from("")]),
        Type::Nullable(inner) => {
            let mut c = cases(inner);
            c.ok.push(Value::Null);
            return c;
        }
        Type::List { item, min, max } => {
            let item = cases(item);
            let n = (*min).max(1).min(max.unwrap_or(usize::MAX));
            let mut ok: Vec<Value> = item.ok.iter().map(|v| repeat(v, n)).collect();
            let mut bad: Vec<Value> = item.bad.iter().map(|v| repeat(v, n)).collect();
            ok.push(repeat(&item.ok[0], *min));
            bad.extend(min.checked_sub(1).map(|n| repeat(&item.ok[0], n)));
            if let Some(max) = max {
                ok.push(repeat(&item.ok[0], *max));
                bad.push(repeat(&item.ok[0], max + 1));
            }
            (ok, bad)
        }
        Type::Tuple(types) => {
            let items: Vec<Cases> = types.iter().map(cases).collect();
            let base: Vec<Value> = items.iter().map(|c| c.ok[0].clone()).collect();
            let with = |i: usize, v: &Value| {
                let mut items = base.clone();
                items[i] = v.clone();
                Value::Array(items)
            };
            let mut ok = vec![Value::Array(base.clone())];
            let mut bad = vec![Value::Array(base[1..].to_vec())];
            for (i, c) in items.iter().enumerate() {
                ok.extend(c.ok.iter().map(|v| with(i, v)));
                bad.extend(c.bad.iter().map(|v| with(i, v)));
            }
            (ok, bad)
        }
        Type::Any(types) => {
            let all: Vec<Cases> = types.iter().map(cases).collect();
            let known = |v: &Value| {
                let r = Reader::root(v);
                types.iter().any(|ty| check_type(&r, ty, 0).is_ok())
            };
            let bad = all.iter().flat_map(|c| c.bad.clone());
            (
                all.iter().flat_map(|c| c.ok.clone()).collect(),
                bad.filter(|v| !known(v)).collect(),
            )
        }
        Type::Object(fields) => return object_cases(fields, None),
        Type::Either(shapes) => {
            let mut c = Cases {
                ok: Vec::new(),
                bad: vec![Value::Object(Vec::new())],
            };
            for shape in *shapes {
                let s = object_cases(shape, None);
                c.ok.extend(s.ok);
                c.bad.extend(s.bad);
            }
            return c;
        }
        Type::Map { key, value, max } => {
            let value = cases(value);
            let key_of = |i: usize| match key {
                Key::Id => format!("{i}"),
                Key::Param => format!("p{i}"),
            };
            let one = |k: &str, v: &Value| Value::Object(vec![(k.into(), v.clone())]);
            let mut ok = vec![Value::Object(Vec::new())];
            ok.extend(value.ok.iter().map(|v| one(&key_of(3), v)));
            let mut bad: Vec<Value> = value.bad.iter().map(|v| one(&key_of(3), v)).collect();
            let bad_keys: &[&str] = match key {
                Key::Id => &["03", "-1", "4294967296", "x"],
                Key::Param => &[""],
            };
            bad.extend(bad_keys.iter().map(|k| one(k, &value.ok[0])));
            if let Some(max) = max {
                let entries = |n: usize| {
                    Value::Object((0..n).map(|i| (key_of(i), value.ok[0].clone())).collect())
                };
                ok.push(entries(*max));
                bad.push(entries(max + 1));
            }
            (ok, bad)
        }
        Type::Def(def) => return cases(&def.ty),
        Type::Command => (
            vec![confu_json::parse(r#"{"type":"setSwing","song":0,"swing":0}"#).unwrap()],
            vec![confu_json::parse(r#"{"type":"setSwung","value":0}"#).unwrap()],
        ),
    };
    Cases { ok, bad }
}

/// Cases of a closed object: every field at each value its type
/// accepts, optional ones absent and null; one field past its bounds,
/// a required one missing, a key too many.
fn object_cases(fields: &[Field], tag: Option<(&str, &str)>) -> Cases {
    let each: Vec<Cases> = fields.iter().map(|f| cases(&f.ty)).collect();
    let build = |change: Option<(usize, Option<&Value>)>| {
        let mut entries: Vec<(String, Value)> = tag
            .map(|(k, v)| (k.into(), Value::from(v)))
            .into_iter()
            .collect();
        for (i, f) in fields.iter().enumerate() {
            match change {
                Some((at, None)) if at == i => {}
                Some((at, Some(v))) if at == i => entries.push((f.name.into(), v.clone())),
                _ => entries.push((f.name.into(), each[i].ok[0].clone())),
            }
        }
        Value::Object(entries)
    };
    let mut c = Cases {
        ok: vec![build(None)],
        bad: Vec::new(),
    };
    for (i, f) in fields.iter().enumerate() {
        c.ok.extend(each[i].ok.iter().map(|v| build(Some((i, Some(v))))));
        c.bad
            .extend(each[i].bad.iter().map(|v| build(Some((i, Some(v))))));
        if f.required {
            c.bad.push(build(Some((i, None))));
        } else {
            c.ok.push(build(Some((i, None))));
            c.ok.push(build(Some((i, Some(&Value::Null)))));
        }
    }
    let Value::Object(mut extra) = build(None) else {
        unreachable!()
    };
    extra.push(("stray".into(), num(1.0)));
    c.bad.push(Value::Object(extra));
    c
}

pub(crate) fn command_cases(spec: &Spec) -> Cases {
    object_cases(spec.fields, Some(("type", spec.name)))
}

/// D1: the samples cover the registry, one command of each type at
/// least, and each matches its entry.
#[test]
fn pattern_d1_the_samples_cover_the_registry() {
    let mut seen = BTreeSet::new();
    for text in samples() {
        let value = confu_json::parse(text).unwrap();
        let spec = check(&value).unwrap_or_else(|e| panic!("{text}: {e:?}"));
        assert_eq!(Some(spec.name), value.get("type").and_then(Value::as_str));
        seen.insert(spec.name);
    }
    let all: BTreeSet<&str> = COMMANDS.iter().map(|s| s.name).collect();
    assert_eq!(seen, all);
    assert_eq!(all.len(), COMMANDS.len(), "a command type listed twice");
}

/// D1: what the registry accepts, the decoder decodes and the writer
/// writes back; what it refuses at a bound, a missing field or a stray
/// key, decoding refuses too.
#[test]
fn pattern_d1_the_decoder_agrees_with_the_registry() {
    for spec in COMMANDS {
        let c = command_cases(spec);
        for value in &c.ok {
            assert!(check(value).is_ok(), "{}: {value}", spec.name);
            let command = Command::from_value(value)
                .unwrap_or_else(|e| panic!("{}: {value}: {e:?}", spec.name));
            assert_eq!(
                Command::from_value(&command.to_value()).as_ref(),
                Ok(&command),
                "{value}"
            );
        }
        for value in &c.bad {
            assert!(check(value).is_err(), "{}: accepted {value}", spec.name);
            assert!(
                Command::from_value(value).is_err(),
                "{}: decoded {value}",
                spec.name
            );
        }
    }
}

/// D1: each command's undo kind is how history treats it: merged by
/// target, one step each, a topology edit, or a batch.
#[test]
fn pattern_d1_undo_kinds_agree_with_history() {
    for spec in COMMANDS {
        for value in command_cases(spec).ok {
            let command = Command::from_value(&value).unwrap();
            let topology = matches!(command, Command::Topology(_));
            let batch = matches!(command, Command::Batch(_));
            let played = matches!(
                command,
                Command::EditStep {
                    edit: StepEdit::Played { .. },
                    ..
                }
            );
            let agrees = match spec.undo {
                Undo::Merge => command.target().is_some() || played,
                Undo::Step => command.target().is_none() && !topology && !batch,
                Undo::Structural => topology,
                Undo::Batch => batch,
            };
            assert!(agrees, "{}: {:?} for {value}", spec.name, spec.undo);
        }
    }
}

/// Batches nest at most [`MAX_DEPTH`] deep.
#[test]
fn batches_nest_to_a_bound() {
    let nested = |depth: usize| {
        let mut text = String::from(r#"{"type":"setSwing","song":0,"swing":0}"#);
        for _ in 0..depth {
            text = format!(r#"{{"type":"batch","commands":[{text}]}}"#);
        }
        confu_json::parse(&text).unwrap()
    };
    assert!(Command::from_value(&nested(MAX_DEPTH)).is_ok());
    let deep = Command::from_value(&nested(MAX_DEPTH + 1)).unwrap_err();
    assert!(
        matches!(&deep, ProjectError::Schema { message, .. } if message == "batch commands nested too deeply"),
        "{deep:?}"
    );
}

/// Every way the table could contradict itself: shapes of an
/// [`Type::Either`] it cannot tell apart, repeated field names, empty
/// ranges.
#[test]
fn the_table_is_well_formed() {
    fn walk(ty: &Type) {
        match ty {
            Type::Number { min, max, .. } => assert!(min < max),
            Type::Integer { min, max, step, .. } => {
                assert!(min <= max && *step >= 1);
                assert!(min % step == 0 && max % step == 0, "bounds off the step");
            }
            Type::Among(values) => assert!(values.windows(2).all(|w| w[0] < w[1])),
            Type::Text { min, max } => assert!(min <= max),
            Type::Choice(choices) => assert!(!choices.is_empty()),
            Type::Nullable(inner) => {
                assert!(!matches!(inner, Type::Nullable(_)));
                walk(inner);
            }
            Type::List { item, min, max } => {
                assert!(max.is_none_or(|max| *min <= max));
                walk(item);
            }
            Type::Tuple(types) | Type::Any(types) => types.iter().for_each(walk),
            Type::Object(fields) => fields_well_formed(fields),
            Type::Either(shapes) => {
                let mut tags = BTreeSet::new();
                for shape in *shapes {
                    assert!(shape[0].required);
                    assert!(tags.insert(shape_name(shape)), "two shapes named the same");
                    fields_well_formed(shape);
                }
                let literal = shapes.iter().map(|s| matches!(s[0].ty, Type::Literal(_)));
                assert!(
                    literal.clone().all(|l| l) || literal.clone().all(|l| !l),
                    "shapes told apart one way"
                );
            }
            Type::Map { value, .. } => walk(value),
            Type::Def(def) => walk(&def.ty),
            _ => {}
        }
    }
    fn fields_well_formed(fields: &[Field]) {
        let names: BTreeSet<&str> = fields.iter().map(|f| f.name).collect();
        assert_eq!(names.len(), fields.len(), "a field listed twice");
        assert!(!names.contains("type"));
        fields.iter().for_each(|f| walk(&f.ty));
    }
    for spec in COMMANDS {
        fields_well_formed(spec.fields);
    }
    for def in DEFS {
        walk(&def.ty);
    }
}
