//! What each picture shows: the package's files, one over the other, with
//! the colours, wood and lines printed on an instrument's panel.

use crate::Result;
use confu_json::Value;
use std::fmt::Write as _;
use std::path::Path;

/// One picture: its name, its size in units, its drawing in them, and the
/// quality it is kept in.
pub struct Scene {
    pub name: String,
    pub size: [f64; 2],
    pub svg: String,
    pub quality: u32,
    /// The quality its clearness is kept in.
    pub clear: u32,
}

/// The rim round a face, which the app draws.
const RIM: f64 = 5.5;
/// Quality for a print, and for fine light plastic, which shows more.
const PRINT: u32 = 80;
const PLASTIC: u32 = 85;
/// Quality for what is seen through; for grain all over, where nobody sees
/// how many steps it has, and every one costs.
pub const CLEAR: u32 = 90;
const GRAIN: u32 = 10;
/// A pedal's picture in a list and an instrument's, in units, and how many
/// pedals stand in a row of the sheet of them.
const PEDAL: [f64; 2] = [120.0, 80.0];
const SYNTH: f64 = 148.0;
const ROW: usize = 5;

/// The prints that follow the sound, and the parts of them that stand
/// still: the app draws the others under these (`confu-app`'s `pedal/live`).
const LIVE: [(&str, &[&str]); 4] = [
    ("delay", &["-grit", "-sun"]),
    ("reverb", &["-grit", "-couple"]),
    ("ensemble", &["-landscape"]),
    ("echo", &["-base", "asleep"]),
];
/// The Delay's planets, each in a square of its own: its part, and its
/// middle and radius in the print.
const PLANETS: [(&str, [f64; 3]); 3] = [
    ("planet-1", [223.42, 186.43, 11.7]),
    ("planet-2", [43.11, 168.7, 29.68]),
    ("planet-3", [235.14, 36.57, 17.19]),
];
const PLANET: f64 = 72.0;
/// What holds the Marsattack pilots' eyes, on the pads and beside.
const EYES: [Rect; 2] = [[104.0, 130.0, 136.0, 34.0], [50.0, 180.0, 182.0, 100.0]];

/// `[x, y, width, height]`.
type Rect = [f64; 4];

/// Every picture of the package at `package`.
pub fn all(package: &Path) -> Result<Vec<Scene>> {
    let file = package.join("faces.json");
    let text = std::fs::read_to_string(&file).map_err(|e| format!("{}: {e}", file.display()))?;
    let read = confu_json::parse(&text)?;
    let faces = (read.get("faces").and_then(Value::as_object)).ok_or("no faces")?;
    let mut scenes = Vec::new();
    let mut listed = Vec::new();
    for (id, face) in faces {
        let of = Of { package, id, face };
        for size in ["pads", "side"] {
            match text_at(face, &["folder"])?.starts_with("pedals/") {
                true => of.pedal(size, &mut scenes)?,
                false => of.synth(size, &mut scenes)?,
            }
        }
        listed.push((id.as_str(), of.file(&["sizes", "list", "artwork", "file"])?));
    }
    scenes.push(list(&listed));
    Ok(scenes)
}

/// A face of the package.
struct Of<'a> {
    package: &'a Path,
    id: &'a str,
    face: &'a Value,
}

impl Of<'_> {
    /// The address of the file named at `path` in the face.
    fn file(&self, path: &[&str]) -> Result<String> {
        self.shared(text_at(self.face, path)?)
    }

    fn shared(&self, file: &str) -> Result<String> {
        let at = self.package.join(file);
        (at.is_file())
            .then(|| format!("file://{}", at.display()))
            .ok_or_else(|| format!("{}: no such file", at.display()))
    }

    fn scene(&self, name: String, size: [f64; 2], svg: String) -> Scene {
        Scene {
            name: format!("{}-{name}", self.id),
            size,
            svg,
            quality: PRINT,
            clear: CLEAR,
        }
    }

    /// A pedal inside its rim, with its print and with its coat alone.
    fn pedal(&self, size: &str, scenes: &mut Vec<Scene>) -> Result {
        let units = numbers::<2>(self.face, &["sizes", size, "size_units"])?;
        let inside = units.map(|side| side - 2.0 * RIM);
        let within = [0.0, 0.0, inside[0], inside[1]];
        let worn = image(&self.file(&["sizes", size, "wear", "file"])?, within);
        let whole = [-RIM, -RIM, units[0], units[1]];
        let print = match LIVE.iter().find(|live| live.0 == self.id) {
            Some((_, still)) => self.parts(size, still, whole)?,
            None => image(&self.file(&["sizes", size, "artwork", "file"])?, whole),
        };
        let coat = self.shared(text_at(self.face, &["artwork_off", "material"])?)?;
        let tile = number_at(self.face, &["artwork_off", "material_tile_units"])?;
        let colour = text_at(self.face, &["artwork_off", "colour", "hex"])?;
        let bare = fill(within, colour) + &tiled(&coat, tile, within);
        let mut print = self.scene(size.to_owned(), inside, print + &worn);
        if matches!(self.id, "delay" | "reverb") {
            print.clear = GRAIN;
        }
        scenes.push(print);
        scenes.push(self.scene(format!("{size}-bare"), inside, bare + &worn));
        match (self.id, size) {
            ("delay", "pads") => {
                let mut svg = String::new();
                for (n, (part, [x, y, r])) in PLANETS.iter().enumerate() {
                    let print = self.parts(size, &[part], whole)?;
                    let _ = write!(
                        svg,
                        "<svg x=\"{}\" width=\"{PLANET}\" height=\"{PLANET}\" \
                         viewBox=\"{} {} {} {}\">{print}</svg>",
                        n as f64 * PLANET,
                        x - r - RIM,
                        y - r - RIM,
                        2.0 * r,
                        2.0 * r
                    );
                }
                let size = [PLANETS.len() as f64 * PLANET, PLANET];
                scenes.push(self.scene("planets".to_owned(), size, svg));
            }
            ("echo", _) => {
                let [x, y, w, h] = EYES[usize::from(size == "side")];
                let at = [-x, -y, units[0], units[1]];
                let awake = self.parts(size, &["base", "awake"], at)?;
                let worn = [RIM - x, RIM - y, inside[0], inside[1]];
                let worn = image(&self.file(&["sizes", size, "wear", "file"])?, worn);
                scenes.push(self.scene(format!("{size}-awake"), [w, h], awake + &worn));
            }
            _ => {}
        }
        Ok(())
    }

    /// The parts of a print whose files' names have one of `wanted`, over
    /// `at`.
    fn parts(&self, size: &str, wanted: &[&str], at: Rect) -> Result<String> {
        let mut svg = String::new();
        for part in list_at(self.face, &["sizes", size, "moving_parts", "parts"])? {
            let file = text_at(part, &["file"])?;
            if wanted.iter().any(|name| file.contains(name)) {
                svg += &image(&self.shared(file)?, at);
            }
        }
        (!svg.is_empty())
            .then_some(svg)
            .ok_or_else(|| format!("{}: no part {}", self.id, wanted.join(", ")))
    }

    /// An instrument: its picture, the same place with the art off, and its
    /// panel, which beside the device is one picture for each section.
    fn synth(&self, size: &str, scenes: &mut Vec<Scene>) -> Result {
        let pads = size == "pads";
        let art = numbers::<4>(self.face, &["sizes", size, "artwork", "box"])?;
        let within = [0.0, 0.0, art[2], art[3]];
        let size_of = [art[2], art[3]];
        let print = image(&self.file(&["sizes", size, "artwork", "file"])?, within);
        let off = match pads {
            true => "stripe_on_pads",
            false => "window_in_side_panel",
        };
        let bare = match text_at(self.face, &["artwork_off", off]) {
            Ok(file) => image(&self.shared(file)?, within),
            Err(_) => {
                let worn = self.file(&["artwork_off", off, "wear"])?;
                self.metal(size, within, art[1])? + &image(&worn, within)
            }
        };
        scenes.push(self.scene(size.to_owned(), size_of, print));
        scenes.push(self.scene(format!("{size}-bare"), size_of, bare));
        let (whole, plastic) = match numbers::<4>(self.face, &["sizes", size, "panel", "box"]) {
            Ok(whole) => (whole, true),
            Err(_) => (
                numbers::<4>(self.face, &["sizes", size, "wear", "box"])?,
                false,
            ),
        };
        let part = |top: f64, tall: f64| -> Result<String> {
            // The whole panel, moved so this part of it is what is seen.
            let at = [0.0, whole[1] - top, whole[2], whole[3]];
            let seen = [0.0, 0.0, whole[2], tall];
            if plastic {
                return Ok(image(&self.file(&["sizes", size, "panel", "file"])?, at));
            }
            let worn = image(&self.file(&["sizes", size, "wear", "file"])?, at);
            Ok(self.metal(size, seen, top)? + &self.printed(size, whole, top)? + &worn)
        };
        let mut add = |name: String, top: f64, tall: f64| -> Result {
            let mut scene = self.scene(name, [whole[2], tall], part(top, tall)?);
            scene.quality = if plastic { PLASTIC } else { PRINT };
            scenes.push(scene);
            Ok(())
        };
        if pads {
            return add("pads-panel".to_owned(), whole[1], whole[3]);
        }
        for (n, section) in list_at(self.face, &["sizes", size, "sections"])?
            .iter()
            .enumerate()
        {
            let top = number_at(section, &["top"])?;
            add(format!("side-{n}"), top, number_at(section, &["h"])?)?;
        }
        Ok(())
    }

    /// The panel's material over `within`, whose top is `top` in the face:
    /// on the pads the light falls on it from above.
    fn metal(&self, size: &str, within: Rect, top: f64) -> Result<String> {
        let tile = number_at(self.face, &["panel", "tile_units"])
            .or_else(|_| number_at(self.face, &["panel", "tile_units", size]))?;
        let mut svg = tiled(&self.file(&["panel", "material"])?, tile, within);
        if size == "pads" && top == 0.0 {
            svg += &shaded(within, "sheen", SHEEN);
        }
        Ok(svg)
    }

    /// The wood, bands and lines printed on the panel in `whole`, seen from
    /// `top`; the names on them are the app's.
    fn printed(&self, size: &str, whole: Rect, top: f64) -> Result<String> {
        let mut svg = String::new();
        let bands = self.id == "poly";
        if size == "side" {
            for section in list_at(self.face, &["sizes", size, "sections"])? {
                let y = number_at(section, &["top"])? - top;
                let name = text_at(section, &["name"])?;
                svg += &match (bands, self.id) {
                    (true, _) => fill([0.0, y, whole[2], 22.0], band(name)),
                    (_, "piano") => line([0.0, y, whole[2], 0.0], ("#fff3d6", 0.4)),
                    _ => line([0.0, y, whole[2], 0.0], ("#fff", 0.4)),
                };
            }
            return Ok(svg);
        }
        let [_, _, wide, tall] = whole;
        match self.id {
            "poly" => svg += &wood([wide - 5.6, 0.0, 5.6, tall], false),
            "mono" => {
                svg += &wood([0.0, 0.0, wide, 8.0], true);
                svg += &wood([0.0, tall - 8.6, wide, 8.6], true);
                svg += &wood([wide - 6.0, 0.0, 6.0, tall], false);
            }
            _ => {}
        }
        for group in list_at(self.face, &["sizes", size, "groups"])? {
            let at = |key: &str| number_at(group, &[key]);
            let [x, y, w, h] = [at("x")? - whole[0], at("y")?, at("w")?, at("h")?];
            svg += &match self.id {
                "poly" => {
                    let ink = band(text_at(group, &["name"])?);
                    fill([x + 1.0, y + 0.6, w - 2.0, 13.0], ink)
                        + &fill([x + 1.0, y + h - 2.6, w - 2.0, 2.0], ink)
                }
                "mono" => {
                    let right = line([x + w, y, 0.0, h], ("#fff", 0.62));
                    match y + h < 460.0 {
                        true => right + &line([x, y + h, w, 0.0], ("#fff", 0.62)),
                        false => right,
                    }
                }
                _ => line([x + 4.0, y, w - 8.0, 0.0], ("#fff3d6", 0.45)),
            };
        }
        Ok(svg)
    }
}

/// The colour of a band over `group`.
fn band(group: &str) -> &'static str {
    match &*group.to_uppercase() {
        "LFO" | "ARPEGGIO" | "CHORUS" => "#216c82",
        "BENDER" | "VOICE" | "AMP" | "OUTPUT" => "#f0a024",
        _ => "#dc452c",
    }
}

/// Every face's picture in a list, on one sheet: the pedals in rows, the
/// instruments under them, in the package's order.
fn list(faces: &[(&str, String)]) -> Scene {
    let pedal = |id: &str| !matches!(id, "piano" | "acid" | "poly" | "mono");
    let (pedals, synths): (Vec<_>, Vec<_>) = faces.iter().partition(|(id, _)| pedal(id));
    let rows = pedals.len().div_ceil(ROW);
    let mut svg = String::new();
    for (n, (_, file)) in pedals.iter().enumerate() {
        let at = [(n % ROW) as f64 * PEDAL[0], (n / ROW) as f64 * PEDAL[1]];
        svg += &image(file, [at[0], at[1], PEDAL[0], PEDAL[1]]);
    }
    let under = rows as f64 * PEDAL[1];
    for (n, (_, file)) in synths.iter().enumerate() {
        svg += &image(file, [n as f64 * SYNTH, under, SYNTH, SYNTH]);
    }
    Scene {
        name: "list".to_owned(),
        size: [ROW as f64 * PEDAL[0], under + SYNTH],
        svg,
        quality: PRINT,
        clear: CLEAR,
    }
}

fn image(file: &str, [x, y, w, h]: Rect) -> String {
    format!(
        "<image href=\"{file}\" x=\"{x}\" y=\"{y}\" width=\"{w}\" height=\"{h}\" \
         preserveAspectRatio=\"none\"/>"
    )
}

fn fill([x, y, w, h]: Rect, ink: &str) -> String {
    format!("<rect x=\"{x}\" y=\"{y}\" width=\"{w}\" height=\"{h}\" fill=\"{ink}\"/>")
}

fn line([x, y, w, h]: Rect, (ink, strong): (&str, f64)) -> String {
    format!("<path d=\"M{x} {y}l{w} {h}\" stroke=\"{ink}\" stroke-opacity=\"{strong}\"/>")
}

/// `file` repeated over a place, a tile `units` wide.
fn tiled(file: &str, units: f64, at: Rect) -> String {
    format!(
        "<pattern id=\"tile\" patternUnits=\"userSpaceOnUse\" width=\"{units}\" \
         height=\"{units}\"><image href=\"{file}\" width=\"{units}\" height=\"{units}\"/>\
         </pattern>{}",
        fill(at, "url(#tile)")
    )
}

/// Light from above on the pads' panel.
const SHEEN: &str = "<stop stop-color=\"#fff\" stop-opacity=\".07\"/>\
     <stop offset=\".5\" stop-color=\"#fff\" stop-opacity=\"0\"/>\
     <stop offset=\"1\" stop-color=\"#000\" stop-opacity=\".08\"/>";
const WOOD: &str = "<stop stop-color=\"#7a4522\"/><stop offset=\".6\" stop-color=\"#5c3217\"/>\
     <stop offset=\"1\" stop-color=\"#33190a\"/>";

/// A place filled with `stops` from its top down.
fn shaded(at: Rect, id: &str, stops: &str) -> String {
    format!(
        "<linearGradient id=\"{id}\" x2=\"0\" y2=\"1\">{stops}</linearGradient>{}",
        fill(at, &format!("url(#{id})"))
    )
}

/// A wooden cheek or, `along`, a rail, with three lines of grain.
fn wood(at: Rect, along: bool) -> String {
    let [x, y, w, h] = at;
    let mut svg = match along {
        true => shaded(at, "rail", WOOD),
        false => format!(
            "<linearGradient id=\"cheek\">{WOOD}</linearGradient>{}",
            fill(at, "url(#cheek)")
        ),
    };
    let grain = match along {
        true => [0.25, 0.5, 0.75],
        false => [0.22, 0.47, 0.7],
    };
    for (n, part) in grain.into_iter().enumerate() {
        let bent = n as f64 - 1.0;
        let path = match along {
            true => format!(
                "M{x} {}q{} {bent} {} 0t{} 0",
                y + h * part,
                w * 0.3,
                w * 0.55,
                w * 0.45
            ),
            false => format!(
                "M{} {y}q{bent} {} 0 {}t0 {}",
                x + w * part,
                h * 0.3,
                h * 0.55,
                h * 0.45
            ),
        };
        let _ = write!(
            svg,
            "<path d=\"{path}\" fill=\"none\" stroke=\"#1c0d05\" stroke-opacity=\".45\" \
             stroke-width=\".7\"/>"
        );
    }
    svg
}

/// What stands at `path` in `value`.
fn at<'a>(value: &'a Value, path: &[&str]) -> Result<&'a Value> {
    (path.iter())
        .try_fold(value, |v, key| v.get(key))
        .ok_or_else(|| format!("the package has no {}", path.join(".")))
}

fn text_at<'a>(value: &'a Value, path: &[&str]) -> Result<&'a str> {
    (at(value, path)?.as_str()).ok_or_else(|| format!("{} is no text", path.join(".")))
}

fn number_at(value: &Value, path: &[&str]) -> Result<f64> {
    (at(value, path)?.as_f64()).ok_or_else(|| format!("{} is no number", path.join(".")))
}

fn list_at<'a>(value: &'a Value, path: &[&str]) -> Result<&'a [Value]> {
    (at(value, path)?.as_array()).ok_or_else(|| format!("{} is no list", path.join(".")))
}

fn numbers<const N: usize>(value: &Value, path: &[&str]) -> Result<[f64; N]> {
    let read: Option<Vec<f64>> = list_at(value, path)?.iter().map(Value::as_f64).collect();
    (read.and_then(|r| r.try_into().ok()))
        .ok_or_else(|| format!("{} is not {N} numbers", path.join(".")))
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn a_list_sheet_puts_the_instruments_under_the_pedals() {
        let faces = [("mono", "m"), ("delay", "d"), ("eq", "e")].map(|(id, f)| (id, f.to_owned()));
        let sheet = list(&faces);
        assert_eq!(sheet.size, [600.0, 228.0]);
        assert!(sheet.svg.contains("href=\"e\" x=\"120\" y=\"0\""));
        assert!(sheet.svg.contains("href=\"m\" x=\"0\" y=\"80\""));
    }

    #[test]
    fn a_missing_field_is_named() {
        let value = confu_json::parse(r#"{"a":{"b":[1,2]}}"#).expect("reads");
        assert_eq!(numbers::<2>(&value, &["a", "b"]), Ok([1.0, 2.0]));
        let said = number_at(&value, &["a", "c"]).expect_err("nothing there");
        assert_eq!(said, "the package has no a.c");
    }
}
