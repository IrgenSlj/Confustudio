//! The registry as JSON Schema (draft 2020-12), for validators, code
//! generators and the assistant's tools. It accepts what [`super::check`]
//! accepts, except two rules a schema cannot state: how deep batches nest,
//! and param ranges, which depend on the block a command names.

use alloc::format;
use alloc::string::{String, ToString};
use alloc::vec;
use alloc::vec::Vec;

use confu_json::Value;

use super::{COMMANDS, DEFS, Field, Key, MAX_DEPTH, Spec, Type, VERSION};
use crate::project::TRACK_COLOURS;

/// The JSON Schema dialect.
pub const DIALECT: &str = "https://json-schema.org/draft/2020-12/schema";

/// Text with no control character: none of Unicode category Cc, which is
/// what [`char::is_control`] tests.
const NO_CONTROLS: &str = "^[^\\u0000-\\u001f\\u007f-\\u009f]*$";
const HASH: &str = "^[0-9a-f]{64}$";
const HEX_COLOUR: &str = "^#[0-9a-f]{6}$";

type Keywords = Vec<(String, Value)>;

/// The schema of a command: one of the registry's commands, each a closed
/// object; shared shapes are in `$defs` under their names.
pub fn schema() -> Value {
    let mut defs: Keywords = COMMANDS
        .iter()
        .map(|spec| (spec.name.to_string(), command(spec)))
        .collect();
    defs.extend(DEFS.iter().map(|def| {
        (
            def.name.to_string(),
            described(of(&def.ty), def.doc, &def.ty),
        )
    }));
    let description = format!(
        "A command a client sends to edit a song, registry version {VERSION}. Batches nest at \
         most {MAX_DEPTH} deep. A param value or lock must also lie in the param's range unless \
         it is the value already in place; params depend on the block, so applying the \
         command checks this."
    );
    Value::Object(vec![
        kw("$schema", DIALECT),
        kw("title", "Command"),
        kw("description", description),
        kw(
            "oneOf",
            COMMANDS
                .iter()
                .map(|spec| reference(spec.name))
                .collect::<Vec<_>>(),
        ),
        kw("$defs", Value::Object(defs)),
    ])
}

/// The schema of one command, standing alone: its fields, and the shared
/// shapes it uses in `$defs`. A batch's commands are any command; this
/// schema leaves them open (each is checked against its own).
pub fn command_schema(spec: &Spec) -> Value {
    let Value::Object(mut keywords) = command(spec) else {
        unreachable!("a command is an object")
    };
    let mut used: Vec<&'static str> = Vec::new();
    for keyword in &mut keywords {
        refs(&mut keyword.1, &mut used);
    }
    let mut i = 0;
    while let Some(&name) = used.get(i) {
        let def = DEFS
            .iter()
            .find(|def| def.name == name)
            .expect("refs name defs");
        refs(&mut of_def(def), &mut used);
        i += 1;
    }
    confu_json::few::sort(&mut used);
    keywords.insert(0, kw("$schema", DIALECT));
    if !used.is_empty() {
        let defs = used
            .iter()
            .map(|name| {
                let def = DEFS
                    .iter()
                    .find(|def| def.name == *name)
                    .expect("refs name defs");
                let mut value = of_def(def);
                refs(&mut value, &mut Vec::new());
                (name.to_string(), value)
            })
            .collect();
        keywords.push(kw("$defs", Value::Object(defs)));
    }
    Value::Object(keywords)
}

fn of_def(def: &super::Def) -> Value {
    described(of(&def.ty), def.doc, &def.ty)
}

/// Collects the shared shapes `value` refers to into `used`, and opens a
/// reference to any command.
fn refs(value: &mut Value, used: &mut Vec<&'static str>) {
    match value {
        Value::Object(keywords) => {
            if let Some(i) = keywords.iter().position(|(key, _)| key == "$ref") {
                let target = keywords[i].1.as_str().unwrap_or_default();
                if target == "#" {
                    keywords[i] = kw("type", "object");
                    keywords.push(kw("description", "Any command, checked as its own."));
                } else if let Some(def) = DEFS
                    .iter()
                    .find(|def| target.strip_prefix("#/$defs/") == Some(def.name))
                    && !used.contains(&def.name)
                {
                    used.push(def.name);
                }
                return;
            }
            for (_, v) in keywords {
                refs(v, used);
            }
        }
        Value::Array(items) => items.iter_mut().for_each(|v| refs(v, used)),
        _ => {}
    }
}

fn kw(key: &str, value: impl Into<Value>) -> (String, Value) {
    (key.to_string(), value.into())
}

fn reference(name: &str) -> Value {
    Value::Object(vec![kw("$ref", format!("#/$defs/{name}"))])
}

fn command(spec: &Spec) -> Value {
    let mut keywords = vec![kw("description", spec.doc)];
    keywords.extend(closed(Some(spec.name), spec.fields));
    Value::Object(keywords)
}

/// An object with exactly `fields`, and a `type` equal to `tag` when given.
fn closed(tag: Option<&str>, fields: &[Field]) -> Keywords {
    let mut properties: Keywords = tag
        .map(|tag| kw("type", Value::Object(vec![kw("const", tag)])))
        .into_iter()
        .collect();
    properties.extend(fields.iter().map(|f| (f.name.to_string(), field(f))));
    let required: Vec<Value> = tag
        .map(|_| "type")
        .into_iter()
        .chain(fields.iter().filter(|f| f.required).map(|f| f.name))
        .map(Value::from)
        .collect();
    let mut keywords = vec![
        kw("type", "object"),
        kw("properties", Value::Object(properties)),
    ];
    if !required.is_empty() {
        keywords.push(kw("required", required));
    }
    keywords.push(kw("additionalProperties", false));
    keywords
}

/// A field's schema: its type, `null` too when it is optional, and its doc.
fn field(f: &Field) -> Value {
    let keywords = if f.required || matches!(f.ty, Type::Nullable(_)) {
        of(&f.ty)
    } else {
        nullable(of(&f.ty))
    };
    described(keywords, f.doc, &f.ty)
}

/// `keywords` led by a description: `doc`, then the unit of `ty`, if any.
fn described(mut keywords: Keywords, doc: &str, ty: &Type) -> Value {
    let text = match (doc, unit(ty)) {
        (doc, "") => doc.to_string(),
        ("", unit) => format!("In {unit}."),
        (doc, unit) => format!("{doc} In {unit}."),
    };
    if !text.is_empty() {
        keywords.insert(0, kw("description", text));
    }
    Value::Object(keywords)
}

/// An item or entry: its type, and its unit, if any, as its description.
fn item(ty: &Type) -> Value {
    described(of(ty), "", ty)
}

fn unit(ty: &Type) -> &'static str {
    match ty {
        Type::Number { unit, .. } | Type::Integer { unit, .. } => unit,
        Type::Nullable(inner) => unit(inner),
        _ => "",
    }
}

fn nullable(inner: Keywords) -> Keywords {
    let null = Value::Object(vec![kw("type", "null")]);
    vec![kw("anyOf", vec![Value::Object(inner), null])]
}

fn number(n: f64) -> Value {
    Value::Number(n)
}

fn integer(min: i64, max: i64, step: i64) -> Keywords {
    let mut keywords = vec![
        kw("type", "integer"),
        kw("minimum", number(min as f64)),
        kw("maximum", number(max as f64)),
    ];
    if step > 1 {
        keywords.push(kw("multipleOf", number(step as f64)));
    }
    keywords
}

fn strings(items: &[&str]) -> Value {
    Value::Array(items.iter().map(|&s| Value::from(s)).collect())
}

/// The keywords of a type.
fn of(ty: &Type) -> Keywords {
    match ty {
        Type::Bool => vec![kw("type", "boolean")],
        Type::True => vec![kw("const", true)],
        Type::Number {
            min, max, below, ..
        } => {
            let mut keywords = vec![kw("type", "number")];
            if min.is_finite() {
                keywords.push(kw("minimum", number(*min)));
            }
            if max.is_finite() {
                let bound = if *below {
                    "exclusiveMaximum"
                } else {
                    "maximum"
                };
                keywords.push(kw(bound, number(*max)));
            }
            keywords
        }
        Type::Id => integer(0, u32::MAX.into(), 1),
        Type::Integer { min, max, step, .. } => integer(*min, *max, *step),
        Type::Among(values) => vec![kw(
            "enum",
            values.iter().map(|&v| number(v as f64)).collect::<Vec<_>>(),
        )],
        Type::Text { min, max } => vec![
            kw("type", "string"),
            kw("minLength", number(*min as f64)),
            kw("maxLength", number(*max as f64)),
            kw("pattern", NO_CONTROLS),
        ],
        Type::Hash => vec![kw("type", "string"), kw("pattern", HASH)],
        Type::Choice(choices) => vec![kw("enum", strings(choices))],
        Type::Literal(literal) => vec![kw("const", *literal)],
        Type::Colour => {
            let palette = Value::Object(vec![kw("enum", strings(&TRACK_COLOURS))]);
            let hex = Value::Object(vec![kw("type", "string"), kw("pattern", HEX_COLOUR)]);
            vec![kw("anyOf", vec![palette, hex])]
        }
        Type::Module(family) => {
            let ids: Vec<&str> = crate::project::project_descriptors()
                .filter(|d| d.block.family == *family)
                .map(|d| d.id)
                .collect();
            vec![kw("enum", strings(&ids))]
        }
        Type::Param => vec![kw("type", "string"), kw("minLength", number(1.0))],
        Type::Nullable(inner) => nullable(of(inner)),
        Type::List {
            item: each,
            min,
            max,
        } => {
            let mut keywords = vec![kw("type", "array"), kw("items", item(each))];
            if *min > 0 {
                keywords.push(kw("minItems", number(*min as f64)));
            }
            if let Some(max) = max {
                keywords.push(kw("maxItems", number(*max as f64)));
            }
            keywords
        }
        Type::Any(types) => vec![kw("anyOf", types.iter().map(item).collect::<Vec<_>>())],
        Type::Tuple(types) => vec![
            kw("type", "array"),
            kw("prefixItems", types.iter().map(item).collect::<Vec<_>>()),
            kw("items", false),
            kw("minItems", number(types.len() as f64)),
        ],
        Type::Object(fields) => closed(None, fields),
        Type::Either(shapes) => vec![kw(
            "oneOf",
            shapes
                .iter()
                .map(|shape| Value::Object(closed(None, shape)))
                .collect::<Vec<_>>(),
        )],
        Type::Map { key, value, max } => {
            let names = match key {
                Key::Id => Value::Object(vec![kw("pattern", decimals_up_to(u32::MAX))]),
                Key::Param => Value::Object(vec![kw("minLength", number(1.0))]),
            };
            let mut keywords = vec![
                kw("type", "object"),
                kw("propertyNames", names),
                kw("additionalProperties", item(value)),
            ];
            if let Some(max) = max {
                keywords.push(kw("maxProperties", number(*max as f64)));
            }
            keywords
        }
        Type::Def(def) => vec![kw("$ref", format!("#/$defs/{}", def.name))],
        Type::Command => vec![kw("$ref", "#")],
    }
}

/// A pattern matching the canonical decimals of `0..=max`: no sign, no
/// leading zero. A number with fewer digits than `max` is below it; one
/// with as many is below it when, at the first digit where they differ,
/// its digit is less.
fn decimals_up_to(max: u32) -> String {
    let digits = max.to_string();
    let len = digits.len();
    let free = |n: usize| match n {
        0 => String::new(),
        1 => String::from("[0-9]"),
        n => format!("[0-9]{{{n}}}"),
    };
    let mut choices = vec![String::from("0")];
    if len > 1 {
        choices.push(format!("[1-9][0-9]{{0,{}}}", len - 2));
    }
    for (i, digit) in digits.bytes().enumerate() {
        let least = if i == 0 { b'1' } else { b'0' };
        if digit > least {
            let (low, high) = (char::from(least), char::from(digit - 1));
            let class = if low == high {
                low.to_string()
            } else {
                format!("[{low}-{high}]")
            };
            choices.push(format!("{}{class}{}", &digits[..i], free(len - i - 1)));
        }
    }
    if max > 0 {
        choices.push(digits);
    }
    format!("^({})$", choices.join("|"))
}

#[cfg(test)]
mod tests {
    use alloc::format;
    use alloc::string::{String, ToString};
    use alloc::vec;
    use alloc::vec::Vec;

    use confu_json::Value;

    use super::{command_schema, decimals_up_to, schema};
    use crate::registry::COMMANDS;
    use crate::registry::tests::command_cases;
    use crate::request::tests::samples;

    /// The keywords the generator may write: [`Validator`] checks each.
    const KNOWN: [&str; 26] = [
        "$schema",
        "$defs",
        "$ref",
        "title",
        "description",
        "type",
        "const",
        "enum",
        "minimum",
        "maximum",
        "exclusiveMaximum",
        "multipleOf",
        "minLength",
        "maxLength",
        "pattern",
        "items",
        "prefixItems",
        "minItems",
        "maxItems",
        "properties",
        "required",
        "additionalProperties",
        "propertyNames",
        "maxProperties",
        "anyOf",
        "oneOf",
    ];

    /// A validator for the keywords in [`KNOWN`], as draft 2020-12
    /// defines them, to show the generated schema accepts exactly what the
    /// registry accepts.
    struct Validator<'a> {
        root: &'a Value,
    }

    impl Validator<'_> {
        fn valid(&self, schema: &Value, value: &Value) -> bool {
            match schema {
                Value::Bool(b) => *b,
                Value::Object(keywords) => keywords
                    .iter()
                    .all(|(key, s)| self.keyword(key, s, schema, value)),
                _ => panic!("not a schema: {schema}"),
            }
        }

        fn resolve(&self, pointer: &str) -> &Value {
            match pointer.strip_prefix("#/$defs/") {
                Some(name) => self.root.get("$defs").and_then(|d| d.get(name)),
                None if pointer == "#" => Some(self.root),
                None => None,
            }
            .unwrap_or_else(|| panic!("`{pointer}` does not resolve"))
        }

        fn keyword(&self, key: &str, s: &Value, schema: &Value, value: &Value) -> bool {
            let size = |s: &Value| s.as_f64().unwrap() as usize;
            let bound = |s: &Value| s.as_f64().unwrap();
            match (key, value) {
                ("$schema" | "$defs" | "title" | "description", _) => true,
                ("$ref", _) => self.valid(self.resolve(s.as_str().unwrap()), value),
                ("type", _) => match (s.as_str().unwrap(), value) {
                    ("null", Value::Null)
                    | ("boolean", Value::Bool(_))
                    | ("number", Value::Number(_))
                    | ("string", Value::String(_))
                    | ("array", Value::Array(_))
                    | ("object", Value::Object(_)) => true,
                    ("integer", Value::Number(n)) => n.fract() == 0.0,
                    _ => false,
                },
                ("const", _) => value == s,
                ("enum", _) => s.as_array().unwrap().contains(value),
                ("minimum", Value::Number(n)) => *n >= bound(s),
                ("maximum", Value::Number(n)) => *n <= bound(s),
                ("exclusiveMaximum", Value::Number(n)) => *n < bound(s),
                ("multipleOf", Value::Number(n)) => n % bound(s) == 0.0,
                ("minLength", Value::String(t)) => t.chars().count() >= size(s),
                ("maxLength", Value::String(t)) => t.chars().count() <= size(s),
                ("pattern", Value::String(t)) => Regex::new(s.as_str().unwrap()).matches(t),
                ("items", Value::Array(items)) => {
                    let after = schema
                        .get("prefixItems")
                        .map_or(0, |p| p.as_array().unwrap().len());
                    items.iter().skip(after).all(|i| self.valid(s, i))
                }
                ("prefixItems", Value::Array(items)) => items
                    .iter()
                    .zip(s.as_array().unwrap())
                    .all(|(i, s)| self.valid(s, i)),
                ("minItems", Value::Array(items)) => items.len() >= size(s),
                ("maxItems", Value::Array(items)) => items.len() <= size(s),
                ("properties", Value::Object(entries)) => entries
                    .iter()
                    .all(|(k, v)| s.get(k).is_none_or(|s| self.valid(s, v))),
                ("required", Value::Object(_)) => s
                    .as_array()
                    .unwrap()
                    .iter()
                    .all(|k| value.get(k.as_str().unwrap()).is_some()),
                ("additionalProperties", Value::Object(entries)) => {
                    let named = schema.get("properties");
                    entries
                        .iter()
                        .filter(|(k, _)| named.is_none_or(|p| p.get(k).is_none()))
                        .all(|(_, v)| self.valid(s, v))
                }
                ("propertyNames", Value::Object(entries)) => entries
                    .iter()
                    .all(|(k, _)| self.valid(s, &Value::from(k.as_str()))),
                ("maxProperties", Value::Object(entries)) => entries.len() <= size(s),
                ("anyOf", _) => s.as_array().unwrap().iter().any(|s| self.valid(s, value)),
                ("oneOf", _) => {
                    let passing = s
                        .as_array()
                        .unwrap()
                        .iter()
                        .filter(|s| self.valid(s, value));
                    passing.count() == 1
                }
                (key, _) if KNOWN.contains(&key) => true,
                (key, _) => panic!("the generator wrote `{key}`, which no test checks"),
            }
        }
    }

    /// Every keyword anywhere in `schema` is one [`Validator`] checks.
    fn only_known(schema: &Value) {
        let Value::Object(keywords) = schema else {
            return;
        };
        for (key, s) in keywords {
            assert!(KNOWN.contains(&key.as_str()), "unknown keyword `{key}`");
            match key.as_str() {
                "$defs" | "properties" => s
                    .as_object()
                    .unwrap()
                    .iter()
                    .for_each(|(_, s)| only_known(s)),
                "items" | "additionalProperties" | "propertyNames" => only_known(s),
                "prefixItems" | "anyOf" | "oneOf" => {
                    s.as_array().unwrap().iter().for_each(only_known)
                }
                _ => {}
            }
        }
    }

    /// The regular expressions the schema uses: anchored at both ends;
    /// literals, classes (`[^a-z\u0000]`), groups of alternatives, and the
    /// quantifiers `*`, `{n}` and `{m,n}`.
    struct Regex {
        alternatives: Vec<Vec<Piece>>,
    }

    struct Piece {
        atom: Atom,
        min: usize,
        max: usize,
    }

    enum Atom {
        Char(char),
        Class {
            negated: bool,
            ranges: Vec<(char, char)>,
        },
        Group(Vec<Vec<Piece>>),
    }

    impl Regex {
        fn new(pattern: &str) -> Self {
            let body = pattern
                .strip_prefix('^')
                .and_then(|p| p.strip_suffix('$'))
                .expect("an anchored pattern");
            let chars: Vec<char> = body.chars().collect();
            let mut at = 0;
            let alternatives = alternatives(&chars, &mut at);
            assert_eq!(at, chars.len(), "unparsed pattern {pattern}");
            Self { alternatives }
        }

        fn matches(&self, text: &str) -> bool {
            let chars: Vec<char> = text.chars().collect();
            self.alternatives
                .iter()
                .any(|seq| sequence(seq, &chars, 0, &mut |end| end == chars.len()))
        }
    }

    fn alternatives(chars: &[char], at: &mut usize) -> Vec<Vec<Piece>> {
        let mut all = vec![Vec::new()];
        while let Some(&c) = chars.get(*at) {
            *at += 1;
            let atom = match c {
                ')' => {
                    *at -= 1;
                    break;
                }
                '|' => {
                    all.push(Vec::new());
                    continue;
                }
                '(' => {
                    let inner = alternatives(chars, at);
                    assert_eq!(chars.get(*at), Some(&')'));
                    *at += 1;
                    Atom::Group(inner)
                }
                '[' => class(chars, at),
                '\\' => Atom::Char(escape(chars, at)),
                c => Atom::Char(c),
            };
            let (min, max) = quantifier(chars, at);
            all.last_mut().unwrap().push(Piece { atom, min, max });
        }
        all
    }

    fn escape(chars: &[char], at: &mut usize) -> char {
        let c = chars[*at];
        *at += 1;
        if c != 'u' {
            return c;
        }
        let hex: String = chars[*at..*at + 4].iter().collect();
        *at += 4;
        char::from_u32(u32::from_str_radix(&hex, 16).unwrap()).unwrap()
    }

    fn class(chars: &[char], at: &mut usize) -> Atom {
        let negated = chars[*at] == '^';
        *at += usize::from(negated);
        let mut ranges = Vec::new();
        let next = |at: &mut usize| match chars[*at] {
            '\\' => {
                *at += 1;
                escape(chars, at)
            }
            c => {
                *at += 1;
                c
            }
        };
        while chars[*at] != ']' {
            let low = next(at);
            let high = if chars[*at] == '-' && chars[*at + 1] != ']' {
                *at += 1;
                next(at)
            } else {
                low
            };
            ranges.push((low, high));
        }
        *at += 1;
        Atom::Class { negated, ranges }
    }

    fn quantifier(chars: &[char], at: &mut usize) -> (usize, usize) {
        match chars.get(*at) {
            Some('*') => {
                *at += 1;
                (0, usize::MAX)
            }
            Some('{') => {
                let end = *at + chars[*at..].iter().position(|&c| c == '}').unwrap();
                let inside: String = chars[*at + 1..end].iter().collect();
                *at = end + 1;
                match inside.split_once(',') {
                    Some((min, max)) => (min.parse().unwrap(), max.parse().unwrap()),
                    None => (inside.parse().unwrap(), inside.parse().unwrap()),
                }
            }
            _ => (1, 1),
        }
    }

    /// Whether `pieces` match from `at` to an end that `then` accepts,
    /// trying longer repeats first and backtracking.
    fn sequence(
        pieces: &[Piece],
        text: &[char],
        at: usize,
        then: &mut dyn FnMut(usize) -> bool,
    ) -> bool {
        let Some((first, rest)) = pieces.split_first() else {
            return then(at);
        };
        repeat(first, 0, text, at, &mut |end| {
            sequence(rest, text, end, then)
        })
    }

    fn repeat(
        piece: &Piece,
        count: usize,
        text: &[char],
        at: usize,
        then: &mut dyn FnMut(usize) -> bool,
    ) -> bool {
        let more = count < piece.max
            && atom(&piece.atom, text, at, &mut |end| {
                end > at && repeat(piece, count + 1, text, end, then)
            });
        more || (count >= piece.min && then(at))
    }

    fn atom(atom: &Atom, text: &[char], at: usize, then: &mut dyn FnMut(usize) -> bool) -> bool {
        match atom {
            Atom::Char(c) => text.get(at) == Some(c) && then(at + 1),
            Atom::Class { negated, ranges } => {
                text.get(at).is_some_and(|c| {
                    ranges.iter().any(|(low, high)| (low..=high).contains(&c)) != *negated
                }) && then(at + 1)
            }
            Atom::Group(alternatives) => {
                alternatives.iter().any(|seq| sequence(seq, text, at, then))
            }
        }
    }

    /// C4: the generated schema accepts every value the registry accepts at
    /// its bounds, and refuses every value it refuses there.
    #[test]
    fn pattern_c4_the_schema_agrees_with_the_registry() {
        let root = schema();
        only_known(&root);
        let v = Validator { root: &root };
        for text in samples() {
            let value = confu_json::parse(text).unwrap();
            assert!(v.valid(&root, &value), "refused {text}");
        }
        for spec in COMMANDS {
            let cases = command_cases(spec);
            for value in &cases.ok {
                assert!(v.valid(&root, value), "{}: refused {value}", spec.name);
            }
            for value in &cases.bad {
                assert!(!v.valid(&root, value), "{}: accepted {value}", spec.name);
            }
        }
    }

    /// Each command's own schema stands alone and agrees with the whole
    /// one: every reference resolves inside it, and it accepts and refuses
    /// what the registry does (a batch's commands aside, which it leaves
    /// open).
    #[test]
    fn a_command_schema_stands_alone() {
        for spec in COMMANDS {
            let own = command_schema(spec);
            only_known(&own);
            let v = Validator { root: &own };
            let cases = command_cases(spec);
            for value in &cases.ok {
                assert!(v.valid(&own, value), "{}: refused {value}", spec.name);
            }
            if spec.name != "batch" {
                for value in &cases.bad {
                    assert!(!v.valid(&own, value), "{}: accepted {value}", spec.name);
                }
            }
            let text = own.to_string();
            assert!(!text.contains("\"$ref\":\"#\""), "{}", spec.name);
        }
    }

    /// The ID key pattern matches the canonical decimals of `0..=max` and
    /// nothing else, for maxima of every digit shape and for `u32::MAX`.
    #[test]
    fn id_keys_match_canonical_decimals() {
        let canonical = |text: &str, max: u32| {
            text.parse::<u32>()
                .is_ok_and(|n| n <= max && n.to_string() == text)
        };
        for max in [0, 1, 9, 10, 19, 20, 99, 100, 109, 205, 999, 1000, 4095] {
            let regex = Regex::new(&decimals_up_to(max));
            for n in 0..20_000_u32 {
                for text in [n.to_string(), format!("0{n}")] {
                    assert_eq!(
                        regex.matches(&text),
                        canonical(&text, max),
                        "{text} ≤ {max}"
                    );
                }
            }
        }
        let regex = Regex::new(&decimals_up_to(u32::MAX));
        let edges: Vec<String> = [0_u64, 1, 9, 10, 999_999_999, 1_000_000_000, 4_294_967_295]
            .iter()
            .flat_map(|&n| [n.saturating_sub(1), n, n + 1])
            .chain([
                4_294_967_296,
                4_294_967_300,
                4_300_000_000,
                9_999_999_999,
                10_000_000_000,
            ])
            .map(|n| n.to_string())
            .chain(["", "-1", "+1", "00", "01", "1.0", "1e3", " 1"].map(String::from))
            .collect();
        for text in &edges {
            assert_eq!(regex.matches(text), canonical(text, u32::MAX), "{text}");
        }
    }

    /// The matcher itself, on the other patterns the schema uses.
    #[test]
    fn the_test_matcher_reads_the_schema_patterns() {
        let controls = Regex::new(super::NO_CONTROLS);
        assert!(controls.matches("") && controls.matches("Kick é ✓"));
        for c in ['\u{0}', '\u{1f}', '\u{7f}', '\u{9f}'] {
            assert!(!controls.matches(&format!("a{c}")), "{c:?}");
        }
        assert!(controls.matches("\u{a0}"));
        let hex = Regex::new(super::HEX_COLOUR);
        assert!(hex.matches("#a1b2c3") && !hex.matches("#A1B2C3") && !hex.matches("#a1b2c"));
        let hash = Regex::new(super::HASH);
        assert!(hash.matches(&"0a".repeat(32)) && !hash.matches(&"0a".repeat(31)));
    }
}
