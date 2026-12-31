//! The metal, shade and shine of the knobs and the foot switch, on one
//! sheet: what the app cannot paint with a colour alone. A knob is up to
//! three layers, one of which turns; its colour and its pointer are the
//! app's. `confu-app`'s `fittings` names the cells in this order.

use super::scene::Scene;
use std::f64::consts::TAU;
use std::fmt::Write as _;

/// A cell's side on the sheet in units, and the side of what is drawn in
/// it: a knob [`WIDE`] across with room for its edge.
const CELL: f64 = 104.0;
const BOX: f64 = 84.0;
const WIDE: f64 = 80.0;
/// Cells in a row.
const ROW: usize = 4;
/// A cap's radius: the ring of lights stands round it.
const R: f64 = 0.355 * WIDE;
/// A thin bright edge.
const EDGE: f64 = 0.012 * WIDE;

/// The sheet.
pub fn sheet() -> Scene {
    let cells = [
        shade(R) + &ring(R - 0.5, 0.22, 0.9),
        silver(),
        disc(R * 1.05, "#8a5a1c") + &teeth([0.93, 1.05], 48, ("#ffe2a0", 0.75, 0.012)),
        brass(),
        fluted(1.06, 20, 0.05, 0.56),
        spun_cap(1.06, 0.56),
        fluted(1.12, 10, 0.09, 0.4),
        spun_cap(1.12, 0.4),
        disc(R * 1.04, "#1b1a1c") + &teeth([0.84, 1.02], 30, ("#fff", 0.22, 0.009)),
        two_storey(),
        beak(),
        foot(),
    ];
    let mut svg = format!("<defs>{}</defs>", gradients());
    let scale = CELL / BOX;
    for (n, cell) in cells.iter().enumerate() {
        let middle = |n: usize| (n as f64 + 0.5) * CELL;
        let _ = write!(
            svg,
            "<g transform=\"translate({} {}) scale({scale})\">{cell}</g>",
            middle(n % ROW),
            middle(n / ROW)
        );
    }
    Scene {
        name: "parts".to_owned(),
        size: [ROW as f64 * CELL, cells.len().div_ceil(ROW) as f64 * CELL],
        svg,
        quality: 85,
        clear: super::scene::CLEAR,
    }
}

/// The fills more than one part has.
fn gradients() -> String {
    let stops = |list: &[(f64, &str, f64)]| -> String {
        (list.iter())
            .map(|(at, ink, strong)| {
                format!("<stop offset=\"{at}\" stop-color=\"{ink}\" stop-opacity=\"{strong}\"/>")
            })
            .collect()
    };
    let linear = |id: &str, way: &str, list: &[(f64, &str, f64)]| {
        format!(
            "<linearGradient id=\"{id}\" {way}>{}</linearGradient>",
            stops(list)
        )
    };
    let radial = |id: &str, from: &str, list: &[(f64, &str, f64)]| {
        format!(
            "<radialGradient id=\"{id}\" {from}>{}</radialGradient>",
            stops(list)
        )
    };
    [
        radial(
            "shade",
            "cx=\".5\" cy=\".12\" r=\"1\"",
            &[(0.0, "#fff", 0.2), (0.55, "#fff", 0.0), (1.0, "#000", 0.22)],
        ),
        linear(
            "outer",
            "x1=\"0\" y1=\".1\" x2=\"1\" y2=\".9\"",
            &[
                (0.0, "#f4f4f3", 1.0),
                (0.3, "#fff", 1.0),
                (0.55, "#d3d3d1", 1.0),
                (0.78, "#eeeeec", 1.0),
                (1.0, "#a9a9a7", 1.0),
            ],
        ),
        linear(
            "inner",
            "x1=\".1\" y1=\"0\" x2=\".9\" y2=\"1\"",
            &[
                (0.0, "#bdbdbb", 1.0),
                (0.28, "#f1f1ef", 1.0),
                (0.46, "#fff", 1.0),
                (0.62, "#d9d9d7", 1.0),
                (1.0, "#9b9b99", 1.0),
            ],
        ),
        linear(
            "nut",
            "x1=\"0\" y1=\"0\" x2=\"1\" y2=\"1\"",
            &[
                (0.0, "#ebe8e5", 1.0),
                (0.5, "#bab8b5", 1.0),
                (1.0, "#8c8985", 1.0),
            ],
        ),
        radial(
            "dome",
            "cx=\".4\" cy=\".32\" r=\".8\"",
            &[
                (0.0, "#fcfbf9", 1.0),
                (0.6, "#c0bdb9", 1.0),
                (1.0, "#8c8985", 1.0),
            ],
        ),
    ]
    .concat()
}

fn disc(r: f64, ink: &str) -> String {
    format!("<circle r=\"{r}\" fill=\"{ink}\"/>")
}

fn shade(r: f64) -> String {
    disc(r, "url(#shade)")
}

/// A thin white ring, `strong` and `wide`.
fn ring(r: f64, strong: f64, wide: f64) -> String {
    format!(
        "<circle r=\"{r}\" fill=\"none\" stroke=\"#fff\" stroke-opacity=\"{strong}\" \
         stroke-width=\"{wide}\"/>"
    )
}

/// A disc of `ink` in its own shadow, `down` under it.
fn dark(r: f64, [x, y]: [f64; 2], strong: f64) -> String {
    format!("<circle cx=\"{x}\" cy=\"{y}\" r=\"{r}\" opacity=\"{strong}\"/>")
}

/// Where `degrees` clockwise from the top lies, `r` from the middle.
fn round(r: f64, degrees: f64) -> [f64; 2] {
    let (sin, cos) = degrees.to_radians().sin_cos();
    [r * sin, -r * cos]
}

/// `count` short lines round a skirt, between two shares of the cap.
fn teeth(between: [f64; 2], count: usize, (ink, strong, wide): (&str, f64, f64)) -> String {
    let mut path = String::new();
    for n in 0..count {
        let way = n as f64 * 360.0 / count as f64;
        let [[a, b], [c, d]] = between.map(|share| round(R * share, way));
        let _ = write!(path, "M{a} {b}L{c} {d}");
    }
    format!(
        "<path d=\"{path}\" stroke=\"{ink}\" stroke-opacity=\"{strong}\" stroke-width=\"{}\"/>",
        wide * WIDE
    )
}

/// Metal turned on a lathe: two bright wedges and two dark ones, `much` of
/// their full strength.
fn spun(r: f64, ink: &str, much: f64) -> String {
    let mut svg = disc(r, ink);
    for (way, wide, light, strong) in [
        (-62.0, 30.0, "#fff", 0.55),
        (118.0, 30.0, "#fff", 0.42),
        (18.0, 26.0, "#000", 0.2),
        (198.0, 26.0, "#000", 0.26),
    ] {
        let [[a, b], [c, d]] = [-0.5, 0.5].map(|side| round(r, way + side * wide));
        let _ = write!(
            svg,
            "<path d=\"M0 0L{a} {b}A{r} {r} 0 0 1 {c} {d}z\" fill=\"{light}\" opacity=\"{}\"/>",
            strong * much
        );
    }
    svg
}

/// The plain grey cap in two storeys.
fn silver() -> String {
    disc(R * 1.05, "#2f2f30")
        + &disc(R * 0.96, "url(#outer)")
        + &ring(R * 0.96, 0.7, EDGE)
        + &dark(R * 0.7, [R * 0.05, R * 0.07], 0.34)
        + &disc(R * 0.67, "#8b8b89")
        + &disc(R * 0.645, "url(#inner)")
}

/// Brass round an ivory top.
fn brass() -> String {
    let top = R * 0.72;
    spun(R * 0.93, "#d79a3c", 1.0)
        + &format!(
            "<circle cy=\"{}\" r=\"{}\" fill=\"#5f3c0e\"/>",
            R * 0.03,
            R * 0.79
        )
        + &disc(R * 0.77, "#fceccc")
        + &shade(R * 0.77)
        + &format!(
            "<ellipse cy=\"{}\" rx=\"{}\" ry=\"{}\" fill=\"#fff\" opacity=\".75\"/>",
            -top * 0.5,
            top * 0.62,
            top * 0.33
        )
}

/// A black skirt with `count` flutes, `deep` of its radius.
fn fluted(skirt: f64, count: usize, deep: f64, cap: f64) -> String {
    let steps = count * 8;
    let mut path = String::new();
    for n in 0..=steps {
        let part = n as f64 / steps as f64;
        let cut = deep * (0.5 - 0.5 * (part * TAU * count as f64).cos());
        let [x, y] = round(R * skirt * (1.0 - cut), part * 360.0);
        let _ = write!(path, "{}{x} {y}", if n == 0 { "M" } else { "L" });
    }
    format!(
        "<path d=\"{path}z\" fill=\"#1d1c1d\" stroke=\"#fff\" stroke-opacity=\".16\" \
         stroke-width=\"{EDGE}\"/>"
    ) + &disc(R * (cap + 0.2), "#0f0e0f")
}

/// The silver cap on a fluted skirt, and the light on both.
fn spun_cap(skirt: f64, cap: f64) -> String {
    shade(R * skirt) + &spun(R * cap, "#cfceca", 0.75) + &ring(R * cap, 0.6, EDGE)
}

/// The dark cap in two storeys, over its toothed skirt.
fn two_storey() -> String {
    ring(R * 1.04, 0.25, EDGE)
        + &dark(R * 0.7, [0.0, R * 0.07], 0.6)
        + &spun(R * 0.68, "#3b3a3e", 0.5)
        + &ring(R * 0.68, 0.3, EDGE)
}

/// The pointed pointer of a control with steps, with its red line.
fn beak() -> String {
    let [top, foot, side] = [-R * 1.04, R * 0.86, R * 0.36];
    let wide = 0.044 * WIDE;
    format!(
        "<path d=\"M0 {top}C{half} {neck} {side} {} {side} {low}C{side} {foot} -{side} {foot} \
         -{side} {low}C-{side} {} -{half} {neck} 0 {top}z\" fill=\"#2c2b2e\" stroke=\"#fff\" \
         stroke-opacity=\".35\" stroke-width=\"{EDGE}\"/>",
        -R * 0.2,
        -R * 0.2,
        half = side * 0.5,
        neck = top + R * 0.12,
        low = R * 0.35,
    ) + &format!(
        "<rect x=\"{}\" y=\"{}\" width=\"{wide}\" height=\"{}\" rx=\"{}\" fill=\"#ff5a36\"/>",
        -wide / 2.0,
        -R * 0.9,
        R * 0.6,
        wide / 2.0,
    )
}

/// The foot switch: a steel dome on a six-sided nut, 30 units from the
/// middle to a corner.
fn foot() -> String {
    let r = 30.0;
    let corners: String = (0..6)
        .map(|n| round(r, 30.0 + 60.0 * n as f64))
        .map(|[x, y]| format!("{x},{y} "))
        .collect();
    let mut svg = format!(
        "<polygon points=\"{corners}\" opacity=\".4\" transform=\"translate(0 2.6)\"/>\
         <polygon points=\"{corners}\" fill=\"url(#nut)\" stroke=\"#504e4c\" \
         stroke-width=\".8\"/>"
    );
    svg += &disc(r * 0.71, "#393736");
    svg += &disc(r * 0.655, "url(#dome)");
    for share in [0.5, 0.36, 0.22] {
        let _ = write!(
            svg,
            "<circle r=\"{}\" fill=\"none\" stroke=\"#6d6a67\" stroke-opacity=\".35\"/>",
            r * share
        );
    }
    svg
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn the_sheet_holds_its_twelve_parts_in_rows() {
        let sheet = sheet();
        assert_eq!(sheet.size, [416.0, 312.0]);
        assert_eq!(sheet.svg.matches("<g transform").count(), 12);
        // The last cell's middle, where the app looks for the foot switch.
        assert!(sheet.svg.contains("translate(364 260)"));
    }
}
