//! Framing and the envelope: one JSON object per line each way, and a
//! strict reader for the `params` of a method.

use alloc::format;
use alloc::string::{String, ToString};
use alloc::vec;
use alloc::vec::Vec;

use confu_json::Value;

use crate::{Code, Error};

/// The longest request line, in bytes.
pub const MAX_REQUEST: usize = 1 << 20;
/// The longest reply line, in bytes. Larger data moves by reference.
pub const MAX_REPLY: usize = 8 << 20;
/// The longest string field, in bytes.
pub const MAX_STRING: usize = 4096;
/// The longest string `id`, in bytes.
pub const MAX_ID: usize = 64;
/// The most commands in one batch.
pub const MAX_BATCH: usize = 256;

/// The largest integer every JSON reader holds exactly.
pub(crate) const MAX_SAFE: f64 = 9_007_199_254_740_991.0;

/// A request whose envelope is well formed.
pub(crate) struct Request {
    pub id: Value,
    pub method: String,
    pub params: Vec<(String, Value)>,
}

/// Reads a request line. A refusal carries the id when the line had a
/// usable one, and `null` otherwise.
pub(crate) fn request(line: &str) -> Result<Request, (Value, Error)> {
    if line.len() > MAX_REQUEST {
        return Err((Value::Null, too_large("request", MAX_REQUEST)));
    }
    let value =
        confu_json::parse(line).map_err(|e| (Value::Null, Error::new(Code::ParseError, e)))?;
    let Value::Object(fields) = value else {
        return Err((Value::Null, Error::params("", "a request is a JSON object")));
    };
    let id = match field(&fields, "id") {
        Some(id @ Value::String(s)) if s.len() <= MAX_ID => id.clone(),
        Some(id @ Value::Number(n)) if n.fract() == 0.0 && n.abs() <= MAX_SAFE => id.clone(),
        Some(_) => {
            return Err((
                Value::Null,
                Error::params(
                    "id",
                    format!("an integer, or a string of at most {MAX_ID} bytes"),
                ),
            ));
        }
        None => return Err((Value::Null, Error::params("id", "missing"))),
    };
    let refuse = |e| Err((id.clone(), e));
    if let Some((key, _)) = fields
        .iter()
        .find(|(key, _)| !matches!(key.as_str(), "id" | "method" | "params"))
    {
        return refuse(Error::params(key, "not a request field"));
    }
    let method = match field(&fields, "method") {
        Some(Value::String(method)) => method.clone(),
        Some(_) => return refuse(Error::params("method", "a string")),
        None => return refuse(Error::params("method", "missing")),
    };
    let params = match field(&fields, "params") {
        Some(Value::Object(params)) => params.clone(),
        Some(_) => return refuse(Error::params("params", "an object")),
        None => return refuse(Error::params("params", "missing: send {} for none")),
    };
    Ok(Request { id, method, params })
}

/// The reply line to request `id`. A reply over [`MAX_REPLY`] is replaced
/// by a `too_large` error.
pub(crate) fn reply(id: &Value, outcome: Result<Value, Error>) -> String {
    let line = |ok: bool, key: &str, value: Value| {
        Value::Object(vec![
            ("id".to_string(), id.clone()),
            ("ok".to_string(), Value::Bool(ok)),
            (key.to_string(), value),
        ])
        .to_string()
    };
    let text = match outcome {
        Ok(result) => line(true, "result", result),
        Err(e) => line(false, "error", e.to_value()),
    };
    if text.len() <= MAX_REPLY {
        return text;
    }
    line(false, "error", too_large("reply", MAX_REPLY).to_value())
}

pub(crate) fn too_large(limit: &str, bytes: usize) -> Error {
    Error::new(Code::TooLarge, format!("the {limit} exceeds {bytes} bytes"))
        .detail("limit", limit)
        .detail("bytes", bytes as f64)
}

fn field<'a>(fields: &'a [(String, Value)], key: &str) -> Option<&'a Value> {
    fields.iter().find(|(k, _)| k == key).map(|(_, v)| v)
}

/// A method's `params`, holding only the keys the method reads.
pub(crate) struct Params<'a> {
    fields: &'a [(String, Value)],
}

impl<'a> Params<'a> {
    /// The params, refusing any key not in `keys`.
    pub fn new(fields: &'a [(String, Value)], keys: &[&str]) -> Result<Self, Error> {
        match fields.iter().find(|(key, _)| !keys.contains(&key.as_str())) {
            Some((key, _)) => {
                let there = match keys {
                    [] => "none".to_string(),
                    keys => format!("`{}`", keys.join("`, `")),
                };
                let message = format!("not a field of this method. Its fields: {there}");
                Err(Error::params(key, message))
            }
            None => Ok(Self { fields }),
        }
    }

    /// The params, whatever keys they hold: another reader refuses those
    /// its method does not take.
    pub fn some(fields: &'a [(String, Value)]) -> Self {
        Self { fields }
    }

    pub fn get(&self, key: &str) -> Option<&'a Value> {
        field(self.fields, key)
    }

    /// `expectedRevision`, which every change must carry.
    pub fn revision(&self) -> Result<u64, Error> {
        self.integer("expectedRevision", MAX_SAFE as u64)?
            .ok_or_else(|| {
                Error::params(
                    "expectedRevision",
                    "missing: every change names the revision it was made against",
                )
            })
    }

    /// A non-negative integer up to `max`.
    pub fn integer(&self, key: &str, max: u64) -> Result<Option<u64>, Error> {
        match self.get(key) {
            None => Ok(None),
            Some(Value::Number(n)) if n.fract() == 0.0 && *n >= 0.0 => {
                if *n > max as f64 {
                    return Err(Error::new(Code::OutOfRange, format!("at most {max}")).at(key));
                }
                Ok(Some(*n as u64))
            }
            Some(_) => Err(Error::params(key, "a non-negative integer")),
        }
    }

    /// A finite number.
    pub fn number(&self, key: &str) -> Result<Option<f64>, Error> {
        match self.get(key) {
            None => Ok(None),
            Some(Value::Number(n)) => Ok(Some(*n)),
            Some(_) => Err(Error::params(key, "a number")),
        }
    }

    /// Yes or no.
    pub fn flag(&self, key: &str) -> Result<Option<bool>, Error> {
        match self.get(key) {
            None => Ok(None),
            Some(Value::Bool(b)) => Ok(Some(*b)),
            Some(_) => Err(Error::params(key, "true or false")),
        }
    }

    /// Text of at most [`MAX_STRING`] bytes, with no control characters.
    pub fn string(&self, key: &str) -> Result<Option<&'a str>, Error> {
        match self.get(key) {
            None => Ok(None),
            Some(Value::String(s)) => {
                if s.len() > MAX_STRING {
                    return Err(Error::new(
                        Code::OutOfRange,
                        format!("at most {MAX_STRING} bytes"),
                    )
                    .at(key));
                }
                if s.chars().any(char::is_control) {
                    return Err(Error::params(key, "no control characters"));
                }
                Ok(Some(s))
            }
            Some(_) => Err(Error::params(key, "a string")),
        }
    }

    /// A required field.
    pub fn need<T>(key: &str, value: Option<T>) -> Result<T, Error> {
        value.ok_or_else(|| Error::params(key, "missing"))
    }
}
