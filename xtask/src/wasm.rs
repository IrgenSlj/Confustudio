//! Reads WebAssembly binaries: what the audit checks (imports, exports)
//! and what the size report weighs (function bodies and names, data
//! segments, and the addresses the code names).

use crate::Result;
use std::collections::BTreeSet;
use std::ops::Range;

pub const IMPORT_SECTION: u8 = 2;
pub const FUNCTION_SECTION: u8 = 3;
pub const EXPORT_SECTION: u8 = 7;
const CUSTOM_SECTION: u8 = 0;
pub const START_SECTION: u8 = 8;
pub const ELEMENT_SECTION: u8 = 9;
pub const CODE_SECTION: u8 = 10;
const DATA_SECTION: u8 = 11;
/// The `name` section's subsection of function names.
const FUNCTION_NAMES: u8 = 1;

/// The parts of a module this crate reads. Ranges are byte offsets into
/// the module.
#[derive(Debug, Default, PartialEq)]
pub struct Module {
    pub imports: u32,
    pub exports: Vec<String>,
    /// The functions reached from outside the code: exported, started or
    /// named in the table.
    pub roots: Vec<u32>,
    /// Each section's id and extent, header included.
    pub sections: Vec<(u8, Range<usize>)>,
    /// The function bodies, in index order after the imports.
    pub bodies: Vec<Range<usize>>,
    /// Function names by index, from the `name` section.
    pub names: Vec<(u32, String)>,
    /// The active data segments: the address each lands at, and its bytes.
    pub data: Vec<(u32, Range<usize>)>,
}

impl Module {
    pub fn parse(bytes: &[u8]) -> Result<Self> {
        let mut r = Reader { bytes, at: 0 };
        if r.take(4)? != b"\0asm" {
            return Err("not a WebAssembly module".into());
        }
        if r.take(4)? != [1, 0, 0, 0] {
            return Err("not a version 1 WebAssembly module".into());
        }
        let mut module = Module::default();
        while r.at < bytes.len() {
            let start = r.at;
            let id = r.byte()?;
            let len = r.leb()? as usize;
            let body = r.at;
            r.take(len)?;
            module.sections.push((id, start..r.at));
            // The section alone, read at the module's offsets.
            let mut s = Reader {
                bytes: &bytes[..r.at],
                at: body,
            };
            match id {
                IMPORT_SECTION => module.imports = s.leb()?,
                EXPORT_SECTION => {
                    for _ in 0..s.leb()? {
                        let name = s.name()?;
                        let kind = s.byte()?;
                        let index = s.leb()?;
                        if kind == 0 {
                            module.roots.push(index);
                        }
                        module.exports.push(name);
                    }
                }
                START_SECTION => module.roots.push(s.leb()?),
                ELEMENT_SECTION => {
                    for _ in 0..s.leb()? {
                        let flags = s.leb()?;
                        if flags != 0 {
                            return Err(format!("unknown element segment kind {flags}"));
                        }
                        s.constant()?;
                        for _ in 0..s.leb()? {
                            module.roots.push(s.leb()?);
                        }
                    }
                }
                CODE_SECTION => {
                    for _ in 0..s.leb()? {
                        let len = s.leb()? as usize;
                        let start = s.at;
                        s.take(len)?;
                        module.bodies.push(start..s.at);
                    }
                }
                DATA_SECTION => {
                    for _ in 0..s.leb()? {
                        let address = match s.leb()? {
                            0 => Some(s.constant()?),
                            1 => None,
                            2 => {
                                s.leb()?; // memory
                                Some(s.constant()?)
                            }
                            flags => return Err(format!("unknown data segment kind {flags}")),
                        };
                        let len = s.leb()? as usize;
                        let start = s.at;
                        s.take(len)?;
                        if let Some(address) = address {
                            module.data.push((address, start..s.at));
                        }
                    }
                }
                CUSTOM_SECTION if s.name()? == "name" => {
                    while s.at < r.at {
                        let sub = s.byte()?;
                        let len = s.leb()? as usize;
                        let end = s.at + len;
                        if sub == FUNCTION_NAMES {
                            for _ in 0..s.leb()? {
                                let index = s.leb()?;
                                module.names.push((index, s.name()?));
                            }
                        }
                        s.at = end;
                    }
                }
                _ => {}
            }
        }
        Ok(module)
    }

    /// The module without its custom sections (names, producers and
    /// target features, which no browser reads) and with the bodies of the
    /// `idle` functions emptied.
    pub fn served(&self, bytes: &[u8], idle: &BTreeSet<usize>) -> Vec<u8> {
        let mut out = bytes[..8].to_vec();
        for (id, range) in &self.sections {
            if *id == CODE_SECTION && !idle.is_empty() {
                let mut code = Vec::new();
                leb(self.bodies.len(), &mut code);
                for (i, body) in self.bodies.iter().enumerate() {
                    let body = if idle.contains(&i) {
                        &UNREACHABLE[..]
                    } else {
                        &bytes[body.clone()]
                    };
                    leb(body.len(), &mut code);
                    code.extend(body);
                }
                out.push(CODE_SECTION);
                leb(code.len(), &mut out);
                out.extend(code);
            } else if *id != CUSTOM_SECTION {
                out.extend(&bytes[range.clone()]);
            }
        }
        out
    }
}

/// A body that fits every signature: no locals, `unreachable`, `end`.
const UNREACHABLE: [u8; 3] = [0, 0x00, 0x0B];

/// Writes `n` as an unsigned LEB128 number.
pub fn leb(mut n: usize, out: &mut Vec<u8>) {
    loop {
        let byte = (n & 0x7f) as u8;
        n >>= 7;
        if n == 0 {
            out.push(byte);
            return;
        }
        out.push(byte | 0x80);
    }
}

/// What a function body names.
#[derive(Debug, Default, PartialEq)]
pub struct Uses {
    /// Every constant that could be an address: each `i32.const` and each
    /// memory access's offset.
    pub addresses: Vec<u32>,
    /// The functions it calls or takes a reference to, by index, and where
    /// that number stands in the module.
    pub calls: Vec<(u32, Range<usize>)>,
}

/// Reads the function `body` for what it names.
pub fn uses(bytes: &[u8], body: Range<usize>) -> Result<Uses> {
    let mut r = Reader {
        bytes: &bytes[..body.end],
        at: body.start,
    };
    let mut out = Uses::default();
    for _ in 0..r.leb()? {
        r.leb()?;
        r.byte()?;
    }
    while r.at < body.end {
        let at = r.at;
        let op = r.byte()?;
        match op {
            0x00 | 0x01 | 0x05 | 0x0B | 0x0F | 0x1A | 0x1B | 0x45..=0xC4 | 0xD1 => {}
            0x02..=0x04 => {
                let kind = r.byte()?;
                if !matches!(kind, 0x40 | 0x6F | 0x70 | 0x7B..=0x7F) {
                    r.at -= 1;
                    r.sleb()?;
                }
            }
            0x10 | 0x12 | 0xD2 => {
                let start = r.at;
                let callee = r.leb()?;
                out.calls.push((callee, start..r.at));
            }
            0x0C | 0x0D | 0x20..=0x26 | 0x3F | 0x40 => {
                r.leb()?;
            }
            0x0E => {
                for _ in 0..=r.leb()? {
                    r.leb()?;
                }
            }
            0x11 | 0x13 => {
                r.leb()?;
                r.leb()?;
            }
            0x1C => {
                let n = r.leb()? as usize;
                r.take(n)?;
            }
            0x28..=0x3E => out.addresses.push(r.memarg()?),
            // An i32's bits, as the address it may be.
            0x41 => out.addresses.push(r.sleb()? as u32),
            0x42 | 0xD0 => {
                r.sleb()?;
            }
            0x43 => {
                r.take(4)?;
            }
            0x44 => {
                r.take(8)?;
            }
            0xFC => match r.leb()? {
                0..=7 => {}
                9 | 11 | 13 | 15..=17 => {
                    r.leb()?;
                }
                8 | 10 | 12 | 14 => {
                    r.leb()?;
                    r.leb()?;
                }
                sub => return Err(format!("unknown instruction 0xfc {sub} at {at}")),
            },
            0xFD => match r.leb()? {
                0..=11 | 92 | 93 => out.addresses.push(r.memarg()?),
                12 | 13 => {
                    r.take(16)?;
                }
                21..=34 => {
                    r.byte()?;
                }
                84..=91 => {
                    out.addresses.push(r.memarg()?);
                    r.byte()?;
                }
                _ => {}
            },
            _ => return Err(format!("unknown instruction {op:#04x} at {at}")),
        }
    }
    Ok(out)
}

pub struct Reader<'a> {
    pub bytes: &'a [u8],
    pub at: usize,
}

impl<'a> Reader<'a> {
    pub fn take(&mut self, len: usize) -> Result<&'a [u8]> {
        let end = self
            .at
            .checked_add(len)
            .filter(|end| *end <= self.bytes.len())
            .ok_or("the module ends inside a section")?;
        let part = &self.bytes[self.at..end];
        self.at = end;
        Ok(part)
    }

    pub fn byte(&mut self) -> Result<u8> {
        Ok(self.take(1)?[0])
    }

    /// An unsigned LEB128 `u32`.
    pub fn leb(&mut self) -> Result<u32> {
        let mut value = 0_u32;
        for shift in (0..35).step_by(7) {
            let byte = self.byte()?;
            let bits = u32::from(byte & 0x7f);
            if shift == 28 && bits > 0x0f {
                return Err("a LEB128 number overflows 32 bits".into());
            }
            value |= bits << shift;
            if byte & 0x80 == 0 {
                return Ok(value);
            }
        }
        Err("a LEB128 number runs past 5 bytes".into())
    }

    /// A signed LEB128 number of up to 64 bits.
    fn sleb(&mut self) -> Result<i64> {
        let mut value = 0_i64;
        let mut shift = 0;
        loop {
            let byte = self.byte()?;
            if shift < 64 {
                value |= i64::from(byte & 0x7f) << shift;
            }
            shift += 7;
            if byte & 0x80 == 0 {
                if shift < 64 && byte & 0x40 != 0 {
                    value |= -1 << shift;
                }
                return Ok(value);
            }
            if shift >= 70 {
                return Err("a LEB128 number runs past 10 bytes".into());
            }
        }
    }

    pub fn name(&mut self) -> Result<String> {
        let len = self.leb()? as usize;
        String::from_utf8(self.take(len)?.to_vec()).map_err(|_| "a name is not UTF-8".into())
    }

    /// A data segment's offset: one `i32.const` and `end`.
    pub fn constant(&mut self) -> Result<u32> {
        let op = self.byte()?;
        let value = self.sleb()?;
        if op != 0x41 || self.byte()? != 0x0B {
            return Err("a data segment's offset is not a constant".into());
        }
        Ok(value as u32)
    }

    /// A memory access's alignment and offset; returns the offset.
    fn memarg(&mut self) -> Result<u32> {
        if self.leb()? & 0x40 != 0 {
            self.leb()?; // memory
        }
        self.leb()
    }
}

#[cfg(test)]
pub mod tests {
    use super::*;

    const HEADER: [u8; 8] = [0, b'a', b's', b'm', 1, 0, 0, 0];

    pub fn section(id: u8, body: &[u8]) -> Vec<u8> {
        let mut out = vec![id];
        leb(body.len(), &mut out);
        out.extend(body);
        out
    }

    pub fn exports(names: &[&str]) -> Vec<u8> {
        let mut body = vec![names.len() as u8];
        for name in names {
            body.push(name.len() as u8);
            body.extend(name.as_bytes());
            body.extend([0, 0]);
        }
        section(EXPORT_SECTION, &body)
    }

    pub fn module(sections: &[Vec<u8>]) -> Vec<u8> {
        let mut out = HEADER.to_vec();
        for s in sections {
            out.extend(s);
        }
        out
    }

    #[test]
    fn the_parser_refuses_what_is_not_a_whole_module() {
        assert!(Module::parse(b"\0asx\x01\0\0\0").is_err());
        assert!(Module::parse(&[0, b'a', b's', b'm', 2, 0, 0, 0]).is_err());
        // A section longer than the module.
        assert!(Module::parse(&module(&[vec![EXPORT_SECTION, 9, 0]])).is_err());
    }

    #[test]
    fn leb128_reads_multibyte_numbers_and_refuses_overflow() {
        let read = |bytes: &[u8]| Reader { bytes, at: 0 }.leb();
        assert_eq!(read(&[0xe5, 0x8e, 0x26]), Ok(624_485));
        assert_eq!(read(&[0xff, 0xff, 0xff, 0xff, 0x0f]), Ok(u32::MAX));
        assert!(read(&[0xff, 0xff, 0xff, 0xff, 0x1f]).is_err());
        assert!(read(&[0x80, 0x80, 0x80, 0x80, 0x80, 0x00]).is_err());
        assert!(read(&[0x80]).is_err());
        let signed = |bytes: &[u8]| Reader { bytes, at: 0 }.sleb();
        assert_eq!(signed(&[0x7f]), Ok(-1));
        assert_eq!(signed(&[0x80, 0x80, 0xc0, 0x00]), Ok(1 << 20));
        assert_eq!(signed(&[0x80, 0x7f]), Ok(-128));
    }

    #[test]
    fn bodies_names_and_data_are_read_and_custom_sections_dropped() {
        // Two bodies: no locals; then `i32.const 1048576; i32.load
        // offset=1048600; v128.const …; end` and an empty one.
        let mut first = vec![0, 0x41, 0x80, 0x80, 0xc0, 0x00, 0x28, 0x02];
        leb(1_048_600, &mut first);
        first.extend([0xFD, 12]);
        first.extend([0; 16]);
        first.push(0x0B);
        let mut code = vec![2];
        leb(first.len(), &mut code);
        code.extend(&first);
        code.extend([2, 0, 0x0B]);
        let mut names = vec![FUNCTION_NAMES, 9, 2, 0, 1, b'a', 1, 3, b'b', b'c', b'd'];
        names.splice(0..0, *b"\x04name");
        let data = [1, 0, 0x41, 0x80, 0x80, 0xc0, 0x00, 0x0B, 3, 7, 8, 9];
        let bytes = module(&[
            section(CODE_SECTION, &code),
            section(DATA_SECTION, &data),
            section(CUSTOM_SECTION, &names),
        ]);
        let m = Module::parse(&bytes).unwrap();
        assert_eq!(m.bodies.len(), 2);
        assert_eq!(
            uses(&bytes, m.bodies[0].clone()).unwrap().addresses,
            [1 << 20, 1_048_600]
        );
        assert_eq!(uses(&bytes, m.bodies[1].clone()), Ok(Uses::default()));
        assert_eq!(m.names, [(0, "a".into()), (1, "bcd".into())]);
        let (address, range) = m.data[0].clone();
        assert_eq!((address, &bytes[range]), (1 << 20, &[7, 8, 9][..]));
        let served = m.served(&bytes, &BTreeSet::new());
        let again = Module::parse(&served).unwrap();
        assert!(again.names.is_empty());
        assert_eq!(served.len(), bytes.len() - names.len() - 2);
        assert_eq!(again.bodies.len(), 2);
    }

    #[test]
    fn an_unknown_instruction_is_refused_not_skipped() {
        let bytes = module(&[section(CODE_SECTION, &[1, 2, 0, 0xFF])]);
        let m = Module::parse(&bytes).unwrap();
        assert!(
            uses(&bytes, m.bodies[0].clone())
                .unwrap_err()
                .contains("0xff")
        );
    }
}
