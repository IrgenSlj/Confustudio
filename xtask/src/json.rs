//! Typed reads of `confu_json` values: the repository's JSON files and
//! `cargo metadata`. Unknown keys are ignored, as other tools add some.

use crate::{Result, root};
pub use confu_json::Value;

/// Reads and parses a JSON file under the root.
pub fn read(path: &str) -> Result<Value> {
    let text = std::fs::read_to_string(root().join(path)).map_err(|e| format!("{path}: {e}"))?;
    confu_json::parse(&text).map_err(|e| format!("{path}: {e}"))
}

/// Parses the JSON a command printed.
pub fn parse(bytes: &[u8]) -> Result<Value> {
    let text = std::str::from_utf8(bytes).map_err(|e| e.to_string())?;
    confu_json::parse(text)
}

/// An object of `fields`, in order.
pub fn object(fields: impl IntoIterator<Item = (&'static str, Value)>) -> Value {
    Value::Object(
        fields
            .into_iter()
            .map(|(k, v)| (k.to_string(), v))
            .collect(),
    )
}

/// Typed field access; an error names the key.
pub trait Fields {
    fn field(&self, key: &str) -> Result<&Value>;

    fn text(&self, key: &str) -> Result<String> {
        self.field(key)?
            .as_str()
            .map(str::to_string)
            .ok_or_else(|| format!("`{key}` is not a string"))
    }

    /// A string, or `None` when the key is missing or `null`.
    fn maybe_text(&self, key: &str) -> Result<Option<String>> {
        match self.field(key) {
            Err(_) | Ok(Value::Null) => Ok(None),
            Ok(_) => self.text(key).map(Some),
        }
    }

    fn list(&self, key: &str) -> Result<&[Value]> {
        self.field(key)?
            .as_array()
            .ok_or_else(|| format!("`{key}` is not an array"))
    }

    fn texts(&self, key: &str) -> Result<Vec<String>> {
        self.list(key)?
            .iter()
            .map(|v| {
                v.as_str()
                    .map(str::to_string)
                    .ok_or_else(|| format!("`{key}` holds a non-string"))
            })
            .collect()
    }

    fn flag(&self, key: &str) -> Result<bool> {
        match self.field(key)? {
            Value::Bool(b) => Ok(*b),
            _ => Err(format!("`{key}` is not a boolean")),
        }
    }

    fn count(&self, key: &str) -> Result<u64> {
        self.field(key)?
            .as_f64()
            .filter(|n| n.fract() == 0.0 && *n >= 0.0 && *n < 2f64.powi(53))
            .map(|n| n as u64)
            .ok_or_else(|| format!("`{key}` is not a whole number"))
    }
}

impl Fields for Value {
    fn field(&self, key: &str) -> Result<&Value> {
        self.get(key).ok_or_else(|| format!("missing `{key}`"))
    }
}
