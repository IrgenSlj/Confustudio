//! The command reference in Markdown, generated from the registry as the
//! schema is, so neither can drift from what [`super::check`] checks.

use alloc::format;
use alloc::string::{String, ToString};
use alloc::vec::Vec;
use core::fmt::{self, Write};

use confu_sdk::Family;

use super::{COMMANDS, DEFS, Def, Field, Key, MAX_DEPTH, Type, Undo, VERSION, shape_name, show};
use crate::project::TRACK_COLOURS;

/// The reference: every command and shared shape, each field with its
/// type, range and unit.
pub fn reference() -> String {
    let mut out = String::new();
    // Writing to a `String` cannot fail.
    let _ = write(&mut out);
    out
}

fn write(out: &mut String) -> fmt::Result {
    writeln!(out, "# Commands\n")?;
    writeln!(
        out,
        "Generated from the command registry by `confu commands docs`: do not edit. \
         [commands.schema.json](../tests/protocol/commands.schema.json) states the same \
         rules as JSON Schema.\n"
    )?;
    writeln!(
        out,
        "A client changes a song by sending commands: JSON objects whose `type` names \
         the command. Registry version {VERSION}.\n"
    )?;
    writeln!(out, "- An optional field may be absent or `null`.")?;
    writeln!(
        out,
        "- Ranges bound what a client sends. A song may hold values outside them, and undo \
         and scene recall restore those."
    )?;
    writeln!(
        out,
        "- A param value or lock must lie in the param's range, from its module's \
         descriptor, unless it is the value already in place. Params depend on the block, \
         so applying the command checks this."
    )?;
    writeln!(out, "- IDs are whole numbers from 0 to {}.", u32::MAX)?;
    writeln!(out, "- Batches nest at most {MAX_DEPTH} deep.\n")?;

    writeln!(out, "| Undo | How history undoes it |\n|---|---|")?;
    for undo in Undo::ALL {
        writeln!(out, "| {} | {} |", undo.name(), undo.doc())?;
    }
    writeln!(out, "\n| Command | Undo | What it does |\n|---|---|---|")?;
    for spec in COMMANDS {
        let anchor = spec.name.to_lowercase();
        writeln!(
            out,
            "| [`{}`](#{anchor}) | {} | {} |",
            spec.name,
            spec.undo.name(),
            spec.doc
        )?;
    }
    for spec in COMMANDS {
        writeln!(
            out,
            "\n## `{}`\n\n{} Undo: {}.",
            spec.name,
            spec.doc,
            spec.undo.name()
        )?;
        table(out, &rows(spec.fields))?;
    }

    writeln!(out, "\n## Shapes")?;
    DEFS.iter().try_for_each(|def| shape(out, def))?;

    writeln!(out, "\n## Modules\n\n| Family | Module IDs |\n|---|---|")?;
    for family in families() {
        let ids: Vec<String> = crate::project::project_descriptors()
            .filter(|d| d.block.family == family)
            .map(|d| format!("`{}`", d.id))
            .collect();
        writeln!(out, "| {} | {} |", family.as_str(), ids.join(", "))?;
    }
    Ok(())
}

fn shape(out: &mut String, def: &'static Def) -> fmt::Result {
    writeln!(out, "\n### {}\n\n{}", def.name, def.doc)?;
    match &def.ty {
        Type::Object(fields) => table(out, &rows(fields)),
        Type::Either(shapes) => {
            for shape in *shapes {
                let (tag, rest) = shape.split_first().expect("a shape has a field");
                writeln!(out, "\n**`{}`: {}**: {}", tag.name, text(&tag.ty), tag.doc)?;
                if rest.is_empty() {
                    writeln!(out, "\nNo other fields.")?;
                } else {
                    table(out, &rows(rest))?;
                }
            }
            Ok(())
        }
        ty => writeln!(out, "\nType: {}.", text(ty)),
    }
}

/// One row of a field table.
struct Row {
    path: String,
    ty: String,
    doc: &'static str,
}

fn table(out: &mut String, rows: &[Row]) -> fmt::Result {
    if rows.is_empty() {
        return writeln!(out, "\nNo fields.");
    }
    writeln!(out, "\n| Field | Type | Meaning |\n|---|---|---|")?;
    rows.iter()
        .try_for_each(|row| writeln!(out, "| `{}` | {} | {} |", row.path, row.ty, row.doc))
}

fn rows(fields: &'static [Field]) -> Vec<Row> {
    let mut rows = Vec::new();
    for f in fields {
        add(&mut rows, f.name.to_string(), f);
    }
    rows
}

/// The row of `f` at `path`, then rows for the fields inside it: an
/// object's, a list of objects' (`path[].field`), or each shape's.
fn add(rows: &mut Vec<Row>, path: String, f: &'static Field) {
    let optional = if f.required { "" } else { " (optional)" };
    rows.push(Row {
        path: path.clone(),
        ty: format!("{}{optional}", text(&f.ty)),
        doc: f.doc,
    });
    let (inner, path) = match &f.ty {
        Type::List { item, .. } => (*item, format!("{path}[]")),
        ty => (ty, path),
    };
    let inner = match inner {
        Type::Nullable(inner) => inner,
        ty => ty,
    };
    let fields: Vec<&'static Field> = match inner {
        Type::Object(fields) => fields.iter().collect(),
        Type::Either(shapes) => shapes.iter().flat_map(|s| s.iter()).collect(),
        _ => Vec::new(),
    };
    for f in fields {
        add(rows, format!("{path}.{}", f.name), f);
    }
}

fn quoted(s: &str) -> String {
    format!("`\"{s}\"`")
}

/// `a`, `b` or `c`.
fn either(items: &[String]) -> String {
    match items {
        [] => String::new(),
        [one] => one.clone(),
        [rest @ .., last] => format!("{} or {last}", rest.join(", ")),
    }
}

fn with_unit(text: String, unit: &str) -> String {
    if unit.is_empty() {
        text
    } else {
        format!("{text} {unit}")
    }
}

/// How a type reads in a table.
fn text(ty: &Type) -> String {
    match ty {
        Type::Bool => String::from("boolean"),
        Type::True => String::from("`true`"),
        Type::Number {
            min,
            max,
            below,
            unit,
        } => {
            let range = match (min.is_finite(), max.is_finite()) {
                (true, true) => {
                    let close = if *below { ")" } else { "]" };
                    format!("number in [{}, {}{close}", show(*min), show(*max))
                }
                (true, false) => format!("number ≥ {}", show(*min)),
                (false, true) if *below => format!("number < {}", show(*max)),
                (false, true) => format!("number ≤ {}", show(*max)),
                (false, false) => String::from("number"),
            };
            with_unit(range, unit)
        }
        Type::Id => String::from("ID"),
        Type::Integer {
            min,
            max,
            step,
            unit,
        } => {
            let text = with_unit(format!("integer in [{min}, {max}]"), unit);
            match step {
                1 => text,
                step => format!("{text}, a multiple of {step}"),
            }
        }
        Type::Among(values) => {
            let values: Vec<String> = values.iter().map(i64::to_string).collect();
            format!("integer, one of {}", values.join(", "))
        }
        Type::Text { min, max } => format!("text of {min} to {max} characters"),
        Type::Hash => String::from("SHA-256 as 64 lowercase hex digits"),
        Type::Choice(choices) => {
            let choices: Vec<String> = choices.iter().map(|c| quoted(c)).collect();
            either(&choices)
        }
        Type::Literal(literal) => quoted(literal),
        Type::Colour => {
            let mut names: Vec<String> = TRACK_COLOURS.iter().map(|c| quoted(c)).collect();
            names.push(String::from("a lowercase `\"#rrggbb\"`"));
            format!("colour: {}", either(&names))
        }
        Type::Module(family) => format!("[{} module](#modules)", family.as_str()),
        Type::Param => String::from("param ID"),
        Type::Nullable(inner) => format!("{} or `null`", text(inner)),
        Type::List { item, min, max } => {
            let count = match (*min, *max) {
                (0, None) => String::from("any number"),
                (0, Some(max)) => format!("at most {max}"),
                (min, None) => format!("at least {min}"),
                (min, Some(max)) if min == max => format!("exactly {min}"),
                (min, Some(max)) => format!("{min} to {max}"),
            };
            format!("list: {count} × {}", text(item))
        }
        Type::Tuple(types) => {
            let items: Vec<String> = types.iter().map(text).collect();
            format!("tuple ({})", items.join("; "))
        }
        Type::Any(types) => either(&types.iter().map(text).collect::<Vec<_>>()),
        Type::Object(_) => String::from("object"),
        Type::Either(shapes) => {
            let names: Vec<String> = shapes
                .iter()
                .map(|shape| match shape[0].ty {
                    Type::Literal(_) => quoted(shape_name(shape)),
                    _ => {
                        let keys: Vec<String> =
                            shape.iter().map(|f| format!("`{}`", f.name)).collect();
                        keys.join(" and ")
                    }
                })
                .collect();
            format!("object with one of: {}", names.join(" · "))
        }
        Type::Map { key, value, max } => {
            let key = match key {
                Key::Id => "ID",
                Key::Param => "param ID",
            };
            let most = max.map_or(String::new(), |max| format!(", at most {max} entries"));
            format!("map: {key} → {}{most}", text(value))
        }
        Type::Def(def) => format!("[{}](#{})", def.name, def.name),
        Type::Command => String::from("[command](#commands)"),
    }
}

/// The families of the modules commands name, in registry order.
fn families() -> Vec<Family> {
    fn visit(ty: &Type, found: &mut Vec<Family>) {
        match ty {
            Type::Module(family) if !found.contains(family) => found.push(*family),
            Type::Nullable(inner) | Type::List { item: inner, .. } => visit(inner, found),
            Type::Map { value, .. } => visit(value, found),
            Type::Tuple(types) | Type::Any(types) => types.iter().for_each(|t| visit(t, found)),
            Type::Object(fields) => fields.iter().for_each(|f| visit(&f.ty, found)),
            Type::Either(shapes) => shapes
                .iter()
                .flat_map(|s| s.iter())
                .for_each(|f| visit(&f.ty, found)),
            _ => {}
        }
    }
    let mut found = Vec::new();
    for spec in COMMANDS {
        spec.fields.iter().for_each(|f| visit(&f.ty, &mut found));
    }
    DEFS.iter().for_each(|def| visit(&def.ty, &mut found));
    found
}

#[cfg(test)]
mod tests {
    use alloc::collections::BTreeSet;
    use alloc::string::String;

    use super::super::{COMMANDS, DEFS, Field, Type, schema};
    use super::reference;

    /// C4: the checked-in schema and reference are what the registry
    /// generates. After changing the registry, regenerate them:
    /// `cargo run -p confu-cli -- commands schema > tests/protocol/commands.schema.json`
    /// and `cargo run -p confu-cli -- commands docs > docs/COMMANDS.md`.
    #[test]
    fn pattern_c4_the_schema_and_reference_are_generated() {
        let stored = include_str!("../../../../tests/protocol/commands.schema.json");
        assert!(
            schema().pretty() + "\n" == stored,
            "tests/protocol/commands.schema.json is stale: run `confu commands schema`"
        );
        let stored = include_str!("../../../../docs/COMMANDS.md");
        assert!(
            reference() == stored,
            "docs/COMMANDS.md is stale: run `confu commands docs`"
        );
    }

    /// The reference's names are its anchors: no command shares a name
    /// with a shape, and no text would break a table row.
    #[test]
    fn the_reference_reads_as_tables() {
        let mut anchors = BTreeSet::new();
        for name in COMMANDS
            .iter()
            .map(|s| s.name.to_lowercase())
            .chain(DEFS.iter().map(|d| String::from(d.name)))
            .chain(["commands", "shapes", "modules"].map(String::from))
        {
            assert!(anchors.insert(name.clone()), "two headings named {name}");
        }
        fn check(fields: &[Field]) {
            for f in fields {
                assert!(!f.doc.contains(['|', '\n']), "{}: {}", f.name, f.doc);
                match &f.ty {
                    Type::Object(fields)
                    | Type::List {
                        item: Type::Object(fields),
                        ..
                    } => check(fields),
                    Type::Either(shapes) => shapes.iter().for_each(|s| check(s)),
                    _ => {}
                }
            }
        }
        for spec in COMMANDS {
            assert!(!spec.doc.contains(['|', '\n']), "{}", spec.name);
            check(spec.fields);
        }
        for def in DEFS {
            assert!(!def.doc.contains(['|', '\n']), "{}", def.name);
            match &def.ty {
                Type::Object(fields) => check(fields),
                Type::Either(shapes) => shapes.iter().for_each(|s| check(s)),
                _ => {}
            }
        }
        let text = reference();
        assert!(text.ends_with('\n') && !text.ends_with("\n\n"));
    }
}
