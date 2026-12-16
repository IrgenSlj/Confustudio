//! `cargo xtask art`: the face art in the sizes the app will ship, built
//! from the masters in `assets/` into `target/art/`, with a page that sets
//! each size beside its master. A browser (`CONFU_BROWSER`) draws the SVG
//! masters; `cwebp` encodes. Neither ships: the app decodes the WebPs.

use crate::{Result, root};
use std::fmt::Write as _;
use std::path::{Path, PathBuf};
use std::process::Command;

/// One kind of art: where its masters are, the largest slot legacy shows
/// it in (CSS px wide), and its sizes as (name, pixels wide, quality).
struct Kind {
    name: &'static str,
    slot: u32,
    sizes: &'static [(&'static str, u32, u32)],
}

/// Tiny shows first; display is what a face shows. Pixels are a first
/// guess, tuned with the owner on the compare page. The face materials
/// (`assets/faces/*.svg`) are noise, which a picture compresses badly
/// (38 KB a tile): the app generates them.
const KINDS: &[Kind] = &[
    Kind {
        name: "pedal",
        slot: 320,
        sizes: &[("tiny", 120, 55), ("display", 480, 70)],
    },
    Kind {
        name: "card",
        slot: 120,
        sizes: &[("display", 240, 70)],
    },
    Kind {
        name: "face",
        slot: 480,
        sizes: &[("tiny", 160, 55), ("display", 640, 70)],
    },
    Kind {
        name: "cap",
        slot: 80,
        sizes: &[("display", 160, 75)],
    },
];

/// The masters of a kind: (name, path).
fn masters(kind: &str) -> Result<Vec<(String, PathBuf)>> {
    let assets = root().join("assets");
    let mut found = Vec::new();
    let (dir, pick): (PathBuf, fn(&Path) -> Option<String>) = match kind {
        "pedal" => (assets.join("pedals"), |p| {
            svg_stem(p).filter(|s| !s.ends_with("-mini"))
        }),
        "card" => (assets.join("pedals"), |p| {
            svg_stem(p)?.strip_suffix("-mini").map(String::from)
        }),
        "face" => (assets.join("faces/art"), |p| {
            (p.extension()? == "webp")
                .then(|| p.file_stem()?.to_str().map(String::from))
                .flatten()
        }),
        "cap" => (assets.join("caps"), |p| {
            p.join("art.svg")
                .is_file()
                .then(|| p.file_name()?.to_str().map(String::from))
                .flatten()
        }),
        _ => unreachable!(),
    };
    for entry in std::fs::read_dir(&dir).map_err(|e| format!("{}: {e}", dir.display()))? {
        let path = entry.map_err(|e| e.to_string())?.path();
        if let Some(name) = pick(&path) {
            let path = if kind == "cap" {
                path.join("art.svg")
            } else {
                path
            };
            found.push((name, path));
        }
    }
    found.sort();
    Ok(found)
}

fn svg_stem(p: &Path) -> Option<String> {
    (p.extension()? == "svg")
        .then(|| p.file_stem()?.to_str().map(String::from))
        .flatten()
}

/// An SVG's aspect, height over width, from its viewBox or its size.
fn aspect(svg: &str) -> f64 {
    let attr = |name: &str| {
        let at = svg.find(&format!(" {name}=\""))? + name.len() + 3;
        Some(&svg[at..at + svg[at..].find('"')?])
    };
    let numbers = |s: &str| {
        s.split_whitespace()
            .filter_map(|n| n.parse::<f64>().ok())
            .collect::<Vec<_>>()
    };
    if let Some(v) = attr("viewBox").map(numbers).filter(|v| v.len() == 4) {
        return v[3] / v[2];
    }
    match (attr("width").map(numbers), attr("height").map(numbers)) {
        (Some(w), Some(h)) if w.len() == 1 && h.len() == 1 => h[0] / w[0],
        _ => 1.0,
    }
}

struct Piece {
    kind: &'static Kind,
    name: String,
    master: PathBuf,
    master_bytes: u64,
    /// (size name, path, bytes)
    built: Vec<(&'static str, PathBuf, u64)>,
}

pub fn build() -> Result {
    let browser = std::env::var("CONFU_BROWSER")
        .map_err(|_| "set CONFU_BROWSER to a browser that can take headless screenshots")?;
    let out = root().join("target/art");
    let work = out.join("work");
    let _ = std::fs::remove_dir_all(&out);
    std::fs::create_dir_all(&work).map_err(|e| e.to_string())?;

    let mut jobs = Vec::new();
    for kind in KINDS {
        for (name, master) in masters(kind.name)? {
            jobs.push((kind, name, master));
        }
    }
    let pieces: Vec<Result<Piece>> = std::thread::scope(|s| {
        let lanes = 8;
        let handles: Vec<_> = (0..lanes)
            .map(|lane| {
                let (jobs, browser, out) = (&jobs, &browser, &out);
                s.spawn(move || {
                    jobs.iter()
                        .skip(lane)
                        .step_by(lanes)
                        .map(|(kind, name, master)| piece(kind, name, master, browser, out))
                        .collect::<Vec<_>>()
                })
            })
            .collect();
        handles
            .into_iter()
            .flat_map(|h| h.join().expect("an art lane panicked"))
            .collect()
    });
    let mut pieces = pieces.into_iter().collect::<Result<Vec<_>>>()?;
    pieces.sort_by_key(|p| {
        (
            KINDS.iter().position(|k| k.name == p.kind.name),
            p.name.clone(),
        )
    });
    std::fs::remove_dir_all(&work).map_err(|e| e.to_string())?;
    report(&pieces);
    compare(&pieces, &out)?;
    println!("compare: {}", out.join("compare.html").display());
    Ok(())
}

/// Rasterises one master (SVGs at twice their slot) and encodes its sizes.
fn piece(
    kind: &'static Kind,
    name: &str,
    master: &Path,
    browser: &str,
    out: &Path,
) -> Result<Piece> {
    let label = format!("{}-{name}", kind.name);
    let (raster, crop) = if master.extension().is_some_and(|e| e == "svg") {
        let svg =
            std::fs::read_to_string(master).map_err(|e| format!("{}: {e}", master.display()))?;
        let (w, h) = (kind.slot, (kind.slot as f64 * aspect(&svg)).round() as u32);
        let page = out.join("work").join(format!("{label}.html"));
        std::fs::write(
            &page,
            format!(
                "<html><body style=\"margin:0;background:transparent\"><img src=\"file://{}\" \
                 style=\"display:block;width:{w}px;height:{h}px\"></body></html>",
                master.display()
            ),
        )
        .map_err(|e| e.to_string())?;
        let png = out.join("work").join(format!("{label}.png"));
        let done = Command::new(browser)
            .args([
                "--headless",
                "--disable-gpu",
                "--hide-scrollbars",
                "--no-first-run",
            ])
            .args([
                "--default-background-color=00000000",
                "--force-device-scale-factor=2",
            ])
            // Below about 400 px a window stalls the browser for 20 s.
            .arg(format!("--window-size={},{}", w.max(400), h.max(400)))
            // A profile each: a browser still closing holds its profile's
            // lock, and the next one waits on it.
            .arg(format!(
                "--user-data-dir={}",
                out.join("work").join(&label).display()
            ))
            .arg(format!("--screenshot={}", png.display()))
            .arg(format!("file://{}", page.display()))
            // Not `output()`: a helper the browser leaves behind can hold
            // its pipes open after it exits.
            .stdin(std::process::Stdio::null())
            .stdout(std::process::Stdio::null())
            .stderr(std::process::Stdio::null())
            .status()
            .map_err(|e| format!("{browser}: {e}"))?;
        if !done.success() || !png.is_file() {
            return Err(format!("{label}: no screenshot"));
        }
        (png, Some((2 * w, 2 * h)))
    } else {
        (master.to_path_buf(), None)
    };
    let mut built = Vec::new();
    for &(size, width, quality) in kind.sizes {
        let dir = out.join(size).join(kind.name);
        std::fs::create_dir_all(&dir).map_err(|e| e.to_string())?;
        let webp = dir.join(format!("{name}.webp"));
        let mut cwebp = Command::new("cwebp");
        if let Some((w, h)) = crop {
            cwebp.args(["-crop", "0", "0", &w.to_string(), &h.to_string()]);
        }
        let status = cwebp
            .args([
                "-quiet",
                "-m",
                "6",
                "-sharp_yuv",
                "-q",
                &quality.to_string(),
            ])
            .args(["-resize", &width.to_string(), "0"])
            .arg(&raster)
            .arg("-o")
            .arg(&webp)
            .status()
            .map_err(|e| format!("cwebp: {e} (install libwebp)"))?;
        if !status.success() {
            return Err(format!("{label}: cwebp failed"));
        }
        built.push((size, webp.clone(), bytes(&webp)));
    }
    Ok(Piece {
        kind,
        name: name.to_string(),
        master: master.to_path_buf(),
        master_bytes: bytes(master),
        built,
    })
}

fn bytes(p: &Path) -> u64 {
    std::fs::metadata(p).map(|m| m.len()).unwrap_or(0)
}

fn report(pieces: &[Piece]) {
    println!(
        "{:<10} {:>6} {:>12} {:>12} {:>12}",
        "kind", "pieces", "masters", "tiny", "display"
    );
    for kind in KINDS {
        let of: Vec<_> = pieces.iter().filter(|p| p.kind.name == kind.name).collect();
        let sum = |size: &str| -> u64 {
            of.iter()
                .flat_map(|p| &p.built)
                .filter(|b| b.0 == size)
                .map(|b| b.2)
                .sum()
        };
        let masters: u64 = of.iter().map(|p| p.master_bytes).sum();
        println!(
            "{:<10} {:>6} {:>12} {:>12} {:>12}",
            kind.name,
            of.len(),
            masters,
            sum("tiny"),
            sum("display")
        );
    }
}

/// A page that shows each piece at its slot size: master, display, tiny.
fn compare(pieces: &[Piece], out: &Path) -> Result {
    let mut html = String::from(
        "<!doctype html><meta charset=utf-8><title>Face art sizes</title><style>\
         body{font:13px system-ui;background:#222;color:#ddd;margin:16px}\
         section{display:flex;gap:16px;align-items:flex-start;margin:0 0 24px}\
         figure{margin:0}figcaption{margin-top:4px;color:#aaa}img{display:block;background:#444}\
         </style><p>Each row: the master, then each shipped size, all drawn at the slot's size.</p>",
    );
    for p in pieces {
        let w = p.kind.slot;
        let _ = write!(html, "<h3>{} {}</h3><section>", p.kind.name, p.name);
        let mut figure = |src: &Path, label: &str, bytes: u64| {
            let _ = write!(
                html,
                "<figure><img src=\"file://{}\" style=\"width:{w}px\"><figcaption>{label} · {:.1} KB</figcaption></figure>",
                src.display(),
                bytes as f64 / 1000.0
            );
        };
        figure(&p.master, "master", p.master_bytes);
        for (size, path, bytes) in &p.built {
            figure(path, size, *bytes);
        }
        html.push_str("</section>");
    }
    std::fs::write(out.join("compare.html"), html).map_err(|e| e.to_string())
}

#[cfg(test)]
mod tests {
    use super::aspect;

    #[test]
    fn aspect_reads_the_view_box_then_the_size() {
        assert_eq!(aspect(r#"<svg viewBox="0 0 240 360" width="240">"#), 1.5);
        assert_eq!(aspect(r#"<svg width="240" height="120">"#), 0.5);
        assert_eq!(aspect("<svg>"), 1.0);
    }
}
