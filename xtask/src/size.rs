//! `cargo xtask web size`: where a browser module's bytes come from, by
//! group of crates. Code is weighed by function name; data by the code
//! that names it, a run from each named address to the next; the fonts
//! by their files' bytes. A group's share is what gzip saves without it:
//! the currency of the first-load budget.

use crate::Result;
use crate::demangle::demangle;
use crate::wasm::{Module, uses};
use std::collections::{BTreeMap, BTreeSet};
use std::io::{Read, Write};
use std::path::Path;
use std::process::{Command, Stdio};

/// The groups, by the crates whose code they hold. The fonts hold none:
/// their files are found in the data.
const GROUPS: &[(&str, &[&str])] = &[
    ("fonts", &[]),
    (
        "shaping",
        &[
            "harfrust",
            "skrifa",
            "read_fonts",
            "font_types",
            "unicode_segmentation",
            "unicode_general_category",
            "unicode_properties",
            "self_cell",
            "yoke",
            "zerofrom",
        ],
    ),
    (
        "renderer",
        &[
            "vello_cpu",
            "vello_common",
            "kurbo",
            "peniko",
            "color",
            "fearless_simd",
            "guillotiere",
            "euclid",
            "polycool",
            "bytemuck",
            "linebender_resource_handle",
        ],
    ),
    (
        "egui",
        &[
            "egui",
            "epaint",
            "emath",
            "ecolor",
            "accesskit",
            "ahash",
            "nohash_hasher",
            "parking_lot",
            "parking_lot_core",
            "lock_api",
            "log",
            "profiling",
        ],
    ),
    ("app", &["confu_app", "confu_widgets", "confu_surface"]),
    (
        "document",
        &[
            "confu_song",
            "confu_session",
            "confu_json",
            "confu_assets",
            "confu_control",
            "confu_legacy",
        ],
    ),
    ("registry", &["confu_modules", "confu_sdk", "confu_graph"]),
    (
        "dsp",
        &[
            "confu_dsp",
            "confu_engine",
            "confu_rt",
            "confu_web",
            "confu_take",
            "confu_file",
            "confu_media",
            "libm",
        ],
    ),
    (
        "std",
        &[
            "core",
            "alloc",
            "std",
            "compiler_builtins",
            "__rustc",
            "dlmalloc",
            "hashbrown",
            "foldhash",
            "smallvec",
            "arrayvec",
            "itertools",
            "either",
            "num_traits",
            "once_cell",
            "bitflags",
            "zerocopy",
            "uuid",
            "getrandom",
        ],
    ),
];

/// Crates whose generic code is weighed with its type arguments' crate:
/// a `BTreeMap` of song blocks is the document's.
const GENERIC: &[&str] = &["core", "alloc", "std", "hashbrown", "smallvec", "arrayvec"];

/// What no group may hold more of, as a share of the module: a crate the
/// table misses shows here first.
const UNATTRIBUTED: f64 = 0.01;

/// The rows after the groups: data several groups name, bytes no group
/// claims, and the module's own structure.
const SHARED: usize = GROUPS.len();
const UNCLAIMED: usize = SHARED + 1;
const STRUCTURE: usize = SHARED + 2;
const LABELS: [&str; 3] = ["shared data", "unattributed", "structure"];

fn label(group: usize) -> &'static str {
    GROUPS
        .get(group)
        .map_or_else(|| LABELS[group - SHARED], |g| g.0)
}

/// Prints the report for `built`, the linker's module with its names;
/// `idle` are the functions served empty and `fonts` the files the
/// interface embeds. Fails when the
/// unattributed bytes pass [`UNATTRIBUTED`].
pub fn report(file: &str, built: &[u8], idle: &BTreeSet<usize>, fonts: &[Vec<u8>]) -> Result {
    let named = Module::parse(built)?;
    let names: BTreeMap<u32, &str> = named.names.iter().map(|(i, n)| (*i, n.as_str())).collect();
    let served = named.served(built, idle);
    let module = Module::parse(&served)?;
    if module.imports > 0 {
        return Err(format!("{file}: the size report reads import-free modules"));
    }

    // Who owns each byte, and who names each data address.
    let mut owner = vec![STRUCTURE as u8; served.len()];
    let mut unknown: BTreeMap<String, usize> = BTreeMap::new();
    let mut largest: Vec<(usize, &str)> = Vec::new();
    let mut named_at: BTreeMap<u32, usize> = BTreeMap::new();
    let in_data = |a: u32| {
        module
            .data
            .iter()
            .any(|(at, r)| a >= *at && ((a - at) as usize) < r.len())
    };
    // An export names no crate: it is the module's own.
    let own = file.strip_suffix(".wasm").unwrap_or(file);
    for (i, body) in module.bodies.iter().enumerate() {
        let name = names.get(&(i as u32)).copied().unwrap_or("");
        let krate = crate_of(name).or_else(|| {
            named
                .exports
                .iter()
                .any(|e| e == name)
                .then(|| own.to_owned())
        });
        let group = match krate {
            Some(krate) => group_of(&krate).unwrap_or_else(|| {
                *unknown.entry(krate).or_default() += body.len();
                UNCLAIMED
            }),
            None => {
                *unknown.entry("(no crate)".into()).or_default() += body.len();
                UNCLAIMED
            }
        };
        owner[body.clone()].fill(group as u8);
        largest.push((body.len(), name));
        for address in uses(&served, body.clone())?.addresses {
            if in_data(address) {
                let seen = named_at.entry(address).or_insert(group);
                if *seen != group {
                    *seen = SHARED;
                }
            }
        }
    }
    for (at, range) in &module.data {
        let end = *at as usize + range.len();
        let file = |address: usize| range.start + (address - *at as usize);
        let mut runs = named_at.range(*at..end as u32).peekable();
        owner[range.clone()].fill(UNCLAIMED as u8);
        while let Some((&from, &group)) = runs.next() {
            let to = runs.peek().map_or(end, |(a, _)| **a as usize);
            owner[file(from as usize)..file(to)].fill(group as u8);
        }
        for font in fonts {
            let mut from = range.start;
            while let Some(i) = find(&served[from..range.end], font) {
                owner[from + i..from + i + font.len()].fill(0);
                from += i + font.len();
            }
        }
    }

    let total = gzip(&served)?;
    let rows = GROUPS.len() + LABELS.len();
    println!(
        "{file}: {} bytes, {total} gzipped\n  {:<14}{:>10}{:>10}{:>10}{:>7}",
        served.len(),
        "group",
        "code",
        "data",
        "gzip",
        "share"
    );
    let mut code = vec![0; rows];
    let mut data = vec![0; rows];
    for body in &module.bodies {
        code[usize::from(owner[body.start])] += body.len();
    }
    for (_, range) in &module.data {
        for o in &owner[range.clone()] {
            data[usize::from(*o)] += 1;
        }
    }
    let mut sums = 0;
    let mut unclaimed = 0;
    for group in 0..rows {
        let (code, data) = (code[group], data[group]);
        if group == STRUCTURE || code + data == 0 {
            continue;
        }
        let rest: Vec<u8> = served
            .iter()
            .zip(&owner)
            .filter(|(_, o)| usize::from(**o) != group)
            .map(|(b, _)| *b)
            .collect();
        let gain = total.saturating_sub(gzip(&rest)?);
        sums += gain;
        if group == UNCLAIMED {
            unclaimed = code + data;
        }
        println!(
            "  {:<14}{code:>10}{data:>10}{gain:>10}{:>6.1}%",
            label(group),
            gain as f64 / total as f64 * 100.0
        );
    }
    println!("  the groups' gzip shares add to {sums} of {total}");
    largest.sort_by(|a, b| b.cmp(a));
    println!("  largest functions:");
    for (len, name) in largest.iter().take(8) {
        println!("    {len:>8}  {}", short(name));
    }
    if !unknown.is_empty() {
        let mut misses: Vec<_> = unknown.into_iter().map(|(k, n)| (n, k)).collect();
        misses.sort_by(|a, b| b.cmp(a));
        let misses: Vec<_> = misses
            .iter()
            .take(6)
            .map(|(n, k)| format!("{k} {n}"))
            .collect();
        println!("  code no group holds: {}", misses.join(", "));
    }
    if unclaimed as f64 > served.len() as f64 * UNATTRIBUTED {
        return Err(format!(
            "{file}: {unclaimed} bytes are unattributed, over {:.0}% of the module: \
             add their crates to a group (xtask/src/size.rs)",
            UNATTRIBUTED * 100.0
        ));
    }
    Ok(())
}

fn group_of(krate: &str) -> Option<usize> {
    GROUPS
        .iter()
        .position(|(_, crates)| crates.contains(&krate))
}

/// The crate a function's code belongs to: the first crate its name
/// starts a path with, or past generic library code, the first other
/// crate it names.
fn crate_of(name: &str) -> Option<String> {
    let name = demangle(name);
    let mut first = None;
    for krate in path_starts(&name) {
        if !GENERIC.contains(&krate) {
            return Some(krate.to_owned());
        }
        first.get_or_insert(krate);
    }
    first.map(str::to_owned)
}

/// Each identifier that starts a path: followed by `::`, or by a crate
/// disambiguator and `::`, and not itself after `::`.
fn path_starts(name: &str) -> impl Iterator<Item = &str> {
    let bytes = name.as_bytes();
    let word = |b: u8| b.is_ascii_alphanumeric() || b == b'_';
    let mut at = 0;
    std::iter::from_fn(move || {
        while at < bytes.len() {
            let start = at;
            if !word(bytes[at]) {
                at += 1;
                continue;
            }
            while at < bytes.len() && word(bytes[at]) {
                at += 1;
            }
            let after_path = start > 0 && bytes[start - 1] == b':';
            let mut rest = &name[at..];
            if rest.starts_with('[') {
                rest = rest.find(']').map_or("", |i| &rest[i + 1..]);
            }
            if !after_path && !bytes[start].is_ascii_digit() && rest.starts_with("::") {
                return Some(&name[start..at]);
            }
        }
        None
    })
}

/// A name short enough for one line, without its hash.
fn short(name: &str) -> String {
    let name = demangle(name);
    let name = match name.rfind("::h") {
        Some(i) if name.len() - i == 19 => &name[..i],
        _ => &name,
    };
    if name.chars().count() > 90 {
        format!("{}…", name.chars().take(89).collect::<String>())
    } else {
        name.to_owned()
    }
}

fn find(haystack: &[u8], needle: &[u8]) -> Option<usize> {
    if needle.is_empty() {
        return None;
    }
    haystack.windows(needle.len()).position(|w| w == needle)
}

/// The bytes' length gzipped at level 6, as the site serves them.
pub fn gzip(bytes: &[u8]) -> Result<usize> {
    let mut child = Command::new("gzip")
        .args(["-6", "-n", "-c"])
        .stdin(Stdio::piped())
        .stdout(Stdio::piped())
        .spawn()
        .map_err(|e| format!("gzip: {e}"))?;
    let mut stdin = child.stdin.take().ok_or("gzip: no stdin")?;
    let mut stdout = child.stdout.take().ok_or("gzip: no stdout")?;
    std::thread::scope(|s| {
        let writer = s.spawn(move || stdin.write_all(bytes));
        let mut out = Vec::new();
        stdout
            .read_to_end(&mut out)
            .map_err(|e| format!("gzip: {e}"))?;
        writer
            .join()
            .map_err(|_| "gzip: the writer panicked")?
            .map_err(|e| format!("gzip: {e}"))?;
        if !child.wait().map_err(|e| format!("gzip: {e}"))?.success() {
            return Err("gzip failed".into());
        }
        Ok(out.len())
    })
}

/// The fonts in `dir`, to find in the module's data.
pub fn fonts(dir: &Path) -> Result<Vec<Vec<u8>>> {
    let mut out = Vec::new();
    for entry in std::fs::read_dir(dir).map_err(|e| format!("{}: {e}", dir.display()))? {
        let path = entry.map_err(|e| e.to_string())?.path();
        if path.extension().is_some_and(|e| e == "ttf" || e == "otf") {
            out.push(std::fs::read(&path).map_err(|e| format!("{}: {e}", path.display()))?);
        }
    }
    Ok(out)
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn generic_library_code_is_weighed_with_its_type_arguments() {
        let of = |n: &str| crate_of(n);
        assert_eq!(
            of("confu_app::app::App::frame::h0123456789abcdef").as_deref(),
            Some("confu_app")
        );
        assert_eq!(
            of("<alloc::collections::btree::map::BTreeMap<confu_song::BlockId, u32> as core::ops::drop::Drop>::drop").as_deref(),
            Some("confu_song")
        );
        assert_eq!(
            of("_$LT$egui..context..Context$u20$as$u20$core..clone..Clone$GT$::clone::h0123456789abcdef")
                .as_deref(),
            Some("egui")
        );
        assert_eq!(
            of("_ZN4core3ptr34drop_in_place$LT$skrifa..Glyph$GT$17h0123456789abcdefE").as_deref(),
            Some("skrifa")
        );
        assert_eq!(of("core::fmt::write").as_deref(), Some("core"));
        assert_eq!(
            of("_RINvNtCs1_4core3ptr13drop_in_placeNtCs2_6skrifa5GlyphEB4_").as_deref(),
            Some("skrifa")
        );
        assert_eq!(
            of("vello_cpu[1a2b3c]::render::fill").as_deref(),
            Some("vello_cpu")
        );
        assert_eq!(of("memcpy"), None);
        assert_eq!(group_of("confu_song"), Some(5));
        assert_eq!(group_of("confu_media"), group_of("confu_dsp"));
        assert_eq!(label(UNCLAIMED), "unattributed");
        assert_eq!(
            short("core::fmt::write::h0123456789abcdef"),
            "core::fmt::write"
        );
    }

    #[test]
    fn gzip_weighs_bytes() {
        let len = gzip(&[7; 100_000]).unwrap();
        assert!(len > 20 && len < 1_000, "{len}");
    }
}
