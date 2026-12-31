//! Leaves out of the interface what its fonts never ask for. The text
//! crates read every kind of font and choose by the tables a file holds,
//! so the compiler keeps the readers of tables no font of ours has. Each
//! [`DOORS`] entry names functions the crates call only once such a table
//! was found; what nothing else reaches is served as an empty body, which
//! would stop the module if it ever ran.

use crate::Result;
use crate::demangle::demangle;
use crate::wasm::{Module, uses};
use std::collections::BTreeSet;
use std::ops::Range;

/// The tables that open a group of doors, and the functions behind them,
/// by a part of their readable name. A function that only asks whether
/// the table is there is no door: it runs for every font.
const DOORS: &[(&[&str], &[&str])] = &[
    // PostScript outlines, in tables or in a file without any, which
    // [`refuse`] knows by how it begins.
    (
        &["CFF ", "CFF2"],
        &[
            "<read_fonts::ps::type1::Type1Font>::",
            "<read_fonts::ps::cff::font::CffFontRef>::",
            "<skrifa::outline::cff::Outlines>::",
        ],
    ),
    (
        &["morx"],
        &[
            "harfrust::aat::morx::apply_morx_subtable",
            "AatData>::morx_cache::",
        ],
    ),
    (
        &["mort"],
        &[
            "harfrust::aat::morx::apply_mort_subtable",
            "AatData>::mort_cache::",
        ],
    ),
    (
        &["morx", "mort"],
        &["<harfrust::aat::map::AatMapBuilder>::compile"],
    ),
    (&["kerx"], &["AatData>::kerx_cache::"]),
    (
        &["kerx", "ankr"],
        &["<read_fonts::tables::aat::TypedLookup<u32>>::value"],
    ),
    (
        &["COLR"],
        &["<read_fonts::model::glyph::color::ColorGlyph>::extents_with"],
    ),
    (
        &["CBDT", "EBDT", "sbix"],
        &["<read_fonts::model::glyph::bitmap::Strike>::get"],
    ),
    (
        &["COLR"],
        &[
            "read_fonts::model::glyph::color::traversal::TraversalState>::",
            "read_fonts::model::glyph::color::traversal::traverse_with_callbacks",
        ],
    ),
    // A font's own instructions: without them, and without glyphs that
    // carry some ([`refuse`]), a face is fitted to the pixels by its shape.
    (
        &["fpgm", "prep", "cvt "],
        &["<skrifa::outline::glyf::hint::instance::HintInstance>::"],
    ),
    (
        &["VARC"],
        &[
            "<skrifa::outline::varc::Outlines>::draw_glyph",
            "<read_fonts::model::glyph::outline::varc::VarcGlyph>::draw",
            "<read_fonts::tables::varc::VarcComponentIter as",
        ],
    ),
    (
        &["gvar"],
        &[
            "TupleVariationData<read_fonts::tables::gvar::GlyphDelta>>::simple_deltas",
            "TupleVariationData<read_fonts::tables::gvar::GlyphDelta>>::accumulate_deltas",
            "<read_fonts::tables::gvar::SelectedGvar>::phantom_point_deltas",
            "<read_fonts::tables::gvar::SelectedGvar>::glyph_variation_data",
        ],
    ),
    (&["cvar"], &["<read_fonts::tables::cvar::Cvar>::deltas"]),
];

/// How a file with TrueType outlines begins.
const TRUETYPE: &[u8] = &[0, 1, 0, 0];

/// The functions of `built` that only a font unlike `fonts` would run.
/// Fails when a font holds a door's table, or a door is no longer there.
pub fn idle(built: &[u8], module: &Module, fonts: &[Vec<u8>]) -> Result<BTreeSet<usize>> {
    for font in fonts {
        refuse(font)?;
    }
    if module.imports > 0 {
        return Err("only an import-free module is made lean".into());
    }
    let names: Vec<(usize, String)> = module
        .names
        .iter()
        .map(|(i, n)| (*i as usize, demangle(n)))
        .collect();
    let mut shut = BTreeSet::new();
    for door in DOORS.iter().flat_map(|(_, doors)| *doors) {
        let found = names.iter().filter(|(_, n)| n.contains(door));
        let before = shut.len();
        shut.extend(found.map(|(i, _)| *i));
        if shut.len() == before {
            return Err(format!(
                "xtask/src/lean.rs: no function is named {door}: a crate or the compiler \
                 changed; read its source and name the door anew"
            ));
        }
    }
    unreached(built, module, &shut)
}

/// The functions no root of `module` reaches once the `shut` ones are gone,
/// those included.
fn unreached(built: &[u8], module: &Module, shut: &BTreeSet<usize>) -> Result<BTreeSet<usize>> {
    let calls = module
        .bodies
        .iter()
        .map(|body| Ok(uses(built, body.clone())?.calls))
        .collect::<Result<Vec<_>>>()?;
    let mut idle: BTreeSet<usize> = (0..calls.len()).collect();
    let mut next: Vec<usize> = module.roots.iter().map(|i| *i as usize).collect();
    while let Some(i) = next.pop() {
        if !shut.contains(&i) && idle.remove(&i) {
            next.extend(calls[i].iter().map(|(c, _)| *c as usize));
        }
    }
    Ok(idle)
}

/// Where `maxp` says how many bytes of instructions a glyph has at most.
const MOST_INSTRUCTIONS: usize = 26;

/// Where the table `tag` of `font` lies.
fn table(font: &[u8], tag: &[u8; 4]) -> Option<Range<usize>> {
    let count = usize::from(u16::from_be_bytes([font[4], font[5]]));
    let mut records = font[12..].chunks_exact(16).take(count);
    let record = records.find(|r| r.starts_with(tag))?;
    let number = |at: usize| {
        let bytes = record[at..at + 4].try_into().expect("four bytes");
        u32::from_be_bytes(bytes) as usize
    };
    Some(number(8)..number(8) + number(12))
}

/// Fails when `font` would open a door.
fn refuse(font: &[u8]) -> Result {
    if !font.starts_with(TRUETYPE) {
        return Err("a font of the interface has no TrueType outlines: convert it".into());
    }
    let count = usize::from(font[4]) << 8 | usize::from(font[5]);
    for record in font[12..].chunks_exact(16).take(count) {
        let tag = String::from_utf8_lossy(&record[..4]);
        if DOORS.iter().any(|(tags, _)| tags.contains(&&*tag)) {
            return Err(format!(
                "a font of the interface has a {tag} table, whose reader \
                 xtask/src/lean.rs leaves out: drop the table or the door"
            ));
        }
    }
    let most = table(font, b"maxp").and_then(|t| font.get(t)?.get(MOST_INSTRUCTIONS..)?.get(..2));
    if most.is_some_and(|most| most != [0, 0]) {
        return Err(
            "a font of the interface has glyphs with instructions, whose reader \
             xtask/src/lean.rs leaves out: drop them or the door"
                .into(),
        );
    }
    Ok(())
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::wasm::tests::{module, section};

    /// Five functions: the first, exported, calls the second and third;
    /// each of those calls the fourth, and the third the fifth too.
    fn sample() -> Vec<u8> {
        let bodies: [&[u8]; 5] = [
            &[0, 0x10, 1, 0x10, 2, 0x0B],
            &[0, 0x10, 3, 0x0B],
            &[0, 0x10, 3, 0x10, 4, 0x0B],
            &[0, 0x0B],
            &[0, 0x0B],
        ];
        let mut code = vec![5];
        for body in bodies {
            code.push(body.len() as u8);
            code.extend(body);
        }
        module(&[section(7, &[1, 1, b'a', 0, 0]), section(10, &code)])
    }

    #[test]
    fn what_only_a_shut_door_reaches_is_served_empty() {
        let bytes = sample();
        let m = Module::parse(&bytes).unwrap();
        assert!(unreached(&bytes, &m, &BTreeSet::new()).unwrap().is_empty());
        let idle = unreached(&bytes, &m, &BTreeSet::from([2])).unwrap();
        // The fourth stays: the second still calls it.
        assert_eq!(idle, BTreeSet::from([2, 4]));
        let served = m.served(&bytes, &idle);
        let lean = Module::parse(&served).unwrap();
        for (i, body) in lean.bodies.iter().enumerate() {
            let was = &bytes[m.bodies[i].clone()];
            let expected = if idle.contains(&i) {
                &[0, 0, 0x0B][..]
            } else {
                was
            };
            assert_eq!(&served[body.clone()], expected, "function {i}");
        }
    }

    #[test]
    fn a_door_that_is_gone_stops_the_build() {
        let bytes = sample();
        let error = idle(&bytes, &Module::parse(&bytes).unwrap(), &[]).unwrap_err();
        assert!(error.contains("Type1Font"), "{error}");
    }

    #[test]
    fn our_fonts_open_no_door_and_a_font_that_would_is_refused() {
        let fonts = crate::size::fonts(&crate::root().join("assets/fonts")).unwrap();
        assert!(fonts.len() >= 8);
        for font in &fonts {
            refuse(font).unwrap();
        }
        for (tags, _) in DOORS {
            for tag in *tags {
                let mut font = fonts[0].clone();
                font[12..16].copy_from_slice(tag.as_bytes());
                assert!(refuse(&font).unwrap_err().contains(tag));
            }
        }
        assert!(refuse(b"%!PS-AdobeFont-1.0").is_err());
        assert!(refuse(b"OTTO").is_err());

        // A glyph's own instructions are named in no table's tag, but in
        // the table of the font's largest numbers.
        let mut font = fonts[0].clone();
        let at = table(&font, b"maxp").unwrap().start + MOST_INSTRUCTIONS;
        font[at + 1] = 1;
        assert!(refuse(&font).unwrap_err().contains("instructions"));
    }
}
