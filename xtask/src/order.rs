//! Puts a module's functions in the order that packs best. Gzip finds what
//! it saw in the last 32 KB, and the compiler leaves functions that look
//! alike (one generic for two types, one control for two pages) far apart.
//! What runs stays the same: each call gets its function's new number, and
//! functions the same to the byte are kept once. A function's place in the
//! table is its own still, so pointers to two of them stay different.

use crate::Result;
use crate::wasm::{
    CODE_SECTION, ELEMENT_SECTION, EXPORT_SECTION, FUNCTION_SECTION, Module, Reader, START_SECTION,
    leb, uses,
};
use std::collections::HashMap;
use std::ops::Range;

/// How far back gzip looks, in bytes.
const WINDOW: usize = 32 * 1024;
/// The bytes compared at once.
const GRAM: usize = 6;
/// What more functions than this share says nothing about which are alike.
const COMMON: usize = 100;
/// Marks added to a function's own when its share is taken, so that a tiny
/// one does not come first for the two or three it has.
const TINY: usize = 20;

/// A function: its type, its body, and the calls in it as they stand there.
struct Function {
    kind: u32,
    body: Vec<u8>,
    calls: Vec<(u32, Range<usize>)>,
}

impl Function {
    /// Its body, each call given the number `number` says.
    fn written(&self, number: impl Fn(u32) -> u32) -> Vec<u8> {
        let mut out = Vec::with_capacity(self.body.len());
        let mut from = 0;
        for (callee, at) in &self.calls {
            out.extend(&self.body[from..at.start]);
            leb(number(*callee) as usize, &mut out);
            from = at.end;
        }
        out.extend(&self.body[from..]);
        out
    }

    /// Marks of what stands in it, whomever it calls: each once.
    fn marks(&self) -> Vec<u32> {
        let blank = self.written(|_| 0);
        let mut marks: Vec<u32> = (blank.windows(GRAM))
            .map(|w| {
                w.iter().fold(0x811c_9dc5_u32, |h, b| {
                    (h ^ u32::from(*b)).wrapping_mul(0x0100_0193)
                })
            })
            .collect();
        marks.sort_unstable();
        marks.dedup();
        marks
    }
}

/// The module `bytes`, which imports nothing, in the order that packs best.
pub fn packed(bytes: &[u8]) -> Result<Vec<u8>> {
    let module = Module::parse(bytes)?;
    if module.imports > 0 {
        return Err("a module with imports is not put in order".into());
    }
    let functions = functions(bytes, &module)?;
    let same = same(&functions);
    let order = order(&functions, &same);
    let mut number = vec![0; functions.len()];
    for (new, &old) in order.iter().enumerate() {
        number[old] = new as u32;
    }
    let number = |old: u32| number[same[old as usize]];

    let mut out = bytes[..8].to_vec();
    for (id, range) in &module.sections {
        let mut r = Reader {
            bytes: &bytes[..range.end],
            at: range.start,
        };
        r.byte()?;
        r.leb()?;
        let mut body = Vec::new();
        match *id {
            FUNCTION_SECTION => {
                leb(order.len(), &mut body);
                for &old in &order {
                    leb(functions[old].kind as usize, &mut body);
                }
            }
            CODE_SECTION => {
                leb(order.len(), &mut body);
                for &old in &order {
                    let code = functions[old].written(number);
                    leb(code.len(), &mut body);
                    body.extend(code);
                }
            }
            START_SECTION => leb(number(r.leb()?) as usize, &mut body),
            EXPORT_SECTION => {
                let count = r.leb()?;
                leb(count as usize, &mut body);
                for _ in 0..count {
                    let name = r.name()?;
                    let kind = r.byte()?;
                    let index = r.leb()?;
                    leb(name.len(), &mut body);
                    body.extend(name.as_bytes());
                    body.push(kind);
                    leb(
                        if kind == 0 { number(index) } else { index } as usize,
                        &mut body,
                    );
                }
            }
            ELEMENT_SECTION => {
                let count = r.leb()?;
                leb(count as usize, &mut body);
                for _ in 0..count {
                    // The parser has refused every kind but this one.
                    let start = r.at;
                    r.leb()?;
                    r.constant()?;
                    body.extend(&bytes[start..r.at]);
                    let count = r.leb()?;
                    leb(count as usize, &mut body);
                    for _ in 0..count {
                        leb(number(r.leb()?) as usize, &mut body);
                    }
                }
            }
            _ => {
                out.extend(&bytes[range.clone()]);
                continue;
            }
        }
        out.push(*id);
        leb(body.len(), &mut out);
        out.extend(body);
    }
    Ok(out)
}

fn functions(bytes: &[u8], module: &Module) -> Result<Vec<Function>> {
    let mut kinds = Vec::new();
    if let Some((_, range)) = module
        .sections
        .iter()
        .find(|(id, _)| *id == FUNCTION_SECTION)
    {
        let mut r = Reader {
            bytes: &bytes[..range.end],
            at: range.start,
        };
        r.byte()?;
        r.leb()?;
        for _ in 0..r.leb()? {
            kinds.push(r.leb()?);
        }
    }
    if kinds.len() != module.bodies.len() {
        return Err("a function has no type, or no body".into());
    }
    (kinds.into_iter().zip(&module.bodies))
        .map(|(kind, body)| {
            let calls = uses(bytes, body.clone())?.calls;
            Ok(Function {
                kind,
                body: bytes[body.clone()].to_vec(),
                calls: (calls.into_iter())
                    .map(|(callee, at)| (callee, at.start - body.start..at.end - body.start))
                    .collect(),
            })
        })
        .collect()
}

/// For each function the first that is the same as it. Two that differ only
/// in which of two same functions they call are the same as well, so it
/// looks again until nothing more is.
fn same(functions: &[Function]) -> Vec<usize> {
    let mut same: Vec<usize> = (0..functions.len()).collect();
    loop {
        let mut first = HashMap::new();
        let next: Vec<usize> = (functions.iter().enumerate())
            .map(|(i, f)| {
                let body = f.written(|callee| same[callee as usize] as u32);
                *first.entry((f.kind, body)).or_insert(i)
            })
            .collect();
        if next == same {
            return same;
        }
        same = next;
    }
}

/// The functions to keep, each after those most like it: next comes the one
/// with the largest share of its marks in the window gzip still sees.
fn order(functions: &[Function], same: &[usize]) -> Vec<usize> {
    let kept: Vec<usize> = (0..functions.len()).filter(|&i| same[i] == i).collect();
    let marks: Vec<Vec<u32>> = kept.iter().map(|&i| functions[i].marks()).collect();
    let mut holders: HashMap<u32, Vec<u32>> = HashMap::new();
    for (i, marks) in marks.iter().enumerate() {
        for &mark in marks {
            holders.entry(mark).or_default().push(i as u32);
        }
    }
    holders.retain(|_, h| (2..=COMMON).contains(&h.len()));

    let mut order = Vec::with_capacity(kept.len());
    let mut placed = vec![false; kept.len()];
    // How many of a function's marks the window holds, and how often it
    // holds each.
    let mut known = vec![0_u32; kept.len()];
    let mut held: HashMap<u32, u32> = HashMap::new();
    let (mut oldest, mut bytes) = (0, 0);
    while order.len() < kept.len() {
        let share = |i: usize| f64::from(known[i]) / (marks[i].len() + TINY) as f64;
        let mut best = None;
        for i in (0..kept.len()).filter(|&i| !placed[i]) {
            if best.is_none_or(|b| share(i) > share(b)) {
                best = Some(i);
            }
        }
        let Some(next) = best else { break };
        placed[next] = true;
        order.push(next);
        for mark in &marks[next] {
            let Some(holders) = holders.get(mark) else {
                continue;
            };
            let times = held.entry(*mark).or_default();
            *times += 1;
            if *times == 1 {
                for &i in holders {
                    known[i as usize] += 1;
                }
            }
        }
        bytes += functions[kept[next]].body.len();
        while bytes > WINDOW && oldest + 1 < order.len() {
            let gone = order[oldest];
            oldest += 1;
            bytes -= functions[kept[gone]].body.len();
            for mark in &marks[gone] {
                let Some(holders) = holders.get(mark) else {
                    continue;
                };
                let times = held.entry(*mark).or_default();
                *times -= 1;
                if *times == 0 {
                    for &i in holders {
                        known[i as usize] -= 1;
                    }
                }
            }
        }
    }
    order.into_iter().map(|i| kept[i]).collect()
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::wasm::tests::{module, section};

    /// Six functions of two types. The first, exported, calls the third,
    /// the fourth and the last; the second and the fifth are called by the
    /// table; the third and the fourth differ only in which of two same
    /// functions, the second and the fifth, they call.
    fn small() -> Vec<u8> {
        let bodies: [&[u8]; 6] = [
            &[0, 0x10, 2, 0x10, 3, 0x10, 5, 0x0B],
            &[0, 0x01, 0x0B],
            &[0, 0x10, 1, 0x0B],
            &[0, 0x10, 4, 0x0B],
            &[0, 0x01, 0x0B],
            // The same body as the second, of the other type.
            &[0, 0x01, 0x0B],
        ];
        let mut code = vec![6];
        for body in bodies {
            leb(body.len(), &mut code);
            code.extend(body);
        }
        module(&[
            section(FUNCTION_SECTION, &[6, 0, 0, 0, 0, 0, 1]),
            section(EXPORT_SECTION, &[2, 1, b'm', 2, 0, 1, b'f', 0, 0]),
            section(ELEMENT_SECTION, &[1, 0, 0x41, 1, 0x0B, 2, 1, 4]),
            section(CODE_SECTION, &code),
        ])
    }

    /// The type and the calls of function `i` of `bytes`, all the way down.
    fn tree(bytes: &[u8], i: usize) -> String {
        let module = Module::parse(bytes).unwrap();
        let f = &functions(bytes, &module).unwrap()[i];
        let calls: String = (f.calls.iter())
            .map(|(callee, _)| tree(bytes, *callee as usize))
            .collect();
        format!("{}:{:?}[{calls}]", f.kind, f.written(|_| 0))
    }

    #[test]
    fn a_module_put_in_order_calls_what_it_called() {
        let before = small();
        let after = packed(&before).unwrap();
        let [old, new] = [&before, &after].map(|b| Module::parse(b).unwrap());
        assert_eq!(old.exports, new.exports);
        assert_eq!(old.roots.len(), new.roots.len());
        for (old, new) in old.roots.iter().zip(&new.roots) {
            assert_eq!(tree(&before, *old as usize), tree(&after, *new as usize));
        }
    }

    #[test]
    fn functions_the_same_to_the_byte_and_type_are_kept_once() {
        let after = packed(&small()).unwrap();
        // The second is the fifth, so the third is the fourth; the last has
        // another type and stays.
        assert_eq!(Module::parse(&after).unwrap().bodies.len(), 4);
    }

    #[test]
    fn functions_alike_come_together() {
        let alike = |seed: u8| -> Vec<u8> {
            let mut body = vec![0];
            for n in 0..40_u8 {
                body.extend([0x41, (n.wrapping_mul(seed)) & 0x3f, 0x1A]);
            }
            body.extend([0x0B]);
            body
        };
        let mut other = [alike(7), alike(13)];
        for body in &mut other {
            body.splice(1..1, [0x01]);
        }
        let mut code = vec![4];
        for body in [&alike(7), &alike(13), &other[0], &other[1]] {
            leb(body.len(), &mut code);
            code.extend(body);
        }
        let bytes = module(&[
            section(FUNCTION_SECTION, &[4, 0, 0, 0, 0]),
            section(CODE_SECTION, &code),
        ]);
        let parsed = Module::parse(&bytes).unwrap();
        let functions = functions(&bytes, &parsed).unwrap();
        let order = order(&functions, &same(&functions));
        for pair in order.chunks(2) {
            assert_eq!(pair[0] % 2, pair[1] % 2, "{order:?}");
        }
    }

    #[test]
    fn a_module_that_imports_is_refused() {
        let imports = section(2, &[1, 1, b'e', 1, b'f', 0, 0]);
        assert!(packed(&module(&[imports])).unwrap_err().contains("imports"));
    }
}
