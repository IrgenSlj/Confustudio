//! Rust symbol names as readable paths, for the size report. Two schemes
//! meet in one module: the standard library ships with the legacy one
//! (`_ZN…E`), and the modules' own code is built with v0 (`_R…`), whose
//! names carry a generic function's type arguments. A name neither
//! scheme reads is kept as it is.

/// `name` as a path, `<T as Trait>` and generic arguments included.
pub fn demangle(name: &str) -> String {
    if let Some(inner) = name.strip_prefix("_R") {
        let mut v0 = V0 {
            sym: inner.as_bytes(),
            at: 0,
            depth: 0,
            out: String::new(),
        };
        if v0.path().is_ok() {
            return v0.out;
        }
    }
    legacy(name)
}

/// The legacy scheme: `_ZN…E` read, `$LT$` and its kind unescaped, `..`
/// as `::`.
fn legacy(name: &str) -> String {
    let mut name = name.to_owned();
    if let Some(mut rest) = name.strip_prefix("_ZN") {
        let mut parts = Vec::new();
        while let Some(digits) = rest.find(|c: char| !c.is_ascii_digit()).filter(|n| *n > 0) {
            let Ok(len) = rest[..digits].parse::<usize>() else {
                break;
            };
            let Some(part) = rest.get(digits..digits + len) else {
                break;
            };
            parts.push(part);
            rest = &rest[digits + len..];
        }
        name = parts.join("::");
    }
    let mut out = String::with_capacity(name.len());
    let mut rest = name.as_str();
    while let Some(c) = rest.chars().next() {
        if let Some(r) = rest.strip_prefix("..") {
            out.push_str("::");
            rest = r;
            continue;
        }
        if c == '$'
            && let Some(end) = rest[1..].find('$')
        {
            let code = &rest[1..=end];
            let decoded = match code {
                "LT" => Some('<'),
                "GT" => Some('>'),
                "C" => Some(','),
                "SP" => Some('@'),
                "BP" => Some('*'),
                "RF" => Some('&'),
                "LP" => Some('('),
                "RP" => Some(')'),
                _ => code
                    .strip_prefix('u')
                    .and_then(|hex| u32::from_str_radix(hex, 16).ok())
                    .and_then(char::from_u32),
            };
            if let Some(decoded) = decoded {
                out.push(decoded);
                rest = &rest[end + 2..];
                continue;
            }
        }
        out.push(c);
        rest = &rest[c.len_utf8()..];
    }
    out
}

/// A name the v0 reader cannot read.
struct Invalid;

type Read = Result<(), Invalid>;

/// The v0 grammar (the language's symbol-mangling RFC), read once and
/// printed as it goes. Back-references re-read an earlier position.
struct V0<'a> {
    sym: &'a [u8],
    at: usize,
    depth: u32,
    out: String,
}

/// How deep back-references and nesting may go: a guard, not a limit
/// real names meet.
const DEPTH: u32 = 300;

impl V0<'_> {
    fn peek(&self) -> Option<u8> {
        self.sym.get(self.at).copied()
    }

    fn next(&mut self) -> Result<u8, Invalid> {
        let b = self.peek().ok_or(Invalid)?;
        self.at += 1;
        Ok(b)
    }

    fn eat(&mut self, b: u8) -> bool {
        let found = self.peek() == Some(b);
        self.at += usize::from(found);
        found
    }

    /// `{0-9a-zA-Z} _`: `_` is 0, any other number one more than its
    /// digits.
    fn base62(&mut self) -> Result<u64, Invalid> {
        if self.eat(b'_') {
            return Ok(0);
        }
        let mut n: u64 = 0;
        loop {
            let digit = match self.next()? {
                b'_' => return n.checked_add(1).ok_or(Invalid),
                d @ b'0'..=b'9' => d - b'0',
                d @ b'a'..=b'z' => d - b'a' + 10,
                d @ b'A'..=b'Z' => d - b'A' + 36,
                _ => return Err(Invalid),
            };
            n = n
                .checked_mul(62)
                .and_then(|n| n.checked_add(u64::from(digit)))
                .ok_or(Invalid)?;
        }
    }

    /// `0`, or a number with no leading zero: `00` is two zeros.
    fn decimal(&mut self) -> Result<usize, Invalid> {
        if self.eat(b'0') {
            return Ok(0);
        }
        let start = self.at;
        while self.peek().is_some_and(|b| b.is_ascii_digit()) {
            self.at += 1;
        }
        std::str::from_utf8(&self.sym[start..self.at])
            .ok()
            .and_then(|d| d.parse().ok())
            .ok_or(Invalid)
    }

    /// `s <base62>`, which only tells same-named items apart.
    fn disambiguator(&mut self) -> Read {
        if self.eat(b's') {
            self.base62()?;
        }
        Ok(())
    }

    /// `[u] <decimal> [_] <bytes>`; a punycoded name stays encoded.
    fn ident(&mut self) -> Result<&str, Invalid> {
        self.eat(b'u');
        let len = self.decimal()?;
        self.eat(b'_');
        let end = self.at.checked_add(len).ok_or(Invalid)?;
        let bytes = self.sym.get(self.at..end).ok_or(Invalid)?;
        self.at = end;
        std::str::from_utf8(bytes).map_err(|_| Invalid)
    }

    /// Reads what a back-reference points at, then comes back.
    fn backref(&mut self, read: fn(&mut Self) -> Read) -> Read {
        let from = self.at - 1;
        let to = usize::try_from(self.base62()?).map_err(|_| Invalid)?;
        if to >= from {
            return Err(Invalid);
        }
        let back = std::mem::replace(&mut self.at, to);
        let done = self.nested(read);
        self.at = back;
        done
    }

    fn nested(&mut self, read: fn(&mut Self) -> Read) -> Read {
        self.depth += 1;
        if self.depth > DEPTH {
            return Err(Invalid);
        }
        let done = read(self);
        self.depth -= 1;
        done
    }

    fn path(&mut self) -> Read {
        match self.next()? {
            b'C' => {
                self.disambiguator()?;
                let name = self.ident()?.to_owned();
                self.out.push_str(&name);
            }
            // `<T>`, or for a primitive, which names no crate, the impl's
            // path too: `alloc::str::<str>`.
            b'M' => {
                self.disambiguator()?;
                let start = self.out.len();
                self.nested(Self::path)?;
                let ty = self.out.len();
                self.out.push('<');
                self.nested(Self::ty)?;
                self.out.push('>');
                if self.out[ty..].contains("::") {
                    self.out.replace_range(start..ty, "");
                } else {
                    self.out.insert_str(ty, "::");
                }
            }
            b'X' => {
                self.disambiguator()?;
                self.skip(Self::path)?;
                self.out.push('<');
                self.nested(Self::ty)?;
                self.out.push_str(" as ");
                self.nested(Self::path)?;
                self.out.push('>');
            }
            b'Y' => {
                self.out.push('<');
                self.nested(Self::ty)?;
                self.out.push_str(" as ");
                self.nested(Self::path)?;
                self.out.push('>');
            }
            b'N' => {
                let namespace = self.next()?;
                self.nested(Self::path)?;
                self.disambiguator()?;
                let name = self.ident()?.to_owned();
                self.out.push_str("::");
                match namespace {
                    b'C' => self.out.push_str("{closure}"),
                    b'S' => self.out.push_str("{shim}"),
                    _ => self.out.push_str(&name),
                }
            }
            b'I' => {
                self.nested(Self::path)?;
                self.args(b'<', b'>', Self::generic_arg)?;
            }
            b'B' => self.backref(Self::path)?,
            _ => return Err(Invalid),
        }
        Ok(())
    }

    /// Reads without printing: an impl's own path, which its type names.
    fn skip(&mut self, read: fn(&mut Self) -> Read) -> Read {
        let printed = self.out.len();
        let done = self.nested(read);
        self.out.truncate(printed);
        done
    }

    /// `{item} E`, printed between `open` and `close`.
    fn args(&mut self, open: u8, close: u8, item: fn(&mut Self) -> Read) -> Read {
        self.out.push(char::from(open));
        let mut first = true;
        while !self.eat(b'E') {
            if !first {
                self.out.push_str(", ");
            }
            first = false;
            self.nested(item)?;
        }
        self.out.push(char::from(close));
        Ok(())
    }

    fn generic_arg(&mut self) -> Read {
        if self.eat(b'L') {
            self.base62()?;
            self.out.push('\'');
            Ok(())
        } else if self.eat(b'K') {
            self.constant()
        } else {
            self.ty()
        }
    }

    fn ty(&mut self) -> Read {
        let b = self.peek().ok_or(Invalid)?;
        if let Some(basic) = basic(b) {
            self.at += 1;
            self.out.push_str(basic);
            return Ok(());
        }
        match b {
            b'A' => {
                self.at += 1;
                self.out.push('[');
                self.nested(Self::ty)?;
                self.out.push_str("; ");
                self.nested(Self::constant)?;
                self.out.push(']');
            }
            b'S' => {
                self.at += 1;
                self.out.push('[');
                self.nested(Self::ty)?;
                self.out.push(']');
            }
            b'T' => {
                self.at += 1;
                self.args(b'(', b')', Self::ty)?;
            }
            b'R' | b'Q' => {
                self.at += 1;
                if self.eat(b'L') {
                    self.base62()?;
                }
                self.out.push_str(if b == b'R' { "&" } else { "&mut " });
                self.nested(Self::ty)?;
            }
            b'P' | b'O' => {
                self.at += 1;
                self.out
                    .push_str(if b == b'P' { "*const " } else { "*mut " });
                self.nested(Self::ty)?;
            }
            b'F' => {
                self.at += 1;
                if self.eat(b'G') {
                    self.base62()?;
                }
                self.eat(b'U');
                if self.eat(b'K') && !self.eat(b'C') {
                    self.ident()?;
                }
                self.out.push_str("fn");
                self.args(b'(', b')', Self::ty)?;
                self.out.push_str(" -> ");
                self.nested(Self::ty)?;
            }
            b'D' => {
                self.at += 1;
                if self.eat(b'G') {
                    self.base62()?;
                }
                self.out.push_str("dyn ");
                let mut first = true;
                while !self.eat(b'E') {
                    if !first {
                        self.out.push_str(" + ");
                    }
                    first = false;
                    self.nested(Self::path)?;
                    while self.eat(b'p') {
                        self.ident()?;
                        self.skip(Self::ty)?;
                    }
                }
                if !self.eat(b'L') {
                    return Err(Invalid);
                }
                self.base62()?;
            }
            b'B' => {
                self.at += 1;
                self.backref(Self::ty)?;
            }
            _ => self.nested(Self::path)?,
        }
        Ok(())
    }

    /// A const generic argument: a type, then its value's hex digits.
    fn constant(&mut self) -> Read {
        if self.eat(b'p') {
            self.out.push('_');
            return Ok(());
        }
        if self.eat(b'B') {
            return self.backref(Self::constant);
        }
        let ty = self.next()?;
        if basic(ty).is_none() {
            return Err(Invalid);
        }
        let negative = self.eat(b'n');
        let mut value: u128 = 0;
        loop {
            let digit = match self.next()? {
                b'_' => break,
                d => char::from(d).to_digit(16).ok_or(Invalid)?,
            };
            value = value
                .checked_mul(16)
                .and_then(|v| v.checked_add(u128::from(digit)))
                .ok_or(Invalid)?;
        }
        if negative {
            self.out.push('-');
        }
        self.out.push_str(&value.to_string());
        Ok(())
    }
}

/// The one-letter types.
fn basic(b: u8) -> Option<&'static str> {
    Some(match b {
        b'a' => "i8",
        b'b' => "bool",
        b'c' => "char",
        b'd' => "f64",
        b'e' => "str",
        b'f' => "f32",
        b'h' => "u8",
        b'i' => "isize",
        b'j' => "usize",
        b'l' => "i32",
        b'm' => "u32",
        b'n' => "i128",
        b'o' => "u128",
        b'p' => "_",
        b's' => "i16",
        b't' => "u16",
        b'u' => "()",
        b'v' => "...",
        b'x' => "i64",
        b'y' => "u64",
        b'z' => "!",
        _ => return None,
    })
}

#[cfg(test)]
mod tests {
    use super::demangle;

    #[test]
    fn v0_names_read_as_paths_with_their_type_arguments() {
        // From the RFC's examples and the modules' own names.
        assert_eq!(demangle("_RNvC6_123foo3bar"), "123foo::bar");
        assert_eq!(
            demangle("_RNvMs3_NtCs1_5alloc3stre12to_uppercase"),
            "alloc::str::<str>::to_uppercase"
        );
        assert_eq!(
            demangle("_RNCNCNvCs1_3app5frame00B3_"),
            "app::frame::{closure}::{closure}"
        );
        assert_eq!(
            demangle("_RNvMCsMLRmcwMi6m_12confu_engineNtB2_6Engine7process"),
            "<confu_engine::Engine>::process"
        );
        assert_eq!(
            demangle("_RNvXs0_NtCs1_13confu_modules4echoNtB5_4EchoNtCs2_9confu_sdk6Module7process"),
            "<confu_modules::echo::Echo as confu_sdk::Module>::process"
        );
        assert_eq!(
            demangle("_RINvNtCs1_4core3ptr13drop_in_placeNtCs2_6skrifa5GlyphEB4_"),
            "core::ptr::drop_in_place<skrifa::Glyph>"
        );
        assert_eq!(
            demangle("_RNCNvCs1_3app5frame0B3_"),
            "app::frame::{closure}"
        );
        assert_eq!(
            demangle("_RINvCs1_1a1fTRhSmAhj4_EE"),
            "a::f<(&u8, [u32], [u8; 4])>"
        );
        assert_eq!(
            demangle("_RINvCs1_1a1fFKCRhEuDNtB2_1TEL_E"),
            "a::f<fn(&u8) -> (), dyn a::T>"
        );
    }

    #[test]
    fn legacy_and_foreign_names_read_as_before() {
        assert_eq!(
            demangle("_ZN4core3ptr34drop_in_place$LT$skrifa..Glyph$GT$17h0123456789abcdefE"),
            "core::ptr::drop_in_place<skrifa::Glyph>::h0123456789abcdef"
        );
        assert_eq!(demangle("memcpy"), "memcpy");
        assert_eq!(demangle("_RBroken"), "_RBroken");
    }
}
