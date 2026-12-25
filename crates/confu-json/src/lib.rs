//! A small JSON reader and writer for songs, patches and commands, with no
//! dependencies, `no_std` (needs `alloc`).
//!
//! - Reading is strict: the RFC 8259 grammar, plus the I-JSON rules
//!   (RFC 7493) that make a document mean one thing to every reader: no
//!   duplicate keys, no unpaired surrogates, no number beyond `f64`.
//! - Writing is what JavaScript's `JSON.stringify` writes, byte for byte.
//!   Objects keep their key order, so a document read and written back
//!   keeps its shape.
//! - [`Value::canonical`] is the RFC 8785 form, with keys sorted, for
//!   hashing and the control protocol.

#![no_std]
#![forbid(unsafe_code)]

extern crate alloc;

pub mod few;

use alloc::borrow::ToOwned;
use alloc::format;
use alloc::string::{String, ToString};
use alloc::vec::Vec;
use core::fmt::{self, Write};

/// A parsed JSON value. Objects keep key order.
#[derive(Clone, Debug, PartialEq)]
pub enum Value {
    /// `null`
    Null,
    /// `true` / `false`
    Bool(bool),
    /// Any number.
    Number(f64),
    /// A string.
    String(String),
    /// An array.
    Array(Vec<Value>),
    /// An object, in source order.
    Object(Vec<(String, Value)>),
}

impl Value {
    /// Indented two spaces a level, as `JSON.stringify(value, null, 2)`
    /// writes it: for files people read and diff.
    pub fn pretty(&self) -> String {
        let mut out = String::new();
        write_pretty(&mut out, self, 0);
        out
    }

    /// The RFC 8785 canonical form: no whitespace, object keys sorted by
    /// their UTF-16 code units at every depth, numbers and strings as
    /// `JSON.stringify` writes them. Equal documents give equal bytes, so
    /// the result can be hashed and compared. Fails on a number JSON cannot
    /// hold and on a duplicate key, which a parsed document never has.
    pub fn canonical(&self) -> Result<String, String> {
        let mut out = String::new();
        write_canonical(&mut out, self)?;
        Ok(out)
    }

    /// Field of an object.
    pub fn get(&self, key: &str) -> Option<&Value> {
        match self {
            Self::Object(fields) => fields.iter().find(|(k, _)| k == key).map(|(_, v)| v),
            _ => None,
        }
    }

    /// The number, if this is one.
    pub fn as_f64(&self) -> Option<f64> {
        match self {
            Self::Number(n) => Some(*n),
            _ => None,
        }
    }

    /// The string, if this is one.
    pub fn as_str(&self) -> Option<&str> {
        match self {
            Self::String(s) => Some(s),
            _ => None,
        }
    }

    /// The elements, if this is an array.
    pub fn as_array(&self) -> Option<&[Value]> {
        match self {
            Self::Array(a) => Some(a),
            _ => None,
        }
    }

    /// The fields, if this is an object.
    pub fn as_object(&self) -> Option<&[(String, Value)]> {
        match self {
            Self::Object(o) => Some(o),
            _ => None,
        }
    }
}

/// Parses a complete JSON document.
pub fn parse(text: &str) -> Result<Value, String> {
    let mut p = Parser {
        bytes: text.as_bytes(),
        pos: 0,
        depth: 0,
    };
    let value = p.value()?;
    p.space();
    if p.pos != p.bytes.len() {
        return Err(p.error("trailing characters"));
    }
    Ok(value)
}

struct Parser<'a> {
    bytes: &'a [u8],
    pos: usize,
    depth: usize,
}

const MAX_DEPTH: usize = 64;

impl Parser<'_> {
    fn error(&self, what: &str) -> String {
        let line = self.bytes[..self.pos.min(self.bytes.len())]
            .iter()
            .filter(|&&b| b == b'\n')
            .count()
            + 1;
        format!("JSON: {what} at line {line}")
    }

    fn space(&mut self) {
        while let Some(b' ' | b'\t' | b'\n' | b'\r') = self.bytes.get(self.pos) {
            self.pos += 1;
        }
    }

    fn eat(&mut self, literal: &str) -> bool {
        if self.bytes[self.pos..].starts_with(literal.as_bytes()) {
            self.pos += literal.len();
            true
        } else {
            false
        }
    }

    fn value(&mut self) -> Result<Value, String> {
        self.space();
        match self.bytes.get(self.pos) {
            Some(b'{') => self.nested(Self::object),
            Some(b'[') => self.nested(Self::array),
            Some(b'"') => self.string().map(Value::String),
            Some(b'-' | b'0'..=b'9') => self.number(),
            _ if self.eat("true") => Ok(Value::Bool(true)),
            _ if self.eat("false") => Ok(Value::Bool(false)),
            _ if self.eat("null") => Ok(Value::Null),
            _ => Err(self.error("expected a value")),
        }
    }

    fn nested(&mut self, f: fn(&mut Self) -> Result<Value, String>) -> Result<Value, String> {
        self.depth += 1;
        if self.depth > MAX_DEPTH {
            return Err(self.error("nesting too deep"));
        }
        let v = f(self);
        self.depth -= 1;
        v
    }

    fn object(&mut self) -> Result<Value, String> {
        self.pos += 1;
        let mut fields = Vec::new();
        self.space();
        if self.eat("}") {
            return Ok(Value::Object(fields));
        }
        loop {
            self.space();
            if self.bytes.get(self.pos) != Some(&b'"') {
                return Err(self.error("expected a key"));
            }
            let key = self.string()?;
            self.space();
            if !self.eat(":") {
                return Err(self.error("expected `:`"));
            }
            fields.push((key, self.value()?));
            self.space();
            if self.eat("}") {
                return match duplicate(&fields) {
                    Some(key) => Err(self.error(&format!("duplicate key `{key}`"))),
                    None => Ok(Value::Object(fields)),
                };
            }
            if !self.eat(",") {
                return Err(self.error("expected `,` or `}`"));
            }
        }
    }

    fn array(&mut self) -> Result<Value, String> {
        self.pos += 1;
        let mut items = Vec::new();
        self.space();
        if self.eat("]") {
            return Ok(Value::Array(items));
        }
        loop {
            items.push(self.value()?);
            self.space();
            if self.eat("]") {
                return Ok(Value::Array(items));
            }
            if !self.eat(",") {
                return Err(self.error("expected `,` or `]`"));
            }
        }
    }

    fn string(&mut self) -> Result<String, String> {
        self.pos += 1;
        let mut out = String::new();
        loop {
            let Some(&b) = self.bytes.get(self.pos) else {
                return Err(self.error("unterminated string"));
            };
            self.pos += 1;
            match b {
                b'"' => return Ok(out),
                b'\\' => {
                    let Some(&e) = self.bytes.get(self.pos) else {
                        return Err(self.error("unterminated escape"));
                    };
                    self.pos += 1;
                    match e {
                        b'"' => out.push('"'),
                        b'\\' => out.push('\\'),
                        b'/' => out.push('/'),
                        b'b' => out.push('\u{8}'),
                        b'f' => out.push('\u{c}'),
                        b'n' => out.push('\n'),
                        b'r' => out.push('\r'),
                        b't' => out.push('\t'),
                        b'u' => {
                            let unit = self.hex4()?;
                            let code = match unit {
                                // Outside the BMP: an escaped high then low surrogate.
                                0xd800..=0xdbff if self.eat("\\u") => match self.hex4()? {
                                    low @ 0xdc00..=0xdfff => {
                                        0x10000 + ((unit - 0xd800) << 10) + (low - 0xdc00)
                                    }
                                    _ => return Err(self.error("unpaired surrogate")),
                                },
                                0xd800..=0xdfff => return Err(self.error("unpaired surrogate")),
                                unit => unit,
                            };
                            out.push(
                                char::from_u32(code).ok_or_else(|| self.error("bad \\u escape"))?,
                            );
                        }
                        _ => return Err(self.error("bad escape")),
                    }
                }
                0x00..=0x1f => return Err(self.error("control character in string")),
                _ => {
                    // Copy a whole UTF-8 sequence.
                    let start = self.pos - 1;
                    let len = match b {
                        0xf0.. => 4,
                        0xe0.. => 3,
                        0xc0.. => 2,
                        _ => 1,
                    };
                    let chunk = self
                        .bytes
                        .get(start..start + len)
                        .and_then(|c| core::str::from_utf8(c).ok())
                        .ok_or_else(|| self.error("invalid UTF-8"))?;
                    out.push_str(chunk);
                    self.pos = start + len;
                }
            }
        }
    }

    /// Four hex digits of a `\\u` escape.
    fn hex4(&mut self) -> Result<u32, String> {
        let digits = self
            .bytes
            .get(self.pos..self.pos + 4)
            .ok_or_else(|| self.error("bad \\u escape"))?;
        let mut unit = 0;
        for &b in digits {
            let digit = char::from(b)
                .to_digit(16)
                .ok_or_else(|| self.error("bad \\u escape"))?;
            unit = unit * 16 + digit;
        }
        self.pos += 4;
        Ok(unit)
    }

    /// Skips ASCII digits; returns how many.
    fn digits(&mut self) -> usize {
        let start = self.pos;
        while let Some(b'0'..=b'9') = self.bytes.get(self.pos) {
            self.pos += 1;
        }
        self.pos - start
    }

    /// `-? (0 | [1-9][0-9]*) (. [0-9]+)? ([eE] [+-]? [0-9]+)?`, read to the
    /// nearest `f64`. A number too large for one is refused, not made
    /// infinite.
    fn number(&mut self) -> Result<Value, String> {
        let start = self.pos;
        self.eat("-");
        let whole = match self.bytes.get(self.pos) {
            Some(b'0') => self.eat("0"),
            Some(b'1'..=b'9') => self.digits() > 0,
            _ => false,
        };
        let fraction = !self.eat(".") || self.digits() > 0;
        let exponent = !(self.eat("e") || self.eat("E")) || {
            let _sign = self.eat("+") || self.eat("-");
            self.digits() > 0
        };
        core::str::from_utf8(&self.bytes[start..self.pos])
            .ok()
            .filter(|_| whole && fraction && exponent)
            .and_then(|text| text.parse::<f64>().ok())
            .filter(|n| n.is_finite())
            .map(Value::Number)
            .ok_or_else(|| self.error("bad number"))
    }
}

/// Escapes a string for JSON output.
pub fn escape(s: &str) -> String {
    let mut out = String::with_capacity(s.len() + 2);
    // Writing to a String cannot fail.
    let _ = write_string(&mut out, s);
    out
}

/// The first key that appears twice, if any.
fn duplicate(fields: &[(String, Value)]) -> Option<&str> {
    let mut keys: Vec<&str> = fields.iter().map(|(key, _)| key.as_str()).collect();
    few::sort(&mut keys);
    keys.windows(2).find(|w| w[0] == w[1]).map(|w| w[0])
}

/// A string as `JSON.stringify` writes it (ECMA-262 QuoteJSONString): `"`
/// and `\\` escaped, the five short control escapes, `\\u00xx` in lower
/// case for the other control characters, everything else as it is.
fn write_string(out: &mut impl Write, s: &str) -> fmt::Result {
    out.write_char('"')?;
    for c in s.chars() {
        match c {
            '"' => out.write_str("\\\"")?,
            '\\' => out.write_str("\\\\")?,
            '\u{8}' => out.write_str("\\b")?,
            '\t' => out.write_str("\\t")?,
            '\n' => out.write_str("\\n")?,
            '\u{c}' => out.write_str("\\f")?,
            '\r' => out.write_str("\\r")?,
            c if (c as u32) < 0x20 => write!(out, "\\u{:04x}", c as u32)?,
            c => out.write_char(c)?,
        }
    }
    out.write_char('"')
}

/// A number as `JSON.stringify` writes it (ECMA-262 Number::toString, the
/// form RFC 8785 requires): the fewest digits that read back to the same
/// `f64`, in plain notation from 1e-6 up to 1e21 and as `d.ddde±x` outside.
/// -0 is written as 0. Non-finite numbers have no JSON form and are written
/// as `null`, as JavaScript does.
fn write_number(out: &mut impl Write, n: f64) -> fmt::Result {
    if !n.is_finite() {
        return out.write_str("null");
    }
    if n == 0.0 {
        return out.write_char('0');
    }
    // Rust's `{:e}` gives the same fewest digits, `d[.ddd]e[-]x`, except
    // that it breaks an exact tie upwards.
    let mut buf = Small::default();
    write!(buf, "{:e}", n.abs())?;
    let (mantissa, exponent) = buf.as_str().split_once('e').ok_or(fmt::Error)?;
    let exponent: i32 = exponent.parse().map_err(|_| fmt::Error)?;
    let mut even = Small::default();
    let mantissa = match tie_to_even(n.abs(), mantissa.len() - mantissa.contains('.') as usize) {
        Some(digits) => {
            write!(even, "{digits}")?;
            even.as_str()
        }
        None => mantissa,
    };
    let (lead, rest) = mantissa.split_at(1);
    let rest = rest.strip_prefix('.').unwrap_or(rest);
    // ECMA-262's terms: k digits, the point after the first n of them.
    let k = 1 + rest.len() as i32;
    let point = exponent + 1;
    if n < 0.0 {
        out.write_char('-')?;
    }
    if (k..=21).contains(&point) {
        out.write_str(lead)?;
        out.write_str(rest)?;
        (k..point).try_for_each(|_| out.write_char('0'))
    } else if (1..=21).contains(&point) {
        let split = point as usize - 1;
        out.write_str(lead)?;
        out.write_str(&rest[..split])?;
        out.write_char('.')?;
        out.write_str(&rest[split..])
    } else if (-5..=0).contains(&point) {
        out.write_str("0.")?;
        (point..0).try_for_each(|_| out.write_char('0'))?;
        out.write_str(lead)?;
        out.write_str(rest)
    } else {
        out.write_str(lead)?;
        if !rest.is_empty() {
            out.write_char('.')?;
            out.write_str(rest)?;
        }
        write!(
            out,
            "e{}{}",
            if exponent < 0 { '-' } else { '+' },
            exponent.abs()
        )
    }
}

/// When the exact value of `x` lies halfway between two `k`-digit numbers,
/// Rust's shortest form takes the upper one and ECMA-262 (Number::toString,
/// note 2) the even one: the even digits, if they differ and read back to
/// `x`. A tie needs the exact value to have `k + 1 <= 18` digits ending in
/// 5, so only values whose exact digits fit a `u128` can have one.
fn tie_to_even(x: f64, k: usize) -> Option<u128> {
    let bits = x.to_bits();
    let (biased, fraction) = ((bits >> 52) as i32, bits & ((1 << 52) - 1));
    let (mut m, mut e) = match biased {
        0 => (fraction, -1074),
        _ => (fraction | 1 << 52, biased - 1075),
    };
    let zeros = m.trailing_zeros();
    m >>= zeros;
    e += zeros as i32;
    // x = m * 2^e with m odd, so x = digits * 10^scale exactly.
    let (digits, scale) = match e {
        // m * 2^-n = m * 5^n / 10^n; past 5^25 there are more than 18 digits.
        -25..=-1 => (u128::from(m) * 5u128.pow(e.unsigned_abs()), e),
        // An odd last digit needs as many factors of 10 as of 2.
        0..=74 => {
            let (mut digits, mut scale) = (u128::from(m) << e, 0);
            while digits % 10 == 0 {
                digits /= 10;
                scale += 1;
            }
            (digits, scale)
        }
        _ => return None,
    };
    let lower = digits / 10;
    if digits % 10 != 5 || lower % 2 != 0 || digits.ilog10() as usize != k {
        return None;
    }
    let mut text = Small::default();
    write!(text, "{lower}e{}", scale + 1).ok()?;
    (text.as_str().parse::<f64>() == Ok(x)).then_some(lower)
}

/// Room for any `f64` in `{:e}` form (at most 23 bytes), on the stack.
#[derive(Default)]
struct Small {
    bytes: [u8; 32],
    len: usize,
}

impl Small {
    fn as_str(&self) -> &str {
        core::str::from_utf8(&self.bytes[..self.len]).unwrap_or("")
    }
}

impl Write for Small {
    fn write_str(&mut self, s: &str) -> fmt::Result {
        let end = self.len + s.len();
        self.bytes
            .get_mut(self.len..end)
            .ok_or(fmt::Error)?
            .copy_from_slice(s.as_bytes());
        self.len = end;
        Ok(())
    }
}

/// The RFC 8785 form of `value`, appended to `out`.
fn write_canonical(out: &mut String, value: &Value) -> Result<(), String> {
    match value {
        Value::Number(n) if !n.is_finite() => Err(format!("{n} has no JSON form")),
        Value::Array(items) => {
            out.push('[');
            for (i, item) in items.iter().enumerate() {
                if i > 0 {
                    out.push(',');
                }
                write_canonical(out, item)?;
            }
            out.push(']');
            Ok(())
        }
        Value::Object(fields) => {
            if let Some(key) = duplicate(fields) {
                return Err(format!("duplicate key `{key}`"));
            }
            let mut sorted: Vec<&(String, Value)> = fields.iter().collect();
            few::sort_by(&mut sorted, |(a, _), (b, _)| {
                a.encode_utf16().cmp(b.encode_utf16())
            });
            out.push('{');
            for (i, (key, item)) in sorted.into_iter().enumerate() {
                if i > 0 {
                    out.push(',');
                }
                write_string(out, key).map_err(|e| e.to_string())?;
                out.push(':');
                write_canonical(out, item)?;
            }
            out.push('}');
            Ok(())
        }
        scalar => write!(out, "{scalar}").map_err(|e| e.to_string()),
    }
}

fn write_pretty(out: &mut String, value: &Value, depth: usize) {
    let line = |out: &mut String, depth: usize| {
        out.push('\n');
        (0..depth).for_each(|_| out.push_str("  "));
    };
    match value {
        Value::Array(items) if !items.is_empty() => {
            out.push('[');
            for (i, item) in items.iter().enumerate() {
                if i > 0 {
                    out.push(',');
                }
                line(out, depth + 1);
                write_pretty(out, item, depth + 1);
            }
            line(out, depth);
            out.push(']');
        }
        Value::Object(fields) if !fields.is_empty() => {
            out.push('{');
            for (i, (key, item)) in fields.iter().enumerate() {
                if i > 0 {
                    out.push(',');
                }
                line(out, depth + 1);
                // Writing to a `String` cannot fail.
                let _ = write_string(out, key);
                out.push_str(": ");
                write_pretty(out, item, depth + 1);
            }
            line(out, depth);
            out.push('}');
        }
        compact => {
            let _ = write!(out, "{compact}");
        }
    }
}

/// Compact output (no whitespace), deterministic: objects keep key order.
impl fmt::Display for Value {
    fn fmt(&self, f: &mut fmt::Formatter<'_>) -> fmt::Result {
        match self {
            Self::Null => f.write_str("null"),
            Self::Bool(b) => f.write_str(if *b { "true" } else { "false" }),
            Self::Number(n) => write_number(f, *n),
            Self::String(s) => write_string(f, s),
            Self::Array(items) => {
                f.write_char('[')?;
                for (i, v) in items.iter().enumerate() {
                    if i > 0 {
                        f.write_char(',')?;
                    }
                    v.fmt(f)?;
                }
                f.write_char(']')
            }
            Self::Object(fields) => {
                f.write_char('{')?;
                for (i, (k, v)) in fields.iter().enumerate() {
                    if i > 0 {
                        f.write_char(',')?;
                    }
                    write_string(f, k)?;
                    f.write_char(':')?;
                    v.fmt(f)?;
                }
                f.write_char('}')
            }
        }
    }
}

impl From<f64> for Value {
    fn from(n: f64) -> Self {
        Self::Number(n)
    }
}

impl From<&str> for Value {
    fn from(s: &str) -> Self {
        Self::String(s.to_owned())
    }
}

impl From<String> for Value {
    fn from(s: String) -> Self {
        Self::String(s)
    }
}

impl From<bool> for Value {
    fn from(b: bool) -> Self {
        Self::Bool(b)
    }
}

impl From<Vec<Value>> for Value {
    fn from(items: Vec<Value>) -> Self {
        Self::Array(items)
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use alloc::vec;

    /// The bytes `JSON.stringify(value, null, 2)` writes for this value.
    #[test]
    fn pretty_output_is_what_stringify_indents() {
        let v = parse(r#"{"a":[],"b":{},"c":[1.5,{"d":"x\n"},[[]]],"e":null,"f":true}"#).unwrap();
        let expected = "{\n  \"a\": [],\n  \"b\": {},\n  \"c\": [\n    1.5,\n    {\n      \
                        \"d\": \"x\\n\"\n    },\n    [\n      []\n    ]\n  ],\n  \"e\": null,\n  \
                        \"f\": true\n}";
        assert_eq!(v.pretty(), expected);
        assert_eq!(parse(&v.pretty()), Ok(v));
    }

    #[test]
    fn parses_nested_documents() {
        let v = parse(r#" { "a": [1, -2.5e1, true, null], "b": {"c": "x\"y\u00e9"} } "#).unwrap();
        assert_eq!(
            v.get("a").unwrap().as_array().unwrap()[1].as_f64(),
            Some(-25.0)
        );
        assert_eq!(
            v.get("b").unwrap().get("c").unwrap().as_str(),
            Some("x\"yé")
        );
    }

    #[test]
    fn rejects_malformed_input() {
        for bad in [
            "",
            "{",
            "[1,]",
            "{\"a\" 1}",
            "01x",
            "\"\\q\"",
            "[1] 2",
            "nul",
        ] {
            assert!(parse(bad).is_err(), "{bad:?} should fail");
        }
        let deep = "[".repeat(100) + &"]".repeat(100);
        assert!(parse(&deep).is_err());
    }

    #[test]
    fn writes_what_it_reads() {
        let text = r#"{"b":[1,-2.5,0.1,1e-7,true,null],"a":{"c":"x\"y\n\u0001é"},"d":[]}"#;
        let v = parse(text).unwrap();
        let out = v.to_string();
        assert_eq!(parse(&out).unwrap(), v);
        // Key order and integer formatting are kept.
        assert!(out.starts_with(r#"{"b":[1,-2.5,0.1,"#), "{out}");
    }

    /// RFC 8785 Appendix B: the bits of an `f64` and the text it must
    /// canonicalize to, which is also what `JSON.stringify` writes.
    const RFC_8785_NUMBERS: [(u64, &str); 24] = [
        (0x0000000000000000, "0"),
        (0x8000000000000000, "0"),
        (0x0000000000000001, "5e-324"),
        (0x8000000000000001, "-5e-324"),
        (0x7fefffffffffffff, "1.7976931348623157e+308"),
        (0xffefffffffffffff, "-1.7976931348623157e+308"),
        (0x4340000000000000, "9007199254740992"),
        (0xc340000000000000, "-9007199254740992"),
        (0x4430000000000000, "295147905179352830000"),
        (0x44b52d02c7e14af5, "9.999999999999997e+22"),
        (0x44b52d02c7e14af6, "1e+23"),
        (0x44b52d02c7e14af7, "1.0000000000000001e+23"),
        (0x444b1ae4d6e2ef4e, "999999999999999700000"),
        (0x444b1ae4d6e2ef4f, "999999999999999900000"),
        (0x444b1ae4d6e2ef50, "1e+21"),
        (0x3eb0c6f7a0b5ed8c, "9.999999999999997e-7"),
        (0x3eb0c6f7a0b5ed8d, "0.000001"),
        (0x41b3de4355555553, "333333333.3333332"),
        (0x41b3de4355555554, "333333333.33333325"),
        (0x41b3de4355555555, "333333333.3333333"),
        (0x41b3de4355555556, "333333333.3333334"),
        (0x41b3de4355555557, "333333333.33333343"),
        (0xbecbf647612f3696, "-0.0000033333333333333333"),
        (0x43143ff3c1cb0959, "1424953923781206.2"),
    ];

    #[test]
    fn pattern_c4_canonical_json_matches_rfc_8785() {
        for (bits, text) in RFC_8785_NUMBERS {
            let n = f64::from_bits(bits);
            assert_eq!(Value::Number(n).canonical().unwrap(), text, "{bits:016x}");
            assert_eq!(Value::Number(n).to_string(), text, "{bits:016x}");
            assert_eq!(parse(text).unwrap().as_f64(), Some(n + 0.0), "{text}");
        }
        // Exact ties (x.25 and x.75 at a quarter's spacing) take the even digit.
        assert_eq!(
            Value::Number(-(1424953923781206.0 + 0.25)).to_string(),
            "-1424953923781206.2"
        );
        assert_eq!(
            Value::Number(1424953923781206.0 + 0.75).to_string(),
            "1424953923781206.8"
        );
        for n in [f64::NAN, f64::INFINITY, f64::NEG_INFINITY] {
            assert!(Value::Number(n).canonical().is_err());
        }

        // Keys sort by UTF-16 code units: the emoji (a surrogate pair,
        // 0xd83d...) comes before U+FB33, unlike in UTF-8 byte order.
        let keys =
            parse(r#"{"\u20ac":1,"\r":2,"\ufb33":3,"1":4,"\ud83d\ude00":5,"\u0080":6,"\u00f6":7}"#)
                .unwrap();
        assert_eq!(
            keys.canonical().unwrap(),
            "{\"\\r\":2,\"1\":4,\"\u{80}\":6,\"\u{f6}\":7,\"\u{20ac}\":1,\"\u{1f600}\":5,\"\u{fb33}\":3}"
        );
        // Every depth is sorted; array order is kept; no whitespace.
        let nested =
            parse(r#" { "b" : [ {"z":1,"a":[3,1]} ], "a" : {"d":null,"c":true} } "#).unwrap();
        assert_eq!(
            nested.canonical().unwrap(),
            r#"{"a":{"c":true,"d":null},"b":[{"a":[3,1],"z":1}]}"#
        );
        // Strings: `"` and `\` escaped, five short control escapes, the
        // rest of the controls as lower-case \u00xx, nothing else.
        let controls: String = (0u8..0x20)
            .map(char::from)
            .chain("\"\\/\u{7f}\u{2028}é".chars())
            .collect();
        assert_eq!(
            Value::from(controls).canonical().unwrap(),
            "\"\\u0000\\u0001\\u0002\\u0003\\u0004\\u0005\\u0006\\u0007\\b\\t\\n\\u000b\\f\\r\\u000e\\u000f\\u0010\\u0011\\u0012\\u0013\\u0014\\u0015\\u0016\\u0017\\u0018\\u0019\\u001a\\u001b\\u001c\\u001d\\u001e\\u001f\\\"\\\\/\u{7f}\u{2028}é\""
        );
        // A document built in code can hold what no parsed one can.
        let twice = Value::Object(vec![("a".into(), Value::Null), ("a".into(), Value::Null)]);
        assert!(twice.canonical().is_err());
    }

    #[test]
    fn pattern_c4_the_reader_takes_only_strict_json() {
        for bad in [
            "01",
            "1.",
            "-.5",
            ".5",
            "+1",
            "-",
            "1e",
            "1e+",
            "1.e5",
            "0x10",
            "1E400",
            "-1e999",
            "NaN",
            "Infinity",
            r#""\u+123""#,
            r#""\u12""#,
            r#""\ud800""#,
            r#""\udc00x""#,
            r#""\ud800\u0041""#,
            r#""\ud800\ud800""#,
            r#"{"a":1,"a":2}"#,
            r#"{"a":{"b":1},"c":2,"a":3}"#,
        ] {
            assert!(parse(bad).is_err(), "{bad:?} should fail");
        }
        for (good, n) in [
            ("-0", -0.0),
            ("0.5", 0.5),
            ("1E+2", 100.0),
            ("1e-2", 0.01),
            ("-0.0e0", -0.0),
            ("123456789012345678901234567890", 1.2345678901234568e29),
        ] {
            assert_eq!(parse(good).unwrap().as_f64(), Some(n), "{good}");
        }
        // An escaped surrogate pair is one character outside the BMP.
        assert_eq!(
            parse(r#""\ud83d\ude00\u00e9""#).unwrap().as_str(),
            Some("\u{1f600}é")
        );
        assert!(parse(r#"{"a":{"a":1},"b":[{"a":1},{"a":2}]}"#).is_ok());
    }

    #[test]
    fn numbers_read_back_exactly() {
        for n in [
            0.1,
            1.0 / 3.0,
            -2.25 + 7.0 / 12.0,
            1e300,
            5e-324,
            122.0,
            -0.0,
        ] {
            let text = Value::Number(n).to_string();
            assert_eq!(parse(&text).unwrap().as_f64(), Some(n), "{text}");
        }
        assert_eq!(Value::Number(f64::NAN).to_string(), "null");
        assert_eq!(Value::from(vec![Value::from(2.0)]).to_string(), "[2]");
    }
}
