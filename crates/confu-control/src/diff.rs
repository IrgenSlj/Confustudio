//! What a change does to the saved document: each path whose value differs,
//! with the value before and after. Arrays compare by position.

use alloc::format;
use alloc::string::{String, ToString};
use alloc::vec::Vec;

use confu_json::Value;

/// The most paths one preview lists.
pub(crate) const MAX_CHANGES: usize = 128;

/// The differences from `before` to `after`, at most [`MAX_CHANGES`], and
/// whether there were more.
pub(crate) fn diff(before: &Value, after: &Value) -> (Vec<Value>, bool) {
    let mut out = Vec::new();
    let complete = walk("", Some(before), Some(after), &mut out);
    (out, !complete)
}

/// Adds the differences under `path`; false once the list is full.
fn walk(path: &str, a: Option<&Value>, b: Option<&Value>, out: &mut Vec<Value>) -> bool {
    let below = |key: &str| match path {
        "" => key.to_string(),
        path => format!("{path}.{key}"),
    };
    match (a, b) {
        (Some(Value::Object(x)), Some(Value::Object(y))) => {
            x.iter()
                .all(|(key, v)| walk(&below(key), Some(v), find(y, key), out))
                && y.iter()
                    .filter(|(key, _)| find(x, key).is_none())
                    .all(|(key, w)| walk(&below(key), None, Some(w), out))
        }
        (Some(Value::Array(x)), Some(Value::Array(y))) => {
            (0..x.len().max(y.len())).all(|i| walk(&below(&i.to_string()), x.get(i), y.get(i), out))
        }
        (a, b) if a == b => true,
        (a, b) => {
            if out.len() == MAX_CHANGES {
                return false;
            }
            let mut entry = Vec::from([("path".to_string(), Value::from(path))]);
            entry.extend(a.map(|a| ("before".to_string(), a.clone())));
            entry.extend(b.map(|b| ("after".to_string(), b.clone())));
            out.push(Value::Object(entry));
            true
        }
    }
}

fn find<'a>(fields: &'a [(String, Value)], key: &str) -> Option<&'a Value> {
    fields.iter().find(|(k, _)| k == key).map(|(_, v)| v)
}

#[cfg(test)]
mod tests {
    use super::*;

    fn json(text: &str) -> Value {
        confu_json::parse(text).unwrap()
    }

    #[test]
    fn lists_changed_added_and_removed_paths() {
        let before = json(r#"{"a":1,"b":{"c":[1,2,3]},"d":true}"#);
        let after = json(r#"{"a":2,"b":{"c":[1,5]},"e":null}"#);
        let (changes, more) = diff(&before, &after);
        assert!(!more);
        let text: Vec<String> = changes.iter().map(|c| c.to_string()).collect();
        assert_eq!(
            text,
            [
                r#"{"path":"a","before":1,"after":2}"#,
                r#"{"path":"b.c.1","before":2,"after":5}"#,
                r#"{"path":"b.c.2","before":3}"#,
                r#"{"path":"d","before":true}"#,
                r#"{"path":"e","after":null}"#,
            ]
        );
    }

    #[test]
    fn stops_at_the_cap() {
        let before = Value::Array((0..300).map(|i| Value::from(i as f64)).collect());
        let after = Value::Array((0..300).map(|i| Value::from(-(i as f64) - 1.0)).collect());
        let (changes, more) = diff(&before, &after);
        assert_eq!(changes.len(), MAX_CHANGES);
        assert!(more);
        assert!(diff(&before, &before).0.is_empty());
    }
}
